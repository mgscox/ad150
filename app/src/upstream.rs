//! Secure connections to real sites, held to the system's rules for certificates.

use crate::{
    authority::bare,
    events::Events,
    http::normalise,
    pins::{Pins, fingerprint},
    platform::{may_be_revoked, update_revocations, verified_chain},
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use rustls_platform_verifier::Verifier;
use serde_json::json;
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::net::TcpStream;
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{
        self, CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme,
        client::{
            ResolvesClientCert, Resumption,
            danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        },
        crypto::aws_lc_rs,
        sign::CertifiedKey,
    },
};

pub struct Upstream(ClientConfig);

/// The system's rules, then Chrome's pins.
struct Rules {
    system: Verifier,
    extra_roots: Vec<CertificateDer<'static>>,
    pins: Pins,
}

impl fmt::Debug for Rules {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Rules")
    }
}

impl Rules {
    fn check(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let verified =
            self.system.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)?;
        let host = normalise(&server_name.to_str());
        let sent: Vec<_> = std::iter::once(end_entity).chain(intermediates).collect();
        if may_be_revoked(&sent, &self.extra_roots, &host) {
            return Err(CertificateError::UnknownRevocationStatus.into());
        }
        if self.pins.cover(&host) {
            // A site can send any certificates it likes alongside its own, so what it
            // sent proves nothing. What counts is the path the system settled on.
            let chain: Vec<_> = verified_chain(&sent, &self.extra_roots, &host)
                .iter()
                .filter_map(|certificate| fingerprint(certificate))
                .collect();
            if !self.pins.accept(&host, &chain) {
                return Err(CertificateError::ApplicationVerificationFailure.into());
            }
        }
        Ok(verified)
    }
}

impl ServerCertVerifier for Rules {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        // The system may go online to check a certificate. That must not stall
        // everything else, or the messaging host would take the app for frozen.
        tokio::task::block_in_place(|| self.check(end_entity, intermediates, server_name, ocsp_response, now))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.system.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.system.supported_verify_schemes()
    }
}

/// Offers no certificate, but remembers that the site asked for one.
#[derive(Debug, Default)]
struct WasAsked(AtomicBool);

impl ResolvesClientCert for WasAsked {
    fn resolve(&self, _hints: &[&[u8]], _schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        self.0.store(true, Relaxed);
        None
    }

    fn has_certs(&self) -> bool {
        true
    }
}

const REVOCATIONS_EVERY: Duration = Duration::from_secs(2 * 60 * 60);
const TRY_AGAIN_IN: Duration = Duration::from_secs(60);

/// Keeps the list of revoked certificates up to date, where the system leaves that to us.
/// Returns after the first try, as no site can be trusted before there is a list.
pub async fn follow_revocations(events: Events) {
    let update = async move || {
        let result = update_revocations().await?;
        let Err(why) = result else { return Some(REVOCATIONS_EVERY) };
        events.lifecycle(json!({"event": "revoked certificates not updated", "why": why}));
        Some(TRY_AGAIN_IN)
    };
    let mut next = update().await;
    tokio::spawn(async move {
        while let Some(wait) = next {
            tokio::time::sleep(wait).await;
            next = update().await;
        }
    });
}

impl Upstream {
    /// Trusts what the system trusts, plus `extra_roots`, which exist for tests.
    pub fn new(extra_roots: Vec<CertificateDer<'static>>, pins: Pins) -> Result<Self, rustls::Error> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let system = Verifier::new_with_extra_roots(extra_roots.clone(), provider.clone())?;
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Rules { system, extra_roots, pins }))
            .with_no_client_auth();
        // Resuming would skip both the certificate check and the question of
        // whether the site wants a client certificate.
        config.resumption = Resumption::disabled();
        Ok(Self(config))
    }

    /// Completes a handshake, or says why this site should not be decrypted.
    pub async fn secure(
        &self,
        host: &str,
        stream: TcpStream,
        alpn: Vec<Vec<u8>>,
    ) -> Result<TlsStream<TcpStream>, &'static str> {
        let name = ServerName::try_from(bare(host).to_owned()).map_err(|_| "unusable name")?;
        let asked = Arc::new(WasAsked::default());
        let mut config = self.0.clone();
        config.alpn_protocols = alpn;
        config.client_auth_cert_resolver = asked.clone();
        let secured = TlsConnector::from(Arc::new(config)).connect(name, stream).await;
        if asked.0.load(Relaxed) {
            return Err("wants a client certificate");
        }
        secured.map_err(|error| {
            match error.get_ref().and_then(|error| error.downcast_ref::<rustls::Error>()) {
                Some(rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)) => {
                    "not a key Chrome expects"
                }
                Some(rustls::Error::InvalidCertificate(_)) => "certificate refused",
                _ => "handshake failed",
            }
        })
    }
}

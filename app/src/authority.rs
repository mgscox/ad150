//! The certificate authority made on this machine, for this machine.
//!
//! Until an installer exists the key is a file only this user can read, and
//! nothing trusts it. PRD S1 wants it in the system keystore, non-exportable.

use crate::platform::create_private_file;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SerialNumber,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{
    error::Error,
    fs, io,
    io::Write,
    path::Path,
    time::{Duration, SystemTime},
};
use tokio_rustls::rustls::{ServerConfig, crypto::aws_lc_rs};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: CertificateDer<'static>,
    /// Shared by every site certificate. It never leaves this process.
    site_key: KeyPair,
}

fn valid_for(params: &mut CertificateParams, days: u32) {
    let now = SystemTime::now();
    // A little in the past, in case the clock is put back.
    params.not_before = (now - DAY).into();
    params.not_after = (now + DAY * days).into();
}

fn serial() -> Result<SerialNumber> {
    let mut bytes = [0u8; 16];
    aws_lc_rs::default_provider().secure_random.fill(&mut bytes).map_err(|_| "no randomness")?;
    bytes[0] &= 0x7f; // Serial numbers are positive.
    Ok(SerialNumber::from_slice(&bytes))
}

fn create_root() -> Result<(String, String)> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, "ad150 local root");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.serial_number = Some(serial()?);
    valid_for(&mut params, 3650);
    Ok((params.self_signed(&key)?.pem(), key.serialize_pem()))
}

impl Authority {
    /// Uses the root in `dir`, making one the first time.
    pub fn open(dir: &Path) -> Result<Self> {
        let (certificate, key) = (dir.join("root.pem"), dir.join("root-key.pem"));
        if !key.try_exists()? {
            let (certificate_pem, key_pem) = create_root()?;
            // The key goes last: its presence means the pair is complete.
            fs::write(&certificate, certificate_pem)?;
            let partial = dir.join("root-key.partial");
            match fs::remove_file(&partial) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
            let mut file = create_private_file(&partial)?;
            file.write_all(key_pem.as_bytes())?;
            file.sync_all()?;
            fs::rename(partial, &key)?;
        }
        let key = KeyPair::from_pem(&fs::read_to_string(key)?)?;
        let root = CertificateDer::from_pem_file(certificate)?;
        Ok(Self { issuer: Issuer::from_ca_cert_der(&root, key)?, root, site_key: KeyPair::generate()? })
    }

    /// Server settings that present a certificate for `host` and nothing else.
    /// A single name also stops Chrome sharing one connection between sites.
    pub fn impersonate(&self, host: &str, alpn: Option<Vec<u8>>) -> Result<ServerConfig> {
        let mut params = CertificateParams::new(vec![bare(host).to_owned()])?;
        params.distinguished_name.push(DnType::CommonName, "ad150");
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        params.serial_number = Some(serial()?);
        valid_for(&mut params, 30);
        let certificate: CertificateDer = params.signed_by(&self.site_key, &self.issuer)?.into();
        let key = PrivateKeyDer::Pkcs8(self.site_key.serialize_der().into());
        let mut config = ServerConfig::builder_with_provider(aws_lc_rs::default_provider().into())
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            // The root is not needed once installed. Tests, which must not install
            // it, have Chrome recognise it here instead.
            .with_single_cert(vec![certificate, self.root.clone()], key)?;
        config.alpn_protocols = alpn.into_iter().collect();
        Ok(config)
    }
}

/// An IPv6 address without the brackets URLs put round it.
pub fn bare(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

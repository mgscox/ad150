//! The certificate authority made on this machine, for this machine.
//!
//! The Mac and Windows apps keep the key in the system's keystore, which signs with it and never
//! gives it up (PRD S1). `ad150-app`, which is for development, has it in a file only this user can read.

use crate::platform::create_private_file;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, PublicKeyData, SerialNumber, SignatureAlgorithm, SigningKey,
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
use x509_parser::prelude::{FromDer, X509Certificate};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The root's key, which may be somewhere that signs but never gives it up.
pub struct RootKey {
    /// The public half.
    public: Vec<u8>,
    algorithm: &'static SignatureAlgorithm,
    sign: Box<Sign>,
}

/// Signs a message, giving DER.
type Sign = dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync;

impl RootKey {
    /// A P-256 key: `public` is an uncompressed point, and `sign` hashes with SHA-256.
    pub fn new(public: Vec<u8>, sign: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync + 'static) -> Self {
        Self { public, algorithm: &PKCS_ECDSA_P256_SHA256, sign: Box::new(sign) }
    }
}

impl From<KeyPair> for RootKey {
    fn from(key: KeyPair) -> Self {
        Self {
            public: key.der_bytes().to_vec(),
            algorithm: key.algorithm(),
            sign: Box::new(move |message| key.sign(message).ok()),
        }
    }
}

impl PublicKeyData for RootKey {
    fn der_bytes(&self) -> &[u8] {
        &self.public
    }

    fn algorithm(&self) -> &'static SignatureAlgorithm {
        self.algorithm
    }
}

impl SigningKey for RootKey {
    fn sign(&self, message: &[u8]) -> std::result::Result<Vec<u8>, rcgen::Error> {
        (self.sign)(message).ok_or(rcgen::Error::RemoteKeyError)
    }
}

pub struct Authority {
    issuer: Issuer<'static, RootKey>,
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

fn create_root(key: &impl SigningKey) -> Result<String> {
    let mut params = CertificateParams::default();
    params.distinguished_name.push(DnType::CommonName, "ad150 local root");
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.serial_number = Some(serial()?);
    valid_for(&mut params, 3650);
    Ok(params.self_signed(key)?.pem())
}

impl Authority {
    /// Uses the root in `dir`, making one the first time.
    pub fn open(dir: &Path) -> Result<Self> {
        let (certificate, key) = (dir.join("root.pem"), dir.join("root-key.pem"));
        if !key.try_exists()? {
            let new = KeyPair::generate()?;
            // The key goes last: its presence means the pair is complete.
            fs::write(&certificate, create_root(&new)?)?;
            let partial = dir.join("root-key.partial");
            match fs::remove_file(&partial) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
            let mut file = create_private_file(&partial)?;
            file.write_all(new.serialize_pem().as_bytes())?;
            file.sync_all()?;
            fs::rename(partial, &key)?;
        }
        let key = KeyPair::from_pem(&fs::read_to_string(key)?)?;
        Self::new(CertificateDer::from_pem_file(certificate)?, key.into())
    }

    /// Uses the root in `dir` that belongs to `key`, making one if there is none.
    pub fn with_key(dir: &Path, key: RootKey) -> Result<Self> {
        let path = dir.join("root.pem");
        let belongs = |root: &CertificateDer| {
            X509Certificate::from_der(root)
                .is_ok_and(|(_, root)| *root.public_key().subject_public_key.data == key.public)
        };
        let root = match CertificateDer::from_pem_file(&path) {
            Ok(root) if belongs(&root) => root,
            _ => {
                let partial = dir.join("root.partial");
                fs::write(&partial, create_root(&key)?)?;
                fs::rename(partial, &path)?;
                CertificateDer::from_pem_file(path)?
            }
        };
        Self::new(root, key)
    }

    fn new(root: CertificateDer<'static>, key: RootKey) -> Result<Self> {
        Ok(Self { issuer: Issuer::from_ca_cert_der(&root, key)?, root, site_key: KeyPair::generate()? })
    }

    /// The certificate to trust, as DER.
    pub fn root(&self) -> &[u8] {
        &self.root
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_root_only_while_its_key_is_the_same() {
        let dir = std::env::temp_dir().join(format!("ad150-authority-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let (one, two) =
            (KeyPair::generate().unwrap().serialize_pem(), KeyPair::generate().unwrap().serialize_pem());
        let open = |key: &str| Authority::with_key(&dir, KeyPair::from_pem(key).unwrap().into()).unwrap();
        let first = open(&one);
        assert_eq!(first.root, open(&one).root);
        assert_ne!(first.root, open(&two).root);
        assert!(!dir.join("root-key.pem").exists());
        first.impersonate("one.test", None).unwrap();
        let (_, root) = X509Certificate::from_der(&first.root).unwrap();
        root.verify_signature(None).unwrap();

        let locked = RootKey::new(KeyPair::from_pem(&two).unwrap().der_bytes().to_vec(), |_| None);
        assert!(Authority::with_key(&dir, locked).unwrap().impersonate("one.test", None).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

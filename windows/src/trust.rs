//! Trusting this PC's certificate, for this user only. Chrome and Edge go by the same store.

use crate::wide;
use std::{io, ptr::null_mut};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_FIND_EXISTING, CERT_FIND_SUBJECT_STR_W, CERT_STORE_ADD_USE_EXISTING,
    CERT_STORE_PROV_SYSTEM_W, CERT_SYSTEM_STORE_CURRENT_USER, CertAddEncodedCertificateToStore,
    CertCloseStore, CertCreateCertificateContext, CertDeleteCertificateFromStore, CertFindCertificateInStore,
    CertFreeCertificateContext, CertOpenStore, HCERTSTORE, X509_ASN_ENCODING,
};

/// What `app/src/authority.rs` calls each certificate it makes.
const SUBJECT: &str = "ad150 local root";

/// One of this user's certificate stores, by name: `Root` but for tests.
#[derive(Clone)]
pub struct Roots(pub String);

struct Open(HCERTSTORE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this is the only place that closes it.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

impl Open {
    fn find(&self, kind: u32, what: *const core::ffi::c_void) -> *mut CERT_CONTEXT {
        // SAFETY: the caller has `what` fit `kind`.
        unsafe { CertFindCertificateInStore(self.0, X509_ASN_ENCODING, 0, kind, what, null_mut()) }
    }
}

impl Roots {
    fn open(&self) -> io::Result<Open> {
        let name = wide(&self.0);
        // SAFETY: `name` ends in a zero, as this kind of store wants.
        let store = unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                0,
                0,
                CERT_SYSTEM_STORE_CURRENT_USER,
                name.as_ptr().cast(),
            )
        };
        if store.is_null() { Err(io::Error::last_os_error()) } else { Ok(Open(store)) }
    }

    pub fn trusts(&self, certificate: &[u8]) -> io::Result<bool> {
        let store = self.open()?;
        // SAFETY: the length is that of `certificate`, and each context is freed once.
        unsafe {
            let wanted = CertCreateCertificateContext(
                X509_ASN_ENCODING,
                certificate.as_ptr(),
                certificate.len() as u32,
            );
            if wanted.is_null() {
                return Err(io::Error::last_os_error());
            }
            let found = store.find(CERT_FIND_EXISTING, wanted.cast());
            CertFreeCertificateContext(wanted);
            CertFreeCertificateContext(found);
            Ok(!found.is_null())
        }
    }

    /// Windows asks the user first, and this waits for the answer. If that is no, the error is
    /// `ERROR_CANCELLED`.
    pub fn trust(&self, certificate: &[u8]) -> io::Result<()> {
        let store = self.open()?;
        // SAFETY: the length is that of `certificate`.
        let was_added = unsafe {
            CertAddEncodedCertificateToStore(
                store.0,
                X509_ASN_ENCODING,
                certificate.as_ptr(),
                certificate.len() as u32,
                CERT_STORE_ADD_USE_EXISTING,
                null_mut(),
            )
        };
        if was_added == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Whether there is a certificate that ad150 made, on this PC now or before.
    pub fn has_any(&self) -> io::Result<bool> {
        let (store, subject) = (self.open()?, wide(SUBJECT));
        let found = store.find(CERT_FIND_SUBJECT_STR_W, subject.as_ptr().cast());
        // SAFETY: it is freed once. Null does no harm.
        unsafe { CertFreeCertificateContext(found) };
        Ok(!found.is_null())
    }

    /// Takes away every certificate that ad150 has made here, such as one from before its folder
    /// was deleted. Windows asks the user about each.
    pub fn remove(&self) -> io::Result<()> {
        let store = self.open()?;
        let subject = wide(SUBJECT);
        loop {
            let found = store.find(CERT_FIND_SUBJECT_STR_W, subject.as_ptr().cast());
            if found.is_null() {
                return Ok(());
            }
            // SAFETY: it was just found, and this frees it whatever happens.
            if unsafe { CertDeleteCertificateFromStore(found) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ad150::{authority::Authority, platform};
    use windows_sys::Win32::Security::Cryptography::{CERT_STORE_DELETE_FLAG, CertUnregisterSystemStore};

    /// A store that Windows trusts nothing in, and so asks nobody about.
    pub struct Test(pub Roots);

    impl Test {
        pub fn new(name: &str) -> Self {
            Self(Roots(format!("ad150-test-{name}-{}", std::process::id())))
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let flags = CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_DELETE_FLAG;
            unsafe { CertUnregisterSystemStore(wide(&self.0.0).as_ptr().cast(), flags) };
        }
    }

    #[test]
    fn trusts_a_certificate_and_takes_that_back() {
        let store = Test::new("trust");
        let dir = std::env::temp_dir().join(format!("ad150-trust-{}", std::process::id()));
        let make = |name: &str| {
            let dir = dir.join(name);
            platform::create_private_dir(&dir).unwrap();
            Authority::open(&dir).unwrap().root().to_vec()
        };
        let (old, new) = (make("old"), make("new"));
        assert!(!store.0.trusts(&new).unwrap());
        store.0.remove().unwrap();
        store.0.trust(&new).unwrap();
        store.0.trust(&new).unwrap();
        assert!(store.0.trusts(&new).unwrap() && !store.0.trusts(&old).unwrap());
        store.0.trust(&old).unwrap();
        assert!(store.0.has_any().unwrap());
        store.0.remove().unwrap();
        assert!(!store.0.has_any().unwrap());
        assert!(!store.0.trusts(&new).unwrap() && !store.0.trusts(&old).unwrap());
        assert!(store.0.trust(b"no certificate").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

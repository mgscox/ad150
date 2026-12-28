//! The key that signs this PC's certificates, in Windows' own keystore. Windows signs with it when
//! asked, and does not give it to anyone, this app included.
//!
//! Another program of the same user can still ask Windows to sign with it. What it cannot do is take
//! the key along, to use later or elsewhere.

use crate::wide;
use ad150::authority::RootKey;
use std::{
    io,
    ptr::{null, null_mut},
    sync::Mutex,
};
use windows_sys::Win32::{
    Foundation::NTE_BAD_KEYSET,
    Security::Cryptography::{
        BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_SHA256_ALG_HANDLE, BCryptHash,
        MS_KEY_STORAGE_PROVIDER, NCRYPT_ECDSA_P256_ALGORITHM, NCRYPT_EXPORT_POLICY_PROPERTY,
        NCRYPT_SILENT_FLAG, NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
        NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty, NCryptSignHash,
    },
};

/// A key in this user's part of the keystore, by name.
#[derive(Clone)]
pub struct Key(pub String);

/// Something open in the keystore: the keystore itself, or a key.
struct Open(usize);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this is the only place that closes it, but for `Key::delete`, which forgets it.
        unsafe { NCryptFreeObject(self.0) };
    }
}

fn check(status: i32) -> io::Result<()> {
    if status == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(status)) }
}

fn keystore() -> io::Result<Open> {
    let mut store = 0;
    // SAFETY: the name ends in a zero, and there is somewhere for the result.
    check(unsafe { NCryptOpenStorageProvider(&mut store, MS_KEY_STORAGE_PROVIDER, 0) })?;
    Ok(Open(store))
}

impl Key {
    fn find(&self) -> io::Result<Option<Open>> {
        let (store, name, mut key) = (keystore()?, wide(&self.0), 0);
        // SAFETY: the name ends in a zero, and there is somewhere for the result.
        match unsafe { NCryptOpenKey(store.0, &mut key, name.as_ptr(), 0, NCRYPT_SILENT_FLAG) } {
            NTE_BAD_KEYSET => Ok(None),
            status => check(status).map(|()| Some(Open(key))),
        }
    }

    fn make(&self) -> io::Result<Open> {
        let (store, name, mut key) = (keystore()?, wide(&self.0), 0);
        // SAFETY: the names end in a zero, and the length given is that of the number.
        unsafe {
            let algorithm = NCRYPT_ECDSA_P256_ALGORITHM;
            check(NCryptCreatePersistedKey(store.0, &mut key, algorithm, name.as_ptr(), 0, 0))?;
            let key = Open(key);
            // Not at all. That is the default too, but it matters too much to leave to it.
            let may_leave = 0u32.to_le_bytes();
            check(NCryptSetProperty(key.0, NCRYPT_EXPORT_POLICY_PROPERTY, may_leave.as_ptr(), 4, 0))?;
            check(NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG))?;
            Ok(key)
        }
    }

    pub fn exists(&self) -> bool {
        self.find().is_ok_and(|key| key.is_some())
    }

    /// None if there is no such key.
    pub fn open(&self) -> io::Result<Option<RootKey>> {
        self.find()?.map(root_key).transpose()
    }

    pub fn open_or_make(&self) -> io::Result<RootKey> {
        root_key(match self.find()? {
            Some(key) => key,
            None => self.make()?,
        })
    }

    /// For ever. One that is not there needs no deleting.
    pub fn delete(&self) -> io::Result<()> {
        let Some(key) = self.find()? else { return Ok(()) };
        // SAFETY: it is open, and this closes it too.
        check(unsafe { NCryptDeleteKey(key.0, NCRYPT_SILENT_FLAG) })?;
        std::mem::forget(key);
        Ok(())
    }
}

fn root_key(key: Open) -> io::Result<RootKey> {
    let point = public_half(&key)?;
    // Nothing says that one key may be used from several threads at once.
    let key = Mutex::new(key);
    Ok(RootKey::new(point, move |message| key.lock().ok().and_then(|key| sign(&key, message))))
}

/// As an uncompressed point: a 4, then both coordinates.
fn public_half(key: &Open) -> io::Result<Vec<u8>> {
    // What kind it is, how long each coordinate is, and the two of them.
    let (mut blob, mut length) = ([0u8; 72], 0);
    // SAFETY: the length given is that of `blob`.
    check(unsafe {
        NCryptExportKey(
            key.0,
            0,
            BCRYPT_ECCPUBLIC_BLOB,
            null(),
            blob.as_mut_ptr(),
            blob.len() as u32,
            &mut length,
            NCRYPT_SILENT_FLAG,
        )
    })?;
    let number = |at: usize| u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
    if length != 72 || number(0) != BCRYPT_ECDSA_PUBLIC_P256_MAGIC || number(4) != 32 {
        return Err(io::Error::other("ad150’s key is of another kind"));
    }
    Ok([&[4], &blob[8..]].concat())
}

fn sign(key: &Open, message: &[u8]) -> Option<Vec<u8>> {
    let (mut hash, mut signature, mut length) = ([0u8; 32], [0u8; 64], 0);
    // SAFETY: the lengths given are those of what they come with.
    unsafe {
        let (from, size) = (message.as_ptr(), u32::try_from(message.len()).ok()?);
        let status = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, null_mut(), 0, from, size, hash.as_mut_ptr(), 32);
        if status != 0 {
            return None;
        }
        check(NCryptSignHash(
            key.0,
            null(),
            hash.as_ptr(),
            32,
            signature.as_mut_ptr(),
            64,
            &mut length,
            NCRYPT_SILENT_FLAG,
        ))
        .ok()?;
    }
    (length == 64).then(|| as_der(&signature))
}

/// A signature is two numbers. Windows gives them one after the other, 32 bytes each. Certificates
/// have them as DER.
fn as_der(signature: &[u8; 64]) -> Vec<u8> {
    let number = |bytes: &[u8]| {
        let start = bytes.iter().position(|byte| *byte != 0).unwrap_or(bytes.len() - 1);
        let mut digits = bytes[start..].to_vec();
        // Without this, it would count as negative.
        if digits[0] & 0x80 != 0 {
            digits.insert(0, 0);
        }
        [vec![2, digits.len() as u8], digits].concat()
    };
    let both = [number(&signature[..32]), number(&signature[32..])].concat();
    [vec![0x30, both.len() as u8], both].concat()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ad150::{authority::Authority, platform};
    use std::process::Command;

    /// A key that goes when the test ends.
    pub struct Test(pub Key);

    impl Test {
        pub fn new(name: &str) -> Self {
            Self(Key(format!("ad150-test-{name}-{}", std::process::id())))
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = self.0.delete();
        }
    }

    #[test]
    fn writes_signatures_as_certificates_have_them() {
        let mut signature = [0; 64];
        signature[31] = 5;
        signature[32] = 0x80;
        let der = as_der(&signature);
        assert_eq!(der[..8], [0x30, 3 + 35, 2, 1, 5, 2, 33, 0]);
        assert_eq!((der[8], der.len()), (0x80, 40));
        assert_eq!(as_der(&[0; 64]), [0x30, 6, 2, 1, 0, 2, 1, 0]);
    }

    #[test]
    fn signs_certificates_that_windows_accepts_and_is_gone_when_deleted() {
        let key = Test::new("key");
        let dir = std::env::temp_dir().join(format!("ad150-key-{}", std::process::id()));
        platform::create_private_dir(&dir).unwrap();
        assert!(!key.0.exists() && key.0.open().unwrap().is_none());
        key.0.delete().unwrap();

        let made = Authority::with_key(&dir, key.0.open_or_make().unwrap()).unwrap();
        assert!(key.0.exists());
        let again = Authority::with_key(&dir, key.0.open().unwrap().unwrap()).unwrap();
        assert_eq!(made.root(), again.root());
        // Many, as about half of all numbers need the extra zero.
        for _ in 0..50 {
            again.impersonate("site.test", None).unwrap();
        }
        // Windows checks the root's signature on itself.
        std::fs::write(dir.join("root.cer"), made.root()).unwrap();
        let checked = Command::new("certutil").arg("-verify").arg(dir.join("root.cer")).output().unwrap();
        let said = String::from_utf8_lossy(&checked.stdout).into_owned();
        assert!(said.contains("CERT_TRUST_IS_UNTRUSTED_ROOT"), "{said}");
        assert!(!said.contains("CERT_TRUST_IS_NOT_SIGNATURE_VALID"), "{said}");

        key.0.delete().unwrap();
        assert!(!key.0.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn never_leaves_the_keystore() {
        use windows_sys::Win32::Security::Cryptography::{
            BCRYPT_ECCPRIVATE_BLOB, NCRYPT_ALLOW_PLAINTEXT_EXPORT_FLAG, NCRYPT_PKCS8_PRIVATE_KEY_BLOB,
        };
        let key = Test::new("stays");
        key.0.open_or_make().unwrap();
        let open = key.0.find().unwrap().unwrap();
        // Asking for more later does not help.
        let more = NCRYPT_ALLOW_PLAINTEXT_EXPORT_FLAG.to_le_bytes();
        unsafe { NCryptSetProperty(open.0, NCRYPT_EXPORT_POLICY_PROPERTY, more.as_ptr(), 4, 0) };
        for kind in [BCRYPT_ECCPRIVATE_BLOB, NCRYPT_PKCS8_PRIVATE_KEY_BLOB] {
            let (mut blob, mut length) = ([0u8; 512], 0);
            let status =
                unsafe { NCryptExportKey(open.0, 0, kind, null(), blob.as_mut_ptr(), 512, &mut length, 0) };
            assert_ne!(status, 0);
        }
    }

    /// `cargo test --release -p ad150-windows -- --ignored --nocapture how_long`
    #[test]
    #[ignore = "it measures, and checks nothing"]
    fn how_long_a_certificate_takes() {
        let key = Test::new("time");
        let dir = std::env::temp_dir().join(format!("ad150-time-{}", std::process::id()));
        platform::create_private_dir(&dir).unwrap();
        let authority = Authority::with_key(&dir, key.0.open_or_make().unwrap()).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..200 {
            authority.impersonate("site.test", None).unwrap();
        }
        println!("{:?} for each certificate", start.elapsed() / 200);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

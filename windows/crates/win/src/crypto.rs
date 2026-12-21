//! Password encryption with Windows' own cryptography (CNG, `bcrypt.dll`): PBKDF2-HMAC-SHA256
//! for the key, AES-256-GCM for the data, the system's random numbers, and Unicode NFC so a
//! password reads the same however its accents were typed. Drawer's `.drawer` export files
//! use them, the same way the Mac app does with CryptoKit.

use windows::Win32::Foundation::{NTSTATUS, STATUS_AUTH_TAG_MISMATCH};
use windows::Win32::Globalization::{NormalizationC, NormalizeString};
use windows::Win32::Security::Cryptography::{
    BCRYPT_AES_ALGORITHM, BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE_HMAC_FLAG, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO, BCRYPT_CHAIN_MODE_GCM, BCRYPT_CHAINING_MODE,
    BCRYPT_FLAGS, BCRYPT_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCRYPT_SHA256_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    BCryptCloseAlgorithmProvider, BCryptDecrypt, BCryptDeriveKeyPBKDF2, BCryptDestroyKey, BCryptEncrypt, BCryptGenRandom, BCryptGenerateSymmetricKey,
    BCryptOpenAlgorithmProvider, BCryptSetProperty,
};
use windows::core::PCWSTR;

/// GCM's tag, in bytes.
pub const TAG_LEN: usize = 16;
/// GCM's nonce, in bytes.
pub const NONCE_LEN: usize = 12;

/// Why opening sealed data failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The key is wrong, or the data or what's authenticated with it was changed.
    Mismatch,
    Failed(String),
}

fn check(status: NTSTATUS, what: &str) -> Result<(), String> {
    if status.is_ok() { Ok(()) } else { Err(format!("{what} failed (0x{:08X})", status.0 as u32)) }
}

/// An algorithm provider, closed when dropped.
struct Provider(BCRYPT_ALG_HANDLE);

impl Provider {
    fn open(algorithm: PCWSTR, flags: BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS) -> Result<Provider, String> {
        let mut handle = BCRYPT_ALG_HANDLE::default();
        check(unsafe { BCryptOpenAlgorithmProvider(&mut handle, algorithm, PCWSTR::null(), flags) }, "opening the algorithm")?;
        Ok(Provider(handle))
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}

/// A key, destroyed when dropped.
struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}

/// `len` random bytes from the system's generator.
pub fn random(len: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; len];
    check(unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }, "making random bytes")?;
    Ok(bytes)
}

/// `text` in Unicode normalization form C (an accent and its letter as one character).
pub fn nfc(text: &str) -> String {
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return String::new();
    }
    // The first call says how much room it needs (an estimate); a second fills it.
    let needed = unsafe { NormalizeString(NormalizationC, &wide, None) };
    if needed <= 0 {
        return text.to_string();
    }
    let mut out = vec![0u16; needed as usize];
    let len = unsafe { NormalizeString(NormalizationC, &wide, Some(&mut out)) };
    if len <= 0 {
        return text.to_string();
    }
    String::from_utf16_lossy(&out[..len as usize])
}

/// A 32-byte key from `password` (as given: normalize it first), `salt` and `rounds` of
/// PBKDF2-HMAC-SHA256.
pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32) -> Result<[u8; 32], String> {
    let hmac = Provider::open(BCRYPT_SHA256_ALGORITHM, BCRYPT_ALG_HANDLE_HMAC_FLAG)?;
    let mut key = [0u8; 32];
    // An empty password is passed as no bytes at all.
    let password = (!password.is_empty()).then_some(password);
    check(unsafe { BCryptDeriveKeyPBKDF2(hmac.0, password, Some(salt), rounds as u64, &mut key, 0) }, "deriving the key")?;
    Ok(key)
}

fn aes_gcm_key(key: &[u8; 32]) -> Result<(Provider, Key), String> {
    let aes = Provider::open(BCRYPT_AES_ALGORITHM, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0))?;
    let mode: Vec<u8> = unsafe { BCRYPT_CHAIN_MODE_GCM.as_wide() }.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()).collect();
    check(unsafe { BCryptSetProperty(BCRYPT_HANDLE(aes.0.0), BCRYPT_CHAINING_MODE, &mode, 0) }, "choosing GCM")?;
    let mut handle = BCRYPT_KEY_HANDLE::default();
    check(unsafe { BCryptGenerateSymmetricKey(aes.0, &mut handle, None, key, 0) }, "making the key")?;
    Ok((aes, Key(handle)))
}

fn mode_info(nonce: &[u8; NONCE_LEN], aad: &[u8], tag: &mut [u8; TAG_LEN]) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: 1,
        pbNonce: nonce.as_ptr() as *mut u8,
        cbNonce: NONCE_LEN as u32,
        pbAuthData: if aad.is_empty() { std::ptr::null_mut() } else { aad.as_ptr() as *mut u8 },
        cbAuthData: aad.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: TAG_LEN as u32,
        ..Default::default()
    }
}

/// AES-256-GCM: `plain` sealed with `key` and `nonce`, `aad` authenticated too. Returns the
/// ciphertext followed by the tag (as CryptoKit's `combined` has them after the nonce).
pub fn aes_gcm_seal(key: &[u8; 32], nonce: &[u8; NONCE_LEN], aad: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    let (_aes, key) = aes_gcm_key(key)?;
    let mut tag = [0u8; TAG_LEN];
    let info = mode_info(nonce, aad, &mut tag);
    let mut out = vec![0u8; plain.len()];
    let mut written = 0u32;
    let input = (!plain.is_empty()).then_some(plain);
    let output = (!plain.is_empty()).then_some(out.as_mut_slice());
    check(
        unsafe { BCryptEncrypt(key.0, input, Some(&info as *const _ as *const _), None, output, &mut written, BCRYPT_FLAGS(0)) },
        "encrypting",
    )?;
    out.truncate(written as usize);
    out.extend_from_slice(&tag);
    Ok(out)
}

/// Opens what [`aes_gcm_seal`] made (`sealed`: ciphertext, then the tag).
pub fn aes_gcm_open(key: &[u8; 32], nonce: &[u8; NONCE_LEN], aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
    if sealed.len() < TAG_LEN {
        return Err(OpenError::Mismatch);
    }
    let (cipher, tag) = sealed.split_at(sealed.len() - TAG_LEN);
    let mut tag: [u8; TAG_LEN] = tag.try_into().expect("tag length");
    let (_aes, key) = aes_gcm_key(key).map_err(OpenError::Failed)?;
    let info = mode_info(nonce, aad, &mut tag);
    let mut out = vec![0u8; cipher.len()];
    let mut written = 0u32;
    let input = (!cipher.is_empty()).then_some(cipher);
    let output = (!cipher.is_empty()).then_some(out.as_mut_slice());
    let status = unsafe { BCryptDecrypt(key.0, input, Some(&info as *const _ as *const _), None, output, &mut written, BCRYPT_FLAGS(0)) };
    if status == STATUS_AUTH_TAG_MISMATCH {
        return Err(OpenError::Mismatch);
    }
    check(status, "decrypting").map_err(OpenError::Failed)?;
    out.truncate(written as usize);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn pbkdf2_matches_the_published_vectors() {
        // RFC 7914 §11 (PBKDF2-HMAC-SHA256, 64 bytes: the first 32 here).
        assert_eq!(hex(&pbkdf2_sha256(b"passwd", b"salt", 1).unwrap()), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
        assert_eq!(hex(&pbkdf2_sha256(b"password", b"salt", 4096).unwrap()), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
    }

    #[test]
    fn aes_gcm_matches_a_published_vector_and_catches_changes() {
        // NIST GCM test case 16 (AES-256, 60-byte text, 20 bytes authenticated).
        let key: [u8; 32] = from_hex("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308").try_into().unwrap();
        let nonce: [u8; 12] = from_hex("cafebabefacedbaddecaf888").try_into().unwrap();
        let plain = from_hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
        let aad = from_hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
        let sealed = aes_gcm_seal(&key, &nonce, &aad, &plain).unwrap();
        assert_eq!(
            hex(&sealed),
            "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662\
             76fc6ece0f4e1768cddf8853bb2d551b"
        );
        assert_eq!(aes_gcm_open(&key, &nonce, &aad, &sealed).unwrap(), plain);
        let mut changed = sealed.clone();
        changed[3] ^= 1;
        assert_eq!(aes_gcm_open(&key, &nonce, &aad, &changed), Err(OpenError::Mismatch));
        assert_eq!(aes_gcm_open(&key, &nonce, b"other", &sealed), Err(OpenError::Mismatch));
        assert_eq!(aes_gcm_open(&key, &nonce, &aad, &sealed[..10]), Err(OpenError::Mismatch));
    }

    #[test]
    fn random_and_nfc() {
        let (a, b) = (random(16).unwrap(), random(16).unwrap());
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
        assert_eq!(nfc("cafe\u{301} 密码"), "café 密码");
        assert_eq!(nfc("café"), "café");
        assert_eq!(nfc(""), "");
    }

    fn from_hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
}

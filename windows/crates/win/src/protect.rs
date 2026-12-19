//! Encrypting data for the signed-in Windows user (DPAPI, `CryptProtectData`). Only the same
//! user on the same PC can decrypt it (unless their account has a roaming key), so a copy of
//! the file on its own is unreadable. No key to manage: Windows keeps it with the account.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

/// Mixed into every encryption: data protected by another app with DPAPI doesn't decrypt as
/// ours, and ours doesn't as theirs.
const ENTROPY: &[u8] = b"Drawer.Protect.v1";

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
}

/// Copies DPAPI's output and frees it.
fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: DPAPI returned `cbData` bytes at `pbData`, allocated with LocalAlloc.
    unsafe {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        bytes
    }
}

/// Encrypts `plain` for the current user.
pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    let entropy = blob(ENTROPY);
    // SAFETY: the input blobs point at live slices DPAPI only reads.
    unsafe { CryptProtectData(&blob(plain), None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
        .map_err(|e| format!("couldn't encrypt: {e}"))?;
    Ok(take(out))
}

/// Decrypts what [`protect`] made, for the same user.
pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    let entropy = blob(ENTROPY);
    // SAFETY: as in `protect`.
    unsafe { CryptUnprotectData(&blob(sealed), None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
        .map_err(|e| format!("couldn't decrypt: {e}"))?;
    Ok(take(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_hides_the_text() {
        let sealed = protect("secret 你好".as_bytes()).unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"secret"), "the plain text isn't in the output");
        assert_eq!(unprotect(&sealed).unwrap(), "secret 你好".as_bytes());
        assert_eq!(unprotect(&protect(b"").unwrap()).unwrap(), b"");
    }

    #[test]
    fn tampered_data_fails() {
        let mut sealed = protect(b"x").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0xFF;
        assert!(unprotect(&sealed).is_err());
    }
}

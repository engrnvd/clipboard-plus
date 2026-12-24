//! The few primitives sync needs, from Windows' own crypto library.

use std::{mem::zeroed, ptr::null, ptr::null_mut};
use windows_sys::Win32::Security::Cryptography::*;

pub const TAG: usize = 16;

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // SAFETY: the buffer is N bytes long.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            N as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    // Carrying on with predictable keys would be worse than stopping.
    assert!(status >= 0, "no random numbers");
    bytes
}

fn hash_with(flags: u32, secret: &[u8], data: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    unsafe {
        let mut algorithm = null_mut();
        let opened =
            BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_SHA256_ALGORITHM, null(), flags);
        assert!(opened >= 0);
        let status = BCryptHash(
            algorithm,
            // An empty slice's pointer dangles, which Windows refuses.
            if secret.is_empty() {
                null()
            } else {
                secret.as_ptr()
            },
            secret.len() as u32,
            data.as_ptr(),
            data.len() as u32,
            out.as_mut_ptr(),
            32,
        );
        BCryptCloseAlgorithmProvider(algorithm, 0);
        assert!(status >= 0);
    }
    out
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    hash_with(0, &[], data)
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    hash_with(BCRYPT_ALG_HANDLE_HMAC_FLAG, key, data)
}

/// AES-256-GCM in one direction. Each message uses the next counter as nonce.
pub struct Cipher {
    algorithm: BCRYPT_ALG_HANDLE,
    key: BCRYPT_KEY_HANDLE,
    counter: u64,
}

// SAFETY: the handles are not tied to the thread that made them, and every use
// needs `&mut self`.
unsafe impl Send for Cipher {}

impl Cipher {
    pub fn new(key: &[u8; 32]) -> Cipher {
        unsafe {
            let mut algorithm = null_mut();
            let mut handle = null_mut();
            assert!(
                BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_AES_ALGORITHM, null(), 0) >= 0
            );
            let mode = BCRYPT_CHAIN_MODE_GCM;
            let mut length = 0;
            while *mode.add(length) != 0 {
                length += 1;
            }
            assert!(
                BCryptSetProperty(
                    algorithm,
                    BCRYPT_CHAINING_MODE,
                    mode.cast(),
                    (length as u32 + 1) * 2,
                    0
                ) >= 0
            );
            assert!(
                BCryptGenerateSymmetricKey(
                    algorithm,
                    &mut handle,
                    null_mut(),
                    0,
                    key.as_ptr(),
                    32,
                    0
                ) >= 0
            );
            Cipher {
                algorithm,
                key: handle,
                counter: 0,
            }
        }
    }

    fn nonce(&mut self) -> [u8; 12] {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.counter.to_be_bytes());
        self.counter += 1;
        nonce
    }

    fn info(nonce: &mut [u8; 12], tag: &mut [u8; TAG]) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        let mut info: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO = unsafe { zeroed() };
        info.cbSize = size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32;
        info.dwInfoVersion = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION;
        info.pbNonce = nonce.as_mut_ptr();
        info.cbNonce = 12;
        info.pbTag = tag.as_mut_ptr();
        info.cbTag = TAG as u32;
        info
    }

    /// Returns the ciphertext followed by its tag.
    pub fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let mut nonce = self.nonce();
        let mut tag = [0; TAG];
        let info = Self::info(&mut nonce, &mut tag);
        let mut out = vec![0; plain.len()];
        let mut written = 0;
        let status = unsafe {
            BCryptEncrypt(
                self.key,
                plain.as_ptr(),
                plain.len() as u32,
                (&raw const info).cast(),
                null_mut(),
                0,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut written,
                0,
            )
        };
        assert!(status >= 0, "encryption failed");
        out.extend(tag);
        out
    }

    /// None if the data was not sealed with this key and counter.
    pub fn open(&mut self, sealed: &[u8]) -> Option<Vec<u8>> {
        let body = sealed.len().checked_sub(TAG)?;
        let mut nonce = self.nonce();
        let mut tag: [u8; TAG] = sealed[body..].try_into().ok()?;
        let info = Self::info(&mut nonce, &mut tag);
        let mut out = vec![0; body];
        let mut written = 0;
        let status = unsafe {
            BCryptDecrypt(
                self.key,
                sealed.as_ptr(),
                body as u32,
                (&raw const info).cast(),
                null_mut(),
                0,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut written,
                0,
            )
        };
        (status >= 0).then_some(out)
    }
}

impl Drop for Cipher {
    fn drop(&mut self) {
        unsafe {
            BCryptDestroyKey(self.key);
            BCryptCloseAlgorithmProvider(self.algorithm, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_sha256_vector() {
        assert_eq!(
            sha256(b"abc")[..8],
            [0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea]
        );
    }

    #[test]
    fn matches_the_published_hmac_vector() {
        // RFC 4231, test case 2.
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(mac[..8], [0x5b, 0xdc, 0xc1, 0x46, 0xbf, 0x60, 0x75, 0x4e]);
    }

    #[test]
    fn opens_only_what_was_sealed() {
        let key = random::<32>();
        let (mut a, mut b) = (Cipher::new(&key), Cipher::new(&key));
        let first = a.seal(b"hello");
        assert_eq!(b.open(&first).unwrap(), b"hello");
        let mut second = a.seal(b"again");
        second[0] ^= 1;
        assert!(b.open(&second).is_none());
        assert!(b.open(&first).is_none()); // replayed
        assert!(b.open(b"short").is_none());
    }
}

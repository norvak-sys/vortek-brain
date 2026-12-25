//! Adapted from sysguard/tests/j04/p256_verify.rs. Public SPKI only.
use sha2::{Digest, Sha256};
use std::io;
use windows_sys::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDestroyKey, BCryptImportKeyPair,
    BCryptOpenAlgorithmProvider, BCryptVerifySignature, BCRYPT_ALG_HANDLE, BCRYPT_ECCPUBLIC_BLOB,
    BCRYPT_ECDSA_P256_ALGORITHM, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_KEY_HANDLE,
};

/// Fixed SPKI prefix of a P-256 key: SEQUENCE, id-ecPublicKey, prime256v1.
pub(crate) const SPKI_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, 0x06, 0x08, 0x2A,
    0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

// ---------------------------------------------------------------- verifier

/// ECDSA P-256 with SHA-256 over the SPKI DER, IEEE P1363 signature.
pub(crate) fn verify(spki: &[u8], message: &[u8], signature: &[u8]) -> io::Result<bool> {
    if spki.len() != 91 || spki[..26] != SPKI_HEAD || spki[26] != 4 {
        return Err(io::Error::other("not a P-256 SPKI"));
    }
    let digest = Sha256::digest(message);
    let mut blob = [0u8; 72];
    blob[..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_ne_bytes());
    blob[4..8].copy_from_slice(&32u32.to_ne_bytes());
    blob[8..].copy_from_slice(&spki[27..]);
    let mut algorithm: BCRYPT_ALG_HANDLE = std::ptr::null_mut();
    // SAFETY: writable handle slot, fixed algorithm id, no implementation.
    let status = unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_ECDSA_P256_ALGORITHM,
            std::ptr::null(),
            0,
        )
    };
    if status < 0 {
        return Err(io::Error::other("ECDSA provider unavailable"));
    }
    let mut key_handle: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    // SAFETY: the blob is the 72-byte ECC public blob and stays alive for the call.
    let status = unsafe {
        BCryptImportKeyPair(
            algorithm,
            std::ptr::null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key_handle,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        )
    };
    if status < 0 {
        // SAFETY: provider handle from the call above, owned here.
        unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return Err(io::Error::other("public key rejected"));
    }
    // SAFETY: 32-byte digest and the signature slice stay alive for the call.
    let status = unsafe {
        BCryptVerifySignature(
            key_handle,
            std::ptr::null(),
            digest.as_ptr(),
            digest.len() as u32,
            signature.as_ptr(),
            signature.len() as u32,
            0,
        )
    };
    // SAFETY: both handles were created above and are released once.
    unsafe {
        BCryptDestroyKey(key_handle);
        BCryptCloseAlgorithmProvider(algorithm, 0);
    }
    Ok(status >= 0)
}

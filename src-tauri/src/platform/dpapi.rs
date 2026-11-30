//! Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) helper for oversized secrets.
//! Uses CurrentUser scope, `CRYPTPROTECT_UI_FORBIDDEN`, and application-specific entropy.

use std::ptr;

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

use crate::error::{X0uError, X0uResult};

const DPAPI_APP_ENTROPY: &[u8] = b"io.x0u.launcher.dpapi.v1";

pub fn dpapi_protect(plaintext: &[u8]) -> X0uResult<Vec<u8>> {
    if plaintext.is_empty() {
        return Err(X0uError::Validation(
            "DPAPI plaintext cannot be empty".into(),
        ));
    }

    let mut data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plaintext.len())
            .map_err(|_| X0uError::CredentialStore("secret too large for DPAPI".into()))?,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_APP_ENTROPY.len() as u32,
        pbData: DPAPI_APP_ENTROPY.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };

    // SAFETY: All input pointers remain valid for the synchronous call; output buffer
    // allocated by CryptProtectData is copied and freed via LocalFree.
    let ok = unsafe {
        CryptProtectData(
            &mut data_in,
            ptr::null(),
            &mut entropy,
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
    };

    if ok == 0 || data_out.pbData.is_null() {
        return Err(X0uError::CredentialStore(
            "Windows DPAPI CryptProtectData failed".into(),
        ));
    }

    let out = unsafe {
        let slice = std::slice::from_raw_parts(data_out.pbData, data_out.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(data_out.pbData as _);
        vec
    };

    Ok(out)
}

pub fn dpapi_unprotect(ciphertext: &[u8]) -> X0uResult<Vec<u8>> {
    if ciphertext.is_empty() {
        return Err(X0uError::CredentialStore(
            "DPAPI ciphertext is empty or corrupted".into(),
        ));
    }

    let mut data_in = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(ciphertext.len())
            .map_err(|_| X0uError::CredentialStore("DPAPI ciphertext too large".into()))?,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_APP_ENTROPY.len() as u32,
        pbData: DPAPI_APP_ENTROPY.as_ptr() as *mut u8,
    };
    let mut data_out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };

    // SAFETY: All input pointers remain valid for the synchronous call; output buffer
    // allocated by CryptUnprotectData is zeroized before LocalFree.
    let ok = unsafe {
        CryptUnprotectData(
            &mut data_in,
            ptr::null_mut(),
            &mut entropy,
            ptr::null_mut(),
            ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut data_out,
        )
    };

    if ok == 0 || data_out.pbData.is_null() {
        return Err(X0uError::CredentialStore(
            "Windows DPAPI CryptUnprotectData failed (corrupted data or wrong user)".into(),
        ));
    }

    let out = unsafe {
        let slice = std::slice::from_raw_parts_mut(data_out.pbData, data_out.cbData as usize);
        let vec = slice.to_vec();
        slice.fill(0);
        LocalFree(data_out.pbData as _);
        vec
    };

    Ok(out)
}

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

/// Runs a DPAPI function on `data` and copies its output. Empty data stays empty.
fn run_dpapi(
    data: &[u8],
    function: impl FnOnce(
        *const CRYPT_INTEGER_BLOB,
        *mut CRYPT_INTEGER_BLOB,
    ) -> windows::core::Result<()>,
) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    function(&input, &mut output).map_err(|e| e.to_string())?;
    unsafe {
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
        Ok(result)
    }
}

/// Encrypts bytes with Windows DPAPI (tied to the current Windows account).
pub fn encrypt_dpapi(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    run_dpapi(plaintext, |input, output| unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        CryptProtectData(input, PCWSTR::null(), None, None, None, flags, output)
    })
}

/// Decrypts bytes encrypted with [`encrypt_dpapi`].
pub fn decrypt_dpapi(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    run_dpapi(ciphertext, |input, output| unsafe {
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        CryptUnprotectData(input, None, None, None, None, flags, output)
    })
}

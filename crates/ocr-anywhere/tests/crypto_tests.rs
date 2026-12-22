use ocr_anywhere::history::crypto::{decrypt_dpapi, encrypt_dpapi};

#[test]
fn test_dpapi_roundtrip() {
    let text = "Texto en español: ñ, á, ü, ¿?, 1234-5678-ABCD".as_bytes();
    let encrypted = encrypt_dpapi(text).unwrap();
    assert_ne!(encrypted, text);
    assert_eq!(decrypt_dpapi(&encrypted).unwrap(), text);

    assert!(encrypt_dpapi(&[]).unwrap().is_empty());
    assert!(decrypt_dpapi(&[]).unwrap().is_empty());
}

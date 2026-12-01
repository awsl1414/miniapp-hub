//! 网页接口的 AES-128-CBC 载荷。
//!
//! 前端把这两个常量按 UTF-8 文本当作 16 字节密钥和 IV（`CryptoJS.enc.Utf8.parse`），
//! 不是十六进制字面量；按字节写死才能与浏览器产物互通。

use aws_lc_rs::{
    cipher::{
        AES_128, EncryptionContext, PaddedBlockDecryptingKey, PaddedBlockEncryptingKey,
        UnboundCipherKey,
    },
    iv::FixedLength,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};

const KEY: &[u8; 16] = b"5ECC5D62140EC099";
const IV: [u8; 16] = *b"E63EA892A702EEAA";

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("测速网页接口载荷加解密失败")]
pub(crate) struct CipherFailure;

/// 把参数对象加密成接口要求的 base64 密文。
pub(crate) fn encrypt(plaintext: &[u8]) -> Result<String, CipherFailure> {
    let key = UnboundCipherKey::new(&AES_128, KEY).map_err(|_| CipherFailure)?;
    let encrypting = PaddedBlockEncryptingKey::cbc_pkcs7(key).map_err(|_| CipherFailure)?;
    let mut buffer = plaintext.to_vec();
    encrypting
        .less_safe_encrypt(&mut buffer, EncryptionContext::Iv128(FixedLength::from(IV)))
        .map_err(|_| CipherFailure)?;
    Ok(STANDARD.encode(&buffer))
}

/// 解开响应 `data` 字段的 base64 密文。
pub(crate) fn decrypt(encoded: &str) -> Result<Vec<u8>, CipherFailure> {
    let ciphertext = STANDARD.decode(encoded).map_err(|_| CipherFailure)?;
    let key = UnboundCipherKey::new(&AES_128, KEY).map_err(|_| CipherFailure)?;
    let decrypting = PaddedBlockDecryptingKey::cbc_pkcs7(key).map_err(|_| CipherFailure)?;
    let mut buffer = ciphertext;
    let plaintext = decrypting
        .decrypt(
            &mut buffer,
            aws_lc_rs::cipher::DecryptionContext::Iv128(FixedLength::from(IV)),
        )
        .map_err(|_| CipherFailure)?;
    Ok(plaintext.to_vec())
}

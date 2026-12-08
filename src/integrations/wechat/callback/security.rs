use aws_lc_rs::{
    cipher::{AES_256, DecryptingKey, DecryptionContext, UnboundCipherKey},
    constant_time::verify_slices_are_equal,
    digest::{Context, Digest, SHA1_FOR_LEGACY_USE_ONLY},
    iv::FixedLength,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};

use super::{CallbackError, ConfigError, MAX_BODY_BYTES, query::SignedQuery};

const IV_BYTES: usize = 16;
const HEADER_BYTES: usize = 20;
const WECHAT_PADDING_BLOCK_BYTES: usize = 32;

pub(super) struct Security {
    token: String,
    cipher: DecryptingKey,
    iv: [u8; IV_BYTES],
}

impl Security {
    pub(super) fn new(token: &str, encoding_aes_key: &str) -> Result<Self, ConfigError> {
        if token.is_empty() || token.len() > 32 || !token.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err(ConfigError::Token);
        }
        if encoding_aes_key.len() != 43 {
            return Err(ConfigError::EncodingAesKey);
        }
        let key: [u8; 32] = STANDARD_NO_PAD
            .decode(encoding_aes_key)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(ConfigError::EncodingAesKey)?;
        let cipher = UnboundCipherKey::new(&AES_256, &key)
            .and_then(DecryptingKey::cbc)
            .map_err(|_| ConfigError::EncodingAesKey)?;
        let mut iv = [0; IV_BYTES];
        iv.copy_from_slice(&key[..IV_BYTES]);
        Ok(Self {
            token: token.to_owned(),
            cipher,
            iv,
        })
    }

    pub(super) fn verify(
        &self,
        signed: SignedQuery,
        encrypt: Option<&str>,
    ) -> Result<(), CallbackError> {
        let fields = [self.token.as_str(), &signed.timestamp, &signed.nonce];
        let expected = match encrypt {
            Some(encrypt) => signature([fields[0], fields[1], fields[2], encrypt]),
            None => signature(fields),
        };
        verify_slices_are_equal(expected.as_ref(), &signed.signature)
            .map_err(|_| CallbackError::Forbidden)
    }

    pub(super) fn decrypt(&self, encrypt: &str, app_id: &str) -> Result<Vec<u8>, CallbackError> {
        let mut frame = STANDARD
            .decode(encrypt)
            .map_err(|_| CallbackError::Malformed)?;
        if frame.len() > MAX_BODY_BYTES {
            return Err(CallbackError::LimitExceeded);
        }
        if frame.is_empty() || !frame.len().is_multiple_of(WECHAT_PADDING_BLOCK_BYTES) {
            return Err(CallbackError::Malformed);
        }
        // 微信按 32 字节填充，不能使用 AES-CBC 默认的 16 字节去填充。
        let context = DecryptionContext::Iv128(FixedLength::from(self.iv));
        let plaintext = self
            .cipher
            .decrypt(&mut frame, context)
            .map_err(|_| CallbackError::Malformed)?;
        let frame = unpad(plaintext)?;
        let length = frame
            .get(16..HEADER_BYTES)
            .ok_or(CallbackError::Malformed)?;
        let length =
            u32::from_be_bytes(length.try_into().map_err(|_| CallbackError::Malformed)?) as usize;
        if length > MAX_BODY_BYTES {
            return Err(CallbackError::LimitExceeded);
        }
        let end = HEADER_BYTES
            .checked_add(length)
            .ok_or(CallbackError::Malformed)?;
        let message = frame
            .get(HEADER_BYTES..end)
            .ok_or(CallbackError::Malformed)?;
        let recipient = &frame[end..];
        if recipient.is_empty() {
            return Err(CallbackError::Malformed);
        }
        verify_slices_are_equal(recipient, app_id.as_bytes())
            .map_err(|_| CallbackError::Forbidden)?;
        Ok(message.to_vec())
    }
}

pub(super) fn signature<const N: usize>(mut fields: [&str; N]) -> Digest {
    fields.sort_unstable();
    let mut digest = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    for field in fields {
        digest.update(field.as_bytes());
    }
    digest.finish()
}

fn unpad(frame: &[u8]) -> Result<&[u8], CallbackError> {
    let count = frame.last().copied().ok_or(CallbackError::Malformed)?;
    let count = usize::from(count);
    if !(1..=WECHAT_PADDING_BLOCK_BYTES).contains(&count) {
        return Err(CallbackError::Malformed);
    }
    let offset = frame
        .len()
        .checked_sub(count)
        .ok_or(CallbackError::Malformed)?;
    let (plaintext, padding) = frame.split_at(offset);
    let expected = [count as u8; WECHAT_PADDING_BLOCK_BYTES];
    verify_slices_are_equal(padding, &expected[..count]).map_err(|_| CallbackError::Malformed)?;
    Ok(plaintext)
}

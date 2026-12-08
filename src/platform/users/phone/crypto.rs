use std::collections::HashMap;

use aws_lc_rs::{
    aead::{AES_256_GCM_SIV, Aad, Nonce, RandomizedNonceKey},
    hmac,
};

use super::{BindingContext, PrivacyError, Result, SealedPhone};

pub(super) fn encryption_tag(
    app: crate::platform::applications::AppId,
    version: i32,
    bytes: &[u8; 32],
) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, bytes);
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(b"miniapp-hub/phone-encryption-key/v1\0");
    ctx.update(app.as_uuid().as_bytes());
    ctx.update(&version.to_be_bytes());
    let mut tag = [0; 32];
    tag.copy_from_slice(ctx.sign().as_ref());
    tag
}

pub(crate) struct PhoneKeys {
    current: i32,
    encryption: HashMap<i32, RandomizedNonceKey>,
    claims: hmac::Key,
}

impl PhoneKeys {
    /// 摘要键不跟随加密密钥轮换，否则重叠实例会为同一应用的同一码生成两个认领键。
    pub(crate) fn new(
        current: i32,
        encryption: &[(i32, [u8; 32])],
        claims: &[u8; 32],
    ) -> Result<Self> {
        let mut keys = HashMap::new();
        for (version, key) in encryption {
            if *version <= 0 || key == claims || keys.contains_key(version) {
                return Err(PrivacyError::Unavailable);
            }
            let key = RandomizedNonceKey::new(&AES_256_GCM_SIV, key)
                .map_err(|_| PrivacyError::Unavailable)?;
            keys.insert(*version, key);
        }
        if !keys.contains_key(&current) {
            return Err(PrivacyError::Unavailable);
        }
        Ok(Self {
            current,
            encryption: keys,
            claims: hmac::Key::new(hmac::HMAC_SHA256, claims),
        })
    }

    pub(super) fn can_read(&self, version: i32) -> bool {
        self.encryption.contains_key(&version)
    }

    pub(super) fn claim_tag(&self, app: &[u8; 16]) -> [u8; 32] {
        let mut ctx = hmac::Context::with_key(&self.claims);
        ctx.update(b"miniapp-hub/phone-claim-key/v1\0");
        ctx.update(app);
        let mut tag = [0; 32];
        tag.copy_from_slice(ctx.sign().as_ref());
        tag
    }

    pub(super) fn claim(&self, app: &[u8; 16], code: &[u8]) -> [u8; 32] {
        let mut ctx = hmac::Context::with_key(&self.claims);
        ctx.update(b"miniapp-hub/phone-claim/v1\0");
        ctx.update(app);
        ctx.update(code);
        let mut digest = [0; 32];
        digest.copy_from_slice(ctx.sign().as_ref());
        digest
    }

    pub(super) fn seal(&self, binding: &BindingContext<'_>, number: &str) -> Result<SealedPhone> {
        let mut ciphertext = number.as_bytes().to_vec();
        let nonce = self.encryption[&self.current]
            .seal_in_place_append_tag(Aad::from(binding.aad(self.current)), &mut ciphertext)
            .map_err(|_| PrivacyError::Unavailable)?;
        Ok(SealedPhone {
            purpose: binding.purpose.into(),
            notice_version: binding.version.into(),
            grant_event: binding.grant,
            key_version: self.current,
            nonce: nonce.as_ref().to_vec(),
            ciphertext,
            verified_at_ms: binding.verified_at_ms,
        })
    }

    pub(super) fn open(
        &self,
        binding: &BindingContext<'_>,
        sealed: &mut SealedPhone,
    ) -> Result<String> {
        let unavailable = |_| PrivacyError::Unavailable;
        let key = self
            .encryption
            .get(&sealed.key_version)
            .ok_or(PrivacyError::Unavailable)?;
        let nonce = Nonce::try_assume_unique_for_key(&sealed.nonce).map_err(unavailable)?;
        let plaintext = key
            .open_in_place(
                nonce,
                Aad::from(binding.aad(sealed.key_version)),
                &mut sealed.ciphertext,
            )
            .map_err(unavailable)?;
        std::str::from_utf8(plaintext)
            .map(str::to_owned)
            .map_err(|_| PrivacyError::Unavailable)
    }
}

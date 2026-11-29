use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

use crate::models::miniapp_profile::Profile;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PatchProfile {
    #[schema(minimum = 0, maximum = 9007199254740990_i64)]
    pub expected_revision: i64,
    /// 裁剪及 NFC 后须为 1–40 个字素且不超过 1024 个 UTF-8 字节；null 清除且不送审。
    #[serde(deserialize_with = "nullable_nickname")]
    #[schema(required = true)]
    pub nickname: Option<String>,
}

fn nullable_nickname<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Option::deserialize(deserializer)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GrantConsent {
    pub purpose: String,
    #[schema(pattern = "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")]
    pub notice_version: String,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Consent {
    pub purpose: String,
    pub granted: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Consents {
    pub version: String,
    pub consents: Vec<Consent>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PersonalData {
    pub profile: Profile,
    pub consents: Consents,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = PhoneCopy)]
    pub phone: Option<PhoneCopy>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PhoneCopy {
    #[schema(pattern = "^\\+[1-9][0-9]{1,14}$")]
    pub number: String,
    pub purpose: String,
    pub verified_at_ms: i64,
}

impl From<crate::platform::users::phone::OwnPhoneCopy> for PhoneCopy {
    fn from(value: crate::platform::users::phone::OwnPhoneCopy) -> Self {
        Self {
            number: value.number,
            purpose: value.purpose,
            verified_at_ms: value.verified_at_ms,
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifyPhone {
    #[schema(min_length = 1, max_length = 256, pattern = "^[!-~]{1,256}$")]
    pub code: String,
}

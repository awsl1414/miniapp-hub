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
    #[schema(schema_with = null_phone_schema)]
    pub phone: (),
}

fn null_phone_schema() -> utoipa::openapi::schema::Object {
    use utoipa::openapi::schema::{ObjectBuilder, Type};
    ObjectBuilder::new().schema_type(Type::Null).build()
}

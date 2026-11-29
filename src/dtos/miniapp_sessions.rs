use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    /// 微信 `wx.login` 一次性码，须为 1 至 256 UTF-8 字节且不得含空白或控制字符。
    #[schema(min_length = 1, max_length = 256)]
    pub code: String,
}

impl LoginRequest {
    pub fn valid(&self) -> bool {
        (1..=256).contains(&self.code.len())
            && !self
                .code
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
    }
}

#[derive(Serialize, ToSchema)]
pub struct SessionUser {
    #[schema(format = "uuid")]
    pub id: String,
}

#[derive(Serialize, ToSchema)]
pub struct CurrentUser {
    pub user: SessionUser,
}

#[derive(Serialize, ToSchema)]
pub enum TokenType {
    Bearer,
}

#[derive(Serialize, ToSchema)]
pub struct LoginResponse {
    #[schema(pattern = "^[A-Za-z0-9_-]{43}$", min_length = 43, max_length = 43)]
    pub token: String,
    pub token_type: TokenType,
    #[schema(format = DateTime)]
    pub expires_at: String,
    pub user: SessionUser,
}

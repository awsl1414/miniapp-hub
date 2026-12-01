use std::{collections::HashSet, fmt};

use sea_orm::prelude::Uuid;

mod products;

pub use crate::models::miniapp_applications::ensure_bindings;
pub use products::{Product, ProductBindings, UnknownProduct};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppId(Uuid);

impl AppId {
    pub fn new(id: Uuid) -> Result<Self, BindingError> {
        if id.is_nil() {
            Err(BindingError::NilId)
        } else {
            Ok(Self(id))
        }
    }

    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    id: AppId,
    key: String,
    wechat_app_id: String,
}

impl Binding {
    pub fn new(id: AppId, key: String, wechat_app_id: String) -> Result<Self, BindingError> {
        if !is_valid_key(&key) {
            return Err(BindingError::InvalidKey);
        }
        if wechat_app_id.is_empty()
            || wechat_app_id.trim() != wechat_app_id
            || wechat_app_id.contains('\0')
        {
            return Err(BindingError::InvalidWechatAppId);
        }
        Ok(Self {
            id,
            key,
            wechat_app_id,
        })
    }

    #[must_use]
    pub const fn id(&self) -> AppId {
        self.id
    }

    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    #[must_use]
    pub fn wechat_app_id(&self) -> &str {
        &self.wechat_app_id
    }
}

#[must_use]
pub fn is_valid_key(key: &str) -> bool {
    key.len() <= 63
        && key.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

pub fn validate_bindings(bindings: &[Binding]) -> Result<(), BindingError> {
    validate_binding_iter(bindings.iter())
}

fn validate_binding_iter<'a>(
    bindings: impl ExactSizeIterator<Item = &'a Binding>,
) -> Result<(), BindingError> {
    let mut ids = HashSet::with_capacity(bindings.len());
    let mut keys = HashSet::with_capacity(bindings.len());
    let mut wechat_app_ids = HashSet::with_capacity(bindings.len());
    for binding in bindings {
        if !ids.insert(binding.id()) {
            return Err(BindingError::DuplicateId);
        }
        if !keys.insert(binding.key()) {
            return Err(BindingError::DuplicateKey);
        }
        if !wechat_app_ids.insert(binding.wechat_app_id()) {
            return Err(BindingError::DuplicateWechatAppId);
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingError {
    NilId,
    InvalidKey,
    InvalidWechatAppId,
    DuplicateId,
    DuplicateKey,
    DuplicateWechatAppId,
}

impl fmt::Display for BindingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NilId => "应用 UUID 不能为 nil",
            Self::InvalidKey => "应用键格式无效",
            Self::InvalidWechatAppId => "微信 AppID 无效：不得为空、含首尾空白或 NUL",
            Self::DuplicateId => "应用 UUID 重复",
            Self::DuplicateKey => "应用键重复",
            Self::DuplicateWechatAppId => "微信 AppID 重复",
        })
    }
}

impl std::error::Error for BindingError {}

#[derive(Clone, Copy, Debug)]
pub enum Application {
    PrecisionSpeed,
}

impl Application {
    /// 标识用于日志归因。改名会拆分同一小程序的历史事件。
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::PrecisionSpeed => "precision-speed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wechat_app_id_is_rejected_instead_of_trimmed() {
        let id = AppId::new(Uuid::from_u128(1)).unwrap();
        for bad in [
            "",
            " ",
            " wxExample",
            "wxExample\t",
            "wxExample\u{3000}",
            "wx\0Example",
        ] {
            assert_eq!(
                Binding::new(id, "example".into(), bad.into()),
                Err(BindingError::InvalidWechatAppId),
            );
        }
        let binding = Binding::new(id, "example".into(), "wxExample".into()).unwrap();
        assert_eq!(binding.wechat_app_id(), "wxExample");
    }
}

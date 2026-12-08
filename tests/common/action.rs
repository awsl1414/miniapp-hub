//! 社区写操作的动作键。
//!
//! 契约 1.6 只接受规范小写 UUID v4，用例仍想用可读标签表达「同一个动作」，
//! 所以标签在这里派生：同一标签必得同一个键，重放与冲突断言才可重复。

#![allow(dead_code)]

use sea_orm::prelude::Uuid;
use sha2::{Digest, Sha256};

/// 把可读标签变成规范小写 UUID v4。
pub fn action_key(label: &str) -> String {
    let digest = Sha256::digest(label.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

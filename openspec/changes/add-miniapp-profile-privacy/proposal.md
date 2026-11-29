# Proposal

## Why

在 [P1 本人资料与行权](../../specs/miniapp-profile-privacy/spec.md) 上按需增加经审核头像和单用途手机号，不扩展为账户注销、公开资料或社区昵称。

## What Changes

- R9b 与 P3 已同步至[本人资料与隐私](../../specs/miniapp-profile-privacy/spec.md)及[本人手机号](../../specs/miniapp-phone-verification/spec.md)，本变更保留 P2 计划。
- P2 后补实际头像及候选状态，复用私有文件和媒体审核。

## Capabilities

### Modified Capabilities

- `miniapp-profile-privacy`：增加已审核头像及其本人授权、读取、替换和擦除。

## Impact

R2/R6 后独占资料组合文件，P3 不等私有盘；P2 等 P3、R3 和 M1，真启用另等 R8。变更同批更新 OpenAPI、Rust 和 Bruno，不添加旧 DTO 或兼容路径。

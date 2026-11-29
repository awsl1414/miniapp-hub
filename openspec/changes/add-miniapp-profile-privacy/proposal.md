# Proposal

## Why

在 [P1 本人资料与行权](../../specs/miniapp-profile-privacy/spec.md) 上按需增加经审核头像和单用途手机号，不扩展为账户注销、公开资料或社区昵称。

## What Changes

- R9b 与 P3 同批去除 P1 占位，增加默认关闭的专用码绑定、解绑及按需的本人副本；普通资料不回完整号码。
- P2 后补实际头像及候选状态，复用私有文件和媒体审核。

## Capabilities

### New Capabilities

- `miniapp-phone-verification`：同应用、同主体、特定用途的手机号兑换。

### Modified Capabilities

- `miniapp-profile-privacy`：扩展本人授权、资料副本和擦除。

## Impact

R2/R6 后独占资料组合文件，P3 不等私有盘；P2 等 P3、R3 和 M1，真启用另等 R8。变更同批更新 OpenAPI、Rust 和 Bruno，不添加旧 DTO 或兼容路径。

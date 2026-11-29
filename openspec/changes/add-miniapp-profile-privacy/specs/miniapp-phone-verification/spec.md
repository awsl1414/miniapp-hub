# Spec Delta

## Purpose

手机能力默认关闭；配置明确用途且本人同意后，平台 SHALL 只以该会话可信同应用 OpenID 与用户主动取得的一次性专用码兑换。 本能力按以下场景验收隔离与失败语义。

## ADDED Requirements

### Requirement: 专用码兑换

`POST /api/v1/apps/{app}/me/phone-verifications` 默认关闭；配置明确用途且本人同意后，平台 SHALL 只以该会话可信同应用 OpenID 与用户主动取得的一次性专用码兑换。

#### Scenario: 开关和错误

- **WHEN** 关闭、错码/重放、绑定校验失败或水印 AppID/时点异常，或结果未知
- **THEN** 关闭 404；明确无效 422、未知 503，均不写、不补试，需用户主动取新码。

### Requirement: 最小落库及解绑

启用后 SHALL 只按用途持久一个加密规范号码及必要验证时点，向兑换调用返回掩码，不用作身份因子或跨应用关联。

#### Scenario: 撤回和解绑

- **WHEN** DELETE /me/phone 或用途撤回后旧兑换才返回
- **THEN** 已断读且不能再次写回；本人与本域副本仍按各自授权语义访问。

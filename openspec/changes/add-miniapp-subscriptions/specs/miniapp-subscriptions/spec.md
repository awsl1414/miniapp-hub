# Spec Delta

## Purpose

PUT /api/v1/apps/{app}/me/subscription-intents/{intent} SHALL 只记录本人主动对固定单一模板的观察，不接受任意模板、收件人、发送参数或正文。 本能力按以下场景验收隔离与失败语义。

## ADDED Requirements

### Requirement: 本人一次性意向

PUT /api/v1/apps/{app}/me/subscription-intents/{intent} SHALL 只记录本人主动对固定单一模板的观察，不接受任意模板、收件人、发送参数或正文。

#### Scenario: 记录与重放

- **WHEN** 本人同值重放、不同值、换用户或额外参数
- **THEN** 同值 204 仅记录，换值 409，他人 404、无有效同应用会话 401、坏输入 422，不承诺权限或送达。

### Requirement: 幂等发送与可信回执

平台 SHALL 只从可信已提交事实按同应用/语义/收件人/事实键至多一次发送，以微信为最终裁决；只凭可信精确同应用 MsgID 关联送达。

#### Scenario: 取消、未知和迟到

- **WHEN** 拒绝/过期、响应丢失、同一事实并发，或缺失 ID、早到与超大 ID
- **THEN** 取消/过期不发；未知不补发，不影响业务事务。精确 ID 无损关联正确动作，无 ID 保持有界未关联，不猜配及声称已读。

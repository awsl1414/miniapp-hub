# Spec Delta

## ADDED Requirements

### Requirement: 维护能力声明

`GET /api/v1/apps/{app}/precision-speed/community/me/context` SHALL 返回当前会话在**当前应用**的维护能力：`canModerate` 与举报队列、案件详情和处置的授权读同一张 `precision_speed_community_moderation_maintainers` 角色表，角色被撤销后立即回到 `false`。该字段 SHALL 只声明能力，不改变任何授权判定；举报 `POST /reports` 仍对所有登录同应用成员开放，不以 `canModerate` 为前置条件。

#### Scenario: 维护者、普通成员与撤销

- **WHEN** 当前应用维护者、同应用非维护者成员先后请求该端点，随后维护者的角色被撤销并再次请求
- **THEN** 维护者得 `200` 且 `canModerate` 为 `true`，非维护者得 `200` 且为 `false`；撤销后同一会话立即变回 `false`，同一令牌读队列与处置同时回到 `403`。

#### Scenario: 未登录、跨应用与未开放应用

- **WHEN** 无凭据、持另一应用会话、或对未绑定／停用／未声明 `product: precision-speed` 的应用请求该端点
- **THEN** 无凭记得 `401` 并带唯一 Bearer 挑战；另一应用会话仍按既有的应用绑定前置返回 `401`，不因角色表命中而放行；未开放应用返回统一 `404`，均不泄露角色是否存在。

#### Scenario: 声明与授权同源

- **WHEN** 角色表在应用范围内有当前用户，而该用户没有其他任何维护资格
- **THEN** `canModerate` 为 `true` 且队列、详情与处置同样放行；表内只有另一应用的行时本应用仍为 `false`，声明不跨应用合并。

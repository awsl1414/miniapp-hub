# wechat-openapi-foundation Specification

## Purpose

平台 SHALL 由既有启用绑定及有效会话提供 AppId、UserId、不透明的当前会话引用及存活复验；同应用 OpenID 仅在所需的受信上游操作读取。 本能力按以下场景验收隔离与失败语义。

## Requirements

### Requirement: 可信主体和应用隔离

平台 SHALL 由既有启用绑定及有效会话提供 AppId、UserId、不透明的当前会话引用及存活复验；同应用 OpenID 仅在所需的受信上游操作读取。

#### Scenario: 相同 OpenID、跨应用和撤销

- **WHEN** 不同应用 OpenID 字面相同，或会话过期、被撤销、跨应用使用
- **THEN** 身份仍独立，失效会话不进入受信操作；原登录、/me 和撤销合同不变。

### Requirement: 普通稳定令牌与出站

平台 SHALL 按启用应用惰性缓存普通稳定 token 并在同一进程合并刷新，固定官方 HTTPS，不提供强刷、公开 token 或跨实例强同步。

#### Scenario: 晚到失效和断链

- **WHEN** A 首次并发取凭证且换代后旧拒绝晚到，或回环副作用请求处理后断链
- **THEN** 同一应用首次仅一请求且新代不被驱逐，B 独立；明确拒绝、未发送、未知可区分，副作用不自动重发。

### Requirement: 唯一安全 JSON 回调

GET/POST /webhooks/wechat/apps/{app} SHALL 以应用独立密钥验证官方挑战及安全模式 JSON；验证与分派共享，消费者负责持久去重，默认关闭。

#### Scenario: 挑战和拒绝

- **WHEN** 输入官方向量或错误签名、跨应用密文、畸形及超限
- **THEN** 有效 GET 200 text/plain 原样回显且无写；未启用 404、验签/归属 403、坏格式 400、超限 413，不产生有效收件。

#### Scenario: 提交失败和重送

- **WHEN** 启用消费者事务失败、重送并并发重复
- **THEN** 未提交 503，持久后才 200 text/plain success；不重复推进，不用普通确认取代已部署客服转发。

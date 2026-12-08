# Spec Delta

## MODIFIED Requirements

### Requirement: 本域副本和擦除

GET/DELETE `/me/profile-data` SHALL 仅覆盖当前应用本人的资料与用途同意；只有同应用有效本人会话且有当前合法绑定时，副本返回 `phone: {number,purpose,verifiedAtMs}`，其他情况省略 `phone`；不返回微信原始响应，结果不缓存。副本的 `profile.avatar` 仅在仍有合法当前头像时返回 `active` 和本人读图路径；不含候选、原始对象地址或过期图。删除必须带 `X-Confirm-Erase: profile-privacy`，仅删除本域数据，不撤会话或注销账户。旧 `/me/personal-data` 不挂载。

#### Scenario: 确认及晚到写入

- **WHEN** 缺确认、本人确认后重放删除，或擦除之前取得的审核结果晚到
- **THEN** 缺确认 422；成功及重复删除 204。资料与同意清除及必要写回栅栏同事务记录，旧审核不能经栅栏复验写回；也在同事务断读手机号并移除在途尝试，不提前删码摘要；204 不表示备份等副本已经物理清除。

#### Scenario: 头像擦除与晚到审核

- **WHEN** 本人擦除时存在头像或候选，或擦除后旧审核结果才到达
- **THEN** 同事务断开引用、失效候选并登记可靠释放，旧结果不能生效；204 不表示物理删除完成。

#### Scenario: 不保留旧副本或擦除入口

- **WHEN** 客户端请求旧 `/me/personal-data` 的 GET 或 DELETE
- **THEN** 返回 404，不重定向、不读本人副本，也不执行擦除。

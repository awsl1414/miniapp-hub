# Spec Delta

## MODIFIED Requirements

### Requirement: 本人资料

GET/PATCH /me/profile SHALL 按应用和主体隔离。GET 空态不建档，返回 revision=0、nickname=null。普通资料不返回完整号码，不含 `hasAvatar`、`avatarStatus` 或任何头像占位。P2 增加真实 `avatar` 判别对象，独立表达有效图和在途候选。PATCH 按 expectedRevision 写入；字符串裁剪、NFC 后限 1–40 字素及 1024 UTF-8 字节且不含 NUL，须通过 T1；null 按本人及修订要求清空，不需要审核或昵称同意。

#### Scenario: 修订、同意与审核

- **WHEN** 字符串写入缺当版同意、修订不符、审核期间撤回或擦除已在写回复验前生效，或审核拒绝、缺席或不可用
- **THEN** 条件冲突 409，明确拒绝 422，审核不可用 503；不以该结果覆盖资料。

#### Scenario: 本人头像

- **WHEN** 已授权本人预留、完成、读取或删除头像，或提交过版或越权访问
- **THEN** /me/profile/avatar-uploads 预留为 201；/me/profile/avatar-uploads/{id}/completion 封存后为 202，候选仍私有；GET /me/profile/avatar 仅交付当前有效净化图；DELETE 幂等 204，清除、撤回或换图后旧候选不能提升。

### Requirement: 本域副本和擦除

GET/DELETE /me/personal-data SHALL 仅覆盖当前应用本人的资料与用途同意；只有同应用有效本人会话且有当前合法绑定时，副本返回 `phone: {number,purpose,verifiedAtMs}`，其他情况省略 `phone`；不返回微信原始响应，结果不缓存。P2 只经本人读图入口交付净化图。删除必须带 X-Confirm-Erase: profile-privacy，仅删除本域数据，不撤会话或注销账户。

#### Scenario: 确认及晚到写入

- **WHEN** 缺确认、本人确认后重放删除，或擦除之前取得的审核结果晚到
- **THEN** 缺确认 422；成功及重复删除 204。资料与同意清除及必要写回栅栏同事务记录，旧审核不能经栅栏复验写回；也在同事务断读手机号并移除在途尝试，不提前删码摘要；204 不表示备份等副本已经物理清除。

#### Scenario: 头像擦除与晚到审核

- **WHEN** 本人擦除时存在头像或候选，或擦除后旧审核结果才到达
- **THEN** 同事务断开引用、失效候选并登记可靠释放，旧结果不能生效；204 不表示物理删除完成。

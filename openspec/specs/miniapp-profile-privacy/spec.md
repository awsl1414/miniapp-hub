# miniapp-profile-privacy Specification

## Purpose

允许小程序本人维护同应用昵称、确认或撤回隐私用途并读取或擦除本域资料；不处理其他业务域的数据。下述路径相对 `/api/v1/apps/{app}`。

## Requirements

### Requirement: 本人资料

GET/PATCH /platform/profile SHALL 按应用和主体隔离。GET 空态不建档，返回 revision=0、nickname=null。普通资料不返回完整号码，不含 `hasAvatar`、`avatarStatus` 或任何头像占位。P2 增加真实 `avatar` 判别对象，独立表达有效图和在途候选。PATCH 按 expectedRevision 写入；字符串裁剪、NFC 后限 1–40 字素及 1024 UTF-8 字节且不含 NUL，须通过 T1；null 按本人及修订要求清空，不需要审核或昵称同意。

#### Scenario: 修订、同意与审核

- **WHEN** 字符串写入缺当版同意、修订不符、审核期间撤回或擦除已在写回复验前生效，或审核拒绝、缺席或不可用
- **THEN** 条件冲突 409，明确拒绝 422，审核不可用 503；不以该结果覆盖资料。

### Requirement: 隐私声明及用途授权

平台 SHALL 通过 GET /platform/privacy/notice 提供显式启用应用的当前不可变版本，声明 `nickname`；仅在分别显式启用对应能力时声明 `phone` 或 `avatar` 用途。通过 GET/POST /platform/privacy/consents 读与记录本人当前版本同意，DELETE /platform/privacy/consents/{purpose} 撤回；不证明微信侧同意。未启用应用的 P1 入口返回 404；本人入口要求同应用有效会话。

#### Scenario: 过版、重放及撤回

- **WHEN** 本人提交旧版同意、重放当前同意，或主动撤回
- **THEN** 旧版 409；同状态当前同意及撤回成功为 204，旧版同意不自动授予新版授权；撤回使旧授权事件不能通过写回复验，即使后来重新同意。撤回 `phone` 与解绑、失效在途尝试同事务；撤回 `avatar` 与断开本人读图权限及释放头像同事务。

### Requirement: 本域副本和擦除

GET/DELETE `/platform/privacy/data` SHALL 仅覆盖当前应用本人的资料与用途同意；只有同应用有效本人会话且有当前合法绑定时，副本返回 `phone: {number,purpose,verifiedAtMs}`，其他情况省略 `phone`；不返回微信原始响应，结果不缓存。副本的 `profile.avatar` 仅在仍有合法当前头像时返回 `active` 和本人读图路径；不含候选、原始对象地址或过期图。删除必须带 `X-Confirm-Erase: profile-privacy`，仅删除本域数据，不撤会话或注销账户。旧 `/me/personal-data` 不挂载。

#### Scenario: 确认及晚到写入

- **WHEN** 缺确认、本人确认后重放删除，或擦除之前取得的审核结果晚到
- **THEN** 缺确认 422；成功及重复删除 204。资料与同意清除及必要写回栅栏同事务记录，旧审核不能经栅栏复验写回；也在同事务断读手机号并移除在途尝试，不提前删码摘要；204 不表示备份等副本已经物理清除。

#### Scenario: 头像擦除与晚到审核

- **WHEN** 本人擦除时存在头像或候选，或擦除后旧审核结果才到达
- **THEN** 同事务断开引用、失效候选并登记可靠释放，旧结果不能生效；204 不表示物理删除完成。

#### Scenario: 不保留旧副本或擦除入口

- **WHEN** 客户端请求旧 `/me/personal-data` 的 GET 或 DELETE
- **THEN** 返回 404，不重定向、不读本人副本，也不执行擦除。

### Requirement: 资料与行权写入的当前会话

资料 PATCH、同意、撤回、擦除、头像预留、完成与清除 SHALL 在最终提交事务取得当前会话授权，且保留各自的版本、同意、确认及审核要求。

#### Scenario: 撤销与提交竞争

- **WHEN** 撤销在最终写入授权前提交，包括昵称审核返回或头像净化之后的竞争
- **THEN** 返回 401；本人资料、同意及擦除记录不受该次写入影响，从其他有效会话读取的合法当前资料不变。

### Requirement: 本人头像

头像 SHALL 默认关闭，仅在同应用显式配置 `profile_avatar` 且发布 `avatar` 用途后开放。预留、完成、当前读取和候选生效均须同应用本人及当前用途授权；删除是本人清除权，不要求授权。普通资料在能力关闭时不含 `avatar`；启用时使用 `none`、`pending` 或 `active` 判别，`active` 始终保留当前 `readPath`，可同时有 `candidate`；仅已登记审核候选有 `candidate.review`。头像不改变昵称的修订或留存边界。

#### Scenario: 真实上传、封存、登记和重放

- **WHEN** 本人使用当前 `expectedRevision` 与授权预留，按返回的 F1 地址及 `formFields.uploadGrant` 以 multipart 上传 `file`，然后不带正文完成
- **THEN** 预留返回 201 `{id,uploadUrl,formFields,expiresAtMs}`；只接受声明大小上限内、≤5 MiB 且与声明 MIME 一致的静态 JPEG/PNG/WebP；精确净化代次及真实持久审核登记后返回 202 `{revision,avatar}` 快照，不复制昵称；同一有效请求返回原始结果且不得再次提交。关闭为 404，修订或授权冲突为 409；其他主体不能取得该预留。

#### Scenario: 审核、替换与读取

- **WHEN** 已有有效图且另一候选在途、明确通过、拒绝或受理未知
- **THEN** 新候选只使旧候选失效；登记后候选 `review` 按实际为 `pending`、`unknown`、`rejected` 或 `unavailable`；未知不得重送，非通过不得替换当前图。只有独立可信收敛取得同版明确通过并在短事务复验当前应用、用途、会话及精确代次后才可替换并登记释放；回调及读接口均不直接发布，发布后的回执冲突保留审计信号。
#### Scenario: 只读本人当前净化图

- **WHEN** 同应用本人使用有效会话读取头像，或访问已失效、其他主体或尚未生效的图
- **THEN** GET /platform/avatar 仅返回当前授权的完整净化 JPEG/PNG（最多 5 MiB），不重定向，`private, no-store`、`nosniff`；空态或失效为 404，有权的 Range 为 416，HEAD 不取图。

#### Scenario: 清除、过版与迟到

- **WHEN** 本人清除或撤回用途、声明过版、发起会话撤销、候选被换代、证据被回收，或这些操作先于在途通过提交
- **THEN** 删除幂等 204；清除、撤回及擦除与断读和释放登记同事务，声明切换即时断读且可信任务释放旧对象；失效先提交时，迟到完成和审核都不能使旧候选复活。失效会话不得再读或提交；其他有效会话仅按现行授权读取已生效图。

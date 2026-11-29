# miniapp-profile-privacy Specification

## Purpose

允许小程序本人维护同应用昵称、确认或撤回隐私用途并读取或擦除本域资料；不处理其他业务域的数据。下述路径相对 `/api/v1/apps/{app}`。

## Requirements

### Requirement: 本人资料

GET/PATCH /me/profile SHALL 按应用和主体隔离。GET 空态不建档，返回 revision=0、nickname=null。普通资料不返回完整号码，不含 `hasAvatar`、`avatarStatus` 或任何头像占位。PATCH 按 expectedRevision 写入；字符串裁剪、NFC 后限 1–40 字素及 1024 UTF-8 字节且不含 NUL，须通过 T1；null 按本人及修订要求清空，不需要审核或昵称同意。

#### Scenario: 修订、同意与审核

- **WHEN** 字符串写入缺当版同意、修订不符、审核期间撤回或擦除已在写回复验前生效，或审核拒绝、缺席或不可用
- **THEN** 条件冲突 409，明确拒绝 422，审核不可用 503；不以该结果覆盖资料。

### Requirement: 隐私声明及用途授权

平台 SHALL 通过 GET /privacy-notice 提供显式启用应用的当前不可变版本，声明 `nickname`；仅在显式启用手机号能力时可声明唯一 `phone` 用途。通过 GET/POST /me/privacy-consents 读与记录本人当前版本同意，DELETE /me/privacy-consents/{purpose} 撤回；不证明微信侧同意。未启用应用的 P1 入口返回 404；本人入口要求同应用有效会话。

#### Scenario: 过版、重放及撤回

- **WHEN** 本人提交旧版同意、重放当前同意，或主动撤回
- **THEN** 旧版 409；同状态当前同意及撤回成功为 204，旧版同意不自动授予新版授权；撤回使旧授权事件不能通过写回复验，即使后来重新同意。撤回 `phone` 与解绑、失效在途尝试同事务。

### Requirement: 本域副本和擦除

GET/DELETE /me/personal-data SHALL 仅覆盖当前应用本人的资料与用途同意；只有同应用有效本人会话且有当前合法绑定时，副本返回 `phone: {number,purpose,verifiedAtMs}`，其他情况省略 `phone`；不返回微信原始响应，结果不缓存。删除必须带 X-Confirm-Erase: profile-privacy，仅删除本域数据，不撤会话或注销账户。

#### Scenario: 确认及晚到写入

- **WHEN** 缺确认、本人确认后重放删除，或擦除之前取得的审核结果晚到
- **THEN** 缺确认 422；成功及重复删除 204。资料与同意清除及必要写回栅栏同事务记录，旧审核不能经栅栏复验写回；也在同事务断读手机号并移除在途尝试，不提前删码摘要；204 不表示备份等副本已经物理清除。

### Requirement: 资料与行权写入的当前会话

资料 PATCH、同意、撤回和擦除 SHALL 在最终提交事务取得当前会话授权，且保留各自的版本、同意、确认及审核要求。

#### Scenario: 撤销与提交竞争

- **WHEN** 撤销在最终写入授权前提交，包括昵称审核返回后的竞争
- **THEN** 返回 401；本人资料、同意及擦除记录不受该次写入影响，从其他有效会话读取的副本也不变。

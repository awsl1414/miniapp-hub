# Spec Delta

## MODIFIED Requirements

### Requirement: 本人资料

GET/PATCH /me/profile SHALL 按应用和主体隔离；GET 空态为 revision=0、nickname=null，不建档。PATCH 按 expectedRevision 写入；字符串裁剪、NFC 后限 1–40 字素及 1024 UTF-8 字节且不含 NUL，须通过 T1；null 按本人及修订要求清空，不需要审核或昵称同意。R9b 去除 hasAvatar/avatarStatus 占位；P2 引入真实 avatar 判别对象，互相独立地表达有效图和在途候选。普通资料 SHALL 不返回完整号码。

#### Scenario: 修订、同意与审核

- **WHEN** 缺当版同意、修订不符、写回复核失效或审核拒绝或不可用
- **THEN** 维持 P1 的 409/422/503 及不覆盖语义。

#### Scenario: 本人头像

- **WHEN** 已授权本人预留、完成、读取或删除头像，或有过版或越权访问
- **THEN** /me/profile/avatar-uploads 预留为 201；/me/profile/avatar-uploads/{id}/completion 封存后为 202，候选仍私有；GET /me/profile/avatar 仅交付当前有效净化图；DELETE 幂等 204，清除、撤回或换图后旧候选不能提升。

### Requirement: 隐私声明及用途授权

平台 SHALL 通过 GET /privacy-notice 提供显式启用应用的当前不可变版本，通过 GET/POST /me/privacy-consents 读与记录本人当前版本同意，DELETE /me/privacy-consents/{purpose} 逐用途撤回。在 P2/P3 启用时仅处理获准的新增用途，不代替微信同意。未启用应用的本域入口返回 404；本人入口要求同应用有效会话。

#### Scenario: 过版、重放及撤回

- **WHEN** 本人提交旧版同意、重复同意或主动撤回
- **THEN** 保留原 409/204 及旧授权失效规则；对应候选、在途绑定和当前手机号按用途失效，不阻止本人行权。

### Requirement: 本域副本和擦除

GET/DELETE /me/personal-data SHALL 仅覆盖当前应用本人资料及用途授权；P3 只在合法绑定时附完整规范号及用途/验证时间，不返回原始响应。P2 只经本人读图入口交付净化图。擦除必须带 X-Confirm-Erase: profile-privacy，不撤会话或注销账户。

#### Scenario: 确认及晚到写入

- **WHEN** 缺确认、重复确认或旧审核/兑换工作晚到
- **THEN** 保留 422/204；同事务断开引用、失效候选或兑换、登记必要物理回收，旧工作不能写回，204 不表示物理删除完成。

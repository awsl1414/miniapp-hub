# Spec Delta

## Purpose

本人可管理同应用资料、用途授权和本域数据，不将该域权利扩展为跨业务的账户注销。下述路径均相对 `/api/v1/apps/{app}`。

## ADDED Requirements

### Requirement: 本人资料

`GET/PATCH /me/profile` SHALL 按应用和主体隔离，默认读为空且不建档；按`expectedRevision`更新审核通过后的昵称，`null` 清空。`POST /me/profile/avatar-uploads` 返回 201 与受限表单，`POST /me/profile/avatar-uploads/{id}/completion` 封存后返回 202；`GET /me/profile/avatar` 只读当前已审核净化图，`DELETE /me/profile/avatar` 幂等 204。

#### Scenario: 拒绝、待审和越权

- **WHEN** 本人提交候选头像、昵称驳回、他人或跨应用读取
- **THEN** 头像完成 202 保持私有候选，可读旧生效图；拒绝保留旧昵称，他人不获内容，清除或重选后旧结果不能提升。

### Requirement: 隐私声明及用途授权

平台 SHALL 由 `GET /privacy-notice` 发布版本化隐私声明，由 `GET/POST /me/privacy-consents` 读取及写入本人当前版本的同意，`DELETE /me/privacy-consents/{purpose}` 逐用途撤回；这不证明微信侧同意。

#### Scenario: 过版及撤回

- **WHEN** 本人提交旧声明同意，或撤回时有在途审核
- **THEN** 旧版 409，撤回 204 停止可选处理且候选不能生效、不阻碍本人行权。

### Requirement: 本域副本和擦除

GET/DELETE /me/personal-data SHALL 仅覆盖当前同应用本人资料、授权记录及可选绑定号码；删除要求显式确认并即时断读。

#### Scenario: 晚到操作

- **WHEN** 查询副本、清除后旧工作晚到
- **THEN** 204 后不可恢复引用；物理回收可靠登记、可重试，副本不含第三方/原始对象；不撤会话或注销账户。

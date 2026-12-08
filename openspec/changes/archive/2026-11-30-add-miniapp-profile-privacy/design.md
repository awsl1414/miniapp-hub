# Design

## Context

P3/R9b 已同步至[本人资料](../../../specs/miniapp-profile-privacy/spec.md)和[手机号验证](../../../specs/miniapp-phone-verification/spec.md)。以下保留 P3 和 P2 的关键设计，不改会话或社区自动昵称。

## Decisions

以下均相对 /api/v1/apps/{app}；本人操作复用同应用有效会话、请求 ID 与安全错误信封。

| HTTP | 计划语义 |
| --- | --- |
| POST /me/profile/avatar-uploads、POST /me/profile/avatar-uploads/{id}/completion | 预留 `{sizeBytes,mime,expectedRevision}`，静态 JPEG/PNG/WebP ≤5 MiB，201 `{id,uploadUrl,formFields,expiresAtMs}`。只准本人及当前同意；完成无请求体，封存后 202 返回该时点 `{revision,avatar}` 投影并持久登记审核；不复制昵称，以免旧完成回执延长昵称留存。同一仍有效的完成可重放不再送审；新候选、清除或撤回使旧候选不能提升。 |
| GET、DELETE /me/profile/avatar | GET 仅本人读当版通过的净化大图（可仍为原已生效图），200、无重定向、private/no-store、nosniff；无可读图 404。DELETE 幂等 204，即时断读并解除当前/候选引用。 |
| POST /me/phone-verifications；DELETE /me/phone | POST 仅接受 `{code}`，1–256 可见 ASCII 字节，不裁剪；唯一用途由同应用配置和声明确定。成功 200 `{maskedPhone,verifiedAtMs}`。DELETE 幂等 204，使在途绑定不能恢复；未配置能力或持久用途为 404。两个入口所有结果 `Cache-Control: no-store`。 |
| GET、PATCH /me/profile | 仅启用 `capabilities.profile_avatar: true` 的同应用返回 `avatar`：`{"state":"none"}`、`{"state":"pending","candidate":{"review":"pending"}}` 或 `{"state":"active","readPath":"/api/v1/apps/{app}/me/profile/avatar","candidate":...}`。候选不存在时省略 `candidate`；审核受理未知时 `review` 为 `unknown`，明确拒绝为 `rejected`，未送达或到期为 `unavailable`。拒绝或不可用只保留有界结果，不保留可读对象。`revision` 保持昵称写入的单调修订语义，头像仅在预留比较 `expectedRevision`，不推进该修订。 |
| GET、DELETE /me/personal-data | P3 仅在有合法绑定时返回 `phone: {number,purpose,verifiedAtMs}`，无合法绑定时省略 `phone`；普通资料不含完整号。P2 将本人已授权头像纳入投影，通过本人读图入口交付净化字节。确认擦除后即时断读；P2 同事务可靠登记对象释放，不宣称已物理删除。 |

手机号只由宿主中用户点击并同意后取 5 分钟一次性专用码；不兼容登录码或旧密文。按应用 token 调用，**始终**附可信同应用 OpenID（微信虽可省略，但省略不做归属检查），核对水印 AppID 与 UTC 时点（不早于本次兑换发起前 5 分钟且不晚于服务时钟 30 秒）；不得以返回号码标识账户。短事务重验会话、授权、版本及解绑/擦除栅栏；上游明确拒绝 422、不可用/结果未知 503，均不写并要求用户主动取新码。不存明文码/原响应；短期防重只留有界摘要，号码仅为获批持久用途存一个规范值（部署密钥隔离的加密字段），不全局唯一、不作登录找回；撤回对应手机号用途即解绑。局部清除与备份到期分开，不声称合规结论。

- 以应用锁同步持久手机号开关；停用或声明变更断开绑定和尝试，不提前删除摘要。先锁应用、主体与 R2 会话，再查授权事件；提交同应用 HMAC 认领才允许开送。以数据库时间保留认领至少 6 分钟、尝试清理期限 10 秒，从开始起使用 2 秒单调处理窗。手机号短事务另限制 PostgreSQL 锁等待 750 毫秒、单语句 1500 毫秒；提交确认丢失不能释放码或补送。清理每表每批最多 1000 行；启用前须安排定期运行。换摘要键须停认领和出站、等待旧窗结束并确认清空，再统一切换；加密钥匙环先分发新旧读键再切写，旧数据清除或迁移后才能退役旧键。
- P2/P3 复用 R2 的主体短事务、授权失效及擦除机制；同事务提交断开引用、候选或兑换世代失效与必要回收登记。不得用 P1 的 30 秒擦除栅栏保护较长的异步生命周期。
- P2 预留与应用、主体、当前声明授权事件及发起会话绑定；新预留使旧在途失效但不替换当前图，未完成预留不是审核候选。F1 multipart 表单仅需 `uploadGrant` 与 `file`，公布真实过期毫秒值；`sizeBytes` 为上传上限且实际静态封存格式须匹配 `mime`。预留 JSON 最多 4096 字节；完成无查询、无正文。未配置 404、缺授权或修订冲突 409、图片或字段无效 422、过大 413、错误 JSON 媒体类型 415。封存与净化不持业务锁；同一有效发起会话的完成重放返回原始 `{revision,avatar}` 202 快照，即使已生效；失效的候选不能重放。所有 P2 响应不缓存。
- Loco `reconcile_profile_avatars` 不接收应用、主体或文件参数，只从持久业务记录有界领取。验证原始会话、发布的当前能力和授权事件、M1 确定通过和 F1 精确代次，短事务内生效与释放。新声明不能沿用旧授权事件；持久停用或声明切换即时断读，并由同一个可信入口释放过版引用。撤销会话不能完成或发布其在途候选；当前图不绑定发起会话，由访问会话当前授权裁决。
- 本人副本只给当前获准的 `avatar: {state:"active",readPath}`，省略无合法图的字段及候选。本人读图只用 GET、不重定向；校验引用后读取有界净化图并在发字节前复验，同权请求带 Range 返回 416。
- 声明按用途扩展；撤回不影响本人行权，已开始的外部调用不能撤回，但不能复活本地绑定或候选。

## Migration Plan

P3 隔离验证撤回、擦除、换号、旧结果及跨应用两套真值；确认旧客户端调用点后直接更新 wire，不保留占位别名。P2 重验当版和读权及对象回收。真实权限、留存、费用和密钥由应用所有者另签。

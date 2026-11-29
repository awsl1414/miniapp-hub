# Design

## Context

P3/R9b 已同步至[本人资料](../../specs/miniapp-profile-privacy/spec.md)和[手机号验证](../../specs/miniapp-phone-verification/spec.md)。以下保留 P3 的关键设计与待实施的 P2，不改会话或社区自动昵称。

## Decisions

以下均相对 /api/v1/apps/{app}；本人操作复用同应用有效会话、请求 ID 与安全错误信封。

| HTTP | 计划语义 |
| --- | --- |
| POST /me/profile/avatar-uploads、POST /me/profile/avatar-uploads/{id}/completion | 预留 `{sizeBytes,mime,expectedRevision}`，静态 JPEG/PNG/WebP ≤5 MiB，201 `{id,uploadUrl,formFields,expiresAtMs}`。只准本人及当前同意；完成无请求体，封存后 202 返回资料投影并持久登记审核。同一仍有效的完成可重放不再送审；新候选、清除或撤回使旧候选不能提升。 |
| GET、DELETE /me/profile/avatar | GET 仅本人读当版通过的净化大图（可仍为原已生效图），200、无重定向、private/no-store、nosniff；无可读图 404。DELETE 幂等 204，即时断读并解除当前/候选引用。 |
| POST /me/phone-verifications；DELETE /me/phone | POST 仅接受 `{code}`，1–256 可见 ASCII 字节，不裁剪；唯一用途由同应用配置和声明确定。成功 200 `{maskedPhone,verifiedAtMs}`。DELETE 幂等 204，使在途绑定不能恢复；未配置能力或持久用途为 404。两个入口所有结果 `Cache-Control: no-store`。 |
| GET、PATCH /me/profile | R9b 和 P3 直接去除头像占位字段；P2 仅加入真实 avatar 判别投影（none/pending/active），不能用在途候选遮蔽当前有效头像。 |
| GET、DELETE /me/personal-data | P3 仅在有合法绑定时返回 `phone: {number,purpose,verifiedAtMs}`，无合法绑定时省略 `phone`；普通资料不含完整号。P2 将本人已授权头像纳入投影，通过本人读图入口交付净化字节。确认擦除后即时断读；P2 同事务可靠登记对象释放，不宣称已物理删除。 |

手机号只由宿主中用户点击并同意后取 5 分钟一次性专用码；不兼容登录码或旧密文。按应用 token 调用，**始终**附可信同应用 OpenID（微信虽可省略，但省略不做归属检查），核对水印 AppID 与 UTC 时点（不早于本次兑换发起前 5 分钟且不晚于服务时钟 30 秒）；不得以返回号码标识账户。短事务重验会话、授权、版本及解绑/擦除栅栏；上游明确拒绝 422、不可用/结果未知 503，均不写并要求用户主动取新码。不存明文码/原响应；短期防重只留有界摘要，号码仅为获批持久用途存一个规范值（部署密钥隔离的加密字段），不全局唯一、不作登录找回；撤回对应手机号用途即解绑。局部清除与备份到期分开，不声称合规结论。

- 以应用锁同步持久手机号开关；停用或声明变更断开绑定和尝试，不提前删除摘要。先锁应用、主体与 R2 会话，再查授权事件；提交同应用 HMAC 认领才允许开送。以数据库时间保留认领至少 6 分钟、尝试清理期限 10 秒，从开始起使用 2 秒单调处理窗。手机号短事务另限制 PostgreSQL 锁等待 750 毫秒、单语句 1500 毫秒；提交确认丢失不能释放码或补送。清理每表每批最多 1000 行；启用前须安排定期运行。换摘要键须停认领和出站、等待旧窗结束并确认清空，再统一切换；加密钥匙环先分发新旧读键再切写，旧数据清除或迁移后才能退役旧键。
- P2/P3 复用 R2 的主体短事务、授权失效及擦除机制；同事务提交断开引用、候选或兑换世代失效与必要回收登记。不得用 P1 的 30 秒擦除栅栏保护较长的异步生命周期。
- 声明按用途扩展；撤回不影响本人行权，已开始的外部调用不能撤回，但不能复活本地绑定或候选。

## Migration Plan

P3 隔离验证撤回、擦除、换号、旧结果及跨应用两套真值；确认旧客户端调用点后直接更新 wire，不保留占位别名。P2 重验当版和读权及对象回收。真实权限、留存、费用和密钥由应用所有者另签。

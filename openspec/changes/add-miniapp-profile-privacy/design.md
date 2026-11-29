# Design

## Context

已签收的资料/文件报告（profile-files-report.md，7a83489）区分宿主同意与 Hub 用途确认、资料擦除与 App 账户注销。本变更复用可信认证和平台文媒审核，保持社区昵称及会话合同自治。

## Goals / Non-Goals

只形成应用内本人资料与同意边界，不增加账号透传、UnionID、公开作者或多域删除协调器。

## Decisions

以下相对 `/api/v1/apps/{app}`。复用现有错误信封与请求 ID，所有本人响应 `no-store`；应用/能力不可用 404，无效/跨应用会话 401（Bearer 挑战），他人或失效引用 404；无效输入 422、修订/声明冲突 409、审核不可用 503。不接受客户端身份字段。

| HTTP | 请求及成功语义 |
| --- | --- |
| GET、PATCH /me/profile | GET 200 `{revision,nickname,hasAvatar,avatarStatus}`，空态 revision=0、nickname=null、hasAvatar=false、avatarStatus=none，不建档。PATCH `{expectedRevision,nickname}`，null 清空，字符串裁剪/NFC 后 1–40 字素并审核实际保存值，明确通过才 200 返回新版；驳回保留旧值。候选状态为 pending/rejected/unavailable，当前生效无候选为 ready；删除为 none。 |
| POST /me/profile/avatar-uploads、POST /me/profile/avatar-uploads/{id}/completion | 预留 `{sizeBytes,mime,expectedRevision}`，静态 JPEG/PNG/WebP ≤5 MiB，201 `{id,uploadUrl,formFields,expiresAtMs}`。只准本人及当前同意；完成无请求体，封存后 202 返回资料投影并持久登记审核。同一仍有效的完成可重放不再送审；新候选、清除或撤回使旧候选不能提升。 |
| GET、DELETE /me/profile/avatar | GET 仅本人读当版通过的净化大图（可仍为原已生效图），200、无重定向、private/no-store、nosniff；无可读图 404。DELETE 幂等 204，即时断读并解除当前/候选引用。 |
| GET /privacy-notice | 已启用应用可读 200 `{version,purposes:[{id,description,dataTypes}]}`，配置的声明按版本发布，版本内容不可原地改，不用客户端 URL 或原始表单存档。 |
| GET、POST /me/privacy-consents；DELETE /me/privacy-consents/{purpose} | GET 200 `{version,consents:[{purpose,granted}]}`；POST `{purpose,noticeVersion}` 仅同意已配置且当前版本，204；同状态重放幂等。DELETE 幂等撤回 204；将相应用途处理中候选失效且停止可选处理；不阻碍行权；旧同意不覆盖新版。 |
| GET、DELETE /me/personal-data | GET 200 当前应用本域 `{profile,consents,phone}` 的有界 JSON，头像字节通过本人端点交付，phone 是独立可选已绑定值（本人副本可读完整规范号及用途/验证时间，不含上游表示）；DELETE 要求 `X-Confirm-Erase: profile-privacy`（缺失 422），204 表示断读和回收已可靠登记，不表示对象物理删除完成。清除后重复仍 204；不撤销会话、不封禁重登录。 |
| POST /me/phone-verifications；DELETE /me/phone | POST `{code,purpose}`，专用码长度 1–256 ASCII 非空白，仅当前允许单一明确用途；成功 200 `{maskedPhone,verifiedAtMs}`。DELETE 幂等 204 且使在途绑定不能恢复；未显式配置能力/持久化用途则 404。 |

资料用途以 `nickname`、`avatar` 分开，手机号使用已配置用途标识。本人资料、同意、擦除与手机号保存在以 app/user 复合绑定的域内表。用途事件仅保存声明版本、动作和服务端时点；可选处理之前及事务提交时复核。每主体的用户资料修订和擦除栅栏在短事务序列化；擦除清昵称、头像引用/候选、手机号和同意记录，释放私有对象（不可读后可重试物理回收），保留不含内容且有期的最小工作栅栏，仅防在途写回。不把其他域的社区/测速/案件、身份表、认证材料、第三方或原始数据写到副本。持久化同意不声称证明微信侧同意。宿主选头像及昵称建议不代替服务端审核。应用启用须分别指定用途、微信侧隐私指引、用户可见渠道与保留期。

手机号只由宿主中用户点击并同意后取 5 分钟一次性专用码；不兼容登录码或旧密文。按应用 token 调用，**始终**附可信同应用 OpenID（微信虽可省略，但省略不做归属检查），核对水印 AppID 与 UTC 时点（不早于本次兑换发起前 5 分钟且不晚于服务时钟 30 秒）；不得以返回号码标识账户。短事务重验会话、授权、版本及解绑/擦除栅栏；上游明确拒绝 422、不可用/结果未知 503，均不写并要求用户主动取新码。不存明文码/原响应；短期防重只留有界摘要，号码仅为获批持久用途存一个规范值（部署密钥隔离的加密字段），不全局唯一、不作登录找回；撤回对应手机号用途即解绑。局部清除与备份到期分开，不声称合规结论。

来源：[头像昵称](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/userProfile.html)、[隐私接入](https://developers.weixin.qq.com/miniprogram/dev/framework/user-privacy/PrivacyAuthorize.html)、[手机号组件](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/getPhoneNumber.html)、[手机号 API](https://developers.weixin.qq.com/miniprogram/dev/server/API/user-info/phone-number/api_getphonenumber.html)。

### P1 运行约束

- 在 `settings.miniapp_profile_privacy` 中按服务端应用键配置 `{version,purposes:[{id,description,dataTypes}]}`；不配置则该应用的 P1 路由返回 404。P1 只允许 `nickname` 一个用途；版本为 1–64 个 ASCII 字符（字母或数字开头，后续可含 `.`、`_`、`-`），说明至多 1024 UTF-8 字节，数据类型为 1–8 项、每项至多 64 UTF-8 字节。已发布的声明不可更新或删除；以数据库发布序列确定当前版本，拒绝重新激活旧版。发布新版期间旧实例不再提供旧声明或接收同意，仍支持本域行权。
- 数据库按应用、主体及用途保存最近一次有效用途事件，不累积历史授权；未设置及旧声明在当前投影均为 `granted=false`。同意后重复提交仍为 204 且不更换事件，撤回后重新同意产生新事件。未配置用途 404；有字符串昵称但无当版授权、修订过期或审核通过后绑定条件变化时返回 409，明确驳回为 422 `content_rejected`，审核缺席、未知或超时为 503；均不覆盖旧昵称。空值清除只校验本人及修订，不调用审核方。最终值额外限 1024 UTF-8 字节且不含 NUL；修订是非负 JSON 安全整数，首写从 0 到 1。
- 主体事务先以应用共享锁与声明发布互斥，再以同一应用身份行的非键更新锁序列化本域；空读不建档。审核窗口为单调时钟 2 秒，离开事务后才调用 T1；重新加锁后检查会话、声明、授权事件、修订及擦除世代。撤回停止新审核，已获准进入在途审核的请求可能已向第三方发送，结果不可再生效，即使随后重新同意。
- 擦除在同一事务内移除资料及授权，并在实际移除时登记仅含复合主体键、随机世代与期限的栅栏；重复空擦除不延期。栅栏用 PostgreSQL 语句时钟保留 30 秒，覆盖 2 秒可写回窗口；`cargo loco task miniapp_privacy_purge` 每次回收最多 1000 条到期记录。生产启用前须安排定期清理并另签实际保留期、擦除与备份策略。P1 不产生头像或手机号记录，不登记虚构的对象回收任务。
- P2/P3 在 `Subject::lock` 所得事务内扩展本人副本、用途撤回及 `Subject::erase`：同一事务提交引用断开、相关世代/候选失效和真实回收登记。新增较长生命周期的回调或绑定不得依赖 P1 的 30 秒栅栏；须另验证对应候选或兑换身份及期限。

## Risks / Trade-offs

- 同意、解绑、擦除或新图与迟到响应竞态 → 复验会话及版本/授权、清除先断新读；在途及已下载副本无法追回。
- 全账号注销和法定留存涉及其他域及恢复策略 → 另立项；本设计不改登录、不写会话规格增量。

## Migration Plan

先用合成资料跑 P1、P2、P3 的增量迁移及隔离回收；保留回退可读，不用破坏性 downgrade。逐应用签收处理目的、保留与擦除/备份、AppID 权限；手机号另验主体资格、费用/配额、水印、授权真机行为及密钥，未签不开放。

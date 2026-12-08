# Design

## Context

消息报告（messaging-report.md，7a83489）与底座报告核对了宿主反馈、程序客服及部署路径竞争。平台反馈目录现为占位；以含 fd7cfd0 的迁移序列追加独立域。

## Goals / Non-Goals

能在回环和合成作业身份下独立交付反馈与客服；无用户代投 API、客服机器人、运营后台、企业微信跨渠道及历史导入。

## Decisions

- 两域各自按 app 默认关闭、各有持久记录、开关、动作权限与清理。内部用 Loco Task + 部署可信作业入口（如 SSO/IAM 受管 Job Runner），注入已验证且限 app/动作的机器或人工身份，固定命令与有界输入；不信任 CLI 自报 actor、普通 bearer、社区维护者或同企业身份。读取/实际执行再验授权版本，撤销后拒绝；限时隔离输出，不进 stdout、日志或 CI。内部审计只留 actor、app、动作、结果、时间及必要关联；若无安全部署边界则真正运营关闭。不为这些任务虚构 HTTP。
- 用户从宿主 `open-type=feedback` 提交，不附加 Hub 日志或要求登录。同步按同应用 token 调 `/wxaapi/feedback/list`；起始每轮第 1 页、默认每页 20、最多 10 页/30 秒，可受限回补，`total_num` 仅提示。按 (app,record_id) 无损 upsert，单应用租约/栅栏，页提交再推进，错误不当空页、挪页时重叠复扫，不因缺页或不返回记录删除。授权列表按时间和本地 ID 键集分页（最大 50），详情只读有效父记录。按源时点默认 30 天，仅保必要的记录/类型/时间和限长纯文字问题，不持久化联系方式、OpenID、昵称、设备、原响应；超期读立即断，清理后旧页不能复活，合法删除如需抑制重扫另签期限。
- 附件独立权限及开关；在有效记录上以本地选择符映射该应用的 record/media ID；按需 `/cgi-bin/media/getfeedbackmedia`，限制请求和字节，不跟任意 URL。识别 JSON 错误、46001、非图与超限，用同一净化逻辑；输出单张安全字节，无长期缓存、落盘/批量拉取或公开 URL。过期清理关联及输出临时副本；禁泄露 ID/内容。列表不等附件。
- 客服选择保留已部署原生模式或启用程序模式，由宿主 `open-type=contact`（不支持宿主留说明）承接。bindcontact 只当不可信导航；独立微信客服入口需另有企业配置，不混收发。程序文本来自唯一路由已验回调，按同应用与精确 MsgId 去重，冲突审计不覆盖；仅从验证后 FromUserName 得收件侧 OpenID（可无 Hub 身份，不自动建用户）。可信 CreateTime + 48 小时与服务器时钟决断；异常未来和进入事件、图片、卡片、旧消息不获得或延长资格。收件只留必要文本/引用，默认 7 天到期、批清、过期立即断读。
- K2 只消费 [K1 已验证文本](../../specs/miniapp-customer-service/spec.md)；普通 read/clean CLI 无作业绑定，被拒绝。真实开送前由 R4 签收独立驱动与停收清理，并确认微信重新签名时原收件可信性。
- R4 的驱动需分开写入、读和清理权限，逐次校验且清理不依赖继续收件。无安全输出通道不得启用真实作业。
- 受信操作员以本地收件 ID、获批片段键与显式确认创建回复，服务作业按原 app 受权执行。应用/收件范围、授权、模式、时限（距到期不足 60 秒拒绝）与额度在领取及下发前复验。事务按 (app,inbound_id,first_reply) 唯一，且同 app/收件人在滚动 48 小时最多一次已开始尝试（含未知），重复同负载读既有状态、换内容冲突。不接受任意正文、收件人或自动问候。`POST /cgi-bin/message/custom/send` 仅纯文本；持久握住发送意图，失败语义同底座，未知/崩溃不自动重发，回复不在 webhook ACK 内。微信用户消息的上游额度与限制不外推到仅进入事件，小程序上游最终裁决。

来源：[反馈按钮](https://developers.weixin.qq.com/miniprogram/dev/component/button.html)、[反馈列表](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getfeedback.html)、[反馈附件](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getfeedbackmedia.html)、[客服收件](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/customer-message/receive.html)、[小程序回复规则](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/customer-message/send.html)、[网页转发](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/customer-message/trans.html)。

## Risks / Trade-offs

- 微信反馈分页无稳定快照 → 不承诺完整历史；保留有界进度/失败指标，不记录个人内容。
- 普通 success 会吞需要转发的客服来信 → 逐应用验证 CloudBase 绑定与现网人工转发，不支持所需协议则保持原接收器，不切新回调；客服无真实发送权限时只验替身。

## Migration Plan

分批交 W1 列表、W2 附件与 K2 回复；K1 受控收件已独立归档。逐应用签收运营身份和安全交付、反馈依据/额度/保留及客服模式、轮值、回复片段、服务资格和停发回退；停用不隐式清理待查审计。

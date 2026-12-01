# 多小程序 API 设计优化方案

**状态：设计建议，未实施。** 核对基线为设计提出时的 Hub `dev@f045c4d`、Precision Speed 小程序 `dev@6865ea3`。本设计提出时的现状已被 `38dd283`（社区）与 `7bf820f`（候选）改变，本页保留为设计依据，不代表现行结构。本页用于评审，不是客户端契约，也不表示路径、状态码或配置已经变更。当前能力见[双仓接口接入报告](../miniapps/precision-speed/api-integration-audit.md)，可调用路径见[现行接口清单](README.md#接口范围)。

## 一、结论与依据

**保留 `/api/v1/apps/{app}` 的应用隔离边界，把 Precision Speed 的业务接口移入明确的产品命名空间。** 建议在成绩和社区正式合入前定下新边界，让候选直接使用目标契约。重构范围按职责边界确定，不保留没有实际消费者的旧结构，也不先抽象通用社区或通用排行榜。

| 现状 | 对后续小程序的影响 | 建议 |
| --- | --- | --- |
| URL 以应用键定位，服务端映射到内部 `AppId`；会话查询按 `app_id` 和凭据摘要限定。[应用绑定](../../src/platform/applications/mod.rs#L25) · [会话查询](../../src/models/miniapp_sessions.rs#L54) | 可以共用平台入口而不共用会话或业务数据。 | 保留应用键、内部 ID 和微信 AppID 的分工。路径中的应用键不是凭据，不能代替鉴权。 |
| `/speed-test-candidates` 和 `/community/*` 位于应用根下，但由 Precision Speed 实现；平台配置与运行态直接持有候选模块。[平台设置](../../src/platform/settings.rs#L31) · [运行态装配](../../src/platform/runtime.rs#L205) | 第二个带社区的小程序可能被迫共享第一款产品的分类、审核、附件和可见性约定；同一路径也可能随应用改变契约。 | 平台 API 保留在应用根下；产品私有业务使用独立命名空间，并由对应模块拥有配置、路由、DTO 和业务策略。 |
| 全局中间件按业务路径决定请求 ID、缓存和超时映射；错误归一化直接引用社区审核类型。[访问日志](../../src/middleware/access_log.rs#L67) · [错误归一化](../../src/middleware/api_errors.rs#L7) | 新模块会不断修改全局分支，通用层反向依赖业务。 | 通用层提供一致的 HTTP 基础行为；模块在路由组内设置特殊预算、缓存和错误映射。领域错误先在本域映射为通用响应，不把领域类型带进全局中间件。 |
| [默认 OpenAPI](../../src/openapi.rs#L19) 含 16 个只在受控装配中注册的社区操作；[一致性测试](../../tests/requests/openapi.rs#L18)先确认标准启动无社区，再在注入夹具后比对。 | 文档同步通过不表示客户端能在标准装配中调用所有列出的路径。 | 分开导出正式客户端契约、受控候选和服务间入口。正式契约可以注明按应用启用，不收录只靠夹具才存在的操作。 |

## 二、目标路由与装配

下表的客户端路径相对 `/api/v{major}/apps/{app}`，**仅为设计示例**。主版本何时变化由兼容性决定，不预先定为 `v2`。

| 归属 | 路径示例 | 边界 |
| --- | --- | --- |
| Hub 平台 | `POST /sessions`、`GET /me`、`DELETE /sessions/current`、`GET/PATCH /me/profile` | 跨小程序共享同一契约和鉴权语义，按应用启用。 |
| Precision Speed 选站 | `GET /precision-speed/speed-tests/candidates` | 匿名、按应用返回获准健康候选；客户端直连节点，Hub 不转发测速流量。 |
| Precision Speed 私有成绩 | `PUT /precision-speed/me/results/{roundId}`、`GET /precision-speed/me/results` | 上报须有同应用会话、独立同意和成绩资格；同轮同摘要幂等，异内容不覆盖。 |
| Precision Speed 公开与比较 | `/precision-speed/me/results/{roundId}/publication`、`GET /precision-speed/leaderboard`、`POST /precision-speed/comparisons` | 公开须逐条确认；比较不创建成绩或公开记录。私有删除、撤回公开和撤回上报同意各有语义。 |
| Precision Speed 社区 | `/precision-speed/community/posts`、`/precision-speed/community/me/posts`、`/precision-speed/community/moderation/reports` | 公开、本人和维护投影独立，不能把本人草稿和案件证据透出到公开读。 |
| 服务端入口 | 微信回调、内部审核取图、运维作业 | 保持独立路径、凭据和调用规范，不列入小程序客户端契约。 |

`{app}` 指向应用及其数据边界，`precision-speed` 选择固定的业务契约，两者不能互相替代。服务端须从已验证的应用登记确认模块归属和启用状态，再按 `AppId` 限定会话、数据、权限与配额。另一款小程序可以只启用公共服务。不为不同语义的社区复用同一路径；当第二个实际消费者能共享相同规则和 DTO 时，再提取共同能力。

保留一个 Loco 应用，以静态注册装配平台和产品模块。产品模块消费平台的应用上下文、会话、审核与私有文件接口；组合入口负责依赖校验和发布运行态，平台不反向导入产品。业务配置由所属模块解析，公共应用登记不需要逐个了解产品的内部参数。现有配置入口见[平台配置参考](../platform-configuration.md)；不引入动态插件、配置中心或微服务。

## 三、建议统一的客户端契约

- **资源命名对应实际作用域。** 当前 `/me/personal-data` 只处理资料隐私域，不注销账户，也不删除成绩或社区记录。建议改用 `/me/profile-data` 之类的窄名称；跨域副本或注销须单独定义数据范围、留存和完成条件，不扩大现有删除行为。[现行擦除规格](../../openspec/specs/miniapp-profile-privacy/spec.md#requirement-本域副本和擦除)
- **公开读区分匿名、可选会话与必须登录。** 候选保持纯匿名。对会按身份返回本人标记的读接口，建议未带凭据才按游客处理；显式带了无效凭据应明确拒绝，依赖故障也不能降为游客。角色是否允许和资源是否需要隐藏各自定义；不要把资源所有权交给通用中间件。
- **统一分页和重放语义，不统一业务状态机。** 社区、榜单等流式列表可共享 `items`、`nextCursor`，游标绑定应用、查询及对应的匿名或本人作用域，排序和可见性仍由本域决定。已知稳定资源标识的写入可用 `PUT`，由版本或内容约束防止覆盖；发帖等服务端分配资源的创建动作使用 `Idempotency-Key`。约定作用域、有效期、异值冲突及回执未知时的同源查证，不在换号后重放。
- **候选参数应有实际语义，响应应可兼容演进。** `network_type` 目前只校验、不参与服务端选站；目标契约无消费者时移除，不描述为排序依据。`snapshot_version` 若保留，只是不透明目录版本，不代表准入或成绩资格。请求继续拒绝未知、重复和无效参数；新客户端允许兼容新增的响应字段，同时严格验证必填字段、候选上限、字节预算、同源 HTTPS 和节点协议。旧客户端检查精确字段数，不能直接给旧响应加字段。[现行候选解析](../../src/miniapps/precision_speed/candidates.rs#L94) · 客户端仓 `src/platform/speed-test/hub-candidates.ts:35`
- **文档按真实装配导出。** 共享 `{code,message,details}`、`x-request-id` 及常用状态码定义；不给服务间回调套客户端 JSON 信封。显式声明带领域语义的稳定 `operationId`，如 `createSession`、`listSpeedTestCandidates`、`listPrecisionSpeedCommunityPosts`。分别核对标准与受控装配的方法和路径，并为客户端文档验证鉴权、缓存、响应 schema 及可选能力说明。

## 四、实施顺序与通过标准

1. **先冻结契约。** 写入配对的 OpenSpec 提案、设计、规格增量与验收场景，确认路径、字段、状态码、启停和版本边界。盘点实际分发的小程序包是否调用旧候选：没有消费者可同步换路径；仍有消费者则保留明确期限的旧只读契约，新客户端直接使用新契约，不做失败回退或双写。未确认分发情况前不删除旧入口。
2. **先移动匿名选站，再用第二应用验证边界。** 测试 A 启用 Precision Speed、B 仅启用公共会话时，B 能登录但不能调用 Precision Speed；再用两个都启用同一业务模块的应用，验证节点准入、配额、令牌、资源 ID、游标、上传授权和回执不串用。增加业务模块不应要求修改其他产品或全局中间件的路径分支。
3. **成绩和社区直接合入目标结构。** 按各自的资格、同意、媒体归属和维护授权完成后端装配，并接实际页面。同步生成 OpenAPI、运行对应 Bruno 和双仓定向验证。固定目标包执行 C3/C4，正向要有实际 Hub 请求和业务结果，关闭、缺配置、超时和回执未知时不回退旧云、不双写、不跨后端重放。[双仓派发与验收](../miniapps/precision-speed/dispatch-plan.md#第三批按能力同步到-orca-前端项目)

**验收判据：** 下一款小程序可复用平台或注册自己的业务，而不改变 Precision Speed 的契约和数据范围。双仓受控联调仍不代替目标 AppID 真机、真实数据迁移和生产切换签收。

# API 文档

[`api-design.yaml`](api-design.yaml) 是 API 设计的唯一真相源，本身是标准 OpenAPI 3.1，可直接导入 ApiFox 或 Scalar。先改设计再改实现。[`api-scope-design.md`](api-scope-design.md) 记录作用域与能力分类的目标设计（提案，未实施），能力实现状态见[平台能力路线图](../platform-capability-roadmap.md)。本页下方仍列现行契约。

## 生成和预览

```sh
make docs
```

`make docs` 先运行 `make openapi-check`（`cargo api-docs --check`、[`scripts/check-api-design.py`](../../scripts/check-api-design.py) 的设计对账与 [`scripts/check-api-docs-counts.py`](../../scripts/check-api-docs-counts.py) 的计数对账），校验通过后用 [Scalar CLI](https://scalar.com/tools/cli/getting-started) 预览现有 JSON 并监听文件变动，不会自动重写文件。打开 `http://127.0.0.1:8081`。不启动 Hub 或连接 PostgreSQL；需要 Node.js 和 `npx`，首次运行或更新 CLI 可能需要联网。Scalar CLI 的预览命令不提供绑定地址参数，仅在可信开发环境使用，不要把文档端口加到 FRP 或公网反代。端口占用时可运行 `make docs DOCS_PORT=8082`；以 `Ctrl+C` 停止。没有 Make 时可运行 `cargo api-docs --check && python3 -B scripts/check-api-design.py && python3 -B scripts/check-api-docs-counts.py && npx --yes @scalar/cli@latest document serve docs/api/openapi.json --watch --port 8081 --no-input`。

`make openapi` 封装 `cargo api-docs`，从 Rust 源码导出 OpenAPI 3.1 JSON，不需要数据库。接口变更时，先更新 [`api-design.yaml`](api-design.yaml)，再改实现并运行 `make openapi`，将生成的 [`openapi.json`](openapi.json) 与 [`openapi-service.json`](openapi-service.json) 随 Rust 源码一起提交。`make openapi-check` 不会重写文件，它证明三件事：生成物与源码同步、生成物与设计一致、本页声明的计数与生成物一致。

`make openapi-target` 面向设计已写定、实现尚未跟进的阶段：它列出设计与实现的差异（差异就是待办清单，不因此失败），并把设计导出为 `target/api/api-design.json`（`target/` 已在 `.gitignore` 中，不提交）。

[`api-design.yaml`](api-design.yaml) 是唯一设计文件，本身是标准 OpenAPI 3.1 文档，可直接导入 ApiFox、Scalar 或任何 OpenAPI 工具查看分组、参数与 schema。它不派生第二份设计文件。每个分组用 `x-gate` 标注唯一的启停门：**分组 = 门，不按交付批次划分**——同一分组内所有操作共用同一个门与同一种失败形态，加一个开关就要加一个分组。门的闭集以及「配置域 → 分组」的对应关系见[配置域与 API 分组](../platform-configuration-domains.md#五与-api-分组的对应)，顶层 `x-modules` 登记合法模块名。`scripts/check-api-design.py` 以设计文件为期望值，逐项比对生成物的分组名与 `x-gate` 取值，缺分组、缺门或值不同都失败。

## 接口范围

本节以两册生成物为唯一事实来源：[客户端册 `openapi.json`](openapi.json) 与[服务间册 `openapi-service.json`](openapi-service.json)。两册都由 `cargo api-docs` 从源码导出，合计 50 条路径、69 个操作；`cargo api-docs --check` 校验它们是否与源码同步，[`scripts/check-api-design.py`](../../scripts/check-api-design.py) 逐条核对方法、路径、分组、认证与分组的 `x-gate` 是否与设计文件一致，[`scripts/check-api-docs-counts.py`](../../scripts/check-api-docs-counts.py) 再核对本页与[接入报告](../miniapps/precision-speed/api-integration-audit.md)声明的路径、操作计数是否仍与本页表格和生成物一致。

### 两册分工

| 册 | 文件 | 面向 | 规模 |
| --- | --- | --- | --- |
| 小程序客户端 | [`openapi.json`](openapi.json) | 小程序直接请求的 `/api/v1/apps/{app}/**` | 49 条路径、67 个操作 |
| 服务间回调 | [`openapi-service.json`](openapi-service.json) | 微信服务器安全模式回调 `/webhooks/wechat/apps/{app}` | 1 条路径、2 个操作 |

- 两册路径集合不相交，`operationId` 在全部文档内全局唯一。[路由请求测试](../../tests/requests/openapi.rs)断言标准启动注册的方法/路径集合恰为两册之并集，并检查每个 `operationId` 不重复、每个展示标签至少挂一个实际操作。因此不存在「装了没导出」或「导出了没装」的标准路由。
- 服务间册只有 `GET/POST /webhooks/wechat/apps/{app}`，不在 `/api/v1/apps/{app}` 前缀下，不接受小程序 Bearer。它是唯一微信消息回调路径，按应用显式绑定、默认关闭；可为该应用挂载客服文本或媒体审核回执等实际持久消费者。GET 原样回显挑战；POST 对已注册消费者只在提交或持久等价后回 `text/plain success`；被明确忽略的已验类型不等于业务收件，未注册且未标记忽略的类型不确认。A2 不使用 Bearer 或 JSON 错误信封；K1 不新增客服 HTTP。[回调用法](../wiki/wechat.md#安全回调)
- 两册都不含 Loco 探针和 `/internal/` 前缀（微信取图审核路由属于后者）。`/platform/avatar` 的 HEAD 是显式声明并导出的操作，不属于框架隐式 HEAD。
- `docs/api/openapi-controlled.json` 已删除；导出器发现该文件会直接报错并要求先移除。

### 查询参数与 422 键名回显

所有入口严格拒绝接口未声明的查询键，不为任何前缀开特例。被拒绝时返回 `422 invalid_input`，并在 `details.issues[]` 逐条回显键名，客户端据此定位自己（或工具）多带的参数：

```json
{"code":"invalid_input","message":"请求数据无效",
 "details":{"issues":[{"field":"query","key":"_wx_redirect","reason":"unknown"}]}}
```

- `field` 固定为 `query`，描述查询串本身，不与已知键自己的 `field`（如 `limit`、`expectedRevision`）混用。
- `key` 是客户端原始键名，回显前收敛：只保留可打印 ASCII（其余显示 `?`），超过 64 字节截断并以 `...` 结尾，单次响应最多 16 条。
- `reason` 为 `unknown` 表示接口未声明该键，为 `invalid` 表示已声明的键取值不合法或重复出现。
- 查询串语法或百分号编码损坏仍为 `400 bad_request`，不带键名。
- 典型来源是微信开发者工具的 `redirect: "manual"` 自动追加的 `_wx_redirect`，真机不带；用法见[查询参数被拒绝时](../wiki/precision-speed.md#查询参数被拒绝时)。

### 客户端册：标准启动注册（平台能力）

路径相对 `/api/v1/apps/{app}`，带 `platform-auth`、`platform-profile`、`platform-phone`、`platform-avatar`、`platform-files`、`platform-capabilities` 标签。本组共 16 条路径、23 个操作。默认环境的应用列表为空，未启用应用或能力的入口拒绝请求。

| 路径 | 方法 | 操作数 |
| --- | --- | --- |
| `/platform/auth/me` | GET | 1 |
| `/platform/auth/sessions` | POST | 1 |
| `/platform/auth/sessions/current` | DELETE | 1 |
| `/platform/avatar` | DELETE, GET, HEAD | 3 |
| `/platform/avatar/uploads` | POST | 1 |
| `/platform/avatar/uploads/{uploadId}` | PUT | 1 |
| `/platform/capabilities` | GET | 1 |
| `/platform/files` | POST | 1 |
| `/platform/files/{uploadId}` | GET, POST, PUT | 3 |
| `/platform/phone` | DELETE | 1 |
| `/platform/phone/verifications` | POST | 1 |
| `/platform/privacy/consents` | GET, POST | 2 |
| `/platform/privacy/consents/{purpose}` | DELETE | 1 |
| `/platform/privacy/data` | DELETE, GET | 2 |
| `/platform/privacy/notice` | GET | 1 |
| `/platform/profile` | GET, PATCH | 2 |

- 资料副本与擦除只走 `/platform/privacy/data`。旧 `/me/personal-data` 的 GET 和 DELETE 都返回 `404`，不重定向，也不保留别名。[本人资料用法](../wiki/privacy.md)
- 会话提供登录、当前身份及当前会话撤销；本人查询和撤销要求同应用 Bearer。
- 资料功能要求应用显式配置声明，声明可匿名读取；其余本人接口需同应用 Bearer。普通资料返回昵称和修订；启用头像时，`avatar` 分别表达当前有效图和在途候选。手机号验证与解绑、头像默认关闭；完整手机号只在有合法绑定的本人副本中返回。
- F1 默认关闭，启用要求独占私有 Local 根。签发、上传、读取分别是 `POST /platform/files`、`PUT`/`POST /platform/files/{uploadId}`、`GET /platform/files/{uploadId}`；上传用先 grant 后 file 的 multipart，除表单凭据外还要求同应用会话 Bearer，`204` 仅表示暂存。同一成员同时接受 `PUT` 与 `POST`，两者语义、校验与响应完全相同——小程序的上传 API 固定为 POST multipart，没有方法可选项。没有通用的完成或列表 HTTP。
- K2 客服回复、W1/W2 反馈、S1/S2 订阅尚未正式接线。M1 的审核图字节入口只供微信，不属于小程序客户端路由。

### 客户端册：精准测速公开读取

路径相对 `/api/v1/apps/{app}`，带 `precision-speed-candidates` 标签。本组共 2 条路径、2 个操作，都只有显式声明的匿名 GET；框架隐式 HEAD 不计入导出操作。两个入口都只对显式绑定并启用 `product: precision-speed` 的应用挂载；候选不再有独立能力开关，自查另有自己的启用开关。

| 路径 | 方法 | 操作数 |
| --- | --- | --- |
| `/precision-speed/candidates` | GET | 1 |
| `/precision-speed/public-egress` | GET | 1 |

- 匿名选站的应用门与社区相同：应用键必须显式声明并启用 `product: precision-speed`。旧的 `capabilities.speed_test_candidates` 已退役，配置里再写会被预检拒绝。只接受 `use_ip_hint`、`has_system_proxy` 两个可选布尔查询键，各键至多一次。没有合格发布源时 `503` 且不带 `Retry-After`；`429` 只按正秒 `Retry-After` 等待。旧 `/speed-test-candidates` 已退役并返回 `404`，无别名。[候选入口与部署约束](../miniapps/precision-speed/ingress.md)
- 公网出口自查没有独立启用开关：可信来源可确认时按限额返回 `ipAddress`，否则 `503`；畸形查询 `400`、提供任何查询字段 `422`、限额 `429` 带正秒 `Retry-After`，其他方法 `405` 带 `Allow`。它报告 Hub 本次观测到的连接地址，既不是设备网卡地址，也不代表节点可达。[自查用法及入口前提](../wiki/precision-speed.md#自查本次连接的公网出口)

### 客户端册：标准装配的文字社区

路径相对 `/api/v1/apps/{app}/precision-speed/community`，带 `precision-speed-community` 标签，共 19 条路径、24 个操作，随标准启动挂载。社区是部署级模块：`settings.products.precision_speed.community.enabled=false` 时整组路由不注册，这些路径返回 `404`（不是 `503`）。OpenAPI 是静态生成的，仍列出全部路径；以部署配置为准。应用键必须声明 `product: precision-speed`，否则返回 `not_found`；社区不需要任何部署秘密。旧社区根 `/api/v1/apps/{app}/community/**` 已返回 `404`，不保留别名。

| 路径 | 方法 | 操作数 |
| --- | --- | --- |
| `/images/{imageId}/{variant}` | GET | 1 |
| `/me/context` | GET | 1 |
| `/me/drafts/{draftId}/images` | POST | 1 |
| `/me/drafts/{draftId}/images/{imageId}` | DELETE, PUT | 2 |
| `/me/drafts/{draftId}/submission` | GET | 1 |
| `/me/images/{imageId}` | DELETE | 1 |
| `/me/posts` | GET | 1 |
| `/me/posts/{postId}` | GET | 1 |
| `/posts` | GET, POST | 2 |
| `/posts/{postId}` | DELETE, GET | 2 |
| `/posts/{postId}/image-grants` | POST | 1 |
| `/posts/{postId}/replies` | GET, POST | 2 |
| `/posts/{postId}/revisions` | POST | 1 |
| `/replies/{replyId}` | DELETE | 1 |
| `/reports` | GET, POST | 2 |
| `/reports/{reportId}` | GET | 1 |
| `/reports/{reportId}/resolution` | POST | 1 |
| `/topics` | GET | 1 |
| `/topics/{topicId}/posts` | GET | 1 |

- 已交付的是文字帖、回复、作者状态、删除与修订，以及话题搜索与话题聚合读。话题只能随发帖提交（`topics` 最多 5 条，可给已有 `topicId` 或新名字），在帖子摘要里最多返回 2 条、详情里最多 5 条；没有独立的话题创建、改名或删除 HTTP。
- 首提与重提的提交 DTO 里，`imageIds` 是有序图片槽清单（0–9 个互不相同且属于同草稿、同会话且已 `ready` 的 `imageId`），形状与归属非法时按零基 `index` 回 `422 invalid_input`，不再返回 `not_implemented`。`scoreReport` 已交付：请求体形如 `{resultId, expectedRevision}`，只接受同应用、当前已登录本人、未删除未过期的私存成绩；修订时省略表示继承、`null` 清空、对象替换。公开投影只带 `attachment` 快照 `{source:"userShare", downloadBps, uploadBps, latencyMs}`，不含 `resultId`、节点、IP 或原报告。快照不可变：成绩撤榜、到期或删除都不回写帖子。
- 举报与维护已在标准册内：`POST /reports` 供已登录用户举报他人公开文字，`GET /reports`、`GET /reports/{reportId}` 与 `POST /reports/{reportId}/resolution` 只对当前应用的维护者开放，非维护者得 `403`。授权与 `/me/context` 的 `canModerate` 读同一张 `precision_speed_community_moderation_maintainers` 角色表：前者在事务内加共享锁判定，后者供前端发起请求前判断能否进入维护流程。详情返回举报时的公开版正文与 `targetRevision`；已公开文字不可修订，下架与作者墓碑保留原文字，因此取证内容不会随后续状态漂移。处置按 `expectedTargetRevision` 校验并在幂等键下重放，队列默认只列未处理案件。旧测试夹具前缀 `/api/v1/apps/{app}/test-community-cases/**` 已退役，标准装配返回 `404`。

### 客户端册：精准测速成绩与榜单

路径相对 `/api/v1/apps/{app}/precision-speed`，带 `precision-speed-results` 标签，共 10 条路径、13 个操作。应用必须显式绑定并启用 `product: precision-speed`；读取使用既有 `Authorization: Bearer`，匿名榜单与比较不消费会话。

| 路径 | 方法 | 操作数 |
| --- | --- | --- |
| `/comparisons` | POST | 1 |
| `/guest-credentials` | POST | 1 |
| `/leaderboard` | GET | 1 |
| `/me/results` | GET | 1 |
| `/me/results/receipts/{action}/{key}` | GET | 1 |
| `/me/results/{resultId}` | DELETE, GET, PUT | 3 |
| `/me/results/{resultId}/claim` | PUT | 1 |
| `/me/results/{resultId}/claim-preview` | POST | 1 |
| `/me/results/{resultId}/publication` | DELETE, PUT | 2 |
| `/me/results/{resultId}/publication-preview` | GET | 1 |

- 本人结果读、删、公开与撤回复用应用会话和 `CredentialFacts`；未认证、跨应用或撤权按既有错误语义拒绝，不回退成匿名或游客。本人列表 `GET /me/results` 按完成时间与结果 ID 倒序；匿名榜单按下载速率排序（见下条）；两者排序口径不同，游标也不可互换。本人列表 `limit` 1–50，`cursor` 为不签名的不透明游标，换账号重放只看到自己的行。
- 部署前置：应用需在 `settings.products.precision_speed.results_deployment_env` 引用一个独立的部署秘密（内容为「部署 UUID」）；缺失时不装配成绩路由，本人读写与榜单返回 `503 service_unavailable`。这不涉及任何数据库用途登记。
- 上报由**部署配置**控制，不是用户设置：`settings.products.precision_speed.results.reporting_enabled`（环境变量 `PS_RESULTS_REPORTING`，默认 `true`）关闭后，`PUT /me/results/{resultId}` 返回 `200 {"outcome":"disabled"}` 且不落库、不占原动作键，已存数据仍可读删与公开撤回。该接口不要求同意代次，带旧 `consentRevision` 字段按未知字段 `422` 拒绝。上榜与匿名比较是产品直接功能，不设部署开关：预览、发布、榜单读取与比较无条件可用，没有对应的 `403` 错误码。旧的 `/me/results/reporting`（用户开关读写）与 `/me/results/reporting-consent`、四张用途登记表均已删除，无别名。
- 匿名榜单无 `roundId`、主体、设备或网络字段，`source` 固定为 `userShare`；排序按下载速率、完成时间、发布时间、公开 ID 依次倒序，上行速率只展示不参与排序；游标键含下载速率，旧口径的游标令牌一律按 `422 invalid_input` + `details.kind="cursor_invalid"` 拒绝，客户端重拉第一页；比较使用 POST 避免读数进入 URL，少于 20 条时两个百分位均为 `null`。
- 游客凭证签发（`POST /results/guest-credentials`）是匿名安全动作，不需要认证头，也不接受 `Idempotency-Key`（带动作头按 `422 invalid_input` 拒绝）。它按应用限流：同一应用每 60 秒最多 60 次，超配额返回 `429`（`code` 为 `too_many_requests`，带 1–60 的整数秒 `Retry-After`）；限流不影响已持有 `PrecisionGuest` 令牌的保存、读取与回执。
- 游客认领（`claim-preview`、`claim`）已实现：游客凭证签发后以 `Authorization: PrecisionGuest <opaque>` 保存成绩，登录后凭短票认领到账号。首次绑定不可改绑；已被其他账号认领返回 `409 conflict` + `details.kind="claim_conflict"`。`claim` 的回执查询在短票过期时返回 `outcome: "unresolved"`，不伪造已应用。
- 原动作回执的 `action` 取 `save|delete|claim|publish|unpublish`，`save` 的键为轮次 UUID，其余为原动作键。命中原动作返回 `applied`，查不到返回 `unresolved`，不据此判定「未写入」。未列出的动作返回 `422 invalid_input`：用户开关作废后 `reporting` 也在其中，`consent-grant`／`consent-withdraw` 不保留。
- 该接口的正式启用仍需真实配置开关与生产部署输入；当前 `cargo api-docs` 只声明契约，派生自控制器签名与上述配置。

### 客户端册：示例小程序 `miniprogram-demo` 的条目

路径相对 `/api/v1/apps/{app}/miniprogram-demo`，带 `miniprogram-demo` 标签，共 2 条路径、5 个操作，随标准启动挂载。应用键必须显式声明并启用 `product: miniprogram-demo`，否则返回 `404`；五个入口都要求同应用 Bearer 会话。它是给 Bruno 与联调用的 CRUD 靶子，不提供分页、批量或审计字段。[用法](../wiki/miniprogram-demo.md)

| 路径 | 方法 | 操作数 |
| --- | --- | --- |
| `/items` | GET, POST | 2 |
| `/items/{itemId}` | DELETE, GET, PATCH | 3 |

- 列表按 `id` 升序返回本应用全部条目；创建由服务端生成 UUID。标题裁剪后须为 1–80 个字符，`done` 缺省 `false`；未知字段、空 `PATCH` 与多余查询键均为 `422 invalid_input`，非 UUID 的 `itemId` 与不存在的条目同为 `404`。旧路径 `/demo-b/items` 与旧产品键 `demo-b` 已退役，均无别名。
- 响应一律 `Cache-Control: no-store`；跨应用访问不区分「别人的 id」与「不存在的 id」。

### 候选契约现状

候选响应已随 `377594e` 切换为目标契约，并在 T2 按 T5 实测补齐吞吐端点，**不在「未合入」之列**：

`version`、`snapshotVersion`、`asOfMs`、`expiresAtMs`、响应级 `download` 与 `candidates[]`，每项含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`downloadUrl`（仅 `node`）、`uploadUrl`、`control`、`budget`。下行源由部署配置 `settings.products.precision_speed.candidates.download_source` 决定取直链（`direct`）还是节点（`node`），模板默认 `node`；两个取值描述的是下载方式而非供应商。两种方式各只有一条路径，不存在回退或混合：`direct` 的地址在响应级 `download.url`（`{"url": "https://…", "source": "direct"}`，部署方配置的固定地址，`Range` 分段读、只接受 `206`），候选不带 `downloadUrl`；`node` 的地址在每条候选的 `downloadUrl`（该节点自己的 `/download`），响应级只有 `{"source": "node"}`、没有 `url`。`download.source` 显式标出下载方式，客户端按它分派测量协议（直链走 `Range` 分段、节点走 `?size=`），不靠比对主机名或 URL 形状；换方式或换 CDN 都只改配置并重启。节点端点只剩两个：延迟走 `wss://…/ws`，上传走同主机同端口的 `https://…/upload`；缺 upload 端点或与 socket 跨主机跨端口即整节点不下发。响应级直链地址与节点模式的候选 `downloadUrl` 都必须落在该应用的 `requestdomain` 里，未登记的节点在节点模式下不下发。查询参数只有 `has_system_proxy`、`use_ip_hint`；`network_type` 已移除，携带即 `422`。

`candidates` 一次返回当前目录里通过白名单与健康校验的节点，按读侧打分从高到低排列、按实际 WSS 目的地去重，最多 6 条。6 是客户端选站阶段的探测预算口径（客户端对每条候选各做一次延迟交换），不是目录规模或择优名额：上限与目录里有几个合格节点无关，超上限时按打分截断，少于上限时全出；最终选站仍由客户端按实测延迟定稿。

打分顺序只看「更可能代表用户带宽」：同运营商（同网）优先于跨网，其后是同市、同省、到用户省份省会的距离、证据新鲜度与健康档位。地域来自 `use_ip_hint=true` 时 XDB 双栈查得的省市与运营商；不开启归属提示时只剩新鲜度与健康档位，同分按候选 ID 字典序，因此同一输入下的顺序可复现。两种下行方式都出满上限：`node` 下每条候选自带自己的 `/download`，下载与上传因此始终落在同一个节点；成绩按 `(nodeId, methodId)` 归档时不会把一个节点的下行记到另一个节点名下。

`budget` 的上限由 `settings.products.precision_speed.budget` 配置，默认每方向「10 秒或流量上限，先到先停」：`downloadMaxMs`／`uploadMaxMs` 为 `10000`，`downloadMaxBytes` 为 `10000000000`（10 GB），`uploadMaxBytes` 为 `1000000000`（1 GB），`totalMaxBytes` 为两者之和 `11000000000`；`selectionMaxMs`（默认 `1200`）与 `selectionMaxRequests`（固定 `1`）不随该配置变化。OpenAPI 里的 `maximum` 就是配置预检使用的上界。

生产链路还缺已启用的微信双栏读取和真实健康／计量写入证据（两个作业已交付但默认关闭），全部证据齐备前候选仍返回 `503`；`200` 只由隔离 Rust 用例用合成证据验证。[`add-precision-speed-testing`](../../openspec/changes/archive/2026-12-07-add-precision-speed-testing/proposal.md) 的任务勾选状态反映的是**真实适配器、真实外呼与生产签收**，不反映契约形状——契约本身已实施。

[交付与验证覆盖](../miniapp-platform-roadmap.md#交付与验证覆盖)区分冻结实测、静态对照和生产签收。

## 新增接口

1. 用 Loco 注册 `/api` 下的接口。在 handler 上使用 `#[utoipa::path]` 声明 HTTP 方法、完整路径、参数和响应。分组按门划分，不按交付批次划分：平台能力按域用 `platform-auth`、`platform-profile`、`platform-phone`、`platform-avatar`、`platform-files`、`platform-capabilities` 标签，精准测速用 `precision-speed-candidates`、`precision-speed-community`、`precision-speed-results`，示例小程序用 `miniprogram-demo`，微信回调使用服务间册的 `wechat-callback` 标签。新分组要在 [`api-design.yaml`](api-design.yaml) 的 `tags` 里同时给出唯一 `x-gate`，并在 [`src/openapi.rs`](../../src/openapi.rs) 的 `GroupGates` 注入同名同值；两处不一致时 `make openapi-check` 失败。
2. 请求和响应 DTO 从 `utoipa::ToSchema` 生成 schema。分页响应引用具体的 `Page<T>` 类型。错误响应可用 `(status = 404, response = ApiError)` 引用共享定义，其中 `x-request-id` 是响应头。
3. 将标注后的 handler 放入 [`ApiDoc` 的 `paths(...)`](../../src/openapi.rs) 清单，客户端操作进 `ApiDoc`，服务间回调进 `ServiceApiDoc`；再运行 `cargo api-docs` 同时更新两册 JSON。接口行为和验收场景继续记录在 OpenSpec。

CI 先运行 `cargo api-docs --check` 检查两册导出文件是否同步，再运行 `python3 -B scripts/check-api-docs-counts.py` 校验本页与接入报告里的路径、操作计数。[路由请求测试](../../tests/requests/openapi.rs)比较标准启动注册的方法/路径集合与两册之并集，断言两册不相交、每个 `operationId` 全局唯一、每个展示标签至少挂一个实际操作，并对退役路径（旧社区根 `/community/**`、`/test-community-cases/reports`、`/test-community-cases/moderation/reports`）断言 `404`。候选真实回环测试另验条件 `Retry-After`、超时、HEAD、Allow 和 JSON，其他操作的协议由各自用例覆盖。

修改接口行为时，按 OpenSpec 验收场景补充或更新适用的 Bruno 用例，并与接口和 OpenAPI 一起提交。通过运行中的服务检查状态码、稳定错误码和关键响应字段。[Bruno 用例目录与运行方式](../../tests/bruno/README.md)

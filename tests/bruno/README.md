# Bruno 接口测试

集合分两条运行路径，用例目录也分开：`tests/bruno/` 下除 `live/` 之外的套件打**合成夹具**，`tests/bruno/live/` 打**真实环境**。两条路径的断言不同，因为受控夹具能造出配额、闭锁和隔离，而真实环境只有已部署的那一套配置。

## 真实环境

```sh
# 目标默认 http://127.0.0.1:5150；也可用 --base-url 或 BRUNO_LIVE_BASE_URL 指向其他实例
python3 tests/bruno/run.py --target live all
python3 tests/bruno/run.py --target live live-results
```

真实环境路径不构建夹具、不建 schema、不读写 `TEST_DATABASE_URL`，只要求目标实例可达。运行前由 `live_preflight` 核对两件事：`/_health` 返回 `200 {"ok":true}`，以及 `/api/v1/apps/precision-speed/precision-speed/leaderboard` 不是 `404`（说明 `precision-speed` 已按 `settings.platform.apps` 登记并绑定测速产品）。任一不满足直接失败，不会先跑用例再猜原因。

| 套件 | 目录 | 请求数 | 验证面 |
| --- | --- | ---: | --- |
| `live-smoke` | `smoke` | 2 | 复用冒烟：健康与就绪探针。 |
| `live-candidates` | `live/precision-speed/candidates` | 8 | 真实应用键的候选 `200` 正文（版本、快照、候选形状）、提示参数、HEAD、未知应用 `404`、未知／退役查询键、重复键、坏编码 `400`、开发者工具追加键 `422`。 |
| `live-results` | `live/precision-speed/results` | 33 | 游客凭证签发与方法／应用边界、空主体 `404`、上报 `200`、同体重放、同键异体 `409 idempotency_conflict`、未来偏移与超上限 `422 result_ineligible`、多余字段、坏轮次 `404`、列表与单条读取、他人游客 `404`、保存与删除回执、删除缺前置条件 `422`、版本不符 `409 revision_conflict`、删除后不可读、公开／撤回／认领／认领预览的账号会话限制。 |
| `live-leaderboard` | `live/precision-speed/leaderboard` | 12 | 匿名榜单页形状与脱敏、`limit` 上下界、坏游标 `cursor_invalid`、未知查询键与应用 `404`、匿名比较 `200`（样本不足百分位为 `null`）、比较的字段拒绝、`GET` 方法不允许。 |
| `live-public-egress` | `live/precision-speed/public-egress` | 4 | 未启用时闭锁 `503`、HEAD 无正文、查询键拒绝 `422`、未知应用 `404`。 |
| `live-community` | `live/precision-speed/community` | 16 | 公开帖子流与话题搜索的游客读取、分页与查询拒绝、帖子不存在／标识非法 `404`、上下文与发帖／回复／提交／草稿图片预留、注销、封存、帖子取图授权与取图的未认证 `401`。 |
| `live-auth` | `live/platform/auth` | 19 | `/platform/profile`、`/platform/avatar`、头像上传、隐私同意、手机号解绑与验证、本人副本与擦除、会话撤销的未认证 `401` 与 `WWW-Authenticate: Bearer`；隐私声明游客可读；无效登录码 `400`、缺请求体 `400`、空对象 `422`、未知应用 `404`；旧 `/me` 已退役 `404`。 |

请求数与 [`run.py`](run.py) 的 `LIVE_SUITES` 逐项一致；[`test_run.py`](test_run.py) 同时校验两张表的预期计数与集合实际文件数，并防止把带子目录的文件夹登记进 `LIVE_SUITES`（`bru run` 不递归子目录，会静默跑 0 条）。

### 脏数据与清理

真实环境写入只发生在 `live-results`，且都落在本轮新签发的游客主体上：

- 结果为私有记录，流程末尾用正确的 `X-Expected-Result-Revision` 与 `Idempotency-Key` 删除，并在同一轮的后续用例断言已不可读；公开、认领和榜单都只做未认证断言，不写入。
- 游客凭证、回执与私存记录都带 TTL（凭证 `guest_ttl_ms`，回执 `receipt_ttl_ms`，成绩 `retention_ms`），中途中断留下的行不再被引用，到期由既有保留任务清理。运行器不额外删除这些行：应用没有撤销凭证的公开接口。
- 幂等键、轮次 UUID 和删除动作键都在 `script:pre-request` 里按轮生成。写死的键会与上一轮留在共用开发库里的回执相撞，让「版本不符」变成「幂等冲突」——这条是实测踩到的。
- 真实环境跑的是开发库，用例不写任何需要账号会话的数据（社区发帖、资料、头像、手机号），因此不会产生绑定真实主体的残留。

## 合成夹具

从仓库根目录运行。先按 [验证环境](../README.md) 注入专用回环 PostgreSQL 的 `TEST_DATABASE_URL`，并确保 `bru` 和 Python 3 在 `PATH` 上。

```sh
python3 tests/bruno/run.py all
```

也可以将 `all` 替换为下表的单套名称。各示例进程绑定 `127.0.0.1`，使用系统分配的端口；运行器仅接受示例返回的回环地址，不读取外部 `baseUrl`。每套单独建 schema 并在 TERM 后等待清理，社区文字与维护分别初始化；不复用一次性登录码或合成会话。

| 套件 | 示例 | 请求数 | 验证面 |
| --- | --- | ---: | --- |
| `auth` | `bruno_sessions` | 28 | 健康、就绪、两应用签发和撤销、跨应用隔离、错误与头；合成身份使用相同的 OpenID；旧 `/me`、`/sessions`、`/privacy-notice` 与旧头像预留路径均已退役 `404` 且不重定向。 |
| `callback` | `bruno_wechat_callback` | 5 | 合成握手、签名拒绝、接收和重复确认、停用应用。 |
| `privacy` | `bruno_profile_privacy` | 70 | `/platform/privacy/data` 本人副本和确认擦除、`/platform/profile`、手机号、F1 头像上传、审核登记和候选隔离；头像 `HEAD` 的 `405` 与 `Allow` 契约；`/platform/files` 预留—上传—读取主链路、`PUT` 与 `POST` 两条同义上传通道（含缺 grant 的 `422` 与重放 `409`）与跨应用读取 `404`。 |
| `files` | `bruno_private_files` | 7 | 正常、错应用、错字段、超限、封存冲突和写入暂时失败。 |
| `text` | `bruno_precision_speed_community` | 28 | 游客和作者视图、跨应用会话、审核失败、重提、回复、删除、会话撤销、旧路径不可达，以及 `imageIds` 形状错误与 `scoreReport` 引用不存在的成绩按字段拒绝。 |
| `moderation` | `bruno_precision_speed_community` | 22 | 标准路由上的举报、队列、详情、下架、重放与跨应用拒绝；维护角色由合成 `precision_speed_community_moderation_maintainers` 行提供。 |
| `topics` | `bruno_precision_speed_community` | 10 | 话题提交、搜索、聚合、删除、坏凭据与非法查询；聚合仅缺凭据时按游客读取。 |
| `candidates` | `bruno_precision_speed_candidates` | 14 | 匿名与两应用候选、参数拒绝（含退役键、重复键、坏编码与开发者工具追加键）、无节点、独立应用配额及安全响应头；旧 `/speed-test-candidates` 与旧 `speed-tests` 前缀均为 `404`。只断言失败码、响应头和脱敏；`200` 候选正文由 `live-candidates` 在真实环境断言。 |
| `public-egress` | `bruno_precision_speed_public_egress` | 7 | 合成覆盖反代下的公网出口自查：`200 {"ipAddress":"…"}`、HEAD 无正文、参数拒绝、配额与两应用隔离；无需会话，只保存计数；旧 `network-info` 前缀已退役 `404`。 |
| `results` | `bruno_precision_speed_results` | 2 | 游客凭证签发的受控配额：夹具先把 A 应用每分钟 60 次名额用满，用例断言超配额 `429` + 整数秒 `Retry-After` 与公共错误信封，再断言另一应用仍 `201`。 |
| `miniprogram-demo` | `bruno_demo_b` | 25 | 测试靶子的 CRUD 闭环：登录、空列表、创建、列表、单条、逐字段更新、删除与删除后 `404`；以及 `401`、非 UUID 的 `404`、未知字段／空 PATCH／超长标题／多余查询键的 `422`、`415`，和同产品跨应用、其他产品应用键与未登记应用的隔离；旧产品路径段 `demo-b` 已退役 `404`。 |

夹具套件与 `live/` 分开存放，同一条用例不会在两个目标下用条件分支切换断言：夹具断言受控的失败语义（闭锁 `503`、独立配额、两应用隔离），真实环境断言已部署实例的实际契约（真实候选正文、真实榜单形状、游客成绩全流程）。夹具 `candidates` 的 `200` 与健康／计量链路由隔离 Rust 用例覆盖（`tests/precision_speed_candidate_chain.rs`），不在 Bruno 中断言。夹具 `results` 只覆盖签发配额：签发配额是固定常量，没有配置项可以调小，因此由夹具自己先用满名额，超配额边界本身由 `tests/precision_speed_results_http.rs` 逐次签发覆盖。

全量包含一次冒烟；各套件的期望请求数由 [`run.py`](run.py) 校验。运行器保留 `--noproxy`、`--bail`、`--reporter-skip-all-headers` 和 `--reporter-skip-body`。即使 Bruno 返回成功，只要请求重复、漏跑、跳过或断言未通过，运行器仍失败。保留的 `target/bruno/<套件>-summary.json` 只含套件名和计数；原始 stdout/stderr 不转存，原始 JSON 和 F1 临时环境文件只存在于本轮私有临时目录，退出后删除。强杀后不上传临时文件，按 [验证环境](../README.md) 回收一次性实例。真实环境路径写出同样的报告文件、同样只含计数。

## 能力跳过的实测

Bruno 无法启动进程，所以「缺依赖的配置会跳过域而不是拒启」这条用独立的脚本验证：

```sh
export TEST_DATABASE_URL="$(bash <一次性回环库脚本> | tail -n1)"
python3 -B tests/bruno/test_capability_skipped.py
```

[`test_capability_skipped.py`](test_capability_skipped.py) 用缺 `stable_token`、无回调、无私有存储的合成应用在回环端口上起一次真实实例（需要跑迁移，因此要独享回环库；脚本会建一个本轮专属 schema 并在结束时删除），然后同时核对两件事：启动日志里的 `capability_skipped` warn 带齐域与原因闭集字面量，以及 `GET /platform/capabilities` 的响应确实没有这些域。两个来源都基于同一份装配结果，只核对一个会漏掉另一侧偷偷重算的情况。

日志里的 `domain` 出现两次：前者是日志域（`platform`），后者是能力域（如 `profile.phone`）。脚本按带引号的能力域取值断言。

## 覆盖边界

真实环境只有已部署的一套配置和一个登记应用，成员级接口需要真实微信登录换码，因此以下成功路径不在 Bruno 中跑，改由隔离 Rust 用例覆盖，或在具备真实凭证的环境按下方「未覆盖项」手工验证：

- 账号会话的成功路径：`/platform/profile` 写入、头像上传与读图、隐私同意读写、手机号绑定与解绑、本人副本与擦除。这些接口在 Bruno 里只断言未认证 `401` 与请求形状错误。
- 成绩的账号侧动作：公开、撤回、公开预览、认领与认领预览、认领回执。真实环境只断言 `401`；游客侧的上报、读取、删除、回执是全流程断言。
- 社区写入：发帖、修订、回复、举报、待审提交、草稿图片预留与取消、取图。真实环境只断言 `401`／`404`；公开读路径是完整断言。
- 需要真实微信凭证的用例：`/platform/auth/sessions` 的成功换码、手机号快速验证、头像审核回调。Bruno 不可伪造，夹具路径用合成微信覆盖。
- 限流 `429`：真实环境按分钟计数且会污染共用配额，只在夹具断言。

## 契约来源

请求结构按套件查对应的 OpenAPI：`auth`、`privacy`、`files`、`candidates`、`results`、`text`、`moderation`、`live-*`、`miniprogram-demo` 查[标准客户端契约](../../docs/api/openapi.json)，`callback` 查[微信服务间回调契约](../../docs/api/openapi-service.json)。`moderation` 打的是 `/precision-speed/community/reports**` 标准路由，旧 `/test-community-cases/**` 夹具前缀已退役。Loco 探针和内部审核取图不在两册中。各套件按 OpenSpec 验收场景断言业务行为；事务、迁移、并发和受控依赖由 Rust 用例覆盖。不会调用真实微信或验证小程序真机。

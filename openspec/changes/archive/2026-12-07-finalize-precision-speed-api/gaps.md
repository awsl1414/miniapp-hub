# 实现差距清单

本文件是 precision-speed API 定稿后的**实现差距**，按批次分组，供后续实现变更逐批领取。
它不是 `finalize-precision-speed-api` 变更的交付范围：该变更只交付设计与规格，
本文件按批次记录实现差距：已交付批次在任务清单里勾选并注明提交，未交付批次保持未勾选，由实现变更承接。批次之间除 A 外可并行，A 是所有成绩数值的前提。

## 实施差距清单

| # | 差距（缺什么） | 位置 | 阻塞的规则／契约 | 批次 |
| --- | --- | --- | --- | --- |
| G01 | 预算默认与上界仍是下行 1 GiB、上行 100 MiB | `src/miniapps/precision_speed/catalog/publication_gate.rs:17-19`、`Budget` 的 `#[schema(maximum)]`（同文件 `~97-105`） | 契约 1.8：10,000,000,000 B / 1,000,000,000 B / 11,000,000,000 B | A |
| G02 | 预算配置默认值仍是旧值 | `src/miniapps/precision_speed/startup.rs:142-145` | 契约 1.8 | A |
| G03 | 部署配置仍写旧预算默认值 | `config/development.yaml:58-59`、`config/production.yaml:60-61`、`config/configuration-reference.yaml:515-535` | 契约 1.8、规则 7 | A |
| G04 | 读数上限默认仍是下行/上行各 1,000,000,000 | `src/miniapps/precision_speed/startup.rs:80-81`、`config/development.yaml:74-75`、`config/production.yaml:76-77`、`config/configuration-reference.yaml:582-587` | 契约 1.8：8,000,000,000 / 800,000,000 | A |
| G05 | 仍有独立 `max_submit_age_ms`（默认 1 小时） | `src/miniapps/precision_speed/startup.rs:59,79,103-104`、`src/miniapps/precision_speed/results/records.rs:21-23,156-161`、`config/development.yaml:69`、`config/production.yaml:71`、`config/configuration-reference.yaml:565-568` | 规则 3：提交窗 = `retention_ms` | A |
| G06 | `results` 配置映射仍传 `max_submit_age_ms` 给策略 | `src/miniapps/precision_speed/results/private_store.rs:619-624`、`src/miniapps/precision_speed/results/production/mod.rs` 的 `policy_from_config` | 规则 3 | A |
| G07 | `SaveBody` 缺 `intent` 字段 | `src/controllers/miniapps/precision_speed_results.rs:535` | 规则 2：自动/显式区分 | B |
| G08 | `save` 只看 `reporting_enabled`，无法按 `intent` 放行显式记录 | `src/miniapps/precision_speed/results/production/mod.rs:548-558`、`records.rs` 的 `ReportingPolicy` | 规则 2 | B |
| G09 | 游客凭证签发路由不存在（批次 C 已交付：`POST /results/guest-credentials`） | `src/controllers/miniapps/precision_speed_results.rs:73-95`（无该路由）、无 handler | 规则 1；契约 3.1 | C |
| G10 | 成绩写/读只解析 `Authorization: Bearer`，没有 `PrecisionGuest` 方案（批次 C 已交付：按 scheme 分支解析） | `src/controllers/miniapps/precision_speed_results.rs:101-150`（`Access::resolve`） | 契约 1.3；规则 1 | C |
| G11 | 凭证构造只接受账号主体（批次 C 已交付：支持游客主体） | `src/controllers/miniapps/precision_speed_results.rs` 的 `Access::credential`（`~150-185`） | 契约 1.3、3.2-3.5 | C |
| G12 | 认领预览与认领返回 `501`（批次 C 已交付：已接线短票） | `src/miniapps/precision_speed/results/production/mod.rs:958-982` | 契约 3.10-3.11 | C |
| G13 | OpenAPI 没有 `precisionGuest` 方案，成绩路由只声明 `sessionBearer`（批次 C 已交付：新增 `precisionGuest`/`precisionGuestClaim` 与 A/G、AG 组合） | `src/openapi.rs`、各 `#[utoipa::path(... security ...)]` | 契约 1.3 | C |
| G14 | 401 挑战只发 `Bearer`，没有 `PrecisionGuest` 或双挑战（批次 C 已交付：按路由发对应挑战） | `src/controllers/miniapps/precision_speed_results.rs:242-290`（`error_response`） | 契约 1.3 | C |
| G15 | `scoreReport` 只记录「是否提供」，携带即 `422 not_implemented` | `src/dtos/precision_speed_community/input.rs:265-267,308-310,333-335,500-508` | 契约第 6 节 | D |
| G16 | 没有成绩域到社区域的附件事实狭接口 | `src/miniapps/precision_speed/community/workflow/`、`posts/submission.rs` | 契约第 6 节 | D |
| G17 | 帖子公开投影没有 `attachment` 快照 | `src/dtos/precision_speed_community/output.rs`（`PostDetail`/`PublicPost`） | 契约第 6 节 | D |
| G18 | 409 用具体顶层码 `idempotency_conflict`/`revision_conflict`/`claim_conflict` | `src/controllers/miniapps/precision_speed_results.rs:242-290` | 契约 1.4：`conflict` + `kind` | E |
| G19 | 成绩游标错误返回裸 `invalid_input`，没有 `kind:"cursor_invalid"` | `src/controllers/miniapps/precision_speed_results.rs` 的 `list`/`leaderboard` 游标解码 | 契约 1.4、1.5 | E |
| G20 | 社区把能力未交付放在 `422 not_implemented` | `src/controllers/miniapps/precision_speed_community/http.rs:271-279` | 契约 1.4：`501` | E |
| G21 | 社区 `cursor_invalid`/`request_expired`/`upload_expired`/`media_invalid` 是独立顶层码 | `src/controllers/miniapps/precision_speed_community/http.rs:321-360` | 契约 1.4 | E |
| G22 | save 的 `disabled` 是裸对象，不是 `Receipt` 变体 | `src/miniapps/precision_speed/results/production/mod.rs:385-399`、控制器 `save`（`~640-665`） | 契约 1.9 | E |
| G23 | 话题搜索响应没有 `asOfMs` | `src/dtos/precision_speed_community/topics.rs`（`TopicSearch`） | 契约 1.5、5.4 | E |
| G24 | 话题搜索 `limit` 上限是 20 | `src/dtos/precision_speed_community/input.rs:47-58`（`TopicSearchQuery`） | 契约 1.5 | E |
| G25 | 预留配图首次成功返回 `200`，不是 `201` | `src/controllers/miniapps/precision_speed_community/media.rs:66-100`（`reserve`） | 契约 1.3 之后的 POST 规则（D13） | E |
| G26 | 社区 `Idempotency-Key` 接受任意 1–128 可打印字符 | `src/miniapps/precision_speed/community/receipts.rs:81-90`（`Action::new`） | 契约 1.6 | F |
| G27 | 社区要求 `X-Mutation-Started-At-Ms`，成绩不需要 | `src/miniapps/precision_speed/community/receipts.rs:81-90`、各社区控制器 `action()` | 契约 1.6（删除该头） | F |
| G28 | 社区删除帖子用查询 `expectedRevision`，不是请求头 | `src/dtos/precision_speed_community/input.rs:110-140`（`RemoveQuery`）、`precision_speed_community.rs` 的 `remove_post` | 契约 1.6 | F |
| G29 | 成绩删除头叫 `X-Expected-Revision`，与社区同名不同义 | `src/controllers/miniapps/precision_speed_results.rs:491-497`、`remove`/`withdraw` | 契约 1.6、D8 | F |
| G30 | 成绩 DTO 字段叫 `revision`（不透明字符串），与社区数值 `revision` 同名 | `src/miniapps/precision_speed/results/production/mod.rs:200-240,320-341` | 契约 1.2、D8 | F |
| G31 | operationId 成绩/榜单/公开是裸动词，社区有产品前缀 | 各控制器 `#[utoipa::path(operation_id=...)]` | 契约 1.2、D2 | F |
| G32 | 社区 `Page<T>` 与平台 `Page<T>` 同名 | `src/dtos/precision_speed_community/output.rs:10` | 契约 1.9、D3 | F |
| G33 | 话题搜索不接受 Bearer，无法返回视角字段 | `src/controllers/miniapps/precision_speed_community/topics.rs` 的 `search` | 契约 1.3、5.4 | F |
| G34 | 附件 `source` 设计为 `userShared`，榜单是 `userShare` | 旧设计 `openspec/changes/add-precision-speed-result-reporting/design.md`、社区附件投影 | 契约第 6 节、D9 | D |
| G35 | 旧设计文档仍写 `PublicItem` 含 `nodeId`/`nodeLabel`、附件含 `nodeLabel` | `openspec/changes/add-precision-speed-result-reporting/design.md`、`specs/.../spec.md` | D-06、契约 4.1、第 6 节 | G |
| G36 | OpenAPI 未随上述变更重生成 | `docs/api/openapi.json` | 全部 | G |
| G37 | Bruno 用例仍断言旧错误码、旧请求头、旧状态码 | `tests/bruno/miniapps/precision-speed/` | 全部 | G |
| G38 | `docs/api/README.md` 仍写 `scoreReport` 为 `422 not_implemented`、预算旧值 | `docs/api/README.md:112,117-133` | 契约第 6 节、1.8 | G |
| G39 | `docs/wiki/precision-speed.md` 的预算与上限说明仍是旧值 | `docs/wiki/precision-speed.md` | 契约 1.8 | G |
| G40 | `config/configuration-reference.yaml` 仍列 `max_submit_age_ms` 与旧预算 | `config/configuration-reference.yaml:515-587` | 契约 1.8 | G |
| G41 | 榜单与匿名比较通过 `Access::resolve(required=false)` 解析 `Authorization`，与「匿名入口不解析认证信息」不一致 | `src/controllers/miniapps/precision_speed_results.rs` 的 `leaderboard`/`comparison` | 契约 1.3、4.1-4.2 | F |

## 批次 A：数值与配置（规则 3、4、5、7）

已交付：`86c2bb6`（预算与读数上限对齐定稿契约，提交窗改为保留期）。

- [x] A.1 预算常量与 `Budget` schema 上界改为 10,000,000,000 / 1,000,000,000 / 11,000,000,000。
- [x] A.2 `BudgetSettings` 默认值与配置预检上界同步；`config/{development,production}.yaml` 与 `configuration-reference.yaml` 同步。
- [x] A.3 `ResultsSettings` 删除 `max_submit_age_ms`；`ReportingPolicy` 与 `records.rs` 的提交窗改用 `retention_ms`。
- [x] A.4 `max_download_bps`/`max_upload_bps` 默认改为 8,000,000,000 / 800,000,000；配置同步。
- [x] A.5 配置预检：写入已删除的 `max_submit_age_ms` 按未知键拒启。
- [x] A.6 用例：预算缺省/覆盖/越界、提交窗等于保留期、读数上限边界。

## 批次 B：`intent`（规则 2）

- [x] B.1 `SaveBody` 增加 `intent: "auto"|"explicit"`，缺省 `auto`，未知值 `422`。
- [x] B.2 `Results::save` 接收 `intent`；`auto` 受 `reporting_enabled` 约束，`explicit` 绕过开关。
- [x] B.3 两种 intent 都保留数值上限、未来偏差和 30 天提交窗判定。
- [x] B.4 用例：开关关闭 + `auto` → `disabled`；开关关闭 + `explicit` → 写入；`explicit` 超窗/超上限 → `422 result_ineligible`。

## 批次 C：游客凭证与认证（规则 1）

已交付：本提交（游客凭证、双认证与成绩认领），同时关闭 G09–G14。

- [x] C.1 新增 `POST /results/guest-credentials`，匿名，`201 {guestToken,expiresAtMs}`。
- [x] C.2 解析 `Authorization: PrecisionGuest <opaque>`；A/G 任选其一、不降级。
- [x] C.3 成绩列表/读取/保存/删除/回执接受 A/G；公开预览/发布/撤回只接受 A；认领为 AG。
- [x] C.4 `Access::credential` 支持游客主体；游客成绩按游客主体行保存。
- [x] C.5 实现认领预览与认领（当前 `501`），短票绑定应用/游客/原结果版/精确会话/账号。
- [x] C.6 401 挑战按 1.3 发 `Bearer`、`PrecisionGuest` 或双挑战。
- [x] C.7 OpenAPI 增加 `precisionGuest` 方案与 OR/AND 组合。
- [x] C.8 用例：游客签发→保存→登录→认领；双账号竞争；游客失效；跨应用凭据。

## 批次 D：附件 `scoreReport`（契约第 6 节）

已交付：提交 `feat: 发帖附件 scoreReport 落库与公开投影`（同时勾掉 G15–G17、G34）。

- [x] D.1 `CreatePost`/`RevisePost` 接受 `scoreReport:{resultId,expectedRevision}`；省略继承、`null` 清空、对象替换。
- [x] D.2 成绩域提供只读狭接口：同应用、当前已登录本人、未删除未过期的私存记录才给三个读数。
- [x] D.3 社区提交校验附件并保存不可变快照；公开投影输出 `attachment`（`source:"userShare"`，无节点/ID）。
- [x] D.4 不再保留「未交付」分支：附件已交付，`501 not_implemented` + `issues[...]` 的占位与 `HttpError::Unsupported` 一并删除，字段要么生效要么按 `scoreReport` 字段拒绝。
- [x] D.5 用例：本人可附、跨应用/非本人/已删除/已过期拒绝、版本冲突、继承/清空/替换、删除与到期不回写快照、附件不进榜单与比较池。

## 批次 E：错误与响应一致性

- [x] E.1 成绩 409 改为 `conflict` + `details.kind`；删除具体顶层码。
- [x] E.2 成绩游标错误加 `details.kind:"cursor_invalid"`。
- [x] E.3 社区能力未交付从 `422` 改 `501 not_implemented`。
- [x] E.4 社区 `cursor_invalid`/`request_expired`/`upload_expired`/`media_invalid` 收敛到统一码 + `kind`。
- [x] E.5 save 的 `disabled` 改为 `Receipt` 变体（带 `action`/`key`）。
- [x] E.6 话题搜索响应加 `asOfMs`；`limit` 放宽到 1–50。
- [x] E.7 预留配图首次成功返回 `201`，重放 `200`。
- [x] E.8 用例：逐条错误码与 `kind`、`nextCursor` 末页 `null`、`asOfMs` 存在。

## 批次 F：命名与幂等

- [x] F.1 社区 `Idempotency-Key` 改规范小写 UUID v4。
- [x] F.2 删除 `X-Mutation-Started-At-Ms` 解析与 OpenAPI 参数。
- [x] F.3 社区删除帖子的版本前置条件从查询移到 `X-Expected-Revision` 头。
- [x] F.4 成绩删除头改名 `X-Expected-Result-Revision`。
- [x] F.5 成绩 `revision` 改名 `resultRevision`（DTO、回执、认领视图、OpenAPI）。
- [x] F.6 operationId 统一 `precisionSpeed*` / `precisionSpeedCommunity*`。
- [x] F.7 社区 `Page<T>` 改名 `CursorPage<T>`。
- [x] F.8 话题搜索接受可选 Bearer。
- [x] F.9 榜单与匿名比较不再解析 `Authorization`（匿名入口）。
- [x] F.10 用例：动作键格式、重放、版本冲突、改名后的 OpenAPI 断言。

## 批次 G：OpenAPI、Bruno 与文档

- [x] G.1 `cargo api-docs` 重生成 `docs/api/openapi.json`，断言 30 路径/37 操作 + 游客凭证。
- [x] G.2 更新 `tests/bruno/miniapps/precision-speed/` 受影响的请求与断言。
- [x] G.3 更新 `docs/api/README.md`、`docs/wiki/precision-speed.md`、`config/configuration-reference.yaml`。
- [x] G.4 修正 `add-precision-speed-result-reporting` 里 `PublicItem` 节点字段与附件 `userShared` 的旧表述。
- [x] G.5 更新 `docs/miniapps/precision-speed/api-contract.md` 的「当前差距」状态。
- [x] G.6 双仓对账：小程序仓的预算、错误码、`intent`、附件字段按本契约同步，并记录无需变更项的依据。

## 验收

- [ ] V.1 `cargo fmt --all -- --check`
- [ ] V.2 `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] V.3 `cargo api-docs --check`
- [ ] V.4 `cargo test --workspace --locked`
- [ ] V.5 Bruno 受影响集合全绿，报告存 `target/bruno/`。
- [ ] V.6 从干净配置照 `docs/wiki/precision-speed.md` 走最短闭环：候选 → 保存 → 榜单 → 游客保存 → 认领。

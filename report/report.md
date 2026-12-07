# W3 · precision-speed 路径重排（OpenSpec 第 3 批）交付报告

分支 `awsl1414/w3-precision-speed-paths`，基线 `da3fdbd`（`dev`）。本批按 `docs/api/api-design.yaml`
把 precision-speed 三组 API 重排到设计路径，旧路径全部删除（无别名、无重定向、无双写）。

## 一、结论

- 任务 3.1–3.4 全部落地：候选、社区、成绩三组的路径、分组名、`operationId` 与配图资源生命周期已按设计改完，
  旧路径一律 `404`。
- `make openapi-target` 中三组的**路径/方法/分组/认证**差异已清零；残留 13 行差异全部是**设计文件的
  query/header 参数声明**与实现不一致（见第四节），属设计侧缺口，本批按约束未改设计。
- 全量测试除 1 条已知既存失败外全绿（本轮另外发现 2 条既存失败，已在 `da3fdbd` 上复现，见第六节）。
- `make openapi-check` 与 `make spec-check` 仍失败，原因均**不在本批**：前者是设计参数声明 + README 路径表/计数
  脚本未随本批更新（属 W5 与文档收尾），后者是 `miniapp-private-files` 规格在 `da3fdbd` 上就不过严格校验。

## 二、路径改动

### 2.1 候选组（`precision-speed-candidates`）

| 旧路径 | 新路径 |
| --- | --- |
| `/api/v1/apps/{app}/precision-speed/speed-tests/candidates` | `/api/v1/apps/{app}/precision-speed/candidates` |
| `/api/v1/apps/{app}/precision-speed/network-info/public-egress` | `/api/v1/apps/{app}/precision-speed/public-egress` |

`CANDIDATES_PATH`、`PUBLIC_EGRESS_PATH` 常量随之改名后的值更新；`src/controllers/miniapps/mod.rs` 的路由策略表
引用同一常量，无需另行改动。

### 2.2 社区组（`precision-speed-community`）

| 旧路径与方法 | 新路径与方法 |
| --- | --- |
| `POST .../community/me/drafts/{draftId}/image-reservations` | `POST .../community/me/drafts/{draftId}/images` |
| `POST .../image-reservations/{imageId}/completion` | `PUT .../images/{imageId}` |
| `POST .../me/drafts/{draftId}/image-cancellations` | `DELETE .../images/{imageId}` |
| `POST .../posts/{postId}/submissions` | `POST .../posts/{postId}/revisions` |

其余社区路径（`/posts`、`/posts/{postId}/replies`、`/replies/{replyId}`、`/reports/**`、`/topics/**`、
`/me/posts/**`、`/me/drafts/{draftId}/submission`、`/me/context`、`/posts/{postId}/image-grants`、
`/images/{imageId}/{variant}`）与设计一致，未改。

常量 `media::RESERVE`/`COMPLETE`/`CANCEL` 合并为 `media::IMAGES` 与 `media::IMAGE`，路由改为
`.add(media::IMAGES, post(reserve))` 与 `.add(media::IMAGE, put(complete).delete(cancel))`。

### 2.3 成绩组（`precision-speed-results`）

| 旧路径 | 新路径 |
| --- | --- |
| `/api/v1/apps/{app}/precision-speed/results/guest-credentials` | `/api/v1/apps/{app}/precision-speed/guest-credentials` |
| `/api/v1/apps/{app}/precision-speed/leaderboard/comparisons` | `/api/v1/apps/{app}/precision-speed/comparisons` |
| `/api/v1/apps/{app}/precision-speed/me/results/{resultId}/claim-previews` | `/api/v1/apps/{app}/precision-speed/me/results/{resultId}/claim-preview` |

`/me/results/**`、`/me/results/receipts/{action}/{key}`、`/leaderboard` 与设计一致，未改。
`CLAIM_PREVIEWS_PATH` 常量改名 `CLAIM_PREVIEW_PATH`。

### 2.4 取消入口的实现取舍（需设计方确认，见第四节第 1 条）

设计的两份 W1 文档都写「成员资源上的取消」：`design.md` 决策 8 的 `POST|PUT|DELETE .../images[/{imageId}]`
（预留—就绪—取消）与 `docs/api/api-scope-design.md` 4.1 的「`DELETE /drafts/{draftId}/images/{imageId}` 取消」。
因此 `DELETE .../images/{imageId}` 实现为**单槽取消**：路径即要取消的槽，无正文、不接受 `Idempotency-Key`，
回执键直接取槽标识，所以同一槽重复取消重放同一份关闭结果（仍 `200`），未知或非本人槽不回关闭任何槽。
内部仍调用既有的 `cancel_images`（批量实现）并传单元素切片，因此占用/归属/撤销的判定规则未变。
副作用：`CancelImages` 请求 DTO 与「空清单 / 批内重复」两条 HTTP 错误面因此退役，域名层的批量校验仍在。

## 三、分组、门与 `operationId`

- 生成物的三个 tag 由 `precision-speed` 拆成 `precision-speed-candidates`、`precision-speed-community`、
  `precision-speed-results`，描述与设计逐字一致。
- 三个分组在生成物里带上 `x-gate`：`product_precision_speed`、`community_enabled`、`results_deployment`
  （`src/openapi.rs` 的 `ProductGates`）。平台分组的门由平台批次定稿，本批未改动，与 W2 交付时的状态一致。
- 全部 38 条 precision-speed 操作改为 `precisionSpeed.*` 点号命名空间，例如
  `precisionSpeed.candidates.list`、`precisionSpeed.community.posts.list`、
  `precisionSpeed.community.me.images.reserve`、`precisionSpeed.me.results.claim.preview`、
  `precisionSpeed.leaderboard.list`、`precisionSpeed.comparisons.create`。
  `src/openapi.rs` 中依赖 `operationId` 做特殊处理的三处（取字节、话题搜索、话题帖子列表）同步更新。
- 门的行为未改，已用新增测试 `product_gates_open_and_close_their_own_group_only` 固定：
  社区开关关闭时 `/community/**` 整组 `404`，候选组不受影响；缺 `results_deployment_env` 时成绩组四个入口
  全部 `503`，社区组仍 `200`。

## 四、设计文件的歧义与缺口（本批不改设计，需设计方决策）

### 1. `DELETE .../images/{imageId}` 仍带批量语义的正文与描述

设计该操作仍声明 `requestBody: CancelImages`（`{imageIds:[…]}`，1–9 个，`required: true`），描述写
「批量关闭仍可关闭的精确未绑定槽…清单为空或批内重复整单返回 422」，与同一条操作的
`/images/{imageId}` 单槽路径自相矛盾。实现按路径（单槽）落地，理由见 2.4。
**建议**：删除该操作的 `requestBody`，把描述改成单槽口径，并把 `CancelImages` 组件从设计里移除。
`openspec/specs/precision-speed-community/spec.md` 的取消场景已同步改成单槽口径（本批可写范围内的规格）；
若设计最终决定保留批量取消，则该规格与实现需一并回退。

### 2. 13 个操作的 query/header 参数与实现不一致（`make openapi-target` 的残留差异）

这些差异在本批之前被 `operationId` 不匹配掩盖——核对脚本在 `operationId` 对不上时不会进入逐操作参数比对，
所以 `da3fdbd` 上看不到它们；本批让 `operationId` 对齐后才显形。它们都不是路径/分组/命名问题，
按「设计与实现不一致时报告，不改设计」保留现状：

| 操作 | 设计 | 实现 |
| --- | --- | --- |
| `precisionSpeed.candidates.list` | query `hasSystemProxy`、`useIpHint` | query `has_system_proxy`、`use_ip_hint` |
| `precisionSpeed.community.imageGrants.create` | header `Idempotency-Key` | 无（显式拒绝动作头） |
| `precisionSpeed.community.posts.delete` | 无 query、header 只有 `X-Expected-Revision` | query `unpublishedOnly`、header 另含 `Idempotency-Key` |
| `precisionSpeed.community.replies.delete` | header `X-Expected-Revision` | header `Idempotency-Key` |
| `precisionSpeed.community.reports.list` | query `limit`、`cursor` | 另含 `state` |
| `precisionSpeed.comparisons.create` | header `Idempotency-Key` | 无（匿名只读比较） |
| `precisionSpeed.guestCredentials.create` | header `Idempotency-Key` | 无（设计描述本身要求「携带动作头按 422 拒绝」） |
| `precisionSpeed.me.results.claim.create` | header `X-Precision-Guest-Token` | 另含 `Idempotency-Key` |
| `precisionSpeed.me.results.claim.preview` | header `X-Precision-Guest-Token`、`Idempotency-Key` | 只有 `X-Precision-Guest-Token` |
| `precisionSpeed.me.results.delete` | header `X-Expected-Revision` | `X-Expected-Result-Revision` + `Idempotency-Key` |
| `precisionSpeed.me.results.publication.publish` | 无 header | `Idempotency-Key` |
| `precisionSpeed.me.results.publication.withdraw` | header `X-Expected-Revision` | `X-Expected-Publication-Revision` + `Idempotency-Key` |

判断依据：`openspec/specs/precision-speed-*` 已冻结 `has_system_proxy`/`use_ip_hint` 的查询键、
`resultRevision` 对应的 `X-Expected-Result-Revision`、发布与认领的 `Idempotency-Key`，
以及「签发游客凭证不接受动作头」。也就是说多数情况下实现的写法与已冻结规格一致，设计文件用
`X-Expected-Revision` 这类通用名占位、并给若干只读或无状态操作多写了 `Idempotency-Key`。
**建议**：以设计为准还是以已冻结规格为准，需要设计方一次性裁决，然后只改一侧。

本批唯一顺带修正的参数声明是取字节端点：实现原先把 `Authorization` 写成请求头参数，设计只用
`security(imageTicket)` 表达凭据，已按设计删除该参数声明（纯文档对齐，运行期行为不变）。

### 3. 平台分组同样没有 `x-gate` 进生成物

`docs/api/api-design.yaml` 给 10 个分组都标了 `x-gate`，但 W2 交付的生成物只有 name/description。
本批按任务 3.4 只给三个产品分组补了 `x-gate`；平台分组的门标注若要做，应归平台批次统一处理，
否则生成物里会长期只有产品组带门。

## 五、验证记录

环境：本工位 worktree；DB 用一次性回环库
`postgresql://miniapp_hub_test_runner:w3test@127.0.0.1:55436/miniapp_hub_test`
（`testpg.sh /tmp/w3pg 55436 w3test`，取 `tail -n1`）。

| 命令 | 耗时 | 结果 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0.8s（首次失败，格式化后通过） | 通过 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 21.1s（收尾复跑 8.7s） | 通过，无 warning |
| `cargo api-docs --check` | 18.3s | 通过：`docs/api/openapi.json`/`openapi-service.json` 已同步 |
| `make openapi-target` | 0.9s，exit 0 | 生成 `target/api/api-design.json`；差异见第四节，三组的路径/方法/分组/认证已无差异 |
| `cargo test --workspace --locked -- --skip …`（3 条既存失败） | 41.8s | 33 个测试二进制，799 passed / 0 failed / 3 filtered |
| `cargo test --test precision_speed_publication_snapshot` | 0.14s | 40 passed / 1 failed（既存 `fail_closed_without_current_qualified_evidence`） |
| `cargo test --test mod -- product_gates`（新增门测试） | 0.4s | 1 passed |
| `make openapi-check` | — | 失败：`check-api-design.py` 报第四节第 2 条差异（随后无法进入计数脚本） |
| `python3 -B scripts/check-api-docs-counts.py` | — | 失败：`docs/api/README.md:21` 声明 48 路径 / 64 操作，生成物为 51 路径 / 68 操作（`da3fdbd` 上同样是 51/68，本批改动后为 50/68） |
| `make spec-check` | — | 失败：`miniapp-private-files` 严格校验告警；`da3fdbd` 上同样 18 passed / 1 failed |

定向验收对照：

- `GET /api/v1/apps/{app}/precision-speed/candidates` 可用：`tests/requests/precision_speed_candidates.rs`
  与 CLI 真实进程用例通过；`/api/v1/apps/{app}/precision-speed/speed-tests/candidates`、
  `/api/v1/apps/{app}/speed-test-candidates`、`/network-info/public-egress` 均 `404`（新增
  `retired_precision_speed_paths_are_gone_without_redirects` 覆盖三组旧路径，且断言无 `Location`）。
- 社区关闭时整组 `404`：新增 `product_gates_open_and_close_their_own_group_only` 覆盖。
- 缺 `results_deployment_env` 时成绩组 `503`、其余组仍可用：同上。
- 全量测试除既存失败外全绿。

## 六、既存失败与本批新增失败的分界

### 既存（均已在基线 `da3fdbd` 上用同一命令复现，与本批无关）

1. `tests/precision_speed_publication_snapshot.rs::fail_closed_without_current_qualified_evidence`
   （`old-health` 模式），任务书已列为已知既存失败。
2. `tests/wechat_foundation_a2.rs::enabled_bad_settings_fail_closed`（断言「坏设置必须报错」时未报错）。
3. `tests/wechat_foundation_a2.rs::rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service`
   （期望 `503`、实际 `400`）。

第 2、3 条是任务书未列出的既存失败：把本批改动整体 `git stash` 后在 `da3fdbd` 上跑
`cargo test --test wechat_foundation_a2` 得到同样的两处 panic，恢复后结果一致。
本批未触碰 `src/controllers/webhooks/**` 与该测试的夹具，判定与本批无关（疑似本机密钥/配置环境导致）。

本批**没有新增失败**：全量（跳过上述 3 条）799 通过 0 失败；本批改写/新增的用例
（候选、公网自查、社区配图生命周期、成绩路径、OpenAPI 文档、门测试）全部通过。

### rust-analyzer 的 3 条 `E0308` 是既存误报

`src/controllers/miniapps/precision_speed_community/media.rs` 的 `bound`/`bound_image`/`bound_post`
被 rust-analyzer 报 `expected String, found str`，但 `cargo check`、`cargo clippy -D warnings`、全部测试
都通过；把改动整体 stash 后在 `da3fdbd` 上探测，同样三行同样报错，说明是分析器与该文件
`Path` 泛型推导的既存问题，不是本批引入。

## 七、本批未触及、但已随路径重排过期的引用（不在可写范围，交接）

| 位置 | 过期内容 | 归属 |
| --- | --- | --- |
| `docs/api/README.md` | 路径表与「48 条路径 / 64 个操作」计数、旧路径行 | 文档收尾 / W5 |
| `scripts/check-api-docs-counts.py` | `groups()` 仍按 tag 名 `precision-speed` 统计精准测速组 | 文档收尾 / W5 |
| `docs/miniapps/precision-speed/*.md`、`docs/wiki/*.md`、`docs/verification/*.md`（14 个文件） | 旧路径与 operationId | 文档收尾 |
| `config/configuration-reference.yaml`（3 处） | 注释里的旧路径 | W2/W4 配置文档 |
| `examples/bruno_precision_speed_results.rs`、`tests/bruno/**`（50 个文件） | 旧路径与方法（配图取消为 POST→DELETE） | W5 |
| `docs/api/api-design.yaml` | 第四节第 1、2 条 | 设计方 |
| `openspec/changes/rebuild-api-scopes-and-config-domains/tasks.md` | 3.1–3.4 待勾选 | 协调者 |

另外：本批把配图生命周期从 3 条路径合并为 2 条，客户端册路径数由 50 降到 49、操作数仍是 66，
因此 `docs/api/README.md` 与计数脚本在收尾时要按 49/66（两册合计 50/68）核对，而不是沿用旧数字。

## 八、提交内容

- 源码：`src/controllers/miniapps/precision_speed.rs`、`precision_speed_results.rs`、
  `precision_speed_community.rs` 及其 `media.rs`/`moderation.rs`/`topics.rs`、`src/controllers/miniapps/mod.rs`、
  `src/dtos/precision_speed_community/media.rs`、`src/openapi.rs`、
  `src/miniapps/precision_speed/{candidate_tests.rs,catalog/publication_gate_tests.rs}`。
- 测试：`tests/requests/{openapi.rs,precision_speed_candidates.rs,precision_speed_candidates_cli.rs,precision_speed_public_egress.rs}`、
  `tests/{precision_speed_candidate_chain.rs,precision_speed_community_attachment.rs,`
  `precision_speed_community_image_reservations.rs,precision_speed_community_moderation.rs,`
  `precision_speed_community_text.rs,precision_speed_fact_migrations.rs,precision_speed_results_http.rs}`。
- 规格：`openspec/specs/precision-speed-{api,community,result-reporting,testing}/spec.md`（路径、命名空间、取消粒度）。
- 生成物：`docs/api/openapi.json`（`cargo api-docs` 重新生成，`--check` 已同步）。

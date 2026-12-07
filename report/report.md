# W4 · demo-b → miniprogram-demo 与 precision-speed 三处描述收尾

分支 `awsl1414/w4-miniprogram-demo`，基线 `2a0cb68`（`dev`）。本批做 OpenSpec 第 4 批（`tasks.md` 4.1–4.4）
与协调者裁定的三处描述收尾；不引入兼容层，不改客户端可观察的错误形态。

## 一、结论

- 4.1 落地：产品键、URL 第一段、`operationId`（`miniprogramDemo.items.*`）、`{id}` → `{itemId}` 全部改名。
  旧键与旧路径 `404`，无别名、无重定向、无回落。
- 4.2 落地：合法产品取值只有 `precision-speed`、`miniprogram-demo`；写 `product: demo-b` 拒启并列出这两个取值。
- 4.3 结论：**`files` 域与 `platform.private_files.enabled` 保留两层，不合并**（依据见第四节）。
- 4.4 落地：`/miniprogram-demo/items` 五个操作可用；`POST /demo-b/items` 与单条旧路径均 `404`。
- `make openapi-target` 的 `miniprogram-demo` 分组与参数差异**降到 0**。只剩 1 行遗留
  `uploadPrivateFile`，属 2.6/2.8 未退役范围（`tasks.md` 2.8.4），协调者裁定不处理。
- 设计文件另修正 3 处自相矛盾（协调者裁定 A：以描述为准删过期声明，实现不动），见第六节。
- 全量测试 33 个目标 **801 通过 / 2 失败 / 8 忽略**；2 条失败是 `tests/wechat_foundation_a2.rs` 的既存问题
  （W3b 已用 `git stash` 在 `5fc690f` 上复现同样断言，与本批无关）。`make spec-check` 18 通过 / 1 失败，
  失败是 W2 的 `miniapp-private-files`（本批未触碰），本批自己的规格已通过。

## 二、改名落地（4.1 / 4.2 / 4.4）

### 2.1 客户端可观察面

| 项 | 旧 | 新 |
| --- | --- | --- |
| 产品键（配置取值） | `demo-b` | `miniprogram-demo` |
| URL 第一段 | `/api/v1/apps/{app}/demo-b/items` | `/api/v1/apps/{app}/miniprogram-demo/items` |
| 路径参数 | `{id}` | `{itemId}` |
| `operationId` | `demoBListItems`、`demoBCreateItem`、`demoBShowItem`、`demoBUpdateItem`、`demoBDeleteItem` | `miniprogramDemo.items.list`、`.create`、`.read`、`.update`、`.delete` |
| OpenAPI 分组 | `demo-b` | `miniprogram-demo`，`x-gate: product_miniprogram_demo` |
| 能力发现的模块名 | `demo-b` | `miniprogram-demo`（`GET /platform/capabilities`） |

`operationId` 取设计文件已冻结的点号命名空间（`miniprogramDemo.items.list`），不是旧式驼峰拼接。

### 2.2 产品键只在一处定义

`src/platform/applications/products.rs` 新增 `Product::key()` 与 `Product::ALL`，`TryFrom<&str>` 由 `ALL` 遍历得到。
配置取值、URL 第一段、`operationId` 命名空间、能力发现的 `modules[]` 都从这一个函数取，不再各写一份字面量：

| 位置 | 改动 |
| --- | --- |
| `Product` 枚举 | `DemoB` → `MiniprogramDemo`；`key()` 返回 `miniprogram-demo` |
| `UnknownProduct` 的 `Display` | 由「应用产品声明无效」改为「应用产品声明无效：合法取值为 precision-speed、miniprogram-demo」，遍历 `ALL` 生成，不手写第二份清单 |
| `src/controllers/platform/capabilities.rs` | `module_name` 的 `match` 删除，直接 `product.key()`；原先两处各写一遍的产品键合并为一处 |

`present_product` 用 `de::Error::custom` 把这个消息带进 serde 错误，所以配置写错时部署方看到的就是这一行。

### 2.3 4.4 暴露的一个真实缺陷：拒启信息被吞掉

改名后按 4.4 验证「写 `product: demo-b` 拒启并列出合法取值」时，实际启动失败信息是
`平台设置格式无效`——`src/platform/settings.rs` 的类型化解析用
`object(raw).map_err(|_| Error::string("平台设置格式无效"))` 把 serde 的详细原因整个丢掉了。
合法取值因此永远到不了部署方，4.4 的验收项不成立。

修法沿用同文件 `reject_legacy_capabilities` 的既有做法：在类型化解析前加一个 `reject_unknown_product` 预检，
逐应用核对 `apps[].product`，把 `Product` 的 `Display` 消息连同应用键一起报出，一次列全所有写错的应用：

```text
应用 demo-a：应用产品声明无效：合法取值为 precision-speed、miniprogram-demo
```

`product: null` 这类「不是字符串」的写法留给类型化解析，仍是「平台设置格式无效」——它本来就不是产品取值问题。
`tests/config_check_cli.rs` 里 `product: wrong-product` 的期望随之从「平台设置格式无效」改为上面这行精确消息，
比原来更能说明该改什么。

### 2.4 重命名的文件

| 旧 | 新 |
| --- | --- |
| `src/controllers/miniapps/demo_b.rs` | `src/controllers/miniapps/miniprogram_demo.rs` |
| `src/miniapps/demo_b/{mod,items}.rs` | `src/miniapps/miniprogram_demo/{mod,items}.rs` |
| `src/dtos/demo_b.rs` | `src/dtos/miniprogram_demo.rs` |
| `tests/requests/demo_b.rs` | `tests/requests/miniprogram_demo.rs` |
| `docs/wiki/demo-b.md` | `docs/wiki/miniprogram-demo.md` |
| `openspec/specs/demo-b-crud/` | `openspec/specs/miniprogram-demo-crud/` |

同步改到：`src/miniapps/mod.rs`、`src/controllers/miniapps/mod.rs`（`ROUTE_POLICIES`）、`src/app.rs`（`add_route`）、
`src/dtos/mod.rs`、`tests/requests/mod.rs`、`src/openapi.rs`（paths 列表、tag、`ProductGates`）、
`config/configuration-reference.yaml`、`docs/api/README.md`、`docs/architecture.md`、`docs/wiki/{README,status}.md`、
`docs/miniapps/precision-speed/api-integration-audit.md`、`openspec/specs/miniprogram-demo-crud/spec.md`、
`openspec/changes/rebuild-api-scopes-and-config-domains/{design,tasks}.md`、`docs/platform-configuration-domains.md`。

### 2.5 有意保留的旧名（不是漏改）

| 保留项 | 理由 |
| --- | --- |
| 表 `demo_b_items`、`src/models/demo_b_items.rs`、`migration/m20261203_000000_demo_b_items*` | 表重命名是 schema 变更，要新迁移与数据搬迁；不在 4.1–4.4 范围，也不是客户端可观察面。代码注释已写明该表属示例小程序 |
| `tests/bruno/miniapps/demo-b/**`、`tests/bruno/run.py` 的 `demo-b` 套件名、`examples/bruno_demo_b.rs` 文件名与应用键 | Bruno 属 W5（`tasks.md` 5.1）；`run.py` 按文件名引用夹具，改文件名会立刻断套件。夹具的 `product` 已改成 `miniprogram-demo`，保证进程还能启动（见第八节） |
| `openspec/changes/archive/**` 里的 `demo-b` | 归档是当时交付的历史记录，改写等于伪造历史；新规格在 `openspec/specs/miniprogram-demo-crud/` |
| `docs/api/api-scope-design.md` 第 183/192 行的 `demo-b` → `miniprogram-demo` | 那是冻结时的迁移指令，读法仍然正确 |

### 2.6 新增回归用例

| 用例 | 断言 |
| --- | --- |
| `requests::miniprogram_demo::retired_paths_are_gone` | `GET /apps/demo-a/demo-b/items`、单条旧路径、`POST` 旧路径全部 `404` |
| `requests::miniprogram_demo::retired_product_key_refuses_to_boot_and_lists_legal_values` | 合成配置写 `product: demo-b` 时 `boot::run_app` 失败，错误同时包含「应用产品声明无效」与「precision-speed、miniprogram-demo」 |
| `products::tests::product_names_are_exact_and_errors_do_not_echo_input` | `Product::ALL` 全部可解析；`demo-b` 被拒；错误文案列出合法取值 |

## 三、precision-speed 三处描述收尾

### 3.1 `reports.list` 的 summary

`docs/api/api-design.yaml` 只改这一句：`列出待处理举报（维护者）` → `列出本应用举报队列（维护者）`。
上一批补的 `state` 参数让缺省返回全部状态，旧 summary 的「待处理」与它相反，这句不再预设状态。

### 3.2 `images.cancel` 的 `#[utoipa::path]` 描述

`src/controllers/miniapps/precision_speed_community/media.rs`：

| 位置 | 旧 | 新 |
| --- | --- | --- |
| `description` | 「关闭指定槽位……返回同一份关闭集合」 | 「取消一个仍可取消的未绑定槽，不删除已绑定证据，也不带正文。被占用、错归属或跨草稿的槽不关闭，也不做部分关闭，返回 `422 invalid_input` 且 `details.issues[].field` 为 `imageIds`；重复取消已关闭的槽仍 `200` 并返回同一份关闭结果，`cancelledImageIds` 至多一项。」 |
| `responses` 200 描述 | 「服务端实际关闭的集合」 | 「服务端实际关闭的槽，`cancelledImageIds` 至多一项」 |
| 函数文档注释 | 「结果就是服务端实际关闭的集合」 | 「结果就是服务端实际关闭的那个槽」 |

`src/dtos/precision_speed_community/media.rs` 的 `ImageCancellation::cancelled_image_ids` 字段注释由「集合」改为
「槽标识，单槽取消时至多一项」。**状态码与字段名一律未动**：`422`、`details.issues[].field = imageIds`、
`cancelledImageIds` 都保持原样，措辞向设计文件里 W3b 已改成单槽口径的 description 看齐。

### 3.3 `precision-speed-community` 规格里的取消场景

`openspec/specs/precision-speed-community/spec.md` 第 198 行：

| 旧 | 新 |
| --- | --- |
| 不返回部分 `cancelledImageIds` | 不做部分关闭 |
| 返回值就是服务端实际关闭的集合 | 返回值就是服务端实际关闭的那个槽 |
| 返回同一份清单 | 返回同一份关闭结果 |

该规格其余 `imageIds` 出现在「带图提交的有序图片清单」「帖子详情的有序 `imageIds`」等创建/读取帖子语境
（第 94、275、280、285、289–328 行），与单槽 `DELETE` 无关，按裁定保留。全文已无「批量取消」「一次关多个」的表述。

## 四、4.3 决策：`files` 域与 `platform.private_files.enabled` 保留两层

### 4.1 两个选项的取舍

| | 选项 A：保留两层（选定） | 选项 B：合并成一层 |
| --- | --- | --- |
| 做法 | `apps[].files.enabled` 管「本应用是否暴露 `/platform/files/**`」，`platform.private_files.enabled` 管「本部署是否备好独占私有存储」 | 删 `files.enabled`，只留部署键；或删部署键，只留应用域 |
| 好处 | 两个问题各有独立答案；接应用的人不必碰部署存储，部署方也不必逐应用重复声明「有盘」 | 一个开关，读配置少一行 |
| 代价 | 同一能力两个键，需记住「应用要开 × 部署没盘 = 跳过并告警」 | 删应用域会让 `files` 成为唯一没有 `enabled` 的域，违反决策 3「每域一个 `enabled`」与「`x-gate` 与配置键一一对应」；`platform-files` 的门变成部署事实，一次性决定所有应用，任何应用都不能单独不暴露文件接口 |
| 反向代价 | — | 删部署键不可行：它同时是图片审核回源与封存回收任务的启动前提（见下） |

### 4.2 依据（读实现得到）

- `platform.private_files.enabled` 不止服务文件接口：
  - `media_skip_reason` 用它判定图片审核能否装配，缺它 → `missing_private_files`（`src/platform/settings.rs:783`）；
  - `validate_reap_with_products` 在它为 `false` 时直接拒绝运行回收任务（同文件 `:400`）；
  - `validate_start` 只在它为 `true` 时校验私有根（同文件 `:771`）。
  删掉它等于把「本部署有没有私有盘」这件事重新塞进每个应用的配置，同一事实要写多份。
- 删 `files.enabled` 只省一行配置，却删掉唯一能让单个应用不暴露文件接口的开关，并破坏本条自己的两条不变量。
- 「两层不一致」在这里没有二义：应用要开而部署没盘 = 跳过 + `warn missing_private_files`，不拒启
  （`assemble` 的 `files` 分支，`src/platform/settings.rs:707-715`）。这与决策 4「缺依赖降级」是同一条规则。
- 结论已写入 `openspec/changes/rebuild-api-scopes-and-config-domains/design.md` 决策 3（含风险与依据表）、
  「Risks」一节，以及 `docs/platform-configuration-domains.md` 的依赖表下方说明；`tasks.md` 4.3 勾选并记结论。

### 4.3 残余风险（只记录，本批不动）

`platform-files` 分组的 `x-gate` 现在写作 `private_files`，与部署键同名、与应用域键 `files` 不同名，
容易读成「门就是 `platform.private_files.enabled`」。实际门是 `apps[].files.enabled`，部署键只在门内造成跳过。
要消歧改的是 `x-gate` 符号，不是删开关。

## 五、验证记录

`TEST_DATABASE_URL` 由 `testpg.sh /tmp/w4pg 55439 w4test` 提供；测试结束后 `pg_ctl -D /tmp/w4pg/data stop -m fast`。

| 命令 | 耗时 | 结果 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0.75s | 通过（无输出） |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 12.44s | 通过（`Finished`） |
| `cargo api-docs --check` | 21.63s | 通过（两册「已同步」） |
| `make openapi-target` | 0.82s（缓存命中）；冷跑 22.28s | 见下 |
| `cargo test --workspace --locked --no-fail-fast -- --skip fail_closed_without_current_qualified_evidence` | 38.61s | 33 个目标：801 通过 / 2 失败 / 8 忽略 |
| 同命令去掉 `--no-fail-fast`（任务给的写法，带 `tail -30`） | 91.67s | 停在 `wechat_foundation_a2` 的 2 条既存失败，其余目标的用例已先行通过 |
| `make openapi-check` | 0.57s | 失败于 `uploadPrivateFile`（见 5.2） |
| `make spec-check` | 0.20s | 18 通过 / 1 失败；失败是 `miniapp-private-files`（本批未触碰该文件，HEAD 上已有） |

### 5.1 `make openapi-target`

改名后（首次落地，未改设计之前）只剩 4 行差异：

```text
- 已导出但设计未声明：
-   uploadPrivateFile
- miniprogramDemo.items.create（POST .../miniprogram-demo/items）：设计请求头 ['Idempotency-Key']，实际 []
- miniprogramDemo.items.list（GET .../miniprogram-demo/items）：设计查询参数 ['cursor', 'limit']，实际 []
- miniprogramDemo.items.update（PATCH .../miniprogram-demo/items/{itemId}）：设计请求头 ['Idempotency-Key']，实际 []
```

按裁定 A 删掉那 3 处过期声明后：

```text
- 已导出但设计未声明：
-   uploadPrivateFile
```

`miniprogram-demo` 的分组、路径、`operationId`、路径参数、查询参数、请求头全部与设计一致；
`target/api/api-design.json` 正常生成。

### 5.2 剩下的 1 行差异

`uploadPrivateFile` 是 `POST /api/v1/apps/{app}/platform/files` 的旧 multipart 直传入口，仍在服务社区配图字节上传
（`uploadUrl` 由存储层 `PrivateFiles::form` 生成），属 `tasks.md` 2.6 未退役项与 2.8.4 的收尾范围，
不在本批可写路径内。协调者裁定不处理。它同时是 `scripts/check-api-docs-counts.py` 报
「声明 48 条路径、64 个操作，生成物为 50 条路径、68 个操作」的原因，与本批改名无关。

### 5.3 `make spec-check` 的 1 条失败

```text
✗ spec/miniapp-private-files
  ⚠ requirements[2]: "不可猜测标识不等于匿名授权" should contain SHALL or MUST
  ⚠ requirements[4]: "用途绑定的社区直传入口" should contain SHALL or MUST
Totals: 18 passed, 1 failed (19 items)
```

该规格属 W2 的私有文件批次，本批未修改（`git diff HEAD -- openspec/specs/miniapp-private-files/` 为空），
两处警告在 `2a0cb68` 上已存在。

本批自己的规格 `miniprogram-demo-crud` 原本也被这条规则报错：第一条 Requirement 正文 513 字，在改名之前
就超过 OpenSpec 的 500 字上限。改名后涨到 605 字，所以按警告建议拆成两条：
「示例小程序 `miniprogram-demo` 的条目接口」只管路径与两道门（应用门、会话），
「条目身份与写入作用域」管 UUID 生成、列表排序与写入落点，并补相应场景。

### 5.4 全量测试的 2 条失败

```text
enabled_bad_settings_fail_closed     tests/wechat_foundation_a2.rs:525
  assertion failed: fixture.router(Some(good.clone()), None).await.is_err()
rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service   :80
  assertion `left == right` failed: left: 400  right: 503
```

两条都在 W3b 报告里作为既存失败记录过（该报告写明用 `git stash` 在 `5fc690f` 上复现出同样的 panic 与同样的
`400/503` 差异）。本批未触碰 `src/controllers/webhooks/**` 与该测试夹具，`tests/wechat_foundation_a2.rs` 里也没有
任何 `product` 字样。

## 六、设计文件自相矛盾

上一批（W3b）已在 precision-speed 侧修过一批同类问题。本批在 `miniprogram-demo` 分组发现 3 处，
均属「参数表与同一操作的 description / schema / 实现互相冲突」。协调者裁定 A：以描述为准删过期参数表，
实现不动，不补分页、不补幂等。

| 操作 | 设计声明 | 与什么冲突 | 处理 |
| --- | --- | --- | --- |
| `miniprogramDemo.items.list` | query `limit`（1–50，默认 20）、`cursor`（30 分钟有效） | 同操作 description 写「只接受无查询键的请求」；响应 schema 是 `Items {items}`，没有 `nextCursor`；实现 `miniprogram_demo.rs` 的 `no_query(raw)` 对任何查询键返回 `422`；`items` 路径测试与 Bruno 用例都断言多余查询键 `422` | 删两个参数，`params` 只留 `app` |
| `miniprogramDemo.items.create` | required header `Idempotency-Key` | description 未提幂等键；实现 `#[utoipa::path]` 也没声明；`CreateItem` 无摘要概念 | 删该参数，`params` 只留 `app` |
| `miniprogramDemo.items.update` | required header `Idempotency-Key` | 同上 | 删该参数，`params` 只留 `app`、`itemId` |

若有人只读参数表会得到相反结论（以为列表要分页、写操作必须带幂等键），所以在此留证：
`docs/api/api-design.yaml` 的这次改动只有 1 处插入（3.1 的 summary）与 28 行删除（上述 3 个参数块）。

## 七、本批改到可写路径之外的文件

改名要成立就必须改到几个不在任务「可写路径」清单里的文件。逐条记录，均无其他工位在改：

| 文件 | 为什么必须改 |
| --- | --- |
| `src/platform/applications/products.rs` | 产品键本身在这里；4.1/4.2 的验收项都指向它 |
| `src/platform/settings.rs` | 2.3 的拒启信息缺陷在这里（`object(raw).map_err(...)` 吞掉原因） |
| `src/controllers/platform/capabilities.rs` | `GET /platform/capabilities` 的 `modules[]` 取产品键，不改就仍吐 `demo-b` |
| `src/app.rs` | `add_route(controllers::miniapps::miniprogram_demo::routes())`，控制器模块改名后必须同步 |
| `src/miniapps/mod.rs` | `pub(crate) mod miniprogram_demo;`，小模块目录改名后必须同步 |
| `examples/bruno_demo_b.rs` | 夹具里 `product: demo-b` 会让进程按新规则拒绝启动；只改产品值，文件名与应用键留给 W5 |
| `tests/config_check_cli.rs` | `product: wrong-product` 的期望消息随 2.3 变得更精确 |

`tests/bruno/**`、`docs/api/api-design.yaml`（除 3.1 与第六节裁定授权的删除）、主工作树均未触碰。

## 八、遗留与交接（W5 / 2.8）

| 项 | 归属 | 说明 |
| --- | --- | --- |
| `tests/bruno/miniapps/demo-b/**` 的路径与断言、`run.py` 的套件名 | W5 | 该套件当前还打 `/api/v1/apps/demo-b/sessions`（旧登录路径），本批之前就已红 |
| `scripts/check-api-docs-counts.py` 的分组映射 | W5 | 第 50 行 `("demo_b", ("demo-b",))` 与第 135 行 `tag_paths(client, "demo-b")` 需改成 `miniprogram-demo`；否则 `docs/api/README.md` 里「2 条路径、5 个操作」那句会被归到 `client` 组并比对失败 |
| `docs/api/README.md` 的计数句 | W5 | 本节路径/操作数未变（2/5），但分组关键字随改名变化，需与上一行脚本一起改 |
| `uploadPrivateFile` 旧直传入口 | 2.8.4 | 退役后 `make openapi-check` 才能归零 |
| 表 `demo_b_items` 与实体模块名 | 后续决定 | 表重命名需要迁移；如要彻底改名，应单独一个 schema 批次 |

`examples/bruno_demo_b.rs` 现在能正常启动（产品键已新），但它的 `.bru` 路径仍是旧的，所以套件跑起来会得到
`404` 断言失败而不是启动失败——这是 W5 重写集合时的正常起点。

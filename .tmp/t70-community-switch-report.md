# T70 社区总开关：报告

分支 `awsl1414/t70-community-switch`，基线 `dev@c1dc506`。OpenSpec 变更：`openspec/changes/toggle-precision-speed-community/`（`openspec validate toggle-precision-speed-community --strict` 通过）。

用户裁定：「前端：关了禁用社区入口和社区相关内容；后端，整组路由不可用。」一个开关控制整个社区模块，默认打开。

## 一、后端路由装配的改动点

| 文件 | 改动 |
| --- | --- |
| `src/miniapps/precision_speed/startup.rs` | 新增 `CommunitySettings { enabled }`（`serde(default)`，默认 `true`，`deny_unknown_fields`，块内只有这一个键）。`Settings` 增加 `community: CommunitySettings` 字段；`Startup` 增加 `community_enabled: bool` 与 `community_enabled()` 访问器。 |
| `src/app.rs` | `routes(ctx)`：按 `community_module_enabled(&ctx.config)` 决定是否 `add_route(precision_speed_community::routes(..))`，关闭时这组 `Routes` 根本不存在。`before_run`：关闭时跳过 `product.community.prepare(..)`，不装配社区运行时，也不读游标签名秘密。 |
| `src/openapi.rs` | 社区标签说明追加「部署可用 `settings.products.precision_speed.community.enabled` 整组关闭，关闭时本标签全部路径返回 404」；`cargo api-docs` 重新生成 `docs/api/openapi.json`。 |
| `src/app/startup_tests.rs` | 新增两条用例：缺省配置登记社区路径；关闭时不登记任何社区前缀路径，`GET/POST /posts`、`GET /me/context` 走真实 axum 路由返回 `404`。 |
| `config/development.yaml`、`config/production.yaml` | `settings.products.precision_speed.community.enabled: <%= get_env(name="PS_COMMUNITY_ENABLED", default="true") %>`。 |

设计要点：

- **在装配期判定，不在 handler 里判定。** 19 条路径、每条一个分支还要挑一个错误码；装配期判定让「关掉就是不存在」在代码里只有一处表达。
- **关闭返回 `404`，不是 `503`。** `503` 表示临时故障、客户端会重试；关闭是部署决定。路径未登记时框架返回 `404`，与「应用未绑定 `product`」「旧社区根已退役」两类既有 `404` 语义一致。
- **不改社区内部业务逻辑。**
- **`cargo api-docs` 是静态生成**（`src/bin/export-openapi.rs` 调 `utoipa` 派生的 `ApiDoc::openapi()`，不读部署配置）。所以保持列出全部路径，在标签说明、`docs/api/README.md`、`docs/architecture.md` 写明「部署可能整组关闭，以部署配置为准」，不为开关生成两份文档。

### 与 T69 的边界

按协调者指示，`startup.rs` 里 `community_cursor_key_env` 的启动必填校验段**一行未改**（T69 整体删除）。本变更只在 `Settings`/`Startup` 加字段，`CommunityStartup` 与其 `prepare` 保持原样。后果：T69 合入前，「关闭社区 + 仍有启用的 precision-speed 应用 + 配置里没有 `community_cursor_key_env`」仍会被启动拒绝；配置里有该引用时启动不会读它（`before_run` 跳过了 `prepare`）。T69 合入后这一约束自然消失。两边都改了 `src/app.rs`、`src/app/startup_tests.rs`、`startup.rs`，合并时会有冲突，按「保留两边、删掉游标相关段」处理即可。

## 二、前端 tabBar 过滤的实现

**不在本工位。** 小程序仓已有独立工作树 `t71-fe-community-switch`（分支 `awsl1414/t71-fe-community-switch`），前端部分由 T71 交付；本工位没有改动小程序仓。本变更对前端的契约（已写入 OpenSpec 增量、`docs/architecture.md`、`config/configuration-reference.yaml` 第 8 节）：

- 构建期变量 `VITE_PRECISION_COMMUNITY_ENABLED`，与 Hub 的 `PS_COMMUNITY_ENABLED` **必须同值**。
- `false` 时：`src/platform/wechat/navigation.ts` 的 `tabBarItems` 过滤掉社区项（`app.vue` 的 `tabBar.list` 随之只剩测速/排行/说明三项）；`pages/about/index.vue` 的举报处理入口不显示；所有 `openPage({ path: 'pages/community/...' })` 调用点不可达；`pages/moderation/*` 里 `selectTab('community')` 的返回目标改为可用 tab；`tests/support/clean-env.ts` 的键清单补该键。
- 用构建期 env 而不是运行期 API：tabBar 是 `app.json` 静态配置，运行期改不了；而且关闭时不该发任何社区请求，运行期探测本身就要发请求。

## 三、两处配置的一致性说明

| 端 | 键 | 何时读 | 默认 |
| --- | --- | --- | --- |
| Hub | `PS_COMMUNITY_ENABLED` → `settings.products.precision_speed.community.enabled` | 启动加载配置时 | `true` |
| 小程序 | `VITE_PRECISION_COMMUNITY_ENABLED` | 构建时固化进产物 | 开启 |

- 两边**不做运行期同步**：没有探测请求，没有 Hub 下发配置的接口。
- 只关 Hub 不关小程序：用户看到一个永远 `404` 的社区 tab。只关小程序不关 Hub：后端开放但无人能进入（不泄露，但浪费）。
- 部署流程负责同值；文档里写清（`docs/architecture.md`「部署级模块开关」、`docs/wiki/precision-speed.md`「关闭社区模块」、`config/configuration-reference.yaml` 快速决策表）。

## 四、与 D-10 的关系

D-10 写「不得用 `v-if="!hub"` 隐藏整块功能」。**本开关不违反它**：

- D-10 反对的是同一部署里某些功能被禁用、某些可用的**半残状态**（例如能发布却不能比较）——那是产品内的残缺。
- 本开关是**模块级部署决定**：整组路由、运行时与前端入口一起拿掉，部署里要么有社区要么没有，不存在半开。
- 因此它**不能被延伸成社区内部的功能开关**（发帖、举报、话题、配图都不设开关）。这一点已写进 `docs/architecture.md`、`CommunitySettings` 的文档注释、`config/configuration-reference.yaml` 与 OpenSpec design，避免后续被误用。

与 T67 的方向一致：T67 删掉了 `leaderboard_enabled`/`comparison_enabled` 这类「产品功能开关」；本变更加的是「模块有没有」的部署决定，不是同一类东西。

## 五、验证输出

全部在一次性回环 PostgreSQL 18.7 实例上运行（`initdb` 到 `/tmp`，仅监听 `127.0.0.1:54370`，角色 `miniapp_hub_test_runner` 按 `tests/README.md` 准备，运行后已销毁）。协调者提到的本机 PG18 既有失败**没有出现**。

```text
$ cargo fmt --all -- --check
fmt: OK
$ cargo clippy --workspace --all-targets --locked -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 11.86s
$ cargo api-docs --check
docs/api/openapi.json 已同步。
docs/api/openapi-service.json 已同步。
$ TEST_DATABASE_URL=... cargo test --workspace --locked
31 个测试二进制全部 ok；573 passed，0 failed，8 ignored
（ignored 均为需要 redis-server / 试验 CA / 上游构件 / 受控作业的既有用例，与本变更无关）
```

新增用例：

```text
test app::startup_tests::community_routes_stay_registered_by_default ... ok
test app::startup_tests::disabled_community_registers_no_path_and_answers_404 ... ok
```

### 额外验证 1：`PS_COMMUNITY_ENABLED=false` 启动后 `/community/posts` 返回 404

真实 CLI 路由表（走 `App::routes`）：

```text
$ miniapp_hub-cli --environment development routes | grep -c precision-speed/community
19                                   # 默认
$ PS_COMMUNITY_ENABLED=false miniapp_hub-cli --environment development routes | grep -c precision-speed/community
0                                    # 关闭
$ PS_COMMUNITY_ENABLED=false miniapp_hub-cli --environment development routes | grep precision-speed | grep -v community
 /api/v1/apps/{app}/precision-speed/leaderboard ...
 /api/v1/apps/{app}/precision-speed/me/results ...      # 候选与成绩路由仍在
```

真实 HTTP 启动（`PS_COMMUNITY_ENABLED=false PORT=5199 ... start`，`/_health` 200）：

```text
GET  /api/v1/apps/example/precision-speed/community/posts?limit=1
HTTP/1.1 404 Not Found
x-request-id: 2c079d4c-82d0-4c4d-ac3e-9b17f3c06210
{"code":"not_found","message":"接口或资源不存在","details":null}
POST /api/v1/apps/example/precision-speed/community/posts                 → 404
GET  /api/v1/apps/example/precision-speed/community/me/context            → 404
```

对照组 `GET .../speed-tests/candidates`、`GET .../leaderboard` 在这次启动里也是 `404`，但那是 dev 配置 `settings.platform.apps: []` 的产品门（应用未登记），不是开关；路由表已证明这两组路由仍挂载。

### 额外验证 2、3：小程序 tabBar 三项、两端同关时零 `/community/**` 请求

属于 T71 工位，本报告不含其截图或断言。本变更的 OpenSpec `tasks.md` 第 3、4 节列出了对应验收项，归档前需由 T71 的证据补齐。

## 六、文档改动

- `docs/architecture.md`：首段提到社区有部署级模块开关；「运行与配置」新增「部署级模块开关」小节（语义、404 而非 503、与 D-10 的区别、小程序同值、OpenAPI 静态）。
- `docs/wiki/precision-speed.md`：新增「关闭社区模块」（前置、要改的文件和字段、命令、预期结果、失败判断、恢复）；「停用全部产品路由」段加指向。
- `docs/wiki/status.md`：社区条目补开关。
- `docs/api/README.md`：社区分册「随标准启动无条件挂载」改为「随标准启动挂载；可整组关闭，关闭时 404；OpenAPI 静态仍列出」。
- `config/configuration-reference.yaml`：新增 `community.enabled` 键块、`community_cursor_key_env` 必填条件改为「且社区开启时」、第 8 节新增 `VITE_PRECISION_COMMUNITY_ENABLED`、快速决策表加「要整个关掉社区」一行。

## 七、未做 / 留给后续

- 前端全部项（T71）。
- `advance_community_media` 作业与微信图片审核回调在社区关闭时的行为未改：关闭期间不会有新帖，但库存里若有 `pending` 配图版，作业仍会按原逻辑收敛；开关不删数据。本变更范围是「整组路由不可用」，不动作业。
- 归档：本变更只 `ADDED` 一条独立要求，不依赖父变更 `add-precision-speed-community` 归档，可先行归档；但 `tasks.md` 3.x/4.1 需 T71 证据。

# Tasks

## 1. 配置与运行边界

- [x] 1.1 在应用登记前拒绝带首尾空白的 AppID；共享配置结构和消费进程语义校验，接入 `config-check`。用不可达依赖、未注入的合成秘密引用和无效键验证零连接、零写入与脱敏；更新本机预检说明和失败诊断。
- [x] 1.2 明确生产迁移角色与 HTTP 副本默认不迁移的配置，更新 Compose 或部署清单和说明，将 `TEST_DATABASE_URL` 模板示例换成注释占位。使用隔离专库从干净配置走迁移和启用探针，或报告未获准项；不使用现有开发库做写入回归。
- [x] 1.3 在组合入口注册应用到产品的显式关系，迁出平台中的产品内部配置与运行策略；本模块不装配产品依赖。验证未登记、停用、仅平台应用及同产品不同应用的权限边界，更新配置与应用登记指南。

## 2. HTTP 合同与正式发布文档

- [x] 2.1 将资料域副本和擦除改为 `/me/profile-data`，保留同应用本人及擦除约束，移除旧路径。用定向请求或相关 Bruno 场景核新路径成功、旧 GET/DELETE 均 404、其他人或应用无权访问；同步隐私使用页和客户端调用方（若有）。
- [x] 2.2 在产品规格冻结后统一在 `/precision-speed` 命名空间接线；领域错误先转为公共响应，移除全局中间件中的产品路径和领域类型依赖。核公共路径、产品路径、旧路径不存在、请求 ID、错误头/无缓存与无效可选凭据不降级；产品各自更新消费说明。
- [x] 2.3 分开标准客户端、受控与服务端契约；生成 OpenAPI、核唯一 `operationId` 和标准／受控路由差集，运行受影响 Bruno；更新 Wiki 状态与 API 入口，不将候选操作写成现行。

## 候选验收记录

- **1.2 · `5421838`**：独立 PostgreSQL 迁移角色从空 schema 写入 23 条与源码一致的历史；无 DDL 权限的 HTTP 角色用生产模板启动，两个探针均返回 `200`，观测到 0 条 DDL，迁移历史和对象摘要保持不变。Docker／Compose 容器启动、启用应用业务权限及真实部署未验证。此部署切片不改变前端合同。
- **2.1 · `115004cc`**：标准装配与 OpenAPI 8/8、独立 PostgreSQL 的定向 Rust 2/2、Bruno 隐私 60/60。前端 `6865ea3` 无受影响调用。组合接线后的正式文档和生成物由 2.3 统一核对。

以上候选已随 `2670302` 合入 `dev`（`5421838`、`115004cc` 分别以 cherry-pick `131edcc`、`3de04f2` 落地），组合基线为 `64a3b97`，逐条复验见下；组合验收报告存于本机 `.git/plat-close-compose-verify.9cefd2a5/`，不入库。

- **1.1 · `38dd2834`**：该候选的 CLI 定向用例 7/7，覆盖纯预检、严格作用域、AppID 边界、不同进程选项与无关依赖；[本机预检说明](../../../docs/wiki/configuration.md#连接依赖前检查配置)已补。最终组合须复验产品配置入口，不以成功预检判定密值、连接或业务就绪。
- **1.3、2.2、2.3 · `6a1813d`**：同一 Hub 候选的 12 项文字、回复和作者操作通过标准装配；正式客户端 32 项、服务间 2 项，受控册退役，维护只在合成夹具。社区由组合入口发布、产品模块构造，唯一密钥引用为 `settings.products.precision_speed.community_cursor_key_env`，没有旧键。OpenAPI 定向 9/9，Bruno 文字 27/27、维护夹具 19/19、旧选站回归 12/12；已有 `120425` 的合成账本只追加 `112725`，旧 pending 阻断且不改库。[启停用法](../../../docs/wiki/precision-speed.md#标准文字社区候选)已对账。旧测速仍存平台依赖，需在新版目录切换后复验；真实库存与停写、前端真宿主、生产不代签。
- **1.1 · `64a3b97`**：组合验收的真实 CLI 9 例（`logs/run.sh`：开发/生产空态各退出 0，未知平台键、旧键位置、AppID 首尾空白、两个目标静态约束各退出 1，非法目标 2，帮助 0），库与 Redis 哨兵连接 0、私有根未建、输出无密值（`LEAK=NO`）；`tests/config_check_cli.rs` 7 项通过，覆盖纯预检、严格作用域、AppID 边界与不同进程选项。未验：有副作用的真实依赖启动与逐应用产品配置入口；`docs/wiki/configuration.md` 的「候选」措辞与旧基线说明本轮已修正，但密值与连接就绪仍不能由预检代签。
- **1.3 · `64a3b97`**：真实隔离库与真实配置驱动装配下，仅平台应用与停用应用访问产品路径均 404，且在凭据解析前拒绝，同产品两应用错会话 401，旧应用根产品路径 404 无重定向；`platform::applications::products::tests::*` 3 项与 AppID 拒绝 1 项通过。未验：多产品共存于同一进程的真实配置、生产启用。
- **2.2 · `7bf820f`、`64a3b97`**：候选接口直接替换为 `/api/v1/apps/{app}/precision-speed/speed-tests/candidates`，旧 `/speed-test-candidates` 返回 404、不读目录、不计配额（定向 Rust 4 项）；`src/middleware` 对 `miniapps::precision_speed` 的引用清零，缓存、请求 ID、超时与错误归一化改由产品路由声明的 `RoutePolicy` 提供；Bruno `candidates` 12/12、`text` 27/27，OpenAPI 操作数仍 32。本记录只覆盖候选路径与中间件解耦，社区业务交付仍属 Precision Speed 变更（`add-precision-speed-community`）；前端 `dev@6865ea3` 仍拼旧候选路径，需另开工位跟随。
- **2.3 · `64a3b97`**：`docs/api/openapi.json` 32 个操作全在 `/api/v1/apps/{app}/` 下，`docs/api/openapi-service.json` 仅 `GET/POST /webhooks/wechat/apps/{app}` 2 个操作；合计 34 个操作 `operationId` 全局唯一，两册路径方法交集为空；`requests::openapi::each_openapi_matches_its_actual_route_scope` 断言标准路由等于两册并集且客户端册恰 32 项，`operations_tags_and_components_are_consistent_in_all_documents` 通过；Bruno 七套件 154/154。未验：`docs/api/README.md` 仍以 `dev@f045c4d` 为准、标准表仍列 `/me/personal-data` 和受控社区册，属遗留文档漂移，本轮未改。
- **3.1 · `64a3b97`**：按[阶段收尾](../../../docs/openspec-stage-closeout.md)对账合同、使用、状态与证据：本页勾选逐条映射到组合验收报告，[阶段交接](../../../docs/verification/platform-stage-handoff.md)、[Wiki 状态](../../../docs/wiki/status.md)与[路线图](../../../docs/miniapp-platform-roadmap.md)按 `dev@64a3b97` 更新；`openspec validate --all --strict` 18/18 通过，改动文件的相对链接逐条核对。前端仓受候选路径变更直接影响（`dev@6865ea3` 仍拼 `/speed-test-candidates`），按阶段收尾规则不签双仓阶段，跟随工作另行派发；Docker/Compose、真实微信、预发布/生产与 7 项 `#[ignore]` 仍受环境限制，未签。

## 3. 单仓验收与交接

- [x] 3.1 按 [阶段收尾](../../../docs/openspec-stage-closeout.md)对账合同、使用、状态和证据；Hub 与前端分别走最短适用验证，记录前端是否受本变更直接影响。不做 C4 或双仓联调，不执行真机、外部服务或生产操作；失败和未验项单列。

## Workflow follow-up

- 项目全部实现收口后，分别冻结 Hub 和前端的最终差异，由未参与该仓实现的工位各审本仓全部变更一次；修复后只复核对应差异。
- 整个变更达成约定范围与必需验收后再同步已交付主规格并归档；未交付产品行为和待用户实测不冒充通过。

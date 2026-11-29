# 本地运行与验证

[返回功能索引](README.md)

## 本地启动

开发者可用独占的 Compose 项目启动 API 和 PostgreSQL。先确认示例端口空闲（不空闲时换一组），当前工作树没有会加载真实秘密或连接共享依赖的本机覆盖，也没有修改默认关闭的业务配置。以下命令从仓库根目录运行，选择自己新建、未被占用的 Compose 项目名。

```sh
APP_PORT=15150 POSTGRES_PORT=15432 docker compose -p hub-wiki-local up --build --wait
curl --noproxy '*' -fsS http://127.0.0.1:15150/_readiness
```

完成联调后，用同一个项目名停止：

```sh
APP_PORT=15150 POSTGRES_PORT=15432 docker compose -p hub-wiki-local down
```

首次启动需要可用的基础镜像和 Rust 依赖。也可只启动 `postgres`，然后按[根 README](../../README.md#本地启动)在主机运行 `cargo loco start`；将 `DATABASE_URL` 指向自己的本地开发库并匹配 `POSTGRES_PORT`。Compose 的 `APP_PORT` 是宿主映射，原生进程由 `PORT` 和 `BINDING` 控制，开发模板默认绑定回环。生产另用[生产模板](../../config/production.yaml)，需要 `DATABASE_URL`、`HOST` 及部署侧网络和数据库验收；本地启动不验证生产镜像、持久盘或对外入口。停止后默认保留开发卷，清理前先确认卷只属于该次演练。

## PostgreSQL 与隔离验证

开发库用于启动和探针。写入测试、下文的任务演练和 Bruno 不使用 Compose 初始化的测试库。按 [R0 验证环境](../../tests/README.md) 准备一个仅监听回环、自己管理的一次性 PostgreSQL 实例，专库使用 UTF-8（昵称回归包含非 ASCII 字符），显式注入 `TEST_DATABASE_URL`，使用指定的受限角色、独立库和端口；不要使用共享开发、生产、转发端点或真实数据。`config/test.yaml` 故意不可连接，普通 CLI 指定 `test` 环境不会启用护栏。需要跑会修改数据的 CLI 时，优先用已封装该命令的 R0 集成夹具，不直接对共享环境运行。

```sh
cargo test --locked --test verification_isolation
```

测试在通过护栏后创建并清理当轮 schema。若报连接或护栏失败，核对独占实例、显式地址/端口、角色权限和环境，别放宽护栏。若强杀或数据库断开，确认所有夹具已停止，再由管理员回收该一次性实例；不要按 `verify_` 前缀在任何共享库批量删除。[隔离断言](../../tests/verification_isolation.rs)

## API 契约与 Bruno

[OpenAPI JSON](../api/openapi.json) 是当前请求/响应契约；[API 文档](../api/README.md#生成和预览)给出生成与 Scalar 预览步骤。`cargo api-docs --check` 检查已提交的导出，不启动 API 或连库。`cargo test --locked --test mod openapi` 分别对照标准和受控装配；就绪探针连库另按 [R0](#postgresql-与隔离验证)验证。`cargo loco routes`、`cargo loco task` 是运行时入口清单，使用已配置的本地开发环境；列出入口不表示业务已启用。按 [Bruno 说明](../../tests/bruno/README.md) 在 PATH 准备 `bru`、Python 3 和 R0 专库，例如从根目录运行：

```sh
python3 tests/bruno/run.py sessions
```

改为 `all` 验全部合成套件。统一运行器自行启动回环夹具、分配端口、执行对应冒烟和回归，保留 `target/bruno/` 下的脱敏计数。失败时先核套件名、PATH、专库（含编码）与进程是否启动；不要改指远程 `baseUrl` 或保存原始含令牌的输出。外部真实依赖和真机不在 Bruno 覆盖内。

## 探针和日志

开发或运行值守可在自己的开发实例读 `GET /_health`、`GET /_readiness`，前者判断进程能否响应，后者检查 PostgreSQL 等框架运行依赖，不代表某应用、微信、私有盘或 Redis 已就绪。诊断命令只输出检查名和状态，别打印渲染配置：

```sh
cargo loco doctor --environment development
curl --noproxy '*' -i http://127.0.0.1:15150/_health
```

用响应 `x-request-id` 找到 `http_request_completed`，再用其中的 `trace_id` 对照脱敏依赖跨度；`LOG_LEVEL` 调整级别。开发和生产可通过 `MINIAPP_OTLP_TRACES_ENDPOINT` 注入完整的 OTLP/HTTP 路径；默认留空仍有本地 trace ID。没有 Collector 时不填；配置出错或采集失败时核路径、可达性和 TLS，必要时置空并重启，业务请求不等待导出。生产 Collector、采样容量和留存另验。[日志与链路规则](../architecture.md#链路追踪) · [探针与回环追踪测试](../../tests/requests/runtime.rs) · [诊断测试](../../tests/diagnostic_cli.rs)

## 可选 Redis

供有明确联调需求的开发或运行人员验证连接。默认不连、不读秘密；目前只在启动时认证并 `PING`，无键消费者、不承载会话、队列、缓存或排行榜。若仅想验证功能，按[隔离 Redis 说明](../platform-configuration.md#可选-redis)给 `MINIAPP_TEST_REDIS_SERVER` 指定支持 TLS 的本机可执行文件，使用测试自行启动的回环实例：

```sh
cargo test --locked --lib integrations::redis::tests -- --include-ignored --skip tls_requires_a_trusted_matching_endpoint
```

上例跳过 TLS 用例；验 TLS 时按原说明注入本轮证书材料并去掉跳过参数。要给独占回环开发实例显式启用，在 `settings.platform.redis` 配 `enabled: true` 与 `uri_env: MINIAPP_REDIS_URI`，进程环境注入该实例的合成连接串。生产须用具名 ACL 用户、`rediss://` 和匹配端点的受信证书；连接验证账号仅需 `PING`。认证失败或启动超时会阻止平台登记发布；核对 URI 转义、ACL、证书和端点，修正后重启。不需要时关开关或移除 Redis 块再重启；HTTP 就绪探针不探测 Redis。[实现测试](../../src/integrations/redis/tests.rs) · [实际启动测试](../../tests/platform_runtime_cli.rs)

## 故障速查

| 现象 | 先核对 |
| --- | --- |
| 端口不通、进程未启动 | 端口是否冲突；数据库是否可连接；再用 doctor 和启动日志查 YAML、秘密引用、能力依赖，不输出配置原值。 |
| 健康正常、就绪失败 | 核 PostgreSQL、自身连接池和环境选择；共享实例问题交给数据库负责人。 |
| 路由在清单，请求却 404 | 核应用键与功能开关；[社区](precision-speed.md#受控文字社区与举报)需受控装配，标准启动没有这组路由。 |
| 401 或 Bearer 挑战 | 核环境、路径应用、会话到期或撤销；见[登录与会话](applications.md#登录与会话)。 |
| 429、503 或请求超时 | 区分本进程限额、没有候选、审核不可用和依赖超时；按响应头及请求 ID 对照功能页，别盲目重发可能已提交的写入。 |
| 微信无确认 | [回调页](wechat.md#安全回调)区分握手、验签、分派和持久确认。 |

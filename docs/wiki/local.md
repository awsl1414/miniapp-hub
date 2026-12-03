# 第一次启动与本地联调

[返回使用指南](README.md) · [配置速查](configuration.md) · [预发布和生产](deployment.md)

## 本地启动

两条路径只选一条。第一次只检查服务和 PostgreSQL：不用登记应用、启动 Redis、准备微信账号或发出微信请求。以下命令在仓库根目录执行，第二终端的探针可在任意目录执行。先检查本机覆盖没有启用外部依赖，端口未被其他程序占用。

安装 GNU Make 时，可在仓库根目录用 `make routes`、`make dev` 替代下方两条 `./scripts/dev` 命令。第二终端运行 `make health` 检查两个探针；如果 Hub 使用 `5250`，运行 `make health PROBE_URL=http://127.0.0.1:5250`。探针地址默认固定为本机 `5150`，不从 `.env` 推断端口。仅浏览 OpenAPI 不用启动 Hub，见[本地文档预览](../api/README.md#生成和预览)。

### 路径 A：主机 Rust + 已有开发 PostgreSQL

安装 rustup、本机编译工具（C/C++ 工具链、CMake）和 Python 3。Rust 版本由 [rust-toolchain.toml](../../rust-toolchain.toml) 选择。准备可由本项目运行迁移的专用 PostgreSQL 开发库和有迁移权限的账号；不要用生产库、共享库或写入测试库启动。初次启动不需要 `development.local.yaml`。需要覆盖配置时，`./scripts/dev` 固定选 `development`，从 `config/`（或 `LOCO_CONFIG_FOLDER` 指定的目录）读取 `development.yaml` 和同目录的 `development.local.yaml`。覆盖文件按键合并，应用列表整体替换，见[配置生效顺序](configuration.md#生效顺序)。

1. 若没有 `.env` 就复制模板，已有则保留并编辑（只加载你信任的文件）：

   ```sh
   if [ -f .env ]; then
     printf '%s\n' '保留已有 .env，请核对其中的 DATABASE_URL、PORT'
   else
     cp .env.example .env
   fi
   ```

2. 用编辑器替换原 `DATABASE_URL` 那一行（账号、密码、地址、端口、库名都必须与实际开发库一致）。例如本机库的合成连接配置：

   ```sh
   DATABASE_URL='postgres://wiki_dev:example-password@127.0.0.1:15432/miniapp_hub_development'
   PORT=5150
   LOG_LEVEL=info
   ```

   URI 格式是 `postgres://账号:密码@主机:端口/库名`，密码中的 `@`、`:` 等 URI 保留字符须百分号编码。不要把连接串贴入工单或日志。模板中的 `APP_PORT` 不会改变主机服务监听端口。

3. 从仓库根目录预检并启动。入口读取根目录的 `.env`；当前终端已导出的值优先。也可不创建 `.env`，直接向入口注入 `DATABASE_URL`。

   ```sh
   ./scripts/dev routes && ./scripts/dev
   ```

   `routes` 检查框架配置和数据库连接，成功后列出 `GET /_health`、`GET /_readiness` 等路由，不启动服务、执行迁移或验证平台能力是否已装配。默认启动会对开发库执行缺失迁移，并监听 `127.0.0.1:5150`。主机端口可在 `.env` 设置 `PORT`，也可用 `PORT=5250 ./scripts/dev` 临时覆盖；探针使用实际端口。

4. 第二个终端验证：

   ```sh
   curl --noproxy '*' -i http://127.0.0.1:5150/_health
   curl --noproxy '*' -i http://127.0.0.1:5150/_readiness
   ```

   两条都应收到 `HTTP/1.1 200 OK`、`x-request-id` 和 `{"ok":true}`。用 `Ctrl+C` 停止第一个终端的应用，不停数据库；再执行第 3 步、重复两个探针即可重启。修改环境文件后也须重新执行第 3 步。

### 路径 B：Compose 全套，或仅起 PostgreSQL

安装 Docker Engine 和 Compose 插件，确保能拉取基础镜像及 Rust 依赖。用未被使用的项目名（示例 `hub-wiki-local`）；`15150` 和 `15432` 是任选的两个空闲回环端口。Compose 自动读取 `.env` 做插值；下面的同行变量覆盖其中对应值。全套启动：

```sh
APP_PORT=15150 POSTGRES_PORT=15432 docker compose -p hub-wiki-local up --build --wait
curl --noproxy '*' -i http://127.0.0.1:15150/_health
curl --noproxy '*' -i http://127.0.0.1:15150/_readiness
```

期待两个 `200 OK` / `{"ok":true}`。容器应用使用镜像的 `production` 模板，在 Compose 网络连接 `postgres:5432`，监听容器内部 `5150`。宿主端口映射是 `APP_PORT:5150` 和 `POSTGRES_PORT:5432`，都只绑定宿主回环；容器里的 `127.0.0.1` 不是数据库容器。Compose 不转发主机的数据库连接串、微信秘密或本机 YAML。生产不要复用 Compose 的初始账号和口令。

只需要数据库（不要同时启动 Compose 的 app）时，从同一目录执行：

```sh
APP_PORT=15150 POSTGRES_PORT=15432 docker compose -p hub-wiki-local up -d --wait postgres
if [ ! -f .env ]; then cp .env.example .env; fi
```

编辑 `.env`：将 `DATABASE_URL` 填为 `postgres://loco:loco@127.0.0.1:15432/miniapp_hub_development`，`PORT=15150`。随后从仓库根目录执行：

```sh
./scripts/dev routes && ./scripts/dev
```

第二个终端执行上面 `15150` 的两个探针。初次初始化数据卷时会建开发库及一个模板测试库；后者**不符合写入验证专库约定**。更改初始化设置不重建旧卷。

仅起 PG 时先用 `Ctrl+C` 停主机应用。停止 Compose 用同一项目名，默认留卷；重新执行对应的 `up` 即可恢复并重验探针：

```sh
APP_PORT=15150 POSTGRES_PORT=15432 docker compose -p hub-wiki-local down
```

既有记录已在隔离回环库验证主机路径和两个探针。Compose 只对照仓库模板，未实跑镜像构建和容器启动。

## PostgreSQL 与隔离验证

`DATABASE_URL` 指向开发服务使用的库，可运行开发迁移。Bruno 合成演练和写入测试另用独占的、只监听回环的 PostgreSQL 实例，角色、权限和库名按[验证环境](../../tests/README.md)准备，库用 UTF-8，并向运行器进程显式注入专库的 `TEST_DATABASE_URL`。复制 `.env.example` 不会准备该专库：模板中的同名示例使用 Compose 开发账号，无法通过测试角色检查。不要用 Compose 初始化的测试库、共享实例、代理或真实数据。失败先核隔离条件和连通性；停止演练后由管理员回收本轮专用实例。仓库 `config/test.yaml` 的数据库 URI 故意不可连接，普通 `--environment test` 不会读取 `TEST_DATABASE_URL` 或启用专库护栏。

## API 契约与 Bruno

[接口范围](../api/README.md#接口范围)给出客户端册（标准启动注册与文字社区）和服务间回调册的完整路径表；[OpenAPI](../api/openapi.json)可查小程序客户端的请求与响应结构。只验证刚启动的实例，用上面的两条探针，不需要专库或 Bruno。

要离线试登录、隐私、文件等操作，准备 PATH 上的 `bru`、Python 3 和[隔离专库](#postgresql-与隔离验证)，再从仓库根目录运行：

```sh
python3 tests/bruno/run.py sessions
```

它启动独占回环服务、以合成码兑换会话、读取本人、撤销并检查失效。换成 `all` 跑全部，或从[集合运行说明](../../tests/bruno/README.md)选择场景。查看终端和 `target/bruno/` 的通过/失败摘要；失败先核 PATH、专库与套件名。不要将合成集合改指远程服务，或打印真实令牌与收件正文。

要对着已启动的实例验证客户端契约，用另一条路径：`python3 tests/bruno/run.py --target live all`（或用 `--base-url` 指向其他实例）。它不建 schema、不读写 `TEST_DATABASE_URL`，用例在 `tests/bruno/live/` 下，与合成集合分开存放，断言的是已部署实例的实际契约；需要真实微信登录换码的成功路径不在其中。跑前先做上面的两条探针。写入只发生在游客成绩，带 TTL，详见[集合运行说明](../../tests/bruno/README.md#脏数据与清理)。

## 探针和日志

`/_health` 验进程响应，`/_readiness` 检查 PostgreSQL 等框架运行依赖，不证明微信、应用、Redis 或私有盘就绪。`doctor` 只输出检查名称和状态，不验证平台装配。直接运行 Cargo 时只在确认 `.env` 可信且符合 shell 语法后使用下例；它不会沿用 `./scripts/dev` 的字面量解析及已导出变量优先规则：

```sh
(
  set -a
  . ./.env
  set +a
  cargo loco doctor --environment development
)
```

根据响应的 `x-request-id` 找 `http_request_completed` 日志，再用 `trace_id` 关联。`LOG_LEVEL` 调节级别；有自己的 Collector 才在启动环境设置 `MINIAPP_OTLP_TRACES_ENDPOINT` 为完整 OTLP/HTTP 地址（通常以 `/v1/traces` 结尾）；留空关闭导出，不妨碍本地链路 ID。失败核对路径、可达性和证书，或清空并重启。[日志与链路参考](../architecture.md#链路追踪)

日志按域分开：`platform`（认证会话、内容安全、私有文件、资料与隐私）、`http`（请求完成）、`miniapp::<应用键>`（各小程序业务）、`integration::wechat`（微信接口、回调、审核）、`task::<任务名>`（定时任务，`task` 覆盖全部任务）。域写在 tracing target 上，所以能直接按域过滤：

```sh
# 只看定时任务的 debug 进展
RUST_LOG='miniapp_hub=info,miniapp_hub::log::task=debug' cargo loco --environment development task precision_speed_web_job
# 只看微信集成
RUST_LOG='miniapp_hub::log::integration::wechat=debug' cargo loco --environment development start
```

长期配置不用记 target：在 `config/development.local.yaml` 的 `settings.logging.domain_levels` 写域前缀到级别的覆盖，例如 `task: debug`、`task::precision_speed_web_job: trace`；全局默认仍是 `LOG_LEVEL`。域前缀必须是已登记域的前缀，拼错会在启动时报错并列出可用域。`RUST_LOG` 优先级最高，会整层接管基础过滤（域覆盖不再生效），适合现场排障后立刻撤掉。

定时任务在调度进程里以子进程运行，输出落在调度进程继承的 stdout 上，日志因此遵循同一套域与级别：`task_started`、`task_completed`（带 `elapsed_ms`）、`task_failed`（带 `error`）以及各任务的关键分支事件（如 `domain_sync_fetch_failed`、`media_reviews_swept`）。`cargo loco task <name>` 直接运行时同样能看到这些事件。

## 可选 Redis

只需要验证 Redis 连接时使用，不会为会话、队列、缓存或排行榜提供存储。默认关闭，不需要 Redis 服务或秘密。先准备自己可控的实例和 ACL 账号（只需 `PING`），按[配对示例](configuration.md#本机配对示例)在 `config/development.local.yaml` 的 `settings.platform` 下开启 `redis.enabled: true`，`uri_env: MINIAPP_REDIS_URI`。在 `.env` 注入 `MINIAPP_REDIS_URI='redis://:example-password@127.0.0.1:16379'`，替换为自己的独占实例，再按主机路径重启。开发回环样例认证默认用户；部署用 `rediss://` 和具名 ACL 用户、受信证书、单节点 DB 0，不能跳过 TLS 检查。

`start` 成功说明启动认证和 `PING` 已通过；设置 `LOG_LEVEL=debug` 可查看 `ready` / `disabled`。`routes`、`doctor` 和 HTTP 就绪不会探测 Redis。认证或连接出错会阻止首次启动，核地址、密码转义、ACL、证书及端点；改密钥后重新注入并重启。不再需要时移除 Redis 块或设为关闭，重启验证应用和探针，随后撤下专用凭据。[网络、ACL 和 TLS 细则](../platform-configuration.md#可选-redis)

## 故障速查

| 现象 | 怎么判断与恢复 |
| --- | --- |
| `./scripts/dev` 提示缺少或无法加载 `.env` / `DATABASE_URL` | 在项目根 `.env` 填写连接串，或在当前终端导出 `DATABASE_URL`。检查是否曾导出空值或旧值；导出的值会覆盖文件。加载失败时按提示检查文件权限、编码和对应行。 |
| `make dev`、`./scripts/dev routes` 或启动失败 | 默认实时显示脱敏的 Cargo/Loco 标准错误，并保留退出码。出现 `Address already in use` 时先检查 `lsof -nP -iTCP:5150 -sTCP:LISTEN`，不要再开一个同端口服务；确认是自己的旧实例后，在原终端按 `Ctrl+C` 再启动。出现 `PoolTimedOut` 时先核对开发库和连接配置，不要先调大超时。分享输出前仍须检查是否含业务数据或本机路径。 |
| 应用端口拒绝连接 | 核启动命令是否已经结束、端口是否被占、主机 `PORT` 还是容器 `APP_PORT`，以及监听地址和防火墙。先从实际运行环境查探针再查网关。 |
| 健康 `200`，就绪 `503` / `{"ok":false}` | 查 PostgreSQL 和连接池；修复后重验，部署期间不要让流量进入未就绪实例。 |
| 路由存在，请求 404 | 核应用键、启用状态、运行环境及实际二进制版本。文字社区在现行 `dev` 已标准注册，另核 `product: precision-speed` 绑定与新路径；只运行旧版二进制时才按[标准文字社区候选](precision-speed.md#标准文字社区候选)复核。 |
| 401、429 或 503 | 核同应用会话、到期和撤销；按 `Retry-After` 退让。503 用请求 ID 区分依赖失败、无候选或审核不可用；不要盲重发可能已提交的写入。 |
| 微信收不到确认 | 按[回调页](wechat.md#安全回调)区分握手、签名、事件支持和收件确认。 |

数据库分三层查（替换成 `.env` 内的地址、端口、账号和库名）：

1. **可达性**：`pg_isready -h 127.0.0.1 -p 15432` 应显示 `accepting connections`。失败则查实例、端口映射、网络；它成功不代表账号正确。
2. **认证**：`psql -h 127.0.0.1 -p 15432 -U wiki_dev -d postgres -W -c 'select 1'`，在提示中输入密码。使用管理员指定、该账号允许连接的已知数据库；核对密码、账号、连接规则和 URI 转义。权限拒绝请找数据库负责人。
3. **目标库**：将 `-d postgres` 换成 `-d miniapp_hub_development`，应得到 `1`。区分库不存在、无连接/迁移权限与连错实例。修正 `DATABASE_URL`，重新运行 `./scripts/dev routes`、`./scripts/dev` 和探针。

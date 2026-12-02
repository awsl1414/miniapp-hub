# 配置文件与环境变量

[返回使用指南](README.md) · [配置设计分析](../configuration-design.md)

## 生效顺序

1. CLI 的 `-e development` 或 `--environment production` 优先。没传才看进程的 `LOCO_ENV`，再看 `RAILS_ENV` / `NODE_ENV`，最后是 `development`。镜像默认 `LOCO_ENV=production`；不要用空串表示默认。主机用 `./scripts/dev` 时固定选择 `development`；直接运行 `cargo loco` 时从仓库根目录显式选择环境。
2. Loco 在工作目录的 `config/`（或者 `LOCO_CONFIG_FOLDER` 指定的**唯一目录**）找 `<环境>.yaml` 和可选的 `<环境>.local.yaml`。只有覆盖文件时，它须是一份完整配置；两者都没有就失败。生产容器的默认目录是 `/app/config`。
3. 分别用当前进程环境渲染文件，再解析 YAML。`get_env` 只读进程环境：缺失时才用 `default`，没有默认则报错。设成空字符串不会回落，可能导致必填项、数字或布尔值无效。生产模板缺少 `HOST` 或 `DATABASE_URL` 时，即使覆盖文件另填这些字段，基础文件仍渲染失败。
4. 覆盖文件按对象逐键深合并。标量和列表整体替换：覆盖 `server.port` 不丢 `server.binding`，但 `settings.platform.apps` 要填该环境需要的**完整**应用清单，不会按 key 合并；空列表清空清单。停用已登记应用按[停用步骤](applications.md#应用登记)显式登记为停用，不把删除配置当成删除数据。未知平台键、无效依赖或重复键要修正，别用 `null` 隐藏错误。

## 本机配对示例

从仓库根目录运行 `test -f .env || cp .env.example .env`。有文件就编辑已有变量，不覆盖真实本机配置。以下全是合成值；IP、端口、库名和账号应与你自己的独占开发库一致。第一次启动只需数据库、端口和日志那几行，不必添加任何应用秘密或 Redis。

```sh
# .env（本机使用，不提交）
DATABASE_URL='postgres://wiki_dev:example-password@127.0.0.1:15432/miniapp_hub_development'
PORT=5150
LOG_LEVEL=info
# 仅在启用下方合成登记时需要；不能用于真正的 wx.login
EXAMPLE_WECHAT_SECRET='synthetic-only'
# 仅在需要 Redis，且本机已有启用密码的独占实例时填写
# MINIAPP_REDIS_URI='redis://:example-password@127.0.0.1:16379'
```

保存为 `config/development.local.yaml`（已忽略）。基础文件由仓库提供；如已有本机覆盖，合并到已有键下，不重复写同级 `settings`。

以上示例只登记通用应用，不含精准测速。给应用增加 `product: precision-speed` 时，社区与成绩各需一个独立秘密；`config/development.local.yaml` 的 `settings.products.precision_speed` 下引用环境变量，合成值示例如下（真实值不提交），详见[精准测速必填秘密](#精准测速必填秘密)。

```sh
# .env 追加（合成值，仅本机）
MINIAPP_COMMUNITY_CURSOR_KEY='c3ludGhldGljLW9ubHktMzItYnl0ZS1rZXktZm9yLWRldg=='
MINIAPP_RESULTS_DEPLOYMENT_SECRET='11111111-1111-4111-8111-111111111111:c3ludGhldGljLW9ubHktMzItYnl0ZS1rZXktZm9yLWRldg=='
```

```yaml
# config/development.local.yaml 追加（与上方 settings.platform 同级）
settings:
  products:
    precision_speed:
      community_cursor_key_env: MINIAPP_COMMUNITY_CURSOR_KEY
      results_deployment_env: MINIAPP_RESULTS_DEPLOYMENT_SECRET
```

```yaml
# config/development.local.yaml（通用应用示例）
settings:
  platform:
    apps:
      - key: example
        id: 11111111-1111-4111-8111-111111111111
        enabled: true
        wechat:
          app_id: wx-example
          secret_env: EXAMPLE_WECHAT_SECRET
    # 可选；有独占 Redis 时解除以下三行的注释
    # redis:
    #   enabled: true
    #   uri_env: MINIAPP_REDIS_URI
```

```sh
./scripts/dev
```

正常启动会保留基础配置中的数据库、回环绑定和日志，并登记 `example`。真实接入请换成自己负责的标识和凭据，按[登录闭环](applications.md#登录与会话)查 `/me`；本机合成值只验证登记，微信不会接受它。修改任何一份文件都要退出、重新加载环境并重启；不要打印环境变量或渲染结果。

## 连接依赖前检查配置

现行 `dev` 已提供配置预检（[`src/bin/main.rs:94`](../../src/bin/main.rs#L94)），按 `--target` 校验 `start` 或 `miniapp_private_file_reap` 的生效配置。从项目根目录运行，环境和模板目录应与计划启动的进程相同。直接执行 Cargo 不会读取根目录 `.env`，只注入模板渲染所需且已获准的进程变量。

```sh
cargo loco config-check --environment development --target start
```

成功返回 `0` 并打印「配置预检通过；未验证运行依赖。」它会检查合并结果、声明和引用规则，不读取秘密引用的值，不连数据库、Redis 或微信，也不修改应用登记。不通过时按脱敏错误修正合并后生效的键、重复声明或必需依赖；AppID 首尾空白必须在配置中修正，不能借启动改写登记。预检通过后，再用同一配置启动并检查[两个探针](local.md#探针和日志)。需要检查 F1 回收时显式使用 `--target miniapp_private_file_reap`；该目标不替代 `start` 预检。

## 目录作业配置

现行模板只保留 `settings.products.precision_speed.catalog` 的采集参数（`timeout_ms`、`concurrency`），旧的 `precision_speed_catalog.sync_enabled`、`sync_slot`、`health_enabled` 与 `health_endpoints` 已随固定 CSV 目录和健康任务退役，不再被接受。合流候选的同步槽与目录通知另用 `settings.platform.notifications.catalog_discovery_enabled` 和 `routes.ops-catalog-discovery`，不在环境模板中填真实值。参见[新版选站与采集桥接](precision-speed.md#新版选站与采集桥接)、[目录候选用法](precision-speed.md#目录调度与发现通知候选)和[通知候选用法](notifications.md#目录发现通知候选)。

## 精准测速必填秘密

启用 `product: precision-speed` 的应用后，社区与成绩各要求一个**独立**秘密引用。引用写成大写环境变量名，且不得与任何应用的 `wechat.secret_env` 等认证秘密复用；值只在服务进程环境注入，不进 YAML、模板或报告。

```yaml
settings:
  products:
    precision_speed:
      community_cursor_key_env: MINIAPP_COMMUNITY_CURSOR_KEY
      results_deployment_env: MINIAPP_RESULTS_DEPLOYMENT_SECRET
```

```sh
# .env（本机，不提交）
MINIAPP_COMMUNITY_CURSOR_KEY='<标准 Base64，解码至少 32 字节>'
MINIAPP_RESULTS_DEPLOYMENT_SECRET='<部署 UUID>:<游标键 Base64，解码至少 32 字节>'
```

- **社区游标键**（`community_cursor_key_env`）：存在启用的 precision-speed 应用时是**启动硬依赖**，缺失、编码无效或解码不足 32 字节都会拒启。用独立高熵随机值，标准 Base64 编码。
- **成绩部署秘密**（`results_deployment_env`）：内容为「部署 UUID」或「部署 UUID:游标键 Base64」；游标键缺省时按应用与部署派生，显式提供时解码须至少 32 字节。缺失时不装配成绩路由，本人读写与榜单返回 `503`。同一部署共享不透明游标和公开版本签名域，多副本必须使用同一值。
- 两者都受「独立大写引用」校验：与同应用认证秘密相同会被预检拒绝。本机开发只需验证启动时填合成值；真实部署由服务管理器注入。`cargo loco config-check` 只校验引用声明，不读取秘密值。

## 常用项速查

| 项 | 在哪里填，何时必填 |
| --- | --- |
| 环境与目录 | 主机用 `./scripts/dev`；部署通常用 `production`；自带模板目录才设置 `LOCO_CONFIG_FOLDER`，建议绝对路径。 |
| PostgreSQL | `./scripts/dev` 与生产配置都要求 `DATABASE_URL`，主机可在根 `.env` 填写或从终端注入。直接用 `cargo loco` 时，开发模板仍有默认连接串。URI 密码中的保留字符要百分号编码。 |
| 监听与 URL | 主机和镜像进程用 `PORT`（默认 5150）和 `BINDING`（开发 127.0.0.1，生产 0.0.0.0）；CLI `start --port/--binding` 可覆盖本次监听。`HOST` 是服务 URL，不控制监听，生产必填。`APP_PORT` / `POSTGRES_PORT` 只控制 Compose 的宿主机映射。 |
| 日志与超时 | `LOG_LEVEL=info`；`REQUEST_TIMEOUT_MS=5000`、`WECHAT_TIMEOUT_MS=2000`（启用会话时应大于零且严格小于请求总超时）、`REQUEST_BODY_LIMIT=2mb`。`MINIAPP_OTLP_TRACES_ENDPOINT` 缺失或留空均不导出。 |
| 微信 AppSecret / 回调密钥 | 每个应用分别引用，在启用对应能力的服务进程注入。`secret_env` 是变量名；回调另用 `token_env` 与 `encoding_aes_key_env`。标识和引用放 YAML，密钥值不进 YAML 或模板。 |
| Redis / 通知 | 仅在启用后需要。`uri_env` 指向服务进程秘密；告警渠道变量只注入[告警作业](notifications.md)，不要把它们传给所有 HTTP 副本。 |
| 精准测速秘密 | 启用 `product: precision-speed` 时，社区需 `community_cursor_key_env`（启动硬依赖）与成绩需 `results_deployment_env`（缺失则成绩路由 `503`）。二者必须是独立的大写引用，详见[精准测速必填秘密](#精准测速必填秘密)。 |
| 验证专库 | `TEST_DATABASE_URL` 只传给 [Rust/Bruno 的隔离验证](local.md#postgresql-与隔离验证)；它不是 `DATABASE_URL`，也不是 Compose 初始化的测试库。普通 `-e test` 不会自动套用护栏。 |
| 编辑器 / 构建 / 调度 | Postgres MCP 的 `DATABASE_URI` 独立，见[根 README](../../README.md#mcp)；`.cargo/config.local.toml` 是本机构建配置；[scheduler.yaml](../../config/scheduler.yaml) 是独立的调度配置，登记了精准测速的网页采集、桥接、健康测量与微信双栏同步四个作业，全部默认不随启动运行，见[新版选站与采集桥接](precision-speed.md#新版选站与采集桥接)、[健康测量作业](precision-speed.md#健康测量作业)与[微信双栏同步作业](precision-speed.md#微信双栏同步作业)；需要核对时用 `cargo loco --environment development scheduler --config config/scheduler.yaml --list`，不放平台配置或秘密。 |

| 场景 | 从哪里注入值 |
| --- | --- |
| 主机 `.env` | `./scripts/dev` 只读取项目根 `.env`，终端已导出的值优先（包括空值）。支持 `NAME=value`、单引号、双引号和注释；不会展开 `$` 或执行 shell。直接运行 Cargo/Loco 不会自动读取。 |
| Compose 开发 | 从仓库根目录默认读 `.env` 做插值（可显式 `--env-file .env.staging`）；只有位于 Compose `environment` 等传入配置的值才进入容器。仓库自带模板不会转发主机 `DATABASE_URL`、应用秘密或本机 YAML。 |
| 预发布/生产 | 由服务管理器或容器编排器把值注入指定的进程，配置目录单独挂载，只读授权；不能用仓库合成值替代部署密钥。 |

如果要直接使用 Loco CLI，可以在子 shell 显式加载自己信任且符合 shell 语法的文件，再指定运行环境。文件名不决定运行环境。

```sh
(
  set -a
  . ./.env
  set +a
  cargo loco --environment development start
)
```

旧配置改名或原地迁移见[平台配置参考](../platform-configuration.md#从旧设置原地切换)。

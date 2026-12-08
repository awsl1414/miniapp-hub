# 部署、探针与恢复

[返回使用指南](README.md) · [配置速查](configuration.md)

## 准备预发布或生产

用独立的 PostgreSQL、应用标识、秘密、入口域名和存储。预发布也可选 `production` 模板，在自己的目录和进程环境里注入预发布值；仓库没有 `staging.yaml`。不要把开发 Compose 直接暴露到公网。

1. 确认镜像或主机二进制版本、独立数据库及连通性。部署系统按进程注入 `DATABASE_URL`（见下方权限分工），`HOST` 填外部 HTTPS 基址，例如 `https://hub.example.invalid`（替换为自己的合法域名）；按需注入 `PORT`、`BINDING`、日志和功能秘密。对外 TLS、转发、超时、限体、脱敏日志由入口负责；限制未授权直接访问后端。
2. 以 [production.yaml](../../config/production.yaml) 为基础，把部署配置放在所选目录，可加同目录 `production.local.yaml`。主机从发布目录执行，或设绝对 `LOCO_CONFIG_FOLDER`；容器默认 `/app/config`，要加配置可挂载完整目录或单个覆盖文件（只读）。挂完整目录需同时提供基础模板以及实际使用的调度文件。容器默认以 UID/GID `65532:65532` 运行，只给它必要的配置读取和私有盘访问权限。

   要映射宿主目录存私有文件时，用 compose 的 `user:` 把容器用户改成该目录的属主，而不是在启动时 chown：容器在启动期就校验私有根能否 `canonicalize`，属主不一致会直接 `PermissionDenied` 退出。宿主目录若位于权限收紧的父目录下（例如家目录是 `0700`），容器用户即使拥有该目录也穿不进去，此时把数据放在父目录不受限的位置。
3. 首次可保持应用清单为空。启用前逐项验应用归属、所需微信资格及额度、网关、真实凭据和经授权的端到端调用。私有文件需先验独占持久盘和盘库恢复；目录候选、回调、Redis、告警各有自己的[启用边界](status.md)，启动和探针不会替你签收。

## 迁移、启动与验收

生产模板固定 `database.auto_migrate: false`，不再读取 `DB_AUTO_MIGRATE`。检查 `production.local.yaml` 没有覆盖为 `true`，也没有启用 `dangerously_recreate` 或 `dangerously_truncate`。由数据库负责人为同一目标库和业务 schema 配置两套独立登录授权：

| 进程 | 注入到该进程的 `DATABASE_URL` | 数据库权限 |
| --- | --- | --- |
| 一次性迁移作业 | 迁移角色连接串，仅发布作业可用 | 目标库连接、目标 schema 的创建对象权限和迁移需修改对象的所有者权限；可更新迁移历史，不使用超级用户。 |
| HTTP 副本 | 运行角色连接串，仅向服务注入 | 目标库连接与目标 schema 的 `USAGE`；按功能授予所需表读写和序列权限，不授予业务 schema 创建对象权限、所有者权限或迁移角色成员资格。确保没有通过其他角色或 `PUBLIC` 间接得到这些权限。 |

运行角色的表权限要在迁移**之后**授予，因为对象那时才存在。一次性设定默认权限，后续迁移新增的表就自动继承，不必每次发布都补授权。以迁移角色 `hub_prod_migrate`、运行角色 `hub_prod_runtime` 为例：

```sql
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO hub_prod_runtime;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO hub_prod_runtime;
ALTER DEFAULT PRIVILEGES FOR ROLE hub_prod_migrate IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO hub_prod_runtime;
ALTER DEFAULT PRIVILEGES FOR ROLE hub_prod_migrate IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO hub_prod_runtime;
```

漏掉这一步的现象是启动即失败，报「无法核对小程序应用登记」：启动时要把应用清单写进 `miniapp_applications`，运行角色没有表权限就写不进去。

1. 备份后，由部署管理器用同一发布物启动一个迁移作业，等待退出码 `0`。主机示例（替换安装路径；作业环境已注入迁移 `DATABASE_URL` 和 `HOST`）：

   ```sh
   LOCO_CONFIG_FOLDER=/opt/miniapp/config /opt/miniapp/bin/miniapp-hub --environment production db migrate
   ```

   `db migrate` 是 Loco 的显式迁移入口，不依赖 `auto_migrate`。若退出码非零，停止发布，核对连接目标、schema、授权及迁移错误；不要开 HTTP 自动迁移补救。成功后核对运行角色已获本次新增对象所需权限。
2. 由部署管理器在独立服务环境注入运行角色的 `DATABASE_URL` 和 `HOST`，再启动 HTTP 副本。不要在仍持有迁移连接串的终端执行 `start`：

   ```sh
   LOCO_CONFIG_FOLDER=/opt/miniapp/config /opt/miniapp/bin/miniapp-hub --environment production start
   ```

容器用同一版本镜像：迁移作业的参数为 `--environment production db migrate`（镜像的入口已是 `miniapp-hub`），HTTP 副本用默认 `start` 和 `LOCO_ENV=production`；两者分别注入各自连接串。容器中的数据库主机是部署网络地址，不是容器回环地址。若改内部 `PORT`，同时改容器映射、服务端口和探针。

调度器是独立进程，迁移与 HTTP 副本都不启动它。镜像已内置 `SCHEDULER_CONFIG=/app/config/scheduler.yaml`；从主机二进制启动时要自己设这个变量或传 `--config`，否则 Loco 只从 `{env}.yaml` 读调度段，找不到就报 `Scheduler(Empty)` 退出。调度器用运行角色的连接串，与 HTTP 副本同一份配置。

调度进程不开 HTTP 端口，因此要关掉镜像的 `HEALTHCHECK`（容器编排里设 `healthcheck: disable: true`）。镜像的探针探的是 `/_readiness`，继承下来会让调度器恒报 unhealthy，而它实际上在正常工作。判活看进程是否存活和作业日志里的 `task_started` / `task_completed`。

### 镜像来源与标签

打 tag 触发 [release 工作流](../../.github/workflows/release.yaml) 构建并推送 `ghcr.io/awsl1414/miniapp-hub`：

| 触发 tag | 推送的镜像标签 | 版本校验 |
| --- | --- | --- |
| `dev` | `dev` | 无，跟进开发线 |
| `v<版本>` | `<版本>`、`main`、`latest` | tag 去掉 `v` 后必须等于 `Cargo.toml` 的 `version`，不一致直接失败 |

版本号唯一真相源是 `Cargo.toml`；tag 只作触发与校验。`main` 和 `latest` 始终指向最近一次通过的版本 tag。部署固定使用精确版本号标签，不要用 `latest` 或 `dev`，否则无法从运行中的容器反查代码版本。

仓库的 [Compose](../../compose.yaml) 仅供本机开发。其 `app` 只读挂载 `config/development.yaml`，用 `LOCO_ENV=development` 选模板，以开发账号连 `postgres:5432` 并在首次启动执行缺失迁移。`APP_PORT` 只改宿主映射，不改容器端口。不要将这个启动方式或开发账号用于部署。

### 容器部署与可信代理

启用 [候选与公网出口自查](precision-speed.md#自查本次连接的公网出口)时，`candidates.trusted_proxies` 要填 **Hub 进程看到的直接对端地址**，不是入口的域名，也不是上游代理自己的内网地址。容器部署下这一步容易配错，因为同一份反代链路在不同网络模式下给出不同对端：

| 网络模式 | Hub 看到的对端 |
| --- | --- |
| 桥接网络 + `-p 5150:5150` | 容器网桥地址，随网桥重建变化，无法稳定写进配置 |
| `network_mode: host` | 上游代理的真实地址（例如它的 Tailscale 地址） |
| 与应用同宿主、直连回环 | `127.0.0.1` |

需要 `ingress: proxy` 时用 `network_mode: host`：只有这时 `trusted_proxies` 能写成一个不随部署变动、又确实等于对端的地址。桥接网络下若非要写死网桥地址，每次重建都要重配，且地址错了表现为**公网出口自查恒 503 而其余接口正常**——很难从症状反推。

填错时 Hub 不报配置错误，只在请求期返回 `503`。判定方法：从入口打一次 `public-egress`，返回 `200` 且 `ipAddress` 是客户端真实公网地址才算对；返回 `503` 说明对端不在列表里。`127.0.0.1` 与上游代理地址按需同时列出，覆盖本机直连和经代理两种来源。

从本机或容器内能访问监听端口的位置验证（替换端口），再从入口验 HTTPS、允许的探针及已授权的功能。镜像健康检查用内部 `/_readiness`。

```sh
curl --noproxy '*' -fsSi http://127.0.0.1:5150/_health
curl --noproxy '*' -fsSi http://127.0.0.1:5150/_readiness
```

迁移作业成功、运行角色授权核对完成，且两个探针返回 `200 OK` / `{"ok":true}` 后，再按应用验收结果切流量。`/_readiness` 能验证依赖连通性，不能证明 schema 已迁移或业务权限正确。平台配置、秘密、监听或 Redis 变更须重建对应进程（容器环境变更要重建容器）；不能假设重载生效。停机先摘流、等在途结束，由管理器有序停止服务；维护任务单独停止调度。配置故障按[速查](local.md#故障速查)恢复，核对目标环境再放量。

## 公网自查的入口前提

包含该能力的[候选](precision-speed.md#自查本次连接的公网出口)没有独立启用开关，只要部署能确认可信来源就按限额提供。因此要实际入口先核实可信直邻、所有代理跳的来源覆盖及旁路不可达。确认代理、主机日志、APM 和采集器对该路由不记录连接原地址、原始 URI/报头或响应值，不缓存、不重验证。若任何链路无法落实，用 `ingress: unknown` 并清空代理列表保持 `503`；本机合成代理和应用日志检查不替代实际入口证据。小程序合法域名、用途告知和真实匿名传输另行验收。

## 备份与回退

升级前记录版本、配置引用、目录版本和恢复点；由数据库负责人为目标库制作并验证备份，如 [PostgreSQL pg_dump/pg_restore](https://www.postgresql.org/docs/current/backup-dump.html)。不要把密码放在备份命令、日志或归档里。启用私有文件时安排一致的 PostgreSQL 与私有盘恢复点，参见[盘库升级与签收](../private-file-lifecycle-verification.md#升级与签收)。只回滚镜像不会逆转迁移或重新批准节点；先确认旧版兼容当前库，必要时隔离恢复演练、验探针及已登记应用和授权数据，再按批准流程切回。不要使用 `db reset` 或删除卷作回退。


# 部署、探针与恢复

[返回使用指南](README.md) · [配置速查](configuration.md)

## 准备预发布或生产

用独立的 PostgreSQL、应用标识、秘密、入口域名和存储。预发布也可选 `production` 模板，在自己的目录和进程环境里注入预发布值；仓库没有 `staging.yaml`。不要把开发 Compose 直接暴露到公网。

1. 确认镜像或主机二进制版本、独立数据库及连通性。凭据通过部署系统注入 `DATABASE_URL`，`HOST` 填外部 HTTPS 基址，例如 `https://hub.example.invalid`（替换为自己的合法域名）；按需注入 `PORT`、`BINDING`、日志和功能秘密。对外 TLS、转发、超时、限体、脱敏日志由入口负责；限制未授权直接访问后端。
2. 以 [production.yaml](../../config/production.yaml) 为基础，把部署配置放在所选目录，可加同目录 `production.local.yaml`。主机从发布目录执行，或设绝对 `LOCO_CONFIG_FOLDER`；容器默认 `/app/config`，要加配置可挂载完整目录或单个覆盖文件（只读）。挂完整目录需同时提供基础模板以及实际使用的调度文件。容器运行账号是 UID/GID `65532:65532`，只给它必要的配置读取和私有盘访问权限。
3. 首次可保持应用清单为空。启用前逐项验应用归属、所需微信资格及额度、网关、真实凭据和经授权的端到端调用。私有文件需先验独占持久盘和盘库恢复；目录候选、回调、Redis、告警各有自己的[启用边界](status.md)，启动和探针不会替你签收。

## 迁移、启动与验收

生产模板 `DB_AUTO_MIGRATE` 缺省为 `true`。正式部署推荐由一个有迁移权限的发布作业在备份之后先跑迁移，HTTP 服务进程设置 `DB_AUTO_MIGRATE=false`，不要让多副本同时迁移。以下是使用已注入秘密和正确配置目录的主机发布终端示例（替换安装路径）；迁移成功后才启动应用：

```sh
export LOCO_CONFIG_FOLDER=/opt/miniapp/config
export DB_AUTO_MIGRATE=false
/opt/miniapp/bin/miniapp-hub --environment production db migrate &&
  /opt/miniapp/bin/miniapp-hub --environment production start
```

实际服务由部署管理器启动、停止、收集退出状态和日志；可按其规范在迁移和服务使用不同数据库凭据。容器用同一镜像和配置运行一次 `--environment production db migrate` 作业（Dockerfile 的 ENTRYPOINT 已是 `miniapp-hub`）；服务用默认 `start`，由 `LOCO_ENV=production` 选模板。容器中的数据库主机是部署网络地址，不是主机回环。若改内部 `PORT`，同时改容器映射/服务端口和探针，Compose 开发的 `APP_PORT` 并不代替它。

从本机或容器内能访问监听端口的位置验证（替换端口），再从入口验 HTTPS、允许的探针及已授权的功能。镜像健康检查用内部 `/_readiness`。

```sh
curl --noproxy '*' -fsSi http://127.0.0.1:5150/_health
curl --noproxy '*' -fsSi http://127.0.0.1:5150/_readiness
```

两个 `200 OK` / `{"ok":true}` 后再切流量。平台配置、秘密、监听或 Redis 变更须重建对应进程（容器环境变更要重建容器）；不能假设重载生效。停机先摘流、等在途结束，由管理器有序停止服务；维护任务单独停止调度。配置故障按[速查](local.md#故障速查)恢复，核对目标环境再放量。

## 公网自查的额外启用条件

包含该能力的[候选](precision-speed.md#自查本次连接的公网出口)默认关闭公网自查。只有在实际入口核实可信直邻、所有代理跳的来源覆盖及旁路不可达后才可启用。确认代理、主机日志、APM 和采集器对该路由不记录连接原地址、原始 URI/报头或响应值，不缓存、不重验证。若任何链路无法落实，保留关闭；本机合成代理和应用日志检查不替代实际入口证据。小程序合法域名、用途告知和真实匿名传输另行验收。

## 备份与回退

升级前记录版本、配置引用、目录版本和恢复点；由数据库负责人为目标库制作并验证备份，如 [PostgreSQL pg_dump/pg_restore](https://www.postgresql.org/docs/current/backup-dump.html)。不要把密码放在备份命令、日志或归档里。启用私有文件时安排一致的 PostgreSQL 与私有盘恢复点，参见[盘库升级与签收](../private-file-lifecycle-verification.md#升级与签收)。只回滚镜像不会逆转迁移或重新批准节点；先确认旧版兼容当前库，必要时隔离恢复演练、验探针及已登记应用和授权数据，再按批准流程切回。不要使用 `db reset` 或删除卷作回退。

本轮未实跑预发布、生产镜像、真实微信、外部通知或多副本，不应将本机探针结果用作部署签收。

# 三渠道服务端告警

[返回使用指南](README.md)

## 什么时候会发送

给运行[会话清理](applications.md#清理到期或已撤销的会话)的值守人员。默认关闭，HTTP 服务不用开启。任务已经进入清理、SQL 返回错误时，才向 `ops-maintenance` 发送「会话清理未确认」。正常完成（含零条）、参数错误、启动失败和任务尚未连上 PostgreSQL 不发送；独立监控进程退出、数据库和任务心跳。告警后任务仍按原清理结果退出，不能证明 SQL 没提交。没有客户端入口，也不能借用它发其他业务消息。

## 最短接入路径

1. 准备作业专用配置目录（完整 `production.yaml` 加 `production.local.yaml`），将 `LOCO_CONFIG_FOLDER` 指到它；为受管作业注入对应数据库与模板必填项。日常 HTTP 及手工清理继续使用关闭通知的配置。以下合并到作业的覆盖文件，只保留获准使用的渠道，不用 `null` 表示禁用。

   ```yaml
   settings:
     platform:
       notifications:
         enabled: true
         environment_label: production
         smoke_enabled: false
         routes:
           ops-maintenance:
             smtp:
               host_env: MINIAPP_NOTIFY_OPS_SMTP_HOST
               port: 465
               tls: implicit
               user_env: MINIAPP_NOTIFY_OPS_SMTP_USER
               password_env: MINIAPP_NOTIFY_OPS_SMTP_PASSWORD
               from_env: MINIAPP_NOTIFY_OPS_SMTP_FROM
               to_env: MINIAPP_NOTIFY_OPS_SMTP_TO
             telegram:
               bot_token_env: MINIAPP_NOTIFY_OPS_TELEGRAM_BOT_TOKEN
               chat_id_env: MINIAPP_NOTIFY_OPS_TELEGRAM_CHAT_ID
             bark:
               origin_env: MINIAPP_NOTIFY_OPS_BARK_ORIGIN
               device_key_env: MINIAPP_NOTIFY_OPS_BARK_DEVICE_KEY
   ```

   `environment_label` 换成不敏感的部署短标签（1–32 字节，以小写字母开始，仅小写字母、数字、下划线和连字符）。填入部署秘密管理器，只给作业进程：SMTP 用获准中继和单一裸 From / To 地址（465 隐式 TLS 如上，或按中继用强制 `starttls`）；Telegram 用 Bot token 与带符号十进制 chat ID；Bark 用受信 HTTPS origin（不带路径和查询）及独立设备 key。不要在 YAML、命令行或日志放值。不配置顶层 `mailer`。
2. 在这个进程环境运行本地自检：

   ```sh
   miniapp-hub --environment production task notifications_check
   ```

   命令不接参数；需要配置可加载和 PostgreSQL 可连接。不解析通知目标 DNS，不连接通知服务。全关输出 `disabled`；已选路由按渠道列 `ready`、`invalid` 或 `disabled`；`invalid` 非零退出。`ready` 仅表示本地配置可用。只想检查默认行为，可从仓库根目录用[主机环境](configuration.md#本机配对示例)运行 `cargo loco --environment development task notifications_check`，预期输出 `disabled`。
3. 用单实例不重叠调度，不能让每个 HTTP 副本自行跑。采用受管的 systemd timer + oneshot（15 分钟，`Persistent=false`，`TimeoutStartSec=60s`，不自动重试），或在受管环境使用以下 POSIX 单机示例。路径换成已安装的二进制和作业账号独占可写的锁目录：

   ```sh
   python3 scripts/schedule_session_purge.py /opt/miniapp/bin/miniapp-hub /run/miniapp/session-purge.lock
   ```

   监管者须能停止进程组；不删除、轮转锁文件，不用不同路径绕过锁，不拿本地锁实现跨机互斥。重启不补跑错过周期，不人工重复调用生产作业自检。

## 合成验证与独立样例

`notifications_smoke` 不接参数，默认安静成功、不发告警。只有已准备获准的独立回环传输夹具时，才在其专用配置设 `smoke_enabled: true`，在 `routes` 下新增与 `ops-maintenance` 平级的 `smoke-sink`：渠道字段同上，改用独立 `MINIAPP_NOTIFY_SMOKE_*` 引用和独立合成接收方。不要对上线配置执行。由获准的夹具在已配置 PostgreSQL 的作业环境执行 `miniapp-hub --environment production task notifications_smoke`。仅发固定样例，各启用渠道全获上游接受才成功，之后关闭样例开关。没有回环夹具时停在 `notifications_check`，不要制造真实清理错误来试投。Linux/systemd 实机、真实服务授权、证书与送达需另验。

## 目录发现通知候选

未合入、默认关闭，不能用于现行生产。仅在已迁移且获准的目录作业配置中，在 `settings.platform.notifications` 保留总门 `enabled`，另配置 `catalog_discovery_enabled` 和 `routes.ops-catalog-discovery`。渠道字段同上，用独立引用和实际隔离的接收端，不能借用维护或试投目标。两门开启但缺专路时，`task notifications_check` 非零退出并打印 `ops-catalog-discovery missing-route invalid`；目录任务仍可同步，不认领或读通知秘密。

停用时先关目录独立门，等在途作业结束，再撤专用凭据；不影响旧维护通知或目录读取。获准恢复时重新自检，不重发已认领批次。从告警或脱敏记录取得批次 ID，在获准环境[按单批次只读核对](precision-speed.md#按批次核对发现清单)。历史无证据、认领时的 `unknown/skipped`、结果已记录但仍 `unknown` 各有不同含义；未知不能据此重发，`accepted` 不代表送达。没有 HTTP 查询入口。

## 排查、停用与恢复

| 观察 | 处理 |
| --- | --- |
| 一路 `not_sent` 或明确拒绝 | 查该路秘密引用、收件人、连接和授权；其他渠道独立判断，不重跑整批。 |
| `rate_limited` 或 `unknown` | 未获确认不等于未送达，不补发。持续限速时停单路或延长周期。 |
| `accepted` | 只表示上游接受，不证明入箱、群内可见或设备显示。 |
| 清理失败但没告警 | 核是否已进入清理、配置目录及任务退出；启动、数据库故障靠独立监控。 |

只留脱敏状态和退出码。自托管 Bark 须校验代理和服务不记录正文，不假设官方服务的日志策略。撤单路时移除该渠道块；全停时关 `enabled` 或停通知作业。等在途结束再撤凭据，清理可继续使用关闭通知的受管配置。恢复先重跑自检和获准的合成检查，再恢复单实例调度，不回退业务数据、不补发。

[完整技术参考：渠道、出站与调度约束](../server-notifications.md) · [告警规格](../../openspec/specs/server-notifications/spec.md)

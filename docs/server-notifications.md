# 服务端维护通知

默认关闭，不需要配置通知变量。该功能不接收用户请求，不读取小程序资料，不依赖 Redis、通知队列或常驻 worker。真实收件端启用须另行授权。

## 触发和自检

- 正常入口是现有 Loco 任务 `task purge_miniapp_sessions`。只有已进入任务且清理 SQL 返回错误时，才向 `ops-maintenance` 发送「会话清理未确认」。成功（包括 0 条）、参数错误、启动或 PG 连接失败均不发。任务仍以原清理错误失败，不保证 SQL 没有提交。
- `task notifications_check` 不连接任何通知目标；报告选中路由各渠道的 `ready`、`invalid` 或 `disabled`。有无效渠道时失败；`ready` 不表示供应商授权或接受。
- `task notifications_smoke` 只发固定样例，需要独立 `smoke_enabled: true` 和 `smoke-sink`；门关闭时安静成功，不向维护目标回落。启用渠道全部接受时成功，其他结果失败。
- 三个任务不接收参数。两项自检都需要正常的 Loco 启动与 PG 连接，不能替代外部心跳、任务失败和 PG 可达性监控。

## 配置

将以下片段合并到**受管作业专用**的环境配置；保留原有不相关设置。示例只包含环境变量名。通过部署密钥系统注入值，不把值放在 YAML、argv 或 Tera 模板。默认配置和 HTTP 服务不需要开启此功能。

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

只声明需要的渠道，不要以 `null` 关闭。部署标签限 1–32 字节，以小写字母开始，后续可含小写字母、数字、下划线和连字符；只用非敏感短标签。样例如获准，声明平级 `smoke-sink`，配置独立 `MINIAPP_NOTIFY_SMOKE_*` 引用和物理目标。别名及重复定义受校验，密钥管理方须确认不同引用没有指向同一收件人或设备。不同部署不共用目标或凭据。

- **SMTP**：配置获准中继和单一 ASCII 裸 From / To 地址。支持隐式 TLS 或强制 `tls: starttls`，不降级；使用锁定 Loco / lettre 默认信任根。不配置 Loco 顶级 `mailer:`。内部 CA 中继需另行证明支持的信任路径，不能忽略证书错误。
- **Telegram**：固定 Bot API HTTPS，单个签名十进制 chat ID，不接受用户名或响应建议的迁移目标。依部署出口策略允许固定官方主机。
- **Bark**：可配置官方 `https://api.day.app` 或受信自托管 HTTPS origin，标准端口、无路径/查询/用户信息/IP 字面量。key 只在 POST JSON；官方服务仍会收到设备 key 和最小告警文案，本项目没有验证其日志。自托管时核验实际 Bark 构建和代理是否禁用或脱敏正文、完整 URL 及供应商原始错误（上游默认可能记录正文），先用合成哨兵验证。自管代理、APM 和项目日志不能收集这些数据。对 SMTP/Bark 以受管 DNS 和出站 ACL 限制目标，语法校验不是网络访问控制。

## 部署、诊断和回退

只部署一个受管调度器，不在各 HTTP 副本运行。使用受平台监管的 systemd timer + oneshot（15 分钟周期、`Persistent=false`、`TimeoutStartSec=60s`、`Restart=no`、同一 unit 不重叠；须按实际部署验收），或使用本机单实例示例：

```sh
python3 scripts/schedule_session_purge.py /opt/miniapp/bin/miniapp-hub /run/miniapp/session-purge.lock
```

将配置目录和秘密只注入这份作业环境，锁父目录由受管账号独占且可写。锁文件跨运行保留，不能删除、轮转或在各副本使用不同路径。示例依赖 POSIX 本地文件锁；不能作为跨主机互斥。监管者须停止整个进程组；重启后等待一个完整周期，不补跑。不要用 `start --all` 代替单飞，也不要在启用的同一作业环境人工重复运行。

同一执行每渠道一次、没有重试或补发，整批至多 6 秒（HTTP 连接 1 秒，总计 4 秒；SMTP 5 秒）。`accepted` 只表示上游接受；`permanent_failure` / `temporary_rejected` 为明确拒绝；`not_sent` 表示未开始提交；`rate_limited` 仅报告等待提示区间，不按提示睡眠或保证跨周期冷却；`unknown` 表示无法确认，不能据此重送。长时间限速时停用该渠道或放宽部署周期。崩溃可丢当次告警，依靠外部监控补足。

回退时停用调度或关 `enabled`；单路撤下对应块即可。等待有界在途任务结束，再撤销凭据。普通清理不受影响，不回退业务数据、不重放告警。仅查看脱敏状态和退出码，不导出配置和底层请求日志。

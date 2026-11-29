# 三渠道服务端告警

[返回功能索引](README.md)

## 什么时候会发送

告警默认关闭。启用后，只有已进入 [会话清理任务](../../src/tasks/purge_miniapp_sessions.rs) 且清理 SQL 返回错误，才向固定的 `ops-maintenance` 路由发「会话清理未确认」。清理成功（包括零条）、参数错误、启动失败或未连上 PostgreSQL 都不发送。任务仍按原清理结果退出；告警不能证明 SQL 没有提交。保留独立的任务退出、心跳和数据库监控。

这是受管 Loco 任务，不是客户端 API。没有自由文案、用户订阅、客服地址、队列或 Redis 依赖；HTTP 服务不必开启通知。其他业务不要借用清理入口发送自己的事件。

## 最短接入路径

1. 给受管作业准备专用 Loco 配置和数据库连接，日常 HTTP 服务及手工清理继续用关闭通知的配置。按[运维配置参考](../server-notifications.md#配置)填写 `settings.platform.notifications`，选择 `enabled: true`、非敏感环境标签和 `ops-maintenance` 内实际需要的渠道；省略未启用的渠道，不填 `null`。SMTP 用获准中继和单一收件地址，Telegram 用 Bot 与数值 chat ID，Bark 用获准的官方或自托管 HTTPS origin 与独立设备 key。
2. 通过部署密钥系统向作业注入配置引用的环境变量；不要把秘密写进 YAML、命令行或日志。样例保持关闭，直到有独立合成夹具和目标。先运行下列检查：它不对通知目标解析 DNS 或连接，仍须先完成 Loco 启动与 PostgreSQL 连接。`ready` 仅表示本地配置可用，`invalid` 失败退出，`disabled` 不读未选中的通知秘密。
3. 部署前按[部署、诊断和回退](../server-notifications.md#部署诊断和回退)选择单实例、非重叠调度；提供固定 15 分钟周期、60 秒作业期限且不补跑的部署示例。不要让各 HTTP 副本启动同一任务，也不要把手工重复运行当作告警自检。

```sh
cargo loco task notifications_check
```

从仓库根目录运行，确认选中的配置和数据库均为本轮环境。已部署二进制也可用同样的 `task notifications_check` 子命令。`purge_miniapp_sessions`、`notifications_check` 和 `notifications_smoke` 均不接受参数。[任务说明](../server-notifications.md#触发和自检)

## 合成验证与独立样例

仅使用合成凭据和回环接收端。在不配置任何真实外发端点的开发工作树，运行以下协议和调度测试；CLI 集成测试需先准备 [R0 一次性回环专库](local.md#postgresql-与隔离验证)，由夹具运行可能写入的清理命令，不要指向共享库。

```sh
cargo test --locked --lib notifications
cargo test --locked --lib mailers::operations
python3 -B tests/schedule_session_purge_test.py
cargo test --locked --test notifications_ops
```

如有隔离回环传输夹具，可在专用配置中打开 `smoke_enabled`，声明同级 `smoke-sink` 和独立的合成收件人及秘密引用，再由夹具运行 `cargo loco task notifications_smoke`（或同名二进制子命令）。不要对上线配置执行。关闭样例开关时命令安静退出，不向维护目标回落。启用时只发固定样例，要求各启用渠道均获上游接受才成功；查逐渠道结果，再关闭样例开关。协议测试与真实 CLI 测试的覆盖不同：需要注入回环端点和测试 CA 的正向 TLS 验证不能当作生产证书或实际送达验收。

## 排查、停用与恢复

| 观察 | 处理 |
| --- | --- |
| 一路 `not_sent` 或明确拒绝 | 查该路引用、收件人、连接与授权；另两路结果分别判断，不切换目标或重跑整批。 |
| `rate_limited`、`unknown` | 查看脱敏分类。限速提示不保证跨周期冷却，可停用该路或延长周期；未获确认不能推断未送达，不补发。 |
| `accepted` | 只表示上游接受，不证明邮件入箱、Telegram 可见或设备显示。 |
| 无告警但清理失败 | 先核对命令是否真正进入清理、配置是否选中和日志级别；由独立监控覆盖启动、数据库和进程故障。 |

只留脱敏状态和退出码。不要导出完整配置、原始请求响应、地址、口令或设备 key；自托管 Bark 须校验服务端及代理不采集正文，不能假设官方 Bark 的日志策略已核实。停用时撤下单路配置，或停止通知作业/关闭 `enabled`；等待有界在途执行结束再撤销凭据。需要继续清理时使用禁用通知的受管配置，不回退数据。恢复前修正配置并重跑检查，按获准的合成路径复验，再恢复单实例调度，不补跑错过的周期。

接线已通过隔离验收。Linux/systemd 实机调度、真实服务授权与端到端送达尚未验收；未经批准保持生产关闭，不发送真实通知。

[完整运维说明](../server-notifications.md) · [主规格](../../openspec/specs/server-notifications/spec.md) · [归档验收场景](../../openspec/changes/archive/2026-11-30-add-server-notifications/specs/server-notifications/spec.md)

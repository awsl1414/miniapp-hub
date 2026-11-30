# 服务端维护通知技术参考

配置、命令、自检和回退见[三渠道告警使用指南](wiki/notifications.md)。本页只记录通道、出站和调度的技术约束。契约见[告警主规格](../openspec/specs/server-notifications/spec.md)。

## 渠道和出站

- **SMTP**：单一 ASCII 裸 From / To 地址，使用获准中继。支持隐式 TLS 和强制 STARTTLS，不降级；使用 Rust 邮件客户端的信任根。内部 CA 中继需单独证明信任链，不跳过证书校验。该功能不使用 Loco 顶级 `mailer`。
- **Telegram**：只向固定 Bot API HTTPS 主机发送，使用签名十进制 chat ID，不接受用户名或响应建议的迁移目标。出站策略只允许获准的官方主机。
- **Bark**：支持官方或受信自托管 HTTPS origin，仅标准端口，无路径、查询、用户信息或 IP 字面量。设备 key 仅放 POST JSON；官方服务会接收设备 key 和告警文案，不假定对方日志策略。自托管须用合成样例确认代理和服务不记录正文、完整 URL 或原始供应商错误。
- SMTP 和 Bark 仍须由部署方用受管 DNS 和出站 ACL 约束。配置校验不能替代网络访问控制。不同部署不复用目标或秘密；`smoke-sink` 和 `ops-maintenance` 需要独立引用与物理目标，不同变量名不能证明目标隔离。

## 目录发现事件候选

该事件尚未合入或启用，不改变会话清理或独立试投。候选用总门 `enabled` 和 `catalog_discovery_enabled`，只走 `routes.ops-catalog-discovery`。缺专路不读秘密、不认领、不回落。固定消息只含来源、批次、总数、正文预算内的规范域名端口和省略数。目录确认持久认领后才由平台派发；平台不写目录库，拒绝、限速、未发送或未知均不补发。查阅权限、停止和恢复见[通知候选用法](wiki/notifications.md#目录发现通知候选)和[只读审计参考](miniapps/precision-speed/catalog.md#目录发现与审计候选)。

## 任务语义和预算

实际告警仅由已进入 `purge_miniapp_sessions` 的清理 SQL 错误触发。原任务错误仍返回；不知道是否已提交时不推断回滚。通知不经 Redis、队列或常驻 worker。

同一执行每渠道最多一次，无重试或补发；渠道独立运行，整批至多 6 秒（HTTP 连接 1 秒、总计 4 秒；SMTP 5 秒）。明确拒绝区分 `permanent_failure` / `temporary_rejected`，`not_sent` 表示未开始提交。`rate_limited` 只报告等待提示，不按提示睡眠或保证跨周期冷却；`unknown` 不得重发。进程崩溃可能丢当次告警，须独立监控任务退出、数据库与调度心跳。

调度只允许运行一个受管实例，不能用 HTTP 副本的 `start --all` 代替。POSIX 示例只用本机文件锁；外部监管须能停止整个进程组，无并发、自动重试或重启补跑。实际 Linux/systemd、真实授权和到达结果仍要在部署环境验收。

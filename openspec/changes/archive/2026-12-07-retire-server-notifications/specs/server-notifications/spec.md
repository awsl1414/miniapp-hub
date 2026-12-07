# Spec Delta

## Purpose

退役平台运维通知能力：不再提供受信通知配置、会话清理告警派发、配置检查与样例投递任务。

## REMOVED Requirements

### Requirement: 受信配置和固定平台事件

**Reason**: 四份部署 YAML 都没有 `settings.platform.notifications` 段，该配置恒为默认值，`route()` 恒返回 `None`；没有任何部署或计划会启用它，仓库里也不存在消费其秘密引用的进程。

**Migration**: 删除该配置段后，写入 `settings.platform.notifications` 会被配置预检拒绝。需要外部告警时由部署侧监控任务退出码与进程日志，不再经 Hub 派发。

### Requirement: 真实会话清理与独立派发

**Reason**: 该派发依赖上面的配置段，因此从未执行过。`purge_miniapp_sessions` 的真实职责是删除已撤销或到期会话，告警只是附加效果。

**Migration**: `purge_miniapp_sessions` 保留清理语义，SQL 失败以任务退出码表达，由调度器与主机监控发现；不再产生「会话清理未确认」事件。

### Requirement: 独立运维检查与样例

**Reason**: `notifications_check` 与 `notifications_smoke` 只检查同一份恒为空的配置；配置删除后它们没有可检查的对象。

**Migration**: 两个任务从任务清单和 `App::register_tasks` 注销，调用会得到未知任务错误；部署清单与运行手册中的任务名同步移除。

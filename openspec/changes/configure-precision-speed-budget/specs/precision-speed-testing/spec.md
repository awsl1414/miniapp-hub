# Spec Delta

## ADDED Requirements

### Requirement: 测速预算由配置决定并原样下发

候选下发的 `budget` MUST 来自 `settings.products.precision_speed.budget`，MUST NOT 由代码常量决定。配置 MUST 只接受 `download_max_ms`、`upload_max_ms`、`download_max_bytes`、`upload_max_bytes` 四个键，缺省值 MUST 为 10000、10000、1073741824（1 GiB）、104857600（100 MiB）。`totalMaxBytes` MUST 等于 `download_max_bytes + upload_max_bytes`（缺省 1178599424），MUST NOT 作为独立配置键。`selectionMaxMs`（缺省 1200，上限 2000）与 `selectionMaxRequests`（固定 1）MUST NOT 随该配置变化。桥接 MUST 把配置值原样写进端点事实的 `payload_limits`，读侧 MUST NOT 再按产品上限裁剪。

#### Scenario: 未配置预算

- **WHEN** 部署未写 `settings.products.precision_speed.budget`
- **THEN** 候选的 `budget` 为 `downloadMaxMs=10000`、`uploadMaxMs=10000`、`downloadMaxBytes=1073741824`、`uploadMaxBytes=104857600`、`totalMaxBytes=1178599424`

#### Scenario: 配置覆盖预算

- **WHEN** 部署把 `budget.upload_max_bytes` 设为 52428800（50 MiB）
- **THEN** 端点事实与候选的 `uploadMaxBytes` 为 52428800，`totalMaxBytes` 为 `download_max_bytes + 52428800`，读侧不再裁剪成其他值

#### Scenario: 越界配置拒启

- **WHEN** 任一方向上限为 0，或 `download_max_ms`／`upload_max_ms` 超过 10000，或 `download_max_bytes` 超过 1073741824，或 `upload_max_bytes` 超过 104857600，或写了 `total_max_bytes` 这类未知键
- **THEN** 启动预检失败并报告预算越界，服务不启动，MUST NOT 静默收窄后继续

### Requirement: 每个方向的测速以「时长或流量先到」结束并产出读数

客户端可观察的结束语义 MUST 按方向独立判定：该方向测满 `*MaxMs` 或收／发到该方向 `*MaxBytes`，任一先满足即停止。两种结束 MUST 都产出该方向的有效读数（实际字节数与耗时）；因达到字节上限结束的 MUST 标记为 `limited`，因时间到结束的 MUST NOT 标记 `limited`，也 MUST NOT 计为超时。只有该方向一个有效字节都没拿到时才 MUST 判为失败。

#### Scenario: 下行时间先到

- **WHEN** 下行在 `downloadMaxMs`（缺省 10 秒）内未读到 `downloadMaxBytes`（缺省 1 GiB）
- **THEN** 停止下行，用这 10 秒内实际读到的字节与耗时产出读数，不标 `limited`，不算超时

#### Scenario: 下行流量先到

- **WHEN** 下行在 10 秒内读满 `downloadMaxBytes`
- **THEN** 立即停止下行，产出读数并标记 `limited`

#### Scenario: 上行时间先到

- **WHEN** 上行在 `uploadMaxMs`（缺省 10 秒）内未发满 `uploadMaxBytes`（缺省 100 MiB）
- **THEN** 停止上行，用这 10 秒内实际发出的字节与耗时产出读数，不标 `limited`，不算超时

#### Scenario: 上行流量先到

- **WHEN** 上行在 10 秒内发满 `uploadMaxBytes`
- **THEN** 立即停止上行，产出读数并标记 `limited`

#### Scenario: 一个字节都没拿到

- **WHEN** 某方向在额度内没有拿到任何有效字节
- **THEN** 该方向判为失败，不产出读数

### Requirement: 健康测量不按客户端预算传输

健康测量作业 MUST 使用固定的每方向 64 KiB 验证载荷（且不超过该方向上限与剩余总量），MUST NOT 把下发给客户端的 `downloadMaxBytes`／`uploadMaxBytes` 当成每轮探测的传输量。健康作业只验证双向协议可用并写计量状态，不采集速度读数。

#### Scenario: 缺省预算下的健康探测

- **WHEN** 候选预算为缺省的 1 GiB／100 MiB，健康作业测量一个节点
- **THEN** 下载与上传各只传输 64 KiB，计量记录写入的 `budget` 仍等于端点事实的 `payload_limits`

#### Scenario: 改预算后旧证据失配

- **WHEN** 预算配置改变而健康与计量证据仍是旧预算下产生的
- **THEN** 读侧因 `capacity.budget != endpoint_facts.payload_limits` 不放行该节点，候选返回 `503`，直到健康作业写入新证据

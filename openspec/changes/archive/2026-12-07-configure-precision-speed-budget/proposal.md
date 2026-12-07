# Proposal

## Why

候选下发的测速预算（`download_max_ms`／`upload_max_ms` 各 6000ms，字节各 65536、总量 131072）是写死在 `catalog/bridge.rs` 的常量，读侧再用 6000ms 与 12,681,216 字节二次裁剪。按用户裁定（2026-12-03）「上行、下行各测速 10 秒，或者下行流量超过 1G、上行流量超过 100M 就结束测速」，现行预算在 30 MB/s 以上的链路上连一秒都跑不满，客户端测不出实际速度；同一件事还由「常量 + 读侧裁剪」两处表达。

## What Changes

- 预算改为配置：`settings.products.precision_speed.budget`，与 `catalog`、`health`、`results` 同级，四个方向键 `download_max_ms`、`upload_max_ms`、`download_max_bytes`、`upload_max_bytes`，缺省即「每方向 10 秒或流量上限，先到先停」（10000 / 10000 / 1 GiB / 100 MiB）。总量 `totalMaxBytes` 由两个方向相加（默认 1,178,599,424），不作为配置键，避免和方向上限形成两套边界。
- **BREAKING**：删除运行期二次裁剪（`Budget::limited_by_product`）。越界值在启动预检拒启，读侧原样下发端点事实里的预算。
- 桥接把配置原样写进每个节点的端点事实；`#[schema(maximum = …)]` 与配置上界保持同一组值，并有测试钉住。
- 健康测量作业不再把客户端预算当成每轮探测传输量：每方向固定 64 KiB 验证载荷，仍受预算与总量约束。
- 同步 `docs/wiki/precision-speed.md`、`docs/api/README.md`、`config/configuration-reference.yaml`、`config/development.yaml`、`config/production.yaml` 与相关验收记录。

## Capabilities

### Modified Capabilities

- precision-speed-testing：候选预算的取值来源、上界与两个正常结束条件（时间先到／流量先到）。

## Impact

影响候选响应里的 `budget` 数值、`docs/api/openapi.json` 的 `Budget` 上界、桥接写入的端点事实、配置预检、健康探测载荷，以及小程序仓按 `budget` 执行的测速循环。`selectionMaxMs`、`selectionMaxRequests`、选举排序、健康证据 TTL 与「失败关闭」语义不变；不保留旧值分支，也不按开关选实现。

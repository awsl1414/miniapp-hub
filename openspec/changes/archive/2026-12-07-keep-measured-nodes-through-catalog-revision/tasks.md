# Tasks

## 1. 读侧归属判据

- [x] 1.1 `publication_gate::MeasurementBinding` 增加 `same_target`（应用、节点、端点代次、端点指纹、适配器），并把 `snapshot_version` / `catalog_revision` / `domain_revision` 标注为只追溯。
- [x] 1.2 `Health::valid_for` 改用 `same_target`；截止、轮次、双向证据与 `Dead` 过滤不变。
- [x] 1.3 `publication_snapshot::assemble` 的计量归属判定改用 `same_target`；`budget` 一致性判定不变。
- [x] 1.4 `health::evidence_state` 按 `same_target` 逐成员统计健康与计量，不再按修订号过滤。

## 2. 回归验证

- [x] 2.1 `publication_gate_tests`：拆开原 `n05`，端点代次/地址/应用变化仍被拒；只改三个代次戳时仍可下发。
- [x] 2.2 `chain_tests`：新增「目录换版（新增未测成员）+ 桥接补写同端点事实」用例，断言端点没变的成员仍进候选、没测过的新成员不进候选；该用例在修复前失败。
- [x] 2.3 `cargo test --lib -- --test-threads=1`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check`。

## 3. 文档与配置口径

- [x] 3.1 `config/scheduler.yaml` 顶部说明改为「归属是测量目标」并记录实测失败形状。
- [x] 3.2 `docs/wiki/precision-speed.md`：修订号小节补充换版空窗的实测证据与新的归属判据；503 分因小节说明 `health` / `metering` 按测量目标计数。
- [x] 3.3 代码注释（`publication_facts::RecordedBatch::revision`、`HealthRecord`）同步改口径。

## 4. 实机观察

- [x] 4.1 用本工作树构建的调度进程连续观察 ≥ 2 个完整周期（≥ 60 分钟），每 15 秒采样 `/health` 与候选接口，记录状态码序列。
- [x] 4.2 核对 `precision_speed_candidates_unavailable` 是否出现，以及 `evidence_chain_gap` 的计数口径。

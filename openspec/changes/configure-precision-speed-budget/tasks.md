# Tasks

## 1. 预算改为配置

- [x] 1.1 `startup.rs` 新增 `BudgetSettings`（四个方向键、`deny_unknown_fields`、serde 缺省），`Startup.budget` 承载校验后的 `Budget`；越界值与未知键在预检拒启。
- [x] 1.2 删除 `bridge.rs` 的 `DEFAULT_BUDGET`，`publish_catalog` 接收预算并原样写进端点事实。
- [x] 1.3 删除 `publication_gate.rs` 的 `Budget::limited_by_product()` 与 `WIFI_PAYLOAD_MAX`，读侧直接使用端点事实的预算。
- [x] 1.4 `Budget` 的 `#[schema(maximum = …)]` 改为新上界，并用测试钉住 schema 与契约常量一致。

## 2. 健康测量载荷

- [x] 2.1 `health.rs` 的 `payload_targets` 增加每方向 64 KiB 验证载荷上限，仍受方向上限与总量约束。
- [x] 2.2 `NodePlan` 去掉与 `budget` 重复的 `raw_budget`，计量记录写入实际使用的预算。

## 3. 配置与文档

- [x] 3.1 `config/development.yaml`、`config/production.yaml` 写出 `budget` 四个键，允许 `PS_BUDGET_*` 覆盖。
- [x] 3.2 `config/configuration-reference.yaml` 增加 `budget` 段落（业务含义、默认值、范围、总量派生、选择预算不在此块）。
- [x] 3.3 同步 `docs/wiki/precision-speed.md`、`docs/api/README.md`、`docs/miniapps/precision-speed/catalog.md`、`ws-protocol-research.md`、T8／T14 验收记录。

## 4. 验收

- [x] 4.1 用例覆盖：缺省预算、配置覆盖、越界与未知键拒启、桥接写出的 `payload_limits` 与配置一致、健康探测只传 64 KiB。
- [x] 4.2 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`（本机 PG18 既有失败 `postgres_public_migration_reversible_and_rejects_dirty_rows` 用 `-- --skip` 跳过）。
- [x] 4.3 真实 CLI 起临时端口服务，`curl` 候选接口确认下发的 `budget` 为新值。
- [ ] 4.4 小程序仓同阶段对账：客户端按 `budget` 执行「时长或流量先到」两个结束条件并产出读数与 `limited` 标记。

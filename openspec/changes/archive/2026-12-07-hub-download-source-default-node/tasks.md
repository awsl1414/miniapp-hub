# Tasks

## 1. 默认值与启动警告

- [x] 1.1 `config/development.yaml`、`config/production.yaml` 的 `PS_DOWNLOAD_SOURCE` 默认值由 `tuna` 改为 `node`，注释写明镜像源当前无可用站点、启用前须验证。
- [x] 1.2 `.env.example` 同步默认值为 `node`，注释改为「默认 node；镜像源当前无可用站点，启用前须先验证」。
- [x] 1.3 启用 `tuna` 时在启动日志打 warn：事件名 `precision_speed_mirror_download_source_enabled`，域 `miniapp::precision_speed`，字段 `risk` 写明「公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证」。用 `crate::log_warn!`，不 `println!`，不拒绝启动。
- [x] 1.4 回归用例：节点模式不产生该告警，镜像模式产生稳定事件名与上述风险说明。

## 2. 文档

- [x] 2.1 `docs/wiki/precision-speed.md` 的「下行来源（镜像或节点）」：改为「默认节点；镜像源当前无可用的公共站点，保留能力但默认关闭」，把九个站点的实测结果与封禁原因写成表格留给后来者；失败判断补充「开了 tuna 而客户端拿不到字节是镜像站反爬，改回 node 即恢复」。
- [x] 2.2 `docs/api/README.md` 的候选契约段落改为默认 `node`，并说明镜像默认关闭的原因。
- [x] 2.3 `docs/wiki/status.md` 的下行来源条目补上模板默认值与镜像默认关闭。
- [x] 2.4 `config/configuration-reference.yaml` 的 `download_source` 说明：模板默认 `node`、镜像保留但默认关闭、启动警告的存在与含义。

## 3. OpenSpec

- [x] 3.1 新增本变更，记录「默认改 node + 镜像默认关闭 + 实测封禁原因」。
- [x] 3.2 修正 `openspec/changes/hub-response-level-download-source/design.md` 中「默认为镜像」的表述。
- [x] 3.3 规格增量与 `hub-response-level-download-source` 的同名需求保持一致。

## 4. 验证

- [x] 4.1 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`。
- [x] 4.2 `cargo test --workspace --locked`（隔离测试库；跳过 `postgres_public_migration_reversible_and_rejects_dirty_rows`）。
- [x] 4.3 启动验证：默认配置下候选响应 `download.source` 为 `node`；`PS_DOWNLOAD_SOURCE=tuna` 时启动输出可见那条 warn。
- [x] 4.4 Bruno 合成候选套件：`python3 tests/bruno/run.py candidates` 13/13。`--target live live-candidates` 需要带真实证据链的部署（本工位无合格节点，候选按设计 `503`），其两种来源的正文断言由 `tests/precision_speed_candidate_chain.rs` 覆盖。

# Proposal

## Why

上游目录内容一变，候选就在无证据的窗口里如实返回 `503`，真机跟着失败。

实测（2026-12-06，开发库 `precision_speed_node_health` 与调度日志）：

1. `15:00:00.732` 采集批次观察到与上一代不同的目录内容（指纹 `8bf39ef7…` → `dd438092…`，成员 17 → 15）。
2. `15:00:30.457` 桥接推进 `catalog` generation 147，修订号随之改变，并 `stale_evidence_pruned removed=2` 删掉两个已下架成员的证据行。
3. 健康证据行仍在库里：`completedAtMs` 15:02:13、`expiresAtMs` 16:00:00.732，到期还有 57 分钟——**不是过期**。
4. `15:01:07` 真机请求候选：`missing="health" members=15 endpoint_facts=15 health=0` → `503`。
5. `15:02:24` `precision_speed_health_measure` 重测完成，候选恢复 `200`。

空窗 = `15:00:30` → `15:02:2x`，约 110 秒，每个「目录内容发生变化」的周期都会重现一次。把 `health.ttl_ms` 调大无效：作废与到期无关。

根因在读侧准入把**整代修订号**当成证据归属：`publication_gate::Health::valid_for` 与 `publication_snapshot::assemble` 都要求证据的 `binding` 与读时重建的绑定**逐字段相等**，而该 `binding` 里含 `catalog_revision`、`domain_revision`、`snapshot_version`。目录一换版，`binding` 里的两个修订号就与当前代不同，于是**全部 15 个节点**的健康与计量证据一起失去归属，即使其中 13 个节点的端点一个字都没变。

这个门禁没有独立的风险对应面：读视图在同一次读取里已经按当前代重算每个成员的端点指纹、重读当前代的端点事实（`DatabaseEvidence::read`），并拿当前双栏逐条核对候选的 socket 与上下行主机（`Snapshot::eligible_candidate`）。代次戳不一致只说明「同代的别的成员或别的栏目变了」。

`openspec/changes/stabilize-precision-speed-schedule/design.md` 已经把这个方向列为「方向正确但属读侧准入」的推迟项（该变更只做修订号内容化，不碰 `publication_gate.rs` / `publication_snapshot.rs`）。本次就是那次推迟的读侧收尾。

## What Changes

- 健康与计量证据的准入比较从「整代绑定相等」改为「测量目标相同」：应用、节点、端点代次、端点指纹、适配器。目录/双栏修订号继续记录在证据里作追溯，但不参与准入。
- 端点或适配器真的变了就必然改变比较字段，旧测量照旧失效，等下一轮重测；没测过的新端点照旧不能下发。
- `health::evidence_state` 的台账计数改用同一判据，避免把「台账齐全、候选可下发」误报成 `health=0`，也不再因此触发无意义的整链补跑。
- 配置注释、`docs/wiki/precision-speed.md` 与相关代码注释同步改口径。

## 不冲突的既有裁定

- 过期证据仍然不能下发：`expires_at_ms`、端点事实截止、目录/双栏批次截止、`Capacity::Available`、`HealthTier::Dead`、`completed_at_ms <= now` 全部保留。
- 适配器白名单、`requestdomain` / `wsrequestdomain` 逐条核对、额度一致性与排序都不动。
- 修订号仍然是「只由内容决定」，不改 `publication_facts` 的修订口径。
- 不加兼容分支：旧证据里保留的修订号字段继续写入、继续可读，只是不再参与比较。

## Impact

影响候选在两代之间的可用性（从「换版后约 110 秒 503」变成「端点没变的节点持续可下发」），影响 `precision_speed_candidates_unavailable` 诊断里 `health` / `metering` 的计数口径，不影响响应字段、状态码语义、查询参数与其他路由。旧证据不需要迁移。

验证：`cargo test --lib`、`cargo clippy -- -D warnings`，以及针对「目录内容变化但端点不变」的回归用例（修复前失败、修复后通过）。

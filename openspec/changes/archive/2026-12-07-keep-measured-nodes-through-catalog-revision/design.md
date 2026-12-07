# Design

## 1. 归属 = 测量目标，不是发布代次

`MeasurementBinding` 现有八个字段，分两类：

| 类别 | 字段 | 是否参与准入比较 |
| --- | --- | --- |
| 测量目标 | `app_id`、`node_id`、`endpoint_revision`、`endpoint_fingerprint`、`adapter_id` | 参与 |
| 发布代次戳 | `snapshot_version`、`catalog_revision`、`domain_revision` | 不参与，只追溯 |

新增 `MeasurementBinding::same_target(&self, current) -> bool` 只比较上表第一类，`Health::valid_for` 与 `publication_snapshot::assemble` 的计量判定都改用它。

`endpoint_revision` 由端点指纹派生（`bridge::endpoint_revision`，取指纹前 12 字节），因此「端点没变」与「端点代次没变」是同一件事，不需要额外字段。

## 2. 为什么删掉代次戳不会放宽真实风险

每个代次戳原本想防的事，读视图已经独立做过：

| 想防的情形 | 现在的独立判据 |
| --- | --- |
| 节点端点变了（域名/端口/路径/控制入口） | 端点指纹变 → `endpoint_fingerprint` / `endpoint_revision` 不等，仍拒；端点事实也必须属于当前目录代 |
| 节点被移出目录 | `assemble` 只遍历当前成员；桥接的 `prune_stale_evidence` 还会删掉它的行 |
| 双栏栏目变了，候选主机不再在微信白名单 | `Snapshot::eligible_candidate` 拿**当前**双栏逐条核对 socket host、download 与 upload 主机；hub 地址也每次核对 |
| 适配器变了 | `adapter_id` 不等，仍拒 |
| 额度变了 | 计量 `budget` 必须等于当前端点事实的 `payload_limits`；健康双向证据也按当前额度自校验 |
| 证据过期 | `expires_at_ms`、端点事实截止、目录/双栏批次截止全部保留 |

代次戳**答不出**「关掉它会出什么具体坏事」，却答得出「开着它会出什么坏事」：上游每次内容变化都会把全部节点的证据一起作废约 110 秒。

## 3. 被否决的方案

- **只调大 `ttl_ms`。** 作废与到期无关：实测换版后证据到期还在 57 分钟后，候选照样 `health=0`。
- **放宽成「接受过期证据」。** 会让用户测到死节点，且违反既有裁定。
- **桥接换版时把旧证据改盖到新代次（rebind）。** 效果相同但要多一条跨表写路径，还要在桥接与双栏两处各做一次，并在并发下防住「把刚写的 Dead 标记盖回 Healthy」——比读侧少比较三个字段复杂得多，也把同一条判据写成两处。
- **把健康作业周期缩到 1 分钟。** 换版窗口仍在（测量本身要 20–40 秒），只是把空窗剪短；采集与测量成本却翻倍，且没解决「端点没变却被作废」这件事。
- **让候选读视图回退到上一代目录。** 会下发已下架成员，属兼容回退，禁止。

## 4. 台账诊断与准入共用一条判据

`health::evidence_state` 原先按「修订号相等」数健康与计量行，与新的准入判据不一致时会报 `health=0` 而候选其实可下发，还会让 `precision_speed_evidence_chain` 的只读预检判定有缺口、白跑一整轮采集。现在它按同一 `same_target` 逐成员计数；`missing()` 的语义不变（只回答「台账缺哪一步」，不回答「能不能下发」）。

## 5. 剩余空窗

修复后仍会 503 的三种情形，都是有意的失败关闭：

1. 端点或适配器真的变了：该节点没有当前测量，等下一轮健康作业测完。
2. 目录或双栏流过期（桥接或双栏连续失败）：上游事实不新鲜。
3. 健康证据到期（健康作业连续漏跑超过约 28 分钟）。

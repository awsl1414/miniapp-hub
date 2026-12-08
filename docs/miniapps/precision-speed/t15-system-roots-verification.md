# T15：健康与探测的 TLS 根证书改用系统信任库

工作树 `t15-system-roots`，基线 `dev@c7cfd92`。本页记录 2026-12-02 的根因、实现、回归用例与本机开发库 + 真实节点的验证结果。验证只运行采集、探测与健康作业本身，没有伪造任何健康或计量证据。

## 一、问题与根因

健康作业对真实 speedtest.cn 节点持续 `measured=0`，`reason=latency`；目录作业的探测虽然 `handshake_ok=11/15`，但那 11 条全部由 Mozilla 根集覆盖的节点碰巧通过，剩余节点直接 `tls-failed`。同一节点用 `curl`、`openssl s_client -CAfile /etc/ssl/certs/ca-certificates.crt` 和 Python（系统信任库）都能 TLS 1.3 握手成功并返回 `hello`。

根因有两层：

1. **信任根来源错误。** 节点证书签发者为 `C=CN, O=Global Digital Cybersecurity Authority Co., Ltd., CN=GDCA TrustAUTH R4 DV SSL CA G2`。系统 CA 包（113 个根，含两条 GDCA）能验证通过，`webpki_roots` 的 Mozilla 根集不含 GDCA。健康测量与目录探测都用 `RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS…)`，因此这些节点在握手阶段被判不可信。修复前后对同一批 15 个节点的对照：`node-111-42-93-106` 由 `tls-failed` 变为 `handshake-ok`；`node-27-185-69-133` 因节点侧瞬时故障由 `handshake-ok` 变 `tls-failed`，重测恢复。两者都在同一轮对照里互有波动，说明差异来自节点可用性而非根集。
2. **下载段把多收到的字节算作消耗。** 节点按整块缓冲发送，末块常超出本轮 `size`（实测 `effective_bytes=74,929`，目标 `65,536`），`Completion.is_valid` 的 `consumed_payload.fits` 判定超发并按失败关闭。测量本身已通过，却被丢成 `failed`，日志只显示 `reason` 缺失时的静默失败。这是本次验证中 `measured` 仍为 0 的直接原因。

## 二、实现

| 位置 | 变更 |
| --- | --- |
| `src/miniapps/precision_speed/catalog/tls_roots.rs`（新增） | `system_roots()` 读取系统信任库；`roots_from_loaded()` 共用入库路径，空根集返回 `SystemRootsError::Unavailable`；`root_store_from_pem()` 供测试模拟平台 CA 包。 |
| `health.rs::TlsProber::new` | 根集改为 `tls_roots::system_roots()`；`with_fixture_roots` 保持不变；新增仅测试可见的 `with_native_certs`。 |
| `web_job/probe.rs::TlsProbe::new` | 同上；`with_roots` 保持不变，新增仅测试可见的 `with_native_certs`。 |
| `health.rs::download` | 末块只计本轮目标的剩余字节：`read += chunk.len().min(size - read)`。 |
| `Cargo.toml` | 运行依赖由 `webpki-roots` 换成 `rustls-native-certs = "0.8.5"`（已由 reqwest → rustls-platform-verifier 解析，无版本变化）；`webpki-roots` 移到 `[dev-dependencies]`，仅用于证明夹具 CA 不在 Mozilla 根集内。 |

失败行为：系统库读不到任何可解析根证书时 `TlsProber::new` / `TlsProbe::new` 返回 `ClientError`，作业以「客户端初始化失败」退出，不回退内置根、不跳过校验。平台返回的部分证书无法被 rustls 解析只记 WARN（`precision_speed_tls_root_unparsable`），不中断；成功时 INFO 记 `roots` 与 `errors` 计数。

## 三、回归用例

均在本机运行并通过；超量下载用例在还原旧实现后失败，恢复修复后通过。

| 用例 | 断言 |
| --- | --- |
| `tls_roots::tests::empty_platform_store_is_an_error` | 空平台根集返回错误，不静默回退。 |
| `tls_roots::tests::platform_ca_outside_mozilla_roots_is_accepted` | 自建夹具 CA 能进入根集；PEM 路径与系统加载共用入库逻辑。 |
| `web_job::tests::probe_accepts_platform_ca_outside_mozilla_roots` | 只把夹具 CA 放进模拟平台 CA 包即可 `handshake-ok`；同一证书用 Mozilla 根集仍 `tls-failed`。 |
| `health::tests::prober_accepts_platform_ca_outside_mozilla_roots` | 真实测量三段回环下用模拟平台根完成 `Measured`。 |
| `health::tests::oversized_download_chunk_still_counts_only_the_requested_bytes` | 服务端返回大于目标的响应时仍 `measured=1`，`effective_bytes` 等于本轮目标。 |
| 既有 `with_fixture_roots` / `with_roots` 用例 | 夹具注入路径与主机名校验行为不变。 |

## 四、真实节点验证

环境：本机开发库 + 真实 speedtest.cn 目录，`LOCO_CONFIG_FOLDER` 指向含 `product: precision-speed` 应用的临时配置（未改仓库 `.env` 与 `*.local.*`）。

采集与探测：

```
precision_speed_tls_system_roots_loaded roots=113 errors=0
classification=complete fault=- generation=8 reported=28 accepted=15 duplicates=13 probed=15 handshake_ok=11
```

健康测量（连续六轮，每轮 `max_nodes=3`）：

```
measured node=434078 latency_ms=49 / failed 434097 download / failed 434113 download  → measured=1 failed=2
measured node=429787 latency_ms=65 / failed 429238 latency / failed 429244 latency → measured=1 failed=2
measured node=429984 latency_ms=11 / measured node=430024 latency_ms=9 / failed 429788 download → measured=2 failed=1
measured node=433750 latency_ms=39 / failed 433787 latency / failed 433798 latency → measured=1 failed=2
measured node=434015 latency_ms=36 / failed 433824 download / failed 433902 download → measured=1 failed=2
measured node=434078 latency_ms=50 / measured node=434113 latency_ms=45 / failed 434097 download → measured=2 failed=1
```

修复前同口径为 `measured=0 failed=3 skipped=12`。剩余失败分两类：`latency` 多为节点 TLS 握手本身超过 1200ms 选择预算（`node-58`、`node-59`、`node-44` 等 Python 同样超时或 EOF），`download` 为节点下载速率不足或连接被重置；两类都与信任根无关。

## 五、未完成项与边界

- 未改延迟段的预算口径：WS 段把 TLS 握手计入 `selection_max_ms=1200ms`，慢节点因此失败。是否把握手排除出选择预算属于行为变更，本次未动。
- 未改候选发布门：健康证据能否推进到 `200` 仍受微信双栏、端点事实和产品门约束，本次只验证测量写入口。
- 未在容器镜像中实测系统根加载；`Dockerfile` 已安装 `ca-certificates`，未做单独镜像验证。

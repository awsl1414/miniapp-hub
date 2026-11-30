# C2-F7 话题双仓回环联验

工位 `ps-c2-f7-loopback`，Orca `task_dc8eec69e38c`／`ctx_393197bbe513`。固定双仓候选的合成证据与 OpenAPI 校正待主编排验收，不批准合入或上线。

## 固定输入与装配

- Hub：从洁净 `f024ee442cf089d88711bac5c6085c762e6838b8` 仅应用 `r7-b2-runtime.Wwf0muyl/candidate.patch`；补丁 SHA-256 `31ce9c5f015ca16b74b19f96e98537dfa1f08e0838ccaa75592e34c60faddd50`，89 路路径与逐项摘要核对通过，未暂存计算的树为 `3ac5402294e8cc9fa71875d41ca9edbafadbe097`。前端：以 `git archive fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` 解到私有目录，覆盖 `c2-f7.lxMBKzxM/candidate/` 的最终 14 路，清单 SHA-256 `b68ebbb2b47af69c7caa19dcf7a9ee295185cb3e21bd5c500276294206c5bbbb`；输入和运行后均 14/14，不叠加旧文字底稿，也未改 B6。两主树仅作只读资料来源。
- Rust 可逆测试复用冻结 `tests/precision_speed_community_topics.rs` 的 `Scope`、迁移、`Isolation::standard_router`、应用能力设置和同应用配置校验，走实际 `App` Hooks、14 路标准装配及生产控制器。仅注入合成微信兑换、游标密钥、时钟与 T1 审核（本轮保持 app/主体一致，记录发审顺序）；不走 `Community::controlled`。Redis 和外部对象存储均不参与；不读主树环境或连接共享 PostgreSQL。
- 最终运行：私有 PostgreSQL IPv4 `127.0.0.1:51569`、Hub `127.0.0.1:51575`；独立 PG 初始化、私有 socket、只准一次性测试角色通过 IPv4 SCRAM，`Scope` 验连接身份与权限，单独 schema 运行正式迁移。Node 26 通过实际 B6、F7 文字控制器及作者动作；运行时合成宿主仅以明确动作触发登录/提交。只将 `https://fixture.example` 加两个受控应用的精确目标映射到本次自建 IPv4 回环，原生 Node HTTP 不走外部代理、不跟随跳转；另设六类旧宿主失败哨兵。应用 `text-other` 有会话但无社区能力，用于验证标准部署闭锁；不改装配以人为开放第二个社区应用。

## 契约红绿

冻结 DTO 的 `exact_topic_id: Option<String>` 有 Serde `skip_serializing_if`；真实无精确匹配仅有 `items`，精确命中时是字符串。概要运行投影最多 2 个有效话题，余数是去重后余量；详情保留完整序列且最多 5。冻结 OpenAPI 独立 `PostSummary` 是 2，但 `Page_PostSummary` 的内联条目仍是 5，首页与 `TopicFeed` 都经过该分页；`TopicSearch.exactTopicId` 声明了 `null`。

| 检查 | 结果 |
|---|---|
| 冻结生成器加两条新回归 `cargo test --locked --test mod requests::openapi::documents_topic` | **红 0/2，退出 101**：分页条目无 `$ref`，精确 ID 类型为 `['string','null']`。 |
| 只改 `src/openapi.rs`、`src/dtos/precision_speed_community/topics.rs`，再 `cargo api-docs`、`cargo api-docs --check` | 均退出 0；分页改为引用公共概要，注解声明精确 ID 可省略但存在时为字符串，详情仍为 5。 |
| 同一回归、相邻 `requests::openapi::documents_community_scope` | **绿 2/2 + 1/1，退出 0**。 |
| 全文结构比较及 `cargo fmt --all -- --check` | 全文只改两处 schema 节点，操作、响应定义和详情结构一致；最终 fmt 退出 0。定向 LSP 4 路无错误。 |

生成 JSON SHA-256：`ce477724cc9d10fc1a6f246c15cc11baa9f55daf8fbe83af841d768cd76a0b64` → `58d1a8cd9378c9c0bfc7c692637c601d2f5b953190298d250fa36cfd102cc2b1`。未手工改生成 JSON，未改 Serde、前端或运行时。

## 新增差集：8 组通过，49 次真实 TCP

最终只跑一轮完整新增差集：45 次固定前端、4 次独立 HTTP 见证，不含 SQL。`loopback-final.log` 的 `F7 HTTP` 行保存序号、方法、路径、状态、去重头、合成负载、请求 ID 和适用响应；不保存会话头值、兑换请求体或会话响应。`F7 DB` 行来自独立 `psql`。状态计数：200 × 33、201 × 5、422 × 4、404 × 4、409 × 2、503 × 1。登录次数 3；六类旧 SDK/RPC/媒体/对象/存储/代理均为 0，T1 替身收到 16 个合成审核输入。

| 优先级 | 实际结果与归属 | 主要 HTTP 序号 |
|---|---|---|
| P0 本人原序、Unicode、公开投影 | 本人确认 `201`；原输入包含分解重音、大小写等价及混排文字，交给 Hub 归一。首页和话题聚合均为 `2+2`，详情原序全 4；另一次详情实收 5。独立查得归一键 `café/光纤/café宽带/家用café`、位置 0–3、版 1、计数各 1；不是预灌结果。 | 1–7、32 |
| P0 审核位置与修复 | 含重名的第三项返回 `422`，客户端和作者私读保留 `index:2`。等价及仅重排分别触发真实 `409`，通过同一目标的只读查证后明确再确认下一次；持久四表计数与版 1 不变，T1 只见一次拒绝样本。 | 10–21 |
| P0 应用、换号、停写 | 独立 SQL 只预置外应用 UUID；本人提交该 ID 返回 `422` 并保留 `index:0`，草稿观察为空，posts/names/links/receipts 保持 `2/5/4/2`。同一控制器切换到已登录的乙，确认甲原句柄失败；停写也失败，两个分支均无 TCP 调用或持久写。 | 22–25；零发送分支不计 HTTP |
| P0 已落库丢应答 | 实际提交 `201` 后才在运输边界丢响应；新句柄和未查证旧句柄都不首做。停写只读原草稿见版 1，仍显示待查；恢复同权威后用户再次确认，用同方法、路径、负载、开始时刻和 `f7-6` 收到 `200`，同帖同版。独立表证据为操作 `submit`、动作键 `f7-6`、版 `1`，同 app、同主体且持久计数无增长。 | 26–29 |
| P1 搜索语义 | 真实精确→前缀→包含；非精确和空查询无 `exactTopicId`，空查询排序与独立 SQL 的时间/UUID 降序一致。无匹配 `200 {items:[]}`。 | 5、7–9 |
| P1 游标、UUID、隔离 | 真分页续读同快照，不重复；删除旧项后用原游标得空续页，再删末项仍可直达已知话题，公开计数为 0、退出搜索，独立 SQL 的关联与正计数均 0。换路径/主体后端直送拒绝 `422 cursor_invalid`，客户端换路径/应用/主体先行阻断（无发送）。外应用 404 证明部署能力未开，**不证明两个已启用社区应用间的后端游标校验**。坏 UUID 与未知 UUID 均真实 404；独立 HTTP 见证无连字符 UUID 可解析并返回规范 UUID。 | 30–47 |
| P1 预算与严格响应 | 独立 SQL 明确预置 401 个候选，只用于触发预算；真实 `503 service_unavailable` 由前端解释为不可用，不折叠成空 200。将真实空 200 仅在运输边界加 `exactTopicId:null`，实际前端拒收为 protocol；这不是 Hub 发送 null 的证据。 | 48–49 |

## 恢复与保留的失败

证据目录 `~/.local/state/c2-f7-loopback.vXUrtK2z`（私有），`SHA256SUMS` 覆盖报告、差分、回归证据和可逆夹具。先按上面两个固定输入恢复，随后在隔离 Hub 工位应用 `openapi-correction.patch`（仅相对冻结 Hub 的四个文件），在专用前端验证目录复制 `fixture/c2_f7_loopback_local.mjs` 到 `tests/`，在 Hub 临时复制 `fixture/c2_f7_loopback_local.rs` 到 `tests/`。`run-loopback.py` 默认使用证据目录下 `frontend/`，从隔离 Hub 根目录运行；机器需有本机 Node、PostgreSQL 17 CLI 与已缓存的 Cargo 依赖。无需前端依赖安装，不使用真实微信。

```sh
CARGO_NET_OFFLINE=true cargo test --locked --test c2_f7_loopback_local --no-run
# BINARY 取上一步 Executable 行的路径；在隔离 Hub 根目录调用：
python3 "$HOME/.local/state/c2-f7-loopback.vXUrtK2z/run-loopback.py" "$BINARY"
```

- 保留 `schema-red.exit=101`；第一次启动命令 AWK 路径提取引号错误，Python 未启动服务（`loopback-attempt1.exit=1`）。首轮真实 HTTP 在第二次伪修复断言处停止（15 次请求、2 组通过，`loopback-first-http.exit=101`）：测试错误地在首个 `409` 后未完成原目标的必要查证，客户端正确返回 `check-required` 并未发送。修正测试动作，不改双仓运行时代码；首轮与最终均清理完毕。初次 fmt 仅差临时测试的格式（退出 1），修正后通过。构建日志保留冻结辅助件的两个未使用警告及本机 turbojpeg 调试映射警告。
- `independent-cleanup.log` 独立检查两轮 Hub/PG PID 不存在、四个 IPv4 端口无 LISTEN、专用 PG 目录无残留；服务关闭前通过 PostgreSQL 确认隔离 schema/测试连接及删除后的库/临时角色都是 `0/0`。证据不含 PG 数据、密钥、授权或令牌；夹具可撤销，不提交、不暂存、不推送，OpenAPI 独占窗交还。
- 未重跑旧 79 请求、完整 Bruno 或全工作区。P2 资料擦除 `408` 仍是合入阻断；未加载探针、未归因，与本隔离话题联验证据分开。未验设备、正式页面、正式环境、真微信/审核资格、媒体或成绩附件、完整 C2/C3/C4；主编排验收后再由双仓登记，不在本轮勾任务。

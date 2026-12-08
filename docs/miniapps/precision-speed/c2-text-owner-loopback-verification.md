# C2 文字与作者：固定候选回环验证

**建议受控签收，并由协调者对账双仓文档。** 固定 R7 + R7-D 和 B6 + C2 实际贯通了文字与作者控制器、Loco HTTP 和隔离 PostgreSQL 服务边界。本结论不签标准装配、正式迁移、现行页面、正式维护入口或完整 C2，也不批准生产启用。

## 固定输入

工作目录：`~/orca/workspaces/miniapp-hub/ps-c2-text-owner-loopback`。从洁净 Hub `f024ee442cf089d88711bac5c6085c762e6838b8` 开始。只读核对双仓 `AGENTS.md`、活动社区增量（Hub `add-precision-speed-community`、前端 `adapt-community-to-miniapp-hub`）、F3/F4/F6/F8、R7 重放裁定和两份源码候选验证报告。合同使用活动文件，不用旧 OpenAPI 补足目标行为。

| 输入 | SHA-256 / 基线 |
| --- | --- |
| Hub `ps-r7-text-owner` tracked `git diff --no-ext-diff --binary` | `c16d0baf04589d860f9d6bc7d48d6095afd355d6be10e4718f44f11feea05dd4` |
| Hub 11 个新文件，排除报告，C locale 路径排序的逐文件 `shasum -a 256` 输出再求散列 | `6e2402e9d57abad3b83c0d64c0d62d1fe5685a39bd454a7ac6fc0f96410ae717` |
| 前端归档 `dev` | `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` |
| 前端 `ps-c2-text-owner` 10 个实现及测试文件，同算法，排除报告及 B6 | `321e8df4f9050106602c3b9faad095aa96e454f69f188f2450a3ad60ad24da8a` |
| B6 `hub-session.ts` | `bbfc1c2e1fbd437aefb5298dd8ed05b10bb9d59d3c06c13e05ca7c839f8352c2` |
| B6 `hub-session-wire.ts` | `0f5fe1e4a04383f7c4d0be15ac795ab10c43a1c3b89d272a12b09b1f860fbcd0` |
| 前端主树活动 `contract-fixtures.md`（非候选工作树的基线夹具） | `e00d87ddb7c5d089673e5535491b0b77edd4bc319fcd351d199c356bc1a53a7f` |
| Hub 主树活动 `specs/precision-speed-community/spec.md` | `d2c6286417bc12a99f2b7f7673567a5840e7bbfa4221c4419d01e9f92f6600a6` |

`target/c2-text-owner-frozen/` 保留 `hub.patch`、`hub-new/`、两份路径与散列清单和活动前端夹具。Hub 用 `git apply --check` 后应用补丁并复制 11 个新文件；前端用 `git archive fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0 | tar -xf - -C target/c2-text-owner-frozen/front`，只覆盖清单中的新增文件（共 12 个，含 B6；逐字对照 `ps-b6-hub-session`）。执行脚本在启动前复核 Hub 差异、两份散列清单、B6 和活动夹具，不调用或构建前端主树。源和主树均未写入。

## 结果与独立读回

最后一轮完成 **79 次真实 TCP 请求**（48 GET、25 次社区写请求，含拒绝/重放）；其中 **58 次由候选前端发出，16 次为社区写请求**，其余 21 次为设置案件或核查状态和权限的独立请求。另有两个 TCP 健康和就绪探针，未计入 79 次。状态分布：200×39、201×11、204×2、401×5、403×3、404×12、409×4、422×1、503×2。旧 SDK、RPC、媒体、对象、代理哨兵分别为 `0/0/0/0/0`；审核替身收到 15 次调用，与实际提交、重审和回复匹配，重放未增加审核调用。

| 场景 | 同批真实证据 |
| --- | --- |
| F1/F3 显式登录与首提 | 游客可读但确认写提示登录；B6 兑换 `201`，登录和授权读后数据库社区库存全为零。再确认使首提 `201` 并只存一帖、一版、一回执；公开、本人和稿件独立读回。 |
| F3/F6 丢回执、归因与两种重提 | 把已完整收到的首提响应扣在宿主并丢弃；用独立 SQL 看到提交才判断已写。同版重放用原键、原起始毫秒、路径和原输入，`200` 且无新行。真实审核不可用版经 `retryUnchanged` 同帖升版，驳回版经 `revise` 仅发编辑项并同帖升版。已升版原键得到 `409 submission_superseded`；单独把已匹配的版本回执改成旧 `Target` 格式（保留摘要和作用域），原键得 `409 action_unattributed`，回执不变。两种响应均不附当前资源，前端继续待查，不换键，也不据当前 GET 确认原动作。 |
| F8 停写与中断 | 已提交丢响应、删除已提交丢响应及合成发送前中断三条路径。停写只读，无新增业务请求或库增量；预发送中断时读回为空仍待查，只在恢复并明确确认后用原条件首次得到 `201`。两条真实提交均由状态与独立读回确认，不从一次超时推断。未注入实际网络超时或重跑自然 408。 |
| F4 当前版作者删除与权限 | 先真实回复（公开计数 `1`），再以受控 HTTP 举报、维护下架（计数归零，五字段本人详情为版 2）。异主及跨应用目标不可见，异应用凭证 `401`，过版或附 `unpublishedOnly` 返回 `409`。精确键的回执约束触发通用 `503`，独立查询和 HTTP 确认版、状态、计数、回执、案件、审计均未变。移除约束后原条件删除只生效一次；本人列表、详情和草稿退出，公开帖和回复仍 `404`，同应用维护者读取的证据、结论与处理时刻一致。举报者及撤权维护者 `403`；另应用有维护权但不存在本案，返回 `404`。 |
| F1/F8 换号、迟到与最终授权 | 真实发帖 `201` 已独立读回，响应扣留至真实撤销、乙凭证经 B6 `/me` 校验及上下文代际推进后才放行。乙上下文不能查证或重放甲的句柄（零请求）；甲用新一次性码重登后先查证，再确认只按原动作重放（仅 Bearer 更新）。另把真实会话撤销放在旧确认已经生成请求、尚未发送社区 TCP 的接缝处；后端 `401`，B6 丢弃快照，社区库无增量。换号由合成存储加载已取得的乙凭证，不代表正式页面的账户切换。 |

库存向量顺序：帖子总数／公开帖子数／当前修订之和／回复行数／父帖回复计数之和／动作回执／案件／维护审计。空库和确认前均 `0/0/0/0/0/0/0/0`；首提 `1/1/1/0/0/1/0/0`，同版重放不变；回执写失败前后 `3/2/6/1/0/8/1/1`；作者删除后 `3/2/7/1/0/9/1/1`，同键再次确认不变；最终 `5/4/9/1/0/11/1/1`。独立 PostgreSQL 客户端经本轮私有管理套接字读取；对旧回执格式、维护角色与失败约束的受控设置独立于业务写次数。

会话最终授权的真实行锁双序复用固定候选报告的已执行后端证据：`tests/precision_speed_community_text.rs::reply_and_revoke_serialize_at_final_authorization` 以 PostgreSQL 等待关系观察撤销先持锁返回写 `401`、写先持锁返回 `201`，并核回复、昵称、计数与回执；`session_revoked_during_review_cannot_commit` 另证首提审核期间去权不提交。下架与作者删除双序沿用 `tests/precision_speed_community_moderation.rs::post_removal_serializes_both_orders`（先作者为 `targetRemoved`、先维护为 `takenDown`，只一条审计）。上述 Rust 用例未重跑，也不把接缝处的请求/回包顺序算成锁序。

## 复验、失败与退出

在本工位保留的固定输入上运行；需要本机 Node 26.13.1、Cargo 锁定依赖的离线缓存、PostgreSQL 17.12（默认 `/opt/homebrew/opt/postgresql@17/bin`，必要时以 `C2_PG_BIN` 指向同类本机工具）。不读取 `.env`，不需要共享库、Redis 或 MCP。

```sh
CARGO_NET_OFFLINE=true cargo build --locked --example verify_c2_text_owner
python3 tests/run_c2_text_owner_loopback.py
CARGO_NET_OFFLINE=true cargo clippy --locked --example verify_c2_text_owner -- -D warnings
rustfmt --edition 2024 --config skip_children=true --check examples/verify_c2_text_owner.rs
node --check tests/c2_text_owner_loopback.mjs
git diff --check
```

- `examples/verify_c2_text_owner.rs` 复用冻结输入的社区夹具、Loco 路由与测试专库护栏。TCP 只监听 `127.0.0.1`；Node 将通过 B6 可信校验的 `https://fixture.example` 下精确应用范围映射到本轮唯一 HTTP 回环连接，无跟随跳转、代理或缓存。合成微信凭证只用于兑换替身，不调用真实微信。Node 直接解码可信本地响应，未证明实际微信宿主能拒绝原始 JSON 重复键。
- 初次冻结命令的 GNU 版 `install -D` 不适用于本机 BSD 命令，改用 `mkdir -p` 与 `cp` 后完成字节校验，没有换候选。前两次执行在 `POST /sessions` 已 `201` 但 B6 判定过期处终止：会话期限由 PostgreSQL 当前时钟决定，夹具原先的固定未来时钟已经越过该期限；脱敏诊断验证 Bearer、主体与日期格式有效。将前端与社区夹具时钟改为每轮启动时采样后固定，真实会话仍用 PG 时钟，不改候选。最终构建通过（底层 `turbojpeg-sys` 链接器有重复调试映射告警），定向 Clippy、格式、语法、差异检查及三个验证脚本的 LSP 检查通过。
- 最后一轮：Loco `127.0.0.1:64262`，独享 PostgreSQL `127.0.0.1:64260`，`verify_213f16a199594c4ab53518f559753443`。测试角色通过 SCRAM 登录、非所有者且无共享权限。正常退出后 schema/角色连接 `0/0`，两个端口均不可连，临时实例数据目录、日志和凭据已清除，合成宿主会话存储清空。脱敏日志在 `target/c2-text-owner-frozen/run-final.log`；无请求正文、令牌、连接串或实际用户数据。

## 不签收项

发布版 `docs/api/openapi.json` 仍包含文字 `202`、旧富字段和旧重提标志；本轮只读核对，没有生成同步，没有以候选 HTTP 替代正式 OpenAPI。没有复跑 Bruno、既有 Rust/前端全套或既有 C1/B3 测试。正式标准启动与共用 T1、正式迁移和旧库存、共享 OpenAPI/Bruno、维护与清扫、当前页面接线及生命周期、F2 细粒度分页与 F5/F7 富能力、完整 C2、真机与生产均未验。未改规格、共享注册、任务勾选；未提交、推送或启用。

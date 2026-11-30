# D2：目录发现与每日认领验收

## 交付边界

- Hub 基线：`dev@f024ee442cf089d88711bac5c6085c762e6838b8`。前端基线：`dev@fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0`（只读核对）。未改前端、HTTP 路由、候选 DTO 或准入规则；补导和回退保留原有返回值和目录指针语义。`cargo api-docs --check` 通过。
- D1 原样纳入 `catalog/domain_inventory.rs`、`catalog/domain_inventory/tests.rs` 及 `catalog/mod.rs` 的 `domain_inventory` 注册。两个投影文件与 D1 工位逐字节一致。D2 在同一 `mod.rs` 另注册 `domain_discovery`。不含 D3 配置、任务、调度改动。
- D2 对照 A1 的目录设计、规格与任务 6.2：现有来源行锁和发布序号 CAS 覆盖目录指针、联网成功审计和已见／待发写入。源快照淘汰独立于联网审计；没有从历史补导目录预置基线。网络读取、CSV 解析和投影在事务外；未接通知。没有变更活动 OpenSpec 或勾选。
- 新迁移 `m20261129_214658_precision_speed_catalog_discovery` 接在基线末项 `m20261129_184009_miniapp_profile_avatars` 后。三个新表独立于快照保留窗口；回退此迁移会删除发现账本和去重历史，不是停用告警的方式。联网证据每次成功保留一行脱敏投影，去重与批次长期保留；本批不做账本到期清理。停用外送应仅停止调用认领，不删除表或改写批次。

## D5 内部接缝

1. 用 `sync::sync(&db)` 执行联网同步。只在返回 `Ok(head)` 后且有明确启用的通知路由时，调用 `Catalog::claim_discovery_batch(&db, head.revision)`。无路由不调用；联网获取、CAS、存储或提交确认失败均不调用。不得用 `Catalog::head`、审计查询或本地补导结果代替本轮成功凭据。直接调用 `Catalog::publish_online` 仅适用于已校验的联网快照持久化；补导走 `Catalog::publish`。
2. `Ok(Some(ClaimedBatch))` 是唯一的正常外送分支；消费 `into_batch()` 取得批次 ID、UTC 日、认领时间、认领发布序号和已排序的全量归并键。`Ok(None)` 表示无待发项、当日已认领或本轮已被另一次联网成功取代；`Err`（包括 `CommitUnconfirmed`）不发送。认领于短事务中提交，发送不得占用该事务。已认领批次重启不补发；发送结果不得回写目录发布或重置日限额。
3. `Catalog::discovery_batch(&db, id)` 是只读核对路径，不能恢复发送资格。按各 `BatchItem.first_revision` 调 `Catalog::online_evidence`，在投影中匹配主机和有效端口，核对首次来源引用、散列、目录版本及节点用途。`Catalog::latest_online_evidence` 独立于当前发布指针；按 `previous_revision` 读前一次联网证据，以 `(node_id, purpose)` 对齐两份投影核对端口形态（包括隐式与显式 `:443`）。证据不含请求 URL、路径、查询或片段；外送不得直接渲染审计对象。逐渠道结果和消息预算由 D4/D5 接入。

## 复验命令和实测结果

按 [专库护栏](../../../tests/README.md) 准备新一次性实例并只显式注入 `TEST_DATABASE_URL`，不要使用开发 `.env`。本轮 PostgreSQL 17.12 仅监听 `127.0.0.1:61723`（随机端口，PID 21915），库为 `miniapp_hub_test`，独立管理员拥有库，合成密码未记录于报告。核对测试登录角色非库 owner、无管理员成员身份及提升权限，撤销公共角色的专库权限和 `public` schema 的 `CREATE`，仅授予测试角色专库 `CONNECT, CREATE`，测试护栏进一步验证回环、登录角色、权限及随机 schema。未使用 Redis。本地测试完成后检查无残留测试 schema 或连接，仅停止本轮实例，复查 `pg_isready`、`lsof` 和 `ps` 均未发现该实例，删除临时数据目录。

```sh
cargo fmt --all -- --check
openspec validate --all --strict --no-interactive
env -u DATABASE_URL cargo test --offline --locked --lib miniapps::precision_speed::catalog -- --test-threads=1
env -u DATABASE_URL cargo test --offline --locked --test precision_speed_catalog_discovery --test precision_speed_catalog --test precision_speed_catalog_sync -- --test-threads=1
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo api-docs --check
git diff --check
```

- 格式、Clippy、OpenAPI 和差异检查通过；严格 OpenSpec 通过 15 项。目录库测通过 23 项，包含 D1 投影、合成回环上游的获取失败和 CAS、旧健康路径。目录旧集成 4 项通过。采用串行运行目录库测，避免已有健康文件锁用例互相争用。
- D2 PostgreSQL 集成 4 项通过：补导后首次联网静默、空投影也建立基线、相同散列记录新的联网成功、重排行为不重报、显式 `:443` 可核对而不新增告警、撤销和删除后重现保持去重；同一内容先补导仍能在联网时首次发现。补导／回退不推进联网证据。竞争发布的失败者没有发现记录。重连和快照淘汰后仍可读完整批次与其原版本投影，重新发现已见主机不认领。
- 两个独立连接池并发认领只有一个胜者；关连接池后以新连接重试无发送资格。非 UTC 会话以 23:59:59.999999Z、00:00:00Z 和 00:00:00.000001Z 写同一来源的日限额，只有跨 UTC 日的两行通过；另用前日已认领数据验证积存项可次日认领，未调整数据库系统时钟。
- 延迟约束触发器在 PostgreSQL 提交时分别拒绝发布／认领，验证目录指针、快照、联网证据、待发项和批次没有部分写入；认领失败返回 `CommitUnconfirmed`、不返回可发送资格，确认数据库未提交并移除合成触发器后，以新连接验证待发项仍可认领。未注入「服务端已提交、客户端未获确认」的断连，不能声称复现；该断连和已确认拒绝共用端口闭锁分支。未启动真实调度或通知，不调用供应商节点，无真机、微信 DevTools 或 AppID 验收。未运行整个 workspace 测试套件；本轮限上述定向验证。

# D4 目录发现告警窄候选验收记录

## 基线、范围与判定

`PLAT.CATALOG-D4.Apply`｜窄实现候选，未提交、未合入、未启用｜平台单切片证据，不签收完整 Apply 或 Verify，不勾选 6.4、6.5 或 V1。

- Hub 独立候选工作树 `d4-catalog-alert-narrow-apply` 的起点是干净的 `dev@f024ee442cf089d88711bac5c6085c762e6838b8`。基线已有会话清理告警、单独试投、无参检查和有界通用派发。主树正在进行的文档与阶段规则整理只读，不纳入候选。
- 固定合同为 A1 `task_76e9c3f89a02`（`ps-a1-catalog-contract` 候选中的 `design.md`、`dispatch-plan.md`、`tasks.md`、`specs/precision-speed-testing/spec.md`）及 D4 决策 `task_8d6cfa305c1f` / `msg_863b76a55490`；没有复制或修改 A1 既有文件。D2 候选 `domain_discovery.rs` 的 `Batch.id` 为 PostgreSQL `bigint identity` 对应的 `i64`；依协调者回执 `msg_d1b20f6355b5`，以只接受正 `i64` 的十进制 ID 替代评审建议的 UUID，不生成或转换持久 ID。
- 变更仅含本记录、同一 `add-precision-speed-testing` 下 `specs/server-notifications/spec.md` 增量、`src/platform/notifications/{catalog,mod,settings,templates,tests}.rs`。通用 `dispatch.rs`、渠道传输、上层平台设置和 YAML、启动及数据库、目录调用方、公开接口、OpenAPI、Bruno、正式运行手册和 Wiki 未改。任务未部署、未推送、未启用，未连接数据库或请求真实通知目标、设备、AppID 或节点。

## D5 接线契约与所有者

1. **先选路。** 调用方从该任务已校验的同一 `PlatformSettings::parse(..)?.notifications` 快照调用 `platform::notifications::catalog::catalog_discovery_route(&settings)`。配置解析错误与业务门状态不同；非法、空或碰撞的路由拒绝解析，缺专路不阻断解析。总门 `enabled` 或独立门 `catalog_discovery_enabled` 关闭为 `Disabled`；双门开启但缺 `routes.ops-catalog-discovery` 为 `MissingRoute`。两者均不认领、不回落。`Ready(CatalogRoute<'_>)` 绑定该快照的路由、部署标签；`selected_channels()` 返回 `smtp`、`telegram`、`bark` 三个布尔值，可供目录初始审计，未选为 `Skipped`，选中且尚无可信结果为 `Unknown`。查询无秘密读取、渠道构造或发送。
2. **目录确认认领。** 仅本轮成功联网发布已确认且门就绪时，目录可做 PostgreSQL 认领；保留原 `Ready`，不重新读取配置。认领为空、失败、提交未确认均不调用平台。目录拥有发布、完整键、已见与待发、UTC 日限额、持久去重、认领状态和结果审计。禁止从审计读取还原发送资格。
3. **映射认领批次。** 从已确认的 `ClaimedBatch` 取正 `i64` ID，经 `CatalogBatchId::try_from` 校验，来源显式映射到 `CatalogSource::SpeedtestCn`。总数用 `NonZeroU64`；传给 `CatalogDiscoveryAlert::new` 的 `Box<[CatalogDomainKey]>` 长度恰为 `min(total, MAX_CATALOG_KEYS)`，其中 `MAX_CATALOG_KEYS = 170`。目录从全量去重键按主机 ASCII 字节序、端口数值升序取前缀，不依赖 PostgreSQL 默认排序规则；用 `CatalogDomainKey::try_from_parts(host, NonZeroU16)`，不传原始 URL。构造失败仅作脱敏诊断，不补发、不回滚、不改变已提交目录；目录负责审计全量与前缀一致。封闭来源枚举、非零整数及私有字段不允许换成字符串来源、目标或文案。
4. **派发一次。** `send_catalog_discovery(ready, alert).await -> Result<ChannelResults, CatalogSendError>` 消耗就绪值和载荷，只有目录确认认领才可调用，不表示平台验证过认领。平台负责固定模板、所选渠道秘密读取与准备、一次有界并发尝试、逐路接受/缺秘密未发送/明确拒绝/限速/超时未知/未选跳过分类。`Template`、`Suppressed` 是执行级错误，不合并为某个供应商结果。接线时移除 `catalog` 模块上为未接线候选设置的死代码预期。目录负责保存逐路脱敏结果，断电、取消、存储失败或其他不能确认的结果不得当作成功或重试；平台不操作数据库、不回写、不回落。一次性值不是跨进程幂等证明。`Accepted` 仅表示上游接受，不表示送达。

## 本机证据与未覆盖项

| 命令（Hub 候选，除非另注明） | 结果 |
| --- | --- |
| `cargo test --offline --locked --lib notifications` | 退出 0；33 通过（含 7 个目录告警用例）；不连接数据库。 |
| `cargo test --offline --locked --lib mailers::operations` | 退出 0；7 通过；SMTP 回环或进程内替身。 |
| `cargo test --offline --locked --test notifications_ops --no-run` | 退出 0，生成测试可执行文件；不运行、不连接数据库。 |
| `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` | 退出 0；锁定离线检查整个工作区所有目标。 |
| `cargo fmt --all -- --check`、`git diff --check` | 退出 0；另查新增文件无行尾空白。 |
| `openspec validate --all --strict --no-interactive` | Hub 退出 0，15 项通过；Precision Speed `dev@fc3b7d7` 同基线独立工位退出 0，6 项通过。 |

开发时曾修正测试导入、边界夹具的整数类型，以及严格校验的需求段落长度；以上以最后一次复跑为准。macOS 链接器可见既有 `turbojpeg-sys` 重复调试对象警告，不影响构建或测试退出。Rust LSP 主动探测 5 个文件，无报告错误，但有 3 个文件未证实干净；编译、测试和 Clippy 是本次交付的可复跑证据。

- 无库测试覆盖三态、空路零读取、快照选择、专门路由缺席和与旧路互不回落、格式/隔离引用拒绝；配置检查在专路缺失时先失败且不读取任何通知秘密，正常就绪时检查选中渠道，不发消息；旧任务使用原逻辑、固定文案与退出分支。头部、长短混合、精确 1024 字节与超一字节、末项替代省略行、`i64::MAX` / `u64::MAX`、前缀数量/顺序/去重与非法主机、注入哨兵均有断言。来源为单变体封闭类型，非法来源无法经此签名构造，不依赖运行时过滤。
- 投递证据分两层：空秘密读取器走实际选择与准备逻辑，未选 `Skipped`、缺秘密 `NotSent`；内部替身使用实际固定载荷与 `DispatchRun`，注入接受、拒绝、限速、未发送和挂起，验证逐路独立、恰好尝试一次、共同预算后返回 `Unknown`。拒绝、限速和挂起不是对真实供应商、已提交认领或部署的验证。既有渠道回归使用进程内或回环替身。
- 未跑全工作区测试（含需要数据库或其他设施的场景）；未改公开 API，未生成 OpenAPI 或运行 Bruno。`tests/notifications_ops.rs` 只构建，不使用任何现有、共享或专用 PostgreSQL。正式隔离联验还要跑此测试核对注册 CLI 及真实清理退出，另接 D1–D3 与 D5：确认发布、无路不认领、双进程/重启/UTC 日限额、冲突/提交不明、完整批次审计、发送前后故障和结果存储失败、停用后仍读有效目录及恢复不补发。没有可用于该闭环的正式 D5 命令和配置，不能用本测试替身代替。

## 双仓影响及转入正式文档

- **Hub：** 这是内部运维路由与告警，未改变候选 API 的行为、响应、准入、可用性规则及客户端隐私，OpenAPI 和 Bruno 无对应变更。待主编排合并 A1/D4、分配 D5 及文档写窗后，凭隔离闭环的版本、环境、命令与结果补正式 `docs/server-notifications.md`、目录运行页、Wiki 通知及测速使用页和 `docs/wiki/status.md`，并更新活动变更任务与阶段记录。只在整个变更验收后同步已交付的主规格和归档，不把此候选写成现行上线行为。
- **Precision Speed：** 只读核对 `dev@fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0`，配对变更 `add-network-speed-test`；`src/platform/speed-test/{hub-candidates,transport,http-request}.ts` 与 `src/platform/wechat/request.ts` 中探测/下载 GET、上传 POST 均经 `wx.request<ArrayBuffer>`，独立核对 `request` 类别。Hub 候选接口域名单列。这个仅服务端切片无需前端源文件或配对规格变更；测速线仍须按目标 AppID、实际 API 类别、全主机、原始有效端口及显式端口形态（无端口与 `:443` 对告警等价、对配置证据不互认）、节点用途以及名单/准入证据做受控双仓核对。记录同次联验的两端版本，按结果同步前端使用说明、宿主替身证据与用户实测清单。告警发现/接受不意味着微信配置正确、节点已准入或 V1 通过。

## 留待用户择时的受控演练与真实启用

以下均待验。需要 D5 已接线且由主编排提供隔离 PostgreSQL、合成上游和本地通知替身的运行入口与最小干净配置；真实启用另需用户明确批准、独立运维目标和通道凭据、出站边界、独立监控与受管任务窗口。不得用维护或试投目标验证目录事件，不得拿真实 AppID 或节点补测。

1. 在获准环境，用 `settings.platform.notifications` 的总门、`catalog_discovery_enabled`、`environment_label` 和 `routes.ops-catalog-discovery` 专用渠道配置，逐项核对实际目的地隔离（不同环境变量名不能证明目标不同）。先关独立门核对旧任务行为；再在隔离环境开双门但缺专路，运行 `cargo loco task notifications_check`，预期失败并输出 `ops-catalog-discovery missing-route invalid`，无通知秘密读取或发送。补回专路后重查，仅输出各路 `ready`/`invalid`/`disabled`；`ready` 不表示供应商已授权，也不会投递目录批次。该命令需 Loco 启动依赖，未在本工位运行。
2. D5 提供正式的受控任务调用后，用合成上游建立静默基线，再发现新键并核对日限额、一批多项、省略计数及完整清单；注入拒绝/限速/超时/进程中断及并发或重启，核对已认领不重送、有效目录仍可读。真实受管调度和获准告警目标另开受控窗口，以预期分类、退出码、批次 ID、UTC 日期、计数和逐路脱敏状态核对；不导出秘密、配置实值、目标地址、原始 URL、设备或用户数据。
3. 止损先关闭 `catalog_discovery_enabled`，需要时另停目录受管任务；等待已启动的有界派发结束再撤专用凭据，不关旧维护通知、不回退业务数据。已见、待发和审计保留。恢复先跑无参检查再放行经批准的调度，仅按日额处理尚未认领项，已认领包括未知不补发。目标 AppID、合法域名、运营授权、真机及上线覆盖验收仍按测速 V1 单独签收。

# Precision Speed 联调状态与差距

本页记录 2026-12-02 一次真实公网联调的结果与全功能可用差距。结论按证据记录，不替代 OpenSpec 签收、真机验收或上线批准。

**核对基线：** Hub `dev@c969506`（本机运行），小程序 `dev@48d0e41`；小程序侧另有本轮未提交改动（见第五节）。

## 一、已打通

| 项 | 结果 |
| --- | --- |
| Hub 公网入口 | `https://hub.llz.asia/_health` → `200`。链路为 小程序 → nginx（备案证书，TLS 终止）→ FRP TCP → 本机 `127.0.0.1:5150`（Loco）。 |
| 本机 Hub 启动 | `./scripts/dev` 监听 `0.0.0.0:5150`；`/_health`、`/_readiness` 均 `200`。 |
| 候选路由 | `GET /api/v1/apps/precision-speed/precision-speed/candidates`（记录时为 `/precision-speed/speed-tests/candidates`，已由 `5fc690f` 改为现名）→ `503 service_unavailable`，带 `Cache-Control: no-store`、`x-request-id`。路由已注册，返回 503 是因为没有合格节点。 |
| 社区读路由 | `GET .../community/posts?limit=1` → `200`。 |
| 小程序候选请求 | 开发者工具中首页触发了真实候选 GET，Hub 访问日志可见。 |
| 微信域名 | 用户确认 `request` 与 `wss` 域名均已配置，含测速站。 |

## 二、本机配置修正（不入 Git）

联调前修正了 `config/development.local.yaml`，原因均是旧键或错放：

- 删除 `settings.precision_speed_catalog`：顶层键已不被 `Settings` 接受，写入会让配置预检报「平台设置格式无效」。
- 删除 `settings.platform.speed_test_candidates`：这是旧平台字段，候选参数已迁到 `settings.products.precision_speed.candidates`。
- 删除 `capabilities.speed_test_candidates`：该能力键已退役，`Capabilities` 严格拒绝未知键。
- 应用条目补 `product: precision-speed`：候选、公网自查、社区共用的唯一产品门。
- 新增 `settings.products.precision_speed.community_cursor_key_env: MINIAPP_COMMUNITY_CURSOR_KEY`：存在启用的 precision-speed 应用时，这是启动硬依赖。
- `.env` 新增 `MINIAPP_COMMUNITY_CURSOR_KEY`（标准 Base64，解码 48 字节）、`HOST=https://hub.llz.asia`、`BINDING=0.0.0.0`。

修正后 `cargo loco config-check --environment development --target start` 打印「配置预检通过；未验证运行依赖。」

## 三、距离全部功能可用的差距

### 1. 共享宿主装配层（最大缺口）

客户端消费层代码齐全，但没有任何页面把它们绑定到 Hub：

| 功能 | 消费层 | 页面接线现状 |
| --- | --- | --- |
| 登录会话 | `src/platform/hub/index.ts` `createHubSessionClient` | 只有测试调用，无页面入口 |
| 排行 | `src/features/ranking/anonymous-ranking-page.ts` | `composeAnonymousRankingPage` 未传 `trusted` |
| 历史/成绩 | `src/features/history/hub-results-runtime.ts` | 无 `bindHubHistoryResults()` 调用，`available()` 为假 |
| 社区 | `src/features/community/hub-r7-client.ts` | 注释写明「未连接现有页面或 cloudRuntime」；页面仍走 `cloudRuntime` |

需要一个组合层：用 `wx.request` 实现会话、社区、成绩、排行的传输端口（满足精确目标、禁跳转、无凭据、限体、可取消），注入各消费层，并用环境变量门控。

### 2. 候选数据（`503` 的原因）

开发库里没有当前代的端点事实与健康证据。`config/scheduler.yaml` 的四个单环节作业都不带 `run_on_start`，启动预热由 `precision_speed_evidence_chain` 负责；本机联调时没人启动调度进程，T35 复验时最后一轮健康证据已过期 250–358 分钟，读侧筛不出合格节点，候选因此如实返回 `503`。这不是代码缺陷，是联调前少了一步准备：启动独立调度进程，让它按序预热一轮；或按[本机联调前的证据准备](../../wiki/precision-speed.md#本机联调前的证据准备)手工依次跑采集、桥接、双栏、健康测量。

现行链路没有节点准入：节点随采集批次进入目录，端点事实由桥接维护，健康测量只测具备当前代端点事实的成员。仍缺的是真实可访问的测速节点入口、真实微信双栏凭证，以及生产调度。

### 3. 测量适配器（测速本身）

`V1MeasurementAdapter` 在生产代码中没有实现，只有测试替身。[T5 实测](ws-protocol-research.md)已确认节点协议：延迟走 `wss://…/ws` 的 `PING <ts>` 文本回显，下载走同主机 `GET /download?size=N`，上传走 `POST /upload` 并以回执 `upload size:<N>` 核对实收字节；吞吐不走 WebSocket。

**待确认：** 小程序宿主对 WS 文本／二进制帧的处理、并发、30 秒空闲断连和后台切换时的取消行为需要在真实小程序里验证。协议本身已可复现，不需要节点侧配合；这是纯客户端工作。

### 4. 文档与规格

- 两仓活动 OpenSpec 未勾选：测速 8 项、社区 12 项、成绩 6 项。
- 本轮前端改动（可信候选端口）未补 OpenSpec 变更记录。
- 两仓使用说明、OpenAPI、Bruno 需随行为变化同步。

## 四、建议顺序

| 优先级 | 工作 | 解锁 |
| --- | --- | --- |
| P0 | 共享宿主装配层 | 登录、社区、成绩、排行 |
| P0 | 目录采集 + 桥接 + 健康作业（[证据准备](../../wiki/precision-speed.md#本机联调前的证据准备)） | 候选从 `503` 变 `200` |
| P1 | 测量适配器（WS 延迟 + HTTP 吞吐） | 真正测速 |
| P2 | OpenSpec 补齐、文档对账 | 可归档交付 |

微信域名已就绪，P0/P1 完成后可直接在开发者工具和真机验证，不需要再等配置。

## 五、本轮前端改动（未提交）

| 文件 | 内容 |
| --- | --- |
| `src/platform/wechat/candidates.ts` | 新增可信候选端口：精确目标、`redirect: 'manual'`、无凭据、限体、可取消、剥离微信开发者工具追加的 `_wx_redirect` |
| `src/platform/wechat/speed-test-runtime.ts` | `VITE_PRECISION_SPEED_HUB_TRUSTED=1` 门控注入；`adapterFor` 返回 `undefined`，只到候选一跳 |
| `tests/speed-test-home/candidates-port.test.ts` | 新增 4 项测试，覆盖目标、禁跳转、限体、取消 |
| `.env.local` | 本机文件，含 `VITE_PRECISION_SPEED_HUB_TRUSTED=1`，不入 Git |

验证：`pnpm typecheck`、`pnpm build`、`eslint` 通过；新增测试 4/4 通过。

**已知失败路径：** 早期构建在开发者工具中被追加 `_wx_redirect=manual`，Hub 按设计拒收未知查询键返回 `422`。此前的「端口剥离该键」并未真正修复——剥离发生在发送前，而宿主在发送后才追加。2026-12-02 由 T31 改为宿主分支（`redirectOptionForHost`）：DevTools 下不传 `redirect: 'manual'`，真机保留；本机 DevTools 复现待验证。

**边界：** 本轮只验证候选请求与失败展示，`503` 与「无可用节点」是数据与适配器问题，不是传输问题。未做真机、未启用生产、未接社区/成绩/排行页面。

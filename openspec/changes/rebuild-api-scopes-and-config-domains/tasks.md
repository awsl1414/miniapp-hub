# Tasks

按批次推进，每批独立验收。批次与工位对应：W2 做 1+2，W3 做 3，W4 做 4，W5 做 5，W6 做 6。任何一批未过验收，不得开始下一批的路径切换。

## 1. 配置模型与启动日志（W2）

- [ ] 1.1 `src/platform/settings.rs`：删除 `Capabilities`，改逐域 `PlatformDomains`（`auth`、`content_safety`、`customer_service`、`profile.{privacy,phone,avatar}`）加应用级 `files`；每个域一个 `enabled`，`Default` 返回全开。
- [ ] 1.2 依赖校验从「缺则报错」改为「缺则跳过并记录」；`reason` 用闭集常量 `missing_stable_token`、`missing_callback`、`missing_private_files`、`invalid_origin`、`missing_secret`。
- [ ] 1.3 `purposes` 校验改为按实际装配能力，不按配置声明。
- [ ] 1.4 旧 `capabilities.*` 键按未知键拒启，错误信息逐项列出新键路径（映射见 `design.md` 决策 6）。
- [ ] 1.5 `src/telemetry/log.rs` 注册 `LogDomain::PLATFORM`；装配处按域记 `app_assembled`（info）、`capability_skipped`（warn）、`capability_disabled`（debug），不记录秘密值。
- [ ] 1.6 `config/*.yaml` 与 `config/configuration-reference.yaml` 改到新键；`docs/platform-configuration.md` 同步。
- [ ] 1.7 验收：缺稳定票据的应用正常启动且有 `capability_skipped`；旧键配置拒启并列出新键；全应用全关时启动成功；`cargo test --workspace --locked` 通过。

## 2. 平台下移与能力发现（W2）

- [x] 2.1 平台路由迁到 `/api/v1/apps/{app}/platform/{auth,profile,privacy,phone,avatar,files}`，`/me` 不再出现在应用根；同步 `#[utoipa::path]` 的 path 与 tag。
- [x] 2.2 分组按 `x-gate` 拆成 `platform-auth`、`platform-profile`、`platform-phone`、`platform-avatar`、`platform-files`，`operationId` 改点号命名空间（`platform.auth.me` 等），`security` 逐操作声明、匿名写 `[]`。
- [x] 2.3 私有文件改「预留—上传—读取」：`POST /platform/files`、`PUT /platform/files/{uploadId}`、`GET /platform/files/{uploadId}`；`uploadId` 密码学随机、跨应用 `404`、读取只返回净化字节。更新 `miniapp-private-files` 主规格的路径与授权前提。**偏差**：三步按会话绑定交付（存储层的 `user_id`/`session_id` 非空且外键到身份表），匿名化见 2.8。
- [x] 2.4 头像完成改 `PUT /platform/avatar/uploads/{uploadId}`；`platform.avatar.head` 保留为显式操作。
- [x] 2.5 新增 `GET /platform/capabilities`，复用启动装配结果，响应形状见 `capability-discovery` 规格。
- [x] 2.6 退役旧路径：`/me`、`/sessions`、`/privacy-notice` 已 `404` 且无别名。**未退役**：`/private-file-uploads/{upload}` 仍在服务社区配图字节上传（其 `uploadUrl` 由存储层 `PrivateFiles::form` 生成，改造属 3.2），所以本批保留，随 3.2 一起 `404`。
- [ ] 2.7 验收：`make openapi` 后 `platform-*` 分组与设计一致；`GET /platform/capabilities` 在关闭若干域后仍 `200` 且内容随装配变化；旧路径 `404`。
- [x] 2.9 `x-gate` 覆盖全部 10 个分组：`src/openapi.rs` 的 `GroupGates`（原 `ProductGates`）注入表与 `api-design.yaml` 的 `tags` 逐项相同；`scripts/check-api-design.py` 新增生成物侧断言，缺分组、缺门或值不同即失败；`docs/api/README.md` 与 `docs/api/api-scope-design.md` 的分组表述、`x-gate` 符号与计数同步到生成物。**本项只改文档、导出器与校验脚本，无行为变更**；2.7 的验收仍未完成。

## 2.8 后续：私有文件匿名化与旧直传入口退役（不阻塞第 2 批）

- [ ] 2.8.1 `migration/**` 去掉 `miniapp_private_files` 的 `user_id`/`session_id` 绑定（含复合外键与唯一约束重建），为匿名槽位留出可写形状。
- [ ] 2.8.2 `src/platform/storage/**` 在 `lock_live_session` 之外增加不依赖会话的授权分支，并提供「按槽读取已封存代次」的公开入口；逐项复核封存、租约、回收与头像联动。
- [ ] 2.8.3 `platform.files` 三条操作改回 `security: []`，删除 `platform-files` 分组描述里的会话绑定说明；`design.md` 决策 9 的「实施偏差」随之删除。
- [ ] 2.8.4 3.2 落地社区配图资源路径后，删除 `/private-file-uploads/{upload}` 与 `UploadMultipart`，让 2.6 的退役清单完整。
- [ ] 2.8.5 验收：匿名三步可跑通（无会话预留、上传、读取），跨应用 `404`，读取只返回净化字节；`make openapi-check` 归零。

## 3. precision-speed 重排（W3）

- [ ] 3.1 候选分组改 `precision-speed-candidates`，路径落 `/precision-speed/candidates` 与 `/precision-speed/public-egress`。
- [ ] 3.2 社区配图改资源生命周期：`POST|PUT|DELETE /community/me/drafts/{draftId}/images[/{imageId}]`；帖子修订 `POST /posts/{postId}/revisions`。
- [ ] 3.3 成绩重排：`/precision-speed/me/results/**` 保留，`POST /leaderboard/comparisons` → `POST /comparisons`，`claim-previews` → `claim-preview`。
- [ ] 3.4 三个产品分组按 `x-gate` 分别标注 `product_precision_speed`、`community_enabled`、`results_deployment`；`operationId` 改 `precisionSpeed.*`。
- [ ] 3.5 验收：`make openapi` 后三个分组与设计一致；社区关闭时整组 `404`；缺 `results_deployment_env` 时成绩组 `503` 且其余可用。

## 4. demo-b → miniprogram-demo（W4）

- [x] 4.1 产品键、URL 第一段、`operationId`（`miniprogramDemo.*`）、`{id}` → `{itemId}` 全部改名；旧键与旧路径 `404`。
- [x] 4.2 配置预检的合法产品取值改为 `precision-speed`、`miniprogram-demo`；`config/*.yaml` 与参考文档同步。
- [x] 4.3 确认 `files` 域与 `platform.private_files.enabled` 的两层关系：给出合并或保留的结论并更新 `design.md` 决策 3 与分组表。**结论：保留两层**（依据见决策 3）。
- [x] 4.4 验收：`product: demo-b` 拒启并列出合法取值；`/miniprogram-demo/items` 五个操作可用；旧路径 `404`。

## 5. Bruno 用例与实测（W5）

- [ ] 5.1 按新路径与分组重写受影响集合，覆盖每个门的开/关两态；用合成会话跑通登录、资料、头像、文件、社区、成绩的主链路。
- [ ] 5.2 补 `capability_skipped` 的实测：以缺依赖配置启动，验证日志事件与 `capabilities` 响应同时缺该域。
- [ ] 5.3 补退役路径断言（旧 `404`），以及私有文件跨应用读取 `404`。
- [ ] 5.4 `make openapi-check` 归零：先按 `design.md` 决策 7 处理服务间册与设计文件的比对方式（补入回调操作或让脚本只比对客户端册），再让 `scripts/check-api-design.py` 通过。
- [ ] 5.5 验收：`make openapi-check`、`make spec-check`、`cargo test --workspace --locked` 全绿；Bruno 报告留在 `target/bruno/`。

## 6. 前端盲接（W6）

- [ ] 6.1 小程序端按 `api-design.yaml` 更新路径常量、`operationId` 生成物与调用点；`demo-b` 相关页面改名。
- [ ] 6.2 启动时调用 `GET /platform/capabilities`，据 `capabilities`/`modules` 渲染入口，不再按构建常量猜测可用性。
- [ ] 6.3 验收：真实小程序按新契约完成一次主链路；关掉某域后对应入口隐藏且直接请求 `404`；无旧路径残留。

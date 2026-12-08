# Design

## Context

当前契约同时承担三种表达：URL 说归属、分组说交付批次、开关说能力。三者混在一起时，任何一项调整都要动另外两项，且没人能只读配置就知道客户端会看到什么。

本变更把三者拆成三条正交轴，并把「默认关」反转为「默认开」。下面每条决策都写明被否的替代方案，因为后续工位最容易在实现时把轴重新合并。

## Decisions

### 1. 三条正交轴

| 轴 | 回答的问题 | 表达位置 | 谁改它 |
| --- | --- | --- | --- |
| 归属 | 这段资源属于谁 | URL 第一段 | 加模块时改 |
| 门 | 什么配置决定它可用 | OpenAPI 分组 `x-gate` | 加开关时改 |
| 认证 | 调用者要证明什么 | 操作级 `security` | 改授权时改 |

**理由**：三者变化频率不同。加一个产品不该动平台的分组；把某个域默认关掉不该改 URL；把匿名读改成需登录不该重排路径。轴一旦合并，这些操作都会变成跨模块改动，评审也无法只看一处判断影响面。

**被否**：在分组里同时编码批次与门（现状）。批次是历史，不是启停条件，无法校验也无法遍历。

**代价**：分组数从 5 个增到 10 个。多出的分组不是细粒度装饰，每个都对应一个真实的、可独立关闭的配置域。

### 2. 平台也加 `/platform` 命名空间

**理由**：平台能力同样可开关，不是永远存在的基底。现状 `/me` 挂在应用根，语义上等于「平台永远在」，但手机号、头像、私有文件都是有门的。把它放到 `/platform/<capability>/**` 之后，「第一段是模块名」这条不变量对平台与产品一致成立，客户端只按模块拼 URL。

**被否**：保留应用根作为平台保留区，只把产品放进命名空间。那样第一段有时是模块、有时是 `me`/`sessions`/`privacy-notice`，客户端仍要记两套规则。

**`/me` 的处理**：`/me` 不再出现在应用根，而是各模块内的当前用户资源：`/platform/auth/me`、`/platform/profile`、`/precision-speed/me/results`。同一路径段在不同模块下语义明确，不再二义。

### 3. 配置域方案 D：域 = API 模块，每域一个 `enabled`

域清单：`platform.auth`、`platform.content_safety`、`platform.customer_service`、`platform.profile.privacy`、`platform.profile.phone`、`platform.profile.avatar`、`files`。产品侧沿用产品块（`products.precision_speed.community` 等）。`files` 是应用级域（`apps[].files.enabled`），与平台级 `platform.private_files.enabled` 分工见下。

**理由**：读配置即可知道对客户端暴露哪些模块，`x-gate` 与配置键一一对应，`scripts/check-api-design.py` 能机械校验「分组都有门」。每个域只有一个 `enabled`，「开关」与「内容」分开：`privacy` 的 `version`/`purposes` 是内容，写错内容报内容错误，不再是「关掉整个域」。

**被否**：一个总开关加若干子开关。同一件事由两层控制，两层不一致时无法判断谁说了算。

**决策（W4）：保留两层，不合并。** 两者回答的问题不同，且 `platform.private_files.enabled` 已不止服务文件接口：

| 键 | 回答的问题 | 谁改它 | 关掉的具体后果 |
| --- | --- | --- | --- |
| `apps[].files.enabled` | 本应用是否暴露 `/platform/files/**` | 接应用的人 | 该应用的预留/上传/读取三个入口不挂载（`404`），存储与已存字节不动 |
| `platform.private_files.enabled` | 本部署是否备好独占私有存储 | 部署方 | `files` 与 `content_safety.media` 同时跳过（`warn missing_private_files`），封存回收任务拒绝运行（「私有文件未启用」） |

**依据**：

- 合并只能删 `files.enabled`，因为 `platform.private_files.enabled` 同时是图片审核的回源前提（`media_skip_reason`）与回收任务的启动前提（`validate_reap_with_products`）。删掉它等于把「本部署有没有私有盘」这件事重新塞进每个应用的配置里，同一事实要写多份。
- 删 `files.enabled` 会让 `files` 成为唯一没有 `enabled` 的域，直接违反本条「每个域一个 `enabled`」与「`x-gate` 与配置键一一对应」；`platform-files` 分组的门会变成一个部署事实一次性决定所有应用，任何应用都不能单独不暴露文件接口。
- 「两层不一致」在这里有确定答案，不是二义：应用要开 × 部署没盘 = 跳过 + `warn`，绝不拒启（`assemble` 的 `files` 分支）。这与决策 4 的「缺依赖降级」同一条规则。

**残余风险（仅记录）**：`platform-files` 的 `x-gate` 现写作 `private_files`，与部署键同名、与应用域键 `files` 不同名，读者容易以为门就是 `platform.private_files.enabled`。门实际由 `apps[].files.enabled` 决定，部署键只在门内造成跳过。若要消歧，改的是 `x-gate` 符号（例如 `files`），不是删开关；本批不动设计文件的门名。

### 4. 默认全开 + 缺依赖降级，不拒启

```text
依赖满足 → 装配，info  app_assembled
依赖缺失 → 跳过，warn  capability_skipped  reason=<闭集>
显式 false → 不装配，debug capability_disabled
```

**理由**：默认关会让新接入的小程序逐项点亮，漏项表现为静默 `404`，排查成本高。默认开则相反：能力要么可用，要么有一条明确的 `warn` 说明为什么没装配。启动失败只留给「配置本身写错」（未知键、旧键、非法值、互相矛盾的声明），那类错误是部署方的输入错误，重试也不会好转。

**闭集 `reason`**：`missing_stable_token`、`missing_callback`、`missing_private_files`、`invalid_origin`、`missing_secret`。新增原因必须同时改常量与本文，不允许拼接动态字符串——否则告警规则无法写。

**被否**：缺依赖拒启（现状）。一个可选能力没配齐就拒绝整个进程启动，等于让次要功能拥有对主要功能的否决权。

**被否**：缺依赖静默跳过。默认全开之后，静默跳过会把「没配」伪装成「本来就没有」，客户端只能试错。

### 5. 启动日志事件

| 事件 | 级别 | 字段 | 含义 |
| --- | --- | --- | --- |
| `app_assembled` | `info` | `app_id`、`domains` | 每个应用装配完成后一次，`domains` 是实际装配的域 |
| `capability_skipped` | `warn` | `app_id`、`domain`、`reason` | 配置要开但依赖不满足，已跳过 |
| `capability_disabled` | `debug` | `app_id`、`domain` | 配置显式关闭（正常状态，不是问题） |

**理由**：三种结果互斥，靠事件名就能分流告警；`reason` 闭集让「哪类依赖最常缺」可聚合。`domains` 与实际装配一致，才能支撑能力发现接口的可信度。

**约束**：全部走 `crate::log_info!` 等宏并带 `LogDomain::PLATFORM`；事件名稳定英文 snake_case，不插值；不记录秘密引用之外的凭据信息。

### 6. 不保留兼容

旧 `capabilities.*` 键直接删除，写入旧键启动失败，错误信息列出对应新键路径（如 `capabilities.profile_privacy` → `platform.profile.privacy.enabled`）。旧路径返回 `404`，不加别名、不重定向。

**理由**：项目未发版，没有需要兼容的历史部署。保留映射层会让两套结构长期并存，而「哪套是真的」只能靠读实现判断。启动期就失败并把新键写出来，是一次性迁移成本最低的形态。

### 7. 服务间回调册不变

`/webhooks/wechat/apps/{app}` 保持独立路径、独立凭据、独立错误形态（`text/plain`），不进客户端册，也不套客户端 JSON 信封。

**理由**：调用方是微信服务器，不是小程序前端；把两册合并会迫使回调接受客户端的错误与认证约定。

**已知缺口（W2 处理）**：`scripts/check-api-design.py` 目前把设计与「客户端册 + 服务间册」的并集逐操作比对，而设计文件只覆盖客户端册。所以在实施完成后，服务间册的 `challenge`、`receive` 会被报成「已导出但设计未声明」，`make openapi-check` 无法归零。W2 必须在以下两种做法中选一种并记录：把回调操作补进设计文件（同时更新 48/65/10 计数），或让脚本只比对客户端册、另行断言服务间册未变。推荐后者——回调契约不在本次设计范围内，但计数与脚本必须一起改，不能只改一半。

### 8. 资源语义修正一并冻结

`POST /posts/{postId}/submissions` → `/revisions`（创建的是新版本，不是提交记录）；配图 `POST|PUT|DELETE .../images[/{imageId}]`（预留—就绪—取消）；`POST /leaderboard/comparisons` → `POST /comparisons`（比较不创建榜单子资源）；头像完成改 `PUT /avatar/uploads/{uploadId}`；私有文件改「预留—上传—读取」。

**理由**：这些是同一批路径重构里唯一需要改语义的地方，冻结时一次定清楚，实施工位不必再各自决定 `PUT`/`POST`。放进 W1 而不是各产品批次，是因为它们与分组归属同时改，分两次会留下过渡态。

### 9. 私有文件匿名三步的安全前提

预留、上传、读取都不要求 `sessionBearer`，`uploadId` 同时是对象标识和不可猜测的读权限。

**约束**：`uploadId` 必须是密码学随机、不可枚举；读取只返回净化后的字节，不暴露存储路径与对象键；跨应用视为 `404`。W2 实施 `miniapp-private-files` 时必须把「不可猜测即授权」写进规格与验收，否则匿名读就是越权读。

#### 实施偏差（W2 批次 2 记录）

本条在本批未能按「三步全匿名」落地，实施改成了会话绑定：

- **原因**：现有存储层无法表达匿名槽位。`miniapp_private_files` 的 `user_id`、`session_id` 都是 `NOT NULL`，`user_id` 还有外键到 `miniapp_identities(app_id, id)`；`sealed`/`staged`/`lease` 的复合外键都把 `user_id` 当作键的一部分；封存、暂存、完成、回收的每一次状态转换都调 `lock_live_session`。没有会话与身份行就写不出槽位，也没有可用的读入口。
- **本批做法**：`platform.files` 三条操作声明 `security: sessionBearer`，复用既有槽位、租约与封存机制，`uploadId` 仍是密码学随机标识；跨应用与跨会话一律 `404`，读取只返回净化后的 JPEG/PNG。
- **副作用**：封存未绑定的代次仍按既有规则最多保留 60 分钟（到期由回收任务异步回收），所以三步目前是「临时存取」而非长期存储。
- **匿名化需要的改造范围**：去掉 `user_id`/`session_id` 绑定（含复合外键与唯一约束的重建）、在 `lock_live_session` 之外引入不依赖会话的授权分支、给存储层增加按槽读取已封存代次的公开入口，并相应复核封存/回收/租约与 `miniapp_profile_avatars` 的联动；集中在 `migration/**` 与 `src/platform/storage/**`。
- **归属**：不阻塞本批，已记入 `tasks.md` 的后续任务。

## Risks / Trade-offs

- **一次性大改**：65 个操作全部换 `operationId`、62 个路径落位、5 个分组拆成 10 个（这些是冻结时的计划规模，不是当前计数；现行计数以 `docs/api/README.md` 为准）。前端与 Bruno 必须同批改；中途状态不可上线，只能整体切换。
- **默认全开的安全面**：新应用接入即暴露资料、手机号、头像、私有文件接口。缓解：文件域仍要求独占私有存储；手机号要求独立密钥引用；依赖不全时跳过并告警。
- **两个开关的残余风险**：决策 3 已裁定保留两层，风险收敛为 `x-gate` 符号与部署键同名的读法歧义。
- **设计文件与实现不同步的窗口**：`make openapi-target` 会持续报差异直到 W2–W5 完成，这是预期状态；CI 只在 `make openapi-check` 上要求零差异，不要在实施中途把它改成宽松断言。

## Migration

按 `tasks.md` 的六个批次推进，每批独立验收：配置模型 → 平台下移与能力发现 → precision-speed 重排 → `miniprogram-demo` → Bruno 与实测 → 前端盲接。

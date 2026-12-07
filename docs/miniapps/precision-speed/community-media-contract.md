# 社区配图 API 契约

**本文只定义客户端可观察的契约，不含实现，也不宣告能力已交付。** Hub 与小程序两仓照此并行：Hub 补 HTTP 装配与迁移，前端改来源与投影；任一侧先行都不必等对方。

路由根沿用活动社区合同：`C=/api/v1/apps/{app}/precision-speed/community`。`{app}` 是路由键而非内部 UUID、微信 AppID 或产品名；未绑定 `product: precision-speed`、未启用、未知应用一律 `404`，且先于凭据解析。

依据：[社区目标接口表](../../../openspec/changes/archive/2026-12-07-add-precision-speed-community/design.md)、[B3 4.2 边界裁定](b3-publication-boundary-decision.md)、[B3 4.3 隔离读图验证](b3-image-read-verification.md)、[B3 M1 平台接缝裁定](../../verification/b3-m1-platform-seam-decision.md)。本文与这些文档冲突时，以本文「裁定」节为准，不自行放宽 F1/M1 谓词。

## 决策摘要

### 1. 取图：Hub 代理（A），但读字节只认短时图票，不认会话 Bearer

选 A（Hub 读盘回字节），不用 B（对象存储签名 URL），并且**不把会话 Bearer 直接放进图请求**。

理由：

- **Hub 没有对象存储签名能力。** 私有根走 `PrivateFiles` 的本地/受控对象端口，签发与撤销外链需要新建签名密钥、denylist 与审计，属新协议面；现有 `authorized_image`/`authorized_evidence` 已经在同进程内完成「读前授权 → 取字节 → 读后复核」。
- **撤销必须即时且便宜。** 图票是一行带摘要与截止的记录，撤销等于删行；签名 URL 的撤销需要额外状态，且签名一旦发出就无法追回。
- **三种读者共用一条字节出口。** 公开版、本人（含待审版）、维护者案件证据的授权依据完全不同（见下节 `view`），用「票记住依据 + 字节端点只认票」把三条依据收敛为一处复核，新增读场景不用再加字节路由。
- **与头像同构。** 头像 `GET /platform/avatar` 也是 Hub 代理、`no-store`、无重定向、`Range` 拒绝为 `416`；社区只是多一层能力位，读盘与失败语义可以共用，不必维护第二套字节协议。
- **带宽可接受且可观测。** 单图 `full` 净化后 ≤5 MiB、`thumb` ≤512 KiB，一次最多 9 张；图片本就要经 Hub 才能保证「只读净化后的精确代次」，直链会把这条约束丢掉。

**代价与承认的事实**：Hub 承担读带宽；授权是 300 秒能力窗，窗内已发出的字节不能追回；票过期即失效，但物理行清理依赖可信清扫。

### 2. 路由形态：草稿/帖子锚定，不新开 `/community/media/*` 根

派单提议的四条 `/community/media/*` 路径**不采用**，改用活动合同已冻结的草稿/帖子锚定形态（下表）。理由：

- **预留的授权前提是草稿与原会话，不是图片本身。** 预留要按 `(app, 作者, draftId)` 作用域加锁、复核 `sourceRevision`、与 R7 的同稿首提锁互斥；`/community/media/reservations` 这个扁平根无法表达「哪份草稿的第几版」，客户端只能把 `draftId` 塞进请求体，于是同一语义出现两个真相源，且与路径手写校验重复。
- **已经有冻结稿和配对夹具。** 活动 `design.md` 与前端合同夹具都用这套路径，另有 B3 隔离候选按这套路径实现过读图回环；再起第二套命名会让两仓各记一份。
- **取消是带动作键的批量写，不是 DELETE 单条。** 见下条。
- **读必须两步**（grant + bytes），因此「四条路由」在字节侧必然多一个操作；这不是扩范围，而是把「取图」这项能力如实拆成「取授权」与「取字节」。

### 3. 取消用 `POST .../image-cancellations`，不用 `DELETE .../reservations/{id}`

- 取消是批量动作（一次最多 9 个，前端「清空配图」是一次结算），单条 `DELETE` 会逼客户端发 9 个请求，每个都要带动作键，重放与部分成功语义全部变复杂。
- 取消要进 R7 的动作回执（`Idempotency-Key`），重放必须返回**同一份** `cancelledImageIds`；`DELETE` 语义上「不存在即成功」与回执复映冲突。动作窗口由服务端时钟与 `receipt_ttl_ms` 决定，不再接受客户端报的动作时间头。
- 取消只关闭「仍可关闭的精确未绑定槽」，返回的清单就是服务端实际关闭的集合，客户端据此重算还能复用哪些图。这是状态查询的一部分，不是资源删除。

### 4. `CreatePost.imageIds` 是「预留 ID 的有序清单」，不是槽位序号

元素是预留接口返回的 `imageId`（即 F1 槽 ID），按展示顺序排列，最多 9 个，首图即封面。理由与精确形状见「DTO 形状」。

### 5. 帖子状态用最小集：一个内部待审态 + 复用 R7 的终态

新增内部状态 `media_pending_v1`（wire 投影为 `pending`），其余终态全部复用 R7 已有的 `published`/`rejected`/`reviewUnavailable`/`takenDown`/`deleted`。**没有**「部分公开」「逐图公开」「待审可见」这些中间态。理由见「状态机」。

### 6. 不计数的待审版

待审版零计数、零 `publishedAtMs`、不进列表/详情/话题聚合/回复可见性；任何计数只在唯一公开事务里一次写成。

## 路由总览

| # | 方法 | 路径（相对 `C`） | 权限 | 动作头 | 成功 |
| --- | --- | --- | --- | --- | --- |
| 1 | POST | `/me/drafts/{draftId}/image-reservations` | `U` + `W` | 必需 | `200 {slots}` |
| 2 | POST | `/me/drafts/{draftId}/image-reservations/{imageId}/completion` | `O` + `W` | 必需 | `200 {imageId,state,expiresAtMs}` |
| 3 | POST | `/me/drafts/{draftId}/image-cancellations` | `U` + `W` | 必需 | `200 {cancelledImageIds}` |
| 4 | POST | `/posts/{postId}/image-grants` | `A`（按 `view` 分级） | **不带** | `201 {token,expiresAtMs,images}` |
| 5 | GET | `/images/{imageId}/{variant}` | `T`（只认图票） | **不带** | `200` 字节 |
| 共用 | PUT | `/api/v1/apps/{app}/platform/files/{uploadId}`（**平台通用入口，不是 `C`**） | 表单凭据 + `U` | 无 | `204` |

权限记号：`U`=当前应用有效会话；`O`=本人（非本人隐藏为 `404`）；`A`=可选会话（仅当请求无 `Authorization` 时按游客规则）；`T`=只接受单值 `Authorization: Bearer <图票>`，不接受会话凭据充当票；`W`=动作头 `Idempotency-Key`（规范小写 UUID v4）。

`Content-Type`：`W` 的写入口只接受单个 `application/json`（`415` 否则）；`GET` 与字节端点不接受 `Content-Type`，也不接受任何查询参数（带查询键 `422 invalid_input`，`details.issues[].key` 回显键名，与既有社区读一致）。

---

## 路由定义

### 1. `POST C/me/drafts/{draftId}/image-reservations`

**用途**：按草稿一次性签发 0–9 个私有上传槽位（F1 槽），返回上传表单。

**认证**：当前应用有效会话（`U`）+ 动作头（`W`）。非本人草稿、跨应用、未知草稿键一律 `404`。

**与 R7 的关系**：动作用 `submit` 之外的独立键域 `reserveImages`，摘要绑定 `(draftId, expectedRevision, 有序输入)`、原会话与原开始时间。首次预留与回执同事务提交，回执只存槽 ID 清单，不存表单内容。

#### 请求

```json
{
  "images": [
    {"localImageId": "a", "sizeBytes": 2359296, "mime": "image/jpeg", "replacesImageId": "9f6…"}
  ],
  "expectedRevision": 3
}
```

| 字段 | 类型 | 约束 |
| --- | --- | --- |
| `images` | 数组 | 长度 0–9；空数组合法，返回 `slots:[]` 且不签发任何槽 |
| `images[].localImageId` | 字符串 | 1–128 字节、非空白、不含 NUL，同批内唯一；客户端本机标识，仅用于把槽对回流，不经服务端持久化为外键 |
| `images[].sizeBytes` | 整数 | 1–20000000（原始上传字节上限，`MAX_INPUT_BYTES`）；声明值同时是该槽的写入上限 |
| `images[].mime` | 枚举 | `image/jpeg`｜`image/png`｜`image/webp`；净化后固定落到 JPEG 或 PNG |
| `images[].replacesImageId` | UUID | 可选；必须指向同草稿、同会话、同 `sourceRevision`、未占用且已关闭/已过期的旧槽，否则冲突 |
| `expectedRevision` | 整数 | 可选；新草稿必须省略，已提交草稿的修订预留必须等于当前 `revision` |

#### 响应 200

```json
{
  "slots": [
    {
      "localImageId": "a",
      "imageId": "0b1c…",
      "expiresAtMs": 1767225600000,
      "uploaded": false,
      "uploadUrl": "/api/v1/apps/alpha/platform/files/0b1c…",
      "formFields": {"uploadGrant": "…"}
    }
  ]
}
```

- `slots` 顺序与请求 `images` 顺序严格一致（服务端按槽 ID 加锁但按输入位置回填）。
- `uploaded:false` 才带 `uploadUrl` 与 `formFields`；`uploadUrl` 是同应用可信 Hub 地址，不得采信 `Host`/转发头。
- `expiresAtMs` 是该槽**当前可用期限**，随阶段收窄、永不被重放延长：
  - 未封存：`expires_at`，即 F1 上传表单截止（签发后 300 秒），只约束「把字节写进暂存」；
  - 已封存：`unbound_until`，即封存时刻 + 60 分钟，约束「绑定到帖子」；此时 `expires_at` 已不再参与判断（`references.rs:237` 的 `bind_in` 只判 `unbound_until`）。
  - 客户端不要自行推算阶段切换，按响应值使用即可。
- 表单凭据是单次写入能力，`204` 只表示「暂存完成」，不是封存、不是审核、不是上传成功的事实。

#### 状态码

| 码 | 条件 |
| --- | --- |
| `200` | 首次签发成功，或同键重放且全部槽仍处于「已封存可复用」状态 |
| `400` | JSON 语法损坏、缺 `Content-Type` 之外的畸形报文 |
| `401` | 无/无效/多值/逗号折叠/错方案/跨应用会话；带 `WWW-Authenticate: Bearer` |
| `403` | 会话有效但主体已无权在该应用写入（现无此分支，保留位） |
| `404` | 应用未绑定/停用、草稿不存在或非本人 |
| `409` | 见下「冲突子类」 |
| `413` | 请求体超过 4096 字节 |
| `415` | 非单个 `application/json` |
| `422` | 字段级输入非法（见下） |
| `429` | 速率限制；带 `Retry-After` 正秒 |
| `503` | 存储/事务不可用，或提交确认未知 |

#### 冲突子类（409）

| 情形 | 码 | `details.kind` |
| --- | --- | --- |
| 同数量超出草稿在用的 9 槽上限 | `conflict` | — |
| `expectedRevision` 与当前版不符、草稿已升版、非本人 | `conflict` | — |
| 动作窗口超期（原开始时间早于 7 天或超前超过 5 分钟） | `request_expired` | — |
| 同键不同输入 / 键被其它动作占用 / 回执与当前状态不符 | `conflict` | — |
| 重放时任一槽已过期或已关闭 | `upload_expired` | — |
| 重放时槽已上传但未完成封存 | `conflict` | `reservation_not_replayable` |

`reservation_not_replayable` 的含义是：写入字节已发生但未被确认为封存代次，客户端应改为调用「完成」而不是重新预留——预留表单凭据不能重发，也不能用新键再预留同一 `localImageId` 来「刷新」。

**422 子类**：`details.issues[]` 按 `images` 零基序号回显，`field:"imageIds"`（与提交共用字段枚举），`reason` 取 `invalid`｜`length`。覆盖：`images` 超过 9 个、`localImageId` 空白/超长/含 NUL/批内重复、`sizeBytes` 为 0 或超上限、`mime` 不在枚举、`replacesImageId` 为 nil、未知字段。

**幂等性**：同 `Idempotency-Key` + 同规范输入 + 有效动作窗 → 复映原回执的槽清单（状态取当前，不回放旧 `expiresAtMs` 语义之外的信息）。同键不同输入 → `409 conflict`。换键重发视为新动作，会再签一批新槽，服务端不建立别名。

**与 F1 的关系**：本路由只调 F1 的**事务签发端口**（`CommunityFiles::issue`），不使用头像专用的 `issue_in`（后者会写 `profile_avatar_managed`）。签发即 `purpose=Community` 的槽，不调用 `bind_in`，因此 F1 的未绑定资格在受理前保持不变。

---

### 2. `POST C/me/drafts/{draftId}/image-reservations/{imageId}/completion`

**用途**：声明该槽的字节已写完，服务端封存、净化并登记精确代次。

**认证**：本人（`O`）+ 动作头（`W`）。非本人、跨草稿、未知 `imageId` 一律 `404`。

**请求**：正文必须是 `{}`（空对象）。带任何成员 → `422 invalid_input`；完全空正文 → `400 bad_request`。

> 与头像的差异是刻意的：头像完成入口要求空正文，社区写入口统一要求 JSON 对象，便于把「没发正文」和「发了错的正文」区分成不同错误。两者都只接受一种形态，不做兼容二选一。

#### 响应 200

```json
{"imageId": "0b1c…", "state": "ready", "expiresAtMs": 1767225900000}
```

- `state` 恒为 `"ready"`，只表示「精确代次已封存且未绑定」。**不是**待审、不是通过、不是已绑定，客户端不得据此显示「已发布」。
- `expiresAtMs` 是收窄后的域截止（`min(原槽截止, F1 未绑定截止)`）。`ready` 不等于可用期延长：F1 未绑定截止从权威封存时刻起算 60 分钟，但域截止可能更早。

#### 状态码

| 码 | 条件 |
| --- | --- |
| `200` | 首次封存成功，或同一代次的重放（状态幂等） |
| `400` | 空正文、畸形报文 |
| `401` | 会话无效 |
| `404` | 未知 `imageId`、非本人、槽已关闭、槽已过期、字节尚未写入 |
| `409` | `upload_expired`（表单截止已过）；`conflict`（已存在不同代次）；`request_expired`（动作窗） |
| `413` | 已写入字节超过声明 `sizeBytes`（上传阶段通常已先被 `413` 拦下） |
| `415` / `422` | 非单个 `application/json` / 正文不是 `{}` |
| `422 media_invalid` | 实际字节与声明格式不符、动画或坏文件、方向/EXIF 处理后无法满足静态图约束 |
| `429` / `503` | 限流 / 存储不可用或提交确认未知 |

**幂等性**：不靠动作键也成立——同槽同代次重复完成返回同一 `expiresAtMs`；不同键的重复调用不产生第二个代次。不同键 + 不同形态仍按状态判定，不新建。

**与 F1 的关系**：封存走 `complete_as(...)`（期望格式由预留声明的 `mime` 决定），封存后只用 F1 的 `community_unbound_until_in` 读取**精确**未绑定截止，不复制该谓词。

---

### 3. `POST C/me/drafts/{draftId}/image-cancellations`

**用途**：批量关闭「仍可关闭」的精确未绑定槽（用户删掉一张配图，或放弃本次配图）。

**认证**：当前应用有效会话（`U`）+ 动作头（`W`）。

#### 请求

```json
{"imageIds": ["0b1c…", "5d7e…"]}
```

| 字段 | 约束 |
| --- | --- |
| `imageIds` | 1–9 个互不相同的 UUID；顺序无关（服务端按 UUID 排序加锁） |

**响应 `200`**：`{"cancelledImageIds": ["0b1c…", "5d7e…"]}`——服务端实际关闭的集合。

#### 状态码

| 码 | 条件 |
| --- | --- |
| `200` | 全部指向同草稿、同会话、未被占用的精确槽；已关闭的槽重复取消同样 `200` |
| `404` | 草稿不存在/非本人 |
| `409` | `conflict`：任一槽已被某待审版占用（不得抢审中的图）、已绑定的公开版、属于其它草稿/会话、`imageIds` 重复或为空、动作窗超期 |
| `413`/`415`/`422` | 报文/媒体类型/字段级非法（同路由 1） |
| `429`/`503` | 限流 / 存储不可用或提交确认未知 |

**为什么被占用的槽返回 `409` 而不是静默跳过**：`cancelledImageIds` 是账目清单，静默跳过会让客户端以为图已撤而实际还在待审，并可能诱发「少一张也算全过」的错觉。整单拒绝，客户端重读草稿状态后重试。

**幂等性**：同键重放返回同一 `cancelledImageIds`；不同键重复取消同一批仍 `200`（已关闭即无操作）。

**与 F1 的关系**：只对「精确未绑定、未释放、未回收」的槽调用 F1 精确取消（`cancel_unbound_in`），**不**用 `bound_post_id IS NULL` 之类自造判据推断可取消性；已绑定代次只能走「下架/删除」路径按稳定引用释放。

---

### 4. `POST C/posts/{postId}/image-grants`

**用途**：按读者与用途签发一次性能力（图票），列出该请求可读的图片与字节地址。

**认证**：`A`，并随 `view` 分级：

| `view` | 依据 |
| --- | --- |
| `public` | 该帖当前公开版；无 `Authorization` 时按游客规则。显式无效/多值/错方案/跨应用会话 → `401`，不降级为游客 |
| `mine` | 本人当前未删除版（含 `pending` 的精确候选） |
| `report` | 当前同应用维护者 + 该帖存在有效案件证据版 + 精确引用仍在保留期 |

#### 请求

```json
{
  "imageIds": ["0b1c…", "5d7e…"],
  "variant": "thumb",
  "view": "public",
  "reportId": "aa11…"
}
```

| 字段 | 约束 |
| --- | --- |
| `imageIds` | 1–9 个互不相同的 UUID；必须全部属于该帖该版的有序媒体，不允许部分命中 |
| `variant` | `thumb`｜`full` |
| `view` | `public`｜`mine`｜`report` |
| `reportId` | 仅 `view:"report"` 时必填；其它 `view` 带此项 `422` |

#### 响应 201

```json
{
  "token": "…",
  "expiresAtMs": 1767225690000,
  "images": [
    {"imageId": "0b1c…", "url": "/api/v1/apps/alpha/precision-speed/community/images/0b1c…/thumb"}
  ]
}
```

- `token` 是不透明能力位，只在响应体出现一次（服务端只存摘要与截止）；有效期从**数据库签发时刻**起 300 秒，等同或超过截止不再授权。
- `images[]` 只含本次真正可读的项；任一 `imageId` 不满足依据 → 整单 `404`（不做部分签发，避免「少一张也算可读」）。
- `url` 由服务端按已登记应用键拼装，不含主机名、不采信 `Host`/转发头；客户端用它做 `wx.downloadFile` 的地址并自带 `Authorization`。

#### 状态码

| 码 | 条件 |
| --- | --- |
| `201` | 已提交签发 |
| `400` | 畸形报文 |
| `401` | `view:"mine"`/`"report"` 缺会话或会话无效；`view:"public"` 带了无效会话 |
| `403` | 可披露的「非维护者申请案件图」以外的自身拒绝（现状用 `404`，见下） |
| `404` | 应用/帖子不可见、`view` 依据不足（非本人、非公开、无有效案件证据、证据版已超保留期）、任一 `imageId` 不属于该版、票据依据不足；**合法但非维护者申请案件图同样 `404`**，不用 `403` 暴露资源存在 |
| `409` | 动作键或查询参数冲突（本路由不带 `W`，保留位） |
| `415`/`422` | 媒体类型/字段级非法（`view`/`variant` 枚举、`imageIds` 重复或为空、`reportId` 用错分支） |
| `429` | 限流；带 `Retry-After` |
| `503` | 存储/数据库不可用（不签发） |

**幂等性**：本路由不带动作头，每次调用都是新签发（旧票不被撤销也不延期）；重复调用得到新票，`imageIds` 与 `variant` 相同的票可共存。

**与 B3 4.3 的关系**：本路由是 4.3 唯一入口。依据必须在**签发时**复核一次（谁的版、哪一版、是否精确绑定/精确候选），字节端点**再复核一次**；任何新读都不得因为「已有 S1 事实」或「已公开标记」而省略复核。

---

### 5. `GET C/images/{imageId}/{variant}`

**用途**：按图票取字节。

**认证**：`T`——恰好一个 `Authorization: Bearer <图票>`。会话 Bearer 不作数，其它凭据方案 `401`（空体、无 `WWW-Authenticate`，不构成挑战，避免客户端反复试探）。

**请求**：无正文、无查询参数、无 `Range`。

#### 响应 200

| 项 | 值 |
| --- | --- |
| 正文 | 净化后的精确代次字节（`thumb` ≤512 KiB / `full` ≤5 MiB） |
| `Content-Type` | `image/jpeg`｜`image/png`（以净化产物为准，不以下载原始 `mime` 为准） |
| `X-Content-Type-Options` | `nosniff` |
| `Cache-Control` | `private, no-store` |
| 重定向 | 无 |

#### 状态码

| 码 | 条件 |
| --- | --- |
| `200` | 票有效、精确绑定/候选仍成立、代次字节与登记摘要一致 |
| `400` | 带查询参数、带正文、带 `Content-Encoding`、畸形变体段 |
| `401` | 缺失/多值/错方案/畸形票（空体） |
| `404` | 票过期或已撤销、票与图不匹配、帖子已不可见/已删/已下架、精确引用失权、对象不存在、内容摘要不符（**空体、无挑战**） |
| `405` | 非 `GET`/`HEAD`；带 `Allow: GET`（不支持 `HEAD`） |
| `416` | 带 `Range` 且读者本来有权（无权仍按 `404`，不暴露存在性） |
| `503` | 依赖或对象暂时不可读（**空体**）；失权优先于磁盘失败 |

**幂等性**：天然只读；同一票可重复取同一字节直到截止，票不在使用中续期。

**与 4.3 的关系**：读前后各开一次只读一致快照复核（票、帖子、会话、精确 F1 已绑定变体/精确候选），**只在两次快照之间读对象**，不跨 I/O 持库锁；最终复核后到首字节之间仍可能发生撤销，这一段不承诺追回已授权字节。

---

### 共用：`PUT`/`POST /api/v1/apps/{app}/platform/files/{uploadId}`

沿用 F1 原合同，不因社区新增字段：

- 单个 `multipart/form-data`，`uploadGrant` 字段**在前**、唯一 `file` 字段**在后**；除表单凭据外还要带同应用会话 Bearer（`U`）。
- 其它字段、缺字段、顺序颠倒、多字段 → `422`；表单凭据无效/过期/槽不属于该应用 → `404`；封存冲突 `409`；超过声明 `sizeBytes` 或报文上限 → `413`；坏图片/超限解码 → `422`；不可用或结果不明 → `503`；成功 `204`（仅暂存完成）。

服务端返回的 `uploadUrl` 已指向 `/api/v1/apps/{app}/platform/files/{uploadId}`；客户端不得自行拼接域名，只校验路径含 `/platform/files/` 这一段前缀，也不得把 `uploadGrant` 记入持久缓存。

## DTO 形状

### `CreatePost.imageIds` 的精确形状

```json
{
  "draftId": "d-8f2…",
  "category": "networkExperience",
  "title": "…",
  "body": "…",
  "topics": [{"name": "机场测速"}],
  "imageIds": ["0b1c…", "5d7e…"]
}
```

| 项 | 规定 |
| --- | --- |
| 元素 | 预留接口返回的 `imageId`（F1 槽 ID）。**不是** `localImageId`、不是槽位序号、不是 COS 对象 ID |
| 数量 | 0–9（`MAX_IMAGES`）；超过 → `422 invalid_input`，`field:"imageIds"`，`reason:"length"` |
| 唯一性 | 元素必须互不相同；重复 → `422 invalid_input`，`index` 指向重复出现的位置，`reason:"invalid"` |
| 顺序 | 有意义：数组顺序即展示顺序，索引 0 是封面（`coverImageId`）；服务端按位置持久化，不重排 |
| 空数组 | 明确「本版没有配图」；首提与 `[]` 等价，修订里 `[]` 表示清图 |
| 省略 | 首提 = 无配图；修订 = 继承当前版媒体，不重新绑定、不重新送审 |
| 归属 | 每个 `imageId` 必须属于**同一 `draftId`**、同一作者、同一会话的预留，且已 `ready`（已封存代次） |
| `sourceRevision` | 首提预留的 `expectedRevision` 必须为空；修订预留必须等于被修订的当前 `revision`。跨绑 → `422 invalid_input`（`reason:"invalid"`，不区分「不存在」与「不是你的」，两者对客户端不可分辨） |
| 与 `draft_id` 的关系 | 预留只在本草稿内可消费；同一 `imageId` 不能在另一草稿或另一帖子里使用；一旦被某版受理（`occupied`），本版之外的取消与复用一律 `409` |
| 与 `scoreReport` | 两个富字段同时提供仍按既有顺序逐条回显 `unsupported`（B4 未交付）；交付本契约后 `imageIds` 不再返回 `not_implemented`，`scoreReport` 保持 |

### 与既有 DTO 的差异（交付时必须同步）

| DTO | 现状 | 本契约要求 |
| --- | --- | --- |
| `Submission.state` / `AuthorSummary.state` / `PostState` | 只有 `published｜rejected｜reviewUnavailable｜takenDown` | 增加 `pending`（仅配图帖会出现；纯文字永不出现） |
| `PostSummary` | 无媒体字段 | 增加 `imageCount:int`（可为 0）与 `coverImageId:string?`（仅 `imageCount>0`） |
| `PostDetail` | 无媒体字段 | 增加有序 `imageIds:string[]`（当前公开版，最多 9） |
| `AuthorDetail` | 非下架版给正文与 `issues?` | 待审/失败版给该版 `imageIds`（偶数下架则仍只有五字段摘要） |
| `CreatePost.imageIds` | `Provided`（只记录「提供过」） | 变为 `Option<Vec<Uuid>>`，语义如上 |
| `RevisePost.imageIds` | `Provided` | 同上，但区分「省略=继承」「`[]`=清空」 |

DTO 仍是 camelCase、无 `ok/data` 外壳、`deny_unknown_fields`、严格类型。新增字段一律为增量（客户端允许新增兼容字段），不引入版本号或别名路径。

### 错误信封与 `code` 归一化

成功响应无外壳；失败统一 `{code, message, details}`（无安全细节时 `details:null`），`Cache-Control: no-store`，可信 `x-request-id`。`code` 与 `src/middleware/api_errors.rs` 的归一化表一致，本契约只新增一个码：

| 状态 | `code` | 何时用 |
| --- | --- | --- |
| `400` | `bad_request` | JSON 语法、查询编码、畸形报文 |
| `401` | `unauthorized` | 会话/票据无效；会话场景带 `WWW-Authenticate: Bearer`，字节端点不带 |
| `403` | `forbidden` | 仅可披露的角色/自举报拒绝 |
| `404` | `not_found` | 应用未绑定、资源不可见、依据不足、字节不存在（空体） |
| `405` | `method_not_allowed` | 方法不支持（带 `Allow`） |
| `409` | `conflict` | 状态冲突；`details.kind` 现仅 `submission_superseded`｜`action_unattributed`｜`reservation_not_replayable` |
| `409` | `request_expired` | 动作窗超期 |
| `409` | `upload_expired` | **新增**：槽/表单/未绑定截止已过，须重新预留 |
| `413` | `payload_too_large` | 报文或上传字节超限 |
| `415` | `unsupported_media_type` | `Content-Type` 不符 |
| `422` | `invalid_input` | 字段级非法；`details.issues=[{field,index?,reason}]` |
| `422` | `media_invalid` | 图片自身不合格（格式/动画/坏文件） |
| `422` | `content_rejected` | 文字或图片审核拒绝；`details.issues` 带零基 `index` |
| `422` | `not_implemented` | 仅 `scoreReport` 等仍未交付的能力 |
| `429` | `too_many_requests` | 带正秒 `Retry-After` |
| `503` | `service_unavailable` | 依赖不可用；审核归因明确时 `details:{kind:"review_unavailable",issues}` |

`details.issues[].reason` 仍是固定枚举 `invalid｜unsupported｜length｜rejected｜unavailable`。**不**透出提供方原文、对象键、trace、摘要或内部 UUID（除 `imageIds` 本身，它是客户端自己的 ID）。

## 状态机

只在必要处新增状态，其余复用 R7。

```text
（草稿，无帖行）
   │ POST /posts （imageIds 非空，文字与我们的话题都过审）
   ▼
media_pending_v1  ──全组通过（唯一收敛事务）──► published
   │                                              ▲
   │ 明确拒绝（risky/review）                      │
   ├──────────────► rejected                      │
   │ 超时/unknown/unclear/依赖不可读               │
   ├──────────────► reviewUnavailable             │
   │ 本人删除 / 修订升版 / 维护者下架               │
   └──────────────► deleted / takenDown ───────────┘（不可逆）
```

1. **帖子进入什么状态。** 带图帖子受理成功后是 `media_pending_v1`（wire `pending`）：帖行属于当版、`publishedAtMs` 为空、所有计数为 0、`review_fields` 为空数组（不是 `pending` 字面，避免与历史禁令冲突），并与该版的 B3 候选（工作版本 ID + 有序槽/代次/M1 绑定映射 + 绝对业务截止）一一对应。**同一事务**写入：R7 版本回执、B2 已审核话题快照、每图一条 M1 精确尝试、候选与其组封。任一失败整笔回滚，不返回 `202`。

2. **图片审核期间对其他人可见吗。** 不可见。列表、公开详情、话题聚合与计数、回复可见性一律看不到这一版（等同不存在，`404` 或从页里消失）。作者本人可通过 `GET /me/posts/{postId}` 看到 `state:"pending"` 与**该版自己的** `imageIds`，并用 `view:"mine"` 图票取净化候选预览；预览只对本人生效，他人拿 `view:"mine"` 一律 `404`。

3. **全部通过后怎么转公开。** 由独立的收敛事务（不是回调、不是读路径、不是请求路径）判定「当版、原会话仍活、全组每条尝试都 `accepted/pass`、每条 F1 证据仍是精确未绑定代次、话题快照仍在、全批最早截止仍未到」；全部成立才在**一个**事务里：绑定每条稳定引用 → `pending → published` 并写 `publishedAtMs` → 逐图确认 M1 发布标记 → 按已审核选择链接 B2 并加计数 → 写一条 S1 最小事实。任何一项失败整笔回滚，帖子保持 `pending`（可重试）或按第 4 条终止。

4. **任一失败怎么回退。** 不做「部分公开」，也不降级成文字帖：
   - 明确拒绝（`risky`/`review` 等已规范化确定结果）→ 整版 `rejected`，`details.issues[]` 用 `field:"imageIds"`、零基 `index` 指向安全图序、`reason:"rejected"`；已通过的其它图不公开、不产生绑定。
   - 超时、平台未知、`unclear`、依赖读不到权威 → 整版 `reviewUnavailable`，同形状但 `reason:"unavailable"`；作者可按 R7 重提（原样重提或修订），重提不继承旧 pass。
   - 换版、删除、下架、注销 → 同一事务撤该版精确 M1 尝试、按稳定引用释放 F1、解 B2 链接、清快照；已绑定的引用只在下架/删除路径释放，并须先取下架/案件锁再释放（有效案件保留证据版）。
   - 公开之后才到的冲突只留台账/告警，**不倒转**已公开，也不重发通知。

5. **为什么不再加状态。** 任何更细的中间态（「审核中」「部分通过」「待发布」）都会成为第二份发布资格缓存：读路径要么据此提前暴露，要么据此拒绝本该公开的版。当前集合能表达的差异只有「还没结论」（`pending`）、「有结论但不公开」（两种失败）、「公开」（`published`）、「公开后不可见」（`takenDown`）、「不存在」（`deleted`），已足够。

## 与既有模块的关系

- **F1（私有文件/封存/引用）**：本契约只经 F1 端口，不复制其 SQL。
  - 预留/完成：`CommunityFiles::issue`（事务签发，`purpose=Community`）→ `complete_as`（封存）→ `community_unsealed_until_in` / `community_unbound_until_in`（精确截止）。
  - 受理：只用 `unbound_until_ms` 得到精确未绑定截止；**此时不调用 `bind_in`**，因为「先绑定再送审」会让 `UNBOUND_FULL` 失败，那是 4.2 裁定的硬点。
  - 公开：绑定前用 `lock_community_review_evidence_in`（其 SQL 即 `EXACT + UNBOUND_FULL`，并复核原会话与槽/代次锁）取证，再由 `bind_in` 在自己的锁序里重判原未绑定截止；绑定之后不得再跑未绑定谓词来「证明自己成功」。
  - 取消：只对精确未绑定槽调用 F1 精确取消；已绑定代次按稳定引用释放。
  - **域不自己判 `UNBOUND_FULL`**，也不把「已封存可用」当成「可公开」。

- **M1（微信图片审核）**：受理时为每图登记一条固定用途/场景 3 的精确尝试（`stage_forum_in`，attempt 唯一），组封把「帖、版、作者、会话、工作版本、截止、有序 attempt/槽/代次/摘要/长度/格式」绑在一起。领取、发送意图、取图与判定全部由平台持有；域不得经通用扫送路径绕行，也不得缓存 `pass` 当第二份发布资格。`202` 只表示「受理已提交」，不代表判定。

- **B2（话题）**：受理事务保存**本次已审核**的有序规范选择快照（含显式空集）；公开事务按该快照链接并加计数，末图时不再重跑规范化、不新建快照；失败/换版/删除同事务解链接与清快照。

- **S1（订阅事实）**：只随公开事务写一条不可变事实（应用、帖、版、已核作者、语义、业务发生毫秒）；业务时刻向下取整到秒，不等于物理提交时刻。消费方不得据此判断「此刻仍公开」。

- **B3 4.3 字节授权怎么落**：
  1. **签发即授权**：`view` 三级依据在签发时复核（公开版 / 本人当前版含待审精确候选 / 维护者+有效案件证据版），任何新读都重新复核。
  2. **票而非会话**：字节端点只认票，避免把会话 Bearer 交给 `<image>`/下载链路，也让「同一会话的地图、跨应用会话、已撤销会话」不成为隐性旁路。
  3. **不提前绑**：本人待审预览读的是**未绑定**净化代次，通过「限域未绑定净化读」证明（票绑定精确槽/代次/作者/会话、未绑定、未过期），**不是**通过提前 `bind_in` 换来可读性；若两仓合同要求「作者可读净化候选」，这正是 4.3 要求的单独证明。
  4. **案件只认证据版**：`view:"report"` 只对有效维护授权 + 该帖实际举报的证据版 + 保留期内的精确引用成立，不用回复举报、旧授权或当前帖版猜测。

- **R7（动作、回执、版本）**：预留、完成、取消各自独立键域，摘要绑定规范输入、原会话与前置版本；提交仍用 `submit` 键域（首提与重提共用），同版待审重放 `202`，已公开同版重放 `200`，升版 `409 submission_superseded`，旧回执无版 `409 action_unattributed`。

- **平台私有上传**：共用 F1 上传入口（`/platform/files`，不在社区根下），不新增字节写路由；社区只负责签发与消费。

## 契约与现有候选实现的差异（实现时须对齐，本文不改代码）

工作树里已有未注册的 B3 候选（`src/miniapps/precision_speed/community/media/*` 以 `#[path]` 挂进 `workflow.rs` 且 `dead_code` 放行）。下列差异是「契约已定、候选需要收口」的地方，不是本文的结论变化：

| 项 | 契约 | 候选现状 | 处理 |
| --- | --- | --- | --- |
| 冲突码粒度 | 输入非法 `422 invalid_input`（带 `index`/`reason`）；状态冲突才 `409` | `ImageInput::new`/`DraftSource::validate` 把空 `localImageId`、超长、坏 `mime`、`bytes` 越界、nil `replaces` 一律映射成 `409` | 拆成 `422` 与 `409` 两个出口 |
| 槽到期语义 | `409 upload_expired` | 统一 `409 conflict` | 加 `upload_expired` 码 |
| 重放不可复用 | `409 conflict` + `details.kind="reservation_not_replayable"` | `Reservations::NotReplayable` 无对应投影 | 加投影 |
| 未知/异主槽 | `404`（完成/取消）或 `422`（提交体字段），不泄漏存在性 | `DraftLock::by_id` 返回 `Conflict`，`issue` 部分路径返回 `Error::Storage`（会落 `503`） | 统一为隐藏式 `404`/`422`，不报 `503` |
| 完成入口正文 | 必须是 `{}` | 尚无 HTTP 层 | 按契约实现 |
| `PostState` | 需含 `pending` | 只有四个终态 | 新增枚举值并只在配图待审投影 |
| 读投影 | `imageCount`/`coverImageId`/`imageIds` | 未交付 | 与前端同批 |
| 取图 | grant + bytes 两步、300 秒票 | 仅隔离候选实现过（HTTP 未挂标准装配） | 按契约注册 |

## 裁定（2026-12-02，协调者依据现有代码与产品边界）

前述「未决事项」按下列裁定收敛。裁定依据以本仓 `src/platform/storage/sealing/` 的实际 SQL 为准，不改 F1/M1 谓词。

### 1. 域就绪预算：取封存后的 `unbound_until`，不是 5 分钟

候选把域截止压到 `min(上传表单 expires_at, unbound_until)`，但这两个期限管的是不同阶段，取较早者是错的：

| 阶段 | 权威约束 | 代码 |
| --- | --- | --- |
| 预留 → 写字节 → 封存 | 槽的 `expires_at`（预留后 300 秒） | `sealing.rs:170, 296, 549`；`references.rs:86` 的 `community_unsealed_until_in` |
| 封存后 → 绑定 / 公开 | 代次的 `unbound_until`（封存时刻 + 60 分钟），**不再读 `expires_at`** | `sealing.rs:444` 写 `unbound_until`；`references.rs:237` 的 `bind_in` 只判 `unbound_until > now` |

封存完成意味着图片已落在私有盘且带精确代次，上传窗口对它不再有意义。因此：

- 域就绪截止 `Dᵢ = unbound_until`，经由**已存在**的 `community_unbound_until_in`（`references.rs:43–76`，判 `EXACT + UNBOUND_FULL + unbound_until > now`）读取，不走 `community_unsealed_until_in`。
- 只有「尚未封存」的槽才受 300 秒上传截止约束；此时它本来就不能出现在 `CreatePost.imageIds` 里（契约要求 `state == ready`）。
- 由此整版预算从封存时刻起是 **60 分钟**，容得下九图三批送审（35 分钟尝试窗 / 40 分钟票据）、微信取图与回调、以及最终收敛锁等待。不需要新增独立预算，也不需要 F1 所有者给新端口。
- 仍保守的地方：整版上限取各槽 `unbound_until` 的最早值与当版业务截止 `B` 的较小者；分次预留时最早那张图先到期，后补的图不能延长它。

### 2. 图票有效期：300 秒，不设读取次数上限

90 秒在弱网下拉 9 张 `full`（单张 ≤5 MiB）会超时。改为 **300 秒**，与槽的上传窗同量级，仍是短时能力位而不是会话替换。

不设每票读取次数上限：票只授予调用者本来就有权读的图，重复读幂等且无副作用，限次既不增强安全也不改善公平。真正需要限制的是签发频率，由该路由的限流负责（`429` + `Retry-After`）。

前端失败路径：票过期或图不可读时返回 `404`，客户端重新申请一次 grant；仍失败才向用户显示「图片加载失败」。

### 3. `view:"mine"` 不覆盖已下架版

下架帖的配图**不**向作者提供：

- `AuthorDetail` 对下架版已经只返回五字段摘要，不返回 `imageIds`，作者手上没有可用的 `imageId`；
- 下架帖的图片是处置案件里的证据，让作者自助取回等于允许把被处置内容重新分发出去；
- 申诉走维护案件流程，不是作者自助读图。

`view:"mine"` 因此定义为「本人当前未删除、未下架的版本」。已下架、已删除、审核失败版一律 `404`，不做部分返回。

### 4. OpenSpec 变更：实现前先建

按工程规则，本契约对应客户端可观察的 API 行为变更，实现开工前须在 `openspec/changes/` 建提案、规格增量与验收场景，活动 `add-precision-speed-community` 已覆盖大部分文字社区，缺 4.3 取图授权与新错误码。契约本身保持为设计输入，不作为已交付行为的依据。

## 原始未决事项（保留以供追溯）

1. ~~**域就绪预算**~~ → 已裁定：取封存后的 `unbound_until`，见「裁定」节第 1 条。原文： 候选把域截止压到 F1 原上传表单截止（预留后 300 秒）与 F1 未绑定截止（封存后 60 分钟）的较早值，因此「预留 → 写好字节 → 完成 → 提交带图帖 → 九图全部审核完 → 收敛公开」必须在**最早那张图的 5 分钟**内走完，否则整版 `reviewUnavailable`。九图分 3 批送审（现网批大小 4）再加回调与收敛，5 分钟实际不够。需要明确选一条：
   - 批准一个独立的域就绪预算（例如把域截止与未绑定截止解耦），并由 F1/M1 所有者给出可证明的端口；或
   - 接受 5 分钟上限，并在受理时按剩余预算预拒，前端把「配图必须在 5 分钟内提交」写成产品约束。

2. ~~**图票有效期**~~ → 已裁定 300 秒且不限次数，见「裁定」节第 2 条。原文： 候选按 90 秒实现；弱网下 `wx.downloadFile` 拉 9 张 `full` 可能超时。需要产品确认「失败即重取票」的前端兜底是否可接受，还是延长到 5 分钟并加每票读取次数上限。

3. ~~**下架版作者自取**~~ → 已裁定不提供，见「裁定」节第 3 条。原文： 契约写「本人当前未删除版」；下架帖的配图是否仍让作者自己取（用于申诉/修改），需要产品定。默认取「不提供」（与 `AuthorDetail` 下架仅五字段一致）。

4. ~~**OpenSpec 变更**~~ → 已裁定实现前先建，见「裁定」节第 4 条。原文： 本契约对应一次 API 行为变更，按工程规则实现前需在 `openspec/changes/<name>/` 建提案、规格增量与验收场景（活动 `add-precision-speed-community` 已含大部分，缺 4.3/取图与新码）。本文只做契约，不代建。

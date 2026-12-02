# Design

## Context

分页游标此前有两套实现：社区套用 `CursorKey` 做 HMAC，把读者与应用混进 MAC；成绩套用独立的 `encode_cursor`/`decode_cursor`，以用途域字节串区分本人列表与榜单，键按应用派生。两套都依赖部署秘密，社区那套还是启动硬依赖。已核实 6 个入口的授权全在 SQL：公开列表与话题按 `app_id`，本人帖子与本人成绩按 `owner_id`，举报列表先过 `Maintainer::require_in`。游标签名不承担任何授权职责。

## Goals / Non-Goals

- Goals：一套编解码、零秘密、保留正确翻页所需的全部信息。
- Non-Goals：不改 SQL 过滤、不改 `Maintainer::require_in`、不提供旧签发游标的兼容路径。

## Decisions

### 1. 共用泛型 `Cursor<S, P>`，不抽象 trait

`Cursor { scope: S, after: P }` 用 `serde_json` → Base64url（无填充）编码，解码后把 `scope` 按序列化形态与当前列表比对。`encode` 只要求 `Serialize`，`decode` 只要求 `DeserializeOwned`，两端各自约束。社区以 `PageScope` 为作用域、`Snapshot { as_of_ms, position }` 为负载；成绩以私有 `CursorScope { Own, Leaderboard }` 为作用域、各游标结构为负载。不引入 trait：只有两个调用方，泛型结构已足够。

### 2. 作用域按序列化形态比较

`serde_json::to_value(&cursor.scope) == serde_json::to_value(scope)`。这样 `PageScope` 变体含 `Option<Category>`、`Uuid` 等字段时不必手写 `PartialEq` 或维护比较逻辑；载荷结构演进也不影响比对。

### 3. 失败分两类，各自映射

`CursorError::Invalid`（超长、Base64/JSON 损坏、作用域不符）在社区映射为 `Error::CursorInvalid` → `422 cursor_invalid`，在成绩映射为 `Failure::InvalidInput` → `422 invalid_input`，与两套原有的对外错误码一致。`CursorError::Unencodable`（游标类型自身无法序列化）映射为存储/不可用错误，不归咎于调用方输入。

### 4. 读者与应用绑定随 MAC 一起删除

旧 MAC 把 `viewer.app` 与 `viewer.user` 混入签名，效果是「换读者或换应用重放返回 422」。去掉签名后这两项没有可校验的载体。它们本来也不承担授权：换读者重放只是以新读者的可见性从同一位置续翻，换应用重放由 SQL 的 `app_id` 过滤决定结果（话题不存在时返回 `UnknownTopic`）。测试改为断言「各自可见范围内、不含他方数据」。

### 5. 快照校验留在社区侧

`0 ≤ as_of_ms ≤ now`、`now − as_of_ms < TTL_MS`、`0 ≤ position.ms ≤ as_of_ms` 三项只在社区 `PageScope::scan` 里做，因为只有社区游标携带 `as_of_ms`。成绩列表的快照由各自的读取路径（`ReadAuthority`/`Snapshot`）保证，游标只承载位置。

### 6. 部署秘密简化为裸 UUID

`MINIAPP_RESULTS_DEPLOYMENT_SECRET` 曾接受「UUID:游标键」两段格式。游标键消失后只剩 UUID，`split_once(':')` 分支删除；写成两段格式视为非法 UUID 拒启，不保留解析兼容。

## Risks / Trade-offs

- 客户端可能持有旧版签发游标：新版解码失败返回 `422`，与既有「游标无效从首屏重读」约定一致，无需额外迁移。
- 明文游标可被读出结构：负载只有作用域、时间戳与行位置 ID，不含主体、设备或内部键，不增加泄露面。

## Migration Plan

部署侧删除 `MINIAPP_COMMUNITY_CURSOR_KEY` 与配置中的 `community_cursor_key_env`；把 `MINIAPP_RESULTS_DEPLOYMENT_SECRET` 改为纯 UUID 后重启。配置里残留旧键会被预检以「平台设置格式无效」拒绝。

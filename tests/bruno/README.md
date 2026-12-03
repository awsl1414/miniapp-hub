# Bruno 接口测试

从仓库根目录运行。先按 [验证环境](../README.md) 注入专用回环 PostgreSQL 的 `TEST_DATABASE_URL`，并确保 `bru` 和 Python 3 在 `PATH` 上。

```sh
python3 tests/bruno/run.py all
```

也可以将 `all` 替换为下表的单套名称。各示例进程绑定 `127.0.0.1`，使用系统分配的端口；运行器仅接受示例返回的回环地址，不读取外部 `baseUrl`。每套单独建 schema 并在 TERM 后等待清理，社区文字与维护分别初始化；不复用一次性登录码或合成会话。

| 套件 | 示例 | 请求数 | 验证面 |
| --- | --- | ---: | --- |
| `sessions` | `bruno_sessions` | 24 | 健康、就绪、两应用签发和撤销、跨应用隔离、错误与头；合成身份使用相同的 OpenID。 |
| `callback` | `bruno_wechat_callback` | 5 | 合成握手、签名拒绝、接收和重复确认、停用应用。 |
| `privacy` | `bruno_profile_privacy` | 60 | `/me/profile-data` 本人副本和确认擦除、手机号、F1 头像上传、审核登记和候选隔离。 |
| `files` | `bruno_private_files` | 7 | 正常、错应用、错字段、超限、封存冲突和写入暂时失败。 |
| `text` | `bruno_precision_speed_community` | 28 | 游客和作者视图、跨应用会话、审核失败、重提、回复、删除、会话撤销、旧路径不可达，以及 `imageIds` 形状错误与 `scoreReport` 引用不存在的成绩按字段拒绝。 |
| `moderation` | `bruno_precision_speed_community` | 22 | 标准路由上的举报、队列、详情、下架、重放与跨应用拒绝；维护角色由合成 `precision_speed_community_moderation_maintainers` 行提供。 |
| `topics` | `bruno_precision_speed_community` | 10 | 话题提交、搜索、聚合、删除、坏凭据与非法查询；聚合仅缺凭据时按游客读取。 |
| `candidates` | `bruno_precision_speed_candidates` | 13 | 匿名与两应用候选、参数拒绝（含退役键、重复键、坏编码与开发者工具追加键）、无节点、独立应用配额及安全响应头。当前只断言失败码、响应头和脱敏，不覆盖 `200` 候选正文。 |
| `public-egress` | `bruno_precision_speed_public_egress` | 6 | 合成覆盖反代下的公网出口自查：`200 {"ipAddress":"…"}`、HEAD 无正文、参数拒绝、配额与两应用隔离；无需会话，只保存计数。 |
| `demo-b` | `bruno_demo_b` | 24 | 测试靶子的 CRUD 闭环：登录、空列表、创建、列表、单条、逐字段更新、删除与删除后 `404`；以及 `401`、非 UUID 的 `404`、未知字段／空 PATCH／超长标题／多余查询键的 `422`、`415`，和同产品跨应用、其他产品应用键与未登记应用的隔离。 |

请求数与 [`run.py`](run.py) 的 `SUITES` 逐项一致，运行器在用例增减但预期计数未同步时直接失败。`candidates` 的 `200` 与健康／计量链路由隔离 Rust 用例覆盖（`tests/precision_speed_candidate_chain.rs`），不在 Bruno 中断言。上表请求数适用于当前 `dev`。

全量包含一次冒烟；各套件的期望请求数由 [`run.py`](run.py) 校验。运行器保留 `--noproxy`、`--bail`、`--reporter-skip-all-headers` 和 `--reporter-skip-body`。即使 Bruno 返回成功，只要请求重复、漏跑、跳过或断言未通过，运行器仍失败。保留的 `target/bruno/<套件>-summary.json` 只含套件名和计数；原始 stdout/stderr 不转存，原始 JSON 和 F1 临时环境文件只存在于本轮私有临时目录，退出后删除。强杀后不上传临时文件，按 [验证环境](../README.md) 回收一次性实例。

请求结构按套件查对应的 OpenAPI：`sessions`、`privacy`、`files`、`candidates`、`text`、`moderation`、`demo-b` 查[标准客户端契约](../../docs/api/openapi.json)，`callback` 查[微信服务间回调契约](../../docs/api/openapi-service.json)。`moderation` 打的是 `/precision-speed/community/reports**` 标准路由，旧 `/test-community-cases/**` 夹具前缀已退役。Loco 探针和内部审核取图不在两册中。各套件按 OpenSpec 验收场景断言业务行为；事务、迁移、并发和受控依赖由 Rust 用例覆盖。不会调用真实微信或验证小程序真机。

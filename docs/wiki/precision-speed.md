# Precision Speed 使用与维护

[返回功能索引](README.md)

## 匿名选站

供测速客户端在用户主动开始一轮时获取候选，不要求登录。标准 `start` 有 `GET /api/v1/apps/{app}/speed-test-candidates`；应用要登记且启用，并显式配置 `capabilities.speed_test_candidates: true`，默认关闭。成功最多返回三条同版、已准入且健康的候选。手机直接连接获准节点，Hub 不代理字节、不存本轮历史、不授予成绩资格。[入口与配置](../miniapps/precision-speed/ingress.md) · [测速主规格](../../openspec/specs/precision-speed-testing/spec.md)

在 [R0 专库](local.md#postgresql-与隔离验证)运行 `python3 tests/bruno/run.py candidates`。夹具先建合成目录、准入与健康状态；[匿名请求范例](../../tests/bruno/miniapps/precision-speed/candidates/get-candidates-a.bru) 的入口为 `GET /api/v1/apps/candidate-a/speed-test-candidates`。预期 200、`no-store` 和服务端请求 ID；不要访问响应中的 `.invalid` 节点。仅开启配置而未准备目录和合格节点时，不会返回示例地址。

- 404 核应用和能力开关；422 核 [OpenAPI](../api/openapi.json) 中查询参数，去掉重复键、未知键和错误值，不发送客户端 IP。
- 429 按 `Retry-After` 等待；配额和目录查询预算见 `settings.platform.speed_test_candidates`。503 既可能无节点也可能目录读失败或超时；查目录版本、当前审批及健康和数据库，不用硬编码地址或旧云补站。
- 临时停服务可关闭该应用的候选能力并重启；如只撤一个节点，由授权维护者核对当前指纹后停用或撤销准入。真实可用性还需节点运营方许可、合法域名、实际健康驱动及双端真机证据；候选回环合同不代表正式测速。

## 目录更新与回退

目录维护者可用 `precision_speed_import` 补导固定源 `CN.csv`，用 `precision_speed_rollback` 切回已保留内容版本。`precision_speed_sync` 按 `settings.precision_speed_catalog.sync_enabled` 执行固定源联网同步，默认关闭、无自动调度；导入、同步与回退均不批准节点、不探测目录中的测速 URL。[任务参数、来源要求和恢复](../miniapps/precision-speed/catalog.md#任务和恢复)

```sh
cargo test --locked --test precision_speed_catalog_sync real_cli_lists_tasks_and_runs_offline_without_platform_startup -- --exact
```

R0 夹具演练默认跳过联网、导入合成 CSV 并按首次输出版本回退。日常操作先记录来源提交、散列和成功版本；补导不联网验证来源，不能任意换 CSV。失败或冲突先读当前 head，不重放旧发布；要回退，先关闭同步并等待在途同步任务结束，按保留版本切指针。回退不还原准入和健康，已撤销节点不会复活。未批准或过期时保持无候选。批准与健康端口见[目录技术说明](../miniapps/precision-speed/catalog.md#h2c批准停用和健康)，不把内部端口写成可自行开通的运维 CLI。

## 离线 IP 归属

用于可选的粗粒度选站。默认 `ingress: unknown`，没有可信来源，不推断。运行方先按 [XDB 准备步骤](../miniapps/precision-speed/ip-region.md#准备加载和回退)从已审核构件核对双栈文件与散列，再设置 `settings.platform.speed_test_candidates.xdb_directory`，选择与实际网络一致的 `direct` 或 `proxy`，按[入口要求](../miniapps/precision-speed/ingress.md#配置与转发边界)核对直连/代理边界。客户端经用户同意才传 `use_ip_hint=true`，不传 IP；明确开启系统代理时不查询。示例见[带同意的合成请求](../../tests/bruno/miniapps/precision-speed/candidates/get-candidates-b.bru)，它不验证真实公网归属。

```sh
cargo test --locked --lib miniapps::precision_speed::ip_region
```

此命令从合成记录构件验证双栈、坏/缺文件和无提示兜底。坏文件或超预算时走通用排序；不回退在线查 IP，不改变准入。排错先看 XDB 文件名、散列、读取权限和本地临时空间，再看入口是否提供可信来源；不要把地址或来源头写入业务日志。要禁用，把入口设回 `unknown` 并移除代理列表和可选目录后重启；要回退构件，用已审核的完整双栈版本重启，不混搭文件。生产另验数据许可、可信代理及绕过路径、日志脱敏，不能将粗提示当用户实际位置。

## 受控文字社区与举报

仅供开发、测试和受控维护演练。标准 Loco Hooks 不实例化社区，只有预注入社区的进程才挂载 `/api/v1/apps/{app}/community`；没有用于标准启动的 YAML 开关。OpenAPI 展示的是受控合同。夹具注入合成应用、会话、文字判定及维护角色，**不代表已接微信 T1 或正式维护授权**。

1. 准备 [R0 专库](local.md#postgresql-与隔离验证)，运行 `python3 tests/bruno/run.py text`。跟随夹具游客读帖、合成登录、作者发帖和查草稿、回复、删帖的顺序。公开视图只见公开内容，私有状态从本人入口读取。
2. 另跑 `python3 tests/bruno/run.py moderation`；由合成作者创建帖子、另一主体[提交举报](../../tests/bruno/miniapps/precision-speed/community/moderation/report-post.bru)、受控维护者查队列和处理。重复举报不重复处置，去权或跨应用不能访问维护证据；下架后公开入口读不到目标。
3. 404 先区分标准启动无路由、应用未开和内容不可见；401 检查同应用会话；403 查维护绑定或自举报；版本冲突先读回再由当前授权主体决定是否重提；游标无效从首页重读。断链不向另一后端补写，审核不可用时保留私有草稿。停止夹具即可关闭入口，R0 回收该轮 schema。

[文字夹具说明](../../tests/fixtures/precision_speed/community/text/README.md) · [举报和维护用例](../../tests/precision_speed_community_moderation.rs) · [受控主规格](../../openspec/specs/precision-speed-community/spec.md) · [后续活动规格](../../openspec/changes/add-precision-speed-community/proposal.md)。举报待处理有实现；文字帖的 202、空富字段或受控角色不证明异步待审、话题、图片、附件或正式发布。

# Precision Speed：选站、目录与受控社区

[返回使用指南](README.md)

## 匿名选站

测速小程序在用户主动开始一轮时获取候选，不需要登录。先[登记应用](applications.md#应用登记)。在所选配置（本机 `config/development.local.yaml`）的目标应用条目中，与 `wechat` 同级加入 `capabilities.speed_test_candidates: true`；已有 `capabilities` 就在其下新增该键。重启后可请求（把 `precision-speed` 换成部署的应用键）：

```sh
curl --noproxy '*' -i http://127.0.0.1:5150/api/v1/apps/precision-speed/speed-test-candidates
```

有获准且健康的节点时，预期 `200`、`Cache-Control: no-store`、服务端 `x-request-id`，正文有 `snapshot_version` 和 1–3 条 `candidates`。客户端从同站的 `ping_url`、`download_url`、`upload_url` 直接测速，Hub 不代理传输，也不保存成绩或授予报送资格。仅开启、没准备节点时预期 `503`，不会返回示例节点。想离线看到 `200`，用[隔离专库](local.md#postgresql-与隔离验证)执行 `python3 tests/bruno/run.py candidates`；它准备合成目录、审批和健康结果，再发[匿名请求](../../tests/bruno/miniapps/precision-speed/candidates/get-candidates-a.bru)，其中的 `.invalid` 节点不能访问。

- `404` 查应用与开关；`422` 查[允许的查询参数](../api/openapi.json)，不传 IP、不重复键。`429` 按 `Retry-After` 等待。`503` 查当前目录版本、节点准入和健康、数据库；不改用硬编码地址或向旧云补站。
- 暂停整个应用的选站时关闭这个开关并重启。只撤一个节点由授权维护者停用或撤销当前端点的准入；无合格节点时应保留 `503`。恢复先验证节点批准仍有效，再重验。
- Hub 匿名候选（H3）与客户端接入（C1）已合入各自项目，合成双端联调（V0）已通过；本页的候选集合可独立演练 Hub，不重复证明客户端发布构建。真实启用仍要节点运营方许可、可信健康驱动、合法域名、双端真机以及真实测速回执。现网旧包和旧云保持各自已承诺行为，未验签前不切流、不双写、不关旧服务。[候选启用边界](../miniapps/precision-speed/ingress.md) · [迁移条件](status.md#排行榜与微信云迁移)

### 小程序发布配置

获准接入的 Precision Speed 客户端，在自己的发布构建环境设置以下两个**公开值**，然后重新构建。origin 必须是 HTTPS DNS 主机，可带端口，不填路径、查询或密钥；不能把本机 HTTP curl 的地址直接填给测速客户端。

```sh
# 在 Precision Speed 客户端项目根目录，替换为获准的 HTTPS origin 和应用键
VITE_PRECISION_SPEED_HUB_ORIGIN=https://hub.example.invalid \
VITE_PRECISION_SPEED_HUB_APP=precision-speed \
pnpm build
```

未配置或值无效时不会发请求。先确认首页空闲时无请求；主动点开始后查候选及同站测速；只在选择归属推荐时传归属同意。上线前把 Hub 和所有获准测速节点的 HTTPS origin 纳入微信 request 合法域名，在关闭调试的 iOS/Android 上检查 Wi-Fi 和蜂窝。要关闭客户端测速，清空这两个构建值后重新构建并发布（已发布旧版本仍需服务侧开关兜底）。[客户端发布配置参考](https://github.com/awsl1414/precision-speed/blob/dev/src/platform/speed-test/README.md)

## 目录更新与回退

供获准维护固定源目录的人使用。选中已迁移、对应应用所在的库，如主机开发用 [.env 与模板](configuration.md#本机配对示例)；部署作业用注入对应环境的 `miniapp-hub --environment production task …`。任务运行后即退出，不要求 HTTP 服务常驻，不自动批准节点或访问目录中的测速 URL。

- **离线补导**：从 `spiritLHLS/speedtest.cn-CN-ID` 的完整提交取原始 `CN.csv`。核对源、路径和 SHA-256，保留证据；不要改文件或用其他表替代。命令接收绝对文件路径与非全零的 40 位小写提交 SHA，离线不能证明文件来源。
- **联网同步**：默认关闭、无默认调度。真正获准联网时，在所选配置的 `settings.precision_speed_catalog` 下设 `sync_enabled: true`，再执行无参同步。未开启会打印「Precision Speed 节点目录联网同步未启用」并成功退出；开启且成功时输出「同步版本：…」。
- **补导和回退**：替换 `CSV_PATH`、`GIT_COMMIT_SHA`，`SNAPSHOT_VERSION` 填先前「补导版本：…」或「同步版本：…」中仍保留的内容版本。下面都需要先加载选定的环境；按当前操作选择一条任务，不是整段连续运行。

```sh
cargo loco --environment development task precision_speed_import file:"$CSV_PATH" source_ref:"$GIT_COMMIT_SHA"
cargo loco --environment development task precision_speed_sync
cargo loco --environment development task precision_speed_rollback version:"$SNAPSHOT_VERSION"
```

补导会发布目录版本；回退成功打印「回退版本：…」并切换当前指针，不还原批准或健康状态。要回退先禁用同步并等在途同步结束；遇到版本冲突先读当前状态再决定，不重放旧发布。保留历史版本不会恢复已撤销、停用或已过期的节点。没有普通 CLI 可直接批准节点或配置真实健康驱动；演练用[候选合成路径](#匿名选站)，不写真实准入。[固定源、准入和任务参考](../miniapps/precision-speed/catalog.md#任务和恢复)

## 离线 IP 归属

用于粗选站，默认不查。取得获准使用的完整双栈 XDB，按[数据准备与校验](../miniapps/precision-speed/ip-region.md#准备加载和回退)核对文件名和 SHA-256，给运行账号读取和临时目录写入权限。以下合进所选配置；目录换成实际挂载的绝对路径，直连示例只适用于无反代的拓扑：

```yaml
settings:
  platform:
    speed_test_candidates:
      ingress: direct
      xdb_directory: /opt/miniapp/data/ip-example
```

有反代才选 `proxy` 并配 `trusted_proxies` 为实际直接对端精确地址；入口删除用户传来的 `X-Precision-Speed-Client-IP`，只用核实的公网地址覆盖，隔离绕过入口的通路。入口不能保证可信来源则保持 `unknown`，不猜 IP。重启后，仅在获得用户同意且未明确开系统代理时随选站传 `use_ip_hint=true`；如果已知开启系统代理，可传 `has_system_proxy=true`，不传客户端 IP。无可信来源、坏/缺文件或查不到时用通用排序，不影响准入。响应不显示原始 IP；不要从回环请求的候选列表推断真实归属。

禁用时改 `ingress: unknown`，移除代理列表和可选目录后重启。回退时用完整已校验的成对文件，不混搭。生产独立核数据许可、可信代理和日志脱敏。[直连和反代完整要求](../miniapps/precision-speed/ingress.md#配置与转发边界)

## 受控文字社区与举报

标准启动不会开放 `/api/v1/apps/{app}/community`，没有 YAML 开关。需要体验游客、作者和维护方流程时，先备[隔离专库与 Bruno](local.md#api-契约与-bruno)，从根目录执行：

```sh
python3 tests/bruno/run.py text
python3 tests/bruno/run.py moderation
```

- `text` 自动准备会话，游客读 `GET /api/v1/apps/precision-speed/community/posts?category=networkExperience`（`200`），作者带同应用 Bearer 和 JSON 发帖、读本人状态、回复、删除；公开列表只显示公开内容。[发帖请求](../../tests/bruno/miniapps/precision-speed/community/moderation/create-post.bru)
- `moderation` 准备隔离账号和维护绑定；另一账号带 Bearer 发 [POST /api/v1/apps/precision-speed/community/reports](../../tests/bruno/miniapps/precision-speed/community/moderation/report-post.bru)（JSON `targetType`、`targetId`、`reason`，`201`）；获准维护者查看 [GET /api/v1/apps/precision-speed/community/moderation/reports?state=pending](../../tests/bruno/miniapps/precision-speed/community/moderation/queue-pending.bru) 并按[处置请求](../../tests/bruno/miniapps/precision-speed/community/moderation/resolve.bru)下架（`200`），随后游客读不到该帖。重复举报或处置不会重复产生结果。不要把合成授权搬入真实部署。

遇 `404` 先区分标准启动无路由、应用未开和帖子不可见；`401` 查会话；`403` 查维护授权或自举报，冲突先读回当前状态；无效游标从首页开始。审核不可用时保留私有草稿，不向另一后端补写。停止演练即可关闭入口；图片、话题、成绩附件和榜单不在这个用法内。[受控社区范围](../../openspec/specs/precision-speed-community/spec.md)

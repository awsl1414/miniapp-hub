# Precision Speed：选站、目录与受控社区

[返回使用指南](README.md)

## 匿名选站

测速小程序在用户主动开始一轮时获取候选，不需要登录。先[登记应用](applications.md#应用登记)。在所选配置（本机 `config/development.local.yaml`）的目标应用条目中，与 `wechat` 同级加入 `capabilities.speed_test_candidates: true`；已有 `capabilities` 就在其下新增该键。重启后可请求（把 `precision-speed` 换成部署的应用键）：

```sh
curl --noproxy '*' -i http://127.0.0.1:5150/api/v1/apps/precision-speed/speed-test-candidates
```

有获准且健康的节点时，预期 `200`、`Cache-Control: no-store`、服务端 `x-request-id`，正文有 `snapshot_version` 和 1–3 条 `candidates`。客户端从同站的 `ping_url`、`download_url`、`upload_url` 直接测速，Hub 不代理传输，也不保存成绩或授予报送资格。仅开启、没准备节点时预期 `503`，不会返回示例节点。想离线看到 `200`，用[隔离专库](local.md#postgresql-与隔离验证)执行 `python3 tests/bruno/run.py candidates`；它准备合成目录、审批和健康结果，再发[匿名请求](../../tests/bruno/miniapps/precision-speed/candidates/get-candidates-a.bru)，其中的 `.invalid` 节点不能访问。

- `404` 查应用与开关；`422` 查[允许的查询参数](../api/openapi.json)，不传 IP、不重复键。`429` 按 `Retry-After` 等待。`503` 查当前目录版本、节点准入和健康、数据库；不改用硬编码地址或向旧云补站。
- 暂停整个应用的选站时关闭这个开关并重启。只撤一个节点由授权维护者通过内部端口停用或撤销当前端点的准入；没有普通 CLI。无合格节点时应保留 `503`。恢复先验证节点批准仍有效，再重验。
- Hub 匿名候选（H3）和客户端接入（C1）已合入各自项目。[V0 验收记录](../miniapps/precision-speed/verification.md)区分双端受控联调及真实启用门；本页的候选集合只演练 Hub。真实启用仍要节点运营方许可、可信健康驱动、合法域名、双端真机以及真实测速回执。[候选启用边界](../miniapps/precision-speed/ingress.md) · [迁移条件](../miniapps/precision-speed/README.md#单写切换与关停)

### 小程序发布配置

获准接入的 Precision Speed 客户端，在自己的发布构建环境设置以下两个**公开值**，然后重新构建。origin 必须是 HTTPS DNS 主机，可带端口，不填路径、查询或密钥；不能把本机 HTTP curl 的地址直接填给测速客户端。

```sh
# 在 Precision Speed 客户端项目根目录，替换为获准的 HTTPS origin 和应用键
VITE_PRECISION_SPEED_HUB_ORIGIN=https://hub.example.invalid \
VITE_PRECISION_SPEED_HUB_APP=precision-speed \
pnpm build
```

在测试 AppID 对应的微信公众平台「开发管理 → 开发设置 → 服务器域名」中，把可达的 Hub HTTPS 入口和测试期间可能下发的获准节点填进 `request`。每项以 `https://` 开头，按实际请求保留非默认端口，不带路径，用英文分号 `;` 分隔；对外 HTTPS 未写端口时，不填 Hub 内部监听端口。三条测速请求均用 `wx.request`，不填 GitHub、`uploadFile` 或 `downloadFile`。保存后刷新开发者工具的域名列表。

[去重主机清单](../miniapps/precision-speed/speedtest-node-domains.txt)包含 HTTP 域名且已去端口，仅供盘点；[单行 HTTPS 清单](../miniapps/precision-speed/speedtest-request-origins.txt)保留非默认端口，仅代表上游快照中符合格式的候选。不整批当作已准入，可从中选取测试 Hub 实际会下发且已获准的节点。见[域名与端口依据](../miniapps/precision-speed/wechat-domain-monitoring-research.md#配额生效范围与匹配)。

未配置或值无效时不会发请求。先确认首页空闲无候选请求，主动开始才获取候选，并从同一站完成上传与下载。现行匿名直连版只展示本轮结果，不新增本机历史；既有历史不受影响。只有用户选择归属推荐时才传归属同意。关闭调试后在 iOS/Android 的 Wi-Fi 和蜂窝网络验收。要停止选站，先关闭服务侧能力；清空这两个构建值后重新构建可去掉客户端接入，但不会停用已发布旧包。客户端发布说明见 `src/platform/speed-test/README.md`。

## 目录更新与回退

供获准维护固定源目录的人使用。选中已迁移、对应应用所在的库，如主机开发用 [.env 与模板](configuration.md#本机配对示例)；部署作业用注入对应环境的 `miniapp-hub --environment production task …`。任务运行后即退出，不要求 HTTP 服务常驻，不自动批准节点或访问目录中的测速 URL。

- **离线补导**：从 `spiritLHLS/speedtest.cn-CN-ID` 的完整提交取原始 `CN.csv`。核对源、路径和 SHA-256，保留证据；不要改文件或用其他表替代。为避免工作目录歧义，建议用绝对文件路径；提交须为非全零的 40 位小写 SHA。离线不能证明文件来源。
- **联网同步**：默认关闭、无默认调度。真正获准联网时，在所选配置的 `settings.precision_speed_catalog` 下设 `sync_enabled: true`，再执行无参同步。未开启会打印「Precision Speed 节点目录联网同步未启用」并成功退出；开启且成功时输出「同步版本：…」。
- **补导和回退**：替换 `CSV_PATH`、`GIT_COMMIT_SHA`，`SNAPSHOT_VERSION` 填先前「补导版本：…」或「同步版本：…」中仍保留的内容版本。下面都需要先加载选定的环境；按当前操作选择一条任务，不是整段连续运行。

```sh
cargo loco --environment development task precision_speed_import file:"$CSV_PATH" source_ref:"$GIT_COMMIT_SHA"
cargo loco --environment development task precision_speed_sync
cargo loco --environment development task precision_speed_rollback version:"$SNAPSHOT_VERSION"
```

补导会发布目录版本；回退成功打印「回退版本：…」并切换当前指针，不还原批准或健康状态。要回退先禁用同步并等在途同步结束；遇到版本冲突先读当前状态再决定，不重放旧发布。保留历史版本不会恢复已撤销、停用或已过期的节点。没有普通 CLI 可直接批准节点；演练用[候选合成路径](#匿名选站)，不写真实准入。[固定源、准入和任务参考](../miniapps/precision-speed/catalog.md#任务和恢复)

## 目录调度与发现通知候选

本节只适用于已迁移的合流候选，尚未合入或启用；上节是现行目录用法。隔离配置先保持 `sync_enabled: false`，运行下列命令核对注册和安全退出，不开启联网：

```sh
miniapp-hub --environment development scheduler --config config/scheduler.yaml --list
miniapp-hub --environment development task precision_speed_sync
```

列表应包含 `precision_speed_sync` 和 `0 0 3 * * *`，任务打印「目录联网同步未启用」。列表不执行作业。候选配置为每日 03:00 UTC、`run_on_start: false`，不补跑；手工和定时调用同一无参任务。

获准启用前，在同一受管主机预先创建作业账号可读写的普通文件，父目录由管理员控制。示例为实际需创建的绝对路径，不是由任务自动创建，也不能与健康锁共用：

```sh
mkdir -p /var/lib/miniapp-hub/catalog
(umask 077; touch /var/lib/miniapp-hub/catalog/sync.lock)
```

由管理员按部署分配读写权限，把以下键合入作业环境的 `config/<环境>.yaml`（覆盖文件可用时也可合入该覆盖文件）：

```yaml
settings:
  precision_speed_catalog:
    sync_enabled: false
    sync_slot: /var/lib/miniapp-hub/catalog/sync.lock
```

所有目录触发进程共用此稳定文件，不轮转、不替换、不跨主机使用。无有效槽报错，已有作业则跳过。只有审批通过才把 `sync_enabled` 改为 `true`，并由单实例受管调度执行；不随 HTTP 副本启动。配置或取数失败时查任务退出与目录版本，不用旧 head 代替本轮成功。

发现告警另按[专用通知路由](notifications.md#目录发现通知候选)配置。停目录先停触发并关 `sync_enabled`，等待在途结束再迁主机、改锁文件或回退目录。恢复时保留已见和认领历史；不补跑旧时点、不重发已认领批次。无通知路由时目录仍可同步，待发项在其后符合条件的成功轮合并。[隔离验收与缺口](../miniapps/precision-speed/d5-integration-verification.md)

### 按批次核对发现清单

候选已迁移且有已知批次 ID 时，使用受管主机、独立作业配置和最小只读数据库凭据；不要加载同步作业的配置、通知秘密或写库账号。前置配置与读权限见[目录技术参考](../miniapps/precision-speed/catalog.md#目录发现与审计候选)。管理员预先把 `LOCO_CONFIG_FOLDER` 指向专用配置目录，并通过受管环境注入该环境的只读 `DATABASE_URL`，不把连接串粘到命令或工单中。将 `42` 换成告警中的批次 ID：

```sh
miniapp-hub --environment development task precision_speed_catalog_batch batch_id:42
```

命令一次只接受一个正 `i64`；成功时输出来源、批次、UTC 日、总数、完整的 `主机:端口` 和脱敏渠道证据。参数无效、批次不存在或只读配置错误时非零退出，不改数据；先核对批次所属部署及只读配置，不切换到写库账号。停用查询时收回受管执行权限和独立只读角色的访问（并等在途查询退出）；恢复时只恢复专用读权限，再查已知批次。操作不认领、不派发，不改变通知开关或日限额。

## 节点健康检查

健康任务默认关闭，不随 HTTP 服务启动；无参数，不需要微信或 Redis 凭据。先在已迁移的作业环境核对注册和默认门（在隔离环境执行；以下以部署镜像中的二进制为例，从配置目录的上级执行）：

```sh
miniapp-hub --environment production scheduler --config config/scheduler.yaml --list
miniapp-hub --environment production task precision_speed_health
```

列表应含 `precision_speed_health`、`0 */10 * * * *`（UTC 每 10 分钟）和 `run_on_start` 值 `false`；关闭时任务打印「未启用」并退出，不向节点发起 DNS 或 HTTP。只执行列表不会启动调度；要本机离线查看候选成功与失败响应，走[匿名选站](#匿名选站)。

**获准后才启用。** 先完成 V1 节点许可、真机验收、境内出口与 DNS、应用和 PostgreSQL 的时间同步验证；确认库已迁移到健康预算版本。节点必须已在当前目录得到[准入](../miniapps/precision-speed/catalog.md#h2c批准停用和健康)，且所属应用已启用 `capabilities.speed_test_candidates`。只列出运营者书面确认免费、额度按此 HTTPS 入口独立计算的 `/hello`。主机名大小写和默认端口写法不同的同一 URL共用预算，按最严有效批准计；不同域名或端口即便解析到同一个 IP，也不能自动共享批准。运营者按多个域名、地址或服务共同计费/限额、收费或口径不明时，相关入口全部不启用，直到能表达运营方的额度。失败也消耗已保留额度，回退和重启不退回。

在专用健康作业主机，预建作业账号可读写的普通文件，目录仅由管理员管理。以下路径和域名是占位值，替换为受保护的实际路径和已核准的入口；把这些键合入选定环境的 `config/<环境>.yaml`，保留已有 `sync_enabled` 和平台配置：

```yaml
settings:
  precision_speed_catalog:
    health_enabled: true
    health_slot: /var/lib/miniapp-hub/health/slot.lock
    health_endpoints:
      - https://approved.example.invalid/hello
```

一次受控检查使用上面的 `task` 命令。任务占锁失败会报「槽位不可用」，已运行会打印「已有作业运行」并跳过。日志 `precision_speed_health_completed` 只报计数：`recorded` 是落库观察次数（含失败观察），`failed` 是失败入口数，`skipped` 包括预算或批准不再满足，`stale` 是结果已失效。没有有效目标可全部为零；确认候选时用同应用的[匿名选站请求](#匿名选站)。超过 30 分钟未成功或连续三败即退出候选；失败摘除后连续两胜恢复。不要用手工重跑绕过额度。

**部署与停止。** 不启动仓库的生产调度。获准部署时，每套 Hub 只用一个受管调度实例、一个主机和同一个锁文件（不删除或替换）。原生 Loco 调度不强制终止卡住的子进程；只有运行环境能独立限制每个子任务的整个进程寿命时才启动它。Linux 若没有这类监管，用 systemd timer 每 10 分钟触发同一个 task（`OnCalendar=*-*-* *:00/10:00 UTC`、`Persistent=false`，不要同时启动 Loco scheduler），对应 oneshot 设置 `ExecStart=/usr/local/bin/miniapp-hub --environment production task precision_speed_health`、`TimeoutStartSec=550s`、`TimeoutStopSec=5s`、`KillMode=control-group`，不给任务配置失败重试。使用同一作业目录、账号与所选环境。任务自身预算 540 秒，但系统 DNS 不一定随超时退出；部署须验证子进程实际在外层界限内停止和下一轮无重叠。

停止时先停定时触发，再把 `health_enabled` 改回 `false`，结束在途作业并确认无子进程后才移动锁文件、切主机或回退迁移。systemd 示例用 `systemctl stop miniapp-precision-health.timer miniapp-precision-health.service`（名称按部署替换）。撤销单节点请同时撤销当前准入；已开始的探测可以结束，迟到结果不能复活该节点。恢复前复核许可、当前批准、入口、时钟与独占槽位，保留预算历史，等下一个调度点，不补跑。真实调度、出口、Linux 进程监管和真机仍须独立验收。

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

禁用时改 `ingress: unknown`，移除代理列表和可选目录后重启。更新或回退时让二进制支持的版本与已校验的一对文件相匹配，不只换目录，也不混搭。生产独立核数据许可、可信代理和日志脱敏。[直连和反代完整要求](../miniapps/precision-speed/ingress.md#配置与转发边界)

## 受控文字社区与举报

当前 `dev` 的标准启动不开放社区。下列配置只适用于**尚未合入的 R7／R7+B2 标准装配候选**，默认关闭；举报和维护仍只在受控夹具中。先确认手中的 Hub 包含该候选，使用[独立本机 PostgreSQL](local.md)和[已登记的目标应用](applications.md#应用登记)。不要用生产库或带未裁定旧 `pending` 帖子的库；迁移会拒绝这类库存，不修改旧行。

在候选的 `config/development.local.yaml` 中，把以下字段合入 `settings.platform.apps[]` 的**获准 Precision Speed 条目**，保留原应用标识、秘密引用及其他能力。环境变量由进程环境注入：生成独立的 32 字节随机值并编码为不带填充的 base64url，不写进 YAML、不与登录或其他用途共用。真实微信会话和文字审核调用只在对应应用取得授权后才做。

```yaml
enabled: true
wechat:
  stable_token: true
capabilities:
  text_safety: true
  precision_speed_community:
    cursor_key_env: PRECISION_SPEED_COMMUNITY_CURSOR_KEY
```

从候选根目录运行 `./scripts/dev`。在新库执行下列只读请求，把路径中的应用键和端口换成实际值：

```sh
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/community/posts?category=networkExperience'
```

应返回 `200`、空库的 `items: []`、`Cache-Control: no-store`；另一个未开启社区的应用返回 `404`。缺同应用 T1、缺失或无效的游标密钥会拒绝启动；不要换用另一应用的能力或密钥。要停用，从原应用移除 `precision_speed_community` 并重启，重复读取应返回 `404`；不删除原应用、帖子或回执，不回退旧云。需要恢复时保留原应用和原密钥，复核依赖再恢复该能力。R7 候选只开放文字、回复和作者 API；R7+B2 候选另可在同一应用读取话题，空库访问 `GET /api/v1/apps/precision-speed/community/topics?query=%E5%AE%BD%E5%B8%A6` 也应为 `200` 和 `items: []`，关闭后为 `404`。公告、举报、维护、图片和附件不随这两个候选开放。见 [R7 验证记录](../miniapps/precision-speed/r7-runtime-verification.md)与 [R7+B2 合成启停和迁移](../miniapps/precision-speed/r7-b2-runtime-verification.md)。R7+B2 工作区回归仍失败，不用来部署；主树发布 OpenAPI 待随实物合入同步。图片只有[域内原子预留证据](../miniapps/precision-speed/b3-reservation-verification.md)，没有可调用的图片 API。精确取消已知槽位不等于跨实例停写，不要用移除社区路由替代通用上传链路的停写验证。

[配图内部联调](../miniapps/precision-speed/b3-live-use-verification.md)已验证领取提交后单次受控送审、审核取图前后复验；[隔离发布](../miniapps/precision-speed/b3-publication-verification.md)另验末图收件与原版公开分离。这些不是小程序上传或读图接口。当前没有可用于启用配图的配置或操作步骤；保留默认关闭，不向既有文字候选增配图片权限。

需要在无真实微信权限的环境演练文字、作者和维护时，使用[隔离专库与 Bruno](local.md#api-契约与-bruno)。以下两组走受控夹具，不能作为标准启用步骤：

```sh
python3 tests/bruno/run.py text
python3 tests/bruno/run.py moderation
```

- `text` 自动准备会话，游客读 `GET /api/v1/apps/precision-speed/community/posts?category=networkExperience`（`200`）；作者可发帖、读本人状态、回复或删除，公开列表只显示公开内容。[文字集合](../../tests/bruno/miniapps/precision-speed/community/text/)
- 发帖、举报等写入除了同应用 Bearer，还要按各自接口提供 `Idempotency-Key` 和 `X-Mutation-Started-At-Ms`；发送 JSON 的操作需正确声明媒体类型。集合中的固定时间戳和令牌只由夹具解释，不可复制到其他环境。
- `moderation` 准备隔离账号和维护绑定；另一账号带 Bearer 发 [POST /api/v1/apps/precision-speed/community/reports](../../tests/bruno/miniapps/precision-speed/community/moderation/report-post.bru)（JSON `targetType`、`targetId`、`reason`，`201`）；获准维护者查看 [GET /api/v1/apps/precision-speed/community/moderation/reports?state=pending](../../tests/bruno/miniapps/precision-speed/community/moderation/queue-pending.bru) 并按[处置请求](../../tests/bruno/miniapps/precision-speed/community/moderation/resolve.bru)下架（`200`），随后游客读不到该帖。重复举报或处置不会重复产生结果。不要把合成授权搬入真实部署。

遇 `404` 先区分标准启动无路由、应用未开和帖子不可见；`401` 查会话；`403` 查维护授权或自举报，冲突先读回当前状态；无效游标从首页开始。审核不可用时保留私有草稿，不向另一后端补写。停止演练即可关闭入口；图片、话题、成绩附件和榜单不在这个用法内。[受控社区范围](../../openspec/specs/precision-speed-community/spec.md)

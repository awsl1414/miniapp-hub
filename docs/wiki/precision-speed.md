# Precision Speed：使用与验证

[返回使用指南](README.md)

**当前开发基线：** Hub `dev@3446889`。目录由网页采集作业维护，候选、社区与成绩共用 `product: precision-speed` 产品门。微信双栏读取的写入口 `precision_speed_domain_sync` 与健康／计量写入口 `precision_speed_health_measure` 均已交付，默认关闭且只在回环替身上验证；真实 AppID、真实节点与生产调度未验收，缺有效证据时候选仍返回 `503`。成绩路由依赖 `settings.products.precision_speed.results_deployment_env` 引用的部署秘密，缺失同样返回 `503`；上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭，也没有数据库用途登记。小程序仓由另一工位维护，基线以该仓当前 `dev` 为准。登录、历史、话题与社区文字已按受信门控接到 Hub（门控默认关闭）；社区媒体前端仍走原微信云开发；举报与维护 Hub 已实现 4 个端点（`/reports`、`/reports/{reportId}`、`/reports/{reportId}/resolution`），前端尚未接入。前端去云是待交付项，不是 Hub 失败后的回退。

- **按当前版本操作：** [新版选站与采集桥接](#新版选站与采集桥接)、[证据链的相位与有效期](#证据链的相位与有效期)、[本机联调前的证据准备](#本机联调前的证据准备)、[微信双栏同步作业](#微信双栏同步作业)、[健康测量作业](#健康测量作业)、[匿名选站与小程序配置](#匿名选站)、[公网出口自查](#自查本次连接的公网出口)、[离线 IP 归属](#离线-ip-归属)、[查询参数被拒绝时](#查询参数被拒绝时)。
- **核对已退役内容：** [目录更新与回退](#目录更新与回退已退役)、[目录调度与发现通知候选](#目录调度与发现通知候选)、[历史节点健康检查](#历史节点健康检查)。文字社区已由 `38dd283` 改为标准装配，举报与维护已由 `cc7c821` 转正式路由，现行状态见[接入报告](../miniapps/precision-speed/api-integration-audit.md)。
- **了解下一版：** [已确认的产品方向和待决合同](../miniapps/precision-speed/dispatch-plan.md#产品方向与待决合同)。成绩与榜单 HTTP 已接入标准路由；成绩路由缺部署秘密时返回 `503`，上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭；旧的四张用途登记表与 `consentRevision` 已删除。游客认领（`claim-preview`、`claim`）已在 Hub 侧实现，小程序的游客令牌落盘与认领接线仍未交付，见[暂存设计](../pending-guest-claim-design.md)。见[成绩与榜单接口](#成绩与榜单接口)。客户端测量适配器已实现；成绩上报与游客认领的页面接线仍未交付。
- **查验收证据：** [V0 与待用户实测](../miniapps/precision-speed/verification.md) · [冻结阶段交接与阻断](../miniapps/precision-speed/stage-handoff.md)。项目尚未发版；[本轮按新契约直接替换](../miniapps/precision-speed/dispatch-plan.md#迁移边界)，前端完全剥离 CloudBase，交用户手测。历史 C4 不在本轮实施或验收范围内。

## 新版选站与采集桥接

以下为当前 `dev` 的实现：目录改由网页接口采集作业维护，不再读取固定 `CN.csv`，也没有同步、补导、回退、准入或独立健康任务。采集与桥接只跑在独立调度进程，HTTP 副本只读发布结果。链路和隔离证据见[候选链路验收](../miniapps/precision-speed/t2-candidate-chain-verification.md)。

- **采集**：`precision_speed_web_job` 每轮从 `https://nodes-api.speedtest.cn/` 取并集去重；只有全部参数集都拿到完整可解结果才推进当前目录，失败只追加批次、保留上一份有效目录。参数集为 `domainType=2&https=1` 与 `domainType=2&https=1&limitNodePage=1`：`https` 与 `domainType` 联合生效，缺 `domainType=2` 时接口只返回明文池，因此明文参数集不能与 HTTPS 池并集，否则同一节点 ID 的端点不一致会让整批判为冲突身份。作业参数为 `settings.products.precision_speed.catalog.timeout_ms`（1000–15000，默认 4000）和 `concurrency`（1–8，默认 3）。
- **桥接**：`precision_speed_catalog_bridge` 把完整批次推进为发布事实与端点技术事实，不写健康或计量。`config/scheduler.yaml` 已登记五个作业，五个都带 `run_on_start: true`：四个单环节作业各自在开跑前自查前置（采集账本的完整批次、当前代目录、端点事实），前置没就绪时记一条 `*_skipped` 就返回成功，不会写出无效证据；`precision_speed_evidence_chain` 负责在启动时按序补齐缺口。其中 `precision_speed_domain_sync` 是双栏事实的唯一写入口。顺序是业务约束，由代码里的前置断言保证，不能靠排程时序。

按[标准文字社区候选](#标准文字社区候选)登记同一 `product: precision-speed` 应用、预检并启动（社区不需要任何秘密）；旧 `settings.precision_speed_catalog` 与 `capabilities.speed_test_candidates` 会被预检拒绝。本机可依次执行：

```sh
cargo loco --environment development db migrate
cargo loco --environment development task precision_speed_web_job
cargo loco --environment development task precision_speed_catalog_bridge
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/candidates?has_system_proxy=false'
```

替换为本机测试应用键和端口。微信双栏的读取写入口由 `precision_speed_domain_sync` 提供、健康与计量的真实测量写入口由 `precision_speed_health_measure` 提供，两者已交付但默认关闭（见[微信双栏同步作业](#微信双栏同步作业)与[健康测量作业](#健康测量作业)）。因此即使采集和桥接成功，未启用这两个作业或尚未产生有效双栏、健康证据时，生产候选仍按设计返回 `503 service_unavailable`（带 `Cache-Control: no-store` 和 `x-request-id`，不带 `Retry-After`），不退回空栏或旧证据；能读到 `200` 的只有隔离 Rust 用例，不是生产恢复步骤。本次读取不访问节点或微信；未绑定应用返回 `404`。旧 `/speed-test-candidates` 已由 `7bf820f` 退役，同样返回 `404`，不能据此反推应用未绑定。现行路径是 `/api/v1/apps/{app}/precision-speed/candidates`，只接收 `use_ip_hint` 和 `has_system_proxy` 两个布尔参数，均可省略；`429` 只按 `Retry-After` 等待。

如要停用该应用的**全部产品路由**，从原应用去掉 `product`，预检、重启并复查 `404`；该操作也会停用该应用的社区与成绩路由。恢复原绑定只恢复路由，不能恢复节点资格。只停社区、保留候选与成绩时用[关闭社区模块](#关闭社区模块)。

小程序候选 `ba2a083` 仅用 `VITE_PRECISION_SPEED_HUB_ORIGIN` 和 `VITE_PRECISION_SPEED_HUB_APP` 配置匿名候选目标。默认微信装配即使填了这两项，点按后也只检查本机连接并提示服务不可用，不访问 Hub 或节点；不能靠打开调试或恢复旧路径启用测速。本仓用合成端口验证了同站双向测量。真实启用须另验生产发布源、目标 AppID 的 `request` 与 `wsrequest`、已获准的端口及协议、微信宿主与真机；不使用下方旧 `wx.request` 测速发布步骤。

## 本机联调前的证据准备

`config/scheduler.yaml` 里五个作业都带 `run_on_start: true`，四个单环节作业各自先自查前置：只启动 HTTP 服务不会产生任何证据；启动独立调度进程时，没轮到的环节自己跳过后由 `precision_speed_evidence_chain` 按依赖顺序补齐一轮。证据过期后候选按台账口径如实返回 `503`，看上去像联调失败，实际是作业没跑。本机联调候选、排行、历史与社区读之前，先把候选依赖的证据跑起来：要么启动独立调度进程让它按序预热，要么手工按下列顺序逐条执行。

### 先确认公网出口链路

本机小程序联调**只走配置好的 HTTPS 域名 `https://hub.llz.asia`**，不接受局域网地址（`192.168.*`、`10.*`、`127.0.0.1` 等）。小程序侧配置的合法域名是公网域名，用局域网地址连上去微信会直接拒绝；也因为这样，本机看到的「连不上」多半不是后端问题。

外网入口由本机 `frpc` 容器转发到本地 Hub。**每次重启后端都要重启 `frpc`**，否则隧道仍指向旧进程的端口，域名解析正常但请求打不到新服务。启动后端后的标准顺序：

```sh
# 1. 启动后端（见上文 cargo loco / ./scripts/dev）
# 2. 重启 frpc 隧道（podman 容器，镜像 fatedier/frpc）
podman restart frpc
# 3. 确认公网可达
curl -s -o /dev/null -w '%{http_code}\n' https://hub.llz.asia/_health   # 期望 200
```

`_health` 不是 `200` 就先解决隧道，不要继续往下调接口——此时的失败与业务无关。

当前拓扑下重启后端**不需要**重启 `frpc`：`frpc.toml` 的代理是 `type = "tcp"`，每个访问连接都会新建一条到 `localIP:localPort` 的连接，且 `frpc.toml` 没有 `transport.poolCount`（`frps.toml` 只有 `transport.maxPoolCount`，连接池未启用），所以后端换进程不会留下陈旧连接。实测连续重启 Hub 两次，公网 `/_health` 都立即恢复 `200`。`podman restart frpc` 仍是 `_health` 打不通时的排查手段，不是每次重启的固定步骤。

### 确认入口来源配置（自查与归属提示的前置）

`ingress` 不是「开了就更好」的开关，它决定 Hub 能不能核实客户端地址。链路是
**客户端 → openresty（`hub.llz.asia`）→ 远端 frps → 本机 frpc → 本机 Hub**，实测三点：

- 没有 PROXY protocol：`frpc.toml`、`frps.toml` 都没有 `proxyProtocolVersion`，Hub 收到的第一个字节就是 HTTP 请求行。
- 所以 Hub 的 TCP 对端恒为 `127.0.0.1`（`frpc` 容器 `network_mode: host`，`localIP = "127.0.0.1"`）。`ingress: direct` 只能读到回环地址，被公网地址判定拒绝，在真实链路上恒为 `503`。
- openresty 会设置并覆盖 `X-Real-IP`、`REMOTE-HOST`，追加 `X-Forwarded-For`，但**不认识也不设置**本项目自用的 `X-Precision-Speed-Client-IP`，客户端自带的值会原样透传到 Hub。

因此公网自查要可用，需要入口补一行转发头，再打开 `proxy` 模式：

```nginx
# hub.llz.asia 的 server 块里、反代到 127.0.0.1:5150 的 location 内
proxy_set_header X-Precision-Speed-Client-IP $remote_addr;
```

`proxy_set_header` 会整条替换客户端的同名头，客户端自报的值被丢弃，这正是
[入站来源](../miniapps/precision-speed/ingress.md#配置与转发边界)要求的「先删除、再用核实地址覆盖」。
openresty 配置在远端，本机没有写入权限，属于需要运维或用户改动的项。

入口就绪后本机按实际直接对端（`127.0.0.1`）打开 `proxy` 模式，写进未跟踪的
`config/development.local.yaml`：

```yaml
settings:
  products:
    precision_speed:
      candidates:
        ingress: proxy
        trusted_proxies: [127.0.0.1]
```

`trusted_proxies` 只填实际直接对端的精确地址，不要填网段；入口没有落实转发头之前
不要打开 `proxy`——实测此时正常请求仍是 `503`，而任何公网客户端自带的同名头会被
当成真值返回。

### 按依赖顺序跑证据作业

整条链路可以一次跑完，顺序由代码保证，任一环节失败即停：

```sh
cargo loco task precision_speed_evidence_chain
```

这条命令与调度进程启动时的预热走同一份实现，所以手工补跑不再需要记顺序。要逐段排查时再用下面四条，顺序相同：

```sh
# 先按下一节加载 .env，再逐条跑；四条固定顺序，前一条没产出就不要跑下一条
cargo loco task precision_speed_web_job         # 采集：写本轮目录批次
# 等这一轮采集跑完（本机实测十几秒到 1 分钟），桥接排在采集之后
cargo loco task precision_speed_catalog_bridge  # 桥接：把完整批次推进为发布事实与端点技术事实
cargo loco task precision_speed_domain_sync     # 微信双栏：读 getDomainInfo，推进当前代 domains 事实
cargo loco task precision_speed_health_measure  # 健康测量：写健康与计量证据（依赖前三步推进到同一代）
```

`precision_speed_domain_sync` 需要目标 AppID 的真实凭证。平台没装配微信凭证时它直接报错，证据链在这一环节停止；已装配但本轮两种发证方式都取不到 `access_token` 时只跳过本轮双栏（`domains=no_token`），既有双栏事实保持到自身 60 分钟截止时间，健康测量仍按当前代事实继续。从来没成功推进过双栏时没有可测节点，健康测量只会打印 `nodes=0` 而不写证据。凭证与错误码口径见[微信双栏同步作业](#微信双栏同步作业)。

按本机启动的环境补 `--environment <env>`，与应用启动使用同一套配置和进程变量。

### 直接跑 `cargo loco task` 前必须先加载 `.env`

`config/development.yaml` 的 `database.uri` 取自 `DATABASE_URL`，缺省值是 `postgres://loco:loco@127.0.0.1:5432/miniapp_hub_development`。`./scripts/dev` 会自己读根目录 `.env`，但 **`cargo loco task` 不会**——它只认当前进程环境。不加载就落到那个缺省 URI，报错形如 `role "loco" does not exist`。

这条错误看起来像数据库没建或角色权限不对，实际是 `.env` 根本没被读进去。先加载再跑：

```sh
(
  set -a
  . ./.env
  set +a
  cargo loco --environment development task precision_speed_health_measure
)
```

括号是子 shell，`.env` 只在里面生效，不污染当前终端。也可以先 `set -a; . ./.env; set +a` 再逐条跑。当前终端已导出的值优先于 `.env`，与 `./scripts/dev` 的规则一致。

- **为什么必须按顺序**：健康测量只测「具备当前代端点事实」的成员，没有端点事实的节点在计划阶段就被跳过，也不占名额（`src/miniapps/precision_speed/catalog/health.rs` 的 `node_plan`）；端点事实由桥接维护；桥接又需要一整批采集结果。顺序错了，后一步只会打印 `nodes=0` 就退出，不写任何证据。
- **微信双栏同样是前置**：健康测量的一致性视图同时要求当前代目录与当前代微信双栏事实，缺任一项就直接读到空计划。本机还没推进当前代双栏时，`precision_speed_health_measure` 会跳过全部节点；双栏写入口是 `precision_speed_domain_sync`，需要目标 AppID 的真实凭证（见[微信双栏同步作业](#微信双栏同步作业)）。因此四条作业的固定顺序是采集 → 桥接 → 双栏 → 健康；把 `precision_speed_health_measure` 排在 `precision_speed_domain_sync` 之前，只会打印 `nodes=0` 而不写任何证据。
- **TTL 与过期表现**：健康证据 TTL 默认 60 分钟（`settings.products.precision_speed.health.ttl_ms`，允许 60000–7200000），`health.max_nodes` 默认 16。不变量是 `TTL > 覆盖轮数 × 30 分钟周期 + 10 分钟续期余量`（见[证据链的相位与有效期](#证据链的相位与有效期)）：`max_nodes` 必须盖住整份目录，覆盖轮数因此为 1，下限 40 分钟。写小了不再静默沿用：健康作业读配置时直接拒跑，并打印要求的下限。旧默认 30 分钟等于周期时，上一轮证据恰好在下一轮开始时过期，任意时刻只有一部分节点有新鲜证据、且每 30 分钟整体换一批——这是「只下发一条候选时随机撞上坏节点」的直接原因。过期后读侧筛不出合格节点，候选如实返回 `503 service_unavailable`，带 `Cache-Control: no-store` 与 `x-request-id`，并留一条分因 warn（见[候选 503 的分因日志](#候选不可用时的分因日志)）。**这是台账口径正确的表现，不是缺陷**：宁可 `503`，也不下发过期证据或示例节点。
- **本机可选做法**：长时间联调不想手工触发时，复制一份 `config/scheduler.local.yaml`（`.gitignore` 已忽略 `**/config/*.local.yaml`），只登记这条链路要跑的作业（排除无关作业），再用 `cargo loco scheduler --config config/scheduler.local.yaml` 启动独立调度进程。改的只是这份本机副本，仓库里的 `config/scheduler.yaml` 不动。作业定义只在 `--config` 指定的那份文件里读；不传 `--config` 时才从环境配置的 `scheduler` 块取，但那里要重复整份作业清单，不如复制文件直白。进程启动后不必再手工补跑：四个单环节作业各自自查前置，没轮到的会跳过，`precision_speed_evidence_chain` 的 `run_on_start` 再按序跑完四段，任一段失败时看它的输出定位。
- **四个单环节作业都带 `run_on_start: true`，但不会写坏证据**：loco 1.3.1 的 scheduler 对每个 `run_on_start` 作业各起一个子进程且不等待完成（`loco-rs` `src/scheduler.rs` 的 `spawn_job`），所以启动瞬间四段会并发。顺序不靠进程调度：桥接开跑前查采集账本有没有本轮可用的完整批次，双栏查当前代目录是否已由桥接推进，健康测量查证据台账是不是「只缺健康与计量」（`EvidenceState::missing()`）。前置没就绪就记 `bridge_skipped`／`domain_sync_skipped`／`health_measure_skipped` 并返回成功，既不会写无效证据，也不会把「还没轮到」报成失败。启动时真正把整条链一次补齐的是 `precision_speed_evidence_chain`，它也是周期兜底：`:07`／`:17`／……每 10 分钟触发一次只读预检，证据齐全且都不临近过期时直接跳过，缺口时才按序补跑（见[证据链的相位与有效期](#证据链的相位与有效期)）。`cargo loco scheduler --config config/scheduler.yaml --list` 里 `run_on_start` 为 `true` 的应当是这五条。
- **顺序错时的表现是安全的**：作业在前置未就绪时，在建立网络客户端之前就返回，不访问公网（`src/tasks/precision_speed_health_measure.rs` 的前置自查），所以错序只会跳过，不会写错证据；跳过事件带 `reason`（`no_complete_batch`、`batch_expired`、`catalog_not_current` 或台账里缺的那一环），排查时先看 `reason`。

恢复验证：把 origin 与应用键换成部署值后请求候选，期望 `200`。

```sh
curl -s -o /dev/null -w '%{http_code}\n' \
  'https://<origin>/api/v1/apps/<app>/precision-speed/candidates'
```

仍是 `503` 就按同一顺序往回查：当前目录版本 → 微信双栏（`precision_speed_domain_sync` 是否推进到当前代）→ 端点事实（桥接是否推进）→ 健康证据（健康作业是否真的测到节点）→ 计量证据。逐级排查口径见[匿名选站](#匿名选站)的 `503` 清单。

候选条数少于健康作业的 `measured` 数时，先看双栏的主机名过滤：节点即使有当前代端点与健康证据，只要它的主机不在 `requestdomain`／`wsrequestdomain` 里，`publication_gate` 也会把它滤掉，这类节点记在 `precision_speed_domain_missing`。这不是缺陷，补站要在微信公众平台的服务器域名里加该主机。

## 自查本次连接的公网出口

仅适用于包含 `4c40f51` 的 Hub 候选；当前 `dev` 已随 `f96e8a2` 合入此接口，路由在标准启动注册。按[标准文字社区候选](#标准文字社区候选)登记已启用的测试应用并启动独立回环实例。无需登录、配置 XDB 或准备测速节点。用测试端口及应用键复查两个探针：

```sh
HUB=http://127.0.0.1:5150
APP=precision-speed
curl --noproxy '*' -fsS "$HUB/_health"
curl --noproxy '*' -fsS "$HUB/_readiness"
curl --noproxy '*' -i "$HUB/api/v1/apps/$APP/precision-speed/public-egress"
```

两个探针均应为 `200`。自查只接受可信来源：直连对端或受信代理能给出公网地址时返回 `200 {"ipAddress":"…"}` 并带 `Cache-Control: no-store`，来源无法确认时返回 `503 service_unavailable`；非本产品、停用或未知应用返回 `404`。可在[隔离专库](local.md#postgresql-与隔离验证)运行 `python3 tests/bruno/run.py public-egress`，用合成反代验证 `200`、HEAD 无正文、参数拒绝与配额。报告不保留响应地址。

自查没有独立启用开关：只要部署能确认可信来源就按限额提供。可选正整数 `requests_per_minute` 默认 60，按应用、进程计数，多副本不共用。现有 `settings.products.precision_speed.candidates.ingress` 和同层 `trusted_proxies` 是唯一的[来源配置](../miniapps/precision-speed/ingress.md#配置与转发边界)，不与候选共用额度。`429` 只按 `Retry-After` 等待；`503` 查来源信任，不接受自报地址或改走旧供应商。要停用自查，改用 `ingress: unknown`、清空代理列表并重启，这同时停止候选归属提示；入口无法落实[防旁路与脱敏验收](deployment.md#公网自查的入口前提)时同样保持该闭锁。小程序仍需自己的合法域名和匿名传输验证。

### 经公网域名自查（真实链路）

回环探针只能证明代码路径，不能证明入口。经 `https://hub.llz.asia` 自查还多一个前置：入口必须把核实过的客户端地址放进 `X-Precision-Speed-Client-IP`，Hub 必须用 `ingress: proxy` 并把这个入口的直接对端写进 `trusted_proxies`。拓扑与实测证据见[确认入口来源配置](#确认入口来源配置自查与归属提示的前置)。

前置未落实时的现状：入口不设该头，Hub 收不到可信来源，公网请求恒为 `503`。用下面三条对照就能区分「入口没设头」和「Hub 没开 proxy 模式」：

```sh
U=https://hub.llz.asia/api/v1/apps/precision-speed/precision-speed/public-egress

# 1. 正常请求：入口已设头 + Hub 已开 proxy 时应为 200，且返回本机真实公网出口
curl --noproxy '*' -sS "$U"

# 2. 伪造头：必须仍是第 1 条的真实地址，绝不能是 8.8.8.8
curl --noproxy '*' -sS -H 'x-precision-speed-client-ip: 8.8.8.8' "$U"

# 3. 与本机真实出口对照（走直连，不经 7897 等本地代理）
curl -4 --noproxy '*' -sS https://ifconfig.me; echo
```

判定：第 1 条 `200` 且地址等于第 3 条 → 入口已覆盖该头，配置正确；第 1 条 `200`
但地址等于 `8.8.8.8` → 入口只在透传客户端的头，必须立即改回 `ingress: unknown`，
否则任何人都能自报地址；两条都是 `503` → 入口未设置该头。

入口与 Hub 两端就绪后，`200` 与伪造无效就是同一套配置的两个侧面，不能只验证第 1 条。
仍需入口侧落实[防旁路与脱敏验收](deployment.md#公网自查的入口前提)。

## 匿名选站

以下为当前 `dev` 的操作。测速小程序在用户主动开始一轮时获取候选，不需要登录。先[登记应用](applications.md#应用登记)。在所选配置（本机 `config/development.local.yaml`）的目标应用条目中声明 `product: precision-speed` 并启用该应用；候选、社区与成绩共用这一产品门，旧的能力键 `capabilities.speed_test_candidates` 已退役，写入即被配置预检拒绝。重启后可请求（把 `precision-speed` 换成部署的应用键）。可选查询参数只有 `has_system_proxy` 和 `use_ip_hint` 两个，每键最多一次，不接收其他键（`network_type` 已移除，携带即 `422`）：

```sh
curl --noproxy '*' -i http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/candidates
```

有当前合格节点时，预期 `200`、`Cache-Control: no-store`、服务端 `x-request-id`，正文有 `version`、`snapshotVersion`、`asOfMs`、`expiresAtMs`、响应级 `download` 和 `candidates`——两种模式都最多 6 条，少于上限时全出。`node` 模式（默认）响应级只有 `{"source": "node"}`，每条候选带自己的 `downloadUrl`（该节点的 `/download`），下载与上传因此始终是同一个节点；`direct` 模式候选不带 `downloadUrl`，响应级是部署方配置的 `{"url": "https://…", "source": "direct"}`。两种方式各只有一条路径，没有「候选有就用候选、没有就用响应级」的回退。候选按读侧打分从高到低排列：同运营商优先于跨网，其后同市、同省、到用户省份省会的距离、证据新鲜度与健康档位；地域来自 `use_ip_hint=true` 时 XDB 查得的省市与运营商，不开归属提示时只剩新鲜度与健康档位，同分按候选 ID 字典序，因此同一输入下顺序可复现。最终选站仍由客户端按实测延迟定稿。每个候选给出 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`downloadUrl`（仅 `node`）、`uploadUrl`、`control` 与 `budget`。客户端按 T5 实测协议工作：延迟走该候选 `wss://…/ws` 的 `PING <ts>` 文本回显，下行取该候选的 `downloadUrl`（`node`）或响应级 `download.url`（`direct`），按 `download.source` 分派协议（`direct` 走 `Range` 分段，`node` 走 `?size=`），上传走该候选 `POST /upload` 并以回执 `upload size:<N>` 核对实收字节。两条下行路径都只用一条连接：实测两端单连接已打满线路，多连接不提高读数、只会把流量成倍放大。Hub 不代理测速字节，也不托管客户端本机历史；上报后的私有成绩与匿名榜单由 Hub 持久化（见[成绩与榜单接口](#成绩与榜单接口)），候选下发本身不授予报送资格。仅开启、没准备节点时预期 `503`，不会返回示例节点。

`budget` 是客户端的测速上限，来自 `settings.products.precision_speed.budget`，默认每个方向「10 秒或流量上限，先到先停」：`downloadMaxMs`、`uploadMaxMs` 默认 `10000`，`downloadMaxBytes` 默认 `10000000000`（10 GB），`uploadMaxBytes` 默认 `1000000000`（1 GB），`totalMaxBytes` 是两个方向之和 `11000000000`。时间先到或流量先到都算正常结束，两种结束都应产出该方向的读数；只有该方向一个有效字节都没拿到才算失败。达到流量上限提前结束时，客户端把该方向标成 `limited`（时间到不算 `limited`，也不算超时）。`selectionMaxMs`（默认 `1200`，上限 `2000`）只覆盖延迟段的 `PING` 回显往返，`selectionMaxRequests` 固定为 `1`，两者都不随 `budget` 配置变化。

当前 `dev` 的生产链路需要启用微信双栏读取与健康／计量写入并产生有效证据，否则真实部署拿不到 `200`；合成证据下的 `200` 由隔离 Rust 用例验证。[Bruno 候选套件](../../tests/bruno/README.md)分两条路径：`python3 tests/bruno/run.py candidates` 打合成夹具，需要[隔离专库](local.md#postgresql-与隔离验证)，只断言失败码、响应头和脱敏；`python3 tests/bruno/run.py --target live live-candidates` 打已启动实例，断言真实候选正文（`snapshotVersion`、`asOfMs`、`expiresAtMs` 与候选字段），无合格证据时该套件按 `503` 失败而非跳过。

- `404` 查应用与产品绑定；`422` 查[允许的查询参数](../api/openapi.json)，不传 IP、不重复键。`429` 按 `Retry-After` 等待。`503` 先看一条 `precision_speed_candidates_unavailable` warn 的 `missing` 字段（目录／双栏／端点事实／健康／计量），再看当前目录版本、微信双栏事实、端点事实、健康与计量证据和数据库；不改用硬编码地址、不向旧云补站，也不把缺证据当成空结果。健康作业日志的 `reason` 直接指出失败阶段与档位：`latency-tls` 是握手失败或超过 `health.timeout_ms`（硬失败，判 `dead`），`latency-upgrade` 是非 101 或升级超时，`latency-accept` 是 `Sec-WebSocket-Accept` 不符，`latency-echo` 是回显不符或 PING 往返超过 `selectionMaxMs`，`download`／`upload` 是吞吐段没拿到有效字节与回执（这四类判 `degraded`，保留并降权）。`precision_speed_health_degraded` 带 `failure_streak`，连续 3 轮即转 `precision_speed_health_dead`。
- 暂停整个应用的选站时去掉该项 `product` 并重启，复查候选与社区路径都返回 `404`。当前没有单独停用某个节点的普通 CLI 或 HTTP 端口：节点随下一轮采集不再返回，或端点变化使旧端点事实和健康证据一并失效。无合格节点时应保留 `503`。
- Hub 匿名候选（H3）和客户端接入（C1）已合入各自项目。[V0 验收记录](../miniapps/precision-speed/verification.md)区分双端受控联调及真实启用门；本页的候选集合只演练 Hub。真实启用仍要节点当前健康、合法域名、iOS／Android 真机和真实测速回执，不需要运营许可或外部签核。候选 `200` 可只含一条节点，不替代客户端发布所需的至少两条跨运营商或地域的合格节点。[候选启用边界](../miniapps/precision-speed/ingress.md) · [现行实现的实测条件](../miniapps/precision-speed/verification.md#待用户实测)

### 证据链的相位与有效期

标题省掉了「为什么不能只缩短周期」：本节要回答的正是这一个问题。

候选要能下发，四段证据必须同时站在「当前代」上：目录（采集+桥接）、双栏（微信域名）、端点事实、健康与计量。`config/scheduler.yaml` 按 UTC 把它们错开，顺序是业务约束、由代码保证，错开只是为了让下一步有完整的上游事实：

| 时刻 | 作业 | 产出 |
| --- | --- | --- |
| `:00` / `:30` | `precision_speed_web_job` | 采集账本里的完整批次 |
| `:00:30` / `:30:30` | `precision_speed_catalog_bridge` | 当前代目录 + 端点事实，清理不属于当前成员的行 |
| `:01` / `:31` | `precision_speed_domain_sync` | 当前代微信双栏 |
| `:02` / `:32` | `precision_speed_health_measure` | 健康 + 计量证据 |
| `:07` / `:17` / … | `precision_speed_evidence_chain` | 只读预检；有缺口才按序补跑 |

**修订号只由内容决定。** `catalog` 与 `domains` 的修订号是内容指纹，不是「批次代次 + 指纹」。这条决定直接对应一个故障现象：代次进入修订号时，每轮例行续期都算「新版本」，`:00:30` 的桥接与 `:01` 的双栏各作废一次，`:02` 健康重建之前候选恒为 `503`，每个周期固定空窗约 90 秒。把 TTL 调多大都消不掉这一段，因为作废与到期无关。同内容续期因此不改修订号，也就不会碰健康证据。

**归属看测量目标，不看修订号。** 旧实现把两个修订号写进健康与计量证据的 `binding`，读侧要求它与当前代**完全相等**才放行（`publication_gate.rs` 的 `MeasurementBinding`）。内容真的变了（成员增减、节点换地址）时修订号必然变，于是全部节点的健康证据一起失去归属，而健康测量要到下一个错峰相位的 `:02` 才重写——实测 `15:00:30` 桥接换版（17 → 15 个成员）后，`15:01:07` 的真机候选 `missing="health" members=15 endpoint_facts=15 health=0`，直到 `15:02:24` 重测完才恢复，空窗约 110 秒。

现在准入比较的是**测量目标**：应用、节点、端点代次与指纹、适配器（`MeasurementBinding::same_target`）。端点和适配器没变的节点，上一轮测的就是现在要下发的那个端点，换版不作废它；端点或适配器真的变了就一定改变比较字段，旧测量照旧失效，没测过的新端点也照旧不能下发。代次一致性不需要靠这个门禁维持：读视图在同一次读取里按**当前**代次重算成员指纹、重读当前代的端点事实，并拿当前双栏逐条核对候选的 socket 与上下行主机。截止、额度与档位仍各自判定，过期证据仍然不能下发。

**有效期由周期推导，不是拍出来的数字。** 不变量写在 `catalog/health.rs`：`ttl_ms > 覆盖轮数 × 作业周期 + 续期余量`。

- 覆盖轮数 = `ceil(可测节点数 / max_nodes)`。`max_nodes` 必须盖住整份目录，不够时健康作业拒跑并点名被排除的节点，所以稳态轮数恒为 1。
- 作业周期 = 30 分钟（`HEALTH_PERIOD_MS`，与 `scheduler.yaml` 的 cron 一致，有单测直接读该文件核对，防两处漂移）。
- 续期余量 = 10 分钟（`RENEWAL_MARGIN_MS`）：一轮四段实测约 40 秒，单段最慢是健康测量（十几个节点、4 路并发、单节点最多三个 4 秒超时），余量要盖住最坏耗时加调度抖动，并让一次漏跑仍落在有效期内。
- 因此健康 TTL 下限 40 分钟，默认 60 分钟；目录与双栏用同一推导也取 60 分钟。这样任何一轮作业失败一次，证据在下一轮写入前仍然有效，候选不空窗。

**为什么不靠缩短周期。** 空窗的成因是「同一份内容被当成新版本」和「按整代修订号作废旧证据」，不是「跑得不够勤」。周期从 30 分钟缩到 10 分钟，只会让作废次数变成三倍、采集与测量成本翻三倍，空窗比例不变。反过来，修订号内容化并让归属只看测量目标之后，周期保持 30 分钟就已经没有空窗，缩短周期只多烧外部请求。

**周期性兜底。** `precision_speed_evidence_chain` 不再是年度占位。它每 10 分钟在 `:07/:17/:27/:37/:47/:57`（避开四个作业相位）触发一次只读预检：目录与双栏是否新鲜、当前代是否有端点事实、是否有未过期的健康与计量证据、最早截止是否进入 15 分钟预警窗口。全部满足就记 `evidence_chain_skipped` 直接返回，不建网络客户端；有缺口才按 采集 → 桥接 → 双栏 → 健康 补跑，并记 `evidence_chain_warmup` 带缺口清单（`应用:原因`）。稳态下四个错峰作业自己续期，兜底永远跳过；某个作业失败时，最迟 10 分钟后被发现，并在证据到期前补齐。

**手工模拟两轮验证空窗。** 本机不便长跑时按固定相位模拟：每轮依次跑四段，两轮之间间隔 30 分钟（或把 TTL 临时改成「周期 + 余量」内的短值以压缩观察时间），全程每 30 秒请求一次候选，记录状态码序列。判定标准是状态码序列里没有 `503`（除第一轮预热开始前）；脚本形状：

```sh
# 两轮 × 30 分钟；每 30 秒采样一次状态码，结果写入 target/ 下
for round in 1 2; do
  for task in precision_speed_web_job precision_speed_catalog_bridge \
              precision_speed_domain_sync precision_speed_health_measure; do
    cargo loco --environment development task "$task"
  done
  end=$(( $(date +%s) + 1800 ))
  while [ "$(date +%s)" -lt "$end" ]; do
    date -u +%H:%M:%S | tr -d '\n'
    curl -s -o /dev/null -w ' %{http_code}\n' \
      'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/candidates?has_system_proxy=false'
    sleep 30
  done
done
```

第二轮桥接与双栏会写入新的批次代次，日志里它们的 `catalog_revision`／`domain_revision` 必须与第一轮相同（`catalog_bridge_unchanged`、`domain_sync_unchanged`），这正是空窗消失的证据。

### 候选不可用时的分因日志

候选因证据不可用返回 `503` 时，日志里有一条 `precision_speed_candidates_unavailable`（`warn`，同一应用 30 秒内只打一条）：

```text
event=precision_speed_candidates_unavailable app=precision-speed missing=health members=15 endpoint_facts=15 health=0 metering=0 earliest_deadline_ms=0
```

`missing` 取值按证据链顺序取第一个缺口：`catalog`（目录缺失或过期）、`domains`（双栏缺失或过期）、`endpoint_facts`（当前目录代没有端点事实）、`health`（没有未过期的健康证据）、`metering`（没有可用的计量证据）、`none`（证据台账齐全，被拒在别处，例如适配器未登记或地址不在 `requestdomain` 里；此时看 `precision_speed_unavailable` 附近的读侧日志）。`members` 是当前目录成员数，`endpoint_facts`／`health`／`metering` 是仍然有效的行数，`earliest_deadline_ms` 是最早到期时间（0 表示没有）。健康与计量按测量目标（端点代次与指纹、适配器）计数：目录或双栏换了内容而端点没变时，这些行仍算有效，不会报成 `health=0` 并连带触发一轮无意义的补跑。

这条诊断只读台账、不参与准入判断，也按应用限频：它回答「缺哪一步」，不回答「能不能下发」。逐行准入仍由读侧读视图决定；单行损坏的降级见下节。

### 单行证据损坏时的降级

候选投影读三张证据表（`precision_speed_endpoint_facts`、`precision_speed_node_health`、`precision_speed_node_metering`）时按 `member_key` 逐行解码。**单行读不出来只淘汰该节点**，同批其它节点照常下发 `200`；跳过时留一条 warn，字段是表名、节点键和失败分类：

```text
event=precision_speed_evidence_row_unreadable table=precision_speed_node_health member_key=433902 reason=schema
```

`reason` 取值：`schema`（缺字段或类型不符，旧 schema 残留最常见）、`syntax`、`truncated`、`io`。**表级故障仍让整次读取失败**：SQL 查询本身失败、`evidence` 列缺失或目录载荷损坏都返回 `503`，读侧不把整表降级成「这些节点都没证据」。

判断顺序：候选 `503` 时先查 `precision_speed_evidence_row_unreadable`；有 warn 说明读侧已在跳过坏行，`503` 另有原因（目录、双栏、健康缺失）。候选 `200` 但条数少于目录成员时，按 warn 里的 `member_key` 定位是哪一行。

残留行不会长期滞留：桥接每轮推进后按当前目录成员清理三张表里成员键之外的行，日志 `precision_speed_stale_evidence_pruned` 带 `removed` 行数与 `catalog_revision`；目录为空时不清理，避免把「本代成员没读出来」误当成「目录没有成员」。恢复某个节点只需重跑采集与健康作业，不需要手工删行。

隔离专库上验证这条降级：先用合成夹具写入一条可下发的证据并确认 `200`，再手工插一行旧 schema 记录（只含 `binding`、`completion`、`expiresAtMs`、`currentRound`，缺 `evidence`），重读仍应是 `200` 且日志出现上面那条 warn：

```sh
TEST_DATABASE_URL='postgres://miniapp_hub_test_runner:<密码>@127.0.0.1:<专库端口>/miniapp_hub_test' \
  cargo test --locked --test precision_speed_candidate_chain legacy_evidence_row
```

失败判断：该用例断言 `200`、候选 `id` 与 `snapshotVersion`；修复前它在读侧就返回 `503`。对应单元用例 `catalog::chain_tests` 里的 `legacy_schema_health_row_never_blocks_the_batch`、`unreadable_row_only_evicts_its_own_node`、`missing_evidence_column_is_a_table_level_failure` 与 `pruning_removes_evidence_outside_the_current_catalog` 分别覆盖残留行、逐表隔离、表级故障和清理。

### 小程序发布配置

获准接入的 Precision Speed 客户端，在自己的发布构建环境设置以下两个**公开值**，然后重新构建。origin 必须是 HTTPS DNS 主机，可带端口，不填路径、查询或密钥；不能把本机 HTTP curl 的地址直接填给测速客户端。

```sh
# 在 Precision Speed 客户端项目根目录，替换为获准的 HTTPS origin 和应用键
VITE_PRECISION_SPEED_HUB_ORIGIN=https://hub.example.invalid \
VITE_PRECISION_SPEED_HUB_APP=precision-speed \
pnpm build
```

在测试 AppID 对应的微信公众平台「开发管理 → 开发设置 → 服务器域名」中，把可达的 Hub HTTPS 入口和测试期间可能下发的获准节点填进 `request`。每项以 `https://` 开头，按实际请求保留非默认端口，不带路径，用英文分号 `;` 分隔；对外 HTTPS 未写端口时，不填 Hub 内部监听端口。三条测速请求均用 `wx.request`，不填 GitHub、`uploadFile` 或 `downloadFile`。保存后刷新开发者工具的域名列表。

[去重主机清单](../miniapps/precision-speed/speedtest-node-domains.txt)包含 HTTP 域名且已去端口，仅供盘点；[单行 HTTPS 清单](../miniapps/precision-speed/speedtest-request-origins.txt)保留非默认端口，仅代表上游快照中符合格式的候选。不整批当作已下发，可从中选取测试 Hub 实际会下发且已获准的节点。见[域名与端口依据](../miniapps/precision-speed/wechat-domain-monitoring-research.md#配额生效范围与匹配)。

未配置或值无效时不会发请求。先确认首页空闲无候选请求，主动开始才获取候选，并从同一站完成上传与下载。现行的 V1 首页在完整成功后自动保留本机历史（最近 100 条），远端成绩上报另由受信门控与部署配置的上报开关 `settings.products.precision_speed.results.reporting_enabled` 决定（用户无权关闭）；Hub 只保存上报后的私有成绩，不保存本机历史。归属默认关闭：当前构建的 `readIpHintConsent` 恒为 `false`，请求固定携带 `use_ip_hint=false`，前端没有单轮归属选择入口；后续在隐私设置提供可撤回授权。关闭调试后在 iOS/Android 的 Wi-Fi 和蜂窝网络验收。要停止选站，先关闭服务侧能力；清空这两个构建值后重新构建可去掉客户端接入，但不会停用已发布旧包。客户端发布说明见 `src/platform/speed-test/README.md`。

## 成绩与榜单接口

成绩与榜单已从仅测试编译单元接入标准 HTTP，路径在 `/api/v1/apps/{app}/precision-speed` 下，随 `product: precision-speed` 应用挂载。本人结果读取、删除、公开预览与撤回复用既有 `Authorization: Bearer` 会话；匿名榜单与比较不消费会话。契约以 [`docs/api/openapi.json`](../api/openapi.json) 为准，标签为 `precision-speed-results`。

前置：应用显式声明并启用 `product: precision-speed`；本人接口另需同应用有效会话。成绩路由还要求部署在 `settings.products.precision_speed.results_deployment_env` 引用部署秘密，内容为「部署 UUID」；缺失时本人读写与榜单都返回 `503`。上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭；不再需要逐次同意或数据库用途登记；上榜与匿名比较是产品直接功能，不设开关，始终可用。数值政策（保留期、时钟偏差、提交时限、读数上限）同样在该 `results` 块配置。

```sh
HUB=http://127.0.0.1:5150
APP=precision-speed
# 匿名榜单：无需会话，默认 20 条，可带 limit 与 cursor
curl --noproxy '*' -i "$HUB/api/v1/apps/$APP/precision-speed/leaderboard?limit=20"
```

- 匿名榜单成功返回 `200`，含 `items`、`nextCursor`、`asOfMs`；`items` 按下载速率倒序，速率相同才比完成时间、发布时间和公开 ID（上行速率只展示，不参与排序）；只含 `publicationId`、方法 ID、下载／上传原始 bit/s 读数、时延、完成／发布时间和固定 168 小时截止，`source` 固定为 `userShare`；不投影测速节点（没有节点 ID、标签、运营商或地区），也不含轮次、主体或设备字段。没有公开样本时是空页。`cursor` 是不签名的不透明字符串（Base64url 编码的 JSON：作用域、首屏时间与上一页末位置，键含下载速率）；拿榜单游标翻本人列表或改动到无法解码会得到 `422 invalid_input`（`details.kind="cursor_invalid"`）。旧口径（不含下载速率）的游标令牌同样按无效拒绝，客户端重拉第一页即可，Hub 不提供旧游标迁移。授权不由游标保证：本人列表按 `owner_id` 过滤，换账号重放同一游标只能看到自己的行。
- 上报：`PUT /me/results/{resultId}` 的路径参数是轮次 UUID，即幂等键；不要求 `consentRevision`，带该字段按未知字段 `422` 拒绝。是否接收上报由**部署配置** `settings.products.precision_speed.results.reporting_enabled`（环境变量 `PS_RESULTS_REPORTING`，默认 `true`）决定，**用户无权关闭**：关闭后保存返回 `200 {"outcome":"disabled"}` 且不落库，不占原动作键；已存数据仍可读、可删、可公开与撤回。用户开关路由 `GET/PUT /me/results/reporting` 与旧 `/me/results/reporting-consent` 都已删除，均返回 `404`。
- 动作结果未知时用 `GET /me/results/receipts/{action}/{key}` 按原动作键查证：命中原动作返回 `applied`，查不到返回 `unresolved`。`unresolved` 只表示查不到这一条原动作，不能据此判定未写入，也不应重试成新动作键。动作枚举为 `save|delete|claim|publish|unpublish`，其他值（含已作废的 `reporting`）返回 `422 invalid_input`。
- 本人列表与单条读取 `GET /me/results`、`GET /me/results/{resultId}` 只需会话；未认证 `401`、缺少本人记录按 `404`、游标与列表不匹配、过期或无法解码，以及查询键不合法，均为 `422`。删除、公开、撤回需要 `X-Expected-Revision`（公开撤回复用 `X-Expected-Publication-Revision`）与 `Idempotency-Key`。
- 上榜与匿名比较是产品直接功能，不设部署开关：预览、发布、榜单读取与比较无条件可用，不存在「本部署不提供」的错误码；成绩路由不可用时只会是依赖或配置读取失败（`503`）。查询失败不是空结果，也不能据此推断「没有样本」或「已经写入」。
- 游客凭证签发：`POST /results/guest-credentials` 是匿名安全动作，不需要认证头，也不需要 `Idempotency-Key`（带动作头按 `422 invalid_input` 拒绝），成功返回 `201 {guestToken, expiresAtMs}`。签发按应用限流：同一应用每 60 秒最多 60 次，超配额返回 `429`，正文 `code` 为 `too_many_requests`，`Retry-After` 是 1–60 的整数秒，按它等待后再试；限流只作用于签发，已持有的 `PrecisionGuest` 令牌照常保存、读取与查回执。小程序 `guest-credential.ts` 已按该秒数退避，未带该头时退回 60 秒。
- 游客认领（`claim-preview`、`claim`）已实现：游客以 `Authorization: PrecisionGuest <opaque>` 保存后，登录可凭短票认领到账号。首次绑定不可改绑；被他人认领返回 `409 conflict` + `details.kind="claim_conflict"`。短票过期时 `claim` 回执返回 `outcome: "unresolved"`，不断言未提交。放弃认领不影响账号会话。

> **上报开关合同（2026-12-02 定稿）。** 私有上报属于履行服务所必需，默认接收、不逐次同意；只有公开上榜需逐条确认。**上报开关是部署配置，不是用户设置**：由运维在 `settings.products.precision_speed.results.reporting_enabled` 决定是否接收新轮次，客户端无权改写。旧的逐次同意合同（`consent-grant`／`consent-withdraw`、`consentRevision`、四张用途登记表与 `503` 闭锁）与用户级开关（`GET/PUT /me/results/reporting`、`precision_speed_result_reporting_prefs` 表、`receipts/reporting`）均已删除；`PUT /me/results/{resultId}` 的 `SaveBody` 只含 `summary`。设计依据见[成绩上报变更的设计](../../openspec/changes/archive/2026-12-07-add-precision-speed-result-reporting/design.md)。

用隔离专库验证读路径与错误语义：按[隔离验证](local.md#postgresql-与隔离验证)注入 `TEST_DATABASE_URL` 后运行

```sh
cargo test --locked --test precision_speed_results_http
```

用例覆盖匿名榜单空页、缺会话的 `401`、跨应用与未知应用、本人/他人结果隔离、未知字段与重复键、20 条门槛下的空比较、无同意代次保存、旧字段与旧路由拒绝、关闭开关不写入且已存数据可读删、上报开关回执的同键/异键语义、签发超配额的 `429`，以及公开后榜单可见、撤回后退出投影。真实部署秘密与生产配置值仍需单独交付，不随本页自动放开。

## 查询参数被拒绝时

Hub 一律拒绝接口未声明的查询键，不给任何前缀开特例。这类键常常不是调用方自己写的：微信开发者工具在 `wx.request` 使用 `redirect: "manual"` 时会自动追加 `_wx_redirect=manual`，真机请求不会带。本地调试报 `422` 而真机正常时，先检查这个选项并移除它。

小程序客户端已在宿主侧处理：`src/platform/wechat/request.ts` 探测 `wx.getDeviceInfo().platform`，在 `devtools` 下不再传 `redirect: 'manual'`，真机保留（3xx 拦截行为不变）。因此本机联调不应再出现该键；若仍出现，说明走了未接 `redirectOptionForHost` 的旧请求路径。

`422 invalid_input` 的 `details.issues[]` 逐条给出被拒绝的键，不用再靠猜：

```json
{"code":"invalid_input","message":"请求数据无效",
 "details":{"issues":[{"field":"query","key":"_wx_redirect","reason":"unknown"}]}}
```

- `key` 是客户端发送的原始键名，回显前已收敛：只保留可打印 ASCII，其他字符显示为 `?`，超过 64 字节截断并以 `...` 结尾，一次最多 16 条。
- `reason` 为 `unknown` 表示接口未声明该键；为 `invalid` 表示已声明的键取值不合法或重复出现，例如 `has_system_proxy=yes`、`limit=1&limit=2`。
- 多个未知键逐条列出，不合并。查询串语法或百分号编码损坏仍是 `400 bad_request`，不带键名。
- 键名只出现在响应正文里，不进日志；关联请求日志仍只用 `x-request-id`。

把 `redirect: "manual"` 去掉后重试即可。不要为绕过拒绝而在客户端静默删除参数或给键改名：出现未知键说明请求形状与[接口文档](../api/README.md)不一致，应当修正调用方。

## 目录更新与回退（已退役）

> **本节描述的固定 CSV 任务已退役。** `cd1afba` 起目录改由网页接口采集作业维护（见[新版选站与采集桥接](#新版选站与采集桥接)）；`m20261201_121600_retire_precision_speed_catalog_legacy` 已撤除旧目录、准入、快照与探测预算表，`precision_speed_import`、`precision_speed_sync`、`precision_speed_rollback` 也不再注册。以下内容仅作历史操作和微信域名配置参考，不能在新版执行。

供获准维护固定源目录的人使用。选中已迁移、对应应用所在的库，如主机开发用 [.env 与模板](configuration.md#本机配对示例)；部署作业用注入对应环境的 `miniapp-hub --environment production task …`。任务运行后即退出，不要求 HTTP 服务常驻，不自动批准节点或访问目录中的测速 URL。

- **离线补导**：从 `spiritLHLS/speedtest.cn-CN-ID` 的完整提交取原始 `CN.csv`。核对源、路径和 SHA-256，保留证据；不要改文件或用其他表替代。为避免工作目录歧义，建议用绝对文件路径；提交须为非全零的 40 位小写 SHA。离线不能证明文件来源。
- **联网同步**：默认关闭、无默认调度。真正获准联网时，在所选配置的 `settings.precision_speed_catalog` 下设 `sync_enabled: true`，再执行无参同步。未开启会打印「Precision Speed 节点目录联网同步未启用」并成功退出；开启且成功时输出「同步版本：…」。
- **补导和回退**：替换 `CSV_PATH`、`GIT_COMMIT_SHA`，`SNAPSHOT_VERSION` 填先前「补导版本：…」或「同步版本：…」中仍保留的内容版本。下面都需要先加载选定的环境；按当前操作选择一条任务，不是整段连续运行。

```sh
cargo loco --environment development task precision_speed_import file:"$CSV_PATH" source_ref:"$GIT_COMMIT_SHA"
cargo loco --environment development task precision_speed_sync
cargo loco --environment development task precision_speed_rollback version:"$SNAPSHOT_VERSION"
```

补导会发布目录版本；回退成功打印「回退版本：…」并切换当前指针，不还原批准或健康状态。要回退先禁用同步并等在途同步结束；遇到版本冲突先读当前状态再决定，不重放旧发布。保留历史版本不会恢复已撤销、停用或已过期的节点。没有普通 CLI 可直接批准节点；演练用[候选合成路径](#新版选站与采集桥接)，不写真实准入。[固定源、准入和任务参考](../miniapps/precision-speed/catalog.md#任务和恢复已退役)

## 目录调度与发现通知候选

以下是冻结的 D5 固定 CSV 目录候选说明，**不属于现行 `dev`**。现行目录作业只有网页采集 `precision_speed_web_job` 与桥接 `precision_speed_catalog_bridge`（见[新版选站与采集桥接](#新版选站与采集桥接)）；每日固定源同步、发现告警和单批值守查询都未装配，`precision_speed_sync` 与 `precision_speed_catalog_batch` 不再注册，不能靠加配置在现行包启用。发现告警的记录方式（上游新见的主机和端口，不读取目标 AppID 配置、不授予准入）仍可作为后续方向参考。

以下历史复现仅在冻结候选自身有效。隔离配置先保持 `sync_enabled: false`，运行下列命令核对注册和安全退出，不开启联网：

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

发现告警不属于现行代码：通知子系统已删除，本节的候选同步与派发也不再保留。[停目录](#目录切换与停止)时先停触发并关 `sync_enabled`，等待在途结束再迁主机、改锁文件或回退目录。恢复时保留已见和认领历史。

### 按批次核对发现清单

此命令仅在追加了值守入口的冻结候选中验证。候选已迁移且有已知批次 ID 时，使用隔离环境、独立配置和最小只读数据库凭据；不要加载同步作业的配置或写库账号。前置配置与读权限见[目录技术参考](../miniapps/precision-speed/catalog.md#目录发现与审计候选)。管理员预先把 `LOCO_CONFIG_FOLDER` 指向专用配置目录，并通过受管环境注入该环境的只读 `DATABASE_URL`，不把连接串粘到命令或工单中。将 `42` 换成已知批次 ID：

```sh
miniapp-hub --environment development task precision_speed_catalog_batch batch_id:42
```

命令一次只接受一个正 `i64`；成功时输出来源、批次、UTC 日、总数、完整的 `主机:端口` 和脱敏证据。参数无效、批次不存在或只读配置错误时非零退出，不改数据；先核对批次所属部署及只读配置，不切换到写库账号。停用查询时收回受管执行权限和独立只读角色的访问（并等在途查询退出）；恢复时只恢复专用读权限，再查已知批次。操作不认领、不派发。

## 目录切换与停止

现行目录没有独立开关，采集作业与调度配置缺失时应直接报错，不静默跳过。停止时先停对应调度触发，等在途采集结束；采集失败只保留上一份有效目录，下一轮完整批次才会推进。撤销单节点依赖下一轮采集不再返回该节点，或端点变化让旧事实与健康一并失效；当前没有撤销单个节点的普通 CLI 或 HTTP 端口。恢复时保留批次记录，不补跑旧时点。旧固定 CSV 目录的 `sync_enabled` 开关已随上述任务退役。

## 微信双栏同步作业

`precision_speed_domain_sync` 是新版链路唯一的微信服务器域名双栏写入口，调度在 `config/scheduler.yaml`，随进程启动（`run_on_start: true`），但**前置未就绪时自己跳过**：当前代目录还没由桥接推进时记 `domain_sync_skipped`（`reason=catalog_not_current`）并返回成功，不读微信也不写双栏。它调用官方只读接口 `getDomainInfo`（`POST https://api.weixin.qq.com/wxa/getwxadevinfo?access_token=…`，请求体 `{"action":"getserverdomain"}`），把目标 AppID 的 `requestdomain` / `wsrequestdomain` 原文推进为候选读取的 domains 发布事实。

- **前置**：该应用已启用且绑定 `product: precision-speed`，并且已有当前目录发布事实（先运行采集与桥接）。没有当前目录时任务记 `no_catalog`，不读微信也不写双栏。`wechat.stable_token: true` 仍是读取双栏和文本审核、图片审核、手机号等能力的声明门；凭证优先稳定端点，该 AppID 明确不支持稳定端点（如返回 `40125`）时自动回退普通端点 `GET /cgi-bin/token`。
- **成功**：每轮成功读取推进一代 domains 发布事实，`generation = 当前域名代次 + 1`，截止 `now + 30min`；同一事务内写双栏并按当前端点事实重建 `precision_speed_domain_missing` 事件。
- **失败不写**：未建立凭证缓存或两种发证方式都拿不到凭证、`40001/40014/42001` 凭证被拒、限流、繁忙、畸形响应、超时都不写域名事实，既有双栏证据保持到自身截止时间后自然过期，读侧回到 `503`。只有端点明确拒绝凭证才反馈给凭证缓存。
- **运行**：`miniapp-hub --environment <env> task precision_speed_domain_sync`；无参数，无绑定应用时在建立网络客户端之前返回。调度列表用 `scheduler --config config/scheduler.yaml --list` 核对，应含该作业且 `run_on_start` 为 `true`；启动时它先查当前代目录，没有就跳过。
- **真实启用条件**：目标 AppID 的 AppSecret 在服务进程环境，目录与端点事实已就绪，由有权限的责任人核对公众平台配置与接口实际返回并观察错误码（尤其 `45011`）；代管 AppID 需要权限集 18 与 `authorizer_access_token`，当前未实现。健康测量依赖双栏截止，双栏未推进时健康作业同样跳过。

**启用条件**：真实 AppID 读数、代管支持与调度触发都须单独验收；回环替身结果不证明任何真实小程序的域名已配置或已生效。验收证据见 [T9 双栏同步验收](../miniapps/precision-speed/t9-domain-sync-verification.md)。

## 健康测量作业

`precision_speed_health_measure` 是新版链路唯一的健康与计量写入口，调度在 `config/scheduler.yaml`，随进程启动（`run_on_start: true`），但**前置未就绪时自己跳过**：证据台账还不是「只缺健康与计量」时记 `health_measure_skipped`（`reason` 为台账缺的那一环：`catalog`、`domains` 或 `endpoint_facts`）并返回成功，不建客户端也不写证据。它只处理当前目录中同时具备微信双栏、当前代端点事实的节点，按 T5 实测协议执行三段真实测量：

| 测量 | 客户端动作 | 成功判据 | 失败时不写证据的来源 |
| --- | --- | --- | --- |
| 延迟 | `wss://…/ws` 发文本帧 `PING <ts>` | 101 且 `Sec-WebSocket-Accept` 匹配、回显与原字节一致 | `latency-tls` 握手失败或超时、`latency-upgrade` 升级非 101 或超时、`latency-accept` 校验不符、`latency-echo` 回显不符或超出选择预算 |
| 下载 | `GET /download?size=N&r=…` | 200 且实际读到 ≥ 目标字节数，`Content-Length` 不小于目标；只计本轮请求的 `N` 字节 | 八字节存活标记、非 200、截断、超预算时长 |
| 上传 | `POST /upload?r=…` | 200 且回执 `upload size:<N>` 的 N 等于发送字节 | 非 200、`-1`、回执不符、超预算时长 |

- **信任根**：延迟与下载的 rustls 握手使用操作系统信任库（`rustls-native-certs`），与 curl、reqwest 解析到的根一致。speedtest.cn 节点证书由 GDCA 等中国商业 CA 签发，不在 Mozilla 根集内，用内置根会握手失败。仍执行完整证书链、有效期与主机名校验，没有关闭校验或降级明文的开关；系统库读不到任何根时作业直接报错，不回退内置根。容器或最小镜像必须安装 `ca-certificates`（仓库 `Dockerfile` 已安装），否则日志出现 `precision_speed_tls_system_roots_empty` 且作业失败。该模块同时服务目录作业的节点探测。

- **预算**：延迟段分两份额度——连接、TLS 握手与 WS 升级只受 `health.timeout_ms`（默认 4000ms）限制，端点事实的 `selectionMaxMs`（默认 1200ms）只覆盖 `PING` 回显往返；握手或升级慢不把可用节点判成失败。下载与上传的单方向时长取端点事实 `payload_limits` 的 `downloadMaxMs`／`uploadMaxMs`，探测载荷固定为每方向 64 KiB，并再受该方向的 `downloadMaxBytes`／`uploadMaxBytes` 与 `totalMaxBytes` 约束；下载目标先留出一字节余量再给上传，绝不超发。**健康作业不采集速度读数**：候选里的 10 GB／1 GB 是下发给客户端的上限，不是每轮健康探测的传输量，否则每轮每节点都要传 GB 级数据、慢节点还会因 10 秒到点被误判失败。只有三项都在额度内且轮次一致，才构造 `Completion` 并写 `precision_speed_node_health` 与 `precision_speed_node_metering`。
- **三档结论**：`healthy`（延迟、下行、上行三段全部通过，写双向完成证据）、`degraded`（TLS 能通但业务段没通过——WS 升级／回显、下行、上传任一失败：**保留证据、降权下发**，因为 Hub 一个出口测不到不等于本地用户用不了，实测里 `active=2` 的省网白名单节点正属此类）、`dead`（DNS/TCP/TLS 都不通、写前自检不通过，或连续 3 轮仍只到降档：删该节点同一 `endpoint_revision` 的旧健康与计量，只留一条 `dead` 标记，永不进候选）。退场标记不是可发布证据，它保留连续失败轮数——否则删证据同时清零计数，同一个只到降档的节点下一轮又会回到候选。
- **失败关闭**：任一节点失败只影响它自己，不留任何能继续放行的旧证据；切版后到达的迟到失败不会清掉新代证据。日志按档位与阶段分开：`precision_speed_health_measured`（`healthy`）、`precision_speed_health_degraded`（带 `failure_streak`）、`precision_speed_health_dead`（带 `reason`）。`reason` 取 `latency-tls`（硬失败）、`latency-upgrade`、`latency-accept`、`latency-echo`、`download`、`upload`、`budget`（`budget` 与 `latency-tls` 判硬失败）、`evidence-invalid`（写前自检不通过，直接退场），据此区分节点停摆与本机链路慢。
- **有界并发**：整轮按 `PROBE_CONCURRENCY`（4 路）并行测量，每个节点独立测、独立写自己那两行。单节点最长可耗三个超时，串行测满 16 个节点会超过 30 分钟的排程周期，所以必须并行；上限 4 不会让一个出口同时向 16 个节点发起测量。
- **配置**：`settings.products.precision_speed.health.timeout_ms`（1000–15000，默认 4000）、`max_nodes`（1–16，默认 16）、`ttl_ms`（60000–7200000，默认 3600000，须大于「30 分钟周期 + 10 分钟余量」）。`max_nodes` 必须盖住整份目录：不够时本轮拒跑，日志给出 `members`、`max_nodes` 与被排除的节点，不会只测一部分。健康截止同时受目录、双栏与端点事实截止约束，取最早。下发给客户端的测速预算另在同产品块的 `budget`（`download_max_ms`、`upload_max_ms`、`download_max_bytes`、`upload_max_bytes`，环境变量 `PS_BUDGET_*`），越界值在启动预检拒启。
- **名额轮换**：每轮按「最久未尝试优先」在可测节点中取 `max_nodes` 个（默认可覆盖当前全部 HTTPS 池成员），尝试时间记在 `precision_speed_health_attempts`。失败的节点下一轮让位给其它节点，但记录不删除，轮完全部节点后可重新获得名额，不会因一次失败被永久排除。成功与失败都记账，避免少数好节点长期霸占名额。该表只是调度辅助状态，不进入候选投影。
- **运行**：`miniapp-hub --environment <env> task precision_speed_health_measure`；无参数，无节点时在建立网络客户端之前返回。调度列表用 `scheduler --config config/scheduler.yaml --list` 核对，应含该作业且 `run_on_start` 为 `true`；启动时它先查证据台账，上游没就绪就跳过并记 `reason`。

**启用条件**：真实节点、境内出口与 DNS、应用与 PostgreSQL 时钟同步、单实例调度、节点协议未变更都须单独验收；回环替身结果不证明公网节点可用。启用前先确认候选能读到 `200`，再按需要开启排程；停止时先停定时触发并等待在途作业结束。验收证据见 [T8 健康与计量写入验收](../miniapps/precision-speed/t8-health-writer-verification.md)、[T14 节点选择轮换验收](../miniapps/precision-speed/t14-health-selection-verification.md) 与 [T15 系统信任库验收](../miniapps/precision-speed/t15-system-roots-verification.md)。

## 历史节点健康检查

> **本节描述的旧 `precision_speed_health` 任务已退役，不再注册。** `cd1afba` 起旧固定目录、准入和健康任务被网页采集作业取代；现行写入口是上一节的 `precision_speed_health_measure`。健康证据的来源口径按 T5 实测：延迟走 `wss://…/ws` 的 `PING <ts>` 文本回显，下载走 `GET /download?size=N`，上传走 `POST /upload` 并以回执 `upload size:<N>` 核对实收字节；只握手、单向完成或八字节存活标记都不构成双向健康。以下历史配置仅作恢复旧候选和审查记录参考，不要施加到当前模板。

旧健康任务默认关闭，不随 HTTP 服务启动；无参数，不需要微信或 Redis 凭据。以下为历史操作，**当前包中不会出现 `precision_speed_health` 任务，执行会得到 `TaskNotFound`**；恢复旧候选请改用上一节的 `precision_speed_health_measure`：

```sh
miniapp-hub --environment production scheduler --config config/scheduler.yaml --list
miniapp-hub --environment production task precision_speed_health
```

历史列表曾含 `precision_speed_health`、`0 */10 * * * *`（UTC 每 10 分钟）和 `run_on_start` 值 `false`；现行包内该条目已由 `precision_speed_health_measure` 取代。只执行列表不会启动调度；要本机离线查看候选成功与失败响应，走[匿名选站](#匿名选站)。

**获准后才启用。** 先完成 V1 节点真机验收、境内出口与 DNS、应用和 PostgreSQL 的时间同步验证；确认库已迁移到健康预算版本。节点须在当前目录且所属应用已声明并启用 `product: precision-speed`（旧能力键 `capabilities.speed_test_candidates` 已退役）。当前健康可用的节点直接发布，不要求运营者书面确认。健康作业的本地预算按精确 URL 记账：同一主机名大小写或默认端口写法不同的 URL 共用一份预算；不同域名或端口即便解析到同一 IP，也各自记账，不自动共享。失败同样消耗已保留额度，回退和重启不退回。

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

## 下行来源（直链或节点）

部署级二选一，两个取值描述**下载方式**（客户端协议），不绑定某个 CDN：`direct`（直链）与 `node`（节点）。同一部署同一时间只有一种方式，不存在「优先直链、失败回退节点」这类运行期列表：这一轮失败就失败，改配置重启后下一轮恢复。响应里的 `download.source` 把这个取值显式告诉客户端，客户端按它分派协议，不靠比对主机名或 URL 形状猜。换 CDN 只改配置里的地址，代码、取值和成绩口径都不动。

| 取值 | 含义 | 客户端协议 | 部署要配什么 |
| --- | --- | --- | --- |
| `direct` | 直链：部署方配置的一个固定 https 地址，写在响应级 `download.url` | `Range` 分段读，只接受 `206` | `download_url`（`PS_DOWNLOAD_URL`）必填 |
| `node` | 节点：每条候选带自己节点的 `/download`，写在候选 `downloadUrl` | `?size=`，只接受 `200` | 不用配地址，取自候选节点端点 |

**要改的文件和字段。** `settings.products.precision_speed.candidates.download_source`（`direct` 或 `node`）与 `download_url`（`direct` 用）。`config/development.yaml` 与 `config/production.yaml` 已经由环境变量 `PS_DOWNLOAD_SOURCE`（模板默认 `node`）与 `PS_DOWNLOAD_URL`（模板默认空）提供这两个键；也可以在本机 `.local.yaml` 里写死。模板故意不给默认地址：该指向哪个文件由部署方定，写死一个站点正是这次要避免的事。改用直链时写：

```yaml
settings:
  products:
    precision_speed:
      candidates:
        download_source: direct
        download_url: https://your-cdn.example.com/path/to/fixed-file.iso
```

- `download_source` 这个配置键没有缺省值：启用 precision-speed 应用或配置了成绩部署却没有它，启动预检直接拒启（`精准测速候选缺少 download_source`），逼运维显式选一个。既没启用候选、也没配成绩的部署不受影响。仓库模板把环境变量的默认值给成 `node`。
- `download_source: direct` 而 `download_url` 缺或为空时拒启，报「精准测速直链下载源需要 download_url」。模板的默认空值就是靠这条拦住：`direct` 部署必须自己填地址。
- 直链地址必须是 `https` 绝对地址、**必须有路径**、不带 query 与 fragment：直链模式按该地址直接发 `Range` 请求（不追加查询串），地址里已有的查询参数会让测量目标不可控；而裸 origin（`https://cdn.example.com`）或根路径（`https://cdn.example.com/`）不构成一次下载，小程序的候选 DTO 要求斜杠后至少一个字符，会整批拒掉这种 `download.url`，所以启动预检就不同意（报「精准测速直链下载地址无效」）。`node` 模式下不读这个地址，但填了仍然校验，切换方式时不必重新核对。
- 地址主机必须在目标 AppID 的 `requestdomain` 里。读侧按当前微信双栏证据逐次核对，没登记时整条候选响应 `503`，而不是下发一个客户端取不到的地址。换 CDN 要同步改微信后台的服务器域名并重新发布小程序。
- 旧版的 `mirror_url` / `apple_mirror_url` 两个键已删除，合并成 `download_url`；写回旧键会被配置预检拒绝（`deny_unknown_fields`）。启动日志里那条 `precision_speed_mirror_download_source_enabled` 的 warn 也随整段删除：直链是部署方自己选的地址，没有需要在启动时先验证的运行期风险。

**预期结果。** 请求[匿名选站](#匿名选站)后，正文顶层出现 `download`：`node` 模式下只有 `"source": "node"`，没有 `url`，每条候选带自己的 `downloadUrl`（该节点自身的 `https://…/download`），因此下行与上行永远属于同一个节点；`direct` 模式下是配置的 `download_url` 加 `"source": "direct"`，候选不带 `downloadUrl`。两种方式都最多 6 条候选，少于上限时全出。`source` 显式标出 `direct` 或 `node`，客户端按它分派协议。上传始终打候选的 `uploadUrl`，与下行方式无关。

**失败判断。** 候选整体 `503` 而节点健康正常时，先查下行地址的主机是否登记在目标 AppID 的 `requestdomain` 里——`direct` 看响应级 `download.url`，`node` 逐条看候选的 `downloadUrl`；没登记的下行地址不下发（否则客户端一定取不到字节），节点模式下全部候选都被剔除时整体也是 `503`。改微信后台的服务器域名并重新发布小程序后恢复。`node` 模式下直链地址写错也会拒启，即使当前不读它。`direct` 模式下客户端拿不到字节时，先看上游对 `Range` 的回应：返回 `200` 而不是 `206`、返回 `403`/`302` 或半途断流，都是那个地址（或它所在站点）不接受分段读取，换一个能稳定回 `206` 的地址即可恢复，不需要改代码；返回 `404` 则是配置里的文件已被上游删掉或改版，换地址后重启。

**停用与恢复。** 换方式或换地址只需要改 `PS_DOWNLOAD_SOURCE`（`direct` 或 `node`）与 `PS_DOWNLOAD_URL` 后重启：同一部署同一时间只有一种方式，响应里不会混用。默认就是 `node`，无需任何配置。换方式会让「同一节点的下行样本」前后不可比，因此每条成绩行都记下当时的取值（`precision_speed_private_rounds.download_source`，`direct` 或 `node`；T124 之前的行按迁移改写：`tuna`、`apple` 两个供应商名统一归为 `direct`；更早写入的行仍是 `NULL`）；按它核对：

```sql
SELECT result_id, download_source, saved_at_ms
FROM precision_speed_private_rounds
WHERE deleted_at_ms IS NULL
ORDER BY saved_at_ms DESC;
```

[榜单](#成绩与榜单接口) 仍只按下行速率排名，不按来源分组；`methodId` 保持 `speedtest-cn-v3`（延迟三次取最小、下行分片合计、上传定长分段都没变，变的只是下行打到哪个主机）。

### 历史调研：为什么不硬编码某个站点

这两张表是「下行地址必须可配置」的依据，留在这里避免后来者重新踩一遍。取值改成按下载方式命名之后，这些结论仍然成立：换地址是运维动作，代码里不出现任何具体 CDN 域名。

**公共镜像站不能当测速靶。** 微信客户端会自己附加 `Referer: https://servicewechat.com/<appid>/devtools/page-frame.html`，代码去不掉；`Range` 头由客户端发送。在这个条件下实测国内公共镜像站，没有一家能稳定做测速靶：

| 站点 | 结果 |
| --- | --- |
| `mirrors.tuna.tsinghua.edu.cn` | `403`，按 `Referer` 封 `servicewechat.com`，页面明说「反复请求大文件」 |
| `mirrors.huaweicloud.com` | `418` CloudWAF，连发几段后封 IP |
| `repo.huaweicloud.com` | 前 2 段 `206`，第 3 段起 `403` |
| `mirrors.aliyun.com` | `302` 到 `iso-osm.mirrors.aliyuncs.com`，该主机已不可达 |
| `mirrors.nju.edu.cn` | `302` 循环，依赖 `bcheck` cookie，小程序带不上 |
| `mirrors.cloud.tencent.com` | `404` |
| `mirrors.ustc.edu.cn`、`mirrors.bfsu.edu.cn`、`mirrors.sjtug.sjtu.edu.cn` | 错误页或 `403` |

成因在成本模型：公共镜像站服务 `apt` 下载，带宽成本敏感；测速每轮拉几百 MB，对它们等于滥用，而反爬（`Referer` 检查、频率限制、cookie 挑战）恰好命中微信小程序的请求特征。改请求头绕不过去。所以代码里不点名任何站点，只接受部署方配置的地址。

**直链可达性实测（2026-12-04）。** 请求头按微信 DevTools 抓包原样复刻（`accept`、`accept-language`、`cache-control`、`content-type`、`pragma`、`priority`、`range`、`referer`、`sec-ch-ua*`、`sec-fetch-*`、`user-agent` 含 `wechatdevtools/2.02.2609250 MicroMessenger/8.0.5`、`x-chunk-request-id`）。测试对象是当时可用的一条公开静态大文件（Apple 固件 CDN，主机 `updates.cdn-apple.com`）：

| 测试 | 结果 |
| --- | --- |
| 微信 `Referer` + `Range` 1KB | `206`，不按 `Referer` 封禁 |
| 域名解析 | 16 个国内边缘 IP 全部可达 |
| 连续 60 秒单连接 | 915.5 MB / 15.26 MB/s，无 `429`、无断流 |
| 10 个连续 8MB 分段（不 sleep） | 全部 `206`，41–70 MB/s，无节流 |
| 单连接逐个打 14 个边缘 | 中位 27.4 MB/s（13.2–40.8） |
| 4 并发同一边缘 | 合计 7.5 MB/s（互相抢占） |
| 4 并发不同边缘 | 合计 38.2 MB/s |

结论：它不会因为微信特征被拒，所以「直链」这条路走得通；分段 8MB 比长连接更快（40–70 对 27 MB/s），但客户端当前的单连接分段长仍是 32MB，本轮不改——段长由后续真机复测决定，改动前先确认请求数增加对客户端预算和候选超时的影响；并发到同一主机名会互相抢占，现有实现只用一条连接，因此不受影响。这条文件会随上游发版失效，正说明地址必须由配置提供而不是写进代码。

## 离线 IP 归属

用于粗选站，默认不查。取得获准使用的完整双栈 XDB，按[数据准备与校验](../miniapps/precision-speed/ip-region.md#准备加载和回退)核对文件名和 SHA-256，给运行账号读取和临时目录写入权限。以下合进所选配置；目录换成实际挂载的绝对路径，直连示例只适用于无反代的拓扑：

```yaml
settings:
  products:
    precision_speed:
      candidates:
        ingress: direct
        xdb_directory: /opt/miniapp/data/ip-example
```

`candidates` 块与候选运行时共用同一组配置（`download_source`、`download_url`、`requests_per_minute`、`query_timeout_ms`、`adapters` 也在其中），下行来源的取值与切换见[下行来源（直链或节点）](#下行来源直链或节点)；旧的 `settings.platform.speed_test_candidates` 已删除，写回会被 `deny_unknown_fields` 的配置预检拒绝。

有反代才选 `proxy` 并配 `trusted_proxies` 为实际直接对端精确地址；入口删除用户传来的 `X-Precision-Speed-Client-IP`，只用核实的公网地址覆盖，隔离绕过入口的通路。入口不能保证可信来源则保持 `unknown`，不猜 IP。重启后，仅在获得用户同意且未明确开系统代理时随选站传 `use_ip_hint=true`；如果已知开启系统代理，可传 `has_system_proxy=true`，不传客户端 IP。无可信来源、坏/缺文件或查不到时用通用排序，不影响准入。响应不显示原始 IP；不要从回环请求的候选列表推断真实归属。

禁用时改 `ingress: unknown`，移除代理列表和可选目录后重启。更新或回退时让二进制支持的版本与已校验的一对文件相匹配，不只换目录，也不混搭。生产独立核可信代理和日志脱敏。[直连和反代完整要求](../miniapps/precision-speed/ingress.md#配置与转发边界)

## 标准文字社区候选

本节适用于包含 `6a1813d` 的 Hub 候选；下方话题用法还需 `a6fb957`。本候选编写时的 `dev` 不支持此启用方式；社区自 `38dd283` 起改为标准装配，现行状态见[接入报告](../miniapps/precision-speed/api-integration-audit.md)。先准备独立回环 PostgreSQL 和[已登记的测试应用](applications.md#应用登记)。使用干净库走启动闭环；对已有库升级，先由数据库负责人确认旧写者已停、没有未裁定的旧 `pending` 帖子且锁预算获准。迁移遇 `pending` 会阻断，不改写库存。真实库存、微信权限和生产迁移另行验收。

编辑 `config/development.local.yaml`，在 `settings.platform.apps[]` 的目标条目保留 `key`、`id`、`wechat.app_id` 和各秘密引用，确认 `enabled: true` 并增加 `product: precision-speed`。社区不需要任何秘密或额外的 `products` 配置；不要重复创建 `settings` 或用不完整列表覆盖原应用清单。

仅演练读接口时不启用真实审核。获准启用文字审核后，使用同一应用的 `wechat.stable_token: true` 即可（`platform.content_safety.text` 缺省开，装配只缺稳定凭证；写 `enabled: false` 才停用文本审核）；缺审核时仍可读，投稿和回复不会公开并返回 `503`。

在候选目录以与启动相同的环境、模板和进程变量运行预检，再启动独立开发实例：

```sh
cargo loco config-check --environment development --target start
./scripts/dev
```

预检应打印「配置预检通过；未验证运行依赖。」它只校验引用声明，不读取秘密值。生产候选须使用独立迁移角色先显式迁移，HTTP 进程不执行 DDL；不在生产库照走本地命令。

将 `precision-speed` 和端口替换为测试应用键和本机实际端口：

```sh
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/community/posts?limit=1'
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/community/posts?limit=1'
```

第一条预期 `200`、空库 `items: []`、`Cache-Control: no-store` 和 `x-request-id`；第二条预期 `404`，没有跳转。通用、停用或未知应用请求新路径也返回 `404`。本人 `GET /precision-speed/community/me/context` 需要有效同应用 Bearer；缺失、无效或错应用返回 `401` 与唯一 Bearer 挑战，不降级。响应的 `canModerate` 读当前应用的维护角色表，可直接决定是否展示举报处理入口。游标无效（与列表不匹配、超过 30 分钟或无法解码）从首屏重新读取；审核或依赖失败不要换键补写。请求形状以候选的标准 OpenAPI 为准。

在此候选中，暂停目标应用的标准文字社区可移除该项 `product` 并重启，复查新路径 `404`；其他有产品绑定的应用不受影响。恢复时还原同一应用的原绑定，重新预检并复查公开读。不改应用 UUID、不执行 down、不接旧云。此步骤不证明跨实例写入已停止，也不代替真实迁移的停写验收。

### 关闭社区模块

社区是部署级模块：一个开关拿掉整组路由，不逐接口拦截。适用场景是这个部署不提供社区（例如合规或运营决定），不是「暂时隐藏发帖」之类社区内的功能调整——后者没有开关，也不应加。

- **前置**：已按上文登记并启用 `product: precision-speed` 的应用；本机 `config/development.local.yaml`（生产为 `production.local.yaml`）。不需要读游标密钥。
- **要改的文件和字段**：`settings.products.precision_speed.community.enabled`。`config/development.yaml` 与 `config/production.yaml` 已经由环境变量 `PS_COMMUNITY_ENABLED` 提供该键（默认 `true`），所以通常只需给服务进程设置 `PS_COMMUNITY_ENABLED=false`；也可以在 `.local.yaml` 里直接写 `community: { enabled: false }`。该块只有 `enabled` 一个键，写其他键会被预检拒绝。
- **同步小程序**：小程序仓的开关是源码常量 `communityEnabled`（`src/platform/wechat/community-env.ts`，不是环境变量）。改成 `false` 后重新构建并发布，底栏、`app.json` 的 `tabBar.list` 和说明页的举报处理入口都从它取值。它必须与 Hub 的 `PS_COMMUNITY_ENABLED` 同值；两边不做运行期同步，也不发探测请求。只关 Hub 不关小程序会让用户点进一个永远 `404` 的 tab。

```sh
cargo loco config-check --environment development --target start
PS_COMMUNITY_ENABLED=false ./scripts/dev
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/community/posts?limit=1'
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/candidates?has_system_proxy=false'
```

- **预期结果**：预检打印「配置预检通过；未验证运行依赖。」；第一条 `curl` 返回 `404`（不是 `503` 或 `403`），没有跳转；公开读、发帖、举报、`/me/context`、话题与配图五条媒体路径全部同样 `404`。第二条 `curl` 仍按候选规则返回 `200` 或 `503`，成绩路由不受影响。
- **失败判断**：社区路径返回 `503`/`403`/`401` 说明开关没有生效（多半是环境变量没有进到服务进程，或 `.local.yaml` 写错层级），看预检输出。`404` 但 `docs/api/openapi.json` 仍列出社区路径是正常的：OpenAPI 静态生成，不随部署配置变化。
- **恢复**：去掉 `PS_COMMUNITY_ENABLED` 或设回 `true`，确认游标密钥仍在进程环境里，重新预检并重启，复查公开读 `200`。小程序侧同步恢复构建并重新发布。已写入的帖子、举报与配图不受开关影响，只是关闭期间不可达。

### 标准文字社区与举报维护

只在候选仓内的[隔离专库](local.md#postgresql-与隔离验证)运行 `python3 tests/bruno/run.py text` 和 `python3 tests/bruno/run.py moderation`。`text` 检查标准文字/作者接口；`moderation` 打同一套标准路由的 `/precision-speed/community/reports**`，用合成维护角色行覆盖举报、队列、详情、下架、重放与跨应用拒绝。举报与维护的 4 个操作曾是仅测试环境可用的 `/test-community-cases/**` 夹具，现在随标准装配挂载，旧夹具前缀返回 `404`。授权只读 `precision_speed_community_moderation_maintainers` 角色表：非维护者读队列、读详情或处置得 `403`，未登录得 `401`，跨应用 `404`。`GET .../me/context` 的 `can_moderate` 读同一张表：表内有当前用户为 `true`，否则 `false`，撤销角色后立即变回 `false`；举报 `POST /reports` 不受这张表限制，任何已登录同应用成员都能举报他人公开文字。核对维护能力时在隔离专库插入一行角色再读该端点：

```sh
psql "$TEST_DATABASE_URL" -c "INSERT INTO precision_speed_community_moderation_maintainers VALUES ('<应用 UUID>','<用户 UUID>')"
curl --noproxy '*' -s -H 'Authorization: Bearer <同应用会话令牌>' 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/community/me/context'
```

预期首次响应为 `{"nickname":"<昵称>","canModerate":true}`；删除该行后同一请求立即变 `false`，同一个令牌读 `/reports` 也从 `200` 回到 `403`。缺表、错应用或旧版进程会让维护者仍得 `false`，不要据此隐藏入口而不查库。历史的[早期 R7](../miniapps/precision-speed/r7-runtime-verification.md)和[旧 R7+B2](../miniapps/precision-speed/r7-b2-runtime-verification.md)不适用于新版装配。图片和附件仍未开放。

### 话题搜索与聚合

在 `a6fb957` 的候选环境沿用上方社区配置，不加话题开关。空库可匿名搜索；替换本机端口与测试应用键：

```sh
curl --noproxy '*' -i 'http://127.0.0.1:5150/api/v1/apps/precision-speed/precision-speed/community/topics?query=%E5%AE%BD%E5%B8%A6&limit=20'
```

预期 `200 {"items":[]}`。在同一候选内用隔离库运行 `python3 tests/bruno/run.py topics`，依次验证合成发帖、搜索、聚合、删除和坏凭据。聚合路径是 `/topics/{topicId}/posts`；已知零帖为 `200` 空页，未知话题 `404`。聚合仅缺凭据时作为游客，坏凭据为 `401` 与单个 Bearer 挑战；搜索不读会话。非法查询 `422`，依赖或扫描预算失败 `503`，都不是空结果。公开概要显示前两项及 `remainingTopicCount`，详情保留全序；修订省略话题继承原选择，`[]` 清空。按[候选 OpenAPI](../api/README.md)核对请求形状。

停用或恢复沿用上方产品绑定说明，不执行逆迁移、不切旧后端。启用真实写入前须核同应用文字审核权限、停写及混版本隔离、库存和迁移锁预算；小程序页面与真机另行验证。

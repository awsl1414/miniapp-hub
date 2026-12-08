# 平台配置与切换

开发、测试和生产模板默认没有启用的小程序。配置文件的选择、覆盖及环境变量注入见[配置生效顺序](wiki/configuration.md#生效顺序)。普通 Loco `start` 从 `settings.platform` 装配平台能力；同层的 `telemetry` 配置遥测。网页采集作业参数位于 `settings.products.precision_speed.catalog`（`timeout_ms`、`concurrency`），不是顶层 `precision_speed_catalog`，也不再有 `sync_enabled`；顶层 `Settings` 只接受 `products`、`platform` 与 `telemetry`，写入旧顶层键会被预检拒绝。旧的固定源导入、同步、回退与健康任务已退役，见[目录说明](miniapps/precision-speed/catalog.md#现行采集与桥接)；[仓库调度配置](../config/scheduler.yaml)登记了默认不随启动运行的四条单环节作业（采集、桥接、健康测量、微信双栏同步），再加一个只在调度进程启动时按序预热一轮的证据链作业。D5 的同步槽、定时同步和目录发现通知不在现行配置中，见[能力状态](wiki/status.md#precision-speed-小程序)。未知键、重复 YAML 键、显式 `null` 域块、重复应用、旧 `capabilities` 键和互相矛盾的域声明都会阻止启动；单纯缺依赖只会跳过该域并告警。`routes` 与任务清单只表示入口已注册。

下面是虚构的单应用配置。不要将示例的标识和声明用于现有应用。

```yaml
settings:
  platform:
    private_files:
      enabled: false
    apps:
      - key: example
        id: 11111111-1111-4111-8111-111111111111
        enabled: true
        wechat:
          app_id: wx-example
          secret_env: EXAMPLE_WECHAT_SECRET
          stable_token: true
          callback:
            token_env: EXAMPLE_CALLBACK_TOKEN
            encoding_aes_key_env: EXAMPLE_CALLBACK_AES
        platform:
          content_safety:
            text:
              enabled: true
          customer_service:
            enabled: true
          profile:
            privacy:
              version: notice-v1
              purposes:
                - id: nickname
                  description: 展示本人昵称
                  dataTypes: [nickname]
        files:
          enabled: true
```

- `key` 供现有 URL 使用，UUID 供所有持久关联使用；UUID、应用键和微信 AppID 分别唯一，停用条目也要通过校验。`enabled` 必填；停用条目不可声明启用的子能力，且不会读取秘密或构造出站客户端。
- 域 = API 模块，每个域一个 `enabled`，**缺省全开**：写了 `enabled: false` 才关闭。读配置就能知道对客户端暴露哪些模块，不必再逐项点亮。域的开关与域内容（`version`、`purposes`、`origin`、密钥引用）分开表达，内容写错按内容错误报。
- 依赖不满足时**跳过该域并记一条 `warn`**，进程照常启动：`missing_stable_token`、`missing_callback`、`missing_private_files`、`invalid_origin`、`missing_secret` 是全部可用原因。启动失败只留给配置本身写错：未知键、旧键、非法取值、开关互相矛盾（例如 `profile.phone.enabled: true` 而 `profile.privacy` 没装配）、隐私声明用途与实际装配的能力不符。
- 装配结果按应用记日志：装好的域进 `app_assembled` 的 `domains` 字段（`info`），跳过的域各记一条 `capability_skipped`（`warn`），显式关闭的域只在 `capability_disabled`（`debug`）里出现。归档规则据此按 `domain` 与 `reason` 聚合。
- 秘密只写环境变量名。回调 Token 和 AES 密钥分别使用独立的大写引用，不跨应用复用值；禁止在配置中填明文，也不要输出渲染后的配置。
- 外部网络调用不在这里配置预算：微信换码、凭证刷新和各条审核链都用 Loco 的请求总预算 `server.middlewares.timeout_request.timeout`（`REQUEST_TIMEOUT_MS`，默认 30000 毫秒），也没有旧键别名。登录并发与每应用频率、稳定票据刷新并发和 T1 期限仍各自限流；没有跨实例共享配额。
- 文本审核（`platform.content_safety.text`）依赖 `stable_token`；资料隐私（`platform.profile.privacy`）没有外部依赖，但必须有 `version` 与 `purposes` 才算装配，只有昵称时的最小声明也是一份完整声明。没有文本审核时，设置非空昵称仍不可用。程序客服收件依赖安全回调，安全回调必须有实际消费者；普通 CLI 不获 K1 查询或清理权限。
- `platform.private_files.enabled` 控制 F1。必须同时配置 Loco `storage.kind: Local` 和绝对独占私有根，且不得与静态目录重叠。普通回收任务只解析设置并装配 Local；没有启用应用时也能回收已持久认领的旧代次。路径检查不能替代存储独占、备份及恢复验收。

## 可选 Redis

默认不连接 Redis，也不读取其秘密。有明确的开发联调需求时，才在开发配置的 `settings.platform` 内加入：

```yaml
redis:
  enabled: true
  uri_env: MINIAPP_REDIS_URI
```

用本机秘密注入或部署秘密管理器设置该环境变量，不要在 YAML 写入 URI 或用模板展开它。连接串只支持单节点、DB 0 和非空密码；对凭据中的保留字符做百分号编码。支持 `redis://` 和 `rediss://`，默认端口 6379，不接受查询参数、片段或免证书校验。连接用 RESP3 的 `HELLO 3 AUTH` 直接认证选定账号，认证失败不会换账号尝试。实例需支持 Redis 6 的 ACL 和 RESP3，实际部署按仍在维护的版本选型。

生产、自定义环境以及开发中的 DNS 或非私网地址仍须使用非 `default` 的具名 ACL 用户和 `rediss://`，并验证信任链与端点名称。只有 Loco 的 `development` 和 `test` 使用回环地址或 RFC1918 IPv4 字面量时，可省略用户名（URI 形状为 `redis://:<密码>@<主机>:<端口>`）或显式指定 `default`，二者都认证 `default`。只有这些地址可使用明文，明文 AUTH 无保密性；共享开发优先 TLS 和专用 ACL。专用账号从 `-@all` 起仅授予 `+ping`，无键、频道或客户端标识权限；开发兼容方式沿用实例已有的默认账号权限，不改变其配置，也不把连通测试作为最小权限证明。部署侧安装适用的 CA，本机回环证书不代表部署验收。不支持 Cluster、Sentinel 或 mTLS 客户端证书。

显式启用时，标准 `start` 在平台登记事务前完成连接、认证和 `PING`；失败则不发布运行态，但这不回滚 Loco 自己先前的数据库初始化。启动总预算 2.5 秒，单次连接尝试 1 秒、响应预算 500 毫秒，连接管理器至多额外尝试一次（带 40–100 毫秒退避）。日志在 debug 级记录发布时的 `ready` / `disabled`；失败仅报告固定类别，不记录连接串、秘密引用、地址或服务端响应。`routes`、`task`、`doctor` 不探测此 Redis，现有 HTTP 就绪探针仍不依赖它。

运行中断线由同一复用连接管理器恢复，故障命令不重放。后续操作需有包含等待重连在内的 500 毫秒期限；超时不表示写入未发生。重新认证持续失败时修正秘密后重启进程，不热换配置。当前没有数据消费者，不发送读写命令或运行周期探针。将来写入时，以可信部署标识、应用绑定和固定用途构造 `miniapp-hub:<部署>:<应用>:<用途>:v<版本>:<对象>`，ACL 只授予需要的命令与精确前缀。对象不得使用用户可控字符串、个人信息或微信标识；同一账号有多个前缀时，权限不能替代服务层绑定。强隔离用独立账号和工作负载或实例，不依赖 DB 编号。

本地不必常驻 Redis。需要验证时，将 `MINIAPP_TEST_REDIS_SERVER` 设为支持 TLS 的 redis-server 绝对路径，运行 `cargo test --locked --lib integrations::redis::tests -- --include-ignored`；无 TLS 试验材料时在末尾加 `--skip tls_requires_a_trusted_matching_endpoint`。TLS 用例仅在单次命令中注入 `SSL_CERT_FILE`、`MINIAPP_TEST_REDIS_CERT`、`MINIAPP_TEST_REDIS_KEY`，分别指向临时 CA、由它签发且 SAN 仅含 `IP:127.0.0.1` 的证书和对应私钥。测试只启动回环实例，不用现有 Redis 服务。清理由夹具停止进程并回收目录，临时证书材料由运行者清理。完整 CLI 验证另按[验证环境](../tests/README.md)准备隔离 PostgreSQL，再执行 `cargo test --locked --test platform_runtime_cli redis_start_requires_authentication_before_registration -- --ignored`。

## 从旧设置原地切换

| 旧设置（拒绝加载） | 替换位置（均相对于 `settings.platform`） |
| --- | --- |
| `miniapp_sessions.apps[]` | `apps[]`；`wechat_app_id` → `wechat.app_id`，`secret_env` → `wechat.secret_env` |
| `miniapp_sessions.wechat_timeout_ms` | 无同名替换：外部调用改用 `server.middlewares.timeout_request.timeout` |
| `wechat.stable_token_apps` | 对应应用的 `wechat.stable_token` |
| `wechat_callbacks.apps` | 对应应用的 `wechat.callback`，保留两项引用 |
| `wechat_text_safety` | 对应应用的 `platform.content_safety.text.enabled`，保留 `stable_token` |
| `wechat_customer_service.program_apps` | 对应应用的 `platform.customer_service.enabled` |
| `miniapp_profile_privacy.<key>` | 对应应用的 `platform.profile.privacy`，保留当前版本和用途内容 |
| `capabilities.*` | 已删除，不保留别名：写入即拒启并逐项列出新键路径（见下表） |
| `private_files.enabled` | `private_files.enabled`；Loco `storage` 保持原位 |

旧 `capabilities` 各键的迁移去向（启动失败时的错误信息会一次列全）：

| 旧键 | 新键（相对应用条目） |
| --- | --- |
| `capabilities.text_safety` | `platform.content_safety.text.enabled` |
| `capabilities.media_review` | `platform.content_safety.media`（`enabled` + `origin`） |
| `capabilities.customer_service_inbox` | `platform.customer_service.enabled` |
| `capabilities.profile_privacy` | `platform.profile.privacy` |
| `capabilities.phone_verification` | `platform.profile.phone` |
| `capabilities.profile_avatar` | `platform.profile.avatar.enabled` |

默认已反转为「开」：原来靠不写实现的「关闭」，迁到新键时必须显式写 `enabled: false`，否则该域会按依赖自行装配。迁移后启动一次，用 `app_assembled` 的 `domains` 与 `capability_skipped` 核对实际装配结果，再按需关掉多余的域。

核对持久库中的 `(id, key, wechat_app_id)` 与现行声明，再停止旧进程，一次替换配置和二进制后启动。已登记的三元组与已发布的当前声明原样复用；不重新分配 UUID，不丢会话，不删除遗漏项，不配置旧键别名。更换秘密只在新进程重新装配时生效，旧票据租约不能用于新绑定。用就绪探针、原应用 URL、现行声明和已有会话核对切换。

平台在全部依赖构造成功后才提交登记及声明；数据库事务内没有微信调用。提交应答未知时不发布服务运行态，不自动重试；从新连接核对持久状态再决定是否重启。框架自己的迁移与监听不在平台事务内；后续监听失败可能已留下一整批记录，不能据此判为回滚。

本地回环测试不代表获准连接真实微信或对外启用。正式启用需确认应用归属、微信资格和额度、真实 Secrets、A2 网关、F1 独占盘与恢复。未签多副本预算时只按单实例评估，不用副本数放大单进程额度。R1 不授予可信作业身份，不引入新事件分流或新公共协议。

# 平台配置与切换

开发、测试和生产模板默认没有启用的小程序。普通 Loco `start` 只接受 `settings.platform`；同层 `telemetry` 仍由日志模块处理。未知键、重复 YAML 键、显式 `null` 能力块、重复应用和无效能力依赖都会阻止启动。`routes` 与 `task` 的清单不表示已经装配。

下面是虚构的单应用配置。不要将示例的标识和声明用于现有应用。

```yaml
settings:
  platform:
    code_exchange_timeout_ms: 2000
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
        capabilities:
          text_safety: true
          customer_service_inbox: true
          profile_privacy:
            version: notice-v1
            purposes:
              - id: nickname
                description: 展示本人昵称
                dataTypes: [nickname]
```

- `key` 供现有 URL 使用，UUID 供所有持久关联使用；UUID、应用键和微信 AppID 分别唯一，停用条目也要通过校验。`enabled` 必填；停用条目不可声明启用的子能力，且不会读取秘密或构造出站客户端。
- 秘密只写环境变量名。回调 Token 和 AES 密钥分别使用独立的大写引用，不跨应用复用值；禁止在配置中填明文，也不要输出渲染后的配置。
- `code_exchange_timeout_ms` 仅在启用了会话时要求大于零且小于 Loco 已启用的请求总超时。开发/生产模板仍可通过 `WECHAT_TIMEOUT_MS` 设置此预算。登录并发与每应用频率、稳定票据刷新并发和 T1 期限仍各自限流；没有跨实例共享配额。
- T1 依赖 `stable_token`；资料声明可独立启用以提供读取、撤回及擦除。没有文本审核时，设置非空昵称仍不可用。程序客服收件依赖安全回调，安全回调必须有实际消费者；普通 CLI 不获 K1 查询或清理权限。
- `platform.private_files.enabled` 控制 F1。必须同时配置 Loco `storage.kind: Local` 和绝对独占私有根，且不得与静态目录重叠。普通回收任务只解析设置并装配 Local；没有启用应用时也能回收已持久认领的旧代次。路径检查不能替代存储独占、备份及恢复验收。

## 从旧设置原地切换

| 旧设置（拒绝加载） | 替换位置（均相对于 `settings.platform`） |
| --- | --- |
| `miniapp_sessions.apps[]` | `apps[]`；`wechat_app_id` → `wechat.app_id`，`secret_env` → `wechat.secret_env` |
| `miniapp_sessions.wechat_timeout_ms` | `code_exchange_timeout_ms` |
| `wechat.stable_token_apps` | 对应应用的 `wechat.stable_token` |
| `wechat_callbacks.apps` | 对应应用的 `wechat.callback`，保留两项引用 |
| `wechat_text_safety` | 对应应用的 `capabilities.text_safety` |
| `wechat_customer_service.program_apps` | 对应应用的 `capabilities.customer_service_inbox` |
| `miniapp_profile_privacy.<key>` | 对应应用的 `capabilities.profile_privacy`，保留当前版本和用途内容 |
| `private_files.enabled` | `private_files.enabled`；Loco `storage` 保持原位 |

核对持久库中的 `(id, key, wechat_app_id)` 与现行声明，再停止旧进程，一次替换配置和二进制后启动。已登记的三元组与已发布的当前声明原样复用；不重新分配 UUID，不丢会话，不删除遗漏项，不配置旧键别名。更换秘密只在新进程重新装配时生效，旧票据租约不能用于新绑定。用就绪探针、原应用 URL、现行声明和已有会话核对切换。

平台在全部依赖构造成功后才提交登记及声明；数据库事务内没有微信调用。提交应答未知时不发布服务运行态，不自动重试；从新连接核对持久状态再决定是否重启。框架自己的迁移与监听不在平台事务内；后续监听失败可能已留下一整批记录，不能据此判为回滚。

本地回环测试不代表获准连接真实微信或对外启用。正式启用需确认应用归属、微信资格和额度、真实 Secrets、A2 网关、F1 独占盘与恢复。未签多副本预算时只按单实例评估，不用副本数放大单进程额度。R1 不授予可信作业身份，不引入新事件分流或新公共协议。

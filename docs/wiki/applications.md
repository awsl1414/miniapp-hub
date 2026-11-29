# 应用登记与会话

[返回功能索引](README.md)

## 应用登记

平台维护者在所用环境的 `config/<环境>.yaml` 中声明 `settings.platform.apps`。标准模板是空表；应用启用后，服务端才会按 URL 中的应用键选择对应的微信凭证。参照[虚构单应用配置](../platform-configuration.md)，用稳定的 `key`、UUID 和微信 AppID 形成绑定，`wechat.secret_env` 只写环境变量名。开发联调使用合成绑定，不能把示例标识填入已有应用的声明。普通 `start` 检查配置、构造依赖并确认整批登记事务后才发布运行态。

- 本地复现登记、坏配置拒绝和重启复用：先准备 [R0 专库](local.md#postgresql-与隔离验证)，运行下面的真实 CLI 夹具。它自行生成配置及合成秘密并构造回环环境。

  ```sh
  cargo test --locked --test platform_runtime_cli real_start_validates_settings_and_commits_bindings_and_notices_together -- --exact
  ```

- 启动失败时先检查 YAML、重复键、旧配置名、秘密引用和能力依赖。遇到登记冲突，核对原先的三元组，不为绕过冲突换 UUID。提交结果未知时，由数据库负责人从新连接核对持久状态后再决定是否重启。迁移或监听失败也不等同于登记回滚。[配置切换与恢复](../platform-configuration.md#从旧设置原地切换) · [R1 验收](../../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md)
- 停用时移除该应用的启用能力并将其设为 `enabled: false`，重启验证对应入口返回 404。停用不删除身份或会话，也不撤销会话；按同一绑定恢复后，未到期且未撤销的会话仍可用。生产先签应用归属、微信资格、限额和秘密注入，再启用所需能力；不要在普通开发服务用合成 AppID 发起真实码兑换。

## 登录与会话

小程序接入方按当前应用绑定请求，客户端无需传 AppID、OpenID 或自报用户 ID。以下路径以 `/api/v1/apps/{app}` 为前缀；完整格式查 [OpenAPI](../api/openapi.json)。

1. 以 JSON `{"code":"<本轮一次性合成码>"}` 调用 `POST /sessions`；服务端返回 201 后，仅把不透明 `token` 用于该环境、该应用。
2. 使用 `Authorization: Bearer <本轮合成令牌>` 调用 `GET /me` 核对当前身份。
3. 用同一 Bearer 调用 `DELETE /sessions/current`，应返回 204；再次使用该令牌应返回 401。其他有效会话不受影响。

最小运行方式是按 [R0 与 Bruno](local.md#api-契约与-bruno) 执行 `python3 tests/bruno/run.py sessions`。示例进程替换微信登录，再由集合从 [POST 登录](../../tests/bruno/platform/sessions/post-login-a.bru) 起自动传递当轮令牌；不要将样例码投给正常微信客户端。会话是固定期限，未清理的到期记录也不可认证。写入权限与撤销在最终事务排序，已提交写入不会被撤销回滚。

- 404：核应用是否登记并启用。401：核应用、过期或撤销，丢弃失效凭据，仅在确认需要时重新登录。
- 400 `invalid_login_code`：检查一次性码是否失效或已用。并发限流按 `Retry-After` 退让；`WECHAT_TIMEOUT_MS` 必须短于 `REQUEST_TIMEOUT_MS`。遇到上游超时或结果未知，不自动重播同一个码；用请求 ID 对照[日志](local.md#探针和日志)，恢复后走新的显式登录。
- 维护者可用无参 `purge_miniapp_sessions` 清理已撤销或过期记录（单批最多 1000 条，默认不调度）。在 R0 专库以 `cargo test --locked --test mod purge_miniapp_sessions` 验证，保留仍有效会话；库不可用时暂停维护、恢复连接后核查，不手工删活跃身份。见[任务](../../src/tasks/purge_miniapp_sessions.rs)与[会话规格](../../openspec/specs/miniapp-sessions/spec.md)。

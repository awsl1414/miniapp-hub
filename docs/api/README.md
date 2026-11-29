# API 文档

## 生成和预览

```sh
cargo api-docs
npx --yes @scalar/cli@latest document serve docs/api/openapi.json --watch
```

`cargo api-docs` 从 Rust 源码导出 OpenAPI 3.1 JSON。导出和浏览文档均无需启动 Loco 或连接 PostgreSQL。接口变更时，将生成的 [`openapi.json`](openapi.json) 随 Rust 源码一起提交。[Scalar CLI 文档](https://scalar.com/tools/cli/getting-started)

## 接口范围

冻结导出有 24 个路径、31 个显式操作；不计框架隐式 HEAD 或不导出的 Loco 探针。

### 标准启动注册：11 路径、15 操作

除回调外，路径相对 `/api/v1/apps/{app}`。默认环境的应用列表为空，未启用应用或能力的入口拒绝请求。

| 路径 | 方法 |
| --- | --- |
| `/me` | GET |
| `/me/personal-data` | DELETE, GET |
| `/me/phone` | DELETE |
| `/me/phone-verifications` | POST |
| `/me/privacy-consents` | GET, POST |
| `/me/privacy-consents/{purpose}` | DELETE |
| `/me/profile` | GET, PATCH |
| `/privacy-notice` | GET |
| `/private-file-uploads/{upload}` | POST |
| `/sessions` | POST |
| `/sessions/current` | DELETE |
| `/speed-test-candidates` | GET |
| `/webhooks/wechat/apps/{app}` | GET, POST |

- 会话提供登录、当前身份及当前会话撤销；本人查询和撤销要求同应用 Bearer。
- P1 要求应用显式配置声明，声明可匿名读取；其余本人接口需同应用 Bearer。普通资料只返回昵称和修订。手机号验证与解绑按应用配置、默认关闭；完整手机号只在有合法绑定的本人副本中返回。
- F1 默认关闭，启用要求独占私有 Local 根。上传使用先 grant 后 file 的 multipart，无额外 Bearer；204 仅表示暂存。没有通用签发、完成、下载或列表 HTTP。
- `GET/POST /webhooks/wechat/apps/{app}` 是唯一绝对微信回调路径，按应用显式绑定、默认关闭；启动要求该应用至少有一个持久消费者（标准启动当前只有 K1 文本可用）。GET 原样回显挑战；POST 对已注册消费者只在提交或持久等价后回 `text/plain success`；被明确忽略的已验类型不等于业务收件，未注册且未标记忽略的类型不确认。A2 不使用 Bearer 或 JSON 错误信封。K1 复用 A2，不新增客服 HTTP；A1/T1 是内部端口。
- `precision-speed` 仅含匿名候选 GET，且按应用显式启用。`precision-speed-community` 仍独立展示受控社区操作。[候选入口与部署约束](../miniapps/precision-speed/ingress.md)
- `/_ping`、`/_health`、`/_readiness` 为 Loco 探针。P2 头像、K2、W1/W2、S1/S2 尚未正式接线；M1 媒体不属于小程序客户端路由。

### 仅受控注册：13 路径、16 操作

路径相对 `/api/v1/apps/{app}/community`。标准 Hooks 不构造社区实例；受控示例和夹具注入社区、文本替身和合成权限。B1 已验文字帖、回复、作者状态、删除、举报与维护；OpenAPI 的 202 和空富字段不证明待审帖子、话题、图片或附件已交付。举报待处理已有独立实现。

| 路径 | 方法 |
| --- | --- |
| `/me/context` | GET |
| `/me/drafts/{draftId}/submission` | GET |
| `/me/posts` | GET |
| `/me/posts/{postId}` | GET |
| `/moderation/reports` | GET |
| `/moderation/reports/{reportId}` | GET |
| `/moderation/reports/{reportId}/resolution` | POST |
| `/posts` | GET, POST |
| `/posts/{postId}` | DELETE, GET |
| `/posts/{postId}/replies` | GET, POST |
| `/posts/{postId}/submissions` | POST |
| `/replies/{replyId}` | DELETE |
| `/reports` | POST |

[交付与验证覆盖](../miniapp-platform-roadmap.md#交付与验证覆盖)区分冻结实测、静态对照和生产签收。

## 新增接口

1. 用 Loco 注册 `/api` 下的接口。在 handler 上使用 `#[utoipa::path]` 声明 HTTP 方法、完整路径、参数和响应。平台能力使用 `platform` 标签，Precision Speed 接口使用 `precision-speed` 标签。
2. 请求和响应 DTO 从 `utoipa::ToSchema` 生成 schema。分页响应引用具体的 `Page<T>` 类型。错误响应可用 `(status = 404, response = ApiError)` 引用共享定义，其中 `x-request-id` 是响应头。
3. 将标注后的 handler 放入 [`ApiDoc` 的 `paths(...)`](../../src/openapi.rs) 清单，再运行 `cargo api-docs` 更新 JSON。接口行为和验收场景继续记录在 OpenSpec。

CI 使用 `cargo api-docs --check` 检查导出文件是否同步。[路由请求测试](../../tests/requests/openapi.rs)在独立测试库先断言默认不注册社区，再显式注入受控社区，比较 `/api` 及其子路径和唯一微信回调的显式方法/路径差集。同时要求每个展示标签至少挂一个实际操作。候选真实回环测试另验条件 `Retry-After`、超时、HEAD、Allow 和 JSON，其他操作的协议由各自用例覆盖。

修改接口行为时，按 OpenSpec 验收场景补充或更新适用的 Bruno 用例，并与接口和 OpenAPI 一起提交。通过运行中的服务检查状态码、稳定错误码和关键响应字段。[Bruno 用例目录与运行方式](../../tests/bruno/README.md)

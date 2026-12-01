# API 文档

[多小程序 API 设计优化方案](multi-miniapp-design.md)记录平台与产品接口的目标边界，尚未实施。本页下方仍列现行契约。

## 生成和预览

```sh
make docs
```

`make docs` 先运行 `cargo api-docs --check`，校验通过后用 [Scalar CLI](https://scalar.com/tools/cli/getting-started) 预览现有 JSON 并监听文件变动，不会自动重写文件。打开 `http://127.0.0.1:8081`。不启动 Hub 或连接 PostgreSQL；需要 Node.js 和 `npx`，首次运行或更新 CLI 可能需要联网。Scalar CLI 的预览命令不提供绑定地址参数，仅在可信开发环境使用，不要把文档端口加到 FRP 或公网反代。端口占用时可运行 `make docs DOCS_PORT=8082`；以 `Ctrl+C` 停止。没有 Make 时可运行 `cargo api-docs --check && npx --yes @scalar/cli@latest document serve docs/api/openapi.json --watch --port 8081 --no-input`。

`make openapi` 封装 `cargo api-docs`，从 Rust 源码导出 OpenAPI 3.1 JSON，不需要数据库。接口变更时，将生成的 [`openapi.json`](openapi.json) 随 Rust 源码一起提交。只核对是否同步用 `make openapi-check`，不会重写文件。

## 接口范围

下文以当前 Hub `dev@f045c4d` 为准，按标准启动和受控装配区分入口。[该版本的 OpenAPI JSON](openapi.json)不包含 Loco 探针、框架隐式 HEAD 或仅供微信抓取审核图片的内部路由。

**未合入的标准社区候选 `a6fb957`：** 客户端标准册收录 `/api/v1/apps/{app}/precision-speed/community` 下 14 个操作，含话题搜索及聚合。微信回调单独导出到候选的 `docs/api/openapi-service.json`；旧社区根返回 `404`，举报和维护仅在合成夹具内。用[候选启停说明](../wiki/precision-speed.md#标准文字社区候选)在独享环境验证；不要把下方旧路径用于新客户端。

**未合入的公网自查候选 `4c40f51`：** `GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` 与隐式 HEAD 纯匿名。成功只返回 `ipAddress`；畸形查询 `400`、合法但有参数 `422`、限额 `429` 带正秒 `Retry-After`、关闭或来源无法确认 `503`。HEAD 同状态与配额，无正文。参见[自查用法及默认关闭验证](../wiki/precision-speed.md#自查本次连接的公网出口)。

**未合入的 V1 匿名选站候选 `6f7677e`：** 仅 `GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates`，只接收 `use_ip_hint` 和 `has_system_proxy`。旧根返回 `404`。标准装配无合格发布源时返回 `503`；合成 `200` 只由 Rust 验证，不代表客户可用。演练见[新版选站候选](../wiki/precision-speed.md#新版选站候选)。

### 标准启动注册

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
| `/me/profile/avatar` | DELETE, GET, HEAD |
| `/me/profile/avatar-uploads` | POST |
| `/me/profile/avatar-uploads/{id}/completion` | POST |
| `/privacy-notice` | GET |
| `/private-file-uploads/{upload}` | POST |
| `/sessions` | POST |
| `/sessions/current` | DELETE |
| `/precision-speed/speed-tests/candidates` | GET |
| `/webhooks/wechat/apps/{app}` | GET, POST |

- 会话提供登录、当前身份及当前会话撤销；本人查询和撤销要求同应用 Bearer。
- 资料功能要求应用显式配置声明，声明可匿名读取；其余本人接口需同应用 Bearer。普通资料返回昵称和修订；启用头像时，`avatar` 分别表达当前有效图和在途候选。手机号验证与解绑、头像默认关闭；完整手机号只在有合法绑定的本人副本中返回。[本人资料用法](../wiki/privacy.md)
- F1 默认关闭，启用要求独占私有 Local 根。上传使用先 grant 后 file 的 multipart，无额外 Bearer；204 仅表示暂存。没有通用签发、完成、下载或列表 HTTP。
- `GET/POST /webhooks/wechat/apps/{app}` 是唯一微信消息回调路径，按应用显式绑定、默认关闭；可为该应用挂载客服文本或媒体审核回执等实际持久消费者。GET 原样回显挑战；POST 对已注册消费者只在提交或持久等价后回 `text/plain success`；被明确忽略的已验类型不等于业务收件，未注册且未标记忽略的类型不确认。A2 不使用 Bearer 或 JSON 错误信封；K1 不新增客服 HTTP。[回调用法](../wiki/wechat.md#安全回调)
- `precision-speed` 仅含匿名候选 GET，且按应用显式启用。`precision-speed-community` 独立展示受控社区操作。[候选入口与部署约束](../miniapps/precision-speed/ingress.md)
- K2 客服回复、W1/W2 反馈、S1/S2 订阅尚未正式接线。M1 的审核图字节入口只供微信，不属于小程序客户端路由。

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

1. 用 Loco 注册 `/api` 下的接口。在 handler 上使用 `#[utoipa::path]` 声明 HTTP 方法、完整路径、参数和响应。平台能力使用 `platform` 标签；精准测速候选与受控社区分别使用 `precision-speed` 和 `precision-speed-community` 标签。
2. 请求和响应 DTO 从 `utoipa::ToSchema` 生成 schema。分页响应引用具体的 `Page<T>` 类型。错误响应可用 `(status = 404, response = ApiError)` 引用共享定义，其中 `x-request-id` 是响应头。
3. 将标注后的 handler 放入 [`ApiDoc` 的 `paths(...)`](../../src/openapi.rs) 清单，再运行 `cargo api-docs` 更新 JSON。接口行为和验收场景继续记录在 OpenSpec。

CI 使用 `cargo api-docs --check` 检查导出文件是否同步。[路由请求测试](../../tests/requests/openapi.rs)在独立测试库先断言默认不注册社区，再显式注入受控社区，比较 `/api` 及其子路径和唯一微信回调的显式方法/路径差集。同时要求每个展示标签至少挂一个实际操作。候选真实回环测试另验条件 `Retry-After`、超时、HEAD、Allow 和 JSON，其他操作的协议由各自用例覆盖。

修改接口行为时，按 OpenSpec 验收场景补充或更新适用的 Bruno 用例，并与接口和 OpenAPI 一起提交。通过运行中的服务检查状态码、稳定错误码和关键响应字段。[Bruno 用例目录与运行方式](../../tests/bruno/README.md)

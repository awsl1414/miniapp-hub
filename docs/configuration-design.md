# 配置设计分析

[架构与运行边界](architecture.md#运行与配置) · [配置使用指南](wiki/configuration.md) · [部署与恢复](wiki/deployment.md)

Miniapp Hub 沿用 Loco 的环境配置，不需要另建配置中心。Loco 负责加载进程配置，平台负责应用身份和共用能力的装配，各业务模块负责自己的策略。当前最值得改进的是在取密、联网或写库前发现配置错误，并说明每种诊断能验证到哪一层。

## 配置如何生效

| 环节 | 当前设计 |
| --- | --- |
| 选择环境 | CLI 的 `--environment` 优先于 `LOCO_ENV`，随后才是 `RAILS_ENV`、`NODE_ENV` 和 `development`。`LOCO_CONFIG_FOLDER` 指定唯一的查找目录，不是在默认 `config/` 之上再加一层。 |
| 渲染与合并 | `<环境>.yaml` 与可选的 `<环境>.local.yaml` 先分别用进程环境渲染，再解析并合并。对象逐键覆盖，标量和列表整体替换；覆盖 `settings.platform.apps` 必须提供完整清单。基础生产模板缺少 `HOST` 或 `DATABASE_URL` 时会在渲染阶段报错，即使覆盖文件为对应字段设置了值。 |
| 注入秘密 | 主机的 [`scripts/dev`](../scripts/dev) 固定选择 `development`，读取根 `.env`，终端已导出的值优先；直接运行 Loco 不自动读取 `.env`。[开发 Compose](../compose.yaml) 使用镜像的 `production` 模板，只传入明确列出的变量。数据库 URI 由 Loco 渲染；微信、回调和 Redis 的业务配置只保存秘密引用，由启用对应能力的进程按需读取。 |
| 装配业务 | [`settings.platform`](platform-configuration.md) 集中声明应用 UUID、路由键、微信 AppID 和能力。平台先构造启用的依赖，再用同一事务核对应用登记和声明，确认提交后才发布运行态。遥测、精准测速目录和独立调度有各自的配置边界；普通 HTTP 启动不启动独立调度。 |

保持应用清单为空时，首次启动只需要 PostgreSQL；停用的应用仍须有合法身份绑定，但不会读取应用秘密或创建出站客户端。平台事务失败不会发布半装配的运行态；Loco 的数据库迁移在平台装配之前，不属于这笔事务。参见[平台运行规格](../openspec/specs/platform-runtime/spec.md#requirement-平台仅在确认提交后发布运行态)和[平台配置参考](platform-configuration.md#从旧设置原地切换)。

开发库与验证专库是不同用途。`config/test.yaml` 的数据库地址故意不可连接；写入测试通过 `TEST_DATABASE_URL` 和[专库护栏](../tests/README.md)验证库、角色和权限，并为每轮建立隔离 schema。单独使用 `--environment test` 不会获得这些保护。

## 诊断能证明什么

| 检查 | 能证明 | 不能证明 |
| --- | --- | --- |
| `./scripts/dev routes` | 框架配置可加载、数据库可连接、路由可列出；不执行迁移。 | 平台配置有效、应用已启用，或外部能力已装配。 |
| `doctor` | 所列框架检查的状态；不输出完整渲染配置。 | `start` 的平台装配一定成功。 |
| `/_health`、`/_readiness` | 前者验证 HTTP 进程响应，后者检查 PostgreSQL 等框架依赖。 | 微信能力可用、平台 Redis 仍可用、私有盘具备恢复条件，或定时作业已经启用。 |

实际操作和故障判断见[本机探针和日志](wiki/local.md#探针和日志)及[部署验收](wiki/deployment.md#迁移启动与验收)。

## 改进建议

以下是设计建议，不代表已实现或已在部署环境验证。

1. **在登记前拒绝首尾带空白的微信 AppID。** [`Binding::new`](../src/platform/applications/mod.rs#L33) 用 `trim()` 判空，但保留原串。首次误填可被[持久化](../src/models/miniapp_applications.rs#L22)，之后用同一 UUID 和路由键填入正确值会触发绑定冲突。在登记边界拒绝这种输入，并补上失败前未写入登记的回归测试；不要静默改写已有绑定。
2. **先做纯配置校验，再探测依赖。** [运行态装配](../src/platform/runtime.rs#L191) 目前可能先连接 Redis，再校验测速候选配置；[文件回收](../src/tasks/miniapp_private_file_reap.rs#L16) 不装配 Redis，却可能被共享解析器拒绝的 Redis 配置结构拦住。保留严格的公共结构和身份约束，由各消费方校验自己用到的语义。复用这部分纯校验提供不取密、不联网、不写库的预检；把依赖可用性和作业主机文件检查留给实际运行入口。
3. **用部署清单落实迁移分工。** [生产模板](../config/production.yaml#L32) 的 `DB_AUTO_MIGRATE` 默认开启，但[部署指南](wiki/deployment.md#迁移启动与验收)建议单独运行迁移作业，并在 HTTP 副本显式关闭自动迁移。应由部署清单写明这两个角色的配置和权限，不依赖操作者记住覆盖值。
4. **让环境示例与验证护栏一致。** [`.env.example`](../.env.example#L5) 的 `TEST_DATABASE_URL` 使用开发账号，无法通过[测试角色检查](../tests/common/db.rs#L50)。建议将其改成注释占位并链接专库说明，避免复制模板后误以为已具备写入验证条件。

建议先落实 AppID 校验和无副作用预检，两项都不需要改变现有 YAML 布局或覆盖规则。

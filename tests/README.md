# 验证环境

Rust 写入测试和五个 Bruno 示例只接受同一个专库约定：显式通过 `TEST_DATABASE_URL` 注入 `postgres://miniapp_hub_test_runner:<密码>@127.0.0.1:<端口>/miniapp_hub_test`（也支持 `[::1]`）。密码中的 URI 保留字符须百分号编码。不允许 DNS、套接字、代理、转发端点、查询参数、片段、隐式端口或 `PG*` 环境变量；运行者不要打印 URI。测试配置文件的数据库字段故意不可连接，使用正常 Loco CLI 的 `-e test` 不会走此测试护栏。

专库必须由运行者明确授权，在仅监听回环的新 PostgreSQL 实例上准备。不要使用开发或生产实例，即使它们也是回环。管理员创建数据库和 `miniapp_hub_test_runner` 登录角色，通过不记录输入的本地方式赋予一次性合成密码。该角色不得拥有数据库、加入其他角色或拥有超级用户、创建角色/数据库、复制、绕过行安全等权限。在专库撤销 `public` 上公共角色的 `CREATE`，仅向测试角色授予专库的 `CONNECT, CREATE`，不向它授予其他 schema 或表的权限。实例和角色由管理员回收，测试只创建、迁移和删除自己的 schema。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
cargo test --workspace --locked
python3 tests/bruno/run.py all
```

缺少专库或护栏未通过会让带数据库的测试明确失败，不会忽略用例。无需数据库的针对性检查例如 `cargo test --locked --test diagnostic_cli`、`cargo test --locked --test mod openapi`。后者仍对照实际 `App::routes`，但没有就绪探针的 PostgreSQL 验证；真实就绪探针仍由 `platform_runtime_reports_health_and_records_safe_telemetry` 和 Bruno 冒烟覆盖。

| 原验证面 | 当前隔离行为 |
| --- | --- |
| 模型、会话请求、清理任务 | 各用例从完整迁移的空 schema 启动，保留同用例内清空重建、任务批次与注册约束断言。 |
| 运行探针与遥测 | 就绪和真实依赖追踪用专库；仅检查路由、健康日志或静态规范时不连库。 |
| A1、A2、T1、P1、K1 | 保留合成微信、接收表、应用注册与路由装配。T1 无数据库的传输用例继续独立运行。 |
| F1 | 文件目录按夹具分离，新连接使用原 schema，保留完整迁移及最后一项回退断言。 |
| Precision Speed | 目录迁移仍截至目录准入版本并测试回退；社区审核仍使用真实路由及专库，保留并发和回执断言。 |
| Bruno | 同一个 Rust 护栏，逐套启动新 schema，冒烟只执行一次；详见 [运行说明](bruno/README.md)。 |

每轮新建随机 `verify_` schema；数据库连接进入连接池前核验服务器地址、库、会话角色、角色权限、schema 归属与搜索路径。已运行的迁移、测试返回错误或断言失败都走同一清理；正常退出和 Bruno Ctrl+C/TERM 等待清理完成。`SIGKILL`、数据库断开或进程崩溃不能保证清理。新轮不会复用任何旧 schema，也不自动扫描或删除同前缀的其他轮次。批次异常后停止所有夹具，由专库管理员确认没有活跃用例后销毁整个一次性实例；不在共享实例上按前缀批量删除。

## 会话撤销与写入顺序

`patch_and_revoke_serialize_at_final_authorization` 和 `reply_and_revoke_serialize_at_final_authorization` 走真实 PATCH、发回复和 DELETE 路由。合成审核先暂停；撤销先行时，在本轮 schema 的 UPDATE 触发器中暂停已取得会话行锁的撤销请求，再释放审核并观察最终会话查询正在等撤销。写入先行时，阻塞资料写入或父帖行锁，观察写入已通过最终授权、撤销正在等当前写事务后再释放业务锁。断言本人副本、资料行、社区回复、昵称、计数和回执，而不是根据响应到达顺序猜测提交顺序。

F1 的上传路由和暂存领取模型用 `NOWAIT` 探测等待会话时槽位未锁。模型测试还将文件时钟推进到期限等号，确认不会登记新的代次。锁观测只读独立专库的 PostgreSQL 系统视图，不增加应用诊断入口。

运行时诊断使用 `cargo loco doctor --environment development` 或镜像中的 `doctor --environment production`。诊断仅保留检查名称和状态，不提供完整渲染配置；`--config` 与 `-c` 在加载配置前拒绝。查看参数使用 `doctor --help`。

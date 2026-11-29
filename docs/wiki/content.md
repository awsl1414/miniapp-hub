# 私有文件与内容安全

[返回功能索引](README.md)

## 私有文件

供平台和业务后端集成私有图片暂存、净化和精确引用。F1 默认关闭。要显式装配，配置 `settings.platform.private_files.enabled: true` 及顶层 `storage.kind: Local`、`storage.path`（绝对、独占私有根，不与静态目录重叠），并启用所属应用。`POST /api/v1/apps/{app}/private-file-uploads/{upload}` 已注册；它需要业务内部签发的有效用途绑定 grant，不需要额外 Bearer。当前没有通用 HTTP 签发、封存、下载、列表，也没有已接通的头像或社区图片消费者。

1. 按 [R0 与 Bruno](local.md#api-契约与-bruno) 运行 `python3 tests/bruno/run.py files`。夹具用临时私有根和合成身份签发当轮 grant，不导出或重用它。
2. 对照[有效上传用例](../../tests/bruno/platform/private_files/valid.bru)：multipart 按顺序传 `uploadGrant` 和 `file`；204 只表明暂存。内部封存净化、授权读、绑定/释放及精确代次只在 [Rust 夹具](../../tests/fixtures/miniapp_private_files_f1/)和[生命周期验收](../private-file-lifecycle-verification.md#验证及复现)验证。业务接入要按当前权限重验精确引用，不能从磁盘路径反推授权。
3. 404 核对应用、grant 和期限，413 核对上传限体，422 核字段与格式，409 查是否已封存，503 查存储和已认领代次。未知提交先按原业务键和精确引用读回；不要换新的槽位盲目补写或根据 HTTP 失败删除文件。

## 私有文件回收

运行方的无参任务 `miniapp_private_file_reap` 独立读取相同的 F1 开关和私有根，不需要读取微信秘密，也不登记应用。默认无调度。先在 R0 专库用实际 CLI 夹具验目标代次被回收且旁路文件不变：

```sh
cargo test --locked --test platform_runtime_cli real_reap_is_storage_only_and_keeps_neighbor_files -- --exact
```

任务只处理台账里的合格代次；`needs_recheck` 不是已删除，`failed` 非零先查私有根、权限、存储和台账，保留复查记录，不按目录递归清空。绑定对象及无归属凭据的旧封存不自动回收。停用 F1 时，可先停入站并在同一私有根下保留受控回收窗口；关闭 F1 设置后回收任务也不可用。正式启用前单独签收独占持久盘、Linux 权限、网关限体/超时、盘库备份恢复及调度，不能把容器层当作持久盘。[F1 主规格](../../openspec/specs/miniapp-private-files/spec.md) · [升级与签收](../private-file-lifecycle-verification.md#升级与签收)

## 文本内容安全

给业务后端：T1 是内部同步文字判定，默认关闭，没有通用审核 HTTP。对同一启用应用配置 `wechat.stable_token: true` 和 `capabilities.text_safety: true`，通过[同应用可信主体与稳定凭证](wechat.md#微信稳定凭证)使用；不要接收客户端自报 OpenID 或审核场景。标准启动中可由 P1 非空昵称消费，社区受控入口仍使用替身。

```sh
cargo test --locked --lib miniapp_text_safety_t1
```

此过滤器运行回环替身的传输用例；P1 端到端请求用 `privacy` 套件。只接受明确通过，拒绝时让用户修改，暂不可用时不保存待审核值，也不在同一次调用里自动重发。生产条件另核微信接口资格、近期访问和额度；想停用时关闭应用的文本审核开关并重启，非空昵称写入随即不可用，保留 P1 读取与行权。见[T1 规格](../../openspec/specs/miniapp-content-safety/spec.md)及[图片审核状态](status.md#手机号头像与图片审核)。

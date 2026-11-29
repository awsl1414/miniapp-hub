# 私有文件与文本审核

[返回使用指南](README.md)

## 私有文件

供已具备上传签发能力的业务方和负责存储的运行人员使用。默认关闭。先准备**绝对、独占、不可被静态站点访问**的私有根，仅给应用账号必要权限。以下合并到 `config/development.local.yaml`（部署用相应配置），把目录换成自己的；保留已登记且启用的应用：

```yaml
storage:
  kind: Local
  path: /tmp/miniapp-private-example
settings:
  platform:
    private_files:
      enabled: true
```

重启后向业务签发方取得该应用、上传槽位、用途对应的有效上传 grant。没有已接入的签发方时，单靠开关不能签发：当前没有通用签发、封存、下载或列表 HTTP，也没有头像或社区图片消费者。不要把存储路径拼成 URL。已有授权参数时，按顺序传两段 multipart，不需要另加 Bearer：

```sh
API=http://127.0.0.1:5150/api/v1/apps/example
# UPLOAD 为该流程返回的槽位，GRANT 为本轮凭据；FILE 换成本机合成 JPEG
FILE=./synthetic.jpg
printf '%s' "$GRANT" | curl -sSi "$API/private-file-uploads/$UPLOAD" \
  -F 'uploadGrant=<-' -F "file=@$FILE;type=image/jpeg"
```

`204` 表示暂存，不能用它证明封存成功或访问获准。可放心试用的离线方式：准备[隔离专库](local.md#postgresql-与隔离验证)，运行 `python3 tests/bruno/run.py files`。它替你签发当轮 grant、准备临时目录和合成图片，然后执行[有效上传](../../tests/bruno/platform/private_files/valid.bru)等请求；不导出 grant。

`404` 核应用、grant 和期限；`413` 核大小；`422` 核字段顺序与格式；`409` 查是否已封存；`503` 查私有根和权限。结果不明由签发方核对原槽位，不盲目开新槽位或删文件。生产另验网关限体/超时、容器挂载、独占盘及盘库恢复。

## 私有文件回收

运维人员选中使用同一已迁移数据库、已启用私有文件和**同一私有根**的配置后，执行无参任务。本机示例：

```sh
(
  set -a
  . ./.env
  set +a
  cargo loco --environment development task miniapp_private_file_reap
)
```

默认无调度。它永久回收一批符合条件的私有对象，不会扫描或递归清空文件夹；不需要微信秘密。输出 `confirmed=… needs_recheck=… failed=…`；`needs_recheck` 不代表删除已确认，`failed` 非零命令失败，查目录、权限和存储后由运行方复查，不手工删旁路文件。关功能前先停新上传，按原根保留受控回收窗口；关闭 `private_files.enabled` 并重启后，上传和回收都不可用。恢复时不要换路径冒充原根。

[私有文件与盘库恢复参考](../private-file-lifecycle-verification.md#升级与签收)

## 文本内容安全

给需要保存昵称的应用。默认关闭；没有通用审核 HTTP。在本机 `config/development.local.yaml`（部署用对应配置）里，给目标应用条目的 `wechat` 添加 `stable_token: true`，给同一条目的 `capabilities` 添加 `text_safety: true`，并保留原微信秘密和[隐私声明](privacy.md#本人资料与隐私)。重启后按隐私页取得同意并提交 `PATCH /api/v1/apps/{app}/me/profile`，通过时 `200`；拒绝时 `422`，暂时不可用时 `503`，不保存待审核昵称。生产还需核微信接口资格、近期访问、额度；离线用 `python3 tests/bruno/run.py privacy` 查看通过、拒绝和不可用三种结果，受控社区另用合成判定。

不让客户端传 OpenID 或审核场景。拒绝让用户修改；不可用先恢复微信依赖，再由用户重新发起。停用时去掉 `text_safety` 或设为 `false` 并重启，保留声明可继续读取、撤回和擦除，但不能再写非空昵称。[文本审核规格](../../openspec/specs/miniapp-content-safety/spec.md) · [图片审核状态](status.md#手机号头像与图片审核)

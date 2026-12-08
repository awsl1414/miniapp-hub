# 私有文件与内容审核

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

重启后向业务签发方取得该应用、上传槽位、用途对应的有效上传 grant。没有已接入的签发方时，单靠开关不能签发：当前没有通用的完成或列表 HTTP，目前仅[本人头像](privacy.md#设置和清除本人头像)已接入图片业务。不要把存储路径拼成 URL。字节上传走 `/platform/files/{uploadId}`，`PUT` 与 `POST` 同义；小程序只能用 `wx.uploadFile` 发出的 `POST`。表单是先 `uploadGrant` 后 `file` 的两段 multipart，除表单凭据外还要带同应用会话 Bearer：

```sh
API=http://127.0.0.1:5150/api/v1/apps/example
TOKEN=...  # 该应用的有效会话令牌
# UPLOAD 为该流程返回的槽位，GRANT 为本轮凭据；FILE 换成本机合成 JPEG
FILE=./synthetic.jpg
printf '%s' "$GRANT" | curl -sSi -X PUT "$API/platform/files/$UPLOAD" \
  -H "Authorization: Bearer $TOKEN" \
  -F 'uploadGrant=<-' -F "file=@$FILE;type=image/jpeg"
```

小程序端把 `-X PUT` 换成默认的 `POST`（`wx.uploadFile` 只能发 POST multipart），表单与响应完全相同。`204` 表示暂存，不能用它证明封存成功或访问获准。可放心试用的离线方式：准备[隔离专库](local.md#postgresql-与隔离验证)，运行 `python3 tests/bruno/run.py files`。它替你签发当轮 grant、准备临时目录和合成图片，然后执行[有效上传](../../tests/bruno/platform/private_files/valid.bru)等请求；不导出 grant。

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

给需要保存昵称的应用。文本审核域 `platform.content_safety.text` 缺省开，装配只缺稳定凭证，写了 `enabled: false` 才关；没有通用审核 HTTP。在本机 `config/development.local.yaml`（部署用对应配置）里，给目标应用条目的 `wechat` 添加 `stable_token: true`，并保留原微信秘密和[隐私声明](privacy.md#本人资料与隐私)。重启后按隐私页取得同意并提交 `PATCH /api/v1/apps/{app}/platform/profile`，通过时 `200`；拒绝时 `422`，暂时不可用时 `503`，不保存待审核昵称。生产还需核微信接口资格、近期访问、额度；离线用 `python3 tests/bruno/run.py privacy` 查看通过、拒绝和不可用三种结果，受控社区另用合成判定。

不让客户端传 OpenID 或审核场景。拒绝让用户修改；不可用先恢复微信依赖，再由用户重新发起。停用时写 `platform.content_safety.text.enabled: false` 并重启，保留声明可继续读取、撤回和擦除，但不能再写非空昵称。[文本审核规格](../../openspec/specs/miniapp-content-safety/spec.md)

审核的时限就是请求本身的时限（`REQUEST_TIMEOUT_MS`，默认 30000 毫秒），没有单独的审核预算，全仓对应关系见[请求与依赖超时](timeouts.md)。凭证由进程级缓存后台刷新、约两小时轮换，因此轮换后或进程重启后的第一个提交要连凭证一起等，冷路径约 0.8 秒：这次提交较慢是正常的，应成功。发帖返回 503 且 `details.kind` 为 `review_unavailable` 时是审核链路失败关闭，不是内容被拒；按日志的 `operation=wechat.msg_sec_check.*` 与 `outcome` 判：`upstream_unavailable` 带 `errcode`（`43104` 是 OpenID 与 AppID 不匹配，换过 AppID 时先查旧身份），`token_unavailable` 是取凭证失败，都要先修依赖而不是重试内容，`timeout` 是链路走完了请求总预算。依赖完全挂死、一直等到请求总预算时，请求层直接返回 `408 request_timeout`，同样没有写入内容，客户端换键重试即可。已落成 `reviewUnavailable` 的草稿不用改内容，用同版本 `retryUnchanged` 重提会重新审核；`Idempotency-Key` 相同的重放只返回原结果，重试要换键。

## 图片异步审核

M1 缺省不装配（缺依赖时跳过并告警），供已获准的业务后端使用。已接入[本人头像](privacy.md#设置和清除本人头像)，社区未接入；没有通用客户端送审或下载操作。生产须先确认本应用的微信审核许可和额度、业务用途和撤销流程、[私有盘与备份恢复](../private-file-lifecycle-verification.md#升级与签收)，并验收微信能从批准的 HTTPS 主机拉图。

1. 启用上方 F1 私有文件和同应用的 [稳定凭证与安全回调](wechat.md)。在该应用条目的 `platform.content_safety.media` 下写 `origin`，例如 `https://media.example.invalid`；该值是部署批准的 HTTPS 源，不含路径、凭据、查询或片段。保留该应用的其他配置。
2. 网关仅在获准主机转发原始精确取图路径，禁止从备用主机或客户端直达原站；不改写、不重定向、不缓存。在访问日志、WAF、限流错误页和追踪里隐藏原始 URL 与票据，不信任外部请求 ID。受控验证不等于生产已允许访问。
3. 业务后端登记待审核图片后，使用与 HTTP 服务相同的数据库、私有根和应用设置执行领取。默认无定时调度。本机从项目根目录运行，将 `example` 替换为实际应用键：

   ```sh
   (
     set -a
     . ./.env
     set +a
     cargo loco --environment development task sweep_media_reviews app:example
   )
   ```

   `claimed` 是本批已认领的尝试数，`expired_receipts_removed` 是已清理的到期回执数。业务后端负责根据当前版本的审核结果决定发布。

生产许可和网关验收齐备后再启用。[隔离验收与技术设计](../../openspec/changes/archive/2026-11-30-add-miniapp-private-content/design.md)

取图 `404` 先核目标应用开关、票据和 F1 证据期限、撤销及代次；`503` 查数据库、私有盘完整性和并发预算。受理未确认先核对原尝试，不换尝试补发。停用先暂停该应用的任务并由域撤销相关尝试，再写 `platform.content_safety.media.enabled: false`、重启并关闭网关入口；若该应用不再有任何回调消费者，也移除其回调声明。恢复前先核对原台账和私有盘。

[图片审核规格](../../openspec/specs/miniapp-content-safety/spec.md#requirement-专用审核取图)

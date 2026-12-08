# 本人资料、同意与擦除

[返回使用指南](README.md)

## 本人资料与隐私

供需要在小程序展示声明、采集昵称或提供本人行权的接入方使用。资料隐私域缺省开，但没有声明内容不算装配：写了 `version` 与 `purposes` 才生效，不写就跳过。先[登记应用并取得会话](applications.md)；在 `config/development.local.yaml` 的目标应用条目内（与 `wechat` 同级；生产选相应配置），合并：

```yaml
platform:
  profile:
    privacy:
      version: notice-v1
      purposes:
        - id: nickname
          description: 展示本人昵称
          dataTypes: [nickname]
```

示例声明只供本机；实际版本、目的和文案须获批准。非空昵称还需[文本审核](content.md#文本内容安全)，读取、撤回和擦除不需要审核。重启；用实际 URL 替换 `API`，使用当前应用新会话的 `TOKEN`（按[会话页](applications.md#登录与会话)读取，勿记录）。下面的修改和擦除只在自己的隔离账号演练。

```sh
API=http://127.0.0.1:5150/api/v1/apps/example
# 200：读声明；展示现行版本和用途，由用户亲自选择
curl -sSi "$API/platform/privacy/notice"
curl -sSi "$API/platform/privacy/consents" -H "Authorization: Bearer $TOKEN"
# 204：确认同意后，使用现行版本
curl -sSi "$API/platform/privacy/consents" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"purpose":"nickname","noticeVersion":"notice-v1"}'
# 200：取本人当前 revision
curl -sSi "$API/platform/profile" -H "Authorization: Bearer $TOKEN"
# 200：存入审核通过的昵称；将 0 换为读取的 revision
curl -sSi -X PATCH "$API/platform/profile" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"expectedRevision":0,"nickname":"示例昵称"}'
# 204：撤回后不能再设置非空昵称，可用当前 revision PATCH nickname:null 清空
curl -sSi -X DELETE "$API/platform/privacy/consents/nickname" -H "Authorization: Bearer $TOKEN"
# 200：取得本域本人副本
curl -sSi "$API/platform/privacy/data" -H "Authorization: Bearer $TOKEN"
```

副本和擦除请使用 `/platform/privacy/data`；旧 `/me/personal-data` 的 GET 和 DELETE 都返回 `404`，不会重定向。

完成明确的擦除确认后，才运行以下请求。缺少确认头或确认值错误会返回 `422`；确认后应收到 `204`，再读本人副本确认资料和同意为空。它不注销账号、不撤销会话，也不删除社区、客服、其他文件或备份。本人头像会即时断读并登记释放。声明换版要重新展示并征求同意；不自动沿用旧版本。

```sh
curl -sSi -X DELETE "$API/platform/privacy/data" -H "Authorization: Bearer $TOKEN" \
  -H 'X-Confirm-Erase: profile-privacy'
curl -sSi "$API/platform/privacy/data" -H "Authorization: Bearer $TOKEN"
```

没有实际审核或微信权限时，按[离线准备](local.md#api-契约与-bruno)运行 `python3 tests/bruno/run.py privacy`。它为本轮自动准备会话和审核结果，执行同意、昵称写入、撤回和确认擦除。[对应请求](../../tests/bruno/platform/profile_privacy/)

遇到 `409` 先重读声明/同意、当前修订号或状态；`422` 核对字段、确认头及是否审核拒绝；`503` 查审核依赖，恢复后由用户再发起。`401` 核会话，`404` 核该应用的声明配置。要停止设置非空昵称，可关文本审核、保留声明与行权；移除声明并重启会关闭整组入口但不擦库，先安排替代行权渠道。普通资料保留 `revision` 和 `nickname`，不含完整号码；仅启用头像的应用返回真实 `avatar`，没有旧占位字段。

## 设置和清除本人头像

头像域缺省开，但要等图片审核与隐私声明都装配后才成立，缺依赖时跳过并告警。先按[私有文件](content.md#私有文件)准备独占目录，按[图片异步审核](content.md#图片异步审核)配置同一应用的稳定凭证、安全回调和专用 HTTPS 源。真实启用还须通过应用用途与微信资格审批、网关路径及日志验收、R8 盘库恢复和可靠回收验收；没通过时保持关闭，只用下文的受控演练。

在目标应用的 `platform.profile.privacy` 用新版本新增 `avatar` 用途即可：`platform.profile.avatar` 缺省开，图片审核与声明都装配后随即可用，写 `enabled: false` 才停用。保留原有的 `nickname`、已批准的 `phone` 及其配置。下面是用于本机演练的声明（`content_safety.media.origin` 换成部署批准的 HTTPS 源）：

```yaml
platform:
  content_safety:
    media:
      origin: https://media.example.invalid
  profile:
    privacy:
      version: notice-v3
      purposes:
        - id: nickname
          description: 展示本人昵称
          dataTypes: [nickname]
        - id: avatar
          description: 保存仅本人可读的经审核头像
          dataTypes: [avatar]
```

迁移后重启。先读当前声明；用户确认后，以同应用的 Bearer 提交本版 `avatar` 同意。随后使用本页的 `API` 和 `TOKEN` 运行以下操作；`ORIGIN` 是 `API` 的同源站点，`FILE` 换成合成静态 JPEG，需要 `jq`。PNG、WebP 同样可用，但声明 MIME 必须与文件一致，大小最多 5 MiB。

```sh
ORIGIN=http://127.0.0.1:5150
FILE=./synthetic.jpg
curl -fsS "$API/platform/privacy/consents" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"purpose":"avatar","noticeVersion":"notice-v3"}'
REVISION=$(curl -fsS "$API/platform/profile" -H "Authorization: Bearer $TOKEN" | jq '.revision')
FORM=$(jq -nc --argjson n "$(wc -c < "$FILE" | tr -d ' ')" --argjson r "$REVISION" \
  '{sizeBytes:$n,mime:"image/jpeg",expectedRevision:$r}' | \
  curl -fsS "$API/platform/avatar/uploads" -H "Authorization: Bearer $TOKEN" \
    -H 'Content-Type: application/json' -d @-)
printf '%s' "$FORM" | jq -rj '.formFields.uploadGrant' | \
  curl -sSi -X PUT "$ORIGIN$(printf '%s' "$FORM" | jq -r '.uploadUrl')" \
    -H "Authorization: Bearer $TOKEN" \
    -F 'uploadGrant=<-' -F "file=@$FILE;type=image/jpeg"
```

预留为 `201`；随后向返回的 `uploadUrl` 发一次 `PUT`，直接返回 `202`，表示字节已暂存、净化封存并登记待审，不表示审核通过。相同有效完成重放仅返回原结果。资料里的 `avatar.state` 为 `none`、`pending` 或 `active`；新候选不遮住旧图。`candidate.review` 为 `pending`、`unknown`、`rejected` 或 `unavailable`，非通过时不会换图。真正生效后，用同应用有效 Bearer 取 `readPath`；应得完整净化图 `200`，无图 `404`，有权但请求 Range 为 `416`。不要缓存或把路径当成公开图片 URL。本人副本只附合法的当前图路径，不附候选，手机号仍按自己的用途决定是否附在副本中。

未获真实权限时，按[隔离专库和 Bruno](local.md#api-契约与-bruno)运行 `python3 tests/bruno/run.py privacy`。用例从合成会话实际完成上传、封存、候选不可读和清除，送审及发布仅在开发验收夹具中验证，不调用真实微信。`401` 核会话；`404` 核应用、槽位和开关；`409` 重新读声明及当前修订；`413` 缩小图片；`422` 核 MIME 与图片是否静态；`503` 先查私有盘及任务状态。受理未知不要重送原审核，需由本人主动换新图。

用户可用 `DELETE /platform/avatar` 清除，重复为 `204`；也可撤回 `DELETE /platform/privacy/consents/avatar` 或确认本域擦除。之后读图为 `404`，旧完成与回调不能恢复。`204` 不代表备份或对象已物理删除。

由获准的运维账号在同一环境、数据库和私有根配置下，定期执行[每应用送审](content.md#图片异步审核)、无参 `cargo loco --environment development task reconcile_profile_avatars` 及[私有文件回收](content.md#私有文件回收)。生产替换为实际环境。收敛输出 `checked`，每批最多 32 条；没有默认调度，也没有公开收敛 HTTP。查看积压与失败，不能手工修改尝试或直接删盘文件。停用时先停止旧副本和新增送审，写 `platform.profile.avatar.enabled: false` 并去掉 `avatar` 用途、发布新声明并统一重启；保留收敛和回收任务直到确认旧引用已经释放。停用时不要提前关私有盘或移除已登记应用。恢复须重新核准并重新征求同意。

## 验证、查看和解绑本人手机号

手机号域缺省开，但要有稳定凭证、独立密钥引用和隐私声明才装配，缺任何一项都会跳过并告警。先由应用负责人核对[微信手机号快速验证组件](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/getPhoneNumber.html)的主体资格、可用额度、费用和隐私指引，再批准一个确需持久号码的用途。手机号不用于登录、找回或跨应用关联。部署前先确认保留与备份到期、撤回渠道、钥匙托管和定期清理；没有审批时不要启用真实微信。

在对应环境配置 `settings.platform.apps` 的目标应用条目中合并下列字段，并保留已经登记的 `wechat.app_id`、`wechat.secret_env` 和昵称用途。声明用途需要发布新版本；不能原地改写已发布版本。

```yaml
wechat:
  stable_token: true
platform:
  profile:
    privacy:
      version: notice-v2
      purposes:
        - id: nickname
          description: 展示本人昵称
          dataTypes: [nickname]
        - id: phone
          description: 用于用户主动申请的联系服务
          dataTypes: [phone]
    phone:
      claim_key_env: EXAMPLE_PHONE_CLAIM_KEY
      current_key_version: 1
      encryption_keys:
        - version: 1
          key_env: EXAMPLE_PHONE_ENCRYPTION_KEY_V1
```

上面的用途文案仅为示例。由密钥管理系统独立生成和注入两个 32 字节随机值，采用无填充 Base64URL，不能复用其他应用、微信或加密用途的密钥。运行迁移后重启。小程序先读当前声明，用户确认 `phone` 后按上节提交同意。宿主使用按钮 `open-type="getPhoneNumber"`，在 `bindgetphonenumber` 成功回调取得 `e.detail.code`。只有用户主动触发才会取得该码，微信侧码有效 5 分钟、仅一次。拒绝时不调用 Hub；不使用登录码、旧微信密文或客户端传来的号码。

宿主用当前应用的 Bearer 发出以下请求（示例专用码不可兑换；不要记录码或本人副本）：

```http
POST /api/v1/apps/example/platform/phone/verifications
Authorization: Bearer <当前应用会话>
Content-Type: application/json

{"code":"<用户刚取得的专用码>"}
```

成功为 `200`，例如 `{"maskedPhone":"****0107","verifiedAtMs":1796000000000}`。`GET /platform/privacy/data` 仅向同应用有效本人会话附加 `"phone":{"number":"+12025550107","purpose":"phone","verifiedAtMs":1796000000000}`，未绑定时省略 `phone`。普通资料不带号码。用户可用 `DELETE /platform/phone` 解绑（重复仍为 `204`）；它不撤回用途授权。要撤回用途，调用 `DELETE /platform/privacy/consents/phone`；本域擦除也会解绑。随后读本人副本应无 `phone`，先前在途结果不能恢复绑定。

`401` 核同应用会话；`404` 核能力和当前声明；`409` 重读声明及同意。`422` 查字段或码是否无效，`503` 表示处理不可用或结果未确认，可先读本人副本核对。两者都不要自动重发旧码；如仍需操作，由用户确认后主动取新码。未获微信资格时，使用[隔离 Bruno 流程](local.md#api-契约与-bruno)验证宿主接口，不调用真实微信。

要停用，先停止旧副本及流量，在应用仍有显式登记时写 `platform.profile.phone.enabled: false` 并发布不含 `phone` 的新声明，或显式设该应用 `enabled: false` 并移除其启用能力。重启后核对入口 `404`，保留替代行权渠道。运行无参 `cargo loco --environment development task miniapp_phone_purge` 清理过期认领和尝试（部署用对应环境）；每表每批最多 1000 行，按负载定期运行并监控积压。换防重键前必须停止所有认领与出站，经过至少 6 分钟并确认无旧认领，再统一切换；不能与旧副本并跑。加密轮换先让所有读者具备新旧钥匙，再切写；停用或退役前确认旧绑定、WAL 和备份的保留期限及恢复处理。删除线上绑定不表示备份已物理清除。

## 清理已过期的擦除栅栏

运维人员在正确配置、已迁移的目标库上运行无参 `cargo loco --environment development task miniapp_privacy_purge`（先[导出目标 .env](configuration.md#本机配对示例)，部署则用生产命令）。成功日志含 `removed`，每次最多清 1000 个已到期的栅栏；不会替用户执行擦除。默认不调度，失败核库连接和所选环境，不绕过期限删除。

[隐私规格](../../openspec/specs/miniapp-profile-privacy/spec.md) · [手机号规格](../../openspec/specs/miniapp-phone-verification/spec.md) · [启用状态](status.md#手机号头像与图片审核)

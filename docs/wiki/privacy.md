# 本人资料、同意与擦除

[返回使用指南](README.md)

## 本人资料与隐私

供需要在小程序展示声明、采集昵称或提供本人行权的接入方使用。默认关闭。先[登记应用并取得会话](applications.md)；在 `config/development.local.yaml` 的目标应用条目内（与 `wechat` 同级；生产选相应配置），合并：

```yaml
capabilities:
  profile_privacy:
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
curl -sSi "$API/privacy-notice"
curl -sSi "$API/me/privacy-consents" -H "Authorization: Bearer $TOKEN"
# 204：确认同意后，使用现行版本
curl -sSi "$API/me/privacy-consents" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"purpose":"nickname","noticeVersion":"notice-v1"}'
# 200：取本人当前 revision
curl -sSi "$API/me/profile" -H "Authorization: Bearer $TOKEN"
# 200：存入审核通过的昵称；将 0 换为读取的 revision
curl -sSi -X PATCH "$API/me/profile" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: application/json' -d '{"expectedRevision":0,"nickname":"示例昵称"}'
# 204：撤回后不能再设置非空昵称，可用当前 revision PATCH nickname:null 清空
curl -sSi -X DELETE "$API/me/privacy-consents/nickname" -H "Authorization: Bearer $TOKEN"
# 200：取得本域本人副本
curl -sSi "$API/me/personal-data" -H "Authorization: Bearer $TOKEN"
```

完成明确的擦除确认后，才运行以下请求。应收到 `204`，再读本人副本确认资料和同意为空。它不注销账号、不撤销会话，也不删除社区、客服、文件或备份。声明换版要重新展示并征求同意；不自动沿用旧版本。

```sh
curl -sSi -X DELETE "$API/me/personal-data" -H "Authorization: Bearer $TOKEN" \
  -H 'X-Confirm-Erase: profile-privacy'
curl -sSi "$API/me/personal-data" -H "Authorization: Bearer $TOKEN"
```

没有实际审核或微信权限时，按[离线准备](local.md#api-契约与-bruno)运行 `python3 tests/bruno/run.py privacy`。它为本轮自动准备会话和审核结果，执行同意、昵称写入、撤回和确认擦除。[对应请求](../../tests/bruno/platform/profile_privacy/)

遇到 `409` 先重读声明/同意、当前修订号或状态；`422` 核对字段、确认头及是否审核拒绝；`503` 查审核依赖，恢复后由用户再发起。`401` 核会话，`404` 核该应用的声明配置。要停止设置非空昵称，可关文本审核、保留声明与行权；移除声明并重启会关闭整组入口但不擦库，先安排替代行权渠道。头像和手机号的响应占位不表示能写入。

## 清理已过期的擦除栅栏

运维人员在正确配置、已迁移的目标库上运行无参 `cargo loco --environment development task miniapp_privacy_purge`（先[导出目标 .env](configuration.md#本机配对示例)，部署则用生产命令）。成功日志含 `removed`，每次最多清 1000 个已到期的栅栏；不会替用户执行擦除。默认不调度，失败核库连接和所选环境，不绕过期限删除。

[隐私规格](../../openspec/specs/miniapp-profile-privacy/spec.md) · [尚不可用的字段](status.md#手机号头像与图片审核)

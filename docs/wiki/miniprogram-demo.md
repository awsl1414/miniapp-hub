# 示例小程序：条目 CRUD 靶子

[返回使用指南](README.md) · [应用登记](applications.md) · [接口范围](../api/README.md#接口范围)

`miniprogram-demo` 是给 Bruno 全量用例和联调用的最小 CRUD 靶子。它只有一张条目表和五个接口，不参与任何产品能力，不需要真实微信凭证，也不发布给小程序客户端。用它验证「路径 → 应用门 → 会话 → 表读写 → 状态码」这条通用链路；测速、社区、成绩的业务前提不在这里。

## 前置

- 已按[本地启动](local.md#本地启动)起好 PostgreSQL 与 API，`/_health` 返回 `200`。
- 只在测试或隔离环境登记。生产配置不要加入这个应用。

## 登记与配置

在 `config/development.local.yaml`（部署用对应环境的 `*.local.yaml`）的 `settings.platform.apps` 里加一条。该列表整体替换基础文件的清单，已有应用条目要一起写上：

```yaml
settings:
  platform:
    apps:
      - key: miniprogram-demo
        id: b0000000-0000-4000-8000-000000000001
        enabled: true
        product: miniprogram-demo
        wechat:
          app_id: wx-miniprogram-demo-synthetic
          secret_env: MINIPROGRAM_DEMO_WECHAT_SECRET
```

要点：

- `key` 是请求路径里的应用段，`id` 是本应用的稳定 UUID，两个都全局唯一；沿用已登记的值，不要为绕过启动报错换 UUID。
- `product: miniprogram-demo` 是这组接口的唯一应用门。不写、写错或应用停用，五个路径都返回 `404`，即使带了有效令牌。产品键写错时启动被拒，错误信息会列出合法取值 `precision-speed`、`miniprogram-demo`。
- `wechat` 是应用登记的必填块。`app_id` 用假值即可，`secret_env` 指向的环境变量必须是**非空**的合成值，否则启动会以「已启用小程序缺少可用的微信秘密」失败。它不是真实 AppSecret。
- **不要**给这个应用开平台域（`platform.auth`、`platform.content_safety` 等）：文本审核、图片审核、客服、隐私、头像、手机号都依赖真实微信资格与秘密，开了就不再是自包含靶子。

在 `.env` 加入合成秘密（不要写真实凭证）：

```sh
MINIPROGRAM_DEMO_WECHAT_SECRET='synthetic-miniprogram-demo'
```

重启服务。`cargo loco routes` 应出现五个入口：

```text
GET,POST    /api/v1/apps/{app}/miniprogram-demo/items
GET,DELETE,PATCH /api/v1/apps/{app}/miniprogram-demo/items/{itemId}
```

## 接口与预期

全部要求同一应用的 `Authorization: Bearer <token>`。`{app}` 必须是上面登记的 `key`。

| 请求 | 成功 | 说明 |
| --- | --- | --- |
| `GET /api/v1/apps/{app}/miniprogram-demo/items` | `200 {"items":[…]}` | 按 `id` 升序返回本应用全部条目 |
| `POST /api/v1/apps/{app}/miniprogram-demo/items` | `201` | 正文 `{"title":"…","done":true}`；`done` 可省，默认 `false` |
| `GET /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` | `200` | `itemId` 必须是 UUID |
| `PATCH /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` | `200` | 只写给出的字段，至少一个 |
| `DELETE /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` | `204` | 无正文；同一 `itemId` 再读为 `404` |

标题去除首尾空白后须为 1–80 个字符。没有查询参数，多带任意查询键返回 `422` 并回显键名。响应一律 `Cache-Control: no-store`。

### 不取令牌也能验证的部分

```sh
BASE=http://127.0.0.1:5150
curl -sSi "$BASE/api/v1/apps/miniprogram-demo/miniprogram-demo/items"          # 401，带 WWW-Authenticate: Bearer
curl -sSi "$BASE/api/v1/apps/precision-speed/miniprogram-demo/items"          # 404，应用未声明 product: miniprogram-demo
curl -sSi "$BASE/api/v1/apps/unknown-app/miniprogram-demo/items"              # 404，未登记
curl -sSi "$BASE/api/v1/apps/miniprogram-demo/demo-b/items"                   # 404，旧路径已退役
```

未绑定本产品的应用键先按不存在处理，不泄露登记状态；带不带令牌都一样。

### 用已有会话走完整链路

按[登录与会话](applications.md#登录与会话)取得本应用令牌后：

```sh
BASE=http://127.0.0.1:5150
APP=miniprogram-demo
read -rs -p '输入本应用 token: ' TOKEN; echo

curl -sSi -X POST "$BASE/api/v1/apps/$APP/miniprogram-demo/items" \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"title":"第一条","done":true}'
# 201；记下返回的 id

curl -sSi "$BASE/api/v1/apps/$APP/miniprogram-demo/items" -H "Authorization: Bearer $TOKEN"
curl -sSi "$BASE/api/v1/apps/$APP/miniprogram-demo/items/$ID" -H "Authorization: Bearer $TOKEN"
curl -sSi -X PATCH "$BASE/api/v1/apps/$APP/miniprogram-demo/items/$ID" \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"done":false}'
# 200；title 不变

curl -sSi -X DELETE "$BASE/api/v1/apps/$APP/miniprogram-demo/items/$ID" -H "Authorization: Bearer $TOKEN"
# 204，无正文

curl -sSi "$BASE/api/v1/apps/$APP/miniprogram-demo/items/$ID" -H "Authorization: Bearer $TOKEN"
# 404 not_found
```

跨应用隔离：用同产品另一个应用的令牌读 `miniprogram-demo` 的 `id`，或在另一个应用的路径下读，都是 `404`，不会看到对方的条目。

## 失败判断

| 现象 | 原因与处理 |
| --- | --- |
| 所有请求 `404` | 应用未登记、`enabled: false` 或没有 `product: miniprogram-demo`；确认实际加载了哪个配置文件（`./scripts/dev` 读 `config/development.local.yaml`）后重启。 |
| `401` | 缺少令牌、令牌过期或用了别的应用的令牌；按[登录与会话](applications.md#登录与会话)重新取。 |
| `422` | 标题空白或超长、未知字段、空 `PATCH`、多余查询键；看 `details.issues[]`。 |
| `415` | 创建/更新缺少 `Content-Type: application/json`。 |
| 启动失败「应用产品声明无效：合法取值为 precision-speed、miniprogram-demo」 | 配置里仍写着旧产品键 `demo-b`；改成 `miniprogram-demo`。 |
| 启动失败「已启用小程序缺少可用的微信秘密」 | `.env` 的 `MINIPROGRAM_DEMO_WECHAT_SECRET` 缺失或为空。 |
| 启动失败「应用键重复 / UUID 重复」 | 本地清单整体替换后与基础清单或其他条目冲突；保留原有三元组，只追加 `miniprogram-demo`。 |

## 用 Bruno 跑完整闭环

不需要令牌和真实微信，套件自带合成兑换：

```sh
python3 tests/bruno/run.py demo-b
```

它启动独占回环服务、新建 schema、以合成码登录两个同产品应用，覆盖增删改查、`401`、非 UUID 的 `404`、`422`（标题、未知字段、空 PATCH、多余查询键）、`415`、跨应用读写与未绑定应用的 `404`，共 24 个请求。需要按[验证环境](../../tests/README.md)注入 `TEST_DATABASE_URL`。摘要写入 `target/bruno/demo-b-summary.json`；失败先核 `bru`/Python 是否在 `PATH`、专库护栏和套件名。套件名与 `.bru` 路径仍在按旧名迁移，见 [W5 批次](../../openspec/changes/rebuild-api-scopes-and-config-domains/tasks.md)。

## 停用与恢复

- 停用：把该条目的 `enabled` 改为 `false` 并重启，五个路径全部 `404`。停用条目不得保留任何平台域声明，否则启动被拒。
- 恢复：改回 `true` 并重启。已创建的条目仍在；停用不删除表、条目或会话。
- 清理：这是测试靶子，测试库可直接删除 `demo_b_items` 行或整库重建；生产不需要这张表。

参考：[条目接口契约](../../openspec/changes/archive/2026-12-07-add-demo-b-crud/specs/demo-b-crud/spec.md) · [OpenAPI 条目接口](../api/README.md#客户端册示例小程序-miniprogram-demo-的条目)

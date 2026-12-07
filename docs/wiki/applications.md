# 接入小程序：登记与会话

[返回使用指南](README.md)

## 应用登记

由环境维护者登记应用，由小程序接入方使用对应的 URL 和凭据。先按[本地启动](local.md#本地启动)确认 PostgreSQL 与 API 可用。接真实微信前，准备所负责小程序的 AppID、AppSecret 及合法请求域名；仅验证登记可以用下面的合成值。

把这段写入 `config/development.local.yaml`。如果已有 `settings.platform.apps`，保留其他应用条目；此列表会覆盖基础文件的整张表。

```yaml
settings:
  platform:
    apps:
      - key: example
        id: 11111111-1111-4111-8111-111111111111
        enabled: true
        wechat:
          app_id: wx-example
          secret_env: EXAMPLE_WECHAT_SECRET
```

`key` 用于请求路径 `/api/v1/apps/example/...`；同一服务每个 `key`、UUID 和 AppID 分别唯一。新应用换成自己的键、生成一个 UUID 并长期保留，已有应用沿用原三元组。客户端路径选中的应用决定用哪个 AppID 和秘密向微信兑换，不能靠请求体指定应用或 OpenID。把 `EXAMPLE_WECHAT_SECRET='synthetic-only'` 加到本机 `.env` 可验证登记；真实联调把值换成该 AppID 的实际 AppSecret，仅注入服务进程，勿提交。重启并确认探针；要确认登录路由已识别应用但不连微信，可用无效的空码检查：

```sh
curl --noproxy '*' -i http://127.0.0.1:5150/api/v1/apps/example/platform/auth/sessions \
  -H 'Content-Type: application/json' -d '{"code":""}'
```

已启用应用的空码应返回 `422` / `invalid_input`；未知或停用的应用返回 `404`。不要向真实微信发送合成值。启动提示冲突时核对原有三元组和所选数据库，不换 UUID 绕过；结果未确认由库负责人核对已登记状态再重启。停用时去掉该条目下已开启的微信和业务子能力，将 `enabled: false`，重启确认 `404`。停用不删除或撤销会话；按原绑定重新启用后，未到期且未撤销的会话仍可用。

## 登录与会话

在具备权限的小程序项目中使用与服务登记一致的 AppID。用[微信开发者工具 Nightly](https://developers.weixin.qq.com/miniprogram/dev/devtools/nightly_backup.html)打开项目并看网络面板；[wx.login](https://developers.weixin.qq.com/miniprogram/dev/api/open-api/login/wx.login.html) 返回的 `res.code` 就是一次性码。正常客户端在取得后立即用 `wx.request` 向相同环境、相同应用键的 `/platform/auth/sessions` 发 JSON，只传 `code`。调试时如果把码交给下面的 curl，客户端不要先兑换同一条码，不保存或打印码。桌面模拟器联调回环 HTTP 时可临时打开工具中的“不校验合法域名、web-view（业务域名）、TLS 版本以及 HTTPS 证书”，只用于隔离开发；真机的 `127.0.0.1` 指自己，不是电脑。正式及关闭调试的真机验证用配置在微信后台的[合法域名和 HTTPS](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.html)，不能依赖免校验。

在可信终端输入本轮的码和令牌，不写进命令行历史或工单；下例使用 Bash，目标为有权兑换真实码的隔离联调服务，替换 `BASE` 和 `APP`：

```bash
BASE=http://127.0.0.1:5150
APP=example
read -rs -p '输入本轮 wx.login code: ' CODE; echo
printf '{"code":"%s"}' "$CODE" | curl -sSi "$BASE/api/v1/apps/$APP/platform/auth/sessions" \
  -H 'Content-Type: application/json' --data-binary @-
unset CODE
# 201: 本次响应中的 token 为 Bearer；响应还含 expires_at 和 user.id
read -rs -p '输入本轮 token: ' TOKEN; echo
curl -sSi "$BASE/api/v1/apps/$APP/platform/auth/me" -H "Authorization: Bearer $TOKEN"
curl -sSi -X DELETE "$BASE/api/v1/apps/$APP/platform/auth/sessions/current" \
  -H "Authorization: Bearer $TOKEN"
curl -sSi "$BASE/api/v1/apps/$APP/platform/auth/me" -H "Authorization: Bearer $TOKEN"
unset TOKEN
```

顺序预期为 `201`（签发）、`200`（返回同一 `user.id`）、`204`（撤销当前会话，无正文）、`401`（复用撤销令牌）；同应用其他会话不受影响。令牌仅用于签发环境和应用，真机用 HTTPS；不要留截图或日志。`400 invalid_login_code` 核码是否过期或已用；上游失败或结果不明时重新明确登录，不重发同一码。`429` 按 `Retry-After` 退让。`401` 先核会话是否过期、被撤销或用错应用，再丢弃凭据。

没有微信权限时，用[隔离专库](local.md#postgresql-与隔离验证)运行 `python3 tests/bruno/run.py auth`。它自己启动服务并提供合成码、执行[登录请求](../../tests/bruno/platform/auth/post-login-a.bru)到撤销闭环，不调用微信，也不使用你已启动的服务。

## 清理到期或已撤销的会话

在目标库已迁移、且已选中正常服务配置的环境中运行：

```sh
(
  set -a
  . ./.env
  set +a
  cargo loco --environment development task purge_miniapp_sessions
)
```

无参数，单批最多永久删除 1000 条已撤销或到期会话。成功日志「小程序会话清理完成」含 `removed`；空库为 `removed=0`，仍有效的会话保留。部署命令用已注入目标环境的 `miniapp-hub --environment production task purge_miniapp_sessions`；缺省不调度，失败只体现为任务退出码，不再触发任何告警。失败查退出码、目标库和任务日志；不手工删活跃身份。停止维护调度不影响过期或撤销判定。

参考：[平台配置与旧配置切换](../platform-configuration.md) · [会话契约](../../openspec/specs/miniapp-sessions/spec.md)

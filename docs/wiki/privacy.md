# 资料与隐私

[返回功能索引](README.md)

## 本人资料与隐私

供小程序接入方提供声明、用途同意、昵称及本域行权。P1 默认关闭，维护者在对应启用应用的 `capabilities.profile_privacy` 配置声明版本及用途，见[平台配置样例](../platform-configuration.md)。非空昵称还需启用[文本审核](content.md#文本内容安全)。没有审核时，读取、撤回和本域擦除仍可用；不能因此跳过审核写昵称。

先准备 [R0 与 Bruno](local.md#api-契约与-bruno)，执行 `python3 tests/bruno/run.py privacy`。该套件替换微信兑换和内容判定。开发者可按下列顺序对照用例；路径以 `/api/v1/apps/{app}` 为前缀：

1. 匿名读 `GET /privacy-notice`，展示该应用的现行版本与用途。用户登录后，持同应用 Bearer 查 `GET /me/privacy-consents`，显式选择用途后提交 `POST /me/privacy-consents`。声明换版应重新展示并请求明确同意，不自动继承旧版。
2. 使用 `GET /me/profile` 查本人资料。取得有效用途同意后，才发 `PATCH /me/profile` 设置非空昵称。撤回用 `DELETE /me/privacy-consents/{purpose}`；随后可清空昵称而不需要新版同意。
3. 下载本域副本用 `GET /me/personal-data`；确认擦除后才发 `DELETE /me/personal-data`，加 `X-Confirm-Erase: profile-privacy`。对照[确认用例](../../tests/bruno/platform/profile_privacy/delete-with-confirmation.bru)，预期 204，再读副本验证空态。它不注销账号、不撤销会话、不删社区、客服、文件或备份。头像和手机号的占位字段不等于支持写入。

遇到 409 先重读声明、同意或当前状态；422 核对输入、确认头或审核拒绝；503 检查审核依赖后由用户重新发起，不把暂时错误视为通过。401 核应用与会话，404 核应用是否配置声明。并发行为见 [P1 Rust 用例](../../tests/miniapp_profile_privacy_p1.rs)与[主规格](../../openspec/specs/miniapp-profile-privacy/spec.md)。

生产上线前由负责方批准声明、用途、留存、擦除响应和备份政策。要停写昵称，可关闭文本审核并保留现行声明，让已有用户仍能读取和行权。移除声明配置并重启会关闭整组入口，不等于擦除数据库；停用前应先安排用户的行权渠道。无参维护任务 `miniapp_privacy_purge` 只清已过期的擦除栅栏，不是用户擦除或全库清理，默认无调度。在 R0 专库用 `cargo test --locked --test miniapp_profile_privacy_p1` 核对仅清过期栅栏；失败时先核库连接，别绕过期限删除。[任务实现](../../src/tasks/miniapp_privacy_purge.rs) · [在研字段](status.md#手机号头像与图片审核)

# Precision Speed 微信小程序合法域名只读监控调研

查阅日期为 2026-11-30，仓库基线为 `dev@f024ee4`。微信结论来自公开文档。目录样本来自上游固定提交，仅离线解析 CSV 文本。

> 微信域名匹配与台账规则仍适用；文中「固定仓库同步」「逐站准入」等目录侧建议已随网页采集作业退役，现行以[新版选站与采集桥接](../../wiki/precision-speed.md#新版选站与采集桥接)为准。

## 结论

- **已证实的自有小程序查询**使用官方服务端只读接口 `getDomainInfo`。使用该 AppID 的 `access_token` 调用 `POST /wxa/getwxadevinfo`，请求体为 `{"action":"getserverdomain"}`，可读服务器域名配置。其中 `requestdomain` 是 Precision Speed 首期需要比对的配置。接口文档未说明该清单与特定已发布客户端版本的对应关系。 [微信开放文档《查询域名配置》](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getdomaininfo.md)
- **仅第三方代管适用的生效清单**由 `getEffectiveServerDomain` 返回。获得目标小程序开发权限集 18 的服务商可用 `authorizer_access_token` 调用此接口，也可用同一个凭证调用 `getDomainInfo`。对于已代管 AppID，候选以核验过的 `effective_domain` 为依据，并确认它对应目标发布状态。 [微信开放文档《查询域名配置》](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getdomaininfo.md)、[《获取发布后生效服务器域名列表》](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_geteffectiveserverdomain.md)
- **需目标 AppID 另验**的事项包括实际返回、各栏可配置数量、线上与体验版的生效状态、发布后的传播时间，以及目标客户端包的真机域名校验。缺少可用 API 时，可以用运营核验过的配置清单维持过滤。节点仍须通过现有逐站准入和健康条件。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md)、[现有准入、健康和候选边界](catalog.md)

## 官方接口、凭证和人工核验

| 入口 | 已证实的读取或配置范围 | 凭证和适用条件 |
| --- | --- | --- |
| `getDomainInfo`，`POST /wxa/getwxadevinfo` | 文档称用于查询小程序域名配置。`getserverdomain` 读服务器域名，`getbizdomain` 读业务域名，省略 `action` 读全部。响应列有 `requestdomain`、`uploaddomain`、`downloaddomain`、`wsrequestdomain`、`udpdomain` 和 `bizdomain`。文档未列 `tcpdomain` 或版本字段。 | 适用范围明确列小程序和小游戏。自有小程序用自身 `access_token`。代调用使用权限集 18 和该小程序的 `authorizer_access_token`。文档也列出云调用 `operation.getDomainInfo`。 [微信开放文档](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getdomaininfo.md) |
| `getEffectiveServerDomain`，`POST /wxa/get_effective_domain` | 专用查询。官方请求示例为 `{}`，无业务参数。`mp_domain` 为公众平台配置，`third_domain` 为旧接口配置，`direct_domain` 为快速接口配置，`effective_domain` 为最后提交代码或发布上线后的生效列表。四组分别列出各类服务器域名。 | 仅第三方平台代调用，权限集 18，使用 `authorizer_access_token`，无云调用。接口无版本选择参数，需核对最后一次提交、体验版和正式版的时间与状态。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_geteffectiveserverdomain.md) |
| `modifyServerDomain`，`POST /wxa/modify_domain` | `action=get` 读取此渠道配置，域名入参可省略。`add` 添加，`delete` 删除，`set` 覆盖。写入前须将域名登记在第三方平台。 | 仅第三方平台代调用，权限集 18，使用 `authorizer_access_token`。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_modifyserverdomain.md) |
| `modifyServerDomainDirectly`，`POST /wxa/modify_domain_directly` | 也列出 `get/add/delete/set`。文档说明可先 `get` 获取当前配置，但响应字段表只列 `errcode` 和 `errmsg`，未证实 `get` 的列表结构。独立读接口提供 `direct_domain`。此渠道可直接配置授权小程序，写成功后需发布才生效。 | 仅第三方平台代调用，权限集 18，使用 `authorizer_access_token`。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_modifyserverdomaindirectly.md) |
| `modifyThirdpartyServerDomain`，`POST /cgi-bin/component/modify_wxa_server_domain` | `action=get` 返回服务商平台自己的测试版、全网发布版域名池。接口也支持 `add/delete/set`，修改时可选择是否同时修改平台全网发布版。域名池只用于对账。 | 第三方平台自身用 `component_access_token`，返回范围是平台账号。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/thirdparty-management/domain-mgnt/api_modifythirdpartyserverdomain.md) |

自有小程序的服务端可以用 AppID 和 AppSecret 经 `getStableAccessToken` 取 `access_token`，建议复用统一的凭证获取和刷新流程。第三方平台用 `component_access_token` 和目标授权账号的 `authorizer_refresh_token` 获取 `authorizer_access_token`。权限集 18 属于小程序开发与数据分析，包含代码管理和域名设置。两类应用凭证都可能有更广的接口权限，监控自身仅调用专用查询端点，密钥和令牌只在服务端管理。 [微信开放文档《获取稳定版接口调用凭据》](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-access-token/api_getstableaccesstoken.md)、[《获取授权账号调用令牌》](https://developers.weixin.qq.com/doc/oplatform/openApi/ticket-token/api_getauthorizeraccesstoken.md)、[《接口调用指南》](https://developers.weixin.qq.com/doc/oplatform/developers/dev/guide.md)、[《小程序权限集说明》](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/product/miniprogram_authority.md)

公众平台「开发管理 → 开发设置 → 服务器域名」是自有小程序的人工配置和复核入口，可按栏人工抄录或留存核验件。公开资料未证实此界面提供官方文件导出。开发者工具允许登录后查看项目详情，`project.config.json` 的 `urlCheck` 控制安全域名和 TLS 校验。已查的官方 CLI 和 `miniprogram-ci` 文档未提供导出服务器合法域名的命令，代码上传密钥用于预览和上传。开发者工具或手机调试模式可跳过校验，客户端报错只用于诊断。代开发小程序的公众平台配置入口受权限集 18 的代开发规则限制。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md)、[《开发者工具界面》](https://developers.weixin.qq.com/miniprogram/dev/devtools/page.md)、[《项目配置文件》](https://developers.weixin.qq.com/miniprogram/dev/devtools/projectconfig.md)、[《命令行 V2》](https://developers.weixin.qq.com/miniprogram/dev/devtools/cli.md)、[《miniprogram-ci》](https://developers.weixin.qq.com/miniprogram/dev/devtools/ci.md)、[《代开发的小程序域名配置说明》](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/product/domain.md)

## 配额、生效范围与匹配

| 范围 | 可核对的结论 |
| --- | --- |
| 普通小程序自行配置 | 微信《网络》列出设置规则，未给出 `request`、`uploadFile`、`downloadFile` 每栏统一容量或每月修改次数。目标 AppID 须在实际后台分别核对三栏的可配置数量、已用条目及当月剩余修改次数。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md) |
| 第三方平台域名池 | 文档规定服务器域名池最多 1,000 个、每月可申请修改 50 次，平台测试版和全网发布版分别返回。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/thirdparty-management/domain-mgnt/api_modifythirdpartyserverdomain.md) |
| 代管小程序经 `modify_domain` 配置 | 文档规定 `request`、`uploadFile`、`downloadFile`、socket、UDP、TCP 每类最多 200 个，每月可提交修改申请 50 次。配置端口时，服务商平台资料也须登记带端口的域名。 [微信开放文档](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_modifyserverdomain.md) |
| 代管小程序经 `modify_domain_directly` 配置 | 配置规则对齐普通小程序，接口文档未给各类条目数，错误码 `86102` 说明每月只能修改 50 次。代开发指南说明此方式每个域名最多添加至 100 个主体小程序。 [微信开放文档《快速配置小程序服务器域名》](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_modifyserverdomaindirectly.md)、[《代开发的小程序域名配置说明》](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/product/domain.md) |

修改次数和客户端并发数均独立于服务端查询限额。已查的 `getDomainInfo` 与 `getEffectiveServerDomain` 文档未给固定读频率或保存到实际在线生效的时间保证。微信有独立的 `getApiQuota`，可按 `cgi_path` 查单接口的日配额、普通调用和代调用频率，目标账号对目标路径能否查到有效数据仍待验证。旧代管方式在发布时处理域名，已有配置可能因服务商平台缺少对应条目而被移除，体验版通过也需重新核对正式版。快速方式明确要求发布后生效。自有小程序保存后的传播时间和是否能得到版本级的生效视图未证实。 [微信开放文档《查询 API 调用额度》](https://developers.weixin.qq.com/miniprogram/dev/server/API/openApi-mgnt/api_getapiquota.md)、[《查询域名配置》](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getdomaininfo.md)、[《获取发布后生效服务器域名列表》](https://developers.weixin.qq.com/doc/oplatform/openApi/miniprogram-management/domain-management/api_geteffectiveserverdomain.md)、[《代开发的小程序域名配置说明》](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/product/domain.md)

腾讯云公开文档中的公众平台截图只提供容量实例。微搭全托管认证示例由小程序自己在公众平台填服务域名，截图显示 `request`、`uploadFile`、`downloadFile` 和 socket 各可配置 200 个，本月还可修改 50 次。前端性能监控另一张截图显示 `request` 可配置 300 个，仅展示该栏。适用主体、认证状态和额度调整规则未由截图确定，方案不硬编码这些数字。 [腾讯云微搭《认证小程序至云开发平台》，全托管认证的配置服务域名截图](https://cloud.tencent.com/document/product/1301/86886)、[腾讯云前端性能监控《使用相关问题》，第 15 页](https://main.qcloudimg.com/raw/document/product/pdf/1464_58606_cn.pdf#page=15)

- **协议、主机和备案**。微信要求 `wx.request`、`wx.uploadFile`、`wx.downloadFile` 使用 HTTPS，服务器域名须 ICP 备案，并校验证书有效性、信任链和主机名，TLS 至少支持 1.2。文档称服务器域名不支持配置父域名，须使用子域名。候选按实际完整主机名精确匹配，拒绝父域或后缀推断、通配符、IP 字面量、localhost 和 `api.weixin.qq.com`。局域网 IP 例外与公网测速无关。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md)
- **HTTPS 端口**。例如配置 `https://node.example.com:8080` 时，只匹配该主机明确写出的 `:8080`。如果配置 `https://node.example.com`，请求 URL 也须省略端口，显式 `:443` 会被拒绝。过滤须从原始配置和 URL 保留显式端口这一信息，不能只用 URL 库归一化后的有效端口。现有目录的同源和去重规则另行适用。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md)、[目录协议检查](../../../src/miniapps/precision_speed/catalog/publication_gate.rs)
- **其他范围**。WSS 的 socket 域名默认允许该域名下所有端口。DNS 预解析最多 5 个域名，与服务器域名条目容量不同。`web-view` 业务域名有自己的限制，公开文档规定每账号最多 300 个，允许打开合法子域名，个人类型小程序和小游戏暂不支持内嵌网页。这些均不参与首期 HTTPS 候选筛选。 [微信开放文档《网络》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.md)、[《业务域名》](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/domain.md)

## 首期客户端与目录证据

在基线中，[原 OpenSpec 设计 HTTP Contract](../../../openspec/changes/archive/2026-12-07-add-precision-speed-testing/design.md#http-contract)和[派发计划](../../../openspec/changes/archive/2026-12-07-add-precision-speed-testing/dispatch-plan.md)明确写明，Hub 候选请求及以下三项测速传输使用 `wx.request`。当前工作树的证据是该设计及派发记录，实际目标包与真机表现待核。

| 必需 URL | 首期行为 | 微信配置栏 |
| --- | --- | --- |
| `pingUrl` → `ping_url` | `wx.request` 小体积 GET `/hello` | `requestdomain` |
| `downloadUrl` → `download_url` | `wx.request` 请求 `/download`，附上 `size=N` 并校验二进制响应 | `requestdomain` |
| `uploadUrl` → `upload_url` | `wx.request` 往 `/upload` 发送原始 `ArrayBuffer`，校验实收字节回执 | `requestdomain` |

若后续目标包确认改用 `wx.uploadFile` 或 `wx.downloadFile`，对应 URL 分别检查 `uploaddomain`、`downloaddomain`。按调用 API 决定栏目，HTTP 方法、路径名和功能描述不参与选择。Hub 的 API 域名占用同一个 `request` 栏，须单独核验。 [微信开放文档《wx.request》](https://developers.weixin.qq.com/miniprogram/dev/api/network/request/wx.request.md)、[《wx.uploadFile》](https://developers.weixin.qq.com/miniprogram/dev/api/network/upload/wx.uploadFile.md)、[《wx.downloadFile》](https://developers.weixin.qq.com/miniprogram/dev/api/network/download/wx.downloadFile.md)

目录固定为 `spiritLHLS/speedtest.cn-CN-ID` 的 `CN.csv`。查阅的上游提交为 `df81961c725a43b320b7462920222dd4a59e15d5`。README 说明数据每日更新、公开收录部分测速地址，并声明仅供学习使用、不可用于商业用途、链接系网络收集。`LICENSE` 为 MIT，正文授权对象是软件及相关文档。仓库文本无法确认第三方节点的运营者授权、免费及流量条件或运行状态，已有逐站证据仍是生产准入依据。 [上游 README](https://raw.githubusercontent.com/spiritLHLS/speedtest.cn-CN-ID/df81961c725a43b320b7462920222dd4a59e15d5/README.md)、[上游 LICENSE](https://raw.githubusercontent.com/spiritLHLS/speedtest.cn-CN-ID/df81961c725a43b320b7462920222dd4a59e15d5/LICENSE)

该提交的 `CN.csv` 共有 57 条记录。三列必需 URL 中，35 条为 HTTPS 域名，另 22 条为 HTTP，其中一条是 IPv4 字面量。三列均出现显式端口 8080、8088 或 51090。采集元数据还包括 `host`、`https`、`active`、`country_code` 等。`host` 是不带协议的主机及端口，`websocketUrl` 有 WS/WSS，`sponsor_url` 有 HTTP/HTTPS。后两列未被基线的候选 URL 投影使用，因此它们的主机不进入首期新增域名告警和过滤。解析和匹配应直接使用三个必需 URL，`https` 和 `active` 仅为目录元数据。本调查未向 CSV 中的节点或赞助方发起 DNS、HTTP 或探测。 [固定版本 CN.csv](https://raw.githubusercontent.com/spiritLHLS/speedtest.cn-CN-ID/df81961c725a43b320b7462920222dd4a59e15d5/CN.csv)（CSV 解析器已随旧固定目录退役）

## 同步、告警与候选过滤方案

1. **目录同步独立运行。** 继续按现有固定仓库和文件同步，记录提交与原始文件散列，复用内容去重。用前后两个成功目录版本比较必需测速 URL 的 `(协议, 完整主机名, 显式端口或未指定)` 集合，区分首次发现、端口变化和已核验清单中缺失的条目。告警按 AppID、调用类别和该元组去重，汇总受影响节点及来源版本。路径变更继续交给现有 URL 指纹及准入流程。 [目录说明](catalog.md)
2. **微信读取单独按 AppID 刷新。** 自有 AppID 定时读 `getDomainInfo(getserverdomain)`，以运营首次对账和确认为上线起点。已获权限集 18 的代管 AppID 通过 `getEffectiveServerDomain` 监控 `effective_domain`，各来源字段供对账，确认目标发布状态后再纳入过滤。两种方式均使用串行、低频、带退避的服务端作业，按实际额度设定频率。凭证刷新和查询沿用对应应用身份，按 AppID、调用类别、来源、最近成功时间、有效期和核验版本记录配置快照。监控仅请求专用查询接口。
3. **可核验的人工清单。** 官方 API 对目标 AppID 不可用，或暂不能确认读数的生效范围时，由责任人从对应公众平台或代管发布记录核对并录入按 AppID、调用类别区分的条目。保留原始协议、主机和端口写法，注明核验人、时间、证据出处、覆盖的环境或版本和到期时间。刷新失败、版本发布或平台授权变动时触发复核。已有快照仅在仍有效且无已知撤销、冲突或发布状态变化时可继续使用。
4. **失败时限制候选。** 只有成功、字段完整且通过校验的响应才可替换旧快照。明确返回的空数组代表该栏没有条目，立即应用空清单。超时、限流、鉴权失败、缺失字段或结构错误均记为刷新失败，保留诊断及上次成功时间，不延长有效期。配置过期、来源失去可信状态、目标发布状态不明或从无有效证据时，停止下发受影响的候选，等待有效读取或人工复核。客户端错误只做诊断，后台配置以查询或运营核验为准。
5. **整节点校验。** 先保留现有逐站授权、URL 指纹、协议、健康和快照要求。在排序前逐个解析三条必需 URL，按实际调用类别匹配该 AppID 的已核验 HTTPS 域名及端口。任一条缺失、协议不符、完整主机或端口不匹配、类别不明或未确认时，整个节点排除。保持 URL 原文和现有禁止重定向的协议要求。目录回退仍按当前有效的授权、健康和域名快照过滤。无合格候选时维持既有不可用响应。 [原 OpenSpec 设计 HTTP Contract](../../../openspec/changes/archive/2026-12-07-add-precision-speed-testing/design.md#http-contract)、[候选入口](ingress.md)

上线前由有权限的责任人核对目标 AppID、自有或代管状态、三栏当前容量、查询返回与后台清单，以及最近配置变更对应的发布范围。对逐站获准的入口再用目标包的 iOS 和 Android 真机关闭调试模式核验。

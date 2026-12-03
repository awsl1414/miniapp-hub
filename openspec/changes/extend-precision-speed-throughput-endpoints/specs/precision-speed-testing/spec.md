# Spec Delta

## MODIFIED Requirements

### Requirement: 候选 API 和排序稳定

GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates MUST 纯匿名；旧路由不挂载。200 必须为 version=1、snapshotVersion、asOfMs、expiresAtMs 及 1–6 项候选；候选按目录成员原始顺序排列、按实际 WSS 目的地去重，列出当前目录中通过域名与健康校验的节点，多于 6 个时按成员顺序截断。上限只描述下发条数，由客户端选站阶段的探测预算决定，与目录成员数无关，也不是择优名额；Hub 不排序、不按名次挑选。每项给 id、label、operator/province/city、adapterId、expiresAtMs、socketUrl、downloadUrl、uploadUrl、control、budget。socket、download、upload 三类端点 MUST 同属一个完整多标签 DNS 主机且端口一致，downloadUrl/uploadUrl 为 HTTPS，socketUrl 为 WSS；control 入口（`https-request`）只要求同主机，其端口由 requestdomain 精确登记。兼容新增响应字段，不接受未知查询参数。配额 429 带 Retry-After；无合格节点 503，无可信重试时间不带此头；未知/停用/无产品绑定 404；响应一律不缓存、含请求 ID。

#### Scenario: 缺吞吐端点

- **WHEN** 目录成员只有 socketUrl 或缺少 downloadUrl / uploadUrl 之一
- **THEN** 该节点不进入候选；整批无合格项时按无候选返回 503，不补默认端点。

#### Scenario: 三端点同主机同端口且逐栏对账

- **WHEN** downloadUrl 或 uploadUrl 与 socketUrl 不同主机或不同端口（省略端口按 :443 计），或其 HTTPS 主机/端口未在目标 AppID 的 requestdomain 精确登记
- **THEN** 整节点排除；wsrequestdomain 与 requestdomain 不互相替代。

#### Scenario: 已知同城同运营商

- **WHEN** 同城同运营商的节点与邻省或跨运营商的节点同时合格
- **THEN** Hub 返回的顺序仍只是目录成员顺序，不把它排到前面；选站排序与备选名额由客户端完成

#### Scenario: 仅有一个健康节点或同分

- **WHEN** 仅一个合格节点，或多个节点在客户端的排序信号上同分
- **THEN** 只返回实际存在的合格节点，不复制节点或构造默认 URL；同分如何打破由客户端决定

#### Scenario: 合格节点多于上限

- **WHEN** 当前目录有 7 个及以上通过域名与健康校验的节点
- **THEN** 按目录成员顺序返回前 6 条，其余不返回；不重排、不按地域或运营商挑选

#### Scenario: 默认关闭与严格查询

- **WHEN** 应用没有显式声明 `product: precision-speed`，或已启用的应用收到未知键、重复键、无效枚举、非 `true` / `false` 的布尔值或损坏的百分号编码
- **THEN** 前者返回不区分关闭原因的 `404`，后者返回 `422` 且在 `details.issues[]` 回显键名；两者都不查目录或归属。没有参数时按通用候选处理，未知代理状态不得当作客户端明确确认无代理

#### Scenario: 无候选和异常请求

- **WHEN** 已启用应用无可用节点、输入值未知或重复、应用未知或停用，或请求超过配额
- **THEN** 分别返回 `503 service_unavailable`、`422 invalid_input`、`404 not_found` 或 `429 too_many_requests`，使用平台统一错误结构（`code`、`message`、`details`）。限流响应带正整数秒数的 `Retry-After`；无节点响应不承诺恢复时间，不带此头。目录查询失败或超出预算时同样返回 `503`，不附未知的恢复时间。上述响应均使用 `Cache-Control: no-store` 和服务端生成的 `x-request-id`；隐式 `HEAD` 保留对应状态和响应头且没有正文

#### Scenario: 当前目录与公开候选投影分离

- **WHEN** 当前目录含有不属于该应用、过期、健康失效、缺吞吐端点或使用同一探测入口的节点，或读取时遇到目录切版
- **THEN** 成功 JSON 仅含同一内容版本下最终入选的节点及规定字段；按规范化 WSS 目的地去重。不返回完整目录、端点证据、内部指纹、探测统计或用户归属。无发布版本或无合格节点时不回退旧目录或默认地址

### Requirement: 测速预算和结果口径清晰

双方 MUST 在预算内验证同轮有效下载字节与结束、上传服务端实收归因与结束及有效计时，才视为双向成功。下载有效字节 MUST 取客户端实际读到字节；上传实收 MUST 取 `POST /upload` 回执 `upload size:<N>` 且等于客户端发送字节。客户端使用真实有效字节计算速率，短窗显示受预算限制；取消、离页、离线、切网、进后台或达截止即封存轮次并释放连接，不消费晚到事件、不上传无效结果。

#### Scenario: 有 101 或送出但无实收

- **WHEN** 替身仅报告握手、send 成功、单向、八字节存活、重复/串轮、无完结或超预算
- **THEN** Hub 不发布健康，客户端不产生合格成绩或上报；已有单项可按原因展示，不补零、不改站重测。

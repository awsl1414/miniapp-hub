# Spec Delta

## MODIFIED Requirements

### Requirement: 候选 API 和排序稳定

GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates MUST 纯匿名；旧路由不挂载。200 必须为 version=1、snapshotVersion、asOfMs、expiresAtMs 及 1–3 项有序去重候选；每项给 id、label、operator/province/city、adapterId、expiresAtMs、socketUrl、downloadUrl、uploadUrl、control、budget。三类端点 MUST 同属一个完整多标签 DNS 主机，downloadUrl/uploadUrl 为 HTTPS，socketUrl 为 WSS。兼容新增响应字段，不接受未知查询参数。配额 429 带 Retry-After；无合格节点 503，无可信重试时间不带此头；未知/停用/无产品绑定 404；响应一律不缓存、含请求 ID。

#### Scenario: 缺吞吐端点

- **WHEN** 目录成员只有 socketUrl 或缺少 downloadUrl / uploadUrl 之一
- **THEN** 该节点不进入候选；整批无合格项时按无候选返回 503，不补默认端点。

#### Scenario: 三端点同主机且逐栏对账

- **WHEN** downloadUrl 或 uploadUrl 与 socketUrl 不同主机，或其 HTTPS 主机/端口未在目标 AppID 的 requestdomain 精确登记
- **THEN** 整节点排除；wsrequestdomain 与 requestdomain 不互相替代。

### Requirement: 测速预算和结果口径清晰

双方 MUST 在预算内验证同轮有效下载字节与结束、上传服务端实收归因与结束及有效计时，才视为双向成功。下载有效字节 MUST 取客户端实际读到字节；上传实收 MUST 取 `POST /upload` 回执 `upload size:<N>` 且等于客户端发送字节。客户端使用真实有效字节计算速率，短窗显示受预算限制；取消、离页、离线、切网、进后台或达截止即封存轮次并释放连接，不消费晚到事件、不上传无效结果。

#### Scenario: 有 101 或送出但无实收

- **WHEN** 替身仅报告握手、send 成功、单向、八字节存活、重复/串轮、无完结或超预算
- **THEN** Hub 不发布健康，客户端不产生合格成绩或上报；已有单项可按原因展示，不补零、不改站重测。

# 精准测速入站来源

以下为包含 `4c40f51` 的候选。`GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates` 与 `GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` 均匿名；仅显式绑定并启用 `product: precision-speed` 的应用有路由。两用途共享可信来源判定，不共享限额或发布条件。候选不代理测速；自查不取候选、节点或归属库。当前 `dev@f045c4d` 的旧取站路由及配置见[对应版本操作](../../wiki/precision-speed.md#匿名选站)，不用于新版。

## 配置与转发边界

`settings.products.precision_speed.candidates` 可省略，默认每应用每进程 600 次/60 秒、目录查询预算 1000 毫秒。`requests_per_minute` 必须为正数；`query_timeout_ms` 可配置为 1–1500 毫秒。配额计入通过参数校验的 GET 和隐式 HEAD，不排队等待配额。`429` 提供本实例当前窗口剩余秒数（向上取整），无可用节点及目录读失败或超时返回 `503`，没有已知恢复时间时不附 `Retry-After`。

- `ingress: unknown`（默认）：不做 IP 归属。即使客户端同意，也不从头部猜测来源。
- `ingress: direct`：只适用于没有反代的直连拓扑。读取由 Loco `serve_router` 提供的真实 TCP 对端；仅查询公网地址。忽略所有转发头。
- `ingress: proxy`：`trusted_proxies` 列出实际直接对端的精确 IPv4 或 IPv6 地址，不填客户端地址或共享网段。Hub 只接受这些对端提供的单个 `X-Precision-Speed-Client-IP`，值必须是无端口、无列表的公网地址。入口须先删除客户端传入的同名头，再用它核实的地址覆盖；链式入口不能核实原始来源时清除此头。`Forwarded`、`X-Forwarded-For` 和 Loco 的 `RemoteIp` 不参与此规则。限制 Hub 监听范围及网络可达性，禁止不可信调用者从受信地址直接访问 Hub。运行前分别验证经入口与绕过入口的请求，确认无法借请求头指定选站地址。

可选 `xdb_directory` 指向[已核验的双栈 XDB 数据目录](ip-region.md)。加载在启动阶段进行，文件缺失或校验失败不启用其中任一家族。请求只在 `use_ip_hint=true` 且系统代理未明确开启时尝试有界本地查询；缺省 `has_system_proxy` 表示未知。没有可信公网来源、归属缺失或预算用尽都会选通用候选。归属不改变准入条件，没有在线归属回退。

入口的访问日志和追踪需按路由模板、状态、耗时和服务端 `x-request-id` 关联。关闭或脱敏记录完整 URI、查询、原始对端和来源头、凭据、节点地址的默认日志规则。入口不要用调用方传入的请求 ID 作为日志关联字段；Hub 为候选请求另发 ID。归属地址不随响应下发，不写入持久化存储。

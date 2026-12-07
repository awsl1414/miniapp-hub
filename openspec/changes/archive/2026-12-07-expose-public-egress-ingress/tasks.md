# Tasks

## 1. 查清入口链路

- [x] 1.1 从本机访问 `https://hub.llz.asia/_health`，确认入口是 openresty 并记录 `remote_ip`。
- [x] 1.2 用只打印请求头的临时监听接管 5150，经公网入口发一次请求，记录 openresty 实际带上的 `X-Real-IP`、`X-Forwarded-For`、`REMOTE-HOST`、`X-Forwarded-Proto`、`X-Forwarded-Port`，以及首字节是否为 PROXY 头。
- [x] 1.3 核对 `frpc.toml`、`frps.toml` 与 `compose.yaml`：确认 `network_mode: host`、`localIP 127.0.0.1`、两侧均无 `proxyProtocolVersion`，得出 Hub 对端恒为 `127.0.0.1`。
- [x] 1.4 实测 `ingress: proxy` 下本机与公网两条路径的四组结果，确认入口未设置专用头且客户端值被原样透传。

## 2. 配置与安全边界

- [x] 2.1 依据实测排除 `ingress: direct`（对端恒为回环地址），选定 `ingress: proxy` + `trusted_proxies: [127.0.0.1]`。
- [x] 2.2 验证打开 `proxy` 后正常请求仍为 `503`、伪造同名头返回 `200`，判定入口未落实前不得启用，并把本机覆盖回退为 `unknown`（与改动前逐字节一致）。
- [x] 2.3 确认 `ingress.rs` 的信任模型无需改动：只认 `trusted_proxies` 内对端的单个专用头，拒绝多值与非公网地址。
- [x] 2.4 在 `config/configuration-reference.yaml` 的 `ingress`/`trusted_proxies` 段落补上真实拓扑、`direct` 为何不适用、以及为什么必须写精确地址。

## 3. 验证

- [x] 3.1 核对 5150 进程三项特征（启动命令、监听、工作目录），确认 T75 未在跑证据作业后重启 Hub；记录 SIGTERM 需补发一次才能释放端口。
- [x] 3.2 确认重启后端不需要重启 frpc：未动 `frpc` 容器，公网 `/_health` 立即回到 `200`。
- [x] 3.3 确认候选接口在证据作业完成后经公网入口返回 `200` 与真实节点（2 个），与入口来源配置无关。
- [ ] 3.4 入口落实转发头后，经 `https://hub.llz.asia` 验证 `200` 且地址等于本机真实公网出口，并验证伪造同名头不生效。**阻塞：远端 openresty 需要新增一行 `proxy_set_header`，本机无写入权限。**
- [ ] 3.5 入口落实后复查候选在 `use_ip_hint=true` 时按核实地址选地区。
- [ ] 3.6 用微信开发者工具验证小程序真实选站并完成一次测速，记录请求清单与结果。**阻塞：本机 DevTools automator 连接超时（`IDE connect after 3000ms`），IDE 自动化端口未启用。**

## 4. 文档

- [x] 4.1 `docs/wiki/precision-speed.md`：在「先确认公网出口链路」补入口来源配置前置、实测拓扑与所需 openresty 指令；在「自查本次连接的公网出口」补经公网域名的对照验证方法与判定口径。
- [x] 4.2 修正「每次重启后端都要重启 frpc」：当前拓扑为每连接拨号且未启用连接池，实测重启后端不需要重启 frpc。
- [x] 4.3 建立本变更，记录从恒 `503` 到可用的客户端可观察行为、两个被否掉的替代方案与入口阻塞项。

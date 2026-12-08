# Tasks

## 1. 契约与投影

- [x] 1.1 `Endpoints` 增加 `downloadUrl`、`uploadUrl`，纳入指纹；`validated()` 要求 socket/download/upload 三端点同主机同端口，control 入口只要求同主机。
- [x] 1.2 投影输出 `downloadUrl`/`uploadUrl`；缺任一端点的节点排除。
- [x] 1.3 微信双栏对账覆盖全部 HTTPS 端点，显式端口与省略端口不互认。
- [x] 1.4 更新 `docs/api/openapi.json` 并跑 `cargo api-docs --check`。
- [x] 1.5 候选上限改为 6 条（`MAX_PUBLISHED_CANDIDATES`），schema `maxItems`、控制器描述、wiki 与 OpenSpec 同步；Hub 不排序，超上限按目录成员顺序截断。

## 2. 事实与采集

- [x] 2.1 发布事实 `Member` 与 `ControlFact` 携带两端点；采集桥接映射 `web_job::node::Member`。
- [x] 2.2 端点事实记录四端点指纹；目录切版后旧证据失效。
- [x] 2.3 适配器白名单默认登记 `speedtest-cn-v2`，生产仍要求健康与计量证据。

## 3. 验收

- [x] 3.1 空库 503、完整证据 200 的隔离测试（含标准 HTTP 路由）。
- [x] 3.2 过期、停用、不健康、指纹不匹配、缺吞吐端点与单向完成的排除用例。
- [ ] 3.3 真实健康测量与微信域名读取：依赖 T3 适配器与健康作业，另行验收。T8 已交付健康与计量写入作业 `precision_speed_health_measure`（默认关闭，仅回环替身验证，见 `docs/miniapps/precision-speed/t8-health-writer-verification.md`）；真实公网节点与微信双栏读取仍未完成，本项不勾选。

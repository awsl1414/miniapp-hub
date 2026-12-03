# Proposal

## Why

T5 实测推翻「吞吐走 WebSocket」的前提：`wss://<host>:51090/ws` 只做文本回显（延迟），下载走 `GET /download?size=N`、上传走 `POST /upload`；现有候选只下发 `socketUrl` 与单一 `control`，客户端没有端点执行吞吐测量，`download_end` 与 `upload_end_receipt` 也无从产生，等于把候选做成死路。

## What Changes

- 候选 `Candidate` 与内部 `Endpoints` 新增 `downloadUrl`、`uploadUrl`，并纳入端点指纹与 `EndpointFacts` 绑定。
- `Control` 语义按实测修正：`socket` 表示延迟走 WS 回显；`https-request` 只表示控制用途，不再代表吞吐端点。
- 目录采集成员、发布事实 `Member`、端点事实与健康/计量绑定同步扩展；缺下载或上传任一端点的节点不可发布。
- `adapterId` 登记为 `speedtest-cn-v2`，由 `settings.products.precision_speed.candidates.adapters` 控制，默认登记该协议族。
- 候选下发不再裁剪到 3 条：返回目录里通过白名单与健康校验的节点，上限 6 条，顺序仍取目录成员顺序，选站排序全部交给客户端。6 是客户端选站阶段的探测预算口径（每条候选各一次延迟交换），与目录成员数无关。
- 同步更新 OpenAPI（`docs/api/openapi.json`）。

## Capabilities

### Modified Capabilities

- precision-speed-testing：候选契约补全吞吐端点，健康证据的字节/回执来源与实测协议一致。

## Impact

影响 Hub 候选投影、发布事实、端点事实、采集桥接与客户端契约。小程序侧 DTO 需对齐同一 JSON 字段（T3/T1）。项目未发版，直接替换，不保留旧字段别名。真实健康测量仍需 T3 适配器与健康作业，未因此变更放宽。

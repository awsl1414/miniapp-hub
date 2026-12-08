# Tasks

## 1. 契约与配置

- [x] 1.1 `CandidatePublication` 增加响应级 `download: DownloadSource`（结构体，`url` 与 `source`，`source` 取 `tuna` 或 `node`）；删除候选级 `downloadUrl`，不留读取路径。
- [x] 1.2 `settings.products.precision_speed.candidates.download_source`（`tuna` / `node`）与 `mirror_url`；前者无缺省值，启用候选或成绩却缺它即拒启。
- [x] 1.3 `mirror_url` 校验：`https` 绝对地址、必须有路径（与客户端 DTO 同口径，裸 origin 与根路径不构成一次下载）、无 query、无 fragment；`tuna` 必填，`node` 填写时仍校验。
- [x] 1.4 启动解析出 `DownloadPlan`（`Mirror(url)` / `Node`），投影只按它取一个值。
- [x] 1.5 `node` 模式一条响应只下发 1 条候选；`tuna` 模式仍按目录顺序出满 `MAX_PUBLISHED_CANDIDATES`。

## 2. 端点、指纹与准入

- [x] 2.1 `Endpoints::validated()` 只要求 `socketUrl` 与 `uploadUrl` 同主机同端口；删除下载端点校验。
- [x] 2.2 `Endpoints::fingerprint()` 去掉下载部分，节点 `/download` 只用于 `node` 模式的响应级取值。
- [x] 2.3 响应级 `download.url` 按目标应用当前 `requestdomain` 证据核对，未登记时整条响应 `503`。
- [x] 2.4 健康作业仍用节点 `/download` 生成 `DownloadEnd`，并在注释里写明它与客户端下行源可能不同。

## 3. 成绩记录

- [x] 3.1 `precision_speed_private_rounds` 追加可回退的 `download_source` 列（`tuna` / `node`，本变更之前的行留 `NULL`）。
- [x] 3.2 启动期把 `DownloadPlan::token()` 注入成绩政策，保存时随行落库；`methodId` 保持 `speedtest-cn-v3`。
- [x] 3.3 迁移账本与可回退用例同步：私有库往返步数、合成账本清单、升级前后行比对都覆盖新列。

## 4. 文档、夹具与验收

- [x] 4.1 同步 `config/configuration-reference.yaml`、`config/development.yaml`、`config/production.yaml`。
- [x] 4.2 同步 `docs/api/README.md`、`docs/api/openapi.json`（`cargo api-docs`）、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`；响应级 `download` 增加 `source` 字段并写明两源协议差异。
- [x] 4.3 更新候选与成绩夹具：`tests/bruno/live/precision-speed/candidates/get-candidates.bru`、`examples/bruno_demo_b.rs`、`tests/fixtures/**`、`tests/config_check_cli.rs`。
- [x] 4.6 双仓口径对齐：`DownloadPlan::mirror` 的路径判据与前端 `candidate-dto-v1.ts` 的 `downloadSource` 一致（斜杠后至少一个字符），避免 Hub 放行而客户端整批拒绝。
- [x] 4.4 验收：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`（跳过两条既有豁免用例）、`python3 tests/bruno/run.py all`、`openspec validate --all --strict`。
- [ ] 4.5 真机验收：`tuna` 与 `node` 两种来源下各跑一轮真实双向测速，确认小程序 `requestdomain` 已登记镜像主机、成绩行的 `download_source` 与部署配置一致（需真实 AppID 与生产节点，未在本工位验证）。

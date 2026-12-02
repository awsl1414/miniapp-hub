# Proposal

## Why

precision-speed 的四组接口在不同阶段交付，命名、分页、错误、幂等、认证各有一套局部约定，设计文档与代码之间也有缺口：
`SaveBody` 没有 `intent`，游客凭证路由不存在，`scoreReport` 只被拒绝未实现，预算与读数上限仍是旧值，
提交窗还是独立的 `max_submit_age_ms`。前端要盲接，必须在几份文档和源码之间来回比对，任何一处不一致都会变成联调成本。

用户已裁定：所有用户（含游客）成绩都上报；用户显式选择的记录必定上传、不受部署开关约束；测速完即上传；
成绩保留 30 天；预算下行 10,000,000,000 B、上行 1,000,000,000 B；异常判定 8,000,000,000 / 800,000,000 bit/s；
前端只读 Hub 下发的 `budget`；Web 预览也配齐 Hub 配置。这些规则需要落进一份可逐条引用的契约。

## What Changes

- 新增唯一规范来源 `openspec/changes/finalize-precision-speed-api/contract.md`，覆盖 37 个已注册操作、
  1 个已设计的游客凭证操作和 1 个已设计的 `scoreReport` 请求字段。
- 统一通用约定：operationId 前缀、游标分页信封、错误码闭集与 `details.kind`/`issues`、幂等键与版本前置条件、
  三个安全方案与挑战、`Receipt` 判别联合、`*Ms`/`*Bps`/`*Bytes` 单位。
- 把用户裁定的产品规则写进契约：全量上报、`intent`、提交窗等于保留期、新预算与读数上限、前端只读预算。
- 记录实现差距，按 A–G 七批分组，给出文件位置与阻塞规则。
- 在 `docs/miniapps/precision-speed/api-contract.md` 留一份面向实现的索引、审计摘要、盲接自检、待裁决项和平台问题。
- 只改设计与规格，不改 `src/`、`config/`、`tests/`。

## Capabilities

### ADDED Capabilities

- `precision-speed-api`：precision-speed 全部 HTTP 接口的统一契约、共享 DTO、认证、错误、分页、幂等与数值政策。

### Modified Capabilities

无。本变更不改变已归档能力的行为，只把分散的设计收敛成一份契约并列出实现差距；
相关能力（`precision-speed-result-reporting`、`precision-speed-community`、`precision-speed-testing`）的增量仍由各自变更维护。

## Impact

- 文档：新增 `openspec/changes/finalize-precision-speed-api/{proposal,design,contract,tasks,gaps}.md` 与
  `specs/precision-speed-api/spec.md`；新增 `docs/miniapps/precision-speed/api-contract.md`。
- 后续实现：`src/controllers/miniapps/precision_speed_results.rs`、`precision_speed_community*.rs`、
  `src/miniapps/precision_speed/{startup,candidates,results,community}`、`src/dtos/precision_speed_community/`、
  `src/openapi.rs`、`config/*.yaml`、`docs/api/openapi.json`、`tests/bruno/`。
- 客户端可观察变化：本变更不发布代码；实现批次落地后，客户端会看到新预算、`intent`、游客凭证、
  `scoreReport`、统一错误码与请求头。项目未发布，不保留兼容分支。
- 平台通用接口：只引用，不修改；规范问题记录在 docs 页。

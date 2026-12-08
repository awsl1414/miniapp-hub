# T16 成绩上报设计合同对账

**基线：** Hub `dev@eea3d26`，分支 `awsl1414/t16-design-reconcile`。核对日期 2026-12-02。
**范围：** 只改设计文档与规格，运行时代码、迁移和前端仓未改。

> **已被取代：** 本节记录的「用户可在设置关闭的上报开关」已由[决策记录 D-01](decisions-2026-12-02.md)推翻：上报开关是部署配置 `settings.products.precision_speed.results.reporting_enabled`，用户无权关闭，用户级开关路由已删除。`leaderboard_enabled`／`comparison_enabled` 也已删除（见[决策记录 D-10](decisions-2026-12-02.md)结论），下文提到的这两个键与对应 `403` 错误码仅作当时的对账记录。本页其余内容保持当时的对账记录，涉及上报开关处以后者为准。

## 一、用户最终决定

私有上报属于服务条款范围内、履行服务所必需，默认开启且不逐次征得同意；必须提供用户可在设置关闭的上报开关；只有公开上榜需要用户逐条明确确认。用途/节点/方法登记、隐私告知和数值政策不再存数据库行，改为配置项或删除。四张登记表与旧的 `reporting-consent` 端点整体作废。

## 二、新合同要点

**配置** `settings.products.precision_speed.results`（`deny_unknown_fields`，带默认值）：`leaderboard_enabled=false`、`comparison_enabled=false`、`retention_ms=2592000000`、`max_submit_age_ms=3600000`、`max_future_skew_ms=300000`、`guest_ttl_ms=86400000`、`claim_ticket_ttl_ms=86400000`、`receipt_ttl_ms=604800000`。

**唯一新增持久状态**：表 `precision_speed_result_reporting_prefs`，`(deployment, app, subject) → reporting_enabled boolean NOT NULL DEFAULT true`，不复用 `miniapp_privacy_consents`。

**接口**：新增 `GET/PUT /me/results/reporting`（`{enabled}`）；删除 `GET/PUT/DELETE /me/results/reporting-consent` 与 `GET /results/reporting-notice`；`SaveBody` 只含 `summary`，带 `consentRevision` 视为未知字段 `422`。

**错误语义**：上报关闭时保存 `200` + `result:{outcome:"disabled"}`，不落库；`leaderboard_enabled=false` 时榜单、公开预览、发布返回 `403 leaderboard_disabled`；`comparison_enabled=false` 时比较返回 `403 comparison_disabled`；上榜撤回在关榜后仍可用；旧路由 `404`。

## 三、改动文件

| 文件 | 改动 |
| --- | --- |
| `openspec/changes/add-precision-speed-result-reporting/design.md` | 重写：配置节、`reporting` 开关接口、关榜/关比较 403、`SaveBody={summary}`、读数上限沿用采集 `Budget`；文末新增「## 已作废的设计（2026-12-02）」简述被推翻内容。 |
| `.../specs/precision-speed-result-reporting/spec.md` | 重写受影响的四条需求与场景：默认上报与开关、开关读写幂等、关闭后本人行权、关榜关比较、关闭后保存 disabled、旧 `consentRevision` 422。 |
| `.../proposal.md` | 重写 Why / What Changes / Capabilities / Impact：配置化、四表删除、开关表新增。 |
| `.../tasks.md` | 1.1–1.4 改为配置读取、开关表、删除迁移；2.1 加配置门控验收；2.3 进度说明标注旧合同作废。 |
| `docs/miniapps/precision-speed/dispatch-plan.md` | 第 9、16、21、62 行同步：明确有用户开关、上榜/比较为配置开关、四表登记作废并保留原对账记录。 |
| `docs/miniapps/precision-speed/README.md` | 需求表与成绩章节改为默认上报 + 可关闭开关。 |
| `docs/miniapps/precision-speed/stage-handoff.md` | 第二节标注旧「独立同意后默认私传」合同作废，保留原记录。 |
| `docs/wiki/precision-speed.md` | 成绩接口节修订提示：旧 consent 端点、`consentRevision`、四表 `503` 闭锁作废；目标接口与错误语义。 |

## 四、作废标注位置

- `design.md` 文末「## 已作废的设计（2026-12-02）」，列四张登记表、`registry.rs` 读取逻辑、`reporting-consent`/`reporting-notice`、`consentRevision`、`403 consent_required`、`ConsentState`、逐用途审批 `503` 闭锁、节点/方法登记与读数上限、`noticeVersion`/`409 notice_changed`。
- `dispatch-plan.md` 第 16 行冻结合同列、第 21 行、第 62 行 A2 对账段。
- `README.md` 需求表；`stage-handoff.md` 第二节；`wiki/precision-speed.md` 成绩接口节。

以上均为标注而非删除，历史证据保留。

## 五、代码影响清单（本任务未改，供 T17 对照）

### 要删除

- `src/miniapps/precision_speed/results/production/registry.rs`：`admission()`、`ApprovedPolicy`、`approved_policy()`、`registration()`、`reporting_registration()`、`leaderboard_registration()`、`Purpose` 枚举；配套 `PolicyRow`、`RegistrationRow`、`RegistrationRecord`。
- `src/miniapps/precision_speed/results/consent.rs`：`ReportingConsent`、`ConsentState`、`Grant`、`ApprovedNotice`、`ExplicitConsent`、`active_grant()`、`decide_change()`。
- `src/miniapps/precision_speed/results/consent_receipt.rs`：`ConsentAction::{Grant,Withdraw}`、`decide_consent_action()`、`ConsentInput`/`ConsentSlot`/`OriginalConsent`。
- `src/miniapps/precision_speed/results/private_store.rs`：`SubjectRow::consent()`、`update_consent()`、`consent_receipt()`、同意列 `consent_generation`/`consent_revision`（`ROUND_COLUMNS` 与写入语句）。
- `src/miniapps/precision_speed/results/records.rs`：`SaveInput.consent_revision`、`SaveContext.consent`、`ReportingPolicy.notice`、`decide_save` 中 `active_grant` 调用。
- `src/miniapps/precision_speed/results/production/mod.rs`：`Failure::ConsentRequired`/`StaleConsent`/`NoticeChanged`、`Results::save` 的 `consent_revision` 参数、`save_receipt` 的代次复核。
- `src/controllers/miniapps/precision_speed_results.rs`：`status_of`/`error_response` 的 `403 consent_required` 与 `409 notice_changed`。
- 迁移：新建删除迁移撤除 `precision_speed_result_notices`、`precision_speed_result_purposes`、`precision_speed_result_policies`、`precision_speed_result_registrations`，移除私有结果行的 `consent_generation`、`consent_revision` 列；不改历史迁移。
- 配置与启动：`src/miniapps/precision_speed/startup.rs` 新增 `results` 配置对象；删除因缺登记返回 `Unavailable` 的路径。

### 要新增

- `src/miniapps/precision_speed/results/prefs.rs`（建议）：上报开关读写，表 `precision_speed_result_reporting_prefs`。
- 配置结构 `ResultsSettings`（`deny_unknown_fields` + 默认值），挂在 `Settings` 的 `results` 字段。
- 控制器：`GET/PUT /me/results/reporting`，保存关闭时的 `{outcome:"disabled"}`；关榜/关比较的 `403 leaderboard_disabled`／`comparison_disabled`；路由删除 `reporting-consent`。
- 迁移：新表 `precision_speed_result_reporting_prefs`（`(deployment, app, subject)` 主键或唯一，`reporting_enabled boolean NOT NULL DEFAULT true`）。

### 测试与前端

- `results/tests.rs`、`private_store/tests.rs`、`private_store/public_read_tests.rs` 中 `consent_revision`、`Denial::ConsentRequired`、四表夹具需按开关语义重写。
- `docs/api/openapi.json` 用 `cargo api-docs` 重新生成；当前有 5 处 `consent_required` 描述待更新。
- 前端仓（不可写）：`hub-results-client.ts` 保存体去掉 `consentRevision`、新增 `reporting` 读写；`hub-results-runtime.ts` 设置页开关；处理 `{outcome:"disabled"}` 为非错误；前端活动 OpenSpec 同步。

## 六、验证结果

- `openspec validate add-precision-speed-result-reporting --strict`：通过。
- `openspec validate --all --strict`：20 项通过，0 失败（两项 archive 提示属 `precision-speed-testing`，与本变更无关）。
- 文档相对链接检查：改动文件内相对链接全部有效。
- 未运行 `cargo fmt`／`clippy`／`test`：本任务未改 `src/**`、`migration/**`。

## 七、交付说明

用户已对上报开关、关闭语义、配置化与四表作废作出决定，本文未保留待确认问题。前端仓规格的同步修订需另行派发到前端工位。

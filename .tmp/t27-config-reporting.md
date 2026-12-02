# T27 Hub：上报开关改为部署配置，移除用户开关

基线 `69ab1da`（含 T22），分支 `awsl1414/t27-hub-config-reporting`。
用户裁定遵循：**上报由部署配置控制，用户无权关闭**，推翻 T17/T20/T22 的用户开关设计。

## 一、移除清单（T17/T22 遗留）

| 对象 | 处理 |
|---|---|
| 域模型 `src/miniapps/precision_speed/results/preference.rs` | 整文件删除（`ReportingPreference`、`PreferenceAction`、`PreferenceDecision`、`default_preference`、`view`、`PreferenceView`）；`results/mod.rs` 去掉模块声明 |
| 私存层 `results/private_store.rs` | 删除 `LockedSubject::reporting` 字段、`PreferenceRow`、`lock_preference()`、`Target::Preference`、`set_reporting()`、`StoredSave::Disabled`；`SaveContext` 不再带开关字段 |
| 域判定 `results/records.rs` | 删除 `SaveContext::reporting_enabled`、`SaveDecision::Disabled` 与 `decide_save` 中的关闭分支（无双条件残留） |
| 生产层 `results/production/mod.rs` | 删除 `reporting_preference()`、`set_reporting_preference()`、`reporting_receipt()`、`preference_view()` 及 `StoredSave::Disabled` 匹配臂 |
| 注册表 `results/production/registry.rs` | 删除 `reporting_preference()`、`reporting_action()` 两段 SQL 读取 |
| 控制器 `controllers/miniapps/precision_speed_results.rs` | 删除 `REPORTING_PATH`、`/me/results/reporting` 路由、`read_reporting`、`update_reporting`、`ReportingBody`、`receipt` 的 `"reporting"` 分支；回执 `action` 文档改为 `save\|delete\|claim\|publish\|unpublish` |
| 路由策略 `controllers/miniapps/mod.rs` | 去掉 `REPORTING_PATH` 的策略登记 |
| OpenAPI `src/openapi.rs` | 去掉两个 handler 导入与 `REPORTING_PATH` 合约项 |
| 迁移 | **未删除** 030000（它还承担撤除四张登记表、移除同意代次列的职责）；新增可回退迁移 `m20261202_040000_drop_precision_speed_result_reporting_prefs` 撤表 |

关于迁移的处理理由：030000 不是单纯的“开关表迁移”，它同时删除 `precision_speed_result_{notices,purposes,policies,registrations}`
并移除 `consent_generation`／`consent_revision` 列，删文件会回滚这些仍然有效的前滚。
因此采用“追加一笔撤表迁移”，对全新库与已按旧 030000 建过表的库都收敛到同一结构，且不改历史迁移。

## 二、新增点

1. **配置字段** `ResultsSettings.reporting_enabled: bool`
   - 默认 `true`；`Default` 实现与文档注释同步；`validate()` 无需新边界（布尔值）。
   - `config/development.yaml`、`config/production.yaml`：
     `reporting_enabled: <%= get_env(name="PS_RESULTS_REPORTING", default="true") %>`
   - `.env.example`：`PS_RESULTS_REPORTING` 占位（注释说明默认值与语义）。

2. **保存路径**（`Results::save`）
   ```rust
   if !self.settings.reporting_enabled {
       return Ok(SaveOutcome::Disabled);
   }
   ```
   在开启事务之前返回，因此**不写任何行、不占原动作键**；响应体仍是 `{"outcome":"disabled"}`（形状不变，语义变为“本站不接收上报”）。
   认证仍由控制器先行完成，不会把未认证请求答成 `disabled`。

3. **迁移** `m20261202_040000_drop_precision_speed_result_reporting_prefs`
   - `up`：`DROP TABLE IF EXISTS precision_speed_result_reporting_prefs`（只存用户偏好、无外键引用，删表即可）。
   - `down`：按 030000 原定义重建同名表（列、主键、`subject_kind`/`updated_at_ms`/`(last_action_key IS NULL) = (last_action_enabled IS NULL)` 约束一致）。

4. **测试**
   - 域层：删除 `s01_disabled_reporting_writes_nothing`、`s03_reporting_toggle_defaults_on_and_is_idempotent`；`s02_disabled_toggle_does_not_hide_existing_round` 改名为 `s02_existing_round_replays_without_rechecking_policy`。
   - 存储层：`postgres_default_reporting_saves_without_consent`（保留保存/重放/冲突/读删），`postgres_save_and_toggle_serialize_in_both_orders` 改为 `postgres_concurrent_saves_of_same_round_serialize_on_subject_lock`（同轮并发仍走主体行锁并幂等返回原效果）。
   - HTTP 层（`tests/precision_speed_results_http.rs`）：
     - `reporting_switch_routes_are_gone`：`GET/PUT /me/results/reporting` 均 404。
     - `receipt_requires_session_and_rejects_unknown_actions`：未认证 401；`reporting` 与 `consent-grant` 等未列动作一律 422 `invalid_input`。
     - `deployment_switch_stops_new_reports_but_keeps_reads_deletes_and_publishing`：同一专库装配两套部署（`reporting_enabled: true/false`）。开启时保存落库；关闭时保存体**恰为** `{"outcome":"disabled"}`、`precision_speed_private_rounds` 行数不变、重试同结论、`save` 回执 `unresolved`；关闭状态下读、列表、公开预览、公开、删除全部 200。
   - 迁移账本：`tests/precision_speed_fact_migrations.rs`、`tests/precision_speed_score_b2_migrations.rs`、`private_store/public_read_tests.rs`、`private_store/tests.rs` 的账本断言补 040000；新增“全新迁移不得留下偏好表”的 `to_regclass(...) IS NULL` 断言。
   - OpenAPI 计数：`tests/requests/openapi.rs` 由 53 改为 51。

5. **文档**
   - `docs/api/README.md`：路径/操作计数 10→9 条路径、14→12 个操作；两册规模 40/53→39/51；上报段落改为部署开关；回执动作枚举去掉 `reporting`。
   - `docs/wiki/precision-speed.md`：上报段落与“旧同意合同已作废”注记重写为“上报开关是部署配置”，并写明用户开关路由已 404、`receipts/reporting` 为 422。
   - `docs/api/openapi.json` 重新生成（`cargo api-docs`）：删除 `/me/results/reporting` 两个操作与 `PreferenceView` 组件，回执描述同步。
   - `docs/wiki/status.md`、`docs/miniapps/precision-speed/README.md`、`api-integration-audit.md`：这些页描述“当前行为”，不改会与代码直接矛盾，一并改为部署开关口径并更新计数。
   - OpenSpec `add-precision-speed-result-reporting`：`design.md`（Context/Decisions/Migration Plan/Configuration/HTTP Contract/DTO/存储边界/已作废设计）、`proposal.md`、`specs/precision-speed-result-reporting/spec.md`（requirement 改为“默认私有上报与部署侧上报开关”，场景改为“部署关闭时保存被拒/部署开启时默认上报/用户开关接口不存在/关闭后本人数据仍可行权”）、`tasks.md`（1.3 改写，新增 1.5）。

## 三、迁移回退验证

在隔离专库的临时 schema 内直接执行迁移 SQL（该库专供测试，验证后已 `DROP SCHEMA`）：

| 步骤 | 结果 |
|---|---|
| `down`（建回原表）后插入一行 | `rows=1` |
| `up`（撤表）后 `to_regclass` | `absent`（原行随表消失） |
| 再次 `down` | 表重建、`rows=0` |
| 列结构 | `deployment_id uuid NOT NULL, app_id uuid NOT NULL, subject_kind smallint NOT NULL, subject_id uuid NOT NULL, enabled boolean NOT NULL, last_action_key uuid NULL, last_action_enabled boolean NULL, updated_at_ms bigint NOT NULL` |
| 约束 | 主键 + `subject_kind_check` + `updated_at_ms_check` + `..._check`（两列同空的成对约束），与原定义一致 |

自动化侧另有两条断言覆盖同一事实：`postgres_private_migration_round_trip`（`PrivateSchema` 全量 `down(Some(4))` 后四张基础表均不存在、再 `up` 成功）与全新迁移账本里“偏好表必须不存在”。

不破坏已有数据：030000 建立的偏好行只承载用户开关，撤表即删；`precision_speed_private_rounds`／`_actions`／`reporting_subjects` 与公开投影均无对该表的引用（全仓仅有已删除的读写代码引用它）。

## 四、测试输出

```
cargo fmt --all -- --check                  clean
cargo clippy --workspace --all-targets -D warnings   clean（0 warning）
cargo api-docs --check                      docs/api/openapi.json / openapi-service.json 已同步
TEST_DATABASE_URL=… cargo test --workspace --locked --no-fail-fast
  passed: 591, failed: 1
```

唯一失败：`platform::content_safety::media::wire::avatar_cases::p2_real_upload_review_projection_and_release`
（`tests/fixtures/miniapp_media_safety_m1/avatar.rs:84`，`left: 408, right: 202`——它自己起的本机夹具服务返回 408 超时）。
这是既有的负载敏感 flaky，与本变更无关（该路径 `platform/content_safety`、`platform/storage` 不含本次改动的任何符号）。单独复跑：

```
cargo test --locked --lib avatar_cases      → 4/4 通过（连续四次）
cargo test --locked --lib p2_real_upload…   → 通过
```

即：全量并行负载下间歇 408，单跑稳定通过。

## 五、顺带修复的既有缺陷（需协调者确认口径）

`Results::publication_preview` / `publish` / `withdraw` 把 `now_ms(db)` 的**毫秒**值当成**微秒**传给
`publication::Authority`（形参名 `now_us`）。下游 `session_time()` 又 `div_euclid(1000)`，
时间落到 1970 年，随后被主体时钟下界 `TransactionTime::new(now, clock_floor_ms)` 判成 `Unavailable`，
对外表现为**公开预览/公开/撤回一律 503**。此前没有 HTTP 用例走过这三条路径，所以未被发现；
本任务的验收项“配置关闭时公开等既有能力不受影响”必须先走通它。

修复：新增 `micros(ms)` 换算（毫秒→微秒，带单位契约注释），三处调用点改为 `Some(&micros(now))`。
修复后 `deployment_switch_stops_new_reports_but_keeps_reads_deletes_and_publishing` 的预览 200、公开 200、
列表可读到 1 条（该用例同时是这条缺陷的回归用例）。

## 六、残留缺口

1. **未做 OpenSpec 归档/主规格同步**：变更仍处活动状态，`openspec/specs/` 未动；按项目规则归档时再同步。
2. **`openspec validate --strict` 未运行**（未在本机确认 CLI 可用），文档已按 `openspec/config.yaml` 的中文与结构约定手工对齐。
3. **Bruno 集合未改**：`tests/bruno/` 里没有引用 `/me/results/reporting` 或用例名含 reporting 的文件，因此无需删改，也未新增部署开关用例（关闭态更适合 Rust 集成测试，已在 HTTP 用例覆盖）。
4. **生产部署配置的实际 secret 未动**（按任务约束）；生产启用 `PS_RESULTS_REPORTING` 的取值与生效需运维在部署侧完成。
5. **历史记录类文档保持原样**：`docs/miniapps/precision-speed/t16-design-reconcile-report.md`、`t21-doc-fixes-report.md` 等是当时任务的验收记录，描述的是彼时事实，不做回改；`design-conflicts-audit.md` 的 C-04/C-05 在本工作树内仍是旧结论（主树另有一份已按 D-05 更新的未提交版本）。
6. **前端仓未动**（另一工位）：前端仍会调用 `GET/PUT /me/results/reporting`，在 Hub 侧现在得到 404；前端删开关 UI 与消费层属对端工位，需要与本提交同批发布，否则控制台会看到 404。
7. **`precision_speed_result_reporting_prefs` 在 030000 创建又被 040000 立即删除**：全新库会多一次建表+删表（无数据、开销可忽略），换来的是“不改历史迁移 + 已有库可收敛”。若协调者更倾向清理 030000 文本，需要同时接受已迁移库留下孤儿表。
8. 本工作树提交前状态：改动全部在工作树内，未提交（等待协调者签收）。

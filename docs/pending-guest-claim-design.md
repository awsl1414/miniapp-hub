# 游客成绩上报与登录后认领：暂存的设计状态

> 状态：**暂存，暂停实施**。2026-12-08 编排者与用户对话停在此处，等用户回来看完两个待定问题再继续。
> 本文只记录已确认的事实、已做出的决定、未决的问题，不包含实施步骤。实施规格等用户拍板后另出。

## 一、产品流程（用户已确认）

用户无论是否登录，测速完成后都会自动上报服务器。完整流程：

1. **测速完成 → 自动上报**，用户无感。
   - 已登录：存到账号（member 桶）。
   - 未登录：签发游客凭证，存到匿名桶（guest 桶）。
2. **用户点「公开/上榜」→ 未登录则触发登录**。
3. **登录后 → 把游客桶里的这轮成绩认领到账号** → 正常公开。

第 3 步的「认领」是当前缺失的一环，也是本任务的全部内容。

### 曾经讨论过、已被否决的替代路线

曾经提出「测速只留本机、点上传才登录、未登录不签游客身份」的简化路线（路线 B）。
用户明确「无论是否登录都上报」后，**路线 B 作废**：无登录上报就必须有游客身份桶。
不要重新提这条。

## 二、已确认的技术事实（均已核对源码）

| 项 | 现值 | 出处 |
| --- | --- | --- |
| 成绩保留期 `retention_ms` | 30 天（默认） | `src/miniapps/precision_speed/startup.rs` |
| 提交窗口 | **等于保留期 30 天**，不是 24h | `src/miniapps/precision_speed/results/records.rs:166` `submit_until = completed + retention_ms` |
| 游客令牌 TTL `guest_ttl_ms` | 24h（默认） | `config/development.yaml`、`startup.rs` |
| 认领按令牌摘要查桶 | 新令牌认领不了旧令牌成绩 | `src/miniapps/precision_speed/results/private_store/claim.rs` |
| 匿名比较端点 | `security: []`，完全匿名，不读私存记录 | `docs/api/api-design.yaml:7799` |
| 认领契约 | 已完整，`X-Precision-Guest-Token` + `ClaimBody.claimToken` | `api-design.yaml` claim / claim-preview 两操作 |

**核心矛盾（本任务要解决的就是它）**：认领要求游客令牌仍有效，令牌 24h 过期，
但成绩在服务器保留 30 天。24h 后登录的用户，服务器上还有成绩，但本机令牌已失效，
认领不回来。

## 三、已经做出的决定（编排者定，用户未反对）

### 1. 游客令牌落盘 + 桶标识 `bucketId`

- 存储键 `precision-speed:guest:v1:<appId>:<deployment>`，记录 `{ guestToken, expiresAtMs, bucketId }`。
- 跨页面、跨冷启动存活。现状令牌在 `reporting-port.ts` 闭包里，离页即失，
  游客成绩永远进不了可认领的桶。
- **必须加 `bucketId`**：`ProvenanceScope` 只有 5 段（`features/history/index.ts:35-40`），
  游客 `subjectId` 是常量 `'guest'`，所有桶会共用同一 scope key，认领时拿当前令牌去认领
  别人的桶必然冲突。`bucketId` 取代常量 `'guest'` 作 scope 段。
- 存量游客记录**不迁移**（项目禁兼容代码），报告写明不连续。

### 2. 不续期，到期重签新桶；旧桶成绩靠登录认领带走

- 续期既让匿名桶无限延长（等于永久匿名身份），又救不了旧桶成绩（新令牌认领不了旧令牌成绩）。
- 真正的兜底是「登录后认领」。

### 3. 认领成功后必须重新归属，否则不能上榜

- `readProvenanceEvidence`（`features/ranking/provenance-evidence.ts:18`）要求
  `remote.scope === scope`，排行侧传的是**成员** scope（`platform/wechat/hub-trusted.ts:854-860`）。
- 游客成绩的 `remote.scope` 是 `.../guest/<bucketId>`，认领后若不动，永远 ≠ 成员 scope，
  **认领成功也永远不能上榜**。
- 做法：用 `readClaimApplied`（`features/history/hub-results-contract.ts:425-436`）返回的
  `{resultId, resultRevision, retainedUntilMs, comparisonKey}` + 本机 `summary` + 成员 scope
  重建 `ResultProvenance`，重新 `attachProvenance`。成员 scope 拼法必须与 `hub-trusted.ts:854`
  排行侧完全一致，用测试锁死。

### 4. 认领失败分类，不静默

`claimed` / `claim-conflict` / `expired` / `no-guest-token` / `unavailable`。

## 四、未决问题（用户需拍板，按顺序问）

### Q1. 可认领窗口取多长？（决定 `guest_ttl_ms`）

同一个量在不同环节名字不同，这里统一成「可认领窗口」：用户在测速后多久之内登录，
仍能把这段游客成绩认领到账号。

- **选项 A：30 天，与成绩保留期一致**。语义最简单——成绩留多久，令牌就能认领多久。
  代价是匿名身份最长存活 30 天。**编排者倾向此项**。
- 选项 B：24 小时（保持现状）。只覆盖「测速完立即点公开」的主路径，隔天登录认领不回来。
- 选项 C：7 天，折中。

### Q2. 超出可认领窗口的游客成绩，前端怎么处理？

- **选项 A：保留本机、不提供公开入口**。历史页标记「匿名成绩，已无法认领」，仍可本机查看，
  不静默删用户数据。**编排者倾向此项**。
- 选项 B：直接丢弃，界面不再出现。
- 选项 C：保留并显示，点击时才提示「已过期不可认领」。

> 问这两个问题时用户打断了，转而要求「暂存文档、暂告一段落」。所以两项都还没答。

## 五、代码现状（截至 2026-12-08 暂停时）

### Hub 仓 `dev@4b4dedc`

- 后端契约完整，不需要改 `docs/api/api-design.yaml`。
- 全部测试绿（812 passed / 0 failed / 8 ignored）。
- **无待办**。认领的后端逻辑本来就实现了，缺的只在前端接线。

### 前端仓 `dev@1308caf`

已完成并合入：

- 配图失败原因分类（`5fb946f`）。
- 游客匿名桶存储层 `src/platform/wechat/guest-bucket-storage.ts`（`2d00102`），7 条用例全绿。

**未完成**（最后一个 W10 工位被 kill，没回执）：

- 上报端口接线：令牌从闭包改走存储；游客 `subjectId` 改用 `bucketId`；删 `GUEST_SUBJECT` 常量。
- `hub-trusted.ts:458` 的 `claim: false` 改为「成员会话 + 本机有未过期游客桶」。
- `claim-preview` / `claim` 发 `X-Precision-Guest-Token`（当前桶令牌，非 Bearer）。
- 认领成功后重新归属（见三.3）。
- 认领失败分类（见三.4）。

**另有一个与认领无关、但当前是红的问题**（暂停时发现，待修）：

- 前端 `npm test` 有 3 个失败，**根因是测试夹具时间炸弹**，不是代码回归。
- `tests/history-hub-results/rendered-history.test.ts` 的 `COMPLETED_AT = 1796083199000`
  （2026-11-30 23:59:59 UTC），公开窗 +168h 恰好 2026-12-07 23:59:59 UTC 到期，
  现已过期。`detail.vue` 用 `Date.now()` 判 `within`，过期后 `publish` 恒 false。
- 修法：夹具改成相对当前时间生成，或注入固定时钟。这是独立的小修，与认领无关。

### 已知的完整实施规格位置

- 游客桶 + 认领的完整规格：`/tmp/w10-reply25.md`（可能已随临时目录清理丢失，
  关键点已全部抄录在本文第三节，以本文为准）。
- 三个过期用例修正（已完成，W13）：`.git/preserved-reports/` 无报告，结论见 Kaneo #211 完成记录。

## 六、恢复条件

用户回答 Q1、Q2 后：

1. 按答案更新 `config/*.yaml` 的 `guest_ttl_ms`（若 Q1 选 30 天则改为 30 天量级）。
2. 重派一个前端工位，按第三节四条决定完成第五节列出的未完成项。
3. 顺手修时间炸弹夹具（独立提交）。
4. 用户用真实登录态验一次：未登录测速 → 点公开 → 登录 → 认领成功 → 可查看/上榜。

## 七、Kaneo 对应条目

- #212「游客身份持久化与登录后认领（设计决定已定，待确认取舍）」在「待用户裁定」栏。
- #214「游客身份持久化 + bucketId + 登录后认领（W10 实施中）」在「派发执行中」栏，
  实际工位已死，恢复时需重派或移回。

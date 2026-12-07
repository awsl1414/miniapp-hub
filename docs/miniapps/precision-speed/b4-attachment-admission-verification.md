# B4 测速附件独立准入与裁剪验收

本轮交付 OpenSpec 5.1 的独立前置：按显式合成登记和调用方提供的可信时刻校验单份报告，生成可供后续域层保存的六字段快照。不证明测量真实、轮次归属或帖子版本可见；没有接入运行态，也没有完成 B4 或勾选 5.1。

## 冻结输入

- Hub 从干净的 `dev` `f024ee442cf089d88711bac5c6085c762e6838b8` 开始，依据[独立准入设计](../../../openspec/changes/archive/2026-12-07-add-precision-speed-community/design.md#测速附件的独立准入)、[附件规格](../../../openspec/changes/archive/2026-12-07-add-precision-speed-community/specs/precision-speed-community/spec.md#requirement-测速附件隔离与单写切换)与[任务 5.1](../../../openspec/changes/archive/2026-12-07-add-precision-speed-community/tasks.md#5-测速附件b4)。
- 前端只读 `dev` `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0`。该提交的 `openspec/changes/adapt-community-to-miniapp-hub/contract-fixtures.md` 中 F7 附件 JSON 实际位于第 93 行（派发引用第 110 行）。按同一提交的 `shared/cloud/community.ts` → `server/modules/ranking/model.ts` 核对 `ScoreReportV1`，旧 `score.ts` 只用来校对数值类型及轮次的规范形式。F7 话题回环和前端候选报告只作参考，未叠任何候选补丁。
- 合成节点 `fixture-node`、口径 `fixture-method`、标签 `合成节点` 来自 F7。上下行上限分别为 12,000,000 和 2,000,000 bps，另有一组用于错配与网络允许集的合成组合。型号、1024 字节报告预算和可信时刻 `1800000002000` 都只是此套件夹具。登记和预算由调用方显式传入，无默认活跃组合。没有从 H2/H3、私有成绩标识、排行或历史推导登记。

## 定向结果

| 验收项 | 已验证的行为 |
| --- | --- |
| F7 及隐私裁剪 | F7 原样与加登记型号的报告都生成同一快照；对完整 JSON 对象做等值断言，只含 `nodeLabel/source/downloadBps/uploadBps/latencyMs/networkType`。没有轮次、节点或口径 ID、完成时间、原报告、设备型号、IP、主体或对象键。`source` 固定为 `userShared`。 |
| 严格输入 | 逐项删除必填字段和替换为错误类型均拒绝；拒绝额外字段、重复键、数组、尾随 JSON、显式 `deviceModel:null`、错版及未知网络名。字节预算测前一字节、等值、后一字节。 |
| 轮次 | 固定 22 字符、URL 安全字符集、无填充、解码为 16 字节；拒绝错长、填充、非 URL 字符、空白和非零尾位。只核对编码，不判定轮次产生过程或归属。 |
| 数值 | 完成时间为正安全整毫秒；测零、负数、小数、可信上界前/等/后及安全整数上限。速率有限、严格大于零且不超各自登记上限；延迟 0 和 30000 都接受，并覆盖区间内外和负零。拒绝 `NaN`、`Infinity` 与溢出的 JSON 数值。 |
| 登记和快照稳定性 | 拒绝未知、交叉错配、重复及退役组合；网络必须在当前组合允许集内，可选型号按规范名精确匹配。换标签后新快照使用新名；退役不准新收，旧裁剪值仍按原标签完整序列化。此处验证快照自持，不是数据库复用或公开读。 |

**待裁定与不适用。** 活动合同明确独立于榜单窗口，所以本轮故意验证旧于榜单窗口但仍合法的时间可准入；“过期”按可证的可信时刻上界与登记退役检查，不另外发明报告年龄下限、定时登记有效期或动作回执有效期。若后续需要其中任何过期语义，先裁定规则。V1 数字按双精度数值校验（上游 TypeScript `number`），没有把十进制词法、指数写法、舍入方式或字段顺序定义为摘要规范。规范摘要的域、序列化、可选项及数值等价规则留给 B4 事务合同裁定；没有复用旧云摘要，没有产出摘要或内存回执。

## 复跑与原日志

从 Hub 根目录运行，不需启动库、服务、HTTP、DevTools 或访问外网。Cargo 使用离线缓存和冻结锁文件。

| 命令 | 最终退出码 | 原日志及退出码文件前缀 |
| --- | ---: | --- |
| `cargo test --offline --locked --test precision_speed_community_attachment_admission` | 0 | `test`：8 通过、0 失败、0 跳过；保留本机 arm64 turbojpeg 重复调试映射警告。 |
| `cargo fmt --all -- --check` | 0 | `fmt` |
| `rustfmt --edition 2024 --check src/miniapps/precision_speed/community/posts/attachment.rs tests/precision_speed_community_attachment_admission.rs` | 0 | `rustfmt`：同时显式覆盖未注册的域文件。 |
| `cargo clippy --offline --locked --test precision_speed_community_attachment_admission -- -D warnings` | 0 | `clippy` |
| `git diff --check`、`git diff --cached --exit-code` | 0、0 | `diff`、`index` |

初轮定向测试编译退出 **101**（`test-initial.log/.exit`）：测试重复引用了非 `Copy` 的错误枚举（E0382），且闭包未显式标注切片借期，暂时的登记切片不能在各次调用独立借用（E0716）。修复后首轮通过证据为 `test-first-pass.log/.exit`，最终覆盖交叉组合和负零后重跑。原日志在 `target/b4-attachment-admission/`，另有独立备份。

## 恢复与边界

专属文件共三条：本报告、`src/miniapps/precision_speed/community/posts/attachment.rs` 和 `tests/precision_speed_community_attachment_admission.rs`。测试以固定相对路径挂载域文件；不改正式注册、工作流、投影、DTO、OpenAPI、Bruno、迁移、平台、测速/排行或前端；没有暂存、提交、推送或读取本机 secrets。

证据目录：`~/.local/state/b4-attachment-admission.JRLwzLZE/`。`candidate/` 保存上述三条原件，`candidate.sha256` 覆盖三路径，`SHA256SUMS` 同时覆盖候选、日志和检查证据。先在证据目录运行 `shasum -a 256 -c SHA256SUMS`；只在另一干净的固定 Hub 基线工位，从目标仓库根目录运行以下命令，然后按上表复跑。

```sh
e="$HOME/.local/state/b4-attachment-admission.JRLwzLZE"
test "$(git rev-parse HEAD)" = f024ee442cf089d88711bac5c6085c762e6838b8 &&
  test -z "$(git status --porcelain)" &&
  cp -R "$e/candidate/." . &&
  shasum -a 256 -c "$e/candidate.sha256"
```

**后续签收。** 等已签 B3 合成基线，才验 `(app,roundId)` 首写归属、同主体同摘要复用、冲突与异主整笔拒绝、持久并发、帖子版本与文字/话题审核、待审图帖不公开、末图通过释放同版快照、回执故障整笔回滚，以及真实 HTTP/OpenAPI/Bruno。页面、真机、实际登记不在本轮验收。生产登记仍无已核对的活跃组合；两端同版节点及口径、协议与测量档、使用权限和真机证据都需另签，缺失阻断正式接收，不阻断本次合成前置。

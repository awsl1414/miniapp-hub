# PS.SCORE.Review 恢复差异窄复核

**结论：原两项阻断关闭，修后的受控成绩组合可签收。** 本次差异未发现新的签收阻断。复核属于原 `PS.SCORE.Review`（`task_499a39f52c4f`），本次任务为 `task_f3132985c5c5`。协调者按原阶段收尾规则完成双仓文档对账。本结论适用于下列冻结组合的合成装配、宿主替身与隔离回环。

## 固定差异

| 输入 | `dev` 基线 | 组合 SHA-256 |
| --- | --- | --- |
| Hub `ps-b4-publication-persistence` | `f024ee442cf089d88711bac5c6085c762e6838b8` | `f75fa0f49032f18a1de8a10ba179b9b7cc12384e501ea8037633ef992e290a9d` |
| 前端修前 | `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` | `4af0317fccde1b70e09241a98b0736fcb76d6993c2b4dda80c5af4294dfdccff` |
| 前端修后 `ps-c1-private-results` | `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` | `1ee87abf6b75271ad4e5cc8986dfac6257fef92d3aa9ab491a18db6a448f203d` |

按跟踪补丁拼接有序未跟踪散列原行复算，Hub 与修后前端源、修前及修后的留存清单均匹配。验收工位 `ps-c1-b3-loopback` 的修前 `target/c1-recovery-baseline/frozen-frontend` 对照原 `target/c1-history/frozen-frontend` 核实 522 个跟踪文件和 37 个未跟踪交付文件。修后 `target/c1-recovery/frozen-frontend` 对照修后源核实 522 个跟踪文件和 38 个未跟踪交付文件。两个复验副本中的新增回环夹具逐字相同。前端修复差异共 10 文件，运行代码集中于历史详情、宿主接线、本人管理和排行的本人操作视图，其余为定向用例与配对文档。Hub、B6、私传、榜单读和比较逻辑没有运行差异。

## 原阻断复核

### 1. 历史详情重建后可恢复本机删除

- 历史恢复状态由同一测速运行态持有，按 `History` 实例放在 `WeakMap`。详情仍可卸载和重建。缓存以本机 ID 定位，每次核对完整规范本机快照、确证关联的 Hub／应用／主体／公开 ID、原 B6 会话对象和已知公开截止。离线确认前再次读取本机条目及确证关联，落盘成功后消费恢复状态。首次记录恢复状态要求原会话中的同版撤回收到空体 `204`。查证失败、过期、换号或失配不会沿用该状态。见前端 `src/platform/wechat/speed-test-home-runtime.ts:94–117`、`src/features/history/detail.ts:32–60,99–158,212–275,310–350`、`src/features/history/index.ts:63–110,185–210`。
- 真回环断言原 Bearer 的两次 `GET 200` 和当版 `DELETE 204`、落盘失败无成功通知，且私有成绩仍可读。故障解除后用同一运行态创建新详情，断言只写原本机项，Hub 传输尝试为零，另一个同 ID 替换项不获确认。宿主测试另覆盖本机已知会话失效、换号、会话和公开截止等号、完整快照的 `methodId` 差异及关联失配。见验收工位 `tests/c1_recovery_loopback.mjs:159–220`，前端 `tests/history/detail.test.ts:144–207,247–268`。

### 2. 本人管理可区分资格拒绝，并按已核实新版重新确认

- **明确拒绝。** 确认发布收到 `422` 后销毁旧确认，显示发布未成功，无读回猜测或重发。仍可单独确认删除有效私有成绩。真回环断言停用独立发布资格后的实际 `422`、公开槽／投影／水位不变、旧确认无效，随后仅一次明确的私有 `DELETE 204`，读回 `404` 与库计数吻合。见前端 `src/features/private-results/owner-management.ts:83–90,216–228,272–296,327–329`、`OwnerManagement.vue:17–18,125–135`，验收工位 `tests/c1_recovery_loopback.mjs:223–265`。
- **未知撤回。** 只以原会话在同一 Hub 对原公开 ID 读回。查实仍公开的更高版次后呈现当前版本、解开未知状态，尚未生成确认。本人页及榜单本人入口都需再次由用户明确确认，下一次写才采用新 `If-Match`。同版仍公开及 `404` 保留未知或不可见。受控回环的真实撤回已提交，另一同主体会话发布同 ID 新版，随后原回执丢失。测试核对原会话只读，换号废弃旧确认、另一主体只得 `404`，回原主体读同一 ID 并再次明确确认后，才发送一次新版撤回。定向替身另核对原会话查证自身遭 `404` 不冒认退出，读同版保持未知。见前端 `src/features/private-results/owner-api.ts:19–36,48–58`、`src/features/private-results/owner-management.ts:75–80,230–296,342–345`、`src/pages/ranking/index.vue:133–151,213–223`、`tests/private-results/owner-management.test.ts:235–297`，验收工位 `tests/c1_recovery_loopback.mjs:268–340`。

## 证据与仍待验范围

- 核对独立回环 `task_f4f45bab2104` 的 `docs/miniapps/precision-speed/c1-recovery-loopback-verification.md:5–38`、`target/c1-recovery/baseline.log:1–74`、`verification.log:1–21`。修前服务已就绪，三个场景均在预期的业务断言处失败。修后 3／3、零失败和跳过，终止与清理记录齐备。前端 `docs/product/c1-recovery-verification.md:5–13` 另记 53／53 项定向宿主回归及类型、定向 ESLint、双仓严格 OpenSpec 通过，本轮抽查断言，沿用原回执。没有重跑旧矩阵或拓展原审查范围。
- 历史恢复验证覆盖同一运行态中，在详情已收到 `204` 且首轮本机落盘失败后重建控制器。冷启动、页面在收到回执前卸载，以及离线期间客户端尚未获知的服务端撤销未验。真实关联来源仍须明确区分无关联和暂无法核实，签收其生命周期。实际微信页面、目标基础库、真机、真实资格和留存恢复、C3／C4、发布与生产启用仍各自待验。本轮保留原报告的非阻断项。
- 本次只读冻结候选、已有日志和主树报告，仅新增本页。未进行外联、真机验收、启用、代码修改、提交或推送。

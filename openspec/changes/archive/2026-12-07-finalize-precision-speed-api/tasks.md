# Tasks

本变更只交付设计与规格，不实现接口、不改 `src/`、`config/`、`tests/`。
实现差距不在本变更范围内，单独登记在 [`gaps.md`](gaps.md)，由后续实现变更逐批承接。

## 1. 唯一契约

- [x] 1.1 新建 `contract.md`，覆盖 37 个已注册操作、1 个已设计的游客凭证操作和 `scoreReport` 字段。
- [x] 1.2 写出共享 DTO：`Summary`、`SummaryView`、`CursorPage<T>`、`Receipt`、`Issue`、`PublicItem`、`PrivateResult`。
- [x] 1.3 写出认证方案与挑战矩阵（A/G/AG/图票/匿名）。
- [x] 1.4 写出错误码闭集、`details.kind` 闭集与 `details.issues[]` 形态。
- [x] 1.5 写出分页、幂等、时间与单位约定。
- [x] 1.6 写出数值常量与配置键、环境变量的对应关系。

## 2. 统一规范审计

- [x] 2.1 审计命名、分页、错误、幂等、时间、认证、响应信封、字段单位八项。
- [x] 2.2 每项给出「现状 → 统一为 → 理由 → 影响面」，记入 `design.md`。
- [x] 2.3 把需要用户确认的客户端可见取舍单列（U1–U6）。

## 3. 实现差距

- [x] 3.1 对照契约与当前代码列出全部差距，记入 `gaps.md`。
- [x] 3.2 按 A–G 七批分组，每条给出文件位置与阻塞规则。
- [x] 3.3 给出每批的验收用例与最终验证命令。

## 4. 前端盲接自检

- [x] 4.1 五个场景逐一给出「仅凭契约能否完成」及依据。
- [x] 4.2 对需要读源码才能确定的行为补进契约。

## 5. 面向实现的参考

- [x] 5.1 新建 `docs/miniapps/precision-speed/api-contract.md`，只引用契约、不重定义。
- [x] 5.2 给出端点索引、配置对应、审计摘要、差距批次、盲接结论、待裁决项、平台问题。
- [x] 5.3 在 `docs/miniapps/precision-speed/README.md` 加索引链接。

## 6. 规格与校验

- [x] 6.1 `specs/precision-speed-api/spec.md` 写出客户端可观察的 MUST 与验收场景。
- [x] 6.2 `openspec validate finalize-precision-speed-api` 通过。
- [x] 6.3 新增/修改文档的相对链接全部可解析。

## 验收

- [x] V.1 只改设计与规格，`git status` 不包含 `src/`、`config/`、`tests/` 的改动。
- [x] V.2 契约与 `gaps.md` 的每条差距一一对应，没有「建议考虑」式结论。
- [x] V.3 用户已裁定的规则（全量上报、`intent`、提交窗、30 天保留、新数值、前端只读预算、Web 预览配置）原样体现在契约中。

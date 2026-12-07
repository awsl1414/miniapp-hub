# Spec Delta

## ADDED Requirements

### Requirement: 榜单按下行速率排名

匿名榜单 MUST 按 `downloadBps DESC, completedAtMs DESC, publishedAtMs DESC, publicationId DESC` 依次排序，速率越大越靠前。`downloadBps` 是唯一的主排序键。`uploadBps` MUST 只作为展示字段返回，MUST NOT 参与排序，也 MUST NOT 按权重与下行组合或归一化。排序 MUST 由 Hub 在服务端完成，客户端只做一致性校验，不重排服务端返回的页。本人列表 `GET /me/results` 的排序语义不受影响。

#### Scenario: 下行高的排在前面

- **WHEN** 两条公开样本的完成时间顺序与下行速率顺序相反
- **THEN** 下行速率高的那条在榜单中先出现

#### Scenario: 上行高不改变名次

- **WHEN** 一条样本上行速率高于另一条，但下行速率更低
- **THEN** 它排在后面，名次只由下行速率决定

#### Scenario: 下行相同才比较时间

- **WHEN** 两条公开样本的下行速率相同
- **THEN** 完成时间更晚的排在前面；完成时间也相同时比较发布时间，最后以下载速率之外的稳定 ID 兜底

### Requirement: 榜单游标承载完整排序键且不兼容旧形状

榜单游标 MUST 承载上一页最后一行的完整排序键：下行速率、完成时间、发布时间与公开 ID。游标解码 MUST 拒绝缺少任一位的旧形状令牌，并映射为 `422 invalid_input` + `details.kind="cursor_invalid"`，让客户端重拉第一页。实现 MUST NOT 为缺失的键位补默认值或提供旧游标迁移路径。

#### Scenario: 旧口径游标被拒绝

- **WHEN** 客户端用改造前签发的游标（只有完成时间、发布时间与公开 ID）请求榜单
- **THEN** 返回 `422 invalid_input`，`details.kind` 为 `cursor_invalid`，不返回任何条目

#### Scenario: 新游标按键集续翻

- **WHEN** 客户端用上一页返回的游标继续翻页
- **THEN** 下一页从该游标键严格之后继续，不重复也不漏行，包括跨下行速率边界时

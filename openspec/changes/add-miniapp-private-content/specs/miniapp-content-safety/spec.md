# Spec Delta

## ADDED Requirements

### Requirement: 媒体尝试与回执

平台 SHALL 只送受限净化 JPEG/PNG，以同应用、attempt、版本摘要和 trace 匹配；社区仍可上传 20,000,000 字节的静态 WebP/JPEG/PNG，不把原件送审。

#### Scenario: 提前、重复、冲突及迟到

- **WHEN** 回执先到、重复、冲突、跨应用、过期或未知，或微信受理响应丢失
- **THEN** 回执持久后 ACK，同义重复只推进一次，提前可匹配；冲突/晚到/未知不提升且未知不自动重送。

#### Scenario: 独立业务事务

- **WHEN** 同版本末图明确通过或与撤回/删除并发
- **THEN** 回调不发布；业务事务复核当版与判定后才提升。已经公开后的冲突审计告警，不在回调撤回。

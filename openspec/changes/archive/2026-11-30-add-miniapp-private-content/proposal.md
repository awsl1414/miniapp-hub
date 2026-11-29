# Proposal

## Why

业务域需要将当版已经净化的私有图像送微信异步审核，同时防止上游重试、回执乱序或业务撤回使旧判定被误用。平台负责安全取图和持久收件，结果由业务域复验后才可用于发布。

## What Changes

- M1 实现审核尝试、短时审核读取、持久收件与关联，不在回调中发布。
- 复用已交付的 [F1 私有文件](../../../specs/miniapp-private-files/spec.md) 与 [T1 文本审核](../../../specs/miniapp-content-safety/spec.md)，不增加并行存储或第二个微信回调。

## Capabilities

### Modified Capabilities

- `miniapp-content-safety`：新增媒体审核尝试及收件，保留同步文本端口。

## Impact

P2 与社区 B3 分别接线；M1 依赖 R1/R2/R3/R5/R6，实际启用另等 R8。

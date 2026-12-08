# Proposal

## Why

手机应测量设备到同一获准境内测站的网络表现；固定 CSV、HTTP 存活和旧三元组不能证明现代节点支持微信双向测速。

## What Changes

- 独立作业只维护获准的 speedtest.cn 网页目录、目标 AppID 实配、双向健康和预算；读侧只发同应用合格的有界快照。
- **BREAKING**：唯一 v1 产品路径替换旧候选接口，外层版本独立于节点协议。客户端直连同站 WSS；删除旧 HTTP 吞吐与固定清单、补导、回退、手工逐站门，缺证据显示暂不可用。
- 归属仅在隐私设置允许后用可信出口在境内离线推断；按微信实际网络 API 对账，连续确认缺失才独立告警。成绩用途与私存另见 add-precision-speed-result-reporting。

## Capabilities

### New Capabilities

无。本变更在已有测速与通知能力上调整。

### Modified Capabilities

- precision-speed-testing：替换基线主规格已有的 CSV、存活健康与候选投影要求。
- server-notifications：增加独立的微信网络域名持续缺失事件，保留其它事件的原语义。

## Impact

影响节点作业、发布、候选 API/DTO、信任入口及客户端测速。外层可用合成事实先做；真实协议、许可、微信生效及真机均另验。无联调门、无接受旧传输的兼容窗。

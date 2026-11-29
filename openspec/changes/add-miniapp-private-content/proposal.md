# Proposal

## Why

资料与社区都需要受限文件和内容审核，二者不应分别处理原对象、微信协议或异步回执。

## What Changes

- 交付私有有界传输、不可变净化派生、受限读取及回收。
- 交付文本 V2 和图片 V2 的窄端口；域负责业务引用、可见性及发布事务。
- 无外部存储也能用本机私有盘与回环替身验收；不建立任意文件公开 API 或第二套回调。

## Capabilities

### New Capabilities

- `miniapp-private-files`: 有界上传、净化、按授权读取和回收。
- `miniapp-content-safety`: 文本判定和图片尝试、收件及结果。

### Modified Capabilities

无。

## Impact

依赖微信底座；平台存储、审核、迁移及回调消费者。社区 B3 与资料在独立提交接入。

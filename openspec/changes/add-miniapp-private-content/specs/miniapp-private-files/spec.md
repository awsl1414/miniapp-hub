# Spec Delta

## Purpose

平台 SHALL 提供 POST /api/v1/apps/{app}/private-file-uploads/{upload}、单 uploadGrant 和单 file 的有界 multipart 流；仅该路由加限，不改全站配置，无外部存储时也可本地验收。 本能力按以下场景验收隔离与失败语义。

## ADDED Requirements

### Requirement: 用途绑定的私有上传

平台 SHALL 提供 POST /api/v1/apps/{app}/private-file-uploads/{upload}、单 uploadGrant 和单 file 的有界 multipart 流；仅该路由加限，不改全站配置，无外部存储时也可本地验收。

#### Scenario: 超限及并发封存

- **WHEN** 上传正常表单、伪造身份、过期、体积超限并并发改写
- **THEN** 204 只表示暂存；跨应用和无效/过期 404、超限 413、坏格式 422、代次已封存 409、暂态 503；不覆盖已封存版本。

### Requirement: 净化、复验和清理

平台 SHALL 限制实际字节、格式、像素与解码，移除元数据；对新读取由域复验可见范围、应用及主体，只读净化后私有 JPEG/PNG，不发通用下载令牌、原文件或对象路径。

#### Scenario: 清除和下载失败

- **WHEN** 引用失效、对象属于他人、临时故障或回收失败
- **THEN** 新读 404、暂态 503，合法读 private, no-store 和 nosniff，不重定向，Range 416。回收重试不恢复读。

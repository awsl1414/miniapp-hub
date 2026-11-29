# miniapp-private-files Specification

## Purpose

为域业务提供按应用和用途隔离的图像暂存、净化、不可变封存、授权读取及受控回收，不对客户端公开对象存储。

## Requirements

### Requirement: 用途绑定的有界上传

平台 SHALL 提供 POST /api/v1/apps/{app}/private-file-uploads/{upload}，仅接受先 uploadGrant 后 file 各一的有界 multipart 表单。内部签发绑定应用、主体、会话、用途、槽位、字节上限及五分钟期限；上传不另需 Bearer，提交复验槽位与会话。默认关闭；仅此方法和路径使用 60 秒上传预算及独立限体。

#### Scenario: 只写暂存及失败

- **WHEN** 正常上传，或凭据无效、过期、跨应用，或超限、坏格式、已封存、发生暂态故障
- **THEN** 204 只表示暂存；无效凭据 404，超限 413，坏格式 422，已封存 409，暂态故障 503。不覆盖封存版本。

### Requirement: 私有派生与回收

完成端口 SHALL 限制实际字节、格式、像素及解码预算，净化静态图并封存不可变代次。受控读端口 SHALL 要求调用方复验域权限和精确代次，只输出净化 JPEG/PNG，不发通用下载令牌、原图或存储路径。

#### Scenario: 当前权限及失败关门

- **WHEN** 访问权限或目标失效、依赖暂不可用，或合格的读请求携带 Range
- **THEN** 拒绝或失效 404，暂态 503，合格的 Range 请求 416；正常读带 private, no-store 和 nosniff，不重定向。

#### Scenario: 已登记释放与清理

- **WHEN** 对象已登记释放或符合现有到期回收条件，由 miniapp_private_file_reap 领取一批
- **THEN** 已释放版本不可再读；删除未确认时保留重试或复查，不以删除数据库记录代替物理删除。任务不自动调度，不保证扫描未登记到期的已封存孤儿，也不保证 PostgreSQL 与文件系统原子恢复。

# miniapp-private-files Specification

## Purpose

为域业务提供按应用和用途隔离的图像暂存、净化、不可变封存、授权读取及受控回收，不对客户端公开对象存储。

## Requirements

### Requirement: 预留—上传—读取三步

平台 SHALL 提供三步私有文件接口：`POST /api/v1/apps/{app}/platform/files` 预留、`PUT /api/v1/apps/{app}/platform/files/{uploadId}` 上传、`GET /api/v1/apps/{app}/platform/files/{uploadId}` 读取。`uploadId` SHALL 是密码学随机的槽标识，作为对象标识出现在后两步路径中。

三步当前都要求 `sessionBearer`：存储层的槽位绑定到应用、身份与建立预留的会话，`user_id`/`session_id` 非空且外键到身份表，因此匿名槽位尚不可表达。同一 `uploadId` 只对建立它的应用与会话有效。

#### Scenario: 三步主链路

- **WHEN** 同一会话依次预留、上传、读取
- **THEN** 预留返回 `201` 与 `uploadId`/`uploadUrl`/`expiresAtMs`；上传返回 `204`；读取返回净化后的 JPEG 或 PNG 字节。上传超过预留上限 `413`，图片格式无效 `422`，槽位不存在、已封存或过期 `409`/`404`，暂态故障 `503`。

#### Scenario: 跨应用与跨会话读取

- **WHEN** 另一应用，或同一应用的另一会话请求同一 `uploadId`
- **THEN** 返回 `404`，不区分「不存在」「不属于本应用」与「不属于本人」，不泄露槽位是否存在。

#### Scenario: 无会话访问

- **WHEN** 三步中任一步不带 `Authorization: Bearer`
- **THEN** 返回 `401` 并带 `WWW-Authenticate: Bearer`，不返回 `404`；路径存在与否不作为越权探测手段。

### Requirement: 上传即净化封存

平台 SHALL 在上传步骤完成净化与不可变封存，读取端口只输出净化后的 JPEG/PNG，不返回原图、存储路径或对象键。读取端口 SHALL 带 `private, no-store` 与 `nosniff`，不发通用下载令牌，不支持重定向。

#### Scenario: 只读净化字节

- **WHEN** 上传任意受支持图片后读取
- **THEN** 返回的字节是重新编码的净化图，响应头 `Content-Type` 为 `image/jpeg` 或 `image/png`，`Cache-Control` 为 `private, no-store`。

#### Scenario: 不合格输入

- **WHEN** 上传空正文、超限正文或非图片字节
- **THEN** 分别返回 `422`、`413`、`422`，不登记新的封存代次。

### Requirement: 不可猜测标识不等于匿名授权

`uploadId` 不可枚举只降低猜中概率，不构成授权。三步 SHALL 同时要求「会话 + 应用归属 + 槽位归属」三者成立；跨应用或跨会话一律 `404`。

#### Scenario: 拿到他人 uploadId

- **WHEN** 攻击者持有他人的 `uploadId` 但没有该应用的有效会话
- **THEN** 无法读取或写入，返回 `401` 或 `404`，不返回字节。

### Requirement: 封存未绑定的保留期

没有业务引用绑定的封存代次 SHALL 按既有规则最多保留 60 分钟，到期由回收任务异步回收。因此本三步当前是临时存取通道：超过保留期的 `uploadId` 读取返回 `404`。

#### Scenario: 过期读取

- **WHEN** 封存后超过未绑定保留期再读取
- **THEN** 返回 `404`，不返回字节，也不复活代次。

### Requirement: 用途绑定的通用字节上传入口

私有文件的字节上传 SHALL 由 `PUT /api/v1/apps/{app}/platform/files/{uploadId}` 承担：先 `uploadGrant` 后 `file` 各一的有界 multipart 表单，另需同应用会话 Bearer。旧的 `POST /api/v1/apps/{app}/private-file-uploads/{upload}` 已退役，SHALL 返回 `404`，不重定向、不保留别名；同一份表单语义只在这个资源成员上表达，用途与大小上限都取自预留槽本身。

#### Scenario: 只写暂存及失败

- **WHEN** 正常上传，或凭据无效、过期、跨应用，或超限、坏格式、已封存、发生暂态故障
- **THEN** 204 只表示字节已暂存并封存；无效凭据 404，超限 413，坏格式 422，已封存 409，暂态故障 503。不覆盖封存版本。

#### Scenario: 上传提交应答未收到

- **WHEN** 槽位和会话仍有效，暂存已经确认且没有新一轮写入，使用相同字节重试
- **THEN** 校验既有暂存后返回 204，不重复写入；原对象缺失或校验失败时关闭读取并返回暂态错误。

### Requirement: 私有派生与回收

完成端口 SHALL 限制实际字节、格式、像素及解码预算，净化静态图并封存不可变代次。受控读端口 SHALL 要求调用方复验域权限和精确代次，只输出净化 JPEG/PNG，不发通用下载令牌、原图或存储路径。

#### Scenario: 当前权限及失败关门

- **WHEN** 访问权限或目标失效、依赖暂不可用，或合格的读请求携带 Range
- **THEN** 拒绝或失效 404，暂态 503，合格的 Range 请求 416；正常读带 private, no-store 和 nosniff，不重定向。

#### Scenario: 已登记释放与清理

- **WHEN** 精确代次已释放、未绑定到期或有其他持久且明确的到期回收意图
- **THEN** 任务可幂等领取该代次；绑定生效及无法证明归属的旧封存不参与自动回收。删除未确认时保留复查，不以删除数据库记录代替删除，不保证 PostgreSQL 与文件系统原子恢复。

### Requirement: 上传与封存的会话绑定

上传凭据 SHALL 仅允许其绑定会话在有效期内暂存；封存仍需同一会话及独立的领域授权。

#### Scenario: 撤销与提交竞争

- **WHEN** 绑定会话的撤销先于暂存或封存阶段的写入授权提交
- **THEN** 该阶段拒绝且不发布新的暂存或封存代次。先前阶段已登记的对象仍按既有规则回收。

### Requirement: 封存引用与证据分离

封存未绑定 SHALL 最多有 60 分钟的绑定和取证资格；到期后由任务异步回收。领域 SHALL 在同一业务事务中以应用、主体、用途、槽位、精确代次及稳定引用 ID 绑定或释放；生效引用不随上传或证据到期。授权证据和生效引用采用独立读取入口。

#### Scenario: 边界及回滚

- **WHEN** 未绑定封存达到期限，或域事务回滚，或客户端未收到提交应答
- **THEN** 到期含等号后不得绑定或取证；回滚不增加生效引用；未知提交由原范围与引用 ID 读回确认，不覆盖既有代次或猜测删除。

#### Scenario: 读权、释放及锁等待

- **WHEN** 当前访问者、业务引用、用途或精确代次不匹配，或证据授权过期，或引用已释放
- **THEN** 拒绝读取；在必要行锁取得后以 PostgreSQL 当前时间决定持久写入资格。释放之后，同一代次不得复绑。

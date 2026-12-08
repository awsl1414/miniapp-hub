# miniprogram-demo-crud Specification

## Purpose

示例小程序的条目增删改查能力，用于验证多应用绑定的通用 CRUD 路径：列表、创建、读取、更新与删除各自的作用域、幂等与冲突语义，以及未绑定或已停用应用一律不可达的隔离边界。

## Requirements

### Requirement: 示例小程序 `miniprogram-demo` 的条目接口

服务端 SHALL 只为已启用且显式声明 `product: miniprogram-demo` 的应用提供条目接口：

- `GET /api/v1/apps/{app}/miniprogram-demo/items` 列表
- `POST /api/v1/apps/{app}/miniprogram-demo/items` 创建
- `GET /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` 单条
- `PATCH /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` 更新
- `DELETE /api/v1/apps/{app}/miniprogram-demo/items/{itemId}` 删除

所有接口 MUST 要求同一应用的 Bearer 会话。应用门 MUST 先于会话判定：未登记、停用或未声明 `product: miniprogram-demo` 的应用键，无论请求是否带令牌，均返回 `404 not_found`。

#### Scenario: 增删改查闭环

- **WHEN** 已认证客户端依次创建、列表、读取单条、更新、删除
- **THEN** 创建返回 `201` 与服务端生成的条目，列表返回 `200` 且只含本应用条目，读取与更新返回 `200`，删除返回 `204` 且无正文；删除后再读取同一 `itemId` 返回 `404 not_found`

#### Scenario: 未认证或跨应用会话

- **WHEN** 请求不带令牌，或携带另一个应用的会话令牌
- **THEN** 返回 `401 unauthorized`，带 `WWW-Authenticate: Bearer`，不创建、读取、更新或删除任何行

#### Scenario: 应用门不泄露登记细节

- **WHEN** 用未登记的应用键、停用的应用键或声明了其他产品的应用键请求条目接口
- **THEN** 返回 `404 not_found`，不与会话结果或登记状态相关

#### Scenario: 跨应用隔离

- **WHEN** 应用 A 创建条目后，应用 B（同产品）列出、读取、更新或删除该条目
- **THEN** 列表不包含该条目，其余操作返回 `404 not_found`，A 的条目保持不变

#### Scenario: 旧名称不保留别名

- **WHEN** 客户端请求 `/api/v1/apps/{app}/demo-b/items` 或其单条路径，或用 `product: demo-b` 启动
- **THEN** 路径返回 `404 not_found`，不重定向、不回落到 `miniprogram-demo`；启动被拒，错误信息列出合法取值 `precision-speed`、`miniprogram-demo`

### Requirement: 条目身份与写入作用域

条目 MUST 由服务端生成 UUID，字段为 `id`、`title`、`done`。列表 MUST 按 `id` 升序返回本应用的全部条目；写入 MUST 只落在路径解析出的应用上。

#### Scenario: 列表顺序与写入作用域

- **WHEN** 同一应用先后创建多条条目，再以另一个同产品应用令牌执行任何写操作
- **THEN** 列表按 `id` 升序返回本应用全部条目，不以创建先后排序；跨应用的写不落行，返回 `404 not_found`

### Requirement: 条目字段校验与错误形状

`title` MUST 去除首尾空白后为 1 至 80 个字符；`done` MUST 为布尔值，创建时缺省为 `false`。请求体 MUST 拒绝未知字段。`PATCH` MUST NOT 接受空对象，也 MUST NOT 接受两个字段都为 `null` 的请求；只写入给出的字段。

错误响应 MUST 使用平台公共信封 `{code, message, details}`，并 MUST 不缓存（`Cache-Control: no-store`）。字段取值、未知字段、空更新与未声明查询键 MUST 返回 `422 invalid_input`；请求体不是合法 JSON MUST 返回 `400 bad_request`；`Content-Type` 不是 JSON MUST 返回 `415 unsupported_media_type`。

#### Scenario: 标题不合法

- **WHEN** 创建或更新时提交空字符串、纯空白或超过 80 个字符的标题
- **THEN** 返回 `422 invalid_input`，不写入任何行

#### Scenario: 未知字段或空更新

- **WHEN** 请求体包含未知字段，或 `PATCH` 提交空对象
- **THEN** 返回 `422 invalid_input`，原条目保持不变

#### Scenario: 请求体或媒体类型不可接受

- **WHEN** 创建请求的正文不是合法 JSON，或 `Content-Type` 不是 application/json
- **THEN** 分别返回 `400 bad_request` 与 `415 unsupported_media_type`

#### Scenario: 多余查询键

- **WHEN** 列表或单条入口携带未声明的查询键
- **THEN** 返回 `422 invalid_input`，`details.issues` 逐项回显键名

#### Scenario: 路径 id 不是 UUID

- **WHEN** `{itemId}` 不是 UUID 文本，或 UUID 在本应用中不存在
- **THEN** 两者都返回 `404 not_found`，客户端无法区分格式错误与不存在

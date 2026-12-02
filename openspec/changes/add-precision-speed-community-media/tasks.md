# Tasks

## 1. Hub 实现

- [ ] 1.1 注册五条路由与应用根上传共同入口：`POST /me/drafts/{draftId}/image-reservations`、`.../image-reservations/{imageId}/completion`、`.../image-cancellations`、`POST /posts/{postId}/image-grants`、`GET /images/{imageId}/{variant}`；`{app}` 未知、停用、未绑定 `product: precision-speed` 先于凭据返回 `404`。
- [ ] 1.2 预留：`U`+`W`、`images` 0–9、`slots` 严格按输入顺序、`uploaded:false` 才带同应用可信 `uploadUrl` 与 `formFields`；`expiresAtMs` 未封存取上传窗、已封存取未绑定截止；`422 invalid_input` 带零基 `index`，与 `409 conflict|request_expired|upload_expired` 分成不同出口，重放不可复用返回 `details.kind="reservation_not_replayable"`。
- [ ] 1.3 完成：`O`+`W`、正文必须是 `{}`（空正文 `400`、带成员 `422`）、封存与净化、`state:"ready"` 与 `media_invalid`；同一代次重复完成幂等。
- [ ] 1.4 取消：批量 `POST`、返回服务端实际关闭的 `cancelledImageIds`，被占用／错归属／空／重复整单 `409`，只关闭精确未绑定槽，不动已绑定证据。
- [ ] 1.5 取授权：`view` 三级（`public`／`mine`／`report`）、300 秒票、整单 `404` 不部分签发、非维护者申请案件图 `404`、`reportId` 用错分支 `422`。
- [ ] 1.6 取字节：只认单值 Bearer 图票、会话凭据不当票、`private, no-store` 与 `nosniff`、无重定向、`Range` 为 `416`（无权仍 `404`）、过期与不匹配空体 `404`。
- [ ] 1.7 提交与投影：`imageIds` 为有序清单（同草稿／同作者／同会话且 `ready`），零基 `index` 的 `422`，`PostSummary.imageCount`／`coverImageId`、`PostDetail.imageIds`、`AuthorDetail` 待审与失败版投影，下架版仍只五字段。
- [ ] 1.8 待审与收敛：内部状态 `media_pending_v1` 投影为 `pending`，受理事务同笔写版本回执、话题快照与逐图审核尝试；收敛事务在全组通过且未过期时一次写入绑定、公开、逐图发布标记与话题计数，任一失败整笔回滚，不剥图降级。
- [ ] 1.9 迁移：新增待审内部状态与读投影字段，验证旧库存与文本帖不变，脏库存（无出处的新状态、错版、伪指针）在放开新写前报错；提供停写与回退口径。
- [ ] 1.10 交付物：`cargo api-docs` 更新 OpenAPI，补 Bruno 配图套件与隔离 Rust 用例（含锁后过期、回滚、停写与跨草稿负例）。

## 2. 前端接入

- [ ] 2.1 图片来源改为预留→上传→完成三步，删除配图改调批量取消并按返回清单重算可复用项；不再直传 COS 或旧字节路径。
- [ ] 2.2 提交带有序 `imageIds`，索引 0 为首图预览；`422` 按 `index` 定位到具体图并保留其余已就绪项。
- [ ] 2.3 状态投影接 `pending`：草稿与本人页展示待审而不是「已发布」，他人页按不存在处理；失败按 `imageIds` 的 `index` 标图，不自动剥图重发。
- [ ] 2.4 取图改为先申请授权再取字节，请求自带 `Authorization: Bearer <图票>`；`404` 重取一次授权，仍失败才提示加载失败并停止重试。
- [ ] 2.5 与契约对账：字段名、错误码、`imageCount`／`coverImageId`／`imageIds`，删掉 `not_implemented` 相关的旧兜底；本仓无变更项也要记录依据。

## 3. 联调与收尾

- [ ] 3.1 双仓契约对账：OpenAPI、`tests/bruno/`、`docs/wiki/precision-speed.md` 与状态页按受影响的五条路由更新，比较两仓字段与错误码差集。
- [ ] 3.2 最短闭环验证：合成会话与合成图走完预留→完成→带图提交→全组通过公开→取图→删除，并覆盖单图失败、票过期、跨草稿 `422`、非维护者 `report` `404`。
- [ ] 3.3 归档顺序：先归档 `add-precision-speed-community`，再归档本变更，`openspec validate --all --strict` 在两步前后都通过；本变更不得早于父变更归档。
- [ ] 3.4 记录证据：实际命令、断言数、跳过与失败项、未验部分（真实微信审核、停写演练、真机）分别列出，不用测试或源码阅读替代操作步骤。

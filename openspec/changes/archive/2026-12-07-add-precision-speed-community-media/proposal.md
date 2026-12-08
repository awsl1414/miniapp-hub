# Proposal

## Why

[社区配图 API 契约](../../../docs/miniapps/precision-speed/community-media-contract.md) 已合入并裁定实现口径：预留、完成、批量取消三次写，取授权与取字节两次读，`CreatePost.imageIds` 是有序清单，带图帖先进入 `media_pending_v1` 待审态再收敛公开。活动变更 `add-precision-speed-community` 的媒体需求写在契约冻结之前，仍是 90 秒图票、`details.kind="image_reservation_not_replayable"` 和「全部通过前不投影」一句话，既没有批量取消与取图授权的可验收行为，也还让 `imageIds` 停在 `422 not_implemented`。前后端照同一条入口并行接线前，先要有一份归档后仍然自洽的行为契约。

## What Changes

- 新增行为要求：`CreatePost.imageIds` 的有序清单语义、配图待审版与全组收敛公开、配图的列表与详情投影。
- 修正活动变更 `add-precision-speed-community` 已写、尚未归档的三项媒体需求：`审核、作者视图和版本化重提`（引入配图 `pending` 并放开 `imageIds`）、`私有图片上传与审核`（三次写入口、两种期限、错误码粒度）、`短期图像授权与每次读图重验`（300 秒图票、取授权与取字节两步、三种依据）。这三项在 `openspec/specs/precision-speed-community/spec.md` 中尚不存在，只写在那个活动变更的增量里，所以本变更用 `MODIFIED` 指向它们，归档顺序必须是**先父变更、后本变更**（见 design「增量归属与归档顺序」）。
- 把契约新增的可观察结果落成要求与验收场景：`409 upload_expired`、`details.kind="reservation_not_replayable"`、`state:"pending"`、`imageCount`／`coverImageId`／有序 `imageIds`、`422 invalid_input` 的零基 `index`、`416` 与 `404` 的取舍。
- 不替代父变更的文字社区、话题、举报维护、附件与客户端切换范围；本变更只覆盖配图这一片。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `precision-speed-community`：配图预留／完成／取消、取图授权与字节出口、`imageIds` 清单、待审态与收敛公开、配图读投影；同时收窄父变更里三项媒体需求的旧口径。

## Non-Goals

- 不重新论证契约已裁定项：域就绪取封存后的 `unbound_until`、图票 300 秒且不限读取次数、下架版不给作者自助取图。规格按裁定写，不另立方案。
- 不新开 `/community/media/*` 路由根，不改 `private-file-uploads` 表单协议，不引入对象存储签名地址或第二套字节出口，不新增产品开关或别名路径。
- 不改文字、话题、举报维护、测速附件的行为与错误码；不动 F1／M1／B2 的谓词与锁序。
- 不交付生产启用、真实微信审核联调、停写演练、双仓联调或真机验证；这些仍需各自授权窗口。

## Impact

影响社区配图 HTTP 装配与路由注册、待审内部状态与媒体投影字段的迁移、OpenAPI、Bruno 配图套件，以及小程序仓的图片来源、授权与状态投影。沿用 F1 私有文件、M1 微信图片审核、B2 话题端口；新增依赖只有契约已定的两个错误码与一个新状态投影。

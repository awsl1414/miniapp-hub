use std::collections::BTreeMap;

use sea_orm::prelude::Uuid;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    miniapps::precision_speed::community::{
        policy::{Error, Field, Issue, MAX_SAFE_INTEGER, Result},
        workflow::{
            grants::{self, GrantRequest, Issued, Variant, View},
            reservation::{ImageSpec, Original, Reservations as Reserved, SlotState},
        },
    },
    platform::storage::UploadForm,
};

/// 预留请求的一项。字段形状先按宽松类型解析，逐项校验与序号回显交给
/// [`reservation::validated`](crate::miniapps::precision_speed::community::media::reservation::validated)，
/// 避免坏取值退化成整单 `field:"input"`。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ReserveImageInput {
    /// 1–128 字节、非空白、不含 NUL，同批内唯一；仅用于把槽对回本地图。
    #[schema(min_length = 1, max_length = 128)]
    local_image_id: String,
    /// 1–20000000；声明值同时是该槽的写入上限。
    #[schema(minimum = 1, maximum = 20000000i64)]
    size_bytes: i64,
    /// `image/jpeg`｜`image/png`｜`image/webp`。
    mime: String,
    /// 可选；必须指向同草稿、同会话、同前置版、未占用且已关闭或已过期的旧槽。
    #[schema(value_type = Option<String>)]
    replaces_image_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(example = json!({"images":[{"localImageId":"a","sizeBytes":2359296,"mime":"image/jpeg"}],"expectedRevision":3}))]
pub(crate) struct ReserveImages {
    /// 0–9 项；空数组合法，表示本次不签发任何槽。
    #[serde(default)]
    #[schema(max_items = 9)]
    images: Vec<ReserveImageInput>,
    /// 可选；新草稿必须省略，已提交草稿的修订预留必须等于当前 `revision`。
    #[schema(minimum = 1, maximum = 9007199254740991i64)]
    expected_revision: Option<i64>,
}

impl ReserveImages {
    /// 路径上的草稿与（可选）前置修订。
    pub(crate) fn expected_revision(&self) -> Result<Option<i64>> {
        match self.expected_revision {
            None => Ok(None),
            Some(revision) if (1..=MAX_SAFE_INTEGER).contains(&revision) => Ok(Some(revision)),
            Some(_) => Err(Issue::invalid(Field::ExpectedRevision)),
        }
    }

    pub(crate) fn specs(&self) -> Vec<ImageSpec<'_>> {
        self.images
            .iter()
            .map(|image| ImageSpec {
                local: &image.local_image_id,
                bytes: image.size_bytes,
                mime: &image.mime,
                replaces: image.replaces_image_id,
            })
            .collect()
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompleteImage {}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct CancelImages {
    /// 1–9 个互不相同的槽标识；顺序无关，服务端按标识排序加锁。
    #[schema(value_type = Vec<String>, min_items = 1, max_items = 9)]
    pub(crate) image_ids: Vec<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReservedSlot {
    pub(crate) local_image_id: String,
    pub(crate) image_id: String,
    /// 该槽**当前可用期限**：未封存时是上传窗，已封存时是未绑定截止；永不被重放延长。
    pub(crate) expires_at_ms: i64,
    /// `false` 才带同应用可信上传地址与表单字段；`true` 表示原批次已封存可直接绑定。
    pub(crate) uploaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) upload_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) form_fields: Option<BTreeMap<String, String>>,
}

impl ReservedSlot {
    pub(crate) fn form(local_image_id: String, form: UploadForm) -> Self {
        let expires_at_ms = form.expires_at_ms;
        Self {
            local_image_id,
            image_id: form.slot.id.to_string(),
            expires_at_ms,
            uploaded: false,
            upload_url: Some(form.upload_url),
            form_fields: Some(BTreeMap::from([(
                "uploadGrant".to_owned(),
                form.upload_grant,
            )])),
        }
    }

    fn sealed(original: Original) -> Self {
        let expires_at_ms = match original.state {
            SlotState::Ready(deadline) => deadline,
            _ => 0,
        };
        Self {
            local_image_id: original.local,
            image_id: original.id.to_string(),
            expires_at_ms,
            uploaded: true,
            upload_url: None,
            form_fields: None,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(crate) struct ReservationSlots {
    pub(crate) slots: Vec<ReservedSlot>,
}

impl ReservationSlots {
    /// 首次签发回表单；同键重放只回放仍是可复用就绪代次的槽，其余两类按契约落到冲突出口。
    pub(crate) fn project(reserved: Reserved) -> Result<Self> {
        Ok(Self {
            slots: match reserved {
                Reserved::First(forms) => forms
                    .into_iter()
                    .map(|(local, form)| ReservedSlot::form(local, form))
                    .collect(),
                Reserved::Ready(originals) => {
                    originals.into_iter().map(ReservedSlot::sealed).collect()
                }
                Reserved::Expired(_) => return Err(Error::UploadExpired),
                Reserved::NotReplayable(_) => return Err(Error::NotReplayable),
                Reserved::Absent => return Err(Error::Conflict),
            },
        })
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageCompletion {
    pub(crate) image_id: String,
    /// 恒为 `"ready"`：只表示精确代次已封存且未绑定，不是待审、通过或已绑定。
    pub(crate) state: String,
    /// 收窄后的域就绪截止（F1 精确未绑定截止）。
    pub(crate) expires_at_ms: i64,
}

impl ImageCompletion {
    pub(crate) fn ready(image_id: Uuid, expires_at_ms: i64) -> Self {
        Self {
            image_id: image_id.to_string(),
            state: "ready".to_owned(),
            expires_at_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageCancellation {
    /// 服务端实际关闭的集合，客户端据此重算还能复用哪些图。
    pub(crate) cancelled_image_ids: Vec<String>,
}

impl ImageCancellation {
    pub(crate) fn closed(ids: Vec<Uuid>) -> Self {
        Self {
            cancelled_image_ids: ids.into_iter().map(|id| id.to_string()).collect(),
        }
    }
}

/// 取授权请求。`view`/`variant` 先按宽松类型解析再逐项校验字段，
/// 坏取值不会退化成整单 `field:"input"`（与预留的 `mime` 同一处理）。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schema(example = json!({"imageIds":["0b1c…"],"variant":"thumb","view":"public"}))]
pub(crate) struct GrantImageReads {
    /// 1–9 个互不相同、必须全部属于该帖当版有序媒体的槽标识。
    #[schema(value_type = Vec<String>, min_items = 1, max_items = 9)]
    image_ids: Vec<Uuid>,
    /// `thumb`｜`full`
    variant: String,
    /// `public`｜`mine`｜`report`
    view: String,
    /// 仅 `view:"report"` 必填；其它分支带此项 `422`。
    #[schema(value_type = Option<String>)]
    report_id: Option<Uuid>,
}

impl GrantImageReads {
    pub(crate) fn validated(&self) -> Result<GrantRequest> {
        let view = View::parse(&self.view).ok_or_else(|| Issue::invalid(Field::View))?;
        let variant =
            Variant::parse(&self.variant).ok_or_else(|| Issue::invalid(Field::Variant))?;
        // 案件键只对案件票据有意义：缺键不能降级成公开读，多带也不能当公开票用。
        let report = match (view, self.report_id) {
            (View::Report, Some(id)) if !id.is_nil() => Some(id),
            (View::Report, _) | (_, Some(_)) => return Err(Issue::invalid(Field::ReportId)),
            (_, None) => None,
        };
        Ok(GrantRequest {
            images: grants::images(&self.image_ids)?,
            variant,
            view,
            report,
        })
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GrantedImage {
    pub(crate) image_id: String,
    /// 同应用可信地址，不含主机名、不采信 `Host`；客户端取字节时自带 `Authorization: Bearer <图票>`。
    pub(crate) url: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageGrant {
    /// 一次性不透明能力位；服务端只存摘要与截止，过期后不再授权。
    pub(crate) token: String,
    pub(crate) expires_at_ms: i64,
    /// 只含本次真正可读的项，顺序与请求一致。
    pub(crate) images: Vec<GrantedImage>,
}

impl ImageGrant {
    /// `base` 是已按应用键替换好的社区路由根：地址只能由服务端拼装。
    pub(crate) fn issued(base: &str, issued: Issued) -> Self {
        let Issued {
            token,
            expires_at_ms,
            images,
            variant,
        } = issued;
        Self {
            token,
            expires_at_ms,
            images: images
                .into_iter()
                .map(|image| GrantedImage {
                    image_id: image.to_string(),
                    url: format!("{base}/images/{image}/{}", variant.as_str()),
                })
                .collect(),
        }
    }
}

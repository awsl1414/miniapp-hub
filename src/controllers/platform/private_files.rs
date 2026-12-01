use axum::{
    extract::{Path, Request, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use loco_rs::{app::AppContext, controller::Routes, prelude::post};
use sea_orm::prelude::Uuid;

use crate::platform::{auth::Sessions, storage::PrivateFiles};

mod form;

pub const UPLOAD_PATH: &str = "/api/v1/apps/{app}/private-file-uploads/{upload}";

pub fn routes() -> Routes {
    Routes::new().add(UPLOAD_PATH, post(upload))
}

#[utoipa::path(post, operation_id = "uploadPrivateFile", path = "/api/v1/apps/{app}/private-file-uploads/{upload}", tag = "platform",
    params(("app" = String, Path, description = "已登记的小程序"), ("upload" = String, Path, format = "uuid", description = "写入槽位")),
    request_body(content = crate::dtos::private_files::UploadMultipart, content_type = "multipart/form-data", description = "先传 uploadGrant，再传唯一的 file；不使用 Bearer。"),
    responses((status=204, description="仅表示暂存完成"), (status=404, description="槽位或写入授权无效"),
    (status=409, description="封存冲突"), (status=413, description="上传超限"),
    (status=422, description="表单或图片无效"), (status=503, description="暂不可用或结果不明"))
)]
pub async fn upload(
    State(ctx): State<AppContext>,
    path: Result<Path<(String, Uuid)>, axum::extract::rejection::PathRejection>,
    req: Request,
) -> impl IntoResponse {
    let result = async {
        let Path((key, id)) = path.map_err(|_| StatusCode::NOT_FOUND)?;
        let files = PrivateFiles::get(&ctx).ok_or(StatusCode::NOT_FOUND)?;
        let sessions = Sessions::get(&ctx).ok_or(StatusCode::NOT_FOUND)?;
        let app = sessions.resolve(&key).ok_or(StatusCode::NOT_FOUND)?.id();
        let _permit = files.admit_request(app).map_err(|e| e.status())?;
        form::stage(&files, app, id, req).await
    }
    .await;
    (
        [(header::CACHE_CONTROL, "no-store")],
        result.err().unwrap_or(StatusCode::NO_CONTENT),
    )
}

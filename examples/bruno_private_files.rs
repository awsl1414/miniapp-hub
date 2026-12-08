#[path = "../tests/common/bruno.rs"]
mod bruno;
#[path = "../tests/common/mod.rs"]
mod common;

#[path = "../tests/fixtures/miniapp_private_files_f1/wire.rs"]
mod wire;

use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, path::Path};

use axum::{body::Body, extract::Request, http::StatusCode};
use loco_rs::{Error, Result};
use miniapp_hub::{
    models::miniapp_sessions::Model,
    platform::{
        auth::Sessions,
        storage::{PrivateFiles, Purpose},
    },
};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const JPEG: &[u8] =
    include_bytes!("../tests/fixtures/miniapp_private_files_f1/images/progressive.jpg");
const TOKEN: &str = "abcdefghijklmnopqrstuvwxyz1234567890abcdefg";

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::var_os("F1_BRUNO_ENV")
        .ok_or_else(|| Error::string("请指定用于写入的全新 F1_BRUNO_ENV 文件"))?;
    let listener = bruno::Server::bind().await?;
    common::db::Scope::run(async move |scope| {
        let fixture = wire::Fixture::new(scope)?;
        serve(&fixture, listener, Path::new(&path)).await
    })
    .await
}

async fn serve(fixture: &wire::Fixture, listener: bruno::Server, env: &Path) -> Result<()> {
    let boot = fixture.start(true, 5000).await?;
    let ctx = boot.app_context;
    let router = boot
        .router
        .ok_or_else(|| Error::string("F1 路由未初始化"))?;
    let files = PrivateFiles::get(&ctx).ok_or_else(|| Error::string("F1 未启用"))?;
    let sessions = Sessions::get(&ctx).ok_or_else(|| Error::string("会话未初始化"))?;
    let alpha = sessions
        .resolve("alpha")
        .ok_or_else(|| Error::string("合成应用未初始化"))?;
    let failed = || Error::string("无法准备合成 F1 数据");
    Model::issue(
        &ctx.db,
        alpha.id(),
        "synthetic-bruno",
        Sha256::digest(TOKEN.as_bytes()).into(),
    )
    .await
    .map_err(|_| failed())?;
    let actor = alpha
        .authenticate(&ctx.db, TOKEN)
        .await
        .map_err(|_| failed())?;
    let valid = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    let sealed = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    let expired = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    // 表单字段校验必须发生在封存判定之前才观察得到 `422`：复用 `valid` 会在
    // seq 1 封存后先命中 `409`。这条用例要的是「未知字段」这条 422 分支。
    let form_invalid = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    // 超限也要在未封存槽上测：封存判定先于字节上限返回 409，掩盖 413。
    let oversize = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    ctx.db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
        "UPDATE miniapp_private_files SET expires_at=floor(extract(epoch FROM clock_timestamp())*1000)::bigint WHERE id=$1",
        [expired.slot.id.into()])).await.map_err(|_| failed())?;
    let unavailable = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .map_err(|_| failed())?;
    let mut bytes = format!("--f1\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{}\r\n--f1\r\nContent-Disposition: form-data; name=\"file\"; filename=\"photo.jpg\"\r\n\r\n",sealed.upload_grant).into_bytes();
    bytes.extend_from_slice(JPEG);
    bytes.extend_from_slice(b"\r\n--f1--\r\n");
    // 字节上传是 `PUT /platform/files/{uploadId}` 的 grant 制 multipart：上传即封存，
    // 没有独立的完成步骤。旧 `POST /private-file-uploads/{upload}` 已退役。
    let req = Request::put(&sealed.upload_url)
        .header("content-type", "multipart/form-data; boundary=f1")
        .header("authorization", format!("Bearer {TOKEN}"))
        .body(Body::from(bytes))
        .map_err(|_| failed())?;
    if router.clone().oneshot(req).await.unwrap().status() != StatusCode::NO_CONTENT {
        return Err(failed());
    }
    files
        .complete(&ctx, &actor, sealed.slot)
        .await
        .map_err(|_| failed())?;
    ctx.db.execute_unprepared(&format!("CREATE FUNCTION f1_fixture_unavailable() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.slot_id = '{}'::uuid THEN RAISE EXCEPTION 'synthetic failure'; END IF; RETURN NEW; END $$; CREATE TRIGGER f1_fixture_unavailable BEFORE INSERT ON miniapp_private_file_generations FOR EACH ROW EXECUTE FUNCTION f1_fixture_unavailable()",unavailable.slot.id)).await.map_err(|_|failed())?;
    let data = serde_json::json!({
        "baseUrl":format!("http://{}", listener.addr()?),
        "f1Token":TOKEN,
        "validUrl":valid.upload_url,"validGrant":valid.upload_grant,
        "formInvalidUrl":form_invalid.upload_url,"formInvalidGrant":form_invalid.upload_grant,
        "oversizeUrl":oversize.upload_url,"oversizeGrant":oversize.upload_grant,
        "wrongUrl":valid.upload_url.replace("/alpha/","/beta/"),
        "sealedUrl":sealed.upload_url,"sealedGrant":sealed.upload_grant,
        "expiredUrl":expired.upload_url,"expiredGrant":expired.upload_grant,
        "unavailableUrl":unavailable.upload_url,"unavailableGrant":unavailable.upload_grant
    });
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(env)?;
    let variables = data.as_object().unwrap().iter().map(|(name,value)| {
        serde_json::json!({"name":name,"value":value,"type":"text","enabled":true})
    }).collect::<Vec<_>>();
    writeln!(out, "{}", serde_json::json!({"variables":variables}))?;
    drop(out);
    println!("F1 合成回环服务就绪");
    listener.serve(router).await
}

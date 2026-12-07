mod common;

#[path = "common/lock_order.rs"]
mod lock_order;

#[tokio::test]
async fn upload_waits_for_session_before_locking_slot() {
    use sea_orm::TransactionTrait;

    common::db::Scope::run(async |scope| {
        let f = wire::Fixture::new(scope).unwrap();
        let boot = f.start(true, 5000).await.unwrap();
        let ctx = boot.app_context;
        let files = PrivateFiles::get(&ctx).unwrap();
        let sessions = Sessions::get(&ctx).unwrap();
        let alpha = sessions.resolve("alpha").unwrap();
        Model::issue(
            &ctx.db,
            alpha.id(),
            "wire-lock-order",
            Sha256::digest(TOKEN).into(),
        )
        .await
        .unwrap();
        let actor = alpha.authenticate(&ctx.db, TOKEN).await.unwrap();
        let form = files
            .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
            .await
            .unwrap();
        let control = scope.reconnect().await.unwrap();
        let blocker = control.begin().await.unwrap();
        blocker
            .execute_unprepared("SELECT id FROM miniapp_sessions FOR UPDATE")
            .await
            .unwrap();
        let router = boot.router.unwrap();
        let request = send(
            &router,
            &form.upload_url,
            &form,
            "file",
            JPEG,
            StatusCode::NOT_FOUND,
        );
        let order = async {
            lock_order::wait_for_blocker(&control, &blocker, "WITH locked AS MATERIALIZED").await;
            let probe = control.begin().await.unwrap();
            probe
                .execute_unprepared("SELECT id FROM miniapp_private_files FOR UPDATE NOWAIT")
                .await
                .unwrap();
            probe.rollback().await.unwrap();
            blocker
                .execute_unprepared("UPDATE miniapp_sessions SET revoked_at=clock_timestamp()")
                .await
                .unwrap();
            blocker.commit().await.unwrap();
        };
        tokio::join!(request, order);
        let result = ctx
            .db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT count(*) FROM miniapp_private_file_generations",
            ))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result.try_get_by_index::<i64>(0).unwrap(), 0);
        assert_eq!(file_count(f.root.path()), 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[path = "fixtures/miniapp_private_files_f1/wire.rs"]
mod wire;

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::Request,
    http::{StatusCode, header},
    response::Response,
};
use futures_util::StreamExt;
use miniapp_hub::{
    models::miniapp_sessions::Model,
    platform::{
        auth::Sessions,
        storage::{FileError, FileReference, PrivateFiles, Purpose, SealedFile, UploadForm},
    },
};
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const JPEG: &[u8] = include_bytes!("fixtures/miniapp_private_files_f1/images/progressive.jpg");
const TOKEN: &str = "abcdefghijklmnopqrstuvwxyz1234567890abcdefg";

fn multipart(grant: &str, field: &str, file: &[u8]) -> Vec<u8> {
    let mut body=format!("--f1\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{grant}\r\n--f1\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"photo.jpg\"\r\n\r\n").into_bytes();
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n--f1--\r\n");
    body
}
/// 字节上传就是资源成员上的 `PUT`：先 grant 后 file 的 multipart，另需同应用会话 Bearer。
fn upload(path: &str, data: Body) -> Request {
    Request::put(path)
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=f1")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(data)
        .unwrap()
}
async fn send(
    router: &Router,
    path: &str,
    form: &UploadForm,
    field: &str,
    file: &[u8],
    code: StatusCode,
) -> Response {
    let response = router
        .clone()
        .oneshot(upload(
            path,
            Body::from(multipart(&form.upload_grant, field, file)),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), code);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    response
}

#[tokio::test]
async fn disabled_upload_has_no_write_or_reap_entry() {
    common::db::Scope::run(async |scope| {
        let f = wire::Fixture::new(scope).unwrap();
        let boot = f.start(false, 5000).await.unwrap();
        assert!(PrivateFiles::get(&boot.app_context).is_none());
        let router = boot.router.unwrap();
        // 旧 multipart 直传入口已退役：同一形状的请求打旧路径只会得到框架的 404，没有别名。
        let retired = router
            .clone()
            .oneshot(upload(
                &format!(
                    "/api/v1/apps/alpha/private-file-uploads/{}",
                    sea_orm::prelude::Uuid::new_v4()
                ),
                Body::empty(),
            ))
            .await
            .unwrap();
        assert_eq!(retired.status(), StatusCode::NOT_FOUND);
        // 现存的字节入口在停用时同样不提供写入。
        let path = format!(
            "/api/v1/apps/alpha/platform/files/{}",
            sea_orm::prelude::Uuid::new_v4()
        );
        let response = router
            .oneshot(Request::put(&path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert!(
            loco_rs::boot::run_task::<miniapp_hub::app::App>(
                &boot.app_context,
                Some(&"miniapp_private_file_reap".into()),
                &loco_rs::task::Vars::default()
            )
            .await
            .is_err()
        );
        assert_eq!(file_count(f.root.path()), 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn authorized_upload_seal_private_reads_and_revoke() {
    common::db::Scope::run(async |scope| {
        let f = wire::Fixture::new(scope).unwrap();
        exercise(&f).await;
        Ok(())
    })
    .await
    .unwrap();
}

async fn verify_form_limits_and_cancellation(router: &Router, form: &UploadForm) {
    let valid = multipart(&form.upload_grant, "file", JPEG);
    let mut declared = upload(&form.upload_url, Body::from(valid.clone()));
    declared
        .headers_mut()
        .insert(header::CONTENT_LENGTH, "20065537".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(declared).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let mut declared = upload(&form.upload_url, Body::from(valid.clone()));
    declared
        .headers_mut()
        .insert(header::CONTENT_LENGTH, "15".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(declared).await.unwrap().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut trailing = valid.clone();
    trailing.extend(std::iter::repeat_n(0, 64 * 1024));
    let response = router
        .clone()
        .oneshot(upload(&form.upload_url, Body::from(trailing)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let oversized_grant = multipart(&"A".repeat(6145), "file", JPEG);
    let response = router
        .clone()
        .oneshot(upload(&form.upload_url, Body::from(oversized_grant)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let mut extra = valid[..valid.len() - 8].to_vec();
    extra.extend_from_slice(
        b"\r\n--f1\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\nignored\r\n--f1--\r\n",
    );
    let response = router
        .clone()
        .oneshot(upload(&form.upload_url, Body::from(extra)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let (tx, rx) = tokio::sync::oneshot::channel();
    let input = futures_util::stream::iter([Ok::<_, std::io::Error>(Bytes::from(
        valid[..valid.len() - 12].to_vec(),
    ))])
    .chain(futures_util::stream::once(async move {
        let _ = tx.send(());
        std::future::pending().await
    }));
    let req = upload(&form.upload_url, Body::from_stream(input));
    let running = tokio::spawn(router.clone().oneshot(req));
    tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    let _ = send(
        router,
        &form.upload_url,
        form,
        "file",
        JPEG,
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    running.abort();
    assert!(running.await.unwrap_err().is_cancelled());
}

fn file_count(root: &std::path::Path) -> usize {
    std::fs::read_dir(root)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                file_count(&entry.path())
            } else {
                1
            }
        })
        .sum()
}

async fn exercise(f: &wire::Fixture) {
    let boot = f.start(true, 80).await.unwrap();
    let ctx = boot.app_context;
    let router = boot.router.unwrap();
    let files = PrivateFiles::get(&ctx).unwrap();
    let sessions = Sessions::get(&ctx).unwrap();
    let alpha = sessions.resolve("alpha").unwrap();
    Model::issue(
        &ctx.db,
        alpha.id(),
        "wire-author",
        Sha256::digest(TOKEN.as_bytes()).into(),
    )
    .await
    .unwrap();
    let actor = alpha.authenticate(&ctx.db, TOKEN).await.unwrap();
    let form = files
        .issue(&ctx, "alpha", &actor, Purpose::Avatar, 1024)
        .await
        .unwrap();
    verify_form_limits_and_cancellation(&router, &form).await;
    let wrong = form.upload_url.replace("/alpha/", "/beta/");
    // 换到别的应用：先倒的是凭据（会话 Bearer 绑定到应用），不是槽位归属。
    send(
        &router,
        &wrong,
        &form,
        "file",
        JPEG,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    send(
        &router,
        &form.upload_url,
        &form,
        "userId",
        JPEG,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    send(
        &router,
        &form.upload_url,
        &form,
        "file",
        &[0; 1025],
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
    send(
        &router,
        &form.upload_url,
        &form,
        "file",
        b"not-an-image",
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let response = send(
        &router,
        &form.upload_url,
        &form,
        "file",
        JPEG,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(
        to_bytes(response.into_body(), 1024)
            .await
            .unwrap()
            .is_empty()
    );
    let generation = files.complete(&ctx, &actor, form.slot).await.unwrap();
    assert_eq!(
        files.complete(&ctx, &actor, form.slot).await,
        Ok(generation)
    );
    let reference = FileReference {
        file: SealedFile {
            slot: form.slot,
            generation,
        },
        id: sea_orm::prelude::Uuid::new_v4(),
    };
    let evidence = files
        .authorized_evidence(reference.file, true, &Default::default(), |_| async {
            Ok(i64::MAX)
        })
        .await
        .unwrap();
    assert_eq!(evidence.status(), StatusCode::OK);
    let boundary: i64 = ctx
        .db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS ms",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "ms")
        .unwrap();
    assert_eq!(
        files
            .authorized_evidence(reference.file, true, &Default::default(), |_| async {
                Ok(boundary)
            })
            .await
            .unwrap_err(),
        FileError::Missing
    );
    assert_eq!(
        files
            .authorized_image(reference, true, &Default::default(), |_| async { Ok(()) })
            .await
            .unwrap_err(),
        FileError::Missing
    );
    let txn = ctx.db.begin().await.unwrap();
    files.bind_in(&txn, reference).await.unwrap();
    txn.commit().await.unwrap();
    assert_eq!(
        files
            .authorized_evidence(reference.file, true, &Default::default(), |_| async {
                Ok(i64::MAX)
            })
            .await
            .unwrap_err(),
        FileError::Missing
    );
    send(
        &router,
        &form.upload_url,
        &form,
        "file",
        JPEG,
        StatusCode::CONFLICT,
    )
    .await;
    let image = files
        .authorized_image(reference, false, &Default::default(), |exact| async move {
            let SealedFile {
                slot,
                generation: version,
            } = exact.file;
            if slot.app == actor.app_id()
                && slot.subject == actor.user_id()
                && version == generation
            {
                Ok(())
            } else {
                Err(FileError::Missing)
            }
        })
        .await
        .unwrap();
    assert_eq!(image.status(), StatusCode::OK);
    assert_eq!(image.headers()[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(image.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(!image.headers().contains_key(header::LOCATION));
    let mut range = axum::http::HeaderMap::new();
    range.insert(header::RANGE, "bytes=0-1".parse().unwrap());
    assert_eq!(
        files
            .authorized_image(reference, true, &range, |_| async { Ok(()) })
            .await
            .unwrap_err(),
        FileError::Range
    );
    assert_eq!(
        files
            .authorized_image(reference, true, &range, |_| async {
                Err(FileError::Missing)
            })
            .await
            .unwrap_err(),
        FileError::Missing
    );
    let txn = ctx.db.begin().await.unwrap();
    files.release_in(&txn, reference).await.unwrap();
    txn.commit().await.unwrap();
    loco_rs::boot::run_task::<miniapp_hub::app::App>(
        &ctx,
        Some(&"miniapp_private_file_reap".into()),
        &loco_rs::task::Vars::default(),
    )
    .await
    .unwrap();
    assert_eq!(file_count(f.root.path()), 0);
    assert_eq!(
        files
            .authorized_image(reference, false, &Default::default(), |_| async { Ok(()) })
            .await
            .unwrap_err(),
        FileError::Missing
    );

    let big = files
        .issue(&ctx, "alpha", &actor, Purpose::Community, 3_000_000)
        .await
        .unwrap();
    let mut large = Vec::new();
    {
        let mut png = png::Encoder::new(&mut large, 1024, 768);
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::NoCompression);
        png.write_header()
            .unwrap()
            .write_image_data(&vec![123; 1024 * 768 * 3])
            .unwrap();
    }
    assert!(large.len() > 2_097_152);
    let body = multipart(&big.upload_grant, "file", &large);
    let delayed = Body::from_stream(futures_util::stream::once(async move {
        tokio::time::sleep(std::time::Duration::from_millis(130)).await;
        Ok::<_, std::io::Error>(Bytes::from(body))
    }));
    let response = router
        .clone()
        .oneshot(upload(&big.upload_url, delayed))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    files.complete(&ctx, &actor, big.slot).await.unwrap();
    let adjacent = Request::post("/api/v1/apps/alpha/platform/auth/sessions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(vec![b' '; 2_050_000]))
        .unwrap();
    assert_eq!(
        router.clone().oneshot(adjacent).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let delayed =
        Body::from_stream(futures_util::stream::pending::<Result<Bytes, std::io::Error>>());
    let adjacent = Request::post("/api/v1/apps/alpha/platform/auth/sessions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(delayed)
        .unwrap();
    assert_eq!(
        router.clone().oneshot(adjacent).await.unwrap().status(),
        StatusCode::REQUEST_TIMEOUT
    );

    let live = files
        .issue(&ctx, "alpha", &actor, Purpose::Community, 1024)
        .await
        .unwrap();
    std::fs::remove_dir_all(f.root.path()).unwrap();
    std::fs::write(f.root.path(), b"synthetic fault").unwrap();
    send(
        &router,
        &live.upload_url,
        &live,
        "file",
        JPEG,
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    std::fs::remove_file(f.root.path()).unwrap();
    std::fs::create_dir(f.root.path()).unwrap();
    ctx.db
        .execute_raw(Statement::from_string(
            DbBackend::Postgres,
            "UPDATE miniapp_sessions SET revoked_at=clock_timestamp()",
        ))
        .await
        .unwrap();
    send(
        &router,
        &live.upload_url,
        &live,
        "file",
        JPEG,
        // 会话已撤销：凭据先失效，回 401 而不是到存储层才失败。
        StatusCode::UNAUTHORIZED,
    )
    .await;
    assert_eq!(
        files.complete(&ctx, &actor, live.slot).await,
        Err(FileError::Missing)
    );
}

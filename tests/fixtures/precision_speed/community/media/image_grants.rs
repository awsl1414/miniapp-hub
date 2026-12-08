use axum::body::to_bytes;
use axum::http::{HeaderMap, header};
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    dtos::precision_speed_community::GrantImageReads,
    miniapps::precision_speed::community::workflow::convergence::{
        self,
        tests::{Harness, claim_all, pending_post},
    },
    models::miniapp_sessions::Model as Session,
    phone_db_fixture::Scope,
};

const GRANTS: &str = "SELECT count(*) AS count FROM precision_speed_community_media_grants";

/// 当版有序媒体槽标识：与受理写入的 `position` 顺序一致。
async fn slots(db: &DatabaseConnection, post: Uuid) -> Vec<Uuid> {
    db.query_all_raw(reservation::sql(
        "SELECT i.slot_id FROM precision_speed_community_media_admissions a
         JOIN precision_speed_community_media_private_images i USING (work_id)
         WHERE a.post_id=$1 ORDER BY i.position",
        [post.into()],
    ))
    .await
    .unwrap()
    .into_iter()
    .map(|row| row.try_get("", "slot_id").unwrap())
    .collect()
}

async fn count(db: &DatabaseConnection, query: &str) -> i64 {
    db.query_one_raw(reservation::sql(query, []))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "count")
        .unwrap()
}

async fn execute(db: &DatabaseConnection, query: &str, args: Vec<sea_orm::Value>) {
    db.execute_raw(reservation::sql(query, args)).await.unwrap();
}

fn thumb(view: View, images: &[Uuid], report: Option<Uuid>) -> GrantRequest {
    GrantRequest {
        images: images.to_vec(),
        variant: Variant::Thumb,
        view,
        report,
    }
}

async fn issue(
    harness: &Harness<'_>,
    actor: Option<&Authenticated>,
    post: Uuid,
    request: GrantRequest,
) -> Result<Issued> {
    grants::issue(
        harness.db,
        harness.files,
        harness.app.id(),
        actor,
        post,
        &request,
    )
    .await
}

async fn granted(
    harness: &Harness<'_>,
    actor: Option<&Authenticated>,
    post: Uuid,
    request: GrantRequest,
) -> Issued {
    issue(harness, actor, post, request).await.unwrap()
}

fn ticket_of(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

async fn load(harness: &Harness<'_>, token: &str) -> grants::Ticket {
    grants::ticket(harness.db, harness.app.id(), ticket_of(token))
        .await
        .unwrap()
        .expect("图票应存在")
}

/// 按图票取一次字节并返回正文与响应头；票本身的覆盖判断留在调用处。
async fn fetch(
    harness: &Harness<'_>,
    token: &str,
    image: Uuid,
    headers: HeaderMap,
) -> std::result::Result<(Vec<u8>, HeaderMap), ReadError> {
    let ticket = load(harness, token).await;
    let response = grants::read(harness.db, harness.files, &ticket, image, &headers).await?;
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    Ok((bytes.to_vec(), headers))
}

/// 请求体经真实 DTO 解析：`view`/`variant`/`reportId` 的分支校验都在那里。
fn parse(view: &str, variant: &str, images: &[Uuid], report: Option<Uuid>) -> Result<GrantRequest> {
    serde_json::from_value::<GrantImageReads>(serde_json::json!({
        "imageIds": images.iter().map(Uuid::to_string).collect::<Vec<_>>(),
        "variant": variant,
        "view": view,
        "reportId": report.map(|id| id.to_string()),
    }))
    .map_err(|_| Error::Storage)?
    .validated()
}

async fn other_session(harness: &Harness<'_>, token: &'static str) -> Authenticated {
    Session::issue(
        harness.db,
        harness.app.id(),
        token,
        Sha256::digest(token).into(),
    )
    .await
    .unwrap();
    harness.app.authenticate(harness.db, token).await.unwrap()
}

async fn publish(harness: &Harness<'_>, post: Uuid, case: &str) {
    claim_all(harness, post, case, "pass").await;
    convergence::converge(harness.db, harness.files, harness.app, post, 1)
        .await
        .unwrap();
}

/// 案件证据版：举报键指向该帖当版，保留期未到。
async fn report_for(harness: &Harness<'_>, post: Uuid) -> Uuid {
    let case = Uuid::new_v4();
    let report = Uuid::new_v4();
    let app = harness.app.id().as_uuid();
    execute(
        harness.db,
        "INSERT INTO precision_speed_community_moderation_cases
            (id,app_id,post_id,preview,target_revision) VALUES ($1,$2,$3,'合成预览',1)",
        vec![case.into(), app.into(), post.into()],
    )
    .await;
    execute(
        harness.db,
        "INSERT INTO precision_speed_community_moderation_reports
            (id,app_id,case_id,reporter_id,reason,reported_at_ms) VALUES ($1,$2,$3,$4,'spam',1)",
        vec![
            report.into(),
            app.into(),
            case.into(),
            harness.actor.user_id().into(),
        ],
    )
    .await;
    report
}

/// 释放当版已绑定的稳定引用：走 F1 自己的端口，避免手写列破坏其状态约束。
async fn release(harness: &Harness<'_>, post: Uuid) {
    let rows = harness
        .db
        .query_all_raw(reservation::sql(
            "SELECT a.work_id,i.slot_id,i.generation
             FROM precision_speed_community_media_admissions a
             JOIN precision_speed_community_media_private_images i USING (work_id)
             WHERE a.post_id=$1",
            [post.into()],
        ))
        .await
        .unwrap();
    let tx = harness.db.begin().await.unwrap();
    for row in rows {
        let work: Uuid = row.try_get("", "work_id").unwrap();
        let slot: Uuid = row.try_get("", "slot_id").unwrap();
        let generation: Uuid = row.try_get("", "generation").unwrap();
        PrivateFiles::release_reference_in(
            &tx,
            FileReference {
                file: SealedFile {
                    slot: Slot {
                        app: harness.app.id(),
                        subject: harness.actor.user_id(),
                        id: slot,
                        purpose: Purpose::Community,
                    },
                    generation,
                },
                id: reference::stable(work, slot, generation),
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn maintain(harness: &Harness<'_>, holds: bool) {
    let app = harness.app.id().as_uuid();
    let user = harness.actor.user_id();
    let sql = if holds {
        "INSERT INTO precision_speed_community_moderation_maintainers (app_id,user_id) VALUES ($1,$2)"
    } else {
        "DELETE FROM precision_speed_community_moderation_maintainers WHERE (app_id,user_id)=($1,$2)"
    };
    execute(harness.db, sql, vec![app.into(), user.into()]).await;
}

#[tokio::test]
async fn three_views_scope_and_exact_bytes() {
    Scope::run(async |scope| {
        let db = scope.db();
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let post = pending_post(&harness, "grants-views", 2).await;
        let images = slots(db, post).await;
        assert_eq!(images.len(), 2);
        let reader = other_session(&harness, "grant-reader").await;

        // 待审版：他人与游客一律看不到；案件依据还要求本人会话，缺会话先 401。
        assert_eq!(
            issue(
                &harness,
                Some(&reader),
                post,
                thumb(View::Mine, &images, None)
            )
            .await
            .err(),
            Some(Error::NotFound)
        );
        assert_eq!(
            issue(&harness, None, post, thumb(View::Public, &images, None))
                .await
                .err(),
            Some(Error::NotFound)
        );
        assert_eq!(
            issue(&harness, None, post, thumb(View::Report, &images, None))
                .await
                .err(),
            Some(Error::Unauthorized)
        );
        assert_eq!(count(db, GRANTS).await, 0, "依据不足不写票");

        // 作者用 `mine` 取精确未绑定候选：成功响应就是 F1 的净化产物。
        let mine = granted(
            &harness,
            Some(&harness.actor),
            post,
            thumb(View::Mine, &images, None),
        )
        .await;
        let ticket = load(&harness, &mine.token).await;
        assert!(ticket.covers(images[0], Variant::Thumb));
        assert!(!ticket.covers(images[0], Variant::Full), "票只覆盖一个变体");
        assert!(
            !ticket.covers(Uuid::new_v4(), Variant::Thumb),
            "票不覆盖别的图"
        );
        let (bytes, headers) = fetch(&harness, &mine.token, images[0], HeaderMap::new())
            .await
            .unwrap();
        assert!(!bytes.is_empty());
        assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let full = granted(
            &harness,
            Some(&harness.actor),
            post,
            GrantRequest {
                images: vec![images[0]],
                variant: Variant::Full,
                view: View::Mine,
                report: None,
            },
        )
        .await;
        assert!(
            fetch(&harness, &full.token, images[0], HeaderMap::new())
                .await
                .is_ok()
        );

        // 收敛公开后按 `public` 读已绑定的稳定引用。
        publish(&harness, post, "grants-views").await;
        let public = granted(&harness, None, post, thumb(View::Public, &images, None)).await;
        assert!(
            fetch(&harness, &public.token, images[1], HeaderMap::new())
                .await
                .is_ok()
        );

        // 案件依据：维护角色 + 该帖有效证据版；两者缺一都是 404。
        let report = report_for(&harness, post).await;
        assert_eq!(
            issue(
                &harness,
                Some(&harness.actor),
                post,
                thumb(View::Report, &images, Some(report))
            )
            .await
            .err(),
            Some(Error::NotFound)
        );
        maintain(&harness, true).await;
        let case = granted(
            &harness,
            Some(&harness.actor),
            post,
            thumb(View::Report, &images, Some(report)),
        )
        .await;
        assert!(
            fetch(&harness, &case.token, images[0], HeaderMap::new())
                .await
                .is_ok()
        );
        // 别的举报键不能套到本帖的证据版上。
        assert_eq!(
            issue(
                &harness,
                Some(&harness.actor),
                post,
                thumb(View::Report, &images, Some(Uuid::new_v4()))
            )
            .await
            .err(),
            Some(Error::NotFound)
        );
        // 撤回维护角色：已签发的案件票立刻失权。
        maintain(&harness, false).await;
        assert!(matches!(
            fetch(&harness, &case.token, images[0], HeaderMap::new()).await,
            Err(ReadError::Denied)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn whole_request_denial_expiry_and_revocation() {
    Scope::run(async |scope| {
        let db = scope.db();
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let post = pending_post(&harness, "grants-deny", 2).await;
        let images = slots(db, post).await;

        // 字段级非法在写票之前结束：空清单、重复、超量、分支用错、坏枚举、坏依据。
        for body in [
            parse("public", "thumb", &[], None),
            parse("public", "thumb", &[images[0], images[0]], None),
            parse("public", "thumb", &[images[0]; 10], None),
            parse("report", "thumb", &images, None),
            parse("public", "thumb", &images, Some(Uuid::new_v4())),
            parse("public", "huge", &images, None),
            parse("elsewhere", "thumb", &images, None),
        ] {
            assert!(
                matches!(body.err(), Some(Error::Invalid(_) | Error::Issues(_))),
                "字段级非法必须回 422"
            );
        }
        // 其中一张不属于当版：整单 404，不做部分签发。
        assert_eq!(
            issue(
                &harness,
                Some(&harness.actor),
                post,
                thumb(View::Mine, &[images[0], Uuid::new_v4()], None)
            )
            .await
            .err(),
            Some(Error::NotFound)
        );
        assert_eq!(count(db, GRANTS).await, 0, "整单拒绝不写票");

        // 过期票：同一张票过了 300 秒就不再覆盖任何图。
        let mine = granted(
            &harness,
            Some(&harness.actor),
            post,
            thumb(View::Mine, &images, None),
        )
        .await;
        execute(
            db,
            "UPDATE precision_speed_community_media_grants SET expires_at_ms=1",
            vec![],
        )
        .await;
        assert!(
            !load(&harness, &mine.token)
                .await
                .covers(images[0], Variant::Thumb)
        );

        // 公开后：下架、释放稳定引用与换版都让旧票立刻失权。
        publish(&harness, post, "grants-deny").await;
        let public = granted(&harness, None, post, thumb(View::Public, &images, None)).await;
        assert!(
            fetch(&harness, &public.token, images[0], HeaderMap::new())
                .await
                .is_ok()
        );
        // 本来有权却带 Range：不是 404，而是不支持部分读取。
        let mut ranged = HeaderMap::new();
        ranged.insert(header::RANGE, "bytes=0-1".parse().unwrap());
        assert!(matches!(
            fetch(&harness, &public.token, images[0], ranged.clone()).await,
            Err(ReadError::Range)
        ));

        execute(
            db,
            "UPDATE precision_speed_community_text_posts SET state='takenDown' WHERE id=$1",
            vec![post.into()],
        )
        .await;
        assert!(matches!(
            fetch(&harness, &public.token, images[0], ranged).await,
            Err(ReadError::Denied)
        ));
        execute(
            db,
            "UPDATE precision_speed_community_text_posts SET state='published' WHERE id=$1",
            vec![post.into()],
        )
        .await;
        // 释放稳定引用：证据不再成立。
        release(&harness, post).await;
        assert!(matches!(
            fetch(&harness, &public.token, images[0], HeaderMap::new()).await,
            Err(ReadError::Denied)
        ));

        // 作者退出：待审预览票同样立刻失权。
        let pending = pending_post(&harness, "grants-logout", 1).await;
        let preview = slots(db, pending).await;
        let mine = granted(
            &harness,
            Some(&harness.actor),
            pending,
            thumb(View::Mine, &preview, None),
        )
        .await;
        assert!(
            fetch(&harness, &mine.token, preview[0], HeaderMap::new())
                .await
                .is_ok()
        );
        execute(
            db,
            "UPDATE miniapp_sessions SET revoked_at=clock_timestamp() WHERE user_id=$1",
            vec![harness.actor.user_id().into()],
        )
        .await;
        assert!(matches!(
            fetch(&harness, &mine.token, preview[0], HeaderMap::new()).await,
            Err(ReadError::Denied)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

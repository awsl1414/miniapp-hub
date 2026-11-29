use sea_orm::{ConnectionTrait, DatabaseConnection};

pub async fn truncate_platform_fixtures(db: &DatabaseConnection) {
    db.execute_unprepared(
        "TRUNCATE precision_speed_community_text_replies, precision_speed_community_text_posts,
         precision_speed_community_text_profiles, precision_speed_community_text_receipts,
         precision_speed_admissions, miniapp_sessions, miniapp_identities, miniapp_applications",
    )
    .await
    .unwrap();
}

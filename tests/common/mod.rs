use sea_orm::{ConnectionTrait, DatabaseConnection};

pub async fn truncate_platform_fixtures(db: &DatabaseConnection) {
    db.execute_unprepared(
        "TRUNCATE miniapp_private_files, miniapp_private_file_generations, precision_speed_community_text_replies, precision_speed_community_text_posts,
         precision_speed_community_text_profiles, precision_speed_community_text_receipts,
         precision_speed_community_moderation_actions, precision_speed_community_moderation_reports,
         precision_speed_community_moderation_cases, precision_speed_community_moderation_maintainers,
         precision_speed_admissions, miniapp_privacy_erase_fences, miniapp_privacy_consents,
         miniapp_profiles, miniapp_privacy_notices, miniapp_customer_service_inboxes, miniapp_sessions, miniapp_identities, miniapp_applications",
    )
    .await
    .unwrap();
}

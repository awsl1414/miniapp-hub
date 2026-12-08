pub mod action;
pub mod db;

#[allow(dead_code)]
pub async fn boot(db: sea_orm::DatabaseConnection) -> loco_rs::Result<loco_rs::boot::BootResult> {
    use loco_rs::{
        app::Hooks,
        boot::{self, StartMode},
        environment::Environment,
    };
    use miniapp_hub::app::App;
    let config = App::load_config(&Environment::Test).await?;
    let ctx = self::db::context::<App>(config, db).await?;
    boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
}

#[allow(dead_code)]
pub async fn truncate_platform_fixtures(scope: &db::Scope) {
    use sea_orm::ConnectionTrait;
    scope.db().execute_unprepared(
        // 引用 miniapp_applications 的外键表必须一起清空，否则 TRUNCATE 会被外键拒绝。
        // 显式列出全部相关表，不用 CASCADE 隐式扩大清理范围。
        "TRUNCATE demo_b_items, trusted_clean_effects, trusted_clean_claims, trusted_clean_prepared,
         trusted_clean_issues, trusted_clean_logins, trusted_clean_authority,
         miniapp_profile_avatars, miniapp_phone_claims, miniapp_phone_attempts, miniapp_phone_bindings,
         miniapp_phone_key_versions, miniapp_phone_policies, miniapp_media_review_attempts, miniapp_media_review_receipts,
         miniapp_private_files, miniapp_private_file_generations, precision_speed_community_text_replies, precision_speed_community_text_posts,
         precision_speed_community_topic_links, precision_speed_community_topic_snapshots,
         precision_speed_community_topic_names,
         precision_speed_community_text_profiles, precision_speed_community_text_receipts,
         precision_speed_community_moderation_actions, precision_speed_community_moderation_reports,
         precision_speed_community_moderation_cases, precision_speed_community_moderation_maintainers,
         precision_speed_community_image_publication_facts, precision_speed_community_media_private_images,
         precision_speed_community_media_admissions, precision_speed_community_media_reservations,
         precision_speed_community_media_grant_images, precision_speed_community_media_grants,
         precision_speed_public_actions, precision_speed_public_results,
         precision_speed_claim_actions, precision_speed_claim_tickets, precision_speed_guest_credentials,
         precision_speed_private_actions, precision_speed_private_rounds, precision_speed_reporting_subjects,
         miniapp_privacy_erase_fences, miniapp_privacy_consents,
         precision_speed_endpoint_facts, precision_speed_node_health, precision_speed_node_metering,
         precision_speed_health_attempts,
         miniapp_profiles, miniapp_privacy_notices, miniapp_customer_service_inboxes, miniapp_sessions, miniapp_identities, miniapp_applications",
    )
    .await
    .unwrap();
}

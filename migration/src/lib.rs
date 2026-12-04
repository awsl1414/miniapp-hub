#![allow(elided_lifetimes_in_paths)]
#![allow(clippy::wildcard_imports)]
// Loco 生成的迁移依赖 loco_rs::schema，保留依赖可直接编译首个迁移。
use loco_rs as _;
pub use sea_orm_migration::prelude::*;

mod m20261129_030556_miniapp_applications;
mod m20261129_030601_miniapp_identities;
mod m20261129_030606_miniapp_sessions;
mod m20261129_042222_precision_speed_snapshots;
mod m20261129_042326_precision_speed_admissions;
mod m20261129_042326_precision_speed_catalogs;

mod m20261129_044511_precision_speed_community_text_profiles;
mod m20261129_044515_precision_speed_community_text_posts;
mod m20261129_044518_precision_speed_community_text_replies;
mod m20261129_044520_precision_speed_community_text_receipts;
mod m20261129_051142_precision_speed_community_moderation_cases;
mod m20261129_051142_precision_speed_community_moderation_maintainers;
mod m20261129_051142_precision_speed_community_moderation_reports;
mod m20261129_051143_precision_speed_community_moderation_actions;
mod m20261129_062334_miniapp_profile_privacy;
mod m20261129_065351_miniapp_customer_service_inboxes;
mod m20261129_065352_miniapp_private_files;
mod m20261129_154444_private_file_references;
mod m20261129_170706_miniapp_media_reviews;
mod m20261129_174538_precision_speed_probe_budgets;
mod m20261129_180001_miniapp_phone_claims;
mod m20261129_180002_miniapp_phone_bindings;
mod m20261129_184009_miniapp_profile_avatars;
mod m20261130_112725_precision_speed_community_text_no_pending;
mod m20261130_120425_miniapp_trusted_job_clean;
mod m20261201_014642_create_precision_speed_private_results;
mod m20261201_020019_precision_speed_community_topics;
mod m20261201_020856_precision_speed_publication_facts;
mod m20261201_021151_scope_precision_speed_private_claims;
mod m20261201_023912_precision_speed_community_topic_submissions;
mod m20261201_024618_store_precision_speed_public_results;
mod m20261201_025205_precision_speed_domain_missing;
mod m20261201_110000_scope_precision_speed_public_cohorts;
mod m20261201_121500_precision_speed_web_job;
mod m20261201_121600_retire_precision_speed_catalog_legacy;
mod m20261202_000100_precision_speed_community_media_reservations;
mod m20261202_000200_precision_speed_community_media_admission;
mod m20261202_000300_precision_speed_community_forum_claim;
mod m20261202_000400_precision_speed_community_image_publication_fact;
mod m20261202_010000_precision_speed_publication_evidence;
mod m20261202_010000_precision_speed_result_registration;
mod m20261202_020000_precision_speed_health_attempts;
mod m20261202_030000_precision_speed_result_reporting_prefs;
mod m20261202_040000_drop_precision_speed_result_reporting_prefs;
mod m20261202_050000_precision_speed_community_image_grants;
mod m20261202_060000_precision_speed_community_post_attachment;
mod m20261203_000000_demo_b_items;
mod m20261203_010000_precision_speed_public_results_download_order;
mod m20261203_020000_precision_speed_round_download_source;
mod m20261204_010000_precision_speed_apple_download_source;
mod m20261204_020000_precision_speed_download_source_kind;
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261129_030556_miniapp_applications::Migration),
            Box::new(m20261129_030601_miniapp_identities::Migration),
            Box::new(m20261129_030606_miniapp_sessions::Migration),
            Box::new(m20261129_042222_precision_speed_snapshots::Migration),
            Box::new(m20261129_042326_precision_speed_catalogs::Migration),
            Box::new(m20261129_042326_precision_speed_admissions::Migration),
            Box::new(m20261129_044511_precision_speed_community_text_profiles::Migration),
            Box::new(m20261129_044515_precision_speed_community_text_posts::Migration),
            Box::new(m20261129_044518_precision_speed_community_text_replies::Migration),
            Box::new(m20261129_044520_precision_speed_community_text_receipts::Migration),
            Box::new(m20261129_051142_precision_speed_community_moderation_maintainers::Migration),
            Box::new(m20261129_051142_precision_speed_community_moderation_cases::Migration),
            Box::new(m20261129_051142_precision_speed_community_moderation_reports::Migration),
            Box::new(m20261129_051143_precision_speed_community_moderation_actions::Migration),
            Box::new(m20261129_062334_miniapp_profile_privacy::Migration),
            Box::new(m20261129_065351_miniapp_customer_service_inboxes::Migration),
            Box::new(m20261129_065352_miniapp_private_files::Migration),
            Box::new(m20261129_154444_private_file_references::Migration),
            Box::new(m20261129_170706_miniapp_media_reviews::Migration),
            Box::new(m20261129_174538_precision_speed_probe_budgets::Migration),
            Box::new(m20261129_180001_miniapp_phone_claims::Migration),
            Box::new(m20261129_180002_miniapp_phone_bindings::Migration),
            Box::new(m20261129_184009_miniapp_profile_avatars::Migration),
            Box::new(m20261130_120425_miniapp_trusted_job_clean::Migration),
            Box::new(m20261130_112725_precision_speed_community_text_no_pending::Migration),
            Box::new(m20261201_020019_precision_speed_community_topics::Migration),
            Box::new(m20261201_020856_precision_speed_publication_facts::Migration),
            Box::new(m20261201_023912_precision_speed_community_topic_submissions::Migration),
            Box::new(m20261201_014642_create_precision_speed_private_results::Migration),
            Box::new(m20261201_021151_scope_precision_speed_private_claims::Migration),
            Box::new(m20261201_024618_store_precision_speed_public_results::Migration),
            Box::new(m20261201_025205_precision_speed_domain_missing::Migration),
            Box::new(m20261201_110000_scope_precision_speed_public_cohorts::Migration),
            Box::new(m20261201_121500_precision_speed_web_job::Migration),
            // 旧目录、准入、快照与探测预算在既有账本中已执行，只能向前退役。
            Box::new(m20261201_121600_retire_precision_speed_catalog_legacy::Migration),
            Box::new(m20261202_000100_precision_speed_community_media_reservations::Migration),
            Box::new(m20261202_000200_precision_speed_community_media_admission::Migration),
            Box::new(m20261202_000300_precision_speed_community_forum_claim::Migration),
            Box::new(m20261202_000400_precision_speed_community_image_publication_fact::Migration),
            Box::new(m20261202_010000_precision_speed_publication_evidence::Migration),
            // 成绩用途登记只建结构，不含批准数据；排在所有成绩数据面迁移之后。
            Box::new(m20261202_010000_precision_speed_result_registration::Migration),
            // 健康测量的尝试账本只服务轮换选择，可回退且不进入候选投影。
            Box::new(m20261202_020000_precision_speed_health_attempts::Migration),
            // 成绩登记表退役：删除用途/政策/节点登记，并撤除私有行上的同意代次列。
            Box::new(m20261202_030000_precision_speed_result_reporting_prefs::Migration),
            // 用户级上报开关作废：上报改由部署配置控制，撤销 030000 建出的偏好表。
            Box::new(m20261202_040000_drop_precision_speed_result_reporting_prefs::Migration),
            // 社区图票只存摘要与截止，可回退：回退即让未过期票失效。
            Box::new(m20261202_050000_precision_speed_community_image_grants::Migration),
            // 帖子附件快照只存三个读数：不存 resultId、节点或原报告。
            Box::new(m20261202_060000_precision_speed_community_post_attachment::Migration),
            // 测试小程序 b 的条目表：只服务 CRUD 靶子，不参与任何产品能力。
            Box::new(m20261203_000000_demo_b_items::Migration),
            // 榜单按下行速率排名：公开结果行上的生成列与排序索引，可回退到按完成时间排序。
            Box::new(m20261203_010000_precision_speed_public_results_download_order::Migration),
            // 成绩记下行来源：每条成绩留下列它是从镜像还是节点量的下行，可回退；
            // 旧行没有这个事实，留 NULL，不回溯填充。
            Box::new(m20261203_020000_precision_speed_round_download_source::Migration),
            // 下行来源多出 Apple CDN：只放宽已有的 CHECK 取值，可回退。
            Box::new(m20261204_010000_precision_speed_apple_download_source::Migration),
            // 下行来源按下载方式命名：tuna/apple 两个供应商名归为 direct，可回退。
            Box::new(m20261204_020000_precision_speed_download_source_kind::Migration),
            // inject-above：Loco 生成器在此注册迁移。
        ]
    }
}

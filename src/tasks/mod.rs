//! 由维护者手动调用或由调度器触发的 Loco 任务。

pub mod purge_miniapp_sessions;

pub mod miniapp_phone_purge;
pub mod miniapp_privacy_purge;
pub mod miniapp_private_file_reap;

pub mod advance_community_media;

pub mod sweep_media_reviews;

pub mod reconcile_profile_avatars;

pub mod precision_speed_catalog_bridge;
pub mod precision_speed_domain_sync;
pub mod precision_speed_evidence_chain;
pub mod precision_speed_health_measure;
pub mod precision_speed_web_job;

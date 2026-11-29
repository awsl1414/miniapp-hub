//! 由维护者手动调用或由调度器触发的 Loco 任务。

pub mod purge_miniapp_sessions;

pub mod miniapp_customer_service_inbox;
pub mod miniapp_phone_purge;
pub mod miniapp_privacy_purge;
pub mod miniapp_private_file_reap;
pub mod precision_speed_import;
pub mod precision_speed_rollback;
pub mod precision_speed_sync;

pub mod notifications_check;
pub mod notifications_smoke;

pub mod sweep_media_reviews;

pub mod precision_speed_health;

pub mod reconcile_profile_avatars;

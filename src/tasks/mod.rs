//! 由维护者手动调用或由调度器触发的 Loco 任务。

pub mod purge_miniapp_sessions;

pub mod miniapp_phone_purge;
pub mod miniapp_privacy_purge;
pub mod miniapp_private_file_reap;

pub mod advance_community_media;

pub mod sweep_media_reviews;

pub mod reconcile_profile_avatars;

pub mod precision_speed_catalog_bridge;
#[cfg(test)]
#[path = "precision_speed_cold_start_tests.rs"]
mod precision_speed_cold_start_tests;
pub mod precision_speed_domain_sync;
pub mod precision_speed_evidence_chain;
pub mod precision_speed_health_measure;
pub mod precision_speed_web_job;

/// 在任务域上记录一次任务的开始、结束与失败。
///
/// 调度器把每个作业当独立进程启动，作业的 tracing 输出直接落到调度进程继承的
/// stdout，调度器自身只记录「启动了哪个作业」和退出码。因此任务内部的进展与失败
/// 原因只能由任务自己落成事件，否则调度视角里只剩一个退出码。
///
/// 失败时把返回给 CLI 的错误一并记下：这条消息是任务自己筛过的安全描述，不含
/// 数据库错误链或用户内容。
///
/// 写成宏是因为 tracing 的 `target` 必须是编译期常量，域无法作为函数参数传入。
macro_rules! logged {
    ($domain:expr, $run:expr) => {
        async {
            $crate::log_info!($domain, "task_started");
            let started = ::std::time::Instant::now();
            match $run.await {
                Ok(()) => {
                    $crate::log_info!(
                        $domain,
                        elapsed_ms = started.elapsed().as_millis(),
                        "task_completed"
                    );
                    Ok(())
                }
                Err(error) => {
                    $crate::log_error!(
                        $domain,
                        elapsed_ms = started.elapsed().as_millis(),
                        error = %error,
                        "task_failed"
                    );
                    Err(error)
                }
            }
        }
    };
}

pub(crate) use logged;

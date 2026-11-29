use std::{
    collections::BTreeSet,
    fs::{OpenOptions, TryLockError},
    sync::Arc,
    time::Duration,
};

use crate::{miniapps::precision_speed::catalog::health, platform::settings::PlatformSettings};
use loco_rs::prelude::*;

pub struct PrecisionSpeedHealth;

#[async_trait]
impl Task for PrecisionSpeedHealth {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_health".to_owned(),
            detail: "检查已批准的 Precision Speed 节点健康".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        let settings = PlatformSettings::parse(&ctx.config)?;
        if !settings.precision_speed_catalog_health_enabled {
            println!("Precision Speed 节点健康检查未启用");
            return Ok(());
        }
        let apps: Vec<_> = settings
            .enabled
            .iter()
            .filter(|app| app.capabilities.speed_test_candidates)
            .map(|app| app.binding.id())
            .collect();
        if apps.is_empty() {
            println!("Precision Speed 节点健康检查无已启用应用");
            return Ok(());
        }
        let lock_error = || Error::string("Precision Speed 健康作业槽位不可用");
        let path = settings
            .precision_speed_catalog_health_slot
            .as_ref()
            .filter(|path| path.is_absolute())
            .ok_or_else(lock_error)?;
        let slot = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| lock_error())?;
        if !slot.metadata().map_err(|_| lock_error())?.is_file() {
            return Err(lock_error());
        }
        match slot.try_lock() {
            Ok(()) => (),
            Err(TryLockError::WouldBlock) => {
                println!("Precision Speed 节点健康检查已有作业运行");
                return Ok(());
            }
            Err(TryLockError::Error(_)) => return Err(lock_error()),
        }
        let allowed = settings
            .precision_speed_catalog_health_endpoints
            .iter()
            .map(|raw| health::configured_endpoint(raw))
            .collect::<Option<BTreeSet<_>>>()
            .ok_or_else(|| Error::string("Precision Speed 健康作业入口无效"))?;
        if allowed.is_empty() {
            println!("Precision Speed 节点健康检查无已确认独立额度的入口");
            return Ok(());
        }
        let counts = tokio::time::timeout(
            Duration::from_secs(540),
            health::run(&ctx.db, &apps, &allowed, Arc::new(slot)),
        )
        .await
        .map_err(|_| Error::string("Precision Speed 节点健康检查超过本轮预算"))?
        .map_err(Error::wrap)?;
        tracing::info!(
            recorded = counts.recorded,
            stale = counts.stale,
            skipped = counts.skipped,
            failed = counts.failed,
            "precision_speed_health_completed"
        );
        Ok(())
    }
}

use crate::{miniapps::precision_speed::catalog::sync, platform::settings::PlatformSettings};
use loco_rs::prelude::*;

pub struct PrecisionSpeedSync;

#[async_trait]
impl Task for PrecisionSpeedSync {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_sync".to_owned(),
            detail: "同步固定上游的 Precision Speed 节点目录".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        let settings = PlatformSettings::parse(&ctx.config)?;
        if !settings.precision_speed_catalog_sync_enabled {
            println!("Precision Speed 节点目录联网同步未启用");
            return Ok(());
        }
        let head = sync::sync(&ctx.db).await.map_err(Error::wrap)?;
        if let Some(version) = head.version {
            println!("同步版本：{version}");
        }
        Ok(())
    }
}

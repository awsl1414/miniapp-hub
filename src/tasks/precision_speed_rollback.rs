use loco_rs::prelude::*;

use crate::{miniapps::precision_speed::catalog::sync, platform::settings::PlatformSettings};

pub struct PrecisionSpeedRollback;

#[async_trait]
impl Task for PrecisionSpeedRollback {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_rollback".to_owned(),
            detail: "回退 Precision Speed 节点目录内容版本".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if vars.args().len() != 1 {
            return Err(Error::string("需要 version:<历史内容版本> 参数"));
        }
        PlatformSettings::parse(&ctx.config)?;
        let version = vars.cli_arg("version")?.parse().map_err(Error::wrap)?;
        sync::rollback(&ctx.db, version)
            .await
            .map_err(Error::wrap)?;
        println!("回退版本：{version}");
        Ok(())
    }
}

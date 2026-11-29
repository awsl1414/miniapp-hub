use loco_rs::prelude::*;
use std::path::Path;

use crate::{miniapps::precision_speed::catalog::sync, platform::settings::PlatformSettings};

pub struct PrecisionSpeedImport;

#[async_trait]
impl Task for PrecisionSpeedImport {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_import".to_owned(),
            detail: "补导固定上游提交中的 Precision Speed 节点目录".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if vars.args().len() != 2 {
            return Err(Error::string(
                "需要 file:<路径> source_ref:<完整提交 SHA> 两个参数",
            ));
        }
        PlatformSettings::parse(&ctx.config)?;
        let path = vars.cli_arg("file")?;
        if path.is_empty() {
            return Err(Error::string("补导文件路径不能为空"));
        }
        let revision = vars.cli_arg("source_ref")?.parse().map_err(Error::wrap)?;
        let head = sync::import(&ctx.db, revision, Path::new(path))
            .await
            .map_err(Error::wrap)?;
        if let Some(version) = head.version {
            println!("补导版本：{version}");
        }
        Ok(())
    }
}

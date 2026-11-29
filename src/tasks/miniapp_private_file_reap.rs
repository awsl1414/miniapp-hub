use loco_rs::prelude::*;

use crate::platform::{settings::PlatformSettings, storage::PrivateFiles};

pub struct MiniappPrivateFileReap;

#[async_trait]
impl Task for MiniappPrivateFileReap {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "miniapp_private_file_reap".into(),
            detail: "运行一批私有文件回收".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("私有文件回收不接受参数"));
        }
        let settings = PlatformSettings::parse(&ctx.config)?;
        let files = PrivateFiles::prepare(ctx, settings.private_files)?
            .ok_or_else(|| Error::string("私有文件未启用"))?;
        let batch = files
            .reap(8)
            .await
            .map_err(|_| Error::string("私有文件回收不可用"))?;
        println!(
            "confirmed={} needs_recheck={} failed={}",
            batch.removed - batch.needs_recheck,
            batch.needs_recheck,
            batch.failed
        );
        if batch.failed != 0 {
            return Err(Error::string("部分私有对象未完成回收"));
        }
        Ok(())
    }
}

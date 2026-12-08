//! 把网页采集结果推进为候选目录与端点事实。
//!
//! 采集作业本身只写采集账本，不碰候选投影读取的发布事实；本任务负责在
//! 一轮完整采集后桥接两者。它不产出健康或计量：真实双向协议未逆向，
//! 缺少这两类证据时候选仍按设计返回 503。
//!
//! 只处理已启用且显式绑定 `precision-speed` 的应用；没有绑定时不外呼。
//!
//! 开跑前先自查前置：采集账本里没有可桥接的完整批次时记 `bridge_skipped` 并
//! 返回成功。调度进程给每个 `run_on_start` 作业各起一个子进程且不等待完成，
//! 启动瞬间四个单环节作业会并发，前置自查因此是顺序约束的可执行形式：没轮到的
//! 作业跳过，不会把上一代或空数据当作本轮输入写进发布事实。
//!
//! 调度进程启动时的有序预热由 `precision_speed_evidence_chain` 统一调用本作业的实现。

use loco_rs::prelude::*;
use sea_orm::{DatabaseConnection, DbBackend, Statement};

use crate::{
    miniapps::precision_speed::catalog::{
        bridge::{Bridged, CATALOG_TTL_MS, WEB_JOB_ADAPTER, publish_catalog},
        publication_gate::publication_facts::StoreError,
        web_job::source::SOURCE,
    },
    platform::{applications::Product, runtime::PlatformRuntime},
    telemetry::LogDomain,
};

/// 桥接跳过原因闭集。与 `SkipReason` 同风格：告警与检索按字面量聚合，
/// 拼接动态字符串会让规则随文案漂移。
mod skip_reason {
    /// 采集账本里还没有完整批次：冷启动或上一轮采集没成功。
    pub(super) const NO_COMPLETE_BATCH: &str = "no_complete_batch";
    /// 有完整批次，但它的目录有效期已过：调度进程很久没跑，这一批不能当本轮输入。
    pub(super) const BATCH_EXPIRED: &str = "batch_expired";
}

/// 适配器键由候选设置显式登记。默认空集合表示没有可测协议，桥接只登记目录。
fn adapter(settings: &crate::miniapps::precision_speed::startup::Startup) -> String {
    settings
        .candidates
        .adapters()
        .first()
        .cloned()
        .unwrap_or_else(|| WEB_JOB_ADAPTER.to_owned())
}

pub struct PrecisionSpeedCatalogBridge;

#[async_trait]
impl Task for PrecisionSpeedCatalogBridge {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_catalog_bridge".to_owned(),
            detail: "把网页采集的完整目录推进为候选发布事实与端点技术事实".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            bridge(ctx).await
        })
        .await
    }
}

pub(crate) async fn bridge(ctx: &AppContext) -> Result<()> {
    // 任务进程与 HTTP 进程分开启动：独立调度进程需要自己完成平台登记。
    if PlatformRuntime::get(ctx).is_none() {
        PlatformRuntime::assemble(ctx).await?;
    }
    let runtime = PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
    // 配置先于前置自查解析：参数写错时必须当场报错，不能被「本轮没数据」的跳过掩盖。
    let startup = crate::app::precision_speed_settings(&ctx.config)?;
    let adapter = adapter(&startup);
    let budget = startup.budget;
    let now = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis() as u64)
    };
    let bindings = crate::platform::settings::PlatformSettings::parse(&ctx.config)?
        .bindings
        .into_iter()
        .filter(|binding| {
            runtime.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
        })
        .collect::<Vec<_>>();
    // 前置自查放在建立绑定名单之后、写发布事实之前：没有可桥接的完整批次时
    // 连一条发布事实都不碰，也不为「没有本轮输入」报错。
    if bindings.is_empty() {
        // 没有绑定应用：没有要推进的对象，不算批次缺口，否则日志会把部署配置问题说成数据问题。
        return Ok(());
    }
    if let Some(reason) = batch_gap(&ctx.db, now()).await.map_err(Error::wrap)? {
        crate::log_warn!(
            LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
            reason,
            "bridge_skipped"
        );
        return Ok(());
    }
    for binding in bindings {
        let binding = &binding;
        match publish_catalog(&ctx.db, binding, &adapter, budget, now).await {
            Ok(Bridged::NotReady) => {
                crate::log_info!(
                    LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                    app = binding.key(),
                    "catalog_bridge_not_ready"
                );
            }
            Ok(Bridged::Unchanged) => {
                crate::log_info!(
                    LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                    app = binding.key(),
                    "catalog_bridge_unchanged"
                );
            }
            Ok(Bridged::Applied {
                generation,
                members,
            }) => {
                crate::log_info!(
                    LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                    app = binding.key(),
                    generation,
                    members,
                    "catalog_bridge_applied"
                );
            }
            Err(StoreError::InvalidInput) => {
                // 候选目录的入参不合规属于上游数据问题，需要有人看。
                crate::log_warn!(
                    LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                    app = binding.key(),
                    "catalog_bridge_rejected"
                );
            }
            Err(error) => {
                return Err(Error::string(&format!(
                    "应用 {} 的候选目录桥接失败：{error}",
                    binding.key()
                )));
            }
        }
    }
    Ok(())
}

/// 本轮可桥接的完整采集批次缺口。`None` 表示就绪。
///
/// 判据只来自采集账本自身：`precision_speed_web_job_heads` 只在完整批次落库时前进，
/// 因此「有 head 行」就等于「有完整批次」。批次对应的目录截止取采集观察时间加
/// [`CATALOG_TTL_MS`]——与 [`publish_catalog`] 写发布事实时用的是同一个有效期常量，
/// 这里不另立一套「可用」的定义，否则跳过条件会与写入口径漂移。
///
/// 只读观察时间，不解码成员名单：判据不需要成员，而解码失败（账户里某批内容坏了）
/// 不属于「前置未就绪」，不该被当作跳过掩盖。
async fn batch_gap(
    db: &DatabaseConnection,
    now_ms: u64,
) -> std::result::Result<Option<&'static str>, StoreError> {
    let observed_at_ms = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT b.observed_at_ms FROM precision_speed_web_job_heads h
             JOIN precision_speed_web_job_batches b USING (source, generation)
             WHERE h.source = $1",
            [SOURCE.into()],
        ))
        .await
        .map_err(StoreError::Database)?;
    let Some(row) = observed_at_ms else {
        return Ok(Some(skip_reason::NO_COMPLETE_BATCH));
    };
    // 采集时间非正只可能是账本被写坏；桥接写入口同样拒收，这里一并报错而非跳过。
    let observed_at_ms: i64 = row
        .try_get("", "observed_at_ms")
        .map_err(StoreError::Database)?;
    let observed_at_ms = u64::try_from(observed_at_ms)
        .map_err(|_| StoreError::Inconsistent("observed_batch_timestamp_negative"))?;
    if !batch_fresh(observed_at_ms, now_ms) {
        return Ok(Some(skip_reason::BATCH_EXPIRED));
    }
    Ok(None)
}

/// 采集批次在当前时刻是否还在目录有效期内。
///
/// 判据与 [`publish_catalog`] 的截止时间同一个算式：观察时间加 [`CATALOG_TTL_MS`]。
/// 观察时间晚于当前时间（时钟回拨、采集端时钟偏快）时仍算新鲜：那是「刚采完」，
/// 不能因为本机时钟略慢就把刚写的批次当成过期。
fn batch_fresh(observed_at_ms: u64, now_ms: u64) -> bool {
    observed_at_ms.saturating_add(CATALOG_TTL_MS) > now_ms
}

#[cfg(test)]
mod tests {
    use super::{CATALOG_TTL_MS, batch_fresh};

    /// 批次可用性只由「观察时间 + 目录有效期」决定，边界是开区间：正好到期就不再用。
    #[test]
    fn batch_freshness_follows_the_catalog_ttl() {
        let observed = 1_000_000;
        assert!(batch_fresh(observed, observed));
        assert!(batch_fresh(observed, observed + CATALOG_TTL_MS - 1));
        assert!(!batch_fresh(observed, observed + CATALOG_TTL_MS));
        // 采集端时钟偏快或本机时钟回拨：刚采完的批次不能被判成过期。
        assert!(batch_fresh(observed + 5_000, observed));
    }
}

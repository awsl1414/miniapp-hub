//! 精准测速节点健康与计量写入作业。
//!
//! 对当前目录中具备当前代端点事实的成员执行真实双向测量：WS `PING` 回显延迟、
//! HTTPS `/download` 有效字节、HTTPS `/upload` 回执校验。三项都满足额度与协议
//! 约束时写健康与计量两表（端点事实由目录桥接维护）；任一失败则删除该代次
//! 旧证据，使候选立即回落到 503。
//!
//! 调度条目默认 `run_on_start: false`；未显式触发时任务不运行，也不会产生外部请求。
//! 没有可测节点时在建立网络客户端之前就返回，不访问公网。调度进程启动时的有序预热
//! 由 `precision_speed_evidence_chain` 统一调用本作业的实现。

use loco_rs::prelude::*;

use crate::{
    miniapps::precision_speed::catalog::health::{self, Counts, TlsProber},
    platform::{applications::Product, runtime::PlatformRuntime},
    telemetry::LogDomain,
};

pub struct PrecisionSpeedHealthMeasure;

#[async_trait]
impl Task for PrecisionSpeedHealthMeasure {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_health_measure".to_owned(),
            detail: "按 T5 协议测量目录节点的延迟与双向吞吐，写入健康与计量证据".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_HEALTH_MEASURE, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            measure(ctx).await
        })
        .await
    }
}

pub(crate) async fn measure(ctx: &AppContext) -> Result<()> {
    // 任务进程与 HTTP 进程分开启动：独立调度进程需要自己完成平台登记。
    if PlatformRuntime::get(ctx).is_none() {
        PlatformRuntime::assemble(ctx).await?;
    }
    let runtime = PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
    let settings = health::Settings::parse(&ctx.config)?;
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
    let mut prober = None::<TlsProber>;
    let mut total = Counts {
        measured: 0,
        failed: 0,
        skipped: 0,
    };
    for binding in bindings {
        let binding = &binding;
        let plan = health::plan(&ctx.db, binding, &settings, now())
            .await
            .map_err(Error::wrap)?;
        // 名额不够时拒跑，不静默把多出的节点计入 skipped：目录比名额大是配置错误，
        // 不是运行时噪声，跳过它就等于「永远有一批节点没有证据」而日志上看不出来。
        if !plan.excluded.is_empty() {
            let members = plan.nodes.len() + plan.excluded.len();
            crate::log_error!(
                LogDomain::TASK_PRECISION_SPEED_HEALTH_MEASURE,
                app = binding.key(),
                members,
                max_nodes = settings.max_nodes(),
                overflow = plan.excluded.len(),
                excluded = ?plan.excluded,
                "health_measure_refused"
            );
            return Err(Error::string(&format!(
                "应用 {} 的健康测量名额不足：当前目录 {members} 个可测节点，max_nodes={}，本轮有 {} 个节点没有名额（{}）。请提高 health.max_nodes 或减少目录成员；本轮不写入任何证据",
                binding.key(),
                settings.max_nodes(),
                plan.excluded.len(),
                plan.excluded.join(", "),
            )));
        }
        if plan.nodes.is_empty() {
            // 无节点时既不建客户端也不外呼；这才是「默认关闭」以外的第二道静默边界。
            crate::log_info!(
                LogDomain::TASK_PRECISION_SPEED_HEALTH_MEASURE,
                app = binding.key(),
                skipped = plan.skipped,
                reason = "no_nodes",
                "health_measure_skipped"
            );
            total.skipped += plan.skipped;
            continue;
        }
        if prober.is_none() {
            prober = Some(TlsProber::new(settings.timeout()).map_err(Error::wrap)?);
        }
        let prober = prober.as_ref().expect("客户端刚初始化");
        let counts = health::execute(&ctx.db, prober, &plan, &now)
            .await
            .map_err(Error::wrap)?;
        crate::log_info!(
            LogDomain::TASK_PRECISION_SPEED_HEALTH_MEASURE,
            app = binding.key(),
            measured = counts.measured,
            failed = counts.failed,
            skipped = counts.skipped,
            "health_measured"
        );
        total.measured += counts.measured;
        total.failed += counts.failed;
        total.skipped += counts.skipped;
    }
    crate::log_info!(
        LogDomain::TASK_PRECISION_SPEED_HEALTH_MEASURE,
        measured = total.measured,
        failed = total.failed,
        skipped = total.skipped,
        "health_measure_completed"
    );
    Ok(())
}

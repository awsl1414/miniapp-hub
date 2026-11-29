use std::{env, ffi::OsString, iter::Peekable, process::ExitCode};

use loco_rs::{app::Hooks, boot, cli, doctor, environment::Environment};
use migration::Migrator;
use miniapp_hub::app::App;

#[tokio::main]
async fn main() -> loco_rs::Result<ExitCode> {
    Ok(match doctor_args(env::args_os().skip(1)) {
        DoctorArgs::Other => {
            cli::main::<App, Migrator>().await?;
            ExitCode::SUCCESS
        }
        DoctorArgs::Help => {
            println!(
                "检查应用配置和依赖，仅输出检查状态。\n\n用法：miniapp_hub-cli doctor [-e|--environment <ENVIRONMENT>]\n\n选项：\n  -h, --help  显示帮助"
            );
            ExitCode::SUCCESS
        }
        DoctorArgs::Rejected => {
            eprintln!("doctor 不支持输出完整配置或未知选项；请使用 doctor --help。");
            ExitCode::FAILURE
        }
        DoctorArgs::Check(environment) => match diagnose(environment).await {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(()) => {
                eprintln!("doctor 无法完成检查：配置、连接或诊断初始化失败（不输出错误详情）。");
                ExitCode::FAILURE
            }
        },
    })
}

enum DoctorArgs {
    Other,
    Help,
    Rejected,
    Check(Option<String>),
}

// Loco 1.3.1 的 Cli 私有；只接管顶层 doctor，并消费全局 -e 的值，避免将任务参数误认成命令。
fn doctor_args(args: impl Iterator<Item = OsString>) -> DoctorArgs {
    let mut args = args.peekable();
    let mut environment = None;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            return DoctorArgs::Other;
        };
        match environment_arg(arg, &mut args) {
            Some(value) => environment = Some(value),
            None if arg == "doctor" => return doctor_options(args, environment),
            None if arg == "help" && args.next().as_deref() == Some("doctor".as_ref()) => {
                return DoctorArgs::Help;
            }
            None => return DoctorArgs::Other,
        }
    }
    DoctorArgs::Other
}

fn environment_arg(
    arg: &str,
    args: &mut Peekable<impl Iterator<Item = OsString>>,
) -> Option<String> {
    if matches!(arg, "-e" | "--environment") {
        return args
            .next_if(|value| value.to_str().is_some_and(|value| !value.starts_with('-')))
            .and_then(|value| value.into_string().ok());
    }
    arg.strip_prefix("--environment=")
        .or_else(|| {
            arg.strip_prefix("-e")
                .map(|value| value.strip_prefix('=').unwrap_or(value))
        })
        .map(str::to_owned)
}

fn doctor_options(
    mut args: Peekable<impl Iterator<Item = OsString>>,
    mut environment: Option<String>,
) -> DoctorArgs {
    let mut help = false;
    let mut production = false;
    let mut version = false;
    let mut invalid = false;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            return DoctorArgs::Rejected;
        };
        match arg {
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            // 兼容锁版 Loco 的旧调用；新命令使用 --environment production。
            "-p" | "--production" => production = true,
            _ => match environment_arg(arg, &mut args) {
                Some(value) if !value.is_empty() => environment = Some(value),
                _ => invalid = true,
            },
        }
    }
    if invalid {
        DoctorArgs::Rejected
    } else if help {
        DoctorArgs::Help
    } else if version {
        DoctorArgs::Other
    } else {
        DoctorArgs::Check(if production {
            Some("production".into())
        } else {
            environment
        })
    }
}

async fn diagnose(environment: Option<String>) -> Result<bool, ()> {
    let environment: Environment = environment
        .unwrap_or_else(loco_rs::environment::resolve_from_env)
        .into();
    let config = App::load_config(&environment).await.map_err(|_| ())?;
    let ctx = boot::create_context::<App>(&environment, config)
        .await
        .map_err(|_| ())?;
    let checks = doctor::run_all::<App>(&ctx, environment == Environment::Production)
        .await
        .map_err(|_| ())?;
    for (resource, check) in &checks {
        let label = match resource {
            doctor::Resource::ProductionSafety => "生产安全设置",
            doctor::Resource::SeaOrmCLI => "SeaORM CLI",
            doctor::Resource::Database => "数据库",
            doctor::Resource::Queue => "队列",
            doctor::Resource::Deps => "依赖",
            doctor::Resource::PublishedLocoVersion => "Loco 版本",
            doctor::Resource::Initializer(_) => "初始化器",
            _ => "其他检查",
        };
        let status = match check.status {
            doctor::CheckStatus::Ok => "通过",
            doctor::CheckStatus::NotOk => "失败",
            doctor::CheckStatus::NotConfigure => "未配置",
        };
        println!("{label}：{status}");
    }
    Ok(checks.values().all(doctor::Check::valid))
}

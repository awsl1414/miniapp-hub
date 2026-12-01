use std::{env, ffi::OsString, iter::Peekable, process::ExitCode};

use loco_rs::{app::Hooks, boot, cli, doctor, environment::Environment};
use migration::Migrator;
use miniapp_hub::{
    app::{App, ConfigCheckTarget},
    platform::trusted_jobs::fixed_trusted_clean,
};

#[tokio::main]
async fn main() -> loco_rs::Result<ExitCode> {
    Ok(match doctor_args(env::args_os().skip(1)) {
        DoctorArgs::Other => run_cli().await?,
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

async fn run_cli() -> loco_rs::Result<ExitCode> {
    match command_scope(env::args_os().skip(1).peekable()) {
        CommandScope::ConfigCheck(environment, target) => {
            Ok(config_check(environment, target).await)
        }
        CommandScope::ConfigCheckHelp => {
            println!(
                "只校验生效配置，不检查运行依赖。\n\n用法：miniapp_hub-cli config-check [-e|--environment <ENVIRONMENT>] [--target <start|miniapp_private_file_reap>]\n\n默认目标：start\n  -h, --help  显示帮助"
            );
            Ok(ExitCode::SUCCESS)
        }
        CommandScope::ConfigCheckRejected => {
            eprintln!("config-check 参数无效；请使用 config-check --help。");
            Ok(ExitCode::from(2))
        }
        CommandScope::TrustedClean => {
            eprintln!("{}", fixed_trusted_clean());
            Ok(ExitCode::FAILURE)
        }
        CommandScope::TrustedCleanHelp => {
            println!(
                "用法：miniapp_hub-cli trusted-clean\n\n{}",
                fixed_trusted_clean()
            );
            Ok(ExitCode::SUCCESS)
        }
        CommandScope::TrustedCleanRejected => {
            eprintln!("trusted-clean 不接受参数；请使用 trusted-clean --help。");
            Ok(ExitCode::from(2))
        }
        CommandScope::Loco(target) => {
            let run = cli::main::<App, Migrator>();
            match target {
                Some(target) => target.scope(run).await?,
                None => run.await?,
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

enum CommandScope {
    ConfigCheck(Option<String>, ConfigCheckTarget),
    ConfigCheckHelp,
    ConfigCheckRejected,
    TrustedClean,
    TrustedCleanHelp,
    TrustedCleanRejected,
    Loco(Option<ConfigCheckTarget>),
}

const REAP_TASK: &str = "miniapp_private_file_reap";

// 固定命令只允许出现在顶层，避免把 Loco 的环境值或任务参数解释成作业。
fn command_scope(mut args: Peekable<impl Iterator<Item = OsString>>) -> CommandScope {
    let mut environment = None;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else { break };
        match arg {
            "config-check" => return config_check_options(args, environment),
            "trusted-clean" => {
                return match (environment, args.next(), args.next()) {
                    (None, None, None) => CommandScope::TrustedClean,
                    (None, Some(flag), None) if flag == "--help" || flag == "-h" => {
                        CommandScope::TrustedCleanHelp
                    }
                    _ => CommandScope::TrustedCleanRejected,
                };
            }
            "help" => match (
                args.next().as_deref().and_then(|arg| arg.to_str()),
                args.next(),
            ) {
                (Some("config-check"), None) => return CommandScope::ConfigCheckHelp,
                (Some("trusted-clean"), None) if environment.is_none() => {
                    return CommandScope::TrustedCleanHelp;
                }
                (Some("trusted-clean"), _) => return CommandScope::TrustedCleanRejected,
                _ => break,
            },
            "start" | "s" => return CommandScope::Loco(Some(ConfigCheckTarget::Start)),
            "task" | "t" => return CommandScope::Loco(reap_target(args)),
            _ => match scoped_environment_arg(arg, &mut args) {
                Some(value) => environment = Some(value),
                None => break,
            },
        }
    }
    CommandScope::Loco(None)
}

fn reap_target(mut args: Peekable<impl Iterator<Item = OsString>>) -> Option<ConfigCheckTarget> {
    while let Some(arg) = args.next() {
        let arg = arg.to_str()?;
        if scoped_environment_arg(arg, &mut args).is_some() {
            continue;
        }
        if arg == "--" {
            return (args.next()?.as_os_str() == REAP_TASK)
                .then_some(ConfigCheckTarget::PrivateFileReap);
        }
        return (arg == REAP_TASK).then_some(ConfigCheckTarget::PrivateFileReap);
    }
    None
}

fn scoped_environment_arg(
    arg: &str,
    args: &mut Peekable<impl Iterator<Item = OsString>>,
) -> Option<String> {
    if matches!(arg, "-e" | "--environment") && args.next_if(|value| value == "-").is_some() {
        return Some("-".into());
    }
    environment_arg(arg, args)
}

fn config_check_options(
    mut args: Peekable<impl Iterator<Item = OsString>>,
    mut environment: Option<String>,
) -> CommandScope {
    let mut target = None;
    let mut help = false;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            return CommandScope::ConfigCheckRejected;
        };
        if matches!(arg, "-h" | "--help") {
            help = true;
        } else if let Some(value) = scoped_environment_arg(arg, &mut args) {
            if value.is_empty() {
                return CommandScope::ConfigCheckRejected;
            }
            environment = Some(value);
        } else {
            let value = if arg == "--target" {
                args.next().and_then(|value| value.into_string().ok())
            } else {
                arg.strip_prefix("--target=").map(str::to_owned)
            };
            if target.is_some() {
                return CommandScope::ConfigCheckRejected;
            }
            target = match value.as_deref() {
                Some("start") => Some(ConfigCheckTarget::Start),
                Some(REAP_TASK) => Some(ConfigCheckTarget::PrivateFileReap),
                _ => return CommandScope::ConfigCheckRejected,
            };
        }
    }
    if help {
        CommandScope::ConfigCheckHelp
    } else {
        CommandScope::ConfigCheck(environment, target.unwrap_or(ConfigCheckTarget::Start))
    }
}

async fn config_check(environment: Option<String>, target: ConfigCheckTarget) -> ExitCode {
    let environment = resolve_environment(environment);
    match target.scope(App::load_config(&environment)).await {
        Ok(_) => {
            println!("配置预检通过；未验证运行依赖。");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("配置预检失败：{error}");
            ExitCode::FAILURE
        }
    }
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
    let mut version = false;
    let mut invalid = false;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            return DoctorArgs::Rejected;
        };
        match arg {
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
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
        DoctorArgs::Check(environment)
    }
}

fn resolve_environment(environment: Option<String>) -> Environment {
    environment
        .unwrap_or_else(loco_rs::environment::resolve_from_env)
        .into()
}

async fn diagnose(environment: Option<String>) -> Result<bool, ()> {
    let environment = resolve_environment(environment);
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

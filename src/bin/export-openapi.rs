use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    path::Path,
};

use miniapp_hub::openapi::{ApiDoc, ServiceApiDoc};
use tempfile::NamedTempFile;
use utoipa::OpenApi;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let check = match args.next() {
        None => false,
        Some(arg) if arg == "--check" && args.next().is_none() => true,
        _ => return Err("用法：cargo api-docs [--check]".into()),
    };

    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/api");
    if !check {
        fs::create_dir_all(&directory)?;
    }
    if directory.join("openapi-controlled.json").try_exists()? {
        return Err("docs/api/openapi-controlled.json 已退役，请移除该文件。".into());
    }
    for (name, api) in [
        ("openapi.json", ApiDoc::openapi()),
        ("openapi-service.json", ServiceApiDoc::openapi()),
    ] {
        export(&directory, name, api, check)?;
    }
    Ok(())
}

fn export(
    directory: &Path,
    name: &str,
    api: utoipa::openapi::OpenApi,
    check: bool,
) -> Result<(), Box<dyn Error>> {
    let destination = directory.join(name);
    let mut document = api.to_pretty_json()?;
    document.push('\n');

    if check {
        let matches = match fs::read(&destination) {
            Ok(current) => current == document.as_bytes(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if !matches {
            return Err(
                format!("docs/api/{name} 缺失或已过期，请运行 cargo api-docs 重新生成。").into(),
            );
        }
        println!("docs/api/{name} 已同步。");
        return Ok(());
    }

    let mut output = NamedTempFile::new_in(directory)?;
    output.write_all(document.as_bytes())?;
    output.persist(destination)?;
    println!("已生成 docs/api/{name}。");
    Ok(())
}

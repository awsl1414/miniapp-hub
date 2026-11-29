use std::{
    env,
    error::Error,
    fs,
    io::{self, Write},
    path::Path,
};

use miniapp_hub::openapi::ApiDoc;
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
    let destination = directory.join("openapi.json");
    let mut document = ApiDoc::openapi().to_pretty_json()?;
    document.push('\n');

    if check {
        let matches = match fs::read(&destination) {
            Ok(current) => current == document.as_bytes(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if !matches {
            return Err("docs/api/openapi.json 已过期，请运行 cargo api-docs 重新生成。".into());
        }
        println!("docs/api/openapi.json 已同步。");
        return Ok(());
    }

    fs::create_dir_all(&directory)?;
    let mut output = NamedTempFile::new_in(directory)?;
    output.write_all(document.as_bytes())?;
    output.persist(destination)?;
    println!("已生成 docs/api/openapi.json。");
    Ok(())
}

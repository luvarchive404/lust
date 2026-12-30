//! obsc, the Lust project tool.

use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::{env, fs};

const USAGE: &str = "usage:
    obsc new <name>    start a new project
    obsc run           build and run the project in this folder";

const HELLO: &str = "lf main()\n    pour(\"Hello, World!\")\nend\n";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["new", name] => new(name),
        ["run"] => run(),
        _ => Err(USAGE.to_string()),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        process::exit(1);
    }
}

fn new(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if name.is_empty() || name.starts_with('-') || !name.chars().all(allowed) {
        return Err(format!("error: '{name}' can only use letters, digits, '_' and '-'"));
    }
    let folder = Path::new(name);
    if folder.exists() {
        return Err(format!("error: '{name}' already exists"));
    }
    let failed = |error| format!("error: could not create '{name}': {error}");
    fs::create_dir(folder).map_err(failed)?;
    fs::write(folder.join("main.lust"), HELLO).map_err(failed)?;
    fs::write(folder.join(".gitignore"), "*.exe\n*.obj\n*.asm\n").map_err(failed)?;
    println!("made {name}\n\nnext:\n    cd {name}\n    obsc run");
    Ok(())
}

fn run() -> Result<(), String> {
    if !Path::new("main.lust").is_file() {
        return Err("error: no main.lust here (start a project with 'obsc new <name>')".to_string());
    }
    finish(Command::new(compiler()?).arg("main.lust"))?;
    let folder = env::current_dir().map_err(|e| format!("error: {e}"))?;
    finish(&mut Command::new(folder.join("main.exe")))
}

/// The compiler is installed in the same folder as obsc.
fn compiler() -> Result<PathBuf, String> {
    let me = env::current_exe().map_err(|e| format!("error: {e}"))?;
    Ok(me.with_file_name(format!("lust{}", env::consts::EXE_SUFFIX)))
}

/// Runs a program and, if it fails, stops with the same exit code.
fn finish(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|error| format!("error: could not start {program}: {error}"))?;
    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

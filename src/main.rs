mod ast;
mod codegen;
mod hide;
mod lexer;
mod modules;
mod parser;
mod sema;
mod toolchain;

use std::path::Path;
use std::{env, fs, process};

fn main() {
    let Some(path) = env::args().nth(1) else {
        eprintln!("usage: lust <file.lust>");
        process::exit(1);
    };

    let (program, files) = match modules::load(Path::new(&path)) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("{message}");
            process::exit(1);
        }
    };

    match sema::check(&program) {
        Ok(()) => build(Path::new(&path), &codegen::generate(&program)),
        Err(error) => {
            let file = &files[error.file];
            let message = hide::readable(&error.message);
            match error.line {
                Some(line) => eprintln!("{file}:{line}: error: {message}"),
                None => eprintln!("{file}: error: {message}"),
            }
            process::exit(1);
        }
    }
}

/// Writes the assembly, then lets Microsoft's assembler and linker finish the job.
fn build(source: &Path, assembly: &str) {
    let asm = source.with_extension("asm");
    let obj = source.with_extension("obj");
    let exe = source.with_extension("exe");
    if let Err(error) = fs::write(&asm, assembly) {
        eprintln!("error: could not write {}: {error}", asm.display());
        process::exit(1);
    }

    let tools = toolchain::find();
    run(process::Command::new(&tools.ml64)
        .args(["/nologo", "/quiet", "/c"])
        .arg(format!("/Fo{}", obj.display()))
        .arg(&asm));
    run(process::Command::new(&tools.link)
        .args(["/nologo", "/subsystem:console", "/entry:lust_start"])
        .arg(format!("/out:{}", exe.display()))
        .arg(&obj)
        .arg(&tools.kernel32));

    println!("built {}", exe.display());
}

fn run(command: &mut process::Command) {
    let tool = command.get_program().to_string_lossy().into_owned();
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(_) => {
            eprintln!("error: {tool} failed");
            process::exit(1);
        }
        Err(error) => {
            eprintln!("error: could not start {tool}: {error}");
            eprintln!("hint: install Visual Studio or its Build Tools with the C++ workload");
            process::exit(1);
        }
    }
}

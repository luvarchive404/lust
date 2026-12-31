//! Reads the file being built and every file it names with `use`.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::ast::Program;
use crate::{hide, lexer, parser};

/// One program made of all the files, plus their paths for error messages.
/// `use name` means `name.lust`, and `use folder/name` means `folder/name.lust`.
/// Both start from the folder of the file being built.
pub fn load(root: &Path) -> Result<(Program, Vec<String>), String> {
    let folder = root.parent().unwrap_or(Path::new(""));
    let mut program = read(root).map_err(|error| error.unwrap_or_else(|reason| {
        format!("error: could not read {}: {reason}", root.display())
    }))?;
    hide::apply(&mut program, 0);
    let mut files = vec![root.display().to_string()];
    // Each file is read once, so two files can safely use each other.
    let mut seen = HashSet::new();
    if let Some(stem) = root.file_stem() {
        seen.insert(stem.to_string_lossy().to_lowercase());
    }

    // Each entry is a module, and where it was asked for.
    let mut waiting: Vec<(String, String)> = wanted(&program, &files[0]);
    let mut next = 0;
    while next < waiting.len() {
        let (name, asked_at) = waiting[next].clone();
        next += 1;
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let path = folder.join(format!("{name}.lust"));
        let mut module = read(&path).map_err(|error| error.unwrap_or_else(|reason| {
            format!("{asked_at}: error: can't use '{name}', could not read {}: {reason}", path.display())
        }))?;
        let file = files.len();
        files.push(path.display().to_string());
        hide::apply(&mut module, file);
        waiting.extend(wanted(&module, &files[file]));
        module.forms.iter_mut().for_each(|form| form.file = file);
        module.functions.iter_mut().for_each(|function| function.file = file);
        program.forms.append(&mut module.forms);
        program.functions.append(&mut module.functions);
    }
    Ok((program, files))
}

fn wanted(program: &Program, file: &str) -> Vec<(String, String)> {
    program.uses.iter().map(|(name, line)| (name.clone(), format!("{file}:{line}"))).collect()
}

/// `Err(Ok(_))` is a mistake in the code, `Err(Err(_))` a file that won't open.
fn read(path: &Path) -> Result<Program, Result<String, std::io::Error>> {
    let source = fs::read_to_string(path).map_err(Err)?;
    let at = |line: usize, col: usize, message: &str| {
        Ok(format!("{}:{line}:{col}: error: {message}", path.display()))
    };
    // Some editors start a UTF-8 file with an invisible mark.
    let tokens = lexer::lex(source.trim_start_matches('\u{feff}'))
        .map_err(|e| at(e.line, e.col, &e.message))?;
    parser::parse(tokens).map_err(|e| at(e.line, e.col, &e.message))
}

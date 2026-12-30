mod ast;
mod lexer;
mod parser;
mod sema;

use std::{env, fs, process};

fn main() {
    let Some(path) = env::args().nth(1) else {
        eprintln!("usage: lust <file.lust>");
        process::exit(1);
    };

    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("error: could not read {path}: {error}");
            process::exit(1);
        }
    };

    let tokens = match lexer::lex(&source) {
        Ok(tokens) => tokens,
        Err(error) => {
            eprintln!("{path}:{}:{}: error: {}", error.line, error.col, error.message);
            process::exit(1);
        }
    };

    match parser::parse(tokens) {
        Ok(program) => match sema::check(&program) {
            Ok(()) => println!("{path}: all good"),
            Err(message) => {
                eprintln!("{path}: error: {message}");
                process::exit(1);
            }
        },
        Err(error) => {
            eprintln!("{path}:{}:{}: error: {}", error.line, error.col, error.message);
            process::exit(1);
        }
    }
}

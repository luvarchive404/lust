mod lexer;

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

    match lexer::lex(&source) {
        Ok(tokens) => {
            for token in tokens {
                println!("{}:{}  {:?}", token.line, token.col, token.kind);
            }
        }
        Err(error) => {
            eprintln!("{path}:{}:{}: error: {}", error.line, error.col, error.message);
            process::exit(1);
        }
    }
}

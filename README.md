<p align="center"><img src="lust-wordmark.png" width="430" alt="Lust logo"></p>

**lust** is a new general-purpose systems programming language. Its compiler is written in Rust from scratch, with no LLVM or compiler frameworks, and builds native Windows executables.

*Simple to write. Powerful to use. Elegant by design.*

> **Status: early.** Small programs compile and run on x86-64 Windows. Many features are still missing.

## A taste

```
lf add(a: int, b: int) -> int
    give a + b
end

lf main()
    shift total = 0
    each i in 1 to 10    -- includes 10
        total = add(total, i)
    end

    when total > 50
        pour("big W")
    otherwise
        pour(total)
    end
end
```

## The basics

| Write | Meaning |
|---|---|
| `lf` | define a function |
| `give` | return a value |
| `pour` | print |
| `keep` / `shift` | immutable / mutable variable |
| `when` / `orwhen` / `otherwise` | if / else if / else |
| `each i in 1 to 10` | loop over a range, both ends included |
| `while` | loop while a condition holds |
| `end` | close a block |
| `--` | comment |

Types are `int`, `str` and `bool`. Logic uses `and`, `or`, `not`. A function's return type follows `->`.

Programs stop with an error on number overflow or division by zero.

## Build and run

You need Windows (x86-64), [Rust](https://rustup.rs), and Visual Studio or its Build Tools with the C++ workload.

Open **x64 Native Tools Command Prompt for VS** (a normal prompt can't find `ml64`), then from the project folder:

```
cargo run -- hello.lust
hello.exe
```

Run the compiler's tests with `cargo test`.

## obsc, the project tool

Install `lust` and `obsc` once, from the Lust folder:

```
cargo install --path .
```

Then, from any folder in the x64 Native Tools prompt:

```
obsc new myapp
cd myapp
obsc run
```

## Not there yet

- Joining strings and reading input
- Lists, structs and modules

## Roadmap

- [x] Lexer, parser and AST
- [x] Semantic analysis
- [x] Code generation and first native executable
- [x] Functions, loops and printing
- [x] Line numbers in errors
- [x] Code generation tests
- [x] `obsc`, the project tool (`obsc new`, `obsc run`)
- [ ] Strings, input, lists, structs
- [ ] `pools` memory model
- [ ] Language specification v0.1
- [ ] `drops` (packages), much later

## Contributing

The design is still changing. Open an issue to discuss ideas.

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
| `consume()` | read a line of input |
| `number(text)` | turn text into an `int` |
| `[1, 2, 3]` | a list |
| `form` | group values under one name |
| `put(list, x)` | add to the end of a list |
| `count(list)` | how many items |
| `take(list, 2)` | remove the 2nd item and get it back |
| `text(number)` | turn an `int` into text |
| `count(word)` / `word[1]` | how many characters / the first one |
| `random(1, 6)` | a random `int`, both ends included |
| `break` / `continue` | leave a loop / skip to its next round |
| `list[1]` | the first item |
| `keep` / `shift` | immutable / mutable variable |
| `when` / `orwhen` / `otherwise` | if / else if / else |
| `each i in 1 to 10` | loop over a range, both ends included |
| `while` | loop while a condition holds |
| `end` | close a block |
| `--` | comment |

Types are `int`, `str` and `bool`. Logic uses `and`, `or`, `not`. A function's return type follows `->`. `+` adds numbers and joins strings.

Programs stop with an error on number overflow or division by zero.

## Talking to it

```
lf main()
    pour("what's your name?")
    keep name = consume()
    pour("hi " + name)

    pour("how old are you?")
    keep age = number(consume(), 0)    -- 0 if it isn't a number
    pour(age + 1)
end
```

Without a fallback, `number(text)` stops the program if the text isn't a number.

## Lists

```
lf main()
    shift names = ["Ana", "Bo"]
    put(names, "Cy")
    pour(names[1])          -- Ana
    pour(count(names))      -- 3

    each name in names
        pour(name)
    end

    keep gone = take(names, 2)    -- removes Bo
    pour(gone)                    -- Bo
    pour(names[2])                -- Cy
end
```

Positions start at 1. A list can hold anything, even other lists or forms, and its type is written `[str]`. Every variable has its own list, so changing one never changes another. An empty list needs its type: `shift scores: [int] = []`.

## Forms

A `form` groups values under one name (other languages call it a struct).

```
form Player
    name: str
    hp: int
end

lf main()
    shift p = Player("Ana", 100)    -- values go in field order
    p.hp = p.hp - 10
    pour(p.name)    -- Ana
    pour(p.hp)      -- 90
end
```

Fields can be any type, including lists and other forms, but a form can't contain itself. Every variable has its own form, and only a `shift` one can change. Functions can take and give forms.

## Nesting

```
form Player
    name: str
    bag: [str]
end

lf main()
    shift team = [Player("Ana", [])]
    put(team, Player("Bo", ["map"]))
    put(team[1].bag, "key")
    team[2].name = "Cy"
    pour(team[1].bag[1])    -- key

    shift grid = [[0, 0], [0, 0]]
    grid[2][1] = 5
end
```

Copies go all the way down, so changing one variable never changes another.

## Modules

Split a program across files. `use maths` brings in everything from `maths.lust`, which sits in the same folder as the file you build.

Files can also live in folders: `use tools/maths` reads `maths.lust` inside `tools`. The path always starts from the folder of the file you build, even when the `use` is written in a file that is itself inside a folder.

```
-- maths.lust
lf double(n: int) -> int
    give n * 2
end
```

```
-- main.lust
use maths

lf main()
    pour(double(21))    -- 42
end
```

Files share their names, so two functions or forms can't be called the same thing, unless they are hidden. Put `hide` before `lf` or `form` to keep it inside its own file:

```
hide lf helper() -> int
    give 7
end
```

## Pools

Everything made inside a `pool` is freed at its `end`.

```
lf main()
    shift names: [str] = []

    each i in 1 to 3
        pool
            keep line = consume()
            put(names, line)    -- saved outside, so it is copied out
        end                     -- everything else is gone
    end

    pour(count(names))
end
```

Anything saved to a variable from outside the pool, or given back with `give`, is copied out first, so it is safe to use afterwards. Without a `pool`, memory is freed when the program ends.

## Build and run

You need Windows (x86-64), [Rust](https://rustup.rs), and Visual Studio or its Build Tools with the C++ workload.

The compiler finds these tools itself, so any terminal works. From the project folder:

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

Then, from any folder:

```
obsc new myapp
cd myapp
obsc run
```

## Roadmap

- [x] Lexer, parser and AST
- [x] Semantic analysis
- [x] Code generation and first native executable
- [x] Functions, loops and printing
- [x] Line numbers in errors
- [x] Code generation tests
- [x] `obsc`, the project tool (`obsc new`, `obsc run`)
- [x] String joining, input and text to number
- [x] Lists
- [x] Forms (structs)
- [x] `pools` memory model (first version)
- [x] [Language specification v0.1](SPEC.md)
- [ ] Core features: `float`, more math, enums and matching, maps, error handling
- [ ] Calling C and Windows libraries, files, passing functions around
- [ ] First window and 2D games
- [ ] Better memory, faster code, better error messages
- [ ] UI library for apps
- [ ] 3D games
- [ ] `drops` (packages), editor support, docs and installer

The roadmap is a direction, not a promise, and may change.

## Contributing

The design is still changing. Open an issue to discuss ideas.

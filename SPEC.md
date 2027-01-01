# Lust Language Specification v0.1

*Simple to write. Powerful to use. Elegant by design.*

**Part 1** describes what the compiler does today. **Part 2** is the design for what comes next and does **not** work yet.

## Design rules

Every new feature must pass these:

1. **One obvious way.** No two features for the same job.
2. **Words over symbols** when a word reads better.
3. **No surprises.** Values never change behind your back, and mistakes are reported, not ignored.
4. **Nothing to clean up by hand.** No manual `free`.
5. **Small.** If it can be a library, it is not a keyword.

---

# Part 1: the language today

## 1. Source files

- A program is one or more `.lust` files, encoded in UTF-8.
- One statement per line. There are no semicolons.
- Inside `( )` and `[ ]`, line breaks are ignored.
- `--` starts a comment that runs to the end of the line.
- Names use English letters, digits and `_`, and cannot start with a digit. They are case sensitive.
- Blocks close with `end`. Indentation is for readers only.

Keywords:

```
lf form use hide pool keep shift when orwhen otherwise while
each in to give end break continue and or not true false
```

## 2. Program structure

At the top level a file holds only `use`, `form` and `lf`. A program starts at `lf main()`, which takes nothing and gives nothing.

```
lf main()
    pour("hello")
end
```

Functions and forms can be used before they are written.

## 3. Types

| Type | Values |
|---|---|
| `int` | whole numbers, 64-bit signed |
| `str` | text, cannot be changed in place |
| `bool` | `true`, `false` |
| `[T]` | a list of `T` |
| a form name | a group of named values |

Types never convert by themselves. There is no `null`.

Text literals use double quotes, with the escapes `\n`, `\t`, `\"` and `\\`.

## 4. Variables

```
keep name = "Ana"           -- cannot change
shift score = 0             -- can change
shift items: [str] = []     -- written type
```

- The type is worked out from the value. An empty list needs it written.
- A variable lives until the `end` of its block.
- A name cannot be declared twice in one block. An inner block may reuse an outer name.
- Function inputs and loop variables cannot change.

**Every variable owns its value.** Assigning or passing a list or form behaves as a full copy, all the way down.

## 5. Expressions

From loosest to tightest:

| Operators | Work on |
|---|---|
| `or` | `bool` |
| `and` | `bool` |
| `not` | `bool` |
| `==` `!=` | two `int`, `str` or `bool` |
| `<` `<=` `>` `>=` | `int` |
| `+` `-` | `int`, and `+` also joins `str` |
| `*` `/` `%` | `int` |
| `-x` | `int` |
| `x[i]` `x.field` `f()` | |

- Comparisons cannot be chained. Write `a < b and b < c`.
- `and` and `or` skip the right side when the left side decides.
- `/` drops the fraction, toward zero. `%` takes the sign of the left number.
- Lists and forms cannot be compared with operators.

## 6. Statements

### Choosing

```
when hp > 50
    pour("fine")
orwhen hp > 0
    pour("hurt")
otherwise
    pour("gone")
end
```

### Loops

```
while hp > 0
    hp = hp - 1
end

each i in 1 to 10       -- includes 10
    pour(i)
end

each name in names
    pour(name)
end
```

- The two ends of a range are worked out once. If the first is bigger, the loop does not run.
- Looping over a list walks a copy, so changing the list inside the loop is safe.
- `break` leaves the nearest loop. `continue` skips to its next round.

## 7. Functions

```
lf add(a: int, b: int) -> int
    give a + b
end
```

- Input types are always written.
- `->` names the result type. A function with one must `give` on every path. A loop does not count as a path that gives.
- A function without `->` may use a bare `give` to leave early.

## 8. Lists

Positions start at 1.

```
shift names = ["Ana", "Bo"]
put(names, "Cy")
names[1] = "Ada"
keep gone = take(names, 2)    -- removes and gives "Bo"
```

Only a `shift` list can change.

## 9. Forms

```
form Player
    name: str
    hp: int
end

lf main()
    shift p = Player("Ana", 100)    -- in field order
    p.hp = p.hp - 10
    pour(p.hp)
end
```

A form needs at least one field and cannot contain itself, directly or through other forms or lists.

## 10. Built-in functions

| Call | Does |
|---|---|
| `pour(x)` | prints one `int`, `str` or `bool`, then a new line |
| `consume()` | reads one line, gives `""` when there is no more input |
| `number(s)` | `str` to `int`, stops the program if it is not a number |
| `number(s, fallback)` | same, but gives `fallback` instead of stopping |
| `text(n)` | `int` to `str` |
| `count(x)` | items in a list, or characters in a `str` |
| `word[i]` | the character at position `i` |
| `put(list, x)` | adds to the end |
| `take(list, i)` | removes item `i` and gives it |
| `random(low, high)` | a random `int`, both ends included (not for passwords) |

`number` allows spaces or tabs around the digits and a leading `-`. Built-in names cannot be used for your own functions or forms.

## 11. Modules

```
use maths           -- maths.lust
use tools/maths     -- tools/maths.lust
```

- Paths start from the folder of the file being built.
- Each file is read once, so two files may use each other.
- All files share their names. `hide lf` and `hide form` keep a name inside its own file.

## 12. Memory

```
pool
    keep line = consume()
    put(names, line)    -- saved outside, so copied out
end                     -- everything else is freed
```

- Everything made inside a `pool` is freed at its `end`, including when you leave through `give`, `break` or `continue`.
- Values saved to an outer variable, or given back, are copied out first.
- Without a `pool`, memory lasts until the program ends.
- Known limit: replacing an outer value does not free the old one until its own pool or the program ends.

## 13. Errors

**Compile errors** name the file and line, and no program is built.

**Runtime errors** print a message starting with `lust:` and stop with exit code 1: number overflow, division by zero, out of memory, not a number, no item at that position, and a `random` range in the wrong order.

Very deep recursion is not checked yet and crashes the program.

---

# Part 2: planned design (not working yet)

These are decisions, but they can still change while being built.

## v0.2: numbers and shortcuts

```
keep speed = 2.5            -- float, 64-bit
keep x = 5 + speed          -- int joins float, gives 7.5
keep n = round(x)           -- float to int is always asked for
shift score = 0
score += 10                 -- also -= *= /=
```

Also `floor(x)`, `float(s, fallback)`, and `sqrt`, `sin`, `cos` in a `maths` library.

## v0.3: choices and maps

```
choice Shape
    Circle(radius: float)
    Square(side: float)
end

check shape
is Circle(r)
    pour(3.14159 * r * r)
is Square(s)
    pour(s * s)
end
```

`check` must cover every choice, or have `otherwise`.

```
shift ages = ["Ana": 20]    -- type [str: int]
ages["Bo"] = 22
when has(ages, "Bo")
    pour(ages["Bo"])
end
```

## v0.4: missing values and files

A `?` after a type means there might be nothing there. You must say what happens then.

```
keep first = find(names, "Ana") otherwise 0

keep data = read_file("save.txt") otherwise ""
write_file("save.txt", data)
```

There are no exceptions and no `null`.

## v0.5: the outside world

```
outside "raylib.dll"
    lf InitWindow(width: i32, height: i32, title: str)
    lf CloseWindow()
end
```

Sized types such as `i32` and `f32` exist for talking to C libraries. Functions can also be passed as values, written `lf(int) -> int`.

## v0.6 and later: apps and games

Windows, drawing, input, sound, UI and 3D arrive as **libraries** built on `outside`, not as new keywords. A game frees each frame's memory with a `pool`:

```
while running()
    pool
        update()
        draw()
    end
end
```

Then `drops` (packages).

## Left out on purpose

Classes and inheritance, exceptions, `null`, manual memory freeing, semicolons, and macros.

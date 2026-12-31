//! Builds real programs with the compiler, runs them and checks what they print.
//! Needs Visual Studio's C++ tools and a Windows SDK.
#![cfg(windows)]

use std::io::Write;
use std::process::{Command, Stdio};
use std::{env, fs, process};

/// Returns what the program printed and its exit code.
fn run(name: &str, source: &str) -> (String, i32) {
    run_with_input(name, source, "")
}

fn run_with_input(name: &str, source: &str, input: &str) -> (String, i32) {
    let folder = env::temp_dir().join(format!("lust-test-{}-{name}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("test.lust");
    fs::write(&file, source).unwrap();

    let built = Command::new(env!("CARGO_BIN_EXE_lust")).arg(&file).output().unwrap();
    assert!(
        built.status.success(),
        "did not build:\n{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    let mut child = Command::new(folder.join("test.exe"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Dropping the pipe afterwards tells the program there is no more input.
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let ran = child.wait_with_output().unwrap();
    let _ = fs::remove_dir_all(&folder);
    (String::from_utf8(ran.stdout).unwrap(), ran.status.code().unwrap())
}

fn prints(name: &str, source: &str, expected: &[&str]) {
    let (output, code) = run(name, source);
    assert_eq!(output.lines().collect::<Vec<_>>(), expected);
    assert_eq!(code, 0);
}

#[test]
fn math_and_precedence() {
    prints(
        "math",
        "lf main()\n pour(2 + 3 * 4)\n pour((2 + 3) * 4)\n pour(10 - 4 - 3)\n pour(-7 / 2)\n pour(-7 % 2)\nend",
        &["14", "20", "3", "-3", "-1"],
    );
}

#[test]
fn printing_each_type() {
    prints(
        "types",
        "lf main()\n pour(\"hi\")\n pour(\"\")\n pour(true)\n pour(1 > 2)\n pour(0)\n pour(-9223372036854775807 - 1)\nend",
        &["hi", "", "true", "false", "0", "-9223372036854775808"],
    );
}

#[test]
fn branches() {
    prints(
        "branches",
        "lf size(n: int) -> str\n when n < 10\n  give \"small\"\n orwhen n < 100\n  give \"medium\"\n otherwise\n  give \"big\"\n end\nend\n\
         lf main()\n pour(size(1))\n pour(size(50))\n pour(size(500))\nend",
        &["small", "medium", "big"],
    );
}

#[test]
fn loops() {
    prints(
        "loops",
        "lf main()\n shift n = 3\n while n > 0\n  pour(n)\n  n = n - 1\n end\n\
         each i in 1 to 3\n  pour(i)\n end\n each i in 5 to 1\n  pour(i)\n end\n\
         each i in 9223372036854775806 to 9223372036854775807\n  pour(i)\n end\nend",
        &["3", "2", "1", "1", "2", "3", "9223372036854775806", "9223372036854775807"],
    );
}

#[test]
fn recursion_and_many_arguments() {
    prints(
        "calls",
        "lf fact(n: int) -> int\n when n <= 1\n  give 1\n end\n give n * fact(n - 1)\nend\n\
         lf six(a: int, b: int, c: int, d: int, e: int, f: int) -> int\n give a * 100000 + b * 10000 + c * 1000 + d * 100 + e * 10 + f\nend\n\
         lf main()\n pour(fact(10))\n pour(six(1, 2, 3, 4, 5, fact(3)))\nend",
        &["3628800", "123456"],
    );
}

#[test]
fn and_or_skip_the_right_side() {
    prints(
        "logic",
        "lf loud() -> bool\n pour(\"ran\")\n give true\nend\n\
         lf main()\n pour(false and loud())\n pour(true or loud())\n pour(true and loud())\n pour(not true)\nend",
        &["false", "true", "ran", "true", "false"],
    );
}

#[test]
fn comparing_strings() {
    prints(
        "strings",
        "lf main()\n pour(\"abc\" == \"abc\")\n pour(\"abc\" == \"abd\")\n pour(\"abc\" != \"ab\")\nend",
        &["true", "false", "true"],
    );
}

#[test]
fn overflow_stops_the_program() {
    for (name, sum) in [
        ("add", "big + 1"),
        ("mul", "big * 2"),
        ("sub", "-big - 2"),
        ("div", "(-big - 1) / -1"),
    ] {
        let source = format!("lf main()\n keep big = 9223372036854775807\n pour({sum})\n pour(1)\nend");
        let (output, code) = run(name, &source);
        assert_eq!(output.trim_end(), "lust: number overflow", "{sum}");
        assert_eq!(code, 1, "{sum}");
    }
}

#[test]
fn dividing_by_zero_stops_the_program() {
    for (name, sum) in [("slash", "1 / zero"), ("percent", "1 % zero")] {
        let source = format!("lf main()\n keep zero = 0\n pour({sum})\n pour(1)\nend");
        let (output, code) = run(name, &source);
        assert_eq!(output.trim_end(), "lust: divided by zero", "{sum}");
        assert_eq!(code, 1, "{sum}");
    }
}

#[test]
fn joining_strings() {
    prints(
        "join",
        "lf shout(s: str) -> str\n give s + \"!\"\nend\n\
         lf main()\n pour(\"a\" + \"b\" + \"c\")\n pour(\"\" + \"\")\n pour(shout(shout(\"hey\")))\n\
         shift s = \"\"\n each i in 1 to 100\n  s = s + \"x\"\n end\n pour(s)\n pour(\"ab\" + \"c\" == \"abc\")\nend",
        &["abc", "", "hey!!", &"x".repeat(100), "true"],
    );
}

#[test]
fn consume_reads_one_line_at_a_time() {
    // Longer than the first block of memory, so it has to grow.
    let long = "y".repeat(1000);
    let input = format!("Ana\r\nBo\n\n{long}\nlast");
    let source = "lf main()\n keep a = consume()\n keep b = consume()\n pour(\"hi \" + a + \" and \" + b)\n\
                  pour(consume() == \"\")\n pour(consume())\n pour(consume())\n pour(consume() == \"\")\nend";
    let (output, code) = run_with_input("consume", source, &input);
    assert_eq!(output.lines().collect::<Vec<_>>(), ["hi Ana and Bo", "true", &long, "last", "true"]);
    assert_eq!(code, 0);
}

#[test]
fn text_in_any_language() {
    let source = "\u{feff}lf main()\n pour(\"Salam سلام 👋\")\n pour(\"hi \" + consume())\nend";
    let (output, code) = run_with_input("unicode", source, "José 日本 🎉\r\n");
    assert_eq!(output.lines().collect::<Vec<_>>(), ["Salam سلام 👋", "hi José 日本 🎉"]);
    assert_eq!(code, 0);
}

#[test]
fn text_to_number() {
    let cases = [
        ("0", "0"), ("42", "42"), ("-7", "-7"), ("  12 \t", "12"), ("007", "7"),
        ("9223372036854775807", "9223372036854775807"),
        ("-9223372036854775808", "-9223372036854775808"),
        // not numbers, so the fallback comes back
        ("", "-1"), (" ", "-1"), ("-", "-1"), ("abc", "-1"), ("12a", "-1"), ("1 2", "-1"),
        ("+5", "-1"), ("--5", "-1"), ("1.5", "-1"),
        ("9223372036854775808", "-1"), ("-9223372036854775809", "-1"),
        ("99999999999999999999", "-1"),
    ];
    let mut source = String::from("lf main()\n");
    for (text, _) in cases {
        source += &format!(" pour(number(\"{text}\", -1))\n");
    }
    // without a fallback, a good number works and the result can be used
    source += " pour(number(\"41\") + 1)\nend";
    let mut expected: Vec<&str> = cases.iter().map(|(_, result)| *result).collect();
    expected.push("42");
    prints("number", &source, &expected);
}

#[test]
fn bad_number_without_fallback_stops_the_program() {
    let source = "lf main()\n pour(number(consume()))\n pour(1)\nend";
    let (output, code) = run_with_input("badnumber", source, "abc\n");
    assert_eq!(output.trim_end(), "lust: not a number");
    assert_eq!(code, 1);
}

#[test]
fn lists() {
    prints(
        "lists",
        "lf main()\n shift names = [\"Ana\", \"Bo\"]\n put(names, \"Cy\")\n pour(names[1])\n pour(count(names))\n\
         names[2] = names[3] + \"!\"\n each name in names\n  pour(name)\n end\nend",
        &["Ana", "3", "Ana", "Cy!", "Cy"],
    );
}

#[test]
fn lists_grow() {
    prints(
        "grow",
        "lf main()\n shift x: [int] = []\n each i in 1 to 1000\n  put(x, i * 2)\n end\n\
         pour(count(x))\n pour(x[1])\n pour(x[1000])\n shift total = 0\n each n in x\n  total = total + n\n end\n pour(total)\nend",
        &["1000", "2", "2000", "1001000"],
    );
}

#[test]
fn every_variable_has_its_own_list() {
    prints(
        "copies",
        "lf first(x: [int]) -> int\n shift mine = x\n mine[1] = 99\n give x[1]\nend\n\
         lf same(x: [int]) -> [int]\n give x\nend\n\
         lf main()\n shift a = [1, 2]\n keep b = a\n shift c = same(a)\n a[1] = 5\n put(c, 3)\n\
         pour(b[1])\n pour(count(a))\n pour(c[1])\n pour(first(a))\n pour(a[1])\n\
         a = c\n put(a, 4)\n pour(count(c))\n\
         each n in a\n  put(a, n)\n end\n pour(count(a))\n pour(count(same([])))\nend",
        &["1", "2", "1", "5", "5", "3", "8", "0"],
    );
}

#[test]
fn a_position_outside_the_list_stops_the_program() {
    for (name, body) in [
        ("zero", "pour(x[0])"),
        ("past", "pour(x[3])"),
        ("negative", "pour(x[-9223372036854775807 - 1])"),
        ("write", "x[3] = 1"),
    ] {
        let source = format!("lf main()\n shift x = [1, 2]\n {body}\n pour(1)\nend");
        let (output, code) = run(name, &source);
        assert_eq!(output.trim_end(), "lust: no item at that position", "{body}");
        assert_eq!(code, 1, "{body}");
    }
}

#[test]
fn numbers_become_text() {
    prints(
        "text",
        "lf main()\n pour(\"score: \" + text(5))\n pour(text(0) + text(-42))\n pour(text(-9223372036854775807 - 1))\nend",
        &["score: 5", "0-42", "-9223372036854775808"],
    );
}

#[test]
fn length_and_characters() {
    prints(
        "chars",
        "lf main()\n keep s = \"a\u{e9}\u{65e5}\u{1f44b}\"\n pour(count(s))\n pour(count(\"\"))\n\
         each i in 1 to count(s)\n  pour(s[i])\n end\nend",
        &["4", "0", "a", "\u{e9}", "\u{65e5}", "\u{1f44b}"],
    );
}

#[test]
fn a_position_outside_the_text_stops_the_program() {
    for (name, body) in [("strzero", "pour(\"ab\"[0])"), ("strpast", "pour(\"ab\"[3])")] {
        let source = format!("lf main()\n {body}\nend");
        let (output, code) = run(name, &source);
        assert_eq!(output.trim_end(), "lust: no item at that position", "{body}");
        assert_eq!(code, 1, "{body}");
    }
}

#[test]
fn random_stays_in_range() {
    prints(
        "random",
        "lf main()\n shift seen = [false, false, false]\n each i in 1 to 1000\n  keep n = random(-1, 1)\n  seen[n + 2] = true\n end\n\
         each s in seen\n  pour(s)\n end\n pour(random(7, 7))\nend",
        &["true", "true", "true", "7"],
    );
    let (output, code) = run("badrange", "lf main()\n pour(random(2, 1))\nend");
    assert_eq!(output.trim_end(), "lust: random needs the lowest number first");
    assert_eq!(code, 1);
}

#[test]
fn break_and_continue() {
    prints(
        "jumps",
        "lf main()\n each i in 1 to 9\n  when i == 2\n   continue\n  orwhen i == 4\n   break\n  end\n  pour(i)\n end\n\
         shift n = 0\n while true\n  n = n + 1\n  when n < 3\n   continue\n  end\n  break\n end\n pour(n)\n\
         each x in [1, 2, 3]\n  each y in [1, 2, 3]\n   when y == 2\n    break\n   end\n   when x == 2\n    continue\n   end\n   pour(x * 10 + y)\n  end\n end\nend",
        &["1", "3", "3", "11", "31"],
    );
}

#[test]
fn forms_hold_fields_and_copy() {
    prints(
        "forms",
        "form Player\n name: str\n hp: int\n alive: bool\nend\nlf hurt(p: Player) -> Player\n shift q = p\n q.hp = q.hp - 10\n give q\nend\nlf main()\n keep a = Player(\"Ana\", 100, true)\n keep b = hurt(a)\n pour(a.hp)\n pour(b.hp)\n pour(b.name)\n pour(b.alive)\nend",
        &["100", "90", "Ana", "true"],
    );
}

#[test]
fn take_removes_and_gives_back_an_item() {
    prints(
        "take",
        "lf main()\n shift x = [\"a\", \"b\", \"c\", \"d\", \"e\"]\n keep copy = x\n\
         pour(take(x, 2))\n pour(take(x, count(x)))\n take(x, 1)\n\
         each s in x\n  pour(s)\n end\n pour(count(copy))\n put(x, \"z\")\n pour(x[3])\nend",
        &["b", "e", "c", "d", "5", "z"],
    );
}

#[test]
fn taking_from_outside_the_list_stops_the_program() {
    let (output, code) = run("take_past", "lf main()\n shift x: [int] = []\n take(x, 1)\nend");
    assert_eq!(output.trim_end(), "lust: no item at that position");
    assert_eq!(code, 1);
}

#[test]
fn lists_of_lists() {
    prints(
        "grid",
        "lf main()\n shift row = [1, 2]\n shift g = [row, []]\n row[1] = 9\n keep old = g\n\
         g[1][2] = 7\n put(g[2], 3)\n put(g, row)\n g[3][1] = 5\n\
         pour(g[1][1])\n pour(g[1][2])\n pour(g[2][1])\n pour(row[1])\n pour(old[1][2])\n pour(count(old[2]))\n\
         pour(take(g[1], 1))\n pour(count(g[1]))\n keep gone = take(g, 1)\n pour(gone[1])\n pour(count(g))\n\
         each r in g\n  put(g[1], 0)\n  pour(count(r))\n end\nend",
        &["1", "7", "3", "9", "2", "0", "1", "1", "7", "2", "1", "2"],
    );
}

#[test]
fn forms_inside_lists_and_forms() {
    prints(
        "nest",
        "form Team\n name: str\n players: [Player]\nend\n\
         form Player\n name: str\n bag: [str]\nend\n\
         lf main()\n shift p = Player(\"Ana\", [])\n shift t = Team(\"A\", [p])\n\
         put(t.players, Player(\"Bo\", [\"map\"]))\n put(t.players[1].bag, \"key\")\n\
         keep saved = t\n t.players[2].bag[1] = \"rope\"\n t.players[1].name = \"Cy\"\n\
         shift q = t.players[1]\n q.name = \"Di\"\n\
         pour(count(p.bag))\n pour(t.players[1].name)\n pour(t.players[1].bag[1])\n\
         pour(t.players[2].bag[1])\n pour(saved.players[2].bag[1])\n pour(saved.players[1].name)\n\
         p.name = \"Ed\"\n t.players[2] = p\n put(p.bag, \"x\")\n pour(count(t.players[2].bag))\nend",
        &["0", "Cy", "key", "rope", "map", "Ana", "0"],
    );
}

/// Puts a module next to where `run(name, ..)` writes its program.
fn module(name: &str, file: &str, source: &str) {
    let folder = env::temp_dir().join(format!("lust-test-{}-{name}", process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(file), source).unwrap();
}

#[test]
fn modules_share_functions_and_forms() {
    module("modules", "player.lust", "use maths\nform Player\n hp: int\nend\n\
        lf hurt(p: Player) -> Player\n shift q = p\n q.hp = minus(q.hp, 10)\n give q\nend\n");
    module("modules", "maths.lust", "use player\nlf minus(a: int, b: int) -> int\n give a - b\nend\n");
    prints(
        "modules",
        "use player\nuse maths\nlf main()\n keep p = hurt(Player(100))\n pour(p.hp)\n pour(minus(5, 3))\nend",
        &["90", "2"],
    );
}

#[test]
fn module_mistakes_name_the_right_file() {
    module("mistake", "broken.lust", "lf oops()\n pour(nope)\nend\n");
    let folder = env::temp_dir().join(format!("lust-test-{}-mistake", process::id()));
    for (source, expected) in [
        ("use broken\nlf main()\nend", "broken.lust:2: error:"),
        ("use ghost\nlf main()\nend", "can't use 'ghost'"),
    ] {
        fs::write(folder.join("test.lust"), source).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_lust")).arg(folder.join("test.lust")).output().unwrap();
        let errors = String::from_utf8_lossy(&built.stderr);
        assert!(!built.status.success() && errors.contains(expected), "{errors}");
    }
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn hidden_names_stay_in_their_file() {
    module("hidden", "one.lust", "hide form Box\n n: int\nend\nhide lf secret() -> int\n keep b: [Box] = [Box(1)]\n give b[1].n\nend\nlf first() -> int\n give secret()\nend\n");
    module("hidden", "two.lust", "hide lf secret() -> int\n give 2\nend\nlf second() -> int\n give secret()\nend\n");
    prints(
        "hidden",
        "use one\nuse two\nlf main()\n pour(first())\n pour(second())\nend",
        &["1", "2"],
    );
}

#[test]
fn a_hidden_name_cannot_be_used_from_outside() {
    module("outside", "one.lust", "hide lf secret()\nend\n");
    let folder = env::temp_dir().join(format!("lust-test-{}-outside", process::id()));
    fs::write(folder.join("test.lust"), "use one\nlf main()\n secret()\nend").unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_lust")).arg(folder.join("test.lust")).output().unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(!built.status.success() && errors.contains("no lf called 'secret'"), "{errors}");
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn values_saved_outside_a_pool_survive_it() {
    prints(
        "pool_out",
        "form Item\n name: str\n tags: [str]\nend\n\
         lf main()\n shift last = \"\"\n shift names: [str] = []\n shift bag = [Item(\"a\", [])]\n shift grid: [[str]] = []\n\
         each i in 1 to 200\n  pool\n   keep word = \"w\" + text(i)\n   last = word + \"!\"\n   put(names, word)\n\
           put(bag, Item(word, [word]))\n   bag[1].name = word\n   put(bag[1].tags, word)\n   grid = [[], [word]]\n  end\n end\n\
         pour(last)\n pour(names[1])\n pour(names[200])\n pour(bag[1].name)\n pour(bag[201].tags[1])\n\
         pour(bag[1].tags[3])\n pour(grid[2][1])\nend",
        &["w200!", "w1", "w200", "w200", "w200", "w3", "w200"],
    );
}

#[test]
fn leaving_a_pool_early() {
    prints(
        "pool_exit",
        "lf shout(s: str) -> str\n pool\n  pool\n   give s + \"!\"\n  end\n end\nend\n\
         lf main()\n shift out = \"\"\n each i in 1 to 100\n  pool\n   keep x = shout(\"hi\")\n\
           when i < 50\n    continue\n   end\n   pool\n    out = out + \".\"\n    when i == 52\n     out = out + x\n     break\n    end\n   end\n  end\n end\n\
         pour(out)\n pour(shout(out))\nend",
        &["...hi!", "...hi!!"],
    );
}

#[test]
fn pools_free_as_they_go() {
    prints(
        "pool_free",
        "lf main()\n shift total = 0\n each i in 1 to 20000\n  pool\n   shift x: [int] = []\n\
           each j in 1 to 1000\n    put(x, j)\n   end\n   total = total + count(x)\n  end\n end\n pour(total)\nend",
        &["20000000"],
    );
}

#[test]
fn modules_can_live_in_folders() {
    let folder = env::temp_dir().join(format!("lust-test-{}-folders", process::id()));
    fs::create_dir_all(folder.join("tools").join("more")).unwrap();
    // Paths start from the main file's folder, even from inside a folder.
    module("folders", "tools/maths.lust", "use tools/more/twice\nlf four() -> int\n give twice(2)\nend\n");
    module("folders", "tools/more/twice.lust", "lf twice(n: int) -> int\n give n * 2\nend\n");
    prints("folders", "use tools/maths\nlf main()\n pour(four())\nend", &["4"]);
}

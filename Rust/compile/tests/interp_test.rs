use raxon_compile::{compile, json, Interpreter, Value};
use std::path::PathBuf;

fn tmp(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("raxon_rax_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (f, c) in files {
        std::fs::write(d.join(f), c).unwrap();
    }
    d
}

/// With the function files of this crate (`Function/*.rax`).
fn external() -> Interpreter {
    let mut i = Interpreter::new();
    i.function_dirs
        .push(concat!(env!("CARGO_MANIFEST_DIR"), "/Function").into());
    i
}

fn run(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap()
}
fn err(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap_err()
}

#[test]
fn types_and_display() {
    assert_eq!(
        run("{{'a'}}|{{\"b\"}}|{{42}}|{{-7}}|{{3.5}}|{{true}}|{{false}}|{{null}}|"),
        "a|b|42|-7|3.5|true|false||"
    );
    assert_eq!(run("{{type(1)}} {{type(1.5)}} {{type('x')}} {{type(true)}} {{type(null)}} {{type([1])}} {{type(['a' => 1])}}"),
        "int float string boolean null array object");
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(run("{{1 + 2 * 3}}"), "7");
    assert_eq!(run("{{(1 + 2) * 3}}"), "9");
    assert_eq!(
        run("{{10 / 4}}|{{10 / 5}}|{{10 % 4}}|{{2.5 * 2}}"),
        "2.5|2|2|5.0"
    );
    assert_eq!(run("{{-3 + 5}}|{{5 - -3}}|{{-(2 + 3)}}"), "2|8|-5");
    assert_eq!(run("{{9223372036854775807 + 1}}"), "9.223372036854776e18");
    assert_eq!(run("{{(int)'12' + (int)3.9}}"), "15");
}

#[test]
fn int64_overflow_becomes_float() {
    let out = run("{{type(9223372036854775807 + 1)}} {{9223372036854775807}}");
    assert_eq!(out, "float 9223372036854775807");
}

#[test]
fn strings_and_concat() {
    assert_eq!(
        run("{{'a' + 'b' + 1}}|{{'x' . 'y'}}|{{upper('abc')}}|{{length('héllo')}}"),
        "ab1|xy|ABC|5"
    );
}

#[test]
fn comparison_and_logic() {
    assert_eq!(
        run("{{1 < 2}} {{2 <= 1}} {{'a' < 'b'}} {{1 == 1.0}} {{1 === 1.0}} {{1 != 2}} {{!true}}"),
        "true false true true false true false"
    );
    assert_eq!(
        run(
            "{{true && false}} {{false || true}} {{null ?? 'd'}} {{0 ?: 1}}"
                .replace(" {{0 ?: 1}}", "")
                .as_str()
        ),
        "false true d"
    );
    assert_eq!(run("{{1 > 0 ? 'yes' : 'no'}}"), "yes");
    // short circuit: rhs would error
    assert_eq!(run("{{false && 1 / 0}}"), "false");
    assert_eq!(run("{{true || 1 / 0}}"), "true");
}

#[test]
fn variables_and_operators() {
    assert_eq!(run("{{$a = 5}}{{$a += 2}}{{$a *= 3}}{{$a}}"), "21");
    assert_eq!(run("{{$a = 1}}{{$a++}}{{$a++}}{{$a--}}{{$a}}"), "2");
    assert_eq!(run("{{$s = 'x'}}{{$s .= 'y'}}{{$s}}"), "xy");
    assert_eq!(run("{{$n ??= 5}}{{$n ??= 9}}{{$n}}"), "5");
    assert_eq!(
        run("{{$i = (int)'42'}}{{type($i)}}{{$f = (float)3}}{{type($f)}}"),
        "intfloat"
    );
    assert_eq!(run("{{$a.b.c = 1}}{{$a.b.c + 1}}"), "2");
}

#[test]
fn arrays_and_objects() {
    assert_eq!(
        run("{{$l = [1, 2, [3, 4]]}}{{count($l)}} {{$l.0}} {{$l.2.1}}"),
        "3 1 4"
    );
    assert_eq!(
        run("{{$o = ['a' => 1, 'b' => ['c' => 2.5]]}}{{$o.a}} {{$o.b.c}} {{json($o)}}"),
        "1 2.5 {\"a\":1,\"b\":{\"c\":2.5}}"
    );
}

#[test]
fn control_flow() {
    assert_eq!(run("{{if(1 > 2)}}a{{elseif(2 > 1)}}b{{else}}c{{/if}}"), "b");
    assert_eq!(run("{{if(0)}}a{{else}}c{{/if}}"), "c");
    assert_eq!(
        run("{{$i = 0}}{{while($i < 5)}}{{$i}}{{$i++}}{{/while}}"),
        "01234"
    );
    assert_eq!(
        run("{{$i = 0}}{{while(true)}}{{if($i >= 3)}}{{break}}{{/if}}{{$i++}}{{/while}}{{$i}}"),
        "3"
    );
}

#[test]
fn text_is_preserved() {
    assert_eq!(run("Hello {{'W'}}orld\nline2\n"), "Hello World\nline2\n");
}

#[test]
fn functions_from_rax_files() {
    let d = tmp("fn", &[
        ("add.rax", "{{function($a, $b = 10): mixed}}{{return $a + $b}}{{/function}}"),
        ("fact.rax", "{{function($n): mixed}}{{if($n <= 1)}}{{return 1}}{{/if}}{{return $n * fact($n - 1)}}{{/function}}"),
        ("shout.rax", "{{function($s): mixed}}{{upper($s)}}!{{/function}}"),
        ("html.tag.rax", "{{function($t): mixed}}{{return '<' + $t + '>'}}{{/function}}"),
        ("scope.rax", "{{function(): mixed}}{{$x = 99}}{{return $x}}{{/function}}"),
        ("empty.rax", "no function here"),
    ]);
    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    let mut go = |s: &str| i.run_source(s);
    assert_eq!(go("{{add(1, 2)}} {{add(1)}}").unwrap(), "3 11");
    assert_eq!(go("{{fact(20)}}").unwrap(), "2432902008176640000");
    assert_eq!(go("{{shout('hi')}}").unwrap(), "HI!"); // text output captured as return value
    assert_eq!(go("{{html.tag('b')}}").unwrap(), "<b>");
    assert_eq!(go("{{$x = 1}}{{scope()}} {{$x}}").unwrap(), "99 1"); // function scope is local
    assert!(go("{{add()}}").unwrap_err().contains("missing argument $a"));
    assert!(go("{{nope()}}")
        .unwrap_err()
        .contains("unknown function 'nope'"));
    assert!(go("{{empty()}}").unwrap_err().contains("no {{function"));
}

#[test]
fn default_function_dir_next_to_file() {
    let d = tmp("dir", &[("main.rax", "{{twice(4)}}")]);
    std::fs::create_dir_all(d.join("Function")).unwrap();
    std::fs::write(
        d.join("Function/twice.rax"),
        "{{function($n): mixed}}{{return $n * 2}}{{/function}}",
    )
    .unwrap();
    assert_eq!(
        Interpreter::new().run_file(d.join("main.rax")).unwrap(),
        "8"
    );
}

#[test]
fn runs_compiled_json() {
    let compiled = compile("{{$a = 2}}{{$a * 21}}").unwrap();
    let reloaded = json::parse(&compiled.to_json(true)).unwrap();
    assert_eq!(Interpreter::new().run_value(&reloaded).unwrap(), "42");
    let d = tmp("json", &[]);
    std::fs::write(d.join("p.json"), compiled.to_json(false)).unwrap();
    assert_eq!(Interpreter::new().run_file(d.join("p.json")).unwrap(), "42");
}

#[test]
fn require_and_config() {
    let d = tmp(
        "req",
        &[
            ("part.rax", "[{{$who}}]"),
            (
                "main.rax",
                "{{$who = 'me'}}{{require('part.rax')}}{{config('app.name')}}",
            ),
        ],
    );
    let mut i = Interpreter::new();
    i.config.set("app.name", "Raxon");
    assert_eq!(i.run_file(d.join("main.rax")).unwrap(), "[me]Raxon");
}

#[test]
fn require_with_data_has_its_own_variables() {
    let d = tmp("reqdata", &[
        ("part.rax", "[{{$a}}{{$who ?? '-'}}]{{$a = 9}}"),
        ("main.rax", "{{$who = 'me'}}{{$data.a = 1}}{{require('part.rax', $data)}}{{$data.a}}{{$a ?? '-'}}{{$who}}"),
        ("empty.rax", "{{$who = 'me'}}{{require('part.rax', [])}}"),
    ]);
    // the file sees the keys of $data, not the variables of the caller, and changes neither
    assert_eq!(
        Interpreter::new().run_file(d.join("main.rax")).unwrap(),
        "[1-]1-me"
    );
    assert_eq!(
        Interpreter::new().run_file(d.join("empty.rax")).unwrap(),
        "[-]"
    );
}

#[test]
fn require_example_passes_data() {
    let root = env!("CARGO_MANIFEST_DIR");
    let run_example = |file: &str| {
        Interpreter::new()
            .run_file(format!("{root}/tests/Rax/{file}"))
            .unwrap()
    };
    // Require.rax passes `$data.a = 2`, which wins over the default `{{$a ??= 1}}` in Input.rax
    assert_eq!(run_example("Require.rax").trim(), "\"this also 2\"");
    // on its own Input.rax uses that default
    assert_eq!(run_example("Input.rax").trim(), "\"this also 1\"");
}

#[test]
fn globals_can_be_preset() {
    let mut i = Interpreter::new();
    i.set("user.name", "Ada");
    assert_eq!(i.run_source("{{upper($user.name)}}").unwrap(), "ADA");
    assert_eq!(i.get("user.name"), Some(&Value::from("Ada")));
}

#[test]
fn errors_have_lines() {
    assert!(err("a\n{{1 / 0}}").contains("division by zero (line 2)"));
    assert!(err("{{if(true)}}x").contains("without"));
    assert!(err("{{/if}}").contains("unexpected"));
    assert!(err("{{$i = 0}}{{while(true)}}{{$i++}}{{/while}}").contains("step limit"));
    assert!(err("{{function($a): mixed}}{{/function}}").contains("own function file"));
    assert!(err("{{'a' - 1}}").contains("not numeric"));
}

#[test]
fn recursion_limit() {
    let d = tmp(
        "rec",
        &[(
            "loop.rax",
            "{{function($n): mixed}}{{return loop($n + 1)}}{{/function}}",
        )],
    );
    let mut i = Interpreter::new();
    i.function_dirs.push(d);
    assert!(i
        .run_source("{{loop(0)}}")
        .unwrap_err()
        .contains("recursion limit"));
}

#[test]
fn demo_program() {
    let root = env!("CARGO_MANIFEST_DIR");
    let out = Interpreter::new()
        .run_file(format!("{root}/tests/Rax/Demo/main.rax"))
        .unwrap();
    for want in [
        "Hello, Ada!",
        "Welcome, Ada!",
        "max(3, 7) = 7",
        "fib(10) = 55",
        "sum(100) = 5050",
        "Ada is an adult admin",
        "count: 3, third: 3",
        "score + 0.5 = 10.0",
    ] {
        assert!(out.contains(want), "missing '{want}' in:\n{out}");
    }
}

#[test]
fn block_call_passes_rendered_body_as_content() {
    let d = tmp("block", &[("wrap.rax", "{{function($tag = 'div'): mixed}}{{return '<' + $tag + '>' + $content + '</' + $tag + '>'}}{{/function}}")]);
    let mut i = Interpreter::new();
    i.function_dirs.push(d);
    assert_eq!(
        i.run_source("{{$n = 2}}{{wrap('p')}}a{{$n * 21}}b{{/wrap}}|{{wrap()}}x{{/wrap}}")
            .unwrap(),
        "<p>a42b</p>|<div>x</div>"
    );
    // a call without a closing marker is still a plain call
    assert_eq!(i.run_source("{{wrap('i')}}").unwrap(), "<i></i>");
}

#[test]
fn example_rax_runs() {
    let root = env!("CARGO_MANIFEST_DIR");
    let mut i = Interpreter::new();
    let cfg = std::fs::read_to_string(format!("{root}/tests/Rax/Example.config.json")).unwrap();
    i.config.merge(json::parse(&cfg).unwrap());
    let out = i.run_file(format!("{root}/tests/Rax/Example.rax")).unwrap();
    assert!(out.contains("<!-- init main -->"), "{out}");
    assert!(
        out.contains("<section name=\"main-main\"></section>"),
        "{out}"
    );
    assert!(out.contains("section[name=\"main-main\"] to body"), "{out}");
    assert!(out.contains("<script type=\"module\">"), "{out}");
    assert!(out.contains("module loaded: main"), "{out}");
    assert!(out.trim_end().ends_with("</script>"), "{out}");
    assert_eq!(
        i.get("request.method").and_then(|v| v.as_str()),
        Some("replace-with-or-append-to")
    );
}

#[test]
fn foreach_loops() {
    assert_eq!(
        run("{{foreach([1, 2, 3] as $n)}}{{$n}},{{/foreach}}"),
        "1,2,3,"
    );
    assert_eq!(
        run("{{foreach([10, 20] as $i => $n)}}{{$i}}={{$n}};{{/foreach}}"),
        "0=10;1=20;"
    );
    assert_eq!(run("{{$o = ['a' => 1, 'b' => 2]}}{{foreach($o as $k => $v)}}{{$k}}:{{$v * 10}} {{/foreach}}"), "a:10 b:20 ");
    assert_eq!(
        run("{{$u = ['list' => [1, 2]]}}{{foreach($u.list as $x)}}{{$x}}{{/foreach}}"),
        "12"
    );
    assert_eq!(
        run("{{foreach($missing as $x)}}never{{/foreach}}done"),
        "done"
    );
    // break / continue / nesting / return
    assert_eq!(run("{{foreach([1, 2, 3, 4] as $n)}}{{if($n == 2)}}{{continue}}{{/if}}{{if($n == 4)}}{{break}}{{/if}}{{$n}}{{/foreach}}"), "13");
    assert_eq!(run("{{foreach([1, 2] as $a)}}{{foreach(['x', 'y'] as $b)}}{{$a}}{{$b}} {{/foreach}}{{/foreach}}"), "1x 1y 2x 2y ");
    assert!(err("{{foreach(5 as $x)}}{{/foreach}}").contains("expects an array or object"));
    assert!(err("{{foreach([1] $x)}}{{/foreach}}").contains("foreach expects"));
    assert!(err("{{foreach([1] as $x)}}").contains("without"));
}

#[test]
fn for_loops() {
    assert_eq!(run("{{for($i = 0; $i < 5; $i++)}}{{$i}}{{/for}}"), "01234");
    assert_eq!(
        run("{{for($i = 10; $i > 0; $i -= 3)}}{{$i}} {{/for}}"),
        "10 7 4 1 "
    );
    assert_eq!(run("{{for($i = 0; $i < 6; $i++)}}{{if($i == 1)}}{{continue}}{{/if}}{{if($i == 4)}}{{break}}{{/if}}{{$i}}{{/for}}"), "023");
    assert_eq!(run("{{for($i = 1; $i <= 3; $i++)}}{{for($j = 1; $j <= 2; $j++)}}{{$i * $j}} {{/for}}{{/for}}"), "1 2 2 4 3 6 ");
    assert_eq!(
        run("{{$i = 0}}{{for(; $i < 3; $i++)}}{{$i}}{{/for}}"),
        "012"
    );
    assert!(err("{{for($i = 0; $i < 3)}}{{/for}}").contains("for expects"));
    assert!(err("{{for($i = 0;; $i = $i)}}x{{/for}}").contains("step limit"));
}

#[test]
fn loops_inside_function_files_can_return() {
    let d = tmp("loops", &[
        ("find.rax", "{{function($list, $want): mixed}}{{foreach($list as $i => $v)}}{{if($v == $want)}}{{return $i}}{{/if}}{{/foreach}}{{return -1}}{{/function}}"),
    ]);
    let mut i = Interpreter::new();
    i.function_dirs.push(d);
    assert_eq!(
        i.run_source("{{find(['a', 'b', 'c'], 'c')}} {{find(['a'], 'z')}}")
            .unwrap(),
        "2 -1"
    );
}

#[test]
fn control_tag_lines_leave_no_whitespace() {
    let src = "{{RAX}}\n{{$n = 2}}\n{{if($n > 1)}}\n  big {{$n}}\n{{else}}\n  small\n{{/if}}\n{{foreach([1, 2] as $x)}}\n    - {{$x}}\n{{/foreach}}\ndone\n";
    assert_eq!(run(src), "  big 2\n    - 1\n    - 2\ndone\n");
    // indentation of a control tag line is removed too
    assert_eq!(
        run("a\n    {{for($i = 0; $i < 2; $i++)}}\n    {{$i}}\n    {{/for}}\nb"),
        "a\n    0\n    1\nb"
    );
    // printing tags keep their line intact
    assert_eq!(run("  {{'x'}}  \n"), "  x  \n");
    assert_eq!(run("{{$a = 1}} text\n"), " text\n");
}

#[test]
fn example_rax_output_is_tight() {
    let root = env!("CARGO_MANIFEST_DIR");
    let mut i = Interpreter::new();
    let cfg = std::fs::read_to_string(format!("{root}/tests/Rax/Example.config.json")).unwrap();
    i.config.merge(json::parse(&cfg).unwrap());
    let out = i.run_file(format!("{root}/tests/Rax/Example.rax")).unwrap();
    assert!(!out.contains("\n\n"), "{out:?}");
}

fn with_blocks(i: &mut Interpreter, v: &str) {
    i.config.merge(json::parse(v).unwrap());
}

#[test]
fn blocks_declared_in_config() {
    let d = tmp("blocks", &[
        ("wrap.rax", "{{function($tag = 'div'): mixed}}{{return '<' + $tag + '>' + $content + '</' + $tag + '>'}}{{/function}}"),
        ("html.bold.rax", "{{function(): mixed}}{{return '<b>' + $content + '</b>'}}{{/function}}"),
    ]);
    // list form: name == function; map form: name -> other function file
    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    with_blocks(&mut i, r#"{"block": ["wrap"]}"#);
    assert_eq!(i.run_source("{{wrap('p')}}x{{/wrap}}").unwrap(), "<p>x</p>");

    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    with_blocks(
        &mut i,
        r#"{"block": {"bold": "html.bold", "wrap": "wrap"}}"#,
    );
    assert_eq!(
        i.run_source("{{bold()}}hi{{/bold}} {{wrap('i')}}{{bold()}}y{{/bold}}{{/wrap}}")
            .unwrap(),
        "<b>hi</b> <i><b>y</b></i>"
    );

    // once declared, an undeclared name with a closing tag is an error
    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    with_blocks(&mut i, r#"{"block": ["wrap"]}"#);
    let e = i.run_source("{{bold()}}hi{{/bold}}").unwrap_err();
    assert!(e.contains("not declared in the config 'block'"), "{e}");

    // declared blocks follow the standalone-line whitespace rule
    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    with_blocks(&mut i, r#"{"block": ["wrap"]}"#);
    assert_eq!(
        i.run_source("{{wrap('p')}}\nx\n{{/wrap}}\n").unwrap(),
        "<p>x\n</p>\n".replace("\n</p>\n", "\n</p>")
    );

    // no `block` entry: auto-detected from closing tags (previous behaviour)
    let mut i = Interpreter::new();
    i.function_dirs.push(d);
    assert_eq!(i.run_source("{{wrap('u')}}z{{/wrap}}").unwrap(), "<u>z</u>");

    // bad config
    let mut i = Interpreter::new();
    with_blocks(&mut i, r#"{"block": 5}"#);
    assert!(i.run_source("x").unwrap_err().contains("'block' must be"));
    let mut i = Interpreter::new();
    with_blocks(&mut i, r#"{"block": {"a": 1}}"#);
    assert!(i.run_source("x").unwrap_err().contains("block.a"));
}

#[test]
fn example3_runs() {
    let root = env!("CARGO_MANIFEST_DIR");
    let path = format!("{root}/tests/Rax/Example3.rax");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap().lines().count(),
        1000
    );
    let out = external().run_file(&path).unwrap();
    assert!(out.contains("--- section 25 ---"), "{out}");
    assert!(
        out.contains("collatz(25) reaches 8 after 20 steps"),
        "{out}"
    );
    assert!(
        out.contains("[ODD: section 15]") && out.contains("  fizzbuzz"),
        "{out}"
    );
    assert!(out.trim_end().ends_with("end of example 3"), "{out}");
    assert!(!out.contains("\n\n"), "blank lines in output");
}

#[test]
fn cast_array_to_object() {
    assert_eq!(run("{{type((object)[1, 2])}}"), "object");
    assert_eq!(run("{{json((object)['a', 'b'])}}"), r#"{"0":"a","1":"b"}"#);
    assert_eq!(
        run("{{json((object)['x' => 1, 'y' => 2])}}"),
        r#"{"x":1,"y":2}"#
    );
    assert_eq!(run("{{json((object)[])}}"), "{}");
    assert_eq!(run("{{json((object)null)}}"), "{}");
    assert_eq!(run("{{json((object)5)}}"), r#"{"scalar":5}"#);
    assert_eq!(
        run("{{$a = [10, 20]}}{{(object)$a = $a}}{{type($a)}}|{{count($a)}}"),
        "object|2"
    );
    assert_eq!(
        run("{{$a = (object)[10, 20]}}{{foreach($a as $k => $v)}}{{$k}}={{$v}} {{/foreach}}"),
        "0=10 1=20 "
    );
}

// ------------------------------------------------------------ shared values (copy on write)

#[test]
fn a_copy_does_not_change_when_the_original_does() {
    // `$b = $a` shares the items; changing either one copies them first, so the other keeps its value
    assert_eq!(
        run("{{$a = [1,2,3]}}{{$b = $a}}{{$a.0 = 9}}{{json($a)}} {{json($b)}}"),
        "[9,2,3] [1,2,3]"
    );
    assert_eq!(
        run("{{$a = [1,2,3]}}{{$b = $a}}{{$b.0 = 9}}{{json($a)}} {{json($b)}}"),
        "[1,2,3] [9,2,3]"
    );
    assert_eq!(
        run("{{$a = [[1,2],[3]]}}{{$b = $a}}{{$a.0.1 = 9}}{{json($a)}} {{json($b)}}"),
        "[[1,9],[3]] [[1,2],[3]]"
    );
    assert_eq!(
        run("{{$a = ['x' => ['y' => 1]]}}{{$b = $a.x}}{{$a.x.y = 2}}{{json($a)}} {{json($b)}}"),
        r#"{"x":{"y":2}} {"y":1}"#
    );
    assert_eq!(
        run("{{$a = [1]}}{{$b = [$a, $a]}}{{$a.0 = 2}}{{json($b)}} {{json($a)}}"),
        "[[1],[1]] [2]"
    );
    // growing past the end and a sparse index on a shared array
    assert_eq!(
        run("{{$a = [1]}}{{$b = $a}}{{$a.1 = 2}}{{$a.5 = 6}}{{json($a)}} {{json($b)}}"),
        r#"{"0":1,"1":2,"5":6} [1]"#
    );
}

#[test]
fn a_function_cannot_change_the_callers_value() {
    let d = tmp(
        "cow_fn",
        &[(
            "poke.rax",
            "{{function($x): mixed}}{{$x.0 = 'changed'}}{{return $x}}{{/function}}",
        )],
    );
    let mut i = Interpreter::new();
    i.function_dirs.push(d);
    assert_eq!(
        i.run_source("{{$a = ['kept']}}{{$r = poke($a)}}{{json($a)}} {{json($r)}}")
            .unwrap(),
        r#"["kept"] ["changed"]"#
    );
}

#[test]
fn foreach_works_on_a_snapshot() {
    // changing the array inside the loop does not change what the loop walks over
    assert_eq!(run("{{$a = [1,2,3]}}{{foreach($a as $k => $v)}}{{$a.0 = 0}}{{$v}}{{/foreach}} {{json($a)}}"), "123 [0,2,3]");
}

#[test]
fn copies_are_cheap() {
    // used to copy every item on each read: 2000 reads of a 100000-item array took over 5 minutes in release
    let mut i = Interpreter::new();
    i.config
        .set("big", Value::array((0..100_000).map(Value::Int).collect()));
    let t = std::time::Instant::now();
    let out = i.run_source("{{$a = config('big')}}{{for($i = 0; $i < 2000; $i++)}}{{$n = count($a)}}{{$b = $a}}{{/for}}{{$n}}").unwrap();
    assert_eq!(out, "100000");
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

#[test]
fn deeply_nested_values_are_built_compared_written_and_dropped_without_recursion() {
    // cheap copies make a 300000-level value quick to build; dropping, `==` and json() used to recurse once per level
    let out = run("{{$a = []}}{{for($i = 0; $i < 300000; $i++)}}{{$a = [$a]}}{{/for}}{{$b = $a}}{{$c = [$b]}}{{$a == $b}}|{{$a === $b}}|{{$a == $c}}|{{length(json($a))}}");
    assert_eq!(out, "true|true|false|600002");
}

#[test]
fn strings_are_shared_too() {
    // changing a string makes a new one, so a copy keeps the old text
    assert_eq!(
        run("{{$a = 'abc'}}{{$b = $a}}{{$a .= 'd'}}{{$a}} {{$b}}"),
        "abcd abc"
    );
    assert_eq!(
        run("{{$a = 'abc'}}{{$b = [$a]}}{{$a = upper($a)}}{{$a}} {{json($b)}}"),
        r#"ABC ["abc"]"#
    );
    // used to copy the whole text on every read: 2000 reads of a 1 MB string took about a second in release
    let mut i = Interpreter::new();
    i.config.set("s", "x".repeat(1_000_000));
    let t = std::time::Instant::now();
    let out = i.run_source("{{$a = config('s')}}{{for($i = 0; $i < 2000; $i++)}}{{$b = $a}}{{$c = [$a, $b]}}{{/for}}{{length($b)}}").unwrap();
    assert_eq!(out, "1000000");
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

#[test]
fn appending_with_dot_equals_is_in_place() {
    // a copy made before or after keeps its own text
    assert_eq!(
        run("{{$a = 'ab'}}{{$b = $a}}{{$a .= 'c'}}{{$c = $a}}{{$a .= 'd'}}{{$a}} {{$b}} {{$c}}"),
        "abcd ab abc"
    );
    // the right side may read the same variable
    assert_eq!(
        run("{{$a = 'ab'}}{{$a .= $a}}{{$a .= $a . '!'}}{{$a}}"),
        "abababab!"
    );
    // a missing variable, a number, an array, a nested name, a cast
    assert_eq!(run("{{$n .= 'x'}}{{$i = 5}}{{$i .= 1}}{{$o.p .= 'q'}}{{$o.p .= 'r'}}{{$n}} {{$i}} {{type($i)}} {{$o.p}}"), "x 51 string qr");
    assert_eq!(run("{{$a = [1]}}{{$a .= 'x'}}{{$a}}"), "[1]x");
    assert_eq!(run("{{$a = 'x'}}{{(string)$a .= 5}}{{$a}}"), "x5");
    // 200000 appends: each one used to copy the whole text, so this was quadratic (about 20 GB of copying)
    let t = std::time::Instant::now();
    let out = run(
        "{{$s = ''}}{{for($i = 0; $i < 200000; $i++)}}{{$s .= 'abcdefghij'}}{{/for}}{{length($s)}}",
    );
    assert_eq!(out, "2000000");
    assert!(t.elapsed().as_secs() < 20, "took {:?}", t.elapsed());
}

#[test]
fn full_example_config_works() {
    // Rax/Example.full.config.json: every config entry, including every `limit` key
    let root = env!("CARGO_MANIFEST_DIR");
    let run_with = |file: &str| {
        let mut i = Interpreter::new();
        i.config.merge(
            json::parse(&std::fs::read_to_string(format!("{root}/tests/Rax/{file}")).unwrap())
                .unwrap(),
        );
        i
    };
    let plain = run_with("Example.config.json")
        .run_file(format!("{root}/tests/Rax/Example.rax"))
        .unwrap();
    let mut full = run_with("Example.full.config.json");
    assert_eq!(
        full.run_file(format!("{root}/tests/Rax/Example.rax"))
            .unwrap(),
        plain
    );
    assert_eq!(full.run_source("{{config('app.name')}} {{json(config('app.languages'))}} {{config('limit.call.depth')}}").unwrap(), r#"Raxon ["en","nl"] 4096"#);
    // its limits are applied: `expression.depth` 1024 allows 1024 nested parentheses, not 1025
    let parens = |n: usize| format!("{{{{{}1{}}}}}", "(".repeat(n), ")".repeat(n));
    assert_eq!(full.run_source(&parens(1024)).unwrap(), "1");
    has_err(
        full.run_source(&parens(1025)).unwrap_err(),
        "expression nested deeper than 1024 levels",
    );
}

fn has_err(e: String, want: &str) {
    assert!(e.contains(want), "expected '{want}' in: {e}");
}

#[test]
fn loose_equality_of_arrays_and_objects() {
    // as in PHP: `==` compares the items loosely, `===` exactly (`[1] == [1.0]` used to be false)
    assert_eq!(
        run("{{[1] == [1.0]}}|{{[1] === [1.0]}}|{{[1] != [1.0]}}|{{[1] !== [1.0]}}"),
        "true|false|false|true"
    );
    assert_eq!(run("{{['1', 2.0, true] == [1, '2', 5]}}|{{[[1, [2.0]]] == [[1.0, [2]]]}}|{{[[1, [2.0]]] === [[1.0, [2]]]}}"), "true|true|false");
    // the order of array items matters, the key order of objects does not (for `==`)
    assert_eq!(
        run("{{[1, 2] == [2, 1]}}|{{[1, 2] == [1, 2, 3]}}|{{[] == []}}"),
        "false|false|true"
    );
    assert_eq!(run("{{['a' => 1, 'b' => 2] == ['b' => 2.0, 'a' => 1]}}|{{['a' => 1, 'b' => 2] === ['b' => 2, 'a' => 1]}}"), "true|false");
    assert_eq!(
        run("{{['a' => 1] == ['b' => 1]}}|{{['a' => 1] == ['a' => 2]}}"),
        "false|false"
    );
    // an array's keys are its indexes
    assert_eq!(run("{{[1, 2] == ['0' => 1, '1' => 2.0]}}|{{[1, 2] == ['1' => 2, '0' => 1]}}|{{[1, 2] == ['0' => 1, 'x' => 2]}}"), "true|true|false");
    // with a scalar: a boolean or null compares truthiness (PHP: `[] == null`), anything else is not equal
    assert_eq!(run("{{[] == false}}|{{[0] == true}}|{{[1] == 1}}|{{[] == null}}|{{[1] == null}}|{{[] == ''}}"), "true|true|false|true|false|false");
    // NaN is never equal; infinity is
    assert_eq!(
        run("{{$n = [0 * (1e308 * 10)]}}{{$n == $n}}|{{[(1e308 * 10)] == [(1e308 * 10)]}}"),
        "false|true"
    );
    // shared copies (2^64 items) and deep nesting (200000 levels) neither take forever nor overflow the stack
    assert_eq!(run("{{$a = [1]}}{{$b = [1.0]}}{{for($i = 0; $i < 64; $i++)}}{{$a = [$a, $a]}}{{$b = [$b, $b]}}{{/for}}{{$a == $b}}|{{$a === $b}}"), "true|false");
    assert_eq!(run("{{$a = [1]}}{{$b = [1.0]}}{{for($i = 0; $i < 200000; $i++)}}{{$a = [$a]}}{{$b = [$b]}}{{/for}}{{$a == $b}}|{{$a === $b}}"), "true|false");
}

#[test]
fn a_named_key_on_an_array_keeps_its_items() {
    // `$a.x = 5` used to throw the items away: {"x":5}
    assert_eq!(
        run("{{$a = [1, 2]}}{{$a.x = 5}}{{json($a)}}"),
        r#"{"0":1,"1":2,"x":5}"#
    );
    assert_eq!(
        run("{{$a = [1, 2]}}{{$a.x .= 'z'}}{{$a.y ??= 3}}{{json($a)}}"),
        r#"{"0":1,"1":2,"x":"z","y":3}"#
    );
    assert_eq!(
        run("{{$a = [[1]]}}{{$a.0.k.m = 2}}{{json($a)}}"),
        r#"[{"0":1,"k":{"m":2}}]"#
    );
    assert_eq!(
        run("{{$a = [1, 2]}}{{$b = $a}}{{$a.x = 5}}{{json($b)}}|{{$a.0 + $a.1}}"),
        "[1,2]|3"
    );
}

#[test]
fn php8_string_comparison() {
    // two numeric strings compare as numbers, other strings by their bytes
    assert_eq!(run("{{json(['10' < '9', '10' > '9', '10' == '1e1', '1' == '01', '1' == '1.0', ' 1' == '1 ', '1' === '01', 'abc' < 'abd', 'abc' == 'ABC', '10' < '9a', '0' == ''])}}"),
               "[false,true,true,true,true,true,false,true,false,true,false]");
    // a number and a numeric string: as numbers; a number and other text: as text (`10 < 'abc'`, as `'10' < 'abc'`)
    assert_eq!(run("{{json([9 < '10', 100 == '1e2', 1.5 == '1.5', 10 < 'abc', 'abc' > 10, 0 == 'a', 0 == '', 1 == '1 ', 1 < '9a', 10 < '9a'])}}"),
               "[true,true,true,true,true,false,false,true,true,true]");
    // null and a string: null is ''
    assert_eq!(
        run("{{json([null < 'a', null == '', null == '0', null < '0', '' < null, 'a' == null])}}"),
        "[true,true,false,true,false,false]"
    );
    // the same numeric strings as arithmetic: PHP's whitespace only (a no-break space is not one)
    assert_eq!(run("{{' 5' - 1}}|{{'5\t' * 2}}"), "4|10");
    let e = Interpreter::new()
        .run_source("{{'\u{a0}5' - 1}}")
        .unwrap_err();
    assert!(e.contains("is not numeric"), "{e}");
    // array items follow the same rules
    assert_eq!(
        run("{{json([['1', '10'] == ['01', '1e1'], ['1'] === ['01']])}}"),
        "[true,false]"
    );
}

#[test]
fn append_with_empty_brackets() {
    // `$r[] = value` appends, as in PHP; spaces may come before `[]` and around `=`
    assert_eq!(run("{{$r = [1]}}{{$r[] = 2}}{{$r[]=3}}{{$r [] = 4}}{{$r[] = [5, 6]}}{{$r[] = 1 + 6}}{{json($r)}}"), "[1,2,3,4,[5,6],7]");
    // an undefined variable, null or false becomes a list of the one value
    assert_eq!(run("{{$u[] = 'a'}}{{$n = null}}{{$n[] = 1}}{{$f = false}}{{$f[] = 2}}{{json([$u, $n, $f])}}"), "[[\"a\"],[1],[2]]");
    // an object (a sparse array) gets the next index: the largest index + 1, or 0
    assert_eq!(run("{{$r = [1, 2]}}{{$r.5 = 9}}{{$r[] = 10}}{{json($r)}}|{{$o = (object) [5]}}{{$o.x = 1}}{{$o[] = 7}}{{json($o)}}"),
               "{\"0\":1,\"1\":2,\"5\":9,\"6\":10}|{\"0\":5,\"x\":1,\"1\":7}");
    assert_eq!(
        run("{{$o.x = 1}}{{$o[] = 2}}{{json($o)}}"),
        "{\"x\":1,\"0\":2}"
    );
    // a path, loops, and copy on write: a copy taken before is not changed
    assert_eq!(
        run("{{$c.list[] = 1}}{{$c.list[] = 2}}{{json($c)}}"),
        "{\"list\":[1,2]}"
    );
    assert_eq!(run("{{for($i = 0; $i < 3; $i++)}}{{$r[] = $i * 2}}{{/for}}{{foreach([7, 8] as $x)}}{{$r[] = $x}}{{/foreach}}{{json($r)}}"), "[0,2,4,7,8]");
    assert_eq!(
        run("{{$r = [1]}}{{$s = $r}}{{$r[] = 2}}{{json([$r, $s])}}"),
        "[[1,2],[1]]"
    );
    // in place: 100000 appends stay linear
    assert_eq!(
        run("{{for($i = 0; $i < 100000; $i++)}}{{$r[] = $i}}{{/for}}{{count($r)}} {{$r.99999}}"),
        "100000 99999"
    );
}

#[test]
fn append_after_keys_that_are_not_indexes() {
    // PHP keys `007` and `+5` as text, so they are not indexes: the next index comes from `0` and `1` only
    assert_eq!(
        run("{{$o = (object) [1]}}{{$o.007 = 5}}{{$o[] = 9}}{{json($o)}}"),
        "{\"0\":1,\"007\":5,\"1\":9}"
    );
    assert_eq!(
        run("{{$o = (object) [1, 2]}}{{$o.10 = 3}}{{$o.010 = 4}}{{$o[] = 5}}{{json($o)}}"),
        "{\"0\":1,\"1\":2,\"10\":3,\"010\":4,\"11\":5}"
    );
}

#[test]
fn int_cast_of_infinity_and_nan_is_zero() {
    // PHP 8: NaN and infinity are always 0 when cast to int
    assert_eq!(run("{{$i = (1e308 * 10)}}{{$n = 0 * (1e308 * 10)}}{{json([(int) $i, (int) -(1e308 * 10), (int) $n, (int) 2.9, (int) -2.9, (int) '1e3'])}}"), "[0,0,0,2,-2,1000]");
}

#[test]
fn append_in_for_clauses() {
    // `$r[] = value` in the start and step of a `for`, as on its own
    assert_eq!(
        run("{{for($i = 0; $i < 3; $r[] = $i)}}{{$i++}}{{/for}}{{json($r)}}"),
        "[1,2,3]"
    );
    assert_eq!(
        run("{{for($r[] = 1; count($r) < 3; $i++)}}{{$r[] = 2}}{{/for}}{{json($r)}}"),
        "[1,2,2]"
    );
    assert_eq!(
        run("{{for($i = 0; $i < 3; $r [ ] = $i * 2)}}{{$i++}}{{/for}}{{json($r)}}"),
        "[2,4,6]"
    );
}

#[test]
fn spaceship_operator() {
    // -1, 0 or 1, as in PHP 8: numbers, strings (numeric strings as numbers), null as ''
    assert_eq!(run("{{json([1 <=> 2, 2 <=> 2, 3 <=> 2, 1.5 <=> 1.5, 'a' <=> 'b', 'b' <=> 'a', '10' <=> '9', 'abc' <=> 'abc', 10 <=> 'abc', null <=> 'a'])}}"),
               "[-1,0,1,0,-1,1,1,0,-1,-1]");
    // 0 exactly when `==` holds
    assert_eq!(run("{{json([1 <=> 1.0, true <=> 2, null <=> 0, '1' <=> '01', [1] <=> [1.0], ['a' => 1] <=> ['a' => 1.0]])}}"), "[0,0,0,0,0,0]");
    // values `<` cannot order and that are not equal: 1, PHP's answer for values it cannot compare (NaN, arrays with
    // different keys); arrays are ordered by size, then item by item
    assert_eq!(run("{{$n = 0 * (1e308 * 10)}}{{json([$n <=> 1, 1 <=> $n, $n <=> $n, [1] <=> [2], [2] <=> [1], ['a' => 1] <=> ['b' => 1], ['b' => 1] <=> ['a' => 1]])}}"), "[1,1,1,-1,1,1,1]");
    // binds like `==`, below `+` and above `&&` and `??`; no spaces needed; in assignments and conditions
    assert_eq!(run("{{1 + 1 <=> 2}} {{(1 <=> 2) == -1}} {{2 <=> 1 && true}} {{$x = 5 <=> 3}}{{$x}} {{1<=>2}} {{if(2 <=> 2)}}yes{{else}}no{{/if}}"),
               "0 true true 1 -1 no");
}

#[test]
fn arrays_are_ordered_as_in_php() {
    // fewer items is smaller; with as many, item by item in the left one's key order, and the first difference decides
    assert_eq!(run("{{json([[1] < [2], [2] > [1], [1, 2] < [1, 3], [9] < [1, 1], [1, 1] > [9], [] < [0], [1, 2] <= [1, 2], [1, 2] >= [1, 2], [1, 3] <= [1, 2]])}}"),
               "[true,true,true,true,true,true,true,true,false]");
    assert_eq!(run("{{json([[1] <=> [2], [2] <=> [1], [1, 2] <=> [1, 3], [9] <=> [1, 1], [] <=> [], [[1, 2]] <=> [[1, 3]], [[1, 2]] <=> [[1]], [[1], 5] <=> [[1], 4]])}}"),
               "[-1,1,-1,-1,0,-1,1,1]");
    // objects: by the left one's keys, whatever the right one's order; an array's keys are its indexes
    assert_eq!(run("{{json([['a' => 1, 'b' => 2] <=> ['b' => 1, 'a' => 2], ['a' => 1, 'b' => 2] < ['b' => 1, 'a' => 2], [1, 2] <=> ['0' => 1, '1' => 3], ['1' => 2, '0' => 1] <=> [1, 2]])}}"),
               "[-1,true,-1,0]");
    // a key the right one lacks: they cannot be compared, `<` and `>` are both false and `<=>` is 1 both ways
    assert_eq!(run("{{json([['a' => 1] < ['b' => 1], ['a' => 1] > ['b' => 1], ['a' => 1] <= ['b' => 1], ['a' => 1] <=> ['b' => 1], ['b' => 1] <=> ['a' => 1]])}}"),
               "[false,false,false,1,1]");
    // with a scalar: null and booleans by truthiness (so `[] == null`, as in PHP), anything else is below the array
    assert_eq!(run("{{json([[] <=> 99, 99 <=> [], [1] > 'abc', [] < 0, [] <=> null, [1] <=> null, [] <=> false, [0] <=> true, null <=> [1], [] == null, [1] == null])}}"),
               "[1,-1,true,false,0,1,0,0,-1,true,false]");
    // NaN in an array: no order, as NaN itself
    assert_eq!(run("{{$n = 0 * (1e308 * 10)}}{{json([[$n] < [1], [$n] > [1], [$n] <=> [1], [1] <=> [$n]])}}"), "[false,false,1,1]");
    // shared copies (2^64 items) and deep nesting (200000 levels) neither take forever nor overflow the stack
    assert_eq!(run("{{$a = [1]}}{{$b = [1]}}{{$c = [2]}}{{for($i = 0; $i < 64; $i++)}}{{$a = [$a, $a]}}{{$b = [$b, $b]}}{{$c = [$c, $c]}}{{/for}}{{json([$a <=> $b, $a < $c, $c > $a, $a <= $b])}}"),
               "[0,true,true,true]");
    assert_eq!(run("{{$a = [1]}}{{$b = [2]}}{{for($i = 0; $i < 200000; $i++)}}{{$a = [$a]}}{{$b = [$b]}}{{/for}}{{json([$a < $b, $a <=> $a, $b <=> $a])}}"),
               "[true,0,1]");
}

#[test]
fn booleans_and_null_compare_as_booleans() {
    // PHP 8: a boolean or null against a number or a boolean compares both sides as booleans, false before true
    assert_eq!(run("{{json([true < 2, true <=> 2, 2 > true, true <= 2, true >= 2, false < 0.5, false < 1, true > false, 0 < true, 0.0 <=> false])}}"),
               "[false,0,false,true,true,true,true,true,true,0]");
    assert_eq!(run("{{json([null < -1, null <=> -1, null <=> 0, null < 1, -1 > null, null <=> null, null <=> false, null < true])}}"),
               "[true,-1,0,true,true,0,0,true]");
    // a boolean against text: also as booleans ('0' and '' are false); null against text is ''
    assert_eq!(run("{{json([true <=> 'abc', false <=> '0', false <=> '', true > '0', null <=> '', null < '0', null <=> 'a', 'a' > null])}}"),
               "[0,0,0,true,0,true,-1,true]");
    // NaN is true; an array is its truthiness
    assert_eq!(run("{{$n = 0 * (1e308 * 10)}}{{json([true <=> $n, false < $n, null < $n, [] < true, [0] <=> true])}}"), "[0,true,true,true,0]");
}

#[test]
fn array_cast_as_in_php() {
    // `(array) null` is empty (it was `[null]`); a scalar is a list of one; an object keyed 0, 1, 2, ... in order is a list
    assert_eq!(run("{{json((array) null)}} {{json((array) 5)}} {{json((array) 'x')}} {{json((array) (object) [1, 2])}} {{json((array) (object) [])}}"),
               "[] [5] [\"x\"] [1,2] []");
    // other objects stay objects: keys out of order, text keys
    assert_eq!(run("{{json((array) ['1' => 'a', '0' => 'b'])}} {{json((array) ['a' => 1])}} {{$o = (object) [1]}}{{$o.x = 2}}{{json((array) $o)}}"),
               "{\"1\":\"a\",\"0\":\"b\"} {\"a\":1} {\"0\":1,\"x\":2}");
    assert_eq!(run("{{$u = (array) null}}{{$u[] = 1}}{{json($u)}} {{json((array) null == [])}} {{count((array) null)}}"), "[1] true 0");
}

#[test]
fn printing_as_the_readme_shows() {
    // README.md, "Differences from PHP when printing": the same text from {{ }}, (string), `.`, `.=` and `+`, except that
    // `(string)` makes a boolean "1" or "0"
    assert_eq!(
        run("{{true}}|{{false}}|{{'a' . false}}|{{'a' . true}}"),
        "true|false|afalse|atrue"
    );
    assert_eq!(run("{{json((string) true)}}|{{json((string) false)}}|{{json((STRING) false)}}|{{(string) true}}{{(string) false}}|{{$b = true}}{{(string) $b = false}}{{json($b)}}"),
               "\"1\"|\"0\"|\"0\"|10|\"0\"");
    // "0" is false, so a boolean cast to text and back is the same boolean
    assert_eq!(run("{{json((bool) (string) false)}}|{{json((bool) (string) true)}}|{{if((string) false)}}runs{{else}}skips{{/if}}|{{json((string) false == false)}}|{{json((int) (string) true)}}"),
               "false|true|skips|true|1");
    assert_eq!(run("{{'a' . [1]}}|{{json('a' + [1, 'b'])}}|{{$s = 'x'}}{{$s .= ['k' => 1]}}{{$s}}|{{['k' => [1, null]]}}"), "a[1]|\"a[1,\\\"b\\\"]\"|x{\"k\":1}|{\"k\":[1,null]}");
    // JSON cannot hold infinity or NaN: null, as JavaScript writes them
    assert_eq!(
        run("{{json([(1e308 * 10), -(1e308 * 10), 0 * (1e308 * 10), 1.5])}}"),
        "[null,null,null,1.5]"
    );
    assert_eq!(run("{{1.0}}|{{json((string) 1.0)}}|{{1e25}}|{{(1e308 * 10)}}|{{-(1e308 * 10)}}|{{$n = 0 * (1e308 * 10)}}{{$n}}"), "1.0|\"1.0\"|1e25|inf|-inf|NaN");
    assert_eq!(
        run("{{2.5}}|{{0.1 + 0.2}}|{{42}}|{{'a' . null}}|{{null}}|{{(string) null}}"),
        "2.5|0.30000000000000004|42|a||"
    );
}

#[test]
fn concatenation_binds_below_plus_and_minus() {
    // PHP 8: `+` and `-` bind tighter than `.`; `*`, `/` and `%` tighter still
    assert_eq!(run("{{'a' . 1 + 2}} {{1 + 2 . 3}} {{'a' . 2 * 3}} {{1 . 2 + 3 . 4}} {{'x' . -1 + 1}} {{1 + 2 . 3 + 4}} {{$s = 'n='}}{{$s . 5 - 1}}"),
               "a3 33 a6 154 x0 37 n=4");
    // `.` still binds tighter than comparisons
    assert_eq!(
        run("{{json('a' . 'b' == 'ab')}} {{json(1 . 2 < 13)}}"),
        "true true"
    );
}

#[test]
fn string_escapes() {
    // double quotes: `\n \t \r \\ \"`; any other backslash stays, as PHP keeps it (`\'` too)
    assert_eq!(
        run(
            r#"{{json("C:\dir\new")}}|{{json("a\tb\rc")}}|{{json("\\")}}|{{json("\"")}}|{{json("\q")}}|{{json("\'")}}"#
        ),
        r#""C:\\dir\new"|"a\tb\rc"|"\\"|"\""|"\\q"|"\\'""#
    );
    // single quotes, as PHP: only `\\` and `\'`; `\n`, `\t`, `\"` and the rest stay as written
    assert_eq!(
        run(
            r#"{{json('a\nb')}}|{{json('a\tb')}}|{{json('\\')}}|{{json('it\'s')}}|{{json('\"')}}|{{json('C:\dir\new')}}|{{json('C:\\dir')}}|{{json('a\\\'b')}}"#
        ),
        r#""a\\nb"|"a\\tb"|"\\"|"it's"|"\\\""|"C:\\dir\\new"|"C:\\dir"|"a\\'b""#
    );
    // double quotes, as PHP: \v \e \f \$, octal bytes (1 to 3 digits, wrapping above \377), hex bytes (1 or 2 digits),
    // \u{...}; bytes are read as UTF-8 together
    assert_eq!(
        run(
            r#"{{json("\v\e\f")}}|{{json("\$x")}}|{{json("\101\102")}}|{{json("\0")}}|{{json("\400")}}|{{json("\1234")}}|{{json("\x41\x4a\x4")}}|{{json("\xC3\xA9")}}|{{json("\xff")}}"#
        ),
        r#""\u000b\u001b\u000c"|"$x"|"AB"|"\u0000"|"\u0000"|"S4"|"AJ\u0004"|"é"|"�""#
    );
    assert_eq!(
        run(
            r#"{{json("\u{41}\u{e9}\u{1F600}")}}|{{json("\u{0000041}")}}|{{json("\u{0}")}}|{{json("\u41")}}|{{json("\xg")}}|{{json("\\x41")}}"#
        ),
        r#""Aé😀"|"A"|"\u0000"|"\\u41"|"\\xg"|"\\x41""#
    );
    // single quotes keep the double-quote escapes as written
    assert_eq!(
        run(r#"{{json('\$x')}}|{{json('\u{41}')}}|{{json('\x41\101\v')}}"#),
        r#""\\$x"|"\\u{41}"|"\\x41\\101\\v""#
    );
}

#[test]
fn modulo_works_on_whole_numbers() {
    // as PHP: both sides become whole numbers first, as `(int)` makes them; the sign follows the left side
    assert_eq!(run("{{json(7.5 % 2)}}|{{json(-7.5 % 2)}}|{{json('7.9' % '2')}}|{{json(7 % -3)}}|{{json(true % 2)}}|{{json(null % 5)}}"), "1|-1|1|1|1|0");
    assert_eq!(run("{{$a = 7.5}}{{$a %= 2}}{{json($a)}}"), "1");
    // `%=` in a `for` clause
    assert_eq!(
        run("{{for($i = 10; $i > 0; $i %= 3)}}{{$i}},{{$i = $i - 1}}{{/for}}"),
        "10,"
    );
}

#[test]
fn increment_and_decrement_of_null_and_booleans() {
    // as PHP: `null++` is 1, `null--` stays null, booleans do not change
    assert_eq!(run("{{$a = null}}{{$a--}}{{json($a)}}|{{$b = null}}{{$b++}}{{json($b)}}|{{$u--}}{{json($u)}}|{{$w++}}{{json($w)}}"), "null|1|null|1");
    assert_eq!(run("{{$c = true}}{{$c++}}{{json($c)}}|{{$c--}}{{json($c)}}|{{$d = false}}{{$d--}}{{json($d)}}|{{$d++}}{{json($d)}}"), "true|true|false|false");
    // numbers and numeric strings count as before
    assert_eq!(
        run("{{$a = '5'}}{{$a--}}{{json($a)}}|{{$b = 1.5}}{{$b++}}{{json($b)}}"),
        "4|2.5"
    );
}

#[test]
fn power_operator() {
    assert_eq!(run("{{json(2 ** 3)}}|{{json(2 ** 3 ** 2)}}|{{json(2 ** -1)}}|{{json(2 ** 62)}}|{{json(2 ** 63)}}|{{json(0 ** 0)}}"),
               "8|512|0.5|4611686018427387904|9.223372036854776e18|1");
    // binds tighter than unary minus, casts and `!`, and than `*`
    assert_eq!(run("{{json(-2 ** 2)}}|{{json((-2) ** 2)}}|{{json(- 2 ** 2)}}|{{json(1 - 2 ** 2)}}|{{json(-2 ** -2)}}|{{json(-8 ** (1/3))}}"),
               "-4|4|-4|-3|-0.25|-2.0");
    assert_eq!(run("{{json((int) '2.5' ** 2)}}|{{json(!0 ** 2)}}|{{json(2 * 3 ** 2)}}|{{$a = -2}}{{json($a ** 2)}}"), "6|true|18|4");
    // floats, numeric strings, exponents that never overflow, overflow to a float
    assert_eq!(run("{{json(2.0 ** 2)}}|{{json('3' ** '2')}}|{{json(4 ** 0.5)}}|{{json((-1) ** 9999999999)}}|{{json(1 ** 99999999999)}}|{{json(null ** 2)}}|{{json(10 ** 400)}}"),
               "4.0|9|2.0|-1|1|0|null");
    // `**=`, also in a `for` clause
    assert_eq!(
        run(
            "{{$a = 3}}{{$a **= 2}}{{json($a)}}|{{for($i = 2; $i < 100; $i **= 2)}}{{$i}},{{/for}}"
        ),
        "9|2,4,16,"
    );
}

#[test]
fn short_ternary() {
    // `a ?: b`: `a` when it is true, otherwise `b`, as PHP; `? :` with a space too
    assert_eq!(run("{{json(0 ?: 5)}}|{{json('a' ?: 'b')}}|{{json(null ?: [] ?: 'c')}}|{{json(0 ? : 7)}}|{{json($u ?: 'd')}}"), "5|\"a\"|\"c\"|7|\"d\"");
    // below `??` and the other operators
    assert_eq!(run("{{json(null ?? 0 ?: 9)}}|{{json(0 ?: 1 + 1)}}|{{json(1 ?: 2 ? 3 : 4)}}|{{json(true ? false ?: 4 : 5)}}"), "9|2|1|4");
    assert_eq!(
        run("{{$x = 0}}{{$y = $x ?: 'z'}}{{$y}}|{{if(0 ?: 1)}}yes{{/if}}"),
        "z|yes"
    );
}

#[test]
fn literal_blocks() {
    // everything up to `{{/literal}}` is text: tags, broken tags and quotes print as written
    assert_eq!(
        run("a{{literal}}{{$x}} {{ 1 + }} {{'open{{/literal}}b"),
        "a{{$x}} {{ 1 + }} {{'openb"
    );
    assert_eq!(
        run("{{literal}}{{/literal}}x|{{ literal }}{{$a}}{{ /literal }}"),
        "x|{{$a}}"
    );
    // no nesting: the first `{{/literal}}` ends it; `{{/ literal}}` (a space after the slash) and `{{/LITERAL}}` are text
    assert_eq!(
        run("{{literal}}{{literal}}{{$a}}{{/literal}}{{$b = 1}}{{$b}}"),
        "{{literal}}{{$a}}1"
    );
    assert_eq!(
        run("{{literal}}{{/LITERAL}}{{/ literal}}{{/literal }}"),
        "{{/LITERAL}}{{/ literal}}"
    );
    // a line holding only `{{literal}}` or `{{/literal}}` is removed, as other block tags
    assert_eq!(
        run("<script>\n  {{literal}}\n  function f() {{ return 1; }}\n  {{/literal}}\n</script>"),
        "<script>\n  function f() {{ return 1; }}\n</script>"
    );
    // inside control flow and loops
    assert_eq!(run("{{if(true)}}{{literal}}{{else}}{{/literal}}{{/if}}|{{if(false)}}{{literal}}{{$a}}{{/literal}}{{/if}}z"), "{{else}}|z");
    assert_eq!(
        run("{{foreach([1,2] as $n)}}{{$n}}{{literal}}{{$n}}{{/literal}};{{/foreach}}"),
        "1{{$n}};2{{$n}};"
    );
    // `{{/literal}}` itself, printed outside a literal block
    assert_eq!(run("{{'{{/literal}}'}}"), "{{/literal}}");
    // the compiled JSON holds the contents as text nodes, and runs the same
    let src = "a\n  {{literal}}\n  {{$x}} {{\n  {{/literal}}\nb {{1+1}}\n";
    let json = raxon_compile::compile(src).unwrap();
    assert!(
        json.to_json(false).contains(r#""text":"  {{$x}} {{\n""#),
        "{}",
        json.to_json(false)
    );
    let mut i = Interpreter::new();
    assert_eq!(i.run_value(&json).unwrap(), "a\n  {{$x}} {{\nb 2\n");
    assert_eq!(run(src), "a\n  {{$x}} {{\nb 2\n");
}

#[test]
fn unary_minus_as_php() {
    // `-$x` is `$x * -1`, as PHP: minus zero keeps its sign, the smallest int64 becomes a float
    assert_eq!(run("{{json(-(0.0))}}|{{$z = 0.0}}{{json(-$z)}}|{{json(-0.0 ** 2)}}|{{json(-(-9223372036854775807 - 1))}}"), "-0.0|-0.0|-0.0|9.223372036854776e18");
    assert_eq!(run("{{json(-'5')}}|{{json(-' 1.5')}}|{{json(-null)}}|{{json(-true)}}|{{json(- -3)}}|{{json(-(2))}}"), "-5|-1.5|0|-1|3|-2");
}

#[test]
fn trim_as_php() {
    let run = |src: &str| external().run_source(src).unwrap();
    // only space, tab, line feed, carriage return, NUL and vertical tab, as PHP's trim()
    assert_eq!(
        run(
            r#"{{json(trim(" \t\n\r\0\x0Bx \0"))}}|{{json(trim("  hi  "))}}|{{json(trim(" a b "))}}"#
        ),
        r#""x"|"hi"|"a b""#
    );
    // a no-break space, `\f` and other Unicode spaces stay
    assert_eq!(
        run(
            r#"{{json(trim("\u{a0}x\u{a0}"))}}|{{json(trim("\f x\f"))}}|{{json(trim("\u{2003}x"))}}"#
        ),
        "\"\u{a0}x\u{a0}\"|\"\\u000c x\\u000c\"|\"\u{2003}x\""
    );
    // other values are trimmed as their text
    assert_eq!(run("{{json(trim(5))}}|{{json(trim(null))}}"), r#""5"|"""#);
}

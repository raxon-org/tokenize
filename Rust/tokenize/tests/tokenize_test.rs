//! Tests of the tokenizer, ported from Input/Rust/rax/tests: all of rax_test.rs, the compiler section of
//! errors_test.rs, and its -tokenize command line tests (the program is `tokenize`, without a -tokenize option).
mod common;
use common::json;
use raxon_tokenize::{compile, compile_file, parse_size, Value};
use std::path::PathBuf;
use std::process::Command;

fn norm(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::array(a.iter().map(norm).collect()),
        Value::Object(o) => {
            let is_arr = o
                .iter()
                .any(|(k, v)| k == "type" && v.as_str() == Some("array"));
            let mut items: Vec<(String, Value)> = o
                .iter()
                .filter(|(k, _)| k != "#comment" && !(is_arr && k == "string"))
                .map(|(k, v)| (k.clone(), norm(v)))
                .collect();
            items.sort_by(|a, b| a.0.cmp(&b.0));
            Value::object_from(items)
        }
        o => o.clone(),
    }
}

fn get<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    v.get_path(path)
        .unwrap_or_else(|| panic!("missing {path:?}"))
}

#[test]
fn example_rax_matches_example_json() {
    let root = env!("CARGO_MANIFEST_DIR");
    let got = compile_file(&format!("{root}/tests/Example.rax")).unwrap();
    let want = json::parse(&std::fs::read_to_string(format!("{root}/tests/Example.json")).unwrap())
        .unwrap();
    assert_eq!(norm(&got), norm(&want));
}

#[test]
fn json_output_roundtrips() {
    let v = compile("{{$a = [1, 2.5]}}\n").unwrap();
    assert_eq!(json::parse(&v.to_json(true)).unwrap(), v);
    assert_eq!(json::parse(&v.to_json(false)).unwrap(), v);
}

#[test]
fn scalar_types() {
    let v = compile("{{$a = 'x'}}{{$b = \"y\"}}{{$c = 42}}{{$d = -7}}{{$e = 3.14}}{{$f = true}}{{$g = FALSE}}{{$h = null}}").unwrap();
    let arr = |i: usize, f: &str| -> Value {
        let Value::Array(a) = get(&v, &["1"]) else {
            panic!()
        };
        a[i].get_path(&["variable", "value", "array"])
            .unwrap()
            .clone()
            .entries()[0]
            .1
            .get_path(&[f])
            .cloned()
            .unwrap_or(Value::Null)
    };
    let ty = |i: usize| arr(i, "type").as_str().unwrap().to_string();
    assert_eq!(ty(0), "string");
    assert_eq!(arr(1, "execute").as_str(), Some("y"));
    assert_eq!(
        (ty(2), arr(2, "value")),
        ("int".to_string(), Value::Int(42))
    );
    assert_eq!(
        (ty(3), arr(3, "value")),
        ("int".to_string(), Value::Int(-7))
    );
    assert_eq!(
        (ty(4), arr(4, "value")),
        ("float".to_string(), Value::Float(3.14))
    );
    assert_eq!(
        (ty(5), arr(5, "value")),
        ("boolean".to_string(), Value::Bool(true))
    );
    assert_eq!(
        (ty(6), arr(6, "value")),
        ("boolean".to_string(), Value::Bool(false))
    );
    assert_eq!(ty(7), "null");
}

#[test]
fn i64_extremes_and_overflow() {
    let v = compile("{{$a = 9223372036854775807}}{{$b = 9223372036854775808}}").unwrap();
    let Value::Array(a) = get(&v, &["1"]) else {
        panic!()
    };
    let t = |i: usize| {
        a[i].get_path(&["variable", "value", "array"])
            .unwrap()
            .clone()
            .entries()[0]
            .1
            .clone()
    };
    assert_eq!(t(0).get_path(&["value"]), Some(&Value::Int(i64::MAX)));
    assert_eq!(
        t(1).get_path(&["type"]).and_then(|x| x.as_str()),
        Some("float")
    );
}

#[test]
fn nested_arrays_with_variables() {
    let v = compile("{{$x = [1, [true, $y], 'k' => 2.0]}}").unwrap();
    let arr = get(&v, &["1"]).clone();
    let Value::Array(a) = &arr else { panic!() };
    let toks = a[0]
        .get_path(&["variable", "value", "array"])
        .unwrap()
        .clone();
    let first = toks.entries()[0].1.clone();
    assert_eq!(first.get_path(&["type"]).unwrap().as_str(), Some("array"));
    let inner = first.get_path(&["array"]).unwrap().entries();
    // [ 1 , [..] , 'k' => 2.0 ] = 9 tokens
    assert_eq!(inner.len(), 9);
    assert_eq!(
        inner[3].1.get_path(&["type"]).unwrap().as_str(),
        Some("array")
    );
}

#[test]
fn function_with_many_args() {
    let v = compile("{{sum(1, 2.5, 'a,b', [1,2], max(3, 4))}}").unwrap();
    let Value::Array(a) = get(&v, &["1"]) else {
        panic!()
    };
    let args = a[0].get_path(&["method", "argument"]).unwrap().entries();
    assert_eq!(args.len(), 5);
    assert_eq!(
        a[0].get_path(&["method", "name"]).unwrap().as_str(),
        Some("sum")
    );
    assert_eq!(
        args[2].1.get_path(&["string"]).unwrap().as_str(),
        Some(" 'a,b'")
    );
}

#[test]
fn variable_forms() {
    let v = compile("{{$a}}{{!$a}}{{$a++}}{{$a += 2}}{{(int)$a = '5'}}").unwrap();
    let Value::Array(a) = get(&v, &["1"]) else {
        panic!()
    };
    assert_eq!(
        a[0].get_path(&["variable", "is_assign"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        a[1].get_path(&["variable", "is_not"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        a[2].get_path(&["variable", "operator"]).unwrap().as_str(),
        Some("++")
    );
    assert_eq!(
        a[3].get_path(&["variable", "operator"]).unwrap().as_str(),
        Some("+=")
    );
    assert_eq!(
        a[4].get_path(&["variable", "cast"]).unwrap().as_str(),
        Some("int")
    );
}

#[test]
fn text_and_lines() {
    let v = compile("hello {{$a}}\nworld\n{{/if}}").unwrap();
    assert_eq!(get(&v, &["1"]).entries().len(), 3); // text, tag, "\n"
    assert_eq!(get(&v, &["1", "0", "text"]).as_str(), Some("hello "));
    assert_eq!(get(&v, &["1", "1", "column", "start"]), &Value::Int(7));
    assert_eq!(get(&v, &["2", "0", "text"]).as_str(), Some("world\n"));
    assert_eq!(
        get(&v, &["3", "0", "marker", "is_close"]),
        &Value::Bool(true)
    );
}

#[test]
fn errors() {
    assert!(compile("{{$a = 'x}}").is_err());
    assert!(compile("{{foo(1, 2}}").is_err());
    assert!(compile("a {{ $x").unwrap_err().contains("line 1"));
    assert!(compile("{{}}").is_err());
}

// ------------------------------------------------------------ from errors_test.rs

fn tmp(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("raxon_tok_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (f, c) in files {
        std::fs::write(d.join(f), c).unwrap();
    }
    d
}

fn compile_err(src: &str) -> String {
    compile(src).unwrap_err()
}

#[track_caller]
fn has(got: String, want: &str) {
    assert!(got.contains(want), "expected '{want}' in error: {got}");
}

const TOO_DEEP: &str = "expression nested deeper than 1024 levels";

#[test]
fn compile_file_missing() {
    has(
        compile_file("/nonexistent/dir/none.rax").unwrap_err(),
        "/nonexistent/dir/none.rax",
    );
}

#[test]
fn compile_unterminated_tag() {
    has(
        compile_err("a\n  {{ $x"),
        "unterminated tag at line 2, column 3",
    );
    // a string that runs past the `}}`: the error names the string
    has(compile_err("{{ 'a }} b"), "unterminated string in the tag at line 1, column 1: the string at line 1, column 4 runs past the }}");
}

#[test]
fn compile_empty_tag() {
    has(compile_err("{{}}"), "empty tag (line 1, column 1)");
    has(compile_err("x\n{{   }}"), "empty tag (line 2, column 1)");
}

#[test]
fn compile_unterminated_string() {
    has(compile_err("{{$a = 'x}}"), "unterminated");
    has(compile_err("{{ \"abc}}"), "unterminated");
}

#[test]
fn compile_empty_variable_name() {
    has(compile_err("{{$}}"), "empty variable name");
    has(compile_err("{{ $ + 1 }}"), "empty variable name");
}

#[test]
fn compile_unclosed_paren_and_bracket() {
    has(compile_err("{{foo(1, 2}}"), "unclosed '(' after foo");
    has(compile_err("{{ 1 + bar( }}"), "unclosed '(' after bar");
    has(compile_err("{{[1, 2}}"), "unclosed '['");
    has(compile_err("{{$a = [1, [2]}}"), "unclosed '['");
}

#[test]
fn compile_errors_carry_position() {
    has(compile_err("ok\n\n   {{ $a = 'x }}"), "line 3, column 4");
}

#[test]
fn nested_calls_and_arrays_are_capped_by_the_tokenizer() {
    let calls = |n: usize| format!("{}1{}", "count(".repeat(n), ")".repeat(n));
    let arrays = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
    has(compile_err(&format!("{{{{{}}}}}", calls(1100))), TOO_DEEP);
    has(compile_err(&format!("{{{{{}}}}}", arrays(1100))), TOO_DEEP);
    has(
        compile_err(&format!("{{{{$a = {}}}}}", arrays(5000))),
        TOO_DEEP,
    );
    // and the counter is restored afterwards, so a following compile works
    assert!(compile(&format!("{{{{{}}}}}", calls(100))).is_ok());
    assert!(compile(&format!("{{{{{}}}}}", arrays(100))).is_ok());
}

// ------------------------------------------------------------ the command line

struct Cli {
    code: Option<i32>,
    out: String,
    err: String,
}

fn cli(args: &[&str]) -> Cli {
    let o = Command::new(env!("CARGO_BIN_EXE_tokenize"))
        .args(args)
        .output()
        .unwrap();
    Cli {
        code: o.status.code(),
        out: String::from_utf8_lossy(&o.stdout).into(),
        err: String::from_utf8_lossy(&o.stderr).into(),
    }
}

#[track_caller]
fn fails(c: Cli, code: i32, want: &str) {
    assert_eq!(c.code, Some(code), "stderr: {}", c.err);
    assert!(
        c.err.contains(want),
        "expected '{want}' on stderr: {}",
        c.err
    );
}

#[test]
fn cli_no_arguments_prints_usage() {
    fails(cli(&[]), 2, "usage: tokenize <input.rax>");
    fails(cli(&["-compact"]), 2, "usage:");
}

#[test]
fn cli_tokenize_compiles_to_json_on_stdout_or_into_a_file() {
    let d = tmp(
        "cli_tokenize",
        &[
            ("t.rax", "hi {{$a = 1}}\n{{foo(2)}}"),
            ("bad.rax", "{{ $x"),
            ("empty.rax", "{{ }}"),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    // stdout: the same json as the library
    let pretty = cli(&[&p("t.rax")]);
    assert_eq!(pretty.code, Some(0), "{}", pretty.err);
    // the -tokenize option is gone: the program is `tokenize` itself
    fails(
        cli(&["-tokenize", &p("t.rax")]),
        1,
        "unknown option '-tokenize'",
    );
    assert_eq!(
        pretty.out.trim_end(),
        compile("hi {{$a = 1}}\n{{foo(2)}}").unwrap().to_json(true)
    );
    assert!(pretty.out.lines().count() > 20);
    let compact = cli(&[&p("t.rax"), "-compact"]);
    assert_eq!(compact.out.trim_end().lines().count(), 1);
    assert_eq!(cli(&["-compact", &p("t.rax")]).out, compact.out);
    // a file: nothing on stdout, the json in the file
    let out = d.join("t.json");
    let c = cli(&[&p("t.rax"), out.to_str().unwrap(), "-compact"]);
    assert_eq!((c.code, c.out.as_str()), (Some(0), ""));
    assert_eq!(std::fs::read_to_string(&out).unwrap() + "\n", compact.out);
    let c = cli(&[&p("t.rax"), out.to_str().unwrap()]);
    assert_eq!(c.out, "");
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        pretty.out.trim_end()
    );
    // errors
    fails(cli(&[]), 2, "usage: tokenize");
    fails(cli(&["-compact"]), 2, "usage:");
    fails(cli(&[&p("nope.rax")]), 1, "nope.rax");
    fails(
        cli(&[&p("bad.rax")]),
        1,
        "unterminated tag at line 1, column 1",
    );
    fails(cli(&[&p("empty.rax")]), 1, "empty tag");
    fails(cli(&[&p("t.rax"), d.to_str().unwrap()]), 1, "error: ");
}

#[test]
fn cli_limit_memory_sets_the_stack_size() {
    let deep = format!("{{{{{}1{}}}}}", "f(".repeat(1000), ")".repeat(1000));
    let d = tmp("cli_memory", &[("a.rax", "a {{$x}}"), ("deep.rax", &deep)]);
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    let plain = cli(&[&p("a.rax")]);
    assert_eq!(plain.code, Some(0), "{}", plain.err);
    // every way to write a size, before or after the input: the same json
    for size in ["1M", "64M", "64mb", "2048K", "1048576", "1G"] {
        let c = cli(&[&format!("-limit.memory={size}"), &p("a.rax")]);
        assert_eq!((c.code, &c.out), (Some(0), &plain.out), "{size}: {}", c.err);
    }
    assert_eq!(cli(&[&p("a.rax"), "-limit.memory=64M"]).out, plain.out);
    // the size is really used: 1000 nested calls do not fit in 1 MB, and that is an error, not a crash
    fails(
        cli(&["-limit.memory=1M", &p("deep.rax")]),
        1,
        "nested too deeply for the 1 MB stack (raise it with -limit.memory=",
    );
    let c = cli(&["-limit.memory=256M", &p("deep.rax"), "-compact"]);
    assert_eq!(c.code, Some(0), "{}", c.err);

    for bad in ["-limit.memory", "-limit.memory="] {
        fails(cli(&[bad, &p("a.rax")]), 1, "-limit.memory needs a size");
    }
    for bad in ["abc", "M", "-1M", "1.5G", "10P", "6 4M"] {
        fails(
            cli(&[&format!("-limit.memory={bad}"), &p("a.rax")]),
            1,
            "invalid memory size",
        );
    }
    for bad in ["0", "1023K", "64"] {
        fails(
            cli(&[&format!("-limit.memory={bad}"), &p("a.rax")]),
            1,
            "is too small (minimum 1M)",
        );
    }
    for bad in ["99999999999G", "99999999T", "99999999999999999999999"] {
        fails(
            cli(&[&format!("-limit.memory={bad}"), &p("a.rax")]),
            1,
            "is too large",
        );
    }
    // whether 1 TB can be had depends on the system, so only the reading of it is checked
    for size in ["1T", "1t", "1TB", "1024G"] {
        assert_eq!(parse_size(size), Ok(1 << 40), "{size}");
    }
    // a size the system cannot give is an error too
    fails(
        cli(&["-limit.memory=4000000000G", &p("a.rax")]),
        1,
        "cannot start the tokenizer thread",
    );
    fails(
        cli(&["-limit.memory=64M", "-limit.memory=32M", &p("a.rax")]),
        1,
        "-limit.memory= was given twice",
    );
    fails(
        cli(&["-limit.memoryy=64M", &p("a.rax")]),
        1,
        "unknown option",
    );
    fails(cli(&["-memory=64M", &p("a.rax")]), 1, "unknown option"); // the name before -limit.memory
    fails(
        cli(&["--compact", &p("a.rax")]),
        1,
        "unknown option '--compact'",
    ); // the name before -compact
}

#[test]
fn cli_limit_nesting_sets_the_nesting_limit() {
    let calls = |n: usize| format!("{{{{{}1{}}}}}", "f(".repeat(n), ")".repeat(n));
    let arrays = |n: usize| format!("{{{{$a = {}1{}}}}}", "[".repeat(n), "]".repeat(n));
    let d = tmp(
        "cli_nesting",
        &[
            ("a.rax", "a {{$x}}"),
            ("calls.rax", &calls(1500)),
            ("arrays.rax", &arrays(1500)),
            ("three.rax", "{{f(f(f(1)))}}"),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for f in ["calls.rax", "arrays.rax"] {
        fails(
            cli(&[&p(f)]),
            1,
            "nested deeper than 1024 levels (raise it with -limit.nesting=)",
        );
        let c = cli(&["-limit.nesting=2000", &p(f), "-compact"]);
        assert_eq!(c.code, Some(0), "{f}: {}", c.err);
        // allowed by the limit but not by the stack: still an error, not a crash
        fails(
            cli(&[&p(f), "-limit.nesting=100000", "-limit.memory=1M"]),
            1,
            "nested too deeply for the 1 MB stack",
        );
    }
    // lowering works too
    fails(
        cli(&["-limit.nesting=2", &p("three.rax")]),
        1,
        "nested deeper than 2 levels",
    );
    let plain = cli(&[&p("three.rax")]);
    assert_eq!(cli(&["-limit.nesting=10", &p("three.rax")]).out, plain.out);

    for bad in ["-limit.nesting", "-limit.nesting="] {
        fails(cli(&[bad, &p("a.rax")]), 1, "-limit.nesting needs a number");
    }
    for bad in [
        "0",
        "-1",
        "100001",
        "1.5",
        "2K",
        "abc",
        "99999999999999999999999",
    ] {
        fails(
            cli(&[&format!("-limit.nesting={bad}"), &p("a.rax")]),
            1,
            "needs a whole number from 1 to 100000",
        );
    }
    fails(
        cli(&["-limit.nesting=5", "-limit.nesting=6", &p("a.rax")]),
        1,
        "-limit.nesting= was given twice",
    );
}

#[test]
fn cli_input_and_output_options() {
    let d = tmp("cli_io", &[("a.rax", "a {{$x}}"), ("b.rax", "b {{1 + 2}}")]);
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    let (j1, j2) = (p("a.json"), p("b.json"));
    let c = cli(&[
        &format!("-input[]={}", p("a.rax")),
        &format!("-input[]={}", p("b.rax")),
        &format!("-output[]={j1}"),
        &format!("-output[]={j2}"),
        "-compact",
    ]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(
        std::fs::read_to_string(&j1).unwrap() + "\n",
        cli(&[&p("a.rax"), "-compact"]).out
    );
    assert_eq!(
        std::fs::read_to_string(&j2).unwrap() + "\n",
        cli(&[&p("b.rax"), "-compact"]).out
    );
    fails(
        cli(&[&p("a.rax"), &p("a.rax")]),
        1,
        "is also the input file",
    );
    fails(
        cli(&[
            &format!("-input[]={}", p("a.rax")),
            &format!("-input[]={}", p("b.rax")),
            &format!("-output={j1}"),
        ]),
        1,
        "2 input file(s) but 1 output file(s)",
    );
    fails(
        cli(&[&p("a.rax"), "-compakt"]),
        1,
        "unknown option '-compakt'",
    );
    fails(
        cli(&["-compile", &p("a.rax")]),
        1,
        "unknown option '-compile'",
    );
}

// ------------------------------------------------------------ fixes (not in the original raxon_rax)

/// The first node of line 1.
fn first(src: &str) -> Value {
    compile(src).unwrap().get_path(&["1", "0"]).unwrap().clone()
}
fn ty_at(v: &Value, path: &[&str]) -> String {
    v.get_path(path)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

#[test]
fn a_number_too_large_is_an_error_not_null() {
    has(compile_err("{{1e400}}"), "number too large: '1e400'");
    has(compile_err("{{$a = -1e400}}"), "number too large: '-1e400'");
    has(
        compile_err(&format!("{{{{{}}}}}", "9".repeat(400))),
        "number too large",
    );
    // the largest floats still work, and an int too big for 64 bits is still a float
    assert_eq!(
        first("{{1e308}}").get_path(&["expression", "array", "0", "value"]),
        Some(&Value::Float(1e308))
    );
    assert_eq!(
        first("{{99999999999999999999}}").get_path(&["expression", "array", "0", "value"]),
        Some(&Value::Float(1e20))
    );
}

#[test]
fn a_byte_order_mark_is_not_text() {
    let v = compile("\u{feff}hi {{$a}}").unwrap();
    assert_eq!(
        v.get_path(&["1", "0", "text"]).unwrap().as_str(),
        Some("hi ")
    );
    assert_eq!(
        v.get_path(&["1", "0", "column", "start"]),
        Some(&Value::Int(1))
    );
    assert_eq!(
        v.get_path(&["1", "1", "column", "start"]),
        Some(&Value::Int(4))
    );
    // only at the very start: elsewhere it is text like any other character
    assert_eq!(
        compile("a\u{feff}")
            .unwrap()
            .get_path(&["1", "0", "text"])
            .unwrap()
            .as_str(),
        Some("a\u{feff}")
    );
}

#[test]
fn a_dash_before_a_digit_is_a_subtraction_not_a_marker() {
    let v = first("{{total-1}}");
    assert!(v.get_path(&["marker"]).is_none());
    let toks = v.get_path(&["expression", "array"]).unwrap().entries();
    assert_eq!(toks.len(), 3);
    assert_eq!(ty_at(toks[1].1, &["value"]), "-");
    assert!(first("{{a-}}").get_path(&["expression"]).is_some());
    // a dash between words still makes one marker name
    assert_eq!(
        ty_at(&first("{{my-block}}"), &["marker", "name"]),
        "my-block"
    );
    assert_eq!(
        first("{{/my-block}}").get_path(&["marker", "is_close"]),
        Some(&Value::Bool(true))
    );
}

#[test]
fn an_empty_argument_is_an_error() {
    has(
        compile_err("{{f(1,,2)}}"),
        "empty argument in f(...) (line 1, column 1)",
    );
    has(compile_err("{{f(,1)}}"), "empty argument in f(...)");
    has(compile_err("{{f(,)}}"), "empty argument in f(...)");
    has(compile_err("{{1 + g(1, ,2)}}"), "empty argument in g(...)");
    // no arguments, and one trailing comma (as in PHP), are fine
    assert_eq!(
        first("{{f()}}")
            .get_path(&["method", "argument"])
            .unwrap()
            .entries()
            .len(),
        0
    );
    assert_eq!(
        first("{{f( )}}")
            .get_path(&["method", "argument"])
            .unwrap()
            .entries()
            .len(),
        0
    );
    assert_eq!(
        first("{{f(1, 2,)}}")
            .get_path(&["method", "argument"])
            .unwrap()
            .entries()
            .len(),
        2
    );
    // commas inside strings and brackets are not argument separators
    assert_eq!(
        first("{{f(',,', [1,,2])}}")
            .get_path(&["method", "argument"])
            .unwrap()
            .entries()
            .len(),
        2
    );
}

#[test]
fn an_assignment_without_a_value_is_an_error() {
    has(
        compile_err("{{$a = }}"),
        "missing value after '=' (line 1, column 1)",
    );
    has(compile_err("{{$a .=}}"), "missing value after '.='");
    has(compile_err("{{$r[] = }}"), "missing value after '[]='");
    assert!(compile("{{$a++}}").is_ok());
    assert!(first("{{$a == 1}}").get_path(&["expression"]).is_some());
}

#[test]
fn a_cast_must_be_a_type_name() {
    has(
        compile_err("{{(1)$a}}"),
        "invalid cast '(1)': a cast is a type name",
    );
    has(compile_err("{{!(1 + 2)$a = 3}}"), "invalid cast '(1 + 2)'");
    assert_eq!(ty_at(&first("{{(int)$a}}"), &["variable", "cast"]), "int");
    assert_eq!(
        ty_at(&first("{{(int) $a = 1}}"), &["variable", "cast"]),
        "int"
    );
    assert!(first("{{(1 + 2)}}").get_path(&["expression"]).is_some());
}

#[test]
fn a_word_does_not_end_in_a_dot() {
    let toks = first("{{a. 1}}")
        .get_path(&["expression", "array"])
        .unwrap()
        .clone();
    assert_eq!(ty_at(&toks, &["0", "value"]), "a");
    assert_eq!(ty_at(&toks, &["1", "value"]), ".");
    assert_eq!(
        ty_at(
            &first("{{x a.b.c}}"),
            &["expression", "array", "1", "value"]
        ),
        "a.b.c"
    );
    assert_eq!(
        ty_at(&first("{{html.target.create(1)}}"), &["method", "name"]),
        "html.target.create"
    );
}

#[test]
fn windows_line_endings_are_not_counted_as_text() {
    let v = compile("ab\r\ncd").unwrap();
    let n = v.get_path(&["1", "0"]).unwrap();
    assert_eq!(n.get_path(&["text"]).unwrap().as_str(), Some("ab\r\n")); // the text is kept as written
    assert_eq!(n.get_path(&["length", "start"]), Some(&Value::Int(2)));
    assert_eq!(n.get_path(&["column", "1", "end"]), Some(&Value::Int(3)));
    // the same numbers as with a plain \n
    let unix = compile("ab\ncd").unwrap();
    assert_eq!(
        unix.get_path(&["1", "0", "length"]),
        n.get_path(&["length"])
    );
    assert_eq!(
        unix.get_path(&["1", "0", "column"]),
        n.get_path(&["column"])
    );
}

#[test]
fn spaces_may_come_before_the_parenthesis_of_a_method() {
    assert_eq!(ty_at(&first("{{foo (1)}}"), &["method", "name"]), "foo");
    assert_eq!(
        ty_at(&first("{{foreach ($list as $x)}}"), &["method", "name"]),
        "foreach"
    );
    assert_eq!(
        ty_at(
            &first("{{1 + foo (2)}}"),
            &["expression", "array", "2", "type"]
        ),
        "method"
    );
    // not after a keyword: `as`, `and`, `true`, ... stay words before a parenthesized expression
    assert_eq!(
        ty_at(
            &first("{{$x as ($y)}}"),
            &["expression", "array", "1", "value"]
        ),
        "as"
    );
    assert_eq!(
        ty_at(
            &first("{{true (1)}}"),
            &["expression", "array", "0", "type"]
        ),
        "boolean"
    );
    // without a space they are still calls, as before
    assert_eq!(
        ty_at(
            &first("{{1 + and(2)}}"),
            &["expression", "array", "2", "type"]
        ),
        "method"
    );
}

fn num(src: &str) -> Value {
    first(src)
        .get_path(&["expression", "array", "0", "execute"])
        .unwrap()
        .clone()
}

#[test]
fn a_method_name_is_a_whole_name() {
    // a digit or a dot cannot start a method name: these are expressions, as they are inside a longer expression
    assert!(first("{{1(2)}}").get_path(&["expression"]).is_some());
    assert!(first("{{.(1)}}").get_path(&["expression"]).is_some());
    assert!(first("{{a.(1)}}").get_path(&["expression"]).is_some());
    assert_eq!(ty_at(&first("{{_f(1)}}"), &["method", "name"]), "_f");
    assert_eq!(
        ty_at(&first("{{\\Ns\\f(1)}}"), &["method", "name"]),
        "\\Ns\\f"
    );
}

#[test]
fn a_marker_name_does_not_end_in_a_dot_or_backslash() {
    assert!(first("{{a.}}").get_path(&["marker"]).is_none());
    assert!(first("{{a\\}}").get_path(&["marker"]).is_none());
    assert!(first("{{a..b}}").get_path(&["marker"]).is_none());
    assert_eq!(ty_at(&first("{{a.b}}"), &["marker", "name"]), "a.b");
    assert_eq!(
        ty_at(&first("{{my-block.x}}"), &["marker", "name"]),
        "my-block.x"
    );
}

#[test]
fn hex_octal_and_binary_integers() {
    assert_eq!(num("{{0x1F}}"), Value::Int(31));
    assert_eq!(num("{{0XfF}}"), Value::Int(255));
    assert_eq!(num("{{0o17}}"), Value::Int(15));
    assert_eq!(num("{{0b101}}"), Value::Int(5));
    assert_eq!(num("{{-0x10}}"), Value::Int(-16));
    assert_eq!(num("{{0xFF_FF}}"), Value::Int(65535));
    assert_eq!(num("{{0x7FFFFFFFFFFFFFFF}}"), Value::Int(i64::MAX));
    assert_eq!(
        num("{{0xFFFFFFFFFFFFFFFF}}"),
        Value::Float(18446744073709551615.0)
    ); // past int64: a float, as in PHP
    for bad in ["{{0x}}", "{{0b12}}", "{{0x1G}}", "{{0o8}}"] {
        has(compile_err(bad), "bad number");
    }
}

#[test]
fn an_underscore_only_stands_between_digits() {
    assert_eq!(num("{{1_000}}"), Value::Int(1000));
    assert_eq!(num("{{1.000_5}}"), Value::Float(1.0005));
    assert_eq!(num("{{1_0.5e1_0}}"), Value::Float(10.5e10));
    for bad in ["{{1_}}", "{{1__0}}", "{{1_.5}}", "{{1._5}}"] {
        has(compile_err(bad), "bad number");
    }
}

#[test]
fn a_negative_number_may_start_with_a_dot() {
    assert_eq!(num("{{-.5}}"), Value::Float(-0.5));
    assert_eq!(num("{{.5}}"), Value::Float(0.5));
    // after a value the `-` is still a subtraction
    let toks = first("{{$a -.5}}")
        .get_path(&["expression", "array"])
        .unwrap()
        .clone();
    assert_eq!(ty_at(&toks, &["1", "value"]), "-");
}

#[test]
fn cli_writes_nothing_when_a_later_input_fails() {
    let dir = std::env::temp_dir().join(format!("tokenize_partial_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (good, bad) = (dir.join("good.rax"), dir.join("bad.rax"));
    std::fs::write(&good, "{{a}}").unwrap();
    std::fs::write(&bad, "{{").unwrap();
    let (out1, out2) = (dir.join("good.json"), dir.join("bad.json"));
    let status = Command::new(env!("CARGO_BIN_EXE_tokenize"))
        .arg(format!("-input[]={}", good.display()))
        .arg(format!("-input[]={}", bad.display()))
        .arg(format!("-output[]={}", out1.display()))
        .arg(format!("-output[]={}", out2.display()))
        .status()
        .unwrap();
    assert!(!status.success());
    assert!(
        !out1.exists(),
        "the first output must not be written when the second input fails"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_leading_zero_makes_an_int_octal() {
    assert_eq!(num("{{0755}}"), Value::Int(493));
    assert_eq!(num("{{-010}}"), Value::Int(-8));
    assert_eq!(num("{{0_17}}"), Value::Int(15));
    assert_eq!(num("{{00}}"), Value::Int(0));
    assert_eq!(num("{{0}}"), Value::Int(0));
    assert_eq!(
        num("{{07777777777777777777777}}"),
        Value::Float(73786976294838206463.0)
    ); // past int64: a float
       // a float stays decimal, as in PHP
    assert_eq!(num("{{0755.5}}"), Value::Float(755.5));
    assert_eq!(num("{{09e1}}"), Value::Float(90.0));
    assert_eq!(num("{{0.5}}"), Value::Float(0.5));
    has(
        compile_err("{{089}}"),
        "bad number '089': a leading 0 makes it octal (digits 0 to 7); write 89",
    );
}

#[test]
fn an_assignment_to_an_element_has_an_index() {
    let var = |src: &str| {
        first(src)
            .get_path(&["variable"])
            .unwrap_or_else(|| panic!("{src} is not a variable"))
            .clone()
    };
    let v = var("{{$data[$two] = 3}}");
    assert_eq!(v.get_path(&["is_assign"]), Some(&Value::Bool(true)));
    assert_eq!(ty_at(&v, &["operator"]), "=");
    assert_eq!(ty_at(&v, &["name"]), "data");
    assert_eq!(ty_at(&v, &["index", "0", "string"]), "$two");
    assert_eq!(ty_at(&v, &["index", "0", "array", "0", "name"]), "two");
    assert_eq!(
        v.get_path(&["value", "array", "0", "value"]),
        Some(&Value::Int(3))
    );
    // several indexes, brackets and `=` inside an index, spaces
    let v = var("{{$data['a]'] [ $b[0] == 1 ] .= 'x'}}");
    assert_eq!(ty_at(&v, &["operator"]), ".=");
    assert_eq!(ty_at(&v, &["index", "0", "string"]), "'a]'");
    assert_eq!(ty_at(&v, &["index", "1", "string"]), "$b[0] == 1");
    assert!(v.get_path(&["index", "2"]).is_none());
    // append to an element
    let v = var("{{$data[$two][] = 3}}");
    assert_eq!(ty_at(&v, &["operator"]), "[]=");
    assert_eq!(ty_at(&v, &["index", "0", "string"]), "$two");
    assert_eq!(ty_at(&var("{{$data[0]++}}"), &["operator"]), "++");
    assert_eq!(ty_at(&var("{{(int) $data[0] = '7'}}"), &["cast"]), "int");
    // not an assignment to an element
    for src in [
        "{{$data[0]}}",
        "{{$data[0] == 1}}",
        "{{$data[$a = 1]}}",
        "{{$data[0] + 1}}",
    ] {
        assert!(first(src).get_path(&["expression"]).is_some(), "{src}");
    }
    for src in ["{{$data}}", "{{$data = 1}}", "{{$data[] = 1}}"] {
        assert!(var(src).get_path(&["index"]).is_none(), "{src}");
    }
    has(compile_err("{{$data[0] = }}"), "missing value after '='");
}

/// The modifiers in the tokens of `v`, as `name(argument,argument)`.
fn mods(v: &Value) -> Vec<String> {
    v.entries()
        .iter()
        .filter(|(_, t)| ty_at(t, &["type"]) == "modifier")
        .map(|(_, t)| {
            let args = t
                .get_path(&["modifier", "argument"])
                .unwrap()
                .entries()
                .iter()
                .map(|(_, a)| ty_at(a, &["string"]))
                .collect::<Vec<_>>();
            format!("{}({})", ty_at(t, &["modifier", "name"]), args.join(","))
        })
        .collect()
}
fn expr_mods(src: &str) -> Vec<String> {
    mods(
        first(src)
            .get_path(&["expression", "array"])
            .unwrap_or_else(|| panic!("{src} is not an expression")),
    )
}

#[test]
fn modifiers_are_tokens_with_arguments() {
    let src = "{{$string|>string.to.upper|>string.to.lower|>string.concat:'23'}}";
    assert_eq!(
        expr_mods(src),
        [
            "string.to.upper()",
            "string.to.lower()",
            "string.concat('23')"
        ]
    );
    let toks = first(src)
        .get_path(&["expression", "array"])
        .unwrap()
        .clone();
    assert_eq!(toks.entries().len(), 4);
    assert_eq!(ty_at(&toks, &["0", "name"]), "string");
    assert_eq!(ty_at(&toks, &["3", "string"]), "|>string.concat:'23'");
    assert_eq!(
        ty_at(
            &toks,
            &["3", "modifier", "argument", "0", "array", "0", "execute"]
        ),
        "23"
    );
    assert_eq!(
        expr_mods("{{$a |> f : 1 : 'b:c|>d' |> g}}"),
        ["f(1,'b:c|>d')", "g()"]
    );
    assert_eq!(expr_mods("{{'a|>b'}}").len(), 0);
    for src in [
        "{{f(1)|>g:2}}",
        "{{$a[0]|>g:2}}",
        "{{(1 + 2)|>g:2}}",
        "{{'x'|>g:2}}",
        "{{$a++|>g:2}}",
    ] {
        assert_eq!(expr_mods(src), ["g(2)"], "{src}");
    }
    assert_eq!(
        mods(
            first("{{$a = $b|>f:1}}")
                .get_path(&["variable", "value", "array"])
                .unwrap()
        ),
        ["f(1)"]
    );
    assert_eq!(
        mods(
            first("{{f($b|>g:1, 2)}}")
                .get_path(&["method", "argument", "0", "array"])
                .unwrap()
        ),
        ["g(1)"]
    );
    assert_eq!(
        mods(
            first("{{[$b|>g:1, 2]}}")
                .get_path(&["expression", "array", "0", "array"])
                .unwrap()
        ),
        ["g(1)"]
    );
}

#[test]
fn a_modifier_argument_is_one_value() {
    for arg in [
        "1",
        "-2.5e-3",
        "0x1F",
        "$a.b",
        "$a[0]['k']",
        "g(1, 'x')",
        "[1, 2]",
        "(1 + 2)",
        "!$a",
        "(int) $a",
        "$a->b(1)->c",
        "A::b",
        "true",
        "word",
        "\"q\"",
    ] {
        assert_eq!(
            expr_mods(&format!("{{{{$x|>f:{arg}:2|>g}}}}")),
            [format!("f({arg},2)"), "g()".into()],
            "{arg}"
        );
        assert_eq!(
            expr_mods(&format!("{{{{$x|>f:{arg} . 'z'}}}}")),
            [format!("f({arg})")],
            "{arg}"
        );
    }
    assert_eq!(expr_mods("{{$a|>f:1+2}}"), ["f(1)"]);
    // the `:` of a ternary
    assert_eq!(expr_mods("{{$x ? $a|>f : 2}}"), ["f()"]);
    assert_eq!(expr_mods("{{$x ? $a|>f:1 : $b|>g : 3}}"), ["f(1)", "g(3)"]);
    assert_eq!(expr_mods("{{$x|>f:1 ? 2 : 3}}"), ["f(1)"]);
    // parentheses inside a ternary have their own `:`
    assert_eq!(expr_mods("{{$x ? ($a|>f : 2) : 3}}"), ["f(2)"]);
    assert_eq!(expr_mods("{{$x ? ($y ? 1 : 2)|>f : 3}}"), ["f()"]);
    assert_eq!(expr_mods("{{($x ? $a|>f : 2)|>g : 3}}"), ["f()", "g(3)"]);
    // a cast belongs to the value after it, whatever that is; other words in parentheses are a value
    for arg in [
        "(int)'5'",
        "(int) g(1)",
        "(int)(1 + 2)",
        "(float) -5",
        "(object)[1]",
        "(string) 5",
        "(bool)(int) $a",
    ] {
        assert_eq!(
            expr_mods(&format!("{{{{$x|>f:{arg}:2}}}}")),
            [format!("f({arg},2)")],
            "{arg}"
        );
    }
    assert_eq!(expr_mods("{{$a|>f:(x) - 1}}"), ["f((x))"]);
    assert_eq!(expr_mods("{{$a|>f:(int) as $y}}"), ["f((int))"]);
    assert_eq!(expr_mods("{{$x ?? $a|>f : 1}}"), ["f(1)"]);
    assert_eq!(expr_mods("{{$x?->a|>f : 1}}"), ["f(1)"]);
}

#[test]
fn a_broken_modifier_is_an_error() {
    has(compile_err("{{|>f}}"), "missing value before '|>'");
    has(compile_err("{{1 + |>f}}"), "missing value before '|>'");
    has(compile_err("{{$a|>}}"), "missing modifier name after '|>'");
    has(
        compile_err("{{$a|>'x'}}"),
        "missing modifier name after '|>'",
    );
    has(
        compile_err("{{$a|>f:}}"),
        "missing argument after ':' in |>f",
    );
    has(
        compile_err("{{$a|>f::1}}"),
        "missing argument after ':' in |>f",
    );
    has(
        compile_err("{{$a|>f(1)}}"),
        "takes its arguments after a ':'",
    );
    has(compile_err("{{$a|>f:$}}"), "empty variable name");
    has(compile_err("{{$a|>f:1_}}"), "bad number");
    has(compile_err("{{$a|>f:[1}}"), "unclosed '['");
    // `|` and `||` are still symbols
    assert_eq!(
        first("{{$a | $b || $c}}")
            .get_path(&["expression", "array"])
            .unwrap()
            .entries()
            .len(),
        5
    );
}

/// The tokens of an expression, or of the value of an assignment: symbols and words as they are, other values as json.
#[track_caller]
fn tokens(src: &str) -> String {
    let tag = first(src);
    let array = tag
        .get_path(&["expression", "array"])
        .or_else(|| tag.get_path(&["variable", "value", "array"]))
        .unwrap_or_else(|| panic!("{src} has no tokens"));
    let text = |t: &Value| match t.get_path(&["value"]) {
        Some(Value::String(s)) => s.to_string(),
        Some(v) => v.to_json(false),
        None => ty_at(t, &["string"]),
    };
    let all: Vec<String> = array.entries().iter().map(|(_, t)| text(t)).collect();
    all.join(" ")
}

#[test]
fn a_minus_after_an_increment_subtracts() {
    // the `-` became part of the number, which left `$a++` and `-1` without an operator between them
    for (src, want) in [
        ("{{$x = $a++ -1}}", "$a ++ - 1"),
        ("{{$a++-1}}", "$a ++ - 1"),
        ("{{$a-- -1}}", "$a -- - 1"),
        ("{{$a[0]++ -.5}}", "$a [0] ++ - 0.5"),
        ("{{$x = $a++ - -1}}", "$a ++ - -1"),
        // before a value `++` is no value itself
        ("{{$b + ++$a -1}}", "$b + ++ $a - 1"),
        ("{{$b * -1}}", "$b * -1"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
    has(compile_err("{{++|>f}}"), "missing value before '|>'");
}

#[test]
fn a_number_may_end_in_a_dot() {
    for (src, want) in [
        ("{{1.}}", "1.0"),
        ("{{$x = 1. + 2}}", "1.0 + 2"),
        ("{{1. -2}}", "1.0 - 2"),
        ("{{-1.}}", "-1.0"),
        ("{{1.e3}}", "1000.0"),
        ("{{1.E-1 + 1.e+2}}", "0.1 + 100.0"),
        ("{{1_000. * 2}}", "1000.0 * 2"),
        ("{{010.}}", "10.0"),
        ("{{(1.)}}", "( 1.0 )"),
        ("{{1. != 2}}", "1.0 != 2"),
        ("{{1. and 2}}", "1.0 and 2"),
        ("{{$x ? 1. : 2}}", "$x ? 1.0 : 2"),
        // before a value the dot still joins two texts
        ("{{1.'a'}}", "1 . 'a'"),
        ("{{1. $a}}", "1 . $a"),
        ("{{1 . 2}}", "1 . 2"),
        ("{{1.foo}}", "1 . foo"),
        ("{{1.5.'a'}}", "1.5 . 'a'"),
        ("{{$a.1.'b'}}", "$a.1 . 'b'"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
    assert_eq!(expr_mods("{{$a|>f:1.:2}}"), ["f(1.,2)"]);
    assert_eq!(expr_mods("{{$a|>f:1.e3 + 2}}"), ["f(1.e3)"]);
    assert_eq!(expr_mods("{{$a|>f:1.'b'}}"), ["f(1)"]);
    has(compile_err("{{1._5}}"), "bad number");
}

#[test]
fn a_power_goes_before_a_minus_sign() {
    for (src, want) in [
        ("{{-2 ** 2}}", "- 2 ** 2"),
        ("{{$x = 3 * -2**2}}", "3 * - 2 ** 2"),
        ("{{-1_0.5e1 ** 2}}", "- 105.0 ** 2"),
        ("{{-0x10 ** 2}}", "- 16 ** 2"),
        ("{{2 ** -1}}", "2 ** -1"),
        ("{{2 ** -1 ** 2}}", "2 ** - 1 ** 2"),
        ("{{(-2) ** 2}}", "( -2 ) ** 2"),
        ("{{-2 * 2}}", "-2 * 2"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
}

#[test]
fn bit_operators_can_assign() {
    for op in ["&=", "|=", "^=", "<<=", ">>="] {
        let v = first(&format!("{{{{$a {op} 1}}}}"));
        assert_eq!(ty_at(&v, &["variable", "operator"]), op);
        assert_eq!(ty_at(&v, &["variable", "value", "string"]), "1");
        let v = first(&format!("{{{{$a['x']{op}$b}}}}"));
        assert_eq!(ty_at(&v, &["variable", "operator"]), op);
        assert_eq!(ty_at(&v, &["variable", "index", "0", "string"]), "'x'");
        // one symbol inside an expression
        let v = tokens(&format!("{{{{$x = $a {op} 1}}}}"));
        assert_eq!(v, format!("$a {op} 1"));
        has(
            compile_err(&format!("{{{{$a {op}}}}}")),
            &format!("missing value after '{op}'"),
        );
    }
    for (src, want) in [
        ("{{$a & 1 | 2 ^ 3}}", "$a & 1 | 2 ^ 3"),
        ("{{$a << 1 >> 2}}", "$a << 1 >> 2"),
        ("{{$a <= 1 && $b >= 2 || $c}}", "$a <= 1 && $b >= 2 || $c"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
}

#[test]
fn unbalanced_parentheses_are_an_error() {
    for src in [
        "{{(1 + 2}}",
        "{{$x = [(1, 2]}}",
        "{{$a[(1] = 2}}",
        "{{((1)}}",
    ] {
        has(compile_err(src), "unclosed '(' (line 1, column 1)");
    }
    for src in ["{{1 + 2)}}", "{{$x = f(1))}}", "{{)(}}", "{{[1)]}}"] {
        has(compile_err(src), "')' without '(' (line 1, column 1)");
    }
    has(compile_err("{{$x = 1]}}"), "']' without '['");
    // parentheses in a string are text
    assert_eq!(
        tokens("{{((1) + ('(' . ')]'))}}"),
        "( ( 1 ) + ( '(' . ')]' ) )"
    );
}

#[test]
fn the_escaped_quote_hint_is_only_given_for_a_tag_that_runs_on() {
    let hint = "this tag runs on past";
    let e = compile_err(r#"{{foo("\"}}", ,1)}}"#);
    has(e.clone(), "empty argument in foo(...)");
    assert!(!e.contains(hint), "{e}");
    // the string that is fine does not hide a later one that is not
    let e = compile_err(r#"{{f('\'}}') . 'C:\'}} it's f(1,,2)}}"#);
    has(e, hint);
    has(compile_err(r"{{'C:\'}} it's {{f(1,,2)}}"), hint);
    // many of them do not make it slow
    let many = format!("{{{{foo({}, ,1)}}}}", vec![r#""\"}}""#; 20_000].join(","));
    has(compile_err(&many), "empty argument in foo(...)");
}

#[test]
fn a_dot_and_digits_after_a_cast_or_a_word_is_a_number() {
    for (src, want) in [
        ("{{$x = (int) .5}}", "( int ) 0.5"),
        ("{{(string).5 . 'a'}}", "( string ) 0.5 . 'a'"),
        ("{{( FLOAT ) .5}}", "( FLOAT ) 0.5"),
        ("{{$a and .5}}", "$a and 0.5"),
        ("{{$a OR .5}}", "$a OR 0.5"),
        ("{{$a xor (int) .5 + 1}}", "$a xor ( int ) 0.5 + 1"),
        ("{{$a instanceof .5}}", "$a instanceof 0.5"),
        // after a value the dot joins
        ("{{(1).5}}", "( 1 ) . 5"),
        ("{{($a) .5}}", "( $a ) . 5"),
        ("{{('int').5}}", "( 'int' ) . 5"),
        ("{{(foo) .5}}", "( foo ) . 5"),
        ("{{(1 + int) .5}}", "( 1 + int ) . 5"),
        ("{{$a .5}}", "$a . 5"),
        ("{{foo .5}}", "foo . 5"),
        ("{{(int) $a .5}}", "( int ) $a . 5"),
        ("{{(int) 1 .5}}", "( int ) 1 . 5"),
        // and a minus stays a symbol
        ("{{(int) -5}}", "( int ) - 5"),
        ("{{$a and -5}}", "$a and - 5"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
}

#[test]
fn a_dot_after_a_number_that_ends_in_a_dot_joins() {
    for (src, want) in [
        ("{{$x = 1. . 2}}", "1.0 . 2"),
        ("{{1..'x'}}", "1.0 . 'x'"),
        ("{{1. .$a}}", "1.0 . $a"),
        ("{{1...1}}", "1.0 . 0.1"),
        ("{{1 . . 2}}", "1 . . 2"),
        // two numbers without an operator in PHP
        ("{{1..5}}", "1 . 0.5"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
    assert_eq!(expr_mods("{{$a|>f:1. . 2}}"), ["f(1.)"]);
}

#[test]
fn a_long_number_is_read_in_linear_time() {
    // every dot looked back over all the digits before it: 3.5 seconds in a release build
    let n = 60_000;
    let src = format!("{{{{$a|>f:{}{}}}}}", "1".repeat(n), ".1".repeat(n));
    let start = std::time::Instant::now();
    has(compile_err(&src), "number too large");
    assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
}

#[test]
fn not_equal_nullsafe_and_spread_are_one_symbol() {
    for (src, want) in [
        ("{{$a <> 1}}", "$a <> 1"),
        ("{{$a<>-1}}", "$a <> -1"),
        ("{{$a <=> 1}}", "$a <=> 1"),
        ("{{$a < 1 > 2}}", "$a < 1 > 2"),
        ("{{$a?->b}}", "$a ?-> b"),
        ("{{$a?->b->c?->d}}", "$a ?-> b -> c ?-> d"),
        ("{{$a ? -1 : 2}}", "$a ? -1 : 2"),
        ("{{$a ?? $b}}", "$a ?? $b"),
        ("{{...$a}}", "... $a"),
        ("{{'a'..5}}", "'a' . 0.5"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
    let v = first("{{f(1, ...$x)}}");
    assert_eq!(
        ty_at(&v, &["method", "argument", "1", "array", "0", "value"]),
        "..."
    );
    let v = first("{{$x = [...$a]}}");
    let spread = ["variable", "value", "array", "0", "array", "1", "value"];
    assert_eq!(ty_at(&v, &spread), "...");
    // part of a modifier's argument, as `->` is, and no start of a ternary
    assert_eq!(expr_mods("{{$a|>f:$b?->c:2}}"), ["f($b?->c,2)"]);
    assert_eq!(expr_mods("{{$a|>f:$b?->c(1)[0] + 1}}"), ["f($b?->c(1)[0])"]);
    assert_eq!(expr_mods("{{$x?->a|>f : 1}}"), ["f(1)"]);
    assert_eq!(expr_mods("{{$x ? $a|>f:1 : 2}}"), ["f(1)"]);
    assert_eq!(expr_mods("{{$a|>f:$b ?-> c}}"), ["f($b)"]);
}

#[test]
fn comments_in_a_tag_are_skipped() {
    for (src, want) in [
        ("{{$x = 1 /* it's \"x */ + 2}}", "1 + 2"),
        ("{{$x = 1 // it's}}", "1"),
        ("{{$x = 1 # (it's}}", "1"),
        ("{{$x = 1 // one\n + 2 # two\r\n + 3}}", "1 + 2 + 3"),
        ("{{/* a */ $x /* b */ = /* c */ 1 /**/}}", "1"),
        ("{{1/* }} */+ 2}}", "1 + 2"),
        ("{{foo/* */bar}}", "foo bar"),
        // text in a string is no comment
        (
            "{{$x = 'http://a' . \"/* # */\"}}",
            "'http://a' . \"/* # */\"",
        ),
        ("{{$x = 'it\\'s // x' // y}}", "'it\\'s // x'"),
        // and these are operators
        ("{{$a / 2 * 3}}", "$a / 2 * 3"),
        ("{{#[a]}}", "# [a]"),
    ] {
        assert_eq!(tokens(src), want, "{src}");
    }
    // the tag keeps its text and size, `string` has a space for each comment
    let v = first("{{$a = 1/* x */+ 2}}");
    assert_eq!(ty_at(&v, &["tag"]), "{{$a = 1/* x */+ 2}}");
    assert_eq!(v.get_path(&["length"]), Some(&Value::Int(20)));
    assert_eq!(ty_at(&v, &["variable", "value", "string"]), "1 + 2");
    // every kind of tag
    let v = first("{{f(1, /* two, */ 3) // x}}");
    assert_eq!(ty_at(&v, &["method", "name"]), "f");
    assert!(v.get_path(&["method", "argument", "2"]).is_none());
    assert_eq!(ty_at(&first("{{/if // x}}"), &["marker", "name"]), "if");
    assert_eq!(expr_mods("{{$a|>f:1 /* : 2 */ : 3}}"), ["f(1,3)"]);
}

#[test]
fn a_tag_with_only_a_comment_gives_no_node() {
    let v = compile("a{{/* it's\n }} */}}b{{// x}}\n{{# y}}c").unwrap();
    let at = |line: &str, n: &str| ty_at(&v, &[line, n, "text"]);
    assert_eq!((at("1", "0"), at("2", "0")), ("a".into(), "b".into()));
    assert_eq!((at("2", "1"), at("3", "0")), ("\n".into(), "c".into()));
    assert_eq!(
        v.get_path(&["2", "0", "column", "start"]),
        Some(&Value::Int(9))
    );
    assert_eq!(
        v.get_path(&["3", "0", "column", "start"]),
        Some(&Value::Int(8))
    );
    assert_eq!(compile("{{/* x */}}").unwrap().to_json(false), "{}");
    // without a comment it is still an error
    has(compile_err("{{ }}"), "empty tag");
}

#[test]
fn a_comment_without_an_end_is_an_error() {
    has(
        compile_err("a\n{{$x = 1 /* }} b"),
        "unterminated comment in the tag at line 2, column 1: the /* at line 2, column 10 has no */",
    );
    has(compile_err("{{1 /*/ }}"), "unterminated comment");
    has(compile_err("{{1 // x"), "unterminated tag at line 1");
    // a quote in a comment does not start a string
    has(
        compile_err("{{/* it's */ 'x}}"),
        "the string at line 1, column 14 runs past",
    );
    // a missing value is not hidden by a comment
    has(compile_err("{{$a = /* 1 */}}"), "missing value after '='");
    // text outside a tag and in a literal block has no comments
    let v = compile("// a /* {{literal}}/* {{# x}}{{/literal}}").unwrap();
    assert_eq!(ty_at(&v, &["1", "0", "text"]), "// a /* ");
    assert_eq!(ty_at(&v, &["1", "2", "text"]), "/* {{# x}}");
}

#[test]
fn a_code_block_gives_the_nodes_of_tags() {
    // without the positions and texts, the nodes are those of the same tags
    fn kinds(source: &str) -> Vec<String> {
        let v = compile(source).unwrap();
        let mut out = vec![];
        for (_, line) in v.entries() {
            for (_, n) in line.entries() {
                let marker = |key: &str| n.get_path(&["marker", key]).map(|x| x.to_json(false));
                if marker("name").as_deref() == Some("\"code\"") {
                    continue;
                }
                assert_eq!(
                    n.get_path(&["is_code"]).is_some(),
                    source.contains("{{code}}")
                );
                out.push(match marker("name") {
                    Some(name) => format!("{name} {}", marker("is_close").unwrap()),
                    None => {
                        let (key, kind) = n.entries().into_iter().last().unwrap();
                        assert!(["method", "variable", "expression"].contains(&&*key));
                        format!("{key} {}", kind.to_json(false))
                    }
                });
            }
        }
        out
    }
    let code =
        "{{code}}if ($a) { $b = 1; } elseif ($c) { $b++; } else if ($d) { } else { $r[] = 2; }
        while($x) { break; } for ($i = 0; $i < 3; $i++) { continue; } return $a;{{/code}}";
    let tags = "{{if($a)}}{{$b = 1}}{{elseif($c)}}{{$b++}}{{elseif($d)}}{{else}}{{$r[] = 2}}{{/if}}{{while($x)}}{{break}}{{/while}}{{for($i = 0; $i < 3; $i++)}}{{continue}}{{/for}}{{return $a}}";
    assert_eq!(kinds(code), kinds(tags));
}

#[test]
fn a_code_block_has_positions() {
    let v =
        compile("a {{code}}\n  if ($a) { // c }}\n    echo 1,\n 'é';\n  }{{ /code }} b").unwrap();
    let at = |path: &[&str], tag: &str, line: &str, length: i64, column: (i64, i64)| {
        let n = v.get_path(path).unwrap();
        assert_eq!(n.get_path(&["tag"]).unwrap().as_str(), Some(tag));
        assert_eq!(n.get_path(&["line"]).unwrap().to_json(false), line);
        assert_eq!(n.get_path(&["length"]).unwrap().as_i64(), Some(length));
        assert_eq!(
            n.get_path(&["column", "start"]).unwrap().as_i64(),
            Some(column.0)
        );
        assert_eq!(
            n.get_path(&["column", "end"]).unwrap().as_i64(),
            Some(column.1)
        );
    };
    at(&["1", "1"], "{{code}}", "1", 8, (3, 11));
    at(&["2", "0"], "if ($a) {", "2", 9, (3, 12));
    at(
        &["3", "0"],
        "echo 1,\n 'é';",
        "{\"start\":3,\"end\":4}",
        13,
        (5, 6),
    );
    at(&["5", "0"], "}", "5", 1, (3, 4));
    at(&["5", "1"], "{{ /code }}", "5", 11, (4, 15));
    assert_eq!(ty_at(&v, &["5", "2", "text"]), " b");
    assert_eq!(ty_at(&v, &["3", "0", "method", "name"]), "echo");
}

#[test]
fn a_code_block_that_is_wrong_is_an_error() {
    for (code, error) in [
        (
            "{{code}} $a = 1;",
            "{{code}} without {{/code}} (line 1, column 1)",
        ),
        (
            "{{code}}\n echo 'it's';{{/code}}",
            "unterminated string in a code block (line 2, column 12)",
        ),
        (
            "{{code}}/* {{/code}}",
            "unterminated comment: /* has no */ (line 1, column 9)",
        ),
        (
            "{{code}}if (1) { echo 1; {{/code}}",
            "the { of 'if' has no } in this code block (line 1, column 9)",
        ),
        (
            "{{code}}while (1){{/code}}",
            "missing '{' after 'while(...)' (line 1, column 18)",
        ),
        (
            "{{code}}if (1) { echo 1 }{{/code}}",
            "missing ';' in a code block (line 1, column 24)",
        ),
        ("{{code}}}{{/code}}", "unexpected '}' in a code block"),
        ("{{code}}{ }{{/code}}", "unexpected '{' in a code block"),
        ("{{code}}do { }{{/code}}", "unexpected '{' in a code block"),
        (
            "{{code}}{{$a}}{{/code}}",
            "a code block holds statements, not tags",
        ),
        ("{{code}}else { }{{/code}}", "'else' without 'if'"),
        (
            "{{code}}if (1) { } else { } else { }{{/code}}",
            "'else' without 'if'",
        ),
        ("{{code}}if 1 { }{{/code}}", "missing '(' after 'if'"),
        ("{{code}}if (1 { }{{/code}}", "unclosed '(' after 'if'"),
        (
            "{{code}}function f(): int { }{{/code}}",
            "has no name of its own",
        ),
        (
            "{{code}}function(): int;{{/code}}",
            "missing '{' after 'function(...)' (line 1, column 24)",
        ),
        ("{{code}}echo;{{/code}}", "missing value after 'echo'"),
        (
            "{{code}}echo 1,;{{/code}}",
            "missing value after ',' in echo",
        ),
        ("{{code}}print 1, 2;{{/code}}", "print takes one value"),
        (
            "{{code}}if (1) echo 1;{{/code}}",
            "missing '{' after 'if(...)' (line 1, column 15)",
        ),
        ("{{code}}if (1);{{/code}}", "missing '{' after 'if(...)'"),
        (
            "{{code}}if (1) { } else echo 1;{{/code}}",
            "missing '{' after 'else' (line 1, column 24)",
        ),
        (
            "{{code}}if (1) { }\nelse if (2) echo 1;{{/code}}",
            "missing '{' after 'elseif(...)' (line 2, column 12)",
        ),
        (
            "{{code}}if (1) { } elseif (2) echo 1;{{/code}}",
            "missing '{' after 'elseif(...)'",
        ),
        (
            "{{code}}for (;;) break;{{/code}}",
            "missing '{' after 'for(...)'",
        ),
        (
            "{{code}}foreach ($a as $b) echo 1;{{/code}}",
            "missing '{' after 'foreach(...)'",
        ),
        (
            "{{code}}case 1:{{/code}}",
            "'case' without 'switch' (line 1, column 9)",
        ),
        ("{{code}}default:{{/code}}", "'default' without 'switch'"),
        (
            "{{code}}switch (1) { case 1: if (1) { case 2: } }{{/code}}",
            "'case' without 'switch'",
        ),
        (
            "{{code}}switch (1) { echo 1; }{{/code}}",
            "a switch starts with 'case ...:' or 'default:' (line 1, column 22)",
        ),
        (
            "{{code}}switch (1) { default: default: }{{/code}}",
            "a switch has one 'default'",
        ),
        (
            "{{code}}switch (1) { case: }{{/code}}",
            "missing value after 'case'",
        ),
        (
            "{{code}}switch (1) { case 1; }{{/code}}",
            "missing ':' after 'case'",
        ),
        (
            "{{code}}switch (1) { case 1 echo 'a:'; }{{/code}}",
            "missing ':' after 'case'",
        ),
        (
            "{{code}}switch (1) { default echo 1; }{{/code}}",
            "missing ':' after 'default'",
        ),
        (
            "{{code}}switch (1) { default 1: }{{/code}}",
            "unexpected '1' after 'default'",
        ),
        (
            "{{code}}switch (1) echo 1;{{/code}}",
            "missing '{' after 'switch(...)'",
        ),
        ("{{code}}switch { }{{/code}}", "missing '(' after 'switch'"),
        (
            "{{code}}switch (1) { case 1:{{/code}}",
            "the { of 'switch' has no }",
        ),
        ("{{code}}foo;{{/code}}", "unknown statement 'foo'"),
        ("{{code}}/if;{{/code}}", "unknown statement '/if'"),
        ("{{code}}$a = ;{{/code}}", "missing value after '='"),
    ] {
        has(compile_err(code), error);
    }
}

#[test]
fn the_end_of_a_block_may_hold_a_comment() {
    for (block, node) in [("code", "echo 'x';"), ("literal", "{{$x}}")] {
        for end in [
            "/B /* c */",
            "/B // c",
            "/B # c\n",
            " /* c */ /B /**/ ",
            "/B/* } */",
        ] {
            let end = end.replace('B', block);
            let v = compile(&format!("{{{{{block}}}}}{node}{{{{{end}}}}}y{{{{1}}}}"))
                .unwrap_or_else(|e| panic!("{end}: {e}"));
            assert_eq!(ty_at(&v, &["1", "2", "marker", "name"]), block, "{end}");
        }
        // not a comment, or not the end
        for end in ["/B x", "/B /* {{ */", "/Bc"] {
            let end = end.replace('B', block);
            has(compile_err(&format!("{{{{{block}}}}}{{{{{end}}}}}")), block);
        }
    }
    has(
        compile_err("{{code}}{{/code /* c}}"),
        "unterminated comment: /* has no */ (line 1, column 17)",
    );
    has(
        compile_err("{{literal}}{{/literal /* c}}"),
        "{{literal}} without {{/literal}}",
    );
    // many unfinished comments are read once each
    let many = format!(
        "{{{{literal}}}}{}*/{{{{/literal}}}}",
        "{{/literal /*".repeat(100_000)
    );
    compile(&many).unwrap();
}

#[test]
fn a_switch_gives_nodes() {
    let v = compile("{{code}}switch ($a) {\ncase 1 :\ndefault:\n}{{/code}}").unwrap();
    let text = |path: &[&str]| get(&v, path).to_json(false);
    assert_eq!(ty_at(&v, &["1", "1", "method", "name"]), "switch");
    assert_eq!(ty_at(&v, &["2", "0", "tag"]), "case 1 :");
    assert_eq!(ty_at(&v, &["2", "0", "method", "name"]), "case");
    assert_eq!(
        text(&["2", "0", "method", "argument", "0", "array", "0", "value"]),
        "1"
    );
    assert_eq!(ty_at(&v, &["3", "0", "tag"]), "default:");
    assert_eq!(ty_at(&v, &["3", "0", "marker", "name"]), "default");
    assert_eq!(ty_at(&v, &["4", "0", "marker", "name"]), "switch");
    assert_eq!(text(&["4", "0", "marker", "is_close"]), "true");
}

#[test]
fn a_file_in_a_function_folder_is_code() {
    let dir = std::env::temp_dir().join(format!("raxon_function_file_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Function")).unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        compile_file(path.to_str().unwrap())
    };
    let code = "// {{/code}}\nfunction($a): string {\n    return $a;\n}\n";
    // the nodes are those of a code block, without its two tags; only the places differ
    let nodes = write("Function/f.rax", code).unwrap();
    let node = |line: &str| nodes.get_path(&[line]).unwrap().to_json(false);
    assert!(
        node("2").contains(r#""column":{"start":1,"end":23},"is_code":true"#),
        "{}",
        node("2")
    );
    assert!(node("3").contains(r#""tag":"return $a;""#), "{}", node("3"));
    assert!(node("4").contains(r#""is_close":true"#), "{}", node("4"));
    assert!(nodes.get_path(&["1"]).is_none());
    // a byte order mark is skipped, and an empty file has no nodes
    let bom = write("Function/f.rax", &format!("\u{feff}{code}")).unwrap();
    assert_eq!(bom.to_json(false), nodes.to_json(false));
    assert_eq!(write("Function/f.rax", " \n").unwrap().to_json(false), "{}");
    // in another folder it is a template: text
    let text = write("f.rax", "function(): int { return 1; }").unwrap();
    assert!(text.to_json(false).contains(r#""text":"function(): int"#));
    // tags are an error, also those of a code block
    for tag in ["{{function(): int}}", "{{code}}", "/* a */ {{/code}}"] {
        let e = write("Function/f.rax", &format!("\n{tag}")).unwrap_err();
        assert!(e.contains("a function file is code, without tags"), "{e}");
        assert!(e.contains("(line 2, column "), "{e}");
    }
    let e = write("Function/f.rax", "function(): int {\n return 'a; }").unwrap_err();
    assert!(
        e.contains("unterminated string in a code block (line 2, column 9)"),
        "{e}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

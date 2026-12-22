//! Every error the compiler, executor, JSON reader and CLI can return has a test here.
//! Each assertion checks the message text, so a site cannot silently change or disappear.
use raxon_compile::interp::arith;
use raxon_compile::{compile, json, Interpreter, Value};
use std::path::PathBuf;
use std::process::Command;

fn tmp(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("raxon_err_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (f, c) in files {
        if let Some(p) = std::path::Path::new(f).parent() {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        std::fs::write(d.join(f), c).unwrap();
    }
    d
}

fn run_err(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap_err()
}
fn compile_err(src: &str) -> String {
    compile(src).unwrap_err()
}

#[track_caller]
fn has(got: String, want: &str) {
    assert!(got.contains(want), "expected '{want}' in error: {got}");
}

fn json_err(s: &str) -> String {
    json::parse(s).unwrap_err()
}

fn run_json_err(s: &str) -> String {
    Interpreter::new()
        .run_value(&json::parse(s).unwrap())
        .unwrap_err()
}

// ------------------------------------------------------------ compiler (parser.rs, expr.rs)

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

// ------------------------------------------------------------ json.rs

#[test]
fn json_errors() {
    has(json_err("{} x"), "trailing data at");
    has(json_err(""), "unexpected end");
    has(json_err("   "), "unexpected end");
    has(json_err("{\"a\" 1}"), "expected ':' at");
    has(json_err("{\"a\": 1 \"b\": 2}"), "expected ',' or '}' at");
    has(json_err("{\"a\": 1"), "expected ',' or '}' at");
    has(json_err("[1 2]"), "expected ',' or ']' at");
    has(json_err("[1, 2"), "expected ',' or ']' at");
    has(json_err("{1: 2}"), "expected string at");
    has(json_err("[nope]"), "bad token 'nope'");
    has(json_err("\"abc"), "unterminated string");
    has(json_err("\"abc\\"), "bad escape");
    has(json_err("\"\\u12\""), "bad \\u");
    has(json_err("\"\\u12"), "bad \\u");
    has(json_err("\"\\uZZZZ\""), "bad \\u");
}

#[test]
fn json_valid_escapes_still_parse() {
    assert_eq!(
        json::parse("\"a\\n\\t\\r\\b\\f\\u0041\\\"\"").unwrap(),
        Value::from("a\n\t\r\u{8}\u{c}A\"")
    );
}

// ------------------------------------------------------------ interp.rs: expression parser

#[test]
fn expr_unexpected_token() {
    has(run_err("{{1 2}}"), "unexpected '2' in expression");
    has(run_err("{{*}}"), "unexpected '*' in expression");
    has(run_err("{{$a = 1 )}}"), "')' without '('");
}

#[test]
fn expr_unexpected_end() {
    has(run_err("{{1 +}}"), "unexpected end of expression");
    has(run_err("{{!}}"), "unexpected end of expression");
    has(run_err("{{$a = }}"), "missing value after '='");
}

#[test]
fn expr_ternary_and_paren() {
    has(run_err("{{true ? 1}}"), "expected ':' in ternary");
    has(run_err("{{(1 + 2}}"), "unclosed '('");
}

#[test]
fn expr_bad_array_in_compiled_json() {
    has(
        run_json_err(r#"{"1":[{"expression":{"array":[{"type":"array","array":[]}]}}]}"#),
        "bad array",
    );
}

#[test]
fn expr_error_inside_method_argument_and_array() {
    has(run_err("{{count(1 2)}}"), "unexpected '2' in expression");
    has(run_err("{{[1, 2 3]}}"), "unexpected");
}

// ------------------------------------------------------------ interp.rs: compiled json shape

#[test]
fn compiled_json_shape() {
    let mut i = Interpreter::new();
    has(
        i.run_value(&Value::array(vec![])).unwrap_err(),
        "compiled json must be an object keyed by line number",
    );
    has(run_json_err(r#"{"x":[]}"#), "bad line key 'x'");
    has(run_json_err(r#"{"1":5}"#), "line 1: expected array");
    has(
        run_json_err(r#"{"1":[{"nothing":1}]}"#),
        "line 1: unknown node",
    );
    has(run_json_err(r#"{"4":[{"foo":1}]}"#), "line 4: unknown node");
}

#[test]
fn compiled_json_variable_errors() {
    has(
        run_json_err(r#"{"1":[{"variable":{"name":"a","operator":"="}}]}"#),
        "missing value",
    );
    let ok = r#"{"1":[{"variable":{"name":"a","operator":"@=","value":{"array":[{"type":"int","value":1,"execute":1}]}}}]}"#;
    has(run_json_err(ok), "unknown operator @=");
}

// ------------------------------------------------------------ interp.rs: block structure

#[test]
fn if_errors() {
    has(run_err("{{if(true)}}x"), "if without {{/if}} (line 1)");
    has(
        run_err("{{if(true)}}a{{else}}b"),
        "if without {{/if}} (line 1)",
    );
    has(run_err("{{if(1)}}a{{elseif(2)}}b"), "if without {{/if}}");
    has(
        run_err("{{if(1, 2)}}{{/if}}"),
        "expected exactly one condition (line 1)",
    );
    has(run_err("{{if()}}{{/if}}"), "expected exactly one condition");
    has(
        run_err("{{if(true)}}{{elseif(1, 2)}}{{/if}}"),
        "expected exactly one condition",
    );
}

#[test]
fn stray_terminators() {
    has(run_err("{{/if}}"), "unexpected {{/if}}");
    has(run_err("{{else}}"), "unexpected {{else}}");
    has(run_err("{{elseif(true)}}"), "unexpected {{elseif}}");
    has(run_err("{{/while}}"), "unexpected {{/while}}");
    has(
        run_err("{{if(true)}}{{/while}}{{/if}}"),
        "if without {{/if}}",
    );
}

#[test]
fn loop_terminator_errors() {
    has(
        run_err("{{while(true)}}x"),
        "while without {{/while}} (line 1)",
    );
    has(
        run_err("{{while(1, 2)}}{{/while}}"),
        "expected exactly one condition",
    );
    has(
        run_err("{{for($i = 0; $i < 1; $i++)}}x"),
        "for without {{/for}} (line 1)",
    );
    has(
        run_err("{{foreach([1] as $x)}}"),
        "foreach without {{/foreach}} (line 1)",
    );
    has(
        run_err("{{function($a): mixed}}x"),
        "function without {{/function}} (line 1)",
    );
    has(
        run_err("{{while(true)}}{{/for}}"),
        "while without {{/while}}",
    );
}

#[test]
fn foreach_syntax_errors() {
    let usage = "foreach expects 'list as $value' or 'list as $key => $value'";
    has(run_err("{{foreach()}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1], [2])}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] $x)}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] as 5)}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] as $k => 5)}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] as 5 => $v)}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] as $k, $v)}}{{/foreach}}"), usage);
    has(run_err("{{foreach([1] as)}}{{/foreach}}"), usage);
    has(
        run_err("{{foreach(1 2 as $x)}}{{/foreach}}"),
        "unexpected '2' in expression",
    );
}

#[test]
fn for_syntax_errors() {
    let usage = "for expects 'init; condition; step'";
    has(run_err("{{for()}}{{/for}}"), usage);
    has(run_err("{{for($i = 0; $i < 3)}}{{/for}}"), usage);
    has(run_err("{{for($i = 0; $i < 3; $i++; 5)}}{{/for}}"), usage);
    has(
        run_err("{{for(1; true; $i++)}}{{/for}}"),
        "expected a variable assignment",
    );
    has(
        run_err("{{for($i = 0; true; 2)}}{{/for}}"),
        "expected a variable assignment",
    );
    has(
        run_err("{{for($i; true;)}}{{/for}}"),
        "expected an operator after the variable",
    );
    has(
        run_err("{{for($i = 0; true; $i + 1)}}{{/for}}"),
        "unsupported statement near '+'",
    );
    has(
        run_err("{{for($i ++ 3; true;)}}{{/for}}"),
        "unsupported statement near '++'",
    );
    has(
        run_err("{{for($i =; true;)}}{{/for}}"),
        "unsupported statement near '='",
    );
    has(
        run_err("{{for($i == 1; true;)}}{{/for}}"),
        "unsupported statement near '=='",
    );
    has(
        run_err("{{for($i = 0; 1 2; $i++)}}{{/for}}"),
        "unexpected '2' in expression",
    );
    has(
        run_err("{{for($i = 0 1; true;)}}{{/for}}"),
        "unexpected '1' in expression",
    );
}

#[test]
fn function_syntax_errors() {
    has(
        run_err("{{function(1)}}{{/function}}"),
        "function parameters must be variables (line 1)",
    );
    has(
        run_err("{{function($a, 'b')}}{{/function}}"),
        "function parameters must be variables",
    );
    has(
        run_err("{{function($a 5)}}{{/function}}"),
        "expected '=' after parameter",
    );
    has(
        run_err("{{function($a = )}}{{/function}}"),
        "unexpected end of expression",
    );
    has(
        run_err("{{function($a = 1 2)}}{{/function}}"),
        "unexpected '2' in expression",
    );
}

#[test]
fn declared_block_without_end() {
    let mut i = Interpreter::new();
    i.config.set("block", Value::array(vec!["bold".into()]));
    has(
        i.run_source("{{bold()}}hi").unwrap_err(),
        "bold without {{/bold}} (line 1)",
    );
    let mut i = Interpreter::new();
    i.config.set("block", Value::array(vec!["bold".into()]));
    has(
        i.run_source("{{/other}}").unwrap_err(),
        "'other' is not declared in the config 'block' entry",
    );
}

#[test]
fn config_block_errors() {
    let mut i = Interpreter::new();
    i.config.set("block", Value::array(vec![Value::Int(1)]));
    has(
        i.run_source("x").unwrap_err(),
        "config 'block' list must contain only names",
    );
    let mut i = Interpreter::new();
    i.config.set("block", Value::Int(5));
    has(
        i.run_source("x").unwrap_err(),
        "config 'block' must be a list of names or a name => function map",
    );
    let mut i = Interpreter::new();
    i.config.set("block", Value::from("x"));
    has(
        i.run_source("x").unwrap_err(),
        "config 'block' must be a list",
    );
    let mut i = Interpreter::new();
    i.config.set("block", json::parse(r#"{"a": 1}"#).unwrap());
    has(
        i.run_source("x").unwrap_err(),
        "config 'block.a' must be a function name",
    );
    // the same check guards every entry point
    let mut i = Interpreter::new();
    i.config.set("block", Value::Int(5));
    has(
        i.run_value(&json::parse("{}").unwrap()).unwrap_err(),
        "config 'block' must be",
    );
    let d = tmp("cfgblock", &[("a.rax", "x")]);
    has(
        i.run_file(d.join("a.rax")).unwrap_err(),
        "config 'block' must be",
    );
}

// ------------------------------------------------------------ interp.rs: arithmetic and casts

#[test]
fn division_and_modulo_by_zero() {
    has(run_err("{{1 / 0}}"), "division by zero (line 1)");
    has(run_err("{{1 % 0}}"), "modulo by zero (line 1)");
    has(run_err("{{1.5 / 0}}"), "division by zero");
    has(run_err("{{1 / 0.0}}"), "division by zero");
    has(run_err("{{1.5 % 0}}"), "modulo by zero");
    has(run_err("{{$a = 4}}{{$a /= 0}}"), "division by zero");
    has(run_err("{{$a = 4}}{{$a %= 0}}"), "modulo by zero");
}

#[test]
fn not_numeric() {
    has(run_err("{{'a' - 1}}"), "'a' is not numeric");
    has(run_err("{{'abc' * 2}}"), "'abc' is not numeric");
    has(run_err("{{[1] - 1}}"), "array is not numeric");
    has(run_err("{{1 - ['a' => 1]}}"), "array is not numeric");
    has(run_err("{{-'x'}}"), "'x' is not numeric");
    has(run_err("{{+[1]}}"), "array is not numeric");
    has(run_err("{{(int)'x'}}"), "'x' is not numeric");
    has(run_err("{{(float)[1]}}"), "array is not numeric");
    has(run_err("{{$a = [1]}}{{$a++}}"), "array is not numeric");
    has(run_err("{{$a = 'x'}}{{$a--}}"), "not numeric");
    has(run_err("{{$a = 'x'}}{{$a -= 1}}"), "not numeric");
    has(run_err("{{$a = 'x'}}{{$a *= 2}}"), "not numeric");
}

#[test]
fn arith_unknown_operator() {
    has(
        arith("@", &Value::Int(1), &Value::Int(2)).unwrap_err(),
        "unknown operator @",
    );
    has(
        arith("@", &Value::Float(1.0), &Value::Int(2)).unwrap_err(),
        "unknown operator @",
    );
    has(
        arith("@", &Value::Int(1), &Value::Float(2.0)).unwrap_err(),
        "unknown operator @",
    );
    has(
        arith("+", &Value::array(vec![]), &Value::Int(1)).unwrap_err(),
        "array is not numeric",
    );
}

#[test]
fn unknown_cast() {
    has(run_err("{{(foo)$a}}"), "unknown cast (foo)");
    has(run_err("{{$a = 1}}{{(bar)$a = 2}}"), "unknown cast (bar)");
}

// ------------------------------------------------------------ interp.rs: runtime

#[test]
fn step_limit_in_every_loop_kind() {
    // burn almost all of the 5,000,000 steps, then trip the limit in each construct
    let burn = "{{for($b = 0; $b < 4999980; $b++)}}{{/for}}";
    let filler: String = (0..40).map(|_| "{{$a = 1}}").collect();
    let array = format!(
        "[{}]",
        (0..60).map(|n| n.to_string()).collect::<Vec<_>>().join(",")
    );
    let cases = [
        format!("{burn}{filler}"),
        format!("{burn}{{{{foreach({array} as $x)}}}}{{{{/foreach}}}}"),
        format!("{burn}{{{{for($i = 0; $i < 60; $i++)}}}}{{{{/for}}}}"),
        format!("{burn}{{{{$i = 0}}}}{{{{while($i < 60)}}}}{{{{$i++}}}}{{{{/while}}}}"),
        "{{$i = 0}}{{while(true)}}{{/while}}".to_string(),
        "{{for($i = 0;; $i++)}}{{/for}}".to_string(),
    ];
    for src in &cases {
        has(run_err(src), "step limit exceeded (infinite loop?)");
    }
}

#[test]
fn foreach_needs_collection() {
    has(
        run_err("{{foreach(5 as $x)}}{{/foreach}}"),
        "foreach expects an array or object",
    );
    has(
        run_err("{{foreach('abc' as $x)}}{{/foreach}}"),
        "foreach expects an array or object (line 1)",
    );
    has(
        run_err("{{foreach(true as $k => $v)}}{{/foreach}}"),
        "foreach expects an array or object",
    );
}

#[test]
fn function_tag_outside_function_file() {
    has(
        run_err("{{function($a): mixed}}{{/function}}"),
        "function() can only be used in its own function file",
    );
}

#[test]
fn builtin_argument_errors() {
    for f in [
        "count", "length", "upper", "lower", "json", "type", "config",
    ] {
        has(
            run_err(&format!("{{{{{f}()}}}}")),
            &format!("{f}() expects 1 argument, got 0"),
        );
        // an extra argument used to be ignored
        has(
            run_err(&format!("{{{{{f}(1, 2)}}}}")),
            &format!("{f}() expects 1 argument, got 2"),
        );
    }
}

#[test]
fn require_argument_errors() {
    has(
        run_err("{{require()}}"),
        "require() expects 1 or 2 arguments, got 0",
    );
    has(
        run_err("{{require(1, 2, 3)}}"),
        "require() expects 1 or 2 arguments, got 3",
    );
    for data in ["1", "'text'", "[1, 2]", "$missing"] {
        has(
            run_err(&format!("{{{{require('a.rax', {data})}}}}")),
            "require() expects an object of variables as argument 2",
        );
    }
}

#[test]
fn errors_are_tagged_with_the_line() {
    has(run_err("a\nb\n{{1 / 0}}"), "division by zero (line 3)");
    has(
        run_err("a\n{{if(true)}}\n  {{$x = 1 % 0}}\n{{/if}}"),
        "modulo by zero (line 3)",
    );
    has(
        run_err("{{foreach([1] as $x)}}\n{{1 / 0}}\n{{/foreach}}"),
        "(line 2)",
    );
}

// ------------------------------------------------------------ interp.rs: functions and require

#[test]
fn unknown_function() {
    has(run_err("{{nope()}}"), "unknown function 'nope'");
    has(run_err("{{1 + nope(2)}}"), "unknown function 'nope'");
    has(run_err("{{$a = nope()}}"), "unknown function 'nope'");
}

#[test]
fn function_file_errors() {
    let d = tmp(
        "funcs",
        &[
            (
                "Function/add.rax",
                "{{function($a, $b): mixed}}{{return $a + $b}}{{/function}}",
            ),
            ("Function/empty.rax", "just text"),
            (
                "Function/broken.rax",
                "{{function($a): mixed}}{{return $a +}}{{/function}}",
            ),
            (
                "Function/badtag.rax",
                "{{function($a): mixed}}{{return 'x}}{{/function}}",
            ),
            (
                "Function/boom.rax",
                "{{function($a): mixed}}{{return 1 / $a}}{{/function}}",
            ),
            (
                "Function/defaulterr.rax",
                "{{function($a = 1 / 0): mixed}}{{return $a}}{{/function}}",
            ),
            (
                "Function/deep.rax",
                "{{function($n): mixed}}{{return deep($n + 1)}}{{/function}}",
            ),
            (
                "Function/unclosed.rax",
                "{{function($a): mixed}}{{return $a}}",
            ),
        ],
    );
    let mut i = Interpreter::new();
    i.base_dir = d.clone();
    has(
        i.run_source("{{add()}}").unwrap_err(),
        "missing argument $a for add()",
    );
    has(
        i.run_source("{{add(1)}}").unwrap_err(),
        "missing argument $b for add()",
    );
    has(
        i.run_source("{{empty()}}").unwrap_err(),
        "empty.rax: no {{function(...)}} block",
    );
    has(i.run_source("{{broken(1)}}").unwrap_err(), "broken.rax");
    has(
        i.run_source("{{broken(1)}}").unwrap_err(),
        "unexpected end of expression",
    );
    has(i.run_source("{{badtag(1)}}").unwrap_err(), "badtag.rax");
    has(
        i.run_source("{{unclosed(1)}}").unwrap_err(),
        "function without {{/function}}",
    );
    let e = i.run_source("{{boom(0)}}").unwrap_err();
    has(e.clone(), "division by zero");
    has(e, "(in boom())");
    has(
        i.run_source("{{defaulterr()}}").unwrap_err(),
        "division by zero",
    );
    has(
        i.run_source("{{deep(1)}}").unwrap_err(),
        "recursion limit exceeded in deep()",
    );
}

#[test]
fn function_search_path_errors() {
    let d = tmp("search", &[("main.rax", "{{only()}}")]);
    let mut i = Interpreter::new();
    i.function_dirs.push(d.join("nowhere"));
    has(
        i.run_file(d.join("main.rax")).unwrap_err(),
        "unknown function 'only'",
    );
}

#[test]
fn block_call_errors() {
    let d = tmp(
        "blocks",
        &[(
            "Function/wrap.rax",
            "{{function($x): mixed}}{{return $content . $x}}{{/function}}",
        )],
    );
    let mut i = Interpreter::new();
    i.base_dir = d.clone();
    has(
        i.run_source("{{wrap()}}body{{/wrap}}").unwrap_err(),
        "missing argument $x for wrap()",
    );
    has(
        i.run_source("{{ghost(1)}}body{{/ghost}}").unwrap_err(),
        "unknown function 'ghost'",
    );
    has(
        i.run_source("{{wrap(1 2)}}body{{/wrap}}").unwrap_err(),
        "unexpected '2' in expression",
    );
    has(
        i.run_source("{{wrap(1)}}{{1 / 0}}{{/wrap}}").unwrap_err(),
        "division by zero",
    );
}

#[test]
fn require_errors() {
    let d = tmp(
        "require",
        &[
            ("self.rax", "{{require('self.rax')}}"),
            ("bad.json", "{ not json"),
            ("broken.rax", "{{1 +}}"),
            ("badtag.rax", "{{ 'oops }}"),
            ("unterminated.rax", "{{if(true)}}"),
            ("good.rax", "ok"),
        ],
    );
    let mut i = Interpreter::new();
    i.base_dir = d.clone();
    has(
        i.run_source("{{require('missing.rax')}}").unwrap_err(),
        "missing.rax",
    );
    has(
        i.run_source("{{require('bad.json')}}").unwrap_err(),
        "expected string at 2",
    );
    has(
        i.run_source("{{require('broken.rax')}}").unwrap_err(),
        "unexpected end of expression",
    );
    has(
        i.run_source("{{require('badtag.rax')}}").unwrap_err(),
        "unterminated",
    );
    has(
        i.run_source("{{require('unterminated.rax')}}").unwrap_err(),
        "if without {{/if}}",
    );
    has(
        i.run_source("{{require('self.rax')}}").unwrap_err(),
        "recursion limit exceeded",
    );
    has(i.run_source("{{require(missing)}}").unwrap_err(), "missing");
    assert_eq!(i.run_source("{{require('good.rax')}}").unwrap(), "ok");
}

#[test]
fn run_file_errors() {
    let d = tmp(
        "runfile",
        &[("broken.rax", "{{$a = 'x}}"), ("dir/keep", "")],
    );
    let mut i = Interpreter::new();
    has(i.run_file(d.join("absent.rax")).unwrap_err(), "absent.rax");
    has(
        i.run_file(d.join("broken.rax")).unwrap_err(),
        "unterminated",
    );
    has(i.run_file(d.join("dir")).unwrap_err(), "dir");
    std::fs::write(d.join("bad.json"), "[1,").unwrap();
    has(
        i.run_file(d.join("bad.json")).unwrap_err(),
        "unexpected end",
    );
}

#[test]
fn interpreter_usable_after_an_error() {
    let mut i = Interpreter::new();
    has(i.run_source("{{1 / 0}}").unwrap_err(), "division by zero");
    assert_eq!(i.run_source("{{1 + 1}}").unwrap(), "2");
    has(
        i.run_source("{{foreach([1] as $x)}}{{1 / 0}}{{/foreach}}")
            .unwrap_err(),
        "division by zero",
    );
    assert_eq!(i.run_source("a{{2 * 2}}").unwrap(), "a4");
}

// ------------------------------------------------------------ main.rs (the command line)

struct Cli {
    code: Option<i32>,
    out: String,
    err: String,
}

fn cli(args: &[&str]) -> Cli {
    let o = Command::new(env!("CARGO_BIN_EXE_compile"))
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
    fails(cli(&[]), 2, "usage: compile <file.rax|file.json> [output]");
    fails(cli(&["-set=a=1"]), 2, "usage:");
    // the options of the original program
    fails(cli(&["-compile", "a.rax"]), 1, "unknown option '-compile'");
    fails(
        cli(&["-tokenize", "a.rax"]),
        1,
        "unknown option '-tokenize'",
    );
}

#[test]
fn cli_compile_errors() {
    let d = tmp(
        "cli_compile",
        &[("bad.rax", "{{$a = 'x}}"), ("ok.rax", "{{$a = 1}}")],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(cli(&[&p("missing.rax")]), 1, "error: ");
    fails(cli(&[&p("bad.rax")]), 1, "unterminated");
    // output path is a directory, so the write fails
    fails(cli(&[&p("ok.rax"), d.to_str().unwrap()]), 1, "error: ");
}

#[test]
fn cli_run_argument_errors() {
    let d = tmp(
        "cli_run",
        &[
            ("a.rax", "hi"),
            ("bad.json", "{oops"),
            ("data.json", "{\"x\": 1}"),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(cli(&[]), 2, "usage: compile <file.rax|file.json>");
    fails(cli(&["-functions"]), 1, "-functions needs a directory");
    fails(
        cli(&["-data"]),
        1,
        "-data needs a file: -data=file or -data[]=file",
    );
    fails(
        cli(&[&format!("-data={}", p("nope.json")), &p("a.rax")]),
        1,
        "nope.json",
    );
    fails(
        cli(&[&format!("-data={}", p("bad.json")), &p("a.rax")]),
        1,
        "bad.json",
    );
    fails(cli(&["-set"]), 1, "-set needs name=value");
    fails(
        cli(&["-set=novalue", &p("a.rax")]),
        1,
        "-set= needs name=value, as in -set=name=value",
    );
    fails(cli(&["-set=", &p("a.rax")]), 1, "-set= needs name=value");
    fails(
        cli(&["-functions=", &p("a.rax")]),
        1,
        "-functions= needs a directory",
    );
    // the old forms with a space
    fails(
        cli(&[&p("a.rax"), "-set", "x=1"]),
        1,
        "-set needs name=value: -set=name=value",
    );
    fails(
        cli(&[&p("a.rax"), "-functions", "dir"]),
        1,
        "-functions needs a directory: -functions=dir",
    );
    fails(
        cli(&[&p("a.rax"), "out.txt", "third.rax"]),
        1,
        "unexpected argument 'third.rax'",
    );
    fails(cli(&["--config", &p("data.json")]), 1, "error: ");
}

#[test]
fn cli_run_errors_from_the_program() {
    let d = tmp(
        "cli_prog",
        &[("div.rax", "a\n{{1 / 0}}"), ("missing.rax", "{{nope()}}")],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(cli(&[&p("div.rax")]), 1, "division by zero (line 2)");
    fails(cli(&[&p("missing.rax")]), 1, "unknown function 'nope'");
    fails(cli(&[&p("absent.rax")]), 1, "absent.rax");
}

#[test]
fn cli_success_paths_still_work() {
    let d = tmp(
        "cli_ok",
        &[
            ("a.rax", "{{$n}}|{{type($n)}}|{{config('x')}}"),
            ("data.json", "{\"x\": 7}"),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for (set, want) in [
        ("n=5", "5|int|7"),
        ("n=2.5", "2.5|float|7"),
        ("n=true", "true|boolean|7"),
        ("n=null", "|null|7"),
        ("n=abc", "abc|string|7"),
        ("n=false", "false|boolean|7"),
    ] {
        let c = cli(&[
            &p("a.rax"),
            &format!("-data={}", p("data.json")),
            &format!("-set={set}"),
        ]);
        assert_eq!(c.code, Some(0), "{}", c.err);
        assert_eq!(c.out, want);
    }
    let out = d.join("out.txt");
    assert_eq!(
        cli(&[&p("a.rax"), out.to_str().unwrap(), "-set=n=5"]).code,
        Some(0)
    );
    assert_eq!(std::fs::read_to_string(out).unwrap(), "5|int|");
}

// ------------------------------------------------------------ limits: call depth, expression depth, stack

const TOO_DEEP: &str = "expression nested deeper than 1024 levels";

fn parens(n: usize) -> String {
    format!("{}1{}", "(".repeat(n), ")".repeat(n))
}

#[test]
fn call_depth_limit_is_4096() {
    let d = tmp("depth", &[("Function/rec.rax",
        "{{function($n): mixed}}\n{{if($n > 0)}}\n{{return rec($n - 1)}}\n{{/if}}\n{{return 'done'}}\n{{/function}}")]);
    let mut i = Interpreter::new();
    i.base_dir = d;
    assert_eq!(i.run_source("{{rec(0)}}").unwrap(), "done");
    assert_eq!(i.run_source("{{rec(4095)}}").unwrap(), "done"); // 4096 nested calls: the deepest allowed
    let e = i.run_source("{{rec(4096)}}").unwrap_err();
    has(e.clone(), "recursion limit exceeded in rec()");
    // the chain of frames stays short instead of repeating "(in rec())" thousands of times
    assert_eq!(e.matches("(in rec())").count(), 5, "{e}");
    assert!(e.ends_with(" ..."), "{e}");
    assert!(e.len() < 200, "{e}");
}

#[test]
fn error_frames_list_only_the_innermost_five() {
    let d = tmp(
        "frames",
        &[
            (
                "Function/a.rax",
                "{{function(): mixed}}{{return b()}}{{/function}}",
            ),
            (
                "Function/b.rax",
                "{{function(): mixed}}{{return c()}}{{/function}}",
            ),
            (
                "Function/c.rax",
                "{{function(): mixed}}{{return 1 / 0}}{{/function}}",
            ),
        ],
    );
    let mut i = Interpreter::new();
    i.base_dir = d;
    let e = i.run_source("{{a()}}").unwrap_err();
    assert!(
        e.ends_with("division by zero (line 1) (in c()) (in b()) (in a())"),
        "{e}"
    );
}

#[test]
fn require_recursion_hits_the_same_limit() {
    let d = tmp("reqdepth", &[("self.rax", "{{require('self.rax')}}")]);
    let mut i = Interpreter::new();
    i.base_dir = d;
    has(
        i.run_source("{{require('self.rax')}}").unwrap_err(),
        "recursion limit exceeded",
    );
}

#[test]
fn nested_parentheses_are_capped_at_1024() {
    assert_eq!(run_ok(&format!("{{{{{}}}}}", parens(1024))), "1");
    has(run_err(&format!("{{{{{}}}}}", parens(1025))), TOO_DEEP);
    has(run_err(&format!("{{{{{}}}}}", parens(5000))), TOO_DEEP);
}

#[test]
fn long_operator_chains_are_capped() {
    let chain = |n: usize| vec!["1"; n + 1].join(" + ");
    assert_eq!(run_ok(&format!("{{{{{}}}}}", chain(1000))), "1001");
    has(run_err(&format!("{{{{{}}}}}", chain(1100))), TOO_DEEP);
    has(run_err(&format!("{{{{{}}}}}", chain(20000))), TOO_DEEP);
    let coalesce = vec!["null"; 1100].join(" ?? ");
    has(run_err(&format!("{{{{{coalesce} ?? 1}}}}")), TOO_DEEP);
}

#[test]
fn chains_and_nesting_add_up() {
    // 800 nested parentheses around a chain of 300 operators is 1100 levels deep
    let inner = vec!["1"; 301].join(" + ");
    has(
        run_err(&format!(
            "{{{{{}{inner}{}}}}}",
            "(".repeat(800),
            ")".repeat(800)
        )),
        TOO_DEEP,
    );
}

#[test]
fn nested_unary_and_casts_are_capped() {
    assert_eq!(run_ok(&format!("{{{{{}true}}}}", "!".repeat(1000))), "true");
    has(
        run_err(&format!("{{{{{}true}}}}", "!".repeat(1100))),
        TOO_DEEP,
    );
    has(
        run_err(&format!("{{{{{}1}}}}", "- ".repeat(1100))),
        TOO_DEEP,
    );
    has(
        run_err(&format!("{{{{{}1}}}}", "(int)".repeat(1100))),
        TOO_DEEP,
    );
}

#[test]
fn nested_ternaries_are_capped() {
    let then = format!("{}2{}", "1 ? ".repeat(1100), " : 3".repeat(1100));
    has(run_err(&format!("{{{{{then}}}}}")), TOO_DEEP);
    let els = format!("{}9", "0 ? 1 : ".repeat(1100));
    has(run_err(&format!("{{{{{els}}}}}")), TOO_DEEP);
    assert_eq!(run_ok(&format!("{{{{{}9}}}}", "0 ? 1 : ".repeat(100))), "9");
}

#[test]
fn nested_calls_and_arrays_are_capped_by_the_tokenizer() {
    let calls = |n: usize| format!("{}1{}", "count(".repeat(n), ")".repeat(n));
    let arrays = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
    // the compiler rejects them, on the caller's own stack
    has(compile_err(&format!("{{{{{}}}}}", calls(1100))), TOO_DEEP);
    has(compile_err(&format!("{{{{{}}}}}", arrays(1100))), TOO_DEEP);
    has(
        compile_err(&format!("{{{{$a = {}}}}}", arrays(5000))),
        TOO_DEEP,
    );
    // and the counter is restored afterwards, so a following compile works
    assert!(compile(&format!("{{{{{}}}}}", calls(100))).is_ok());
    assert!(compile(&format!("{{{{{}}}}}", arrays(100))).is_ok());
    assert!(compile(&format!("{{{{{}}}}}", calls(100))).is_ok());
    has(run_err(&format!("{{{{{}}}}}", calls(1100))), TOO_DEEP);
    assert_eq!(
        run_ok(&format!("{{{{json({})}}}}", arrays(100)))
            .matches('[')
            .count(),
        100
    );
}

#[test]
fn nesting_budget_is_shared_between_calls_arrays_and_parentheses() {
    // 800 nested calls, each with 300 nested parentheses inside the innermost argument: 1100 levels
    let src = format!(
        "{{{{{}{}{}}}}}",
        "count(".repeat(800),
        parens(300),
        ")".repeat(800)
    );
    has(run_err(&src), TOO_DEEP);
}

#[test]
fn deep_array_in_compiled_json_is_rejected_by_the_parser() {
    // an array token nested n deep, written by hand: the compiler never produces it
    let nested = |n: usize| {
        let mut tok = r#"{"type":"int","value":1,"execute":1}"#.to_string();
        let (open, close) = (
            r#"{"type":"symbol","value":"["}"#,
            r#"{"type":"symbol","value":"]"}"#,
        );
        for _ in 0..n {
            tok = format!(r#"{{"type":"array","array":[{open},{tok},{close}]}}"#);
        }
        format!(r#"{{"1":[{{"expression":{{"array":[{tok}]}}}}]}}"#)
    };
    // each token level is 2 JSON levels (an object holding an array), so the JSON reader (1000 levels) allows about 497
    // tokens: less than the default expression depth (1024). The parser's own check is tested with a lower depth.
    let mut i = Interpreter::new();
    i.max_expr_depth = 256;
    has(
        i.run_value(&json::parse(&nested(300)).unwrap())
            .unwrap_err(),
        "expression nested deeper than 256 levels",
    );
    // reading 1000 JSON levels needs about 2.2 MB in a debug build, more than a test thread has
    let deep = nested(600);
    let e = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || json::parse(&deep).unwrap_err())
        .unwrap()
        .join()
        .unwrap();
    has(e, "nested deeper than 1000 levels");
}

#[test]
fn deep_but_allowed_expression_runs_without_overflowing_the_stack() {
    // 1024 levels evaluated in a debug build, from a 2 MB test thread: only the big interpreter stack makes this safe
    let src = format!("{{{{{}}}}}", parens(1024));
    assert_eq!(
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || run_ok(&src))
            .unwrap()
            .join()
            .unwrap(),
        "1"
    );
}

fn run_ok(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn cli_reports_a_failed_interpreter_thread() {
    // limit the address space so the interpreter stack cannot be reserved (the limit is in kB)
    let limit_kb = if cfg!(debug_assertions) {
        100_000
    } else {
        20_000
    };
    let d = tmp("ulimit", &[("a.rax", "hi")]);
    let exe = env!("CARGO_BIN_EXE_compile");
    let o = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -v {limit_kb} && exec '{exe}' run '{}'",
            d.join("a.rax").display()
        ))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{err}");
    let want = format!(
        "cannot start the interpreter thread ({} MB stack)",
        raxon_compile::interp::STACK_SIZE >> 20
    );
    assert!(err.contains(&want), "{err}");
}

// ------------------------------------------------------------ -limit.stack.size

use raxon_compile::interp::{parse_size, STACK_SIZE};

#[test]
fn parse_size_accepts_bytes_and_suffixes() {
    assert_eq!(parse_size("67108864").unwrap(), 64 << 20);
    assert_eq!(parse_size("64M").unwrap(), 64 << 20);
    assert_eq!(parse_size("64m").unwrap(), 64 << 20);
    assert_eq!(parse_size("64MB").unwrap(), 64 << 20);
    assert_eq!(parse_size("2g").unwrap(), 2 << 30);
    assert_eq!(parse_size("2048K").unwrap(), 2 << 20);
    assert_eq!(parse_size("1024kb").unwrap(), 1 << 20);
    assert_eq!(parse_size(" 8M ").unwrap(), 8 << 20);
    assert_eq!(parse_size("1048576b").unwrap(), 1 << 20);
}

#[test]
fn parse_size_errors() {
    for bad in ["", "M", "abc", "-5M", "1.5M", "64X", "64 M", "6 4M", "0x10"] {
        has(
            parse_size(bad).unwrap_err(),
            &format!("invalid stack size '{bad}'"),
        );
    }
    has(parse_size("0").unwrap_err(), "too small (minimum 1M)");
    has(parse_size("512K").unwrap_err(), "too small (minimum 1M)");
    has(parse_size("1023k").unwrap_err(), "too small");
    has(
        parse_size("99999999999999999999").unwrap_err(),
        "invalid stack size",
    );
    has(parse_size("99999999999999G").unwrap_err(), "is too large");
}

#[test]
fn interpreter_stack_size_field() {
    let mut i = Interpreter::new();
    assert_eq!(i.stack_size, STACK_SIZE);
    i.stack_size = 16 << 20;
    assert_eq!(i.run_source("{{1 + 1}}").unwrap(), "2");
    // a stack that cannot be reserved is an error, not a crash
    i.stack_size = usize::MAX / 2;
    has(
        i.run_source("{{1 + 1}}").unwrap_err(),
        "cannot start the interpreter thread",
    );
}

#[test]
fn cli_stack_size_flag() {
    let d = tmp("cli_stack", &[("a.rax", "hi {{1 + 2}}"), ("Function/rec.rax",
        "{{function($n): mixed}}{{if($n > 0)}}{{return rec($n - 1)}}{{/if}}{{return 'done'}}{{/function}}"), ("r.rax", "{{rec(30)}}")]);
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for flags in [
        vec!["-limit.stack.size=64M"],
        vec!["-limit.stack.size=64m"],
        vec!["-limit.stack.size=1048576"],
        vec!["-limit.stack.size=4M"],
    ] {
        let mut args: Vec<&str> = vec![];
        args.extend(&flags);
        let a = p("a.rax");
        args.push(&a);
        let c = cli(&args);
        assert_eq!(c.code, Some(0), "{flags:?}: {}", c.err);
        assert_eq!(c.out, "hi 3");
    }
    // the flag may come after the file, and a small stack is enough for a shallow recursion
    let c = cli(&[&p("r.rax"), "-limit.stack.size=8M"]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(c.out, "done");
}

#[test]
fn cli_stack_size_errors() {
    let d = tmp("cli_stack_err", &[("a.rax", "hi")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    fails(
        cli(&[&a, "-limit.stack.size"]),
        1,
        "-limit.stack.size needs a size",
    );
    fails(cli(&[&a, "-limit.stack.size="]), 1, "invalid stack size ''");
    fails(
        cli(&[&a, "-limit.stack.size=abc"]),
        1,
        "invalid stack size 'abc'",
    );
    fails(
        cli(&[&a, "-limit.stack.size=12Q"]),
        1,
        "invalid stack size '12Q'",
    );
    fails(
        cli(&[&a, "-limit.stack.size=100K"]),
        1,
        "too small (minimum 1M)",
    );
    fails(
        cli(&[&a, "-limit.stack.size=99999999999999G"]),
        1,
        "is too large",
    );
    fails(
        cli(&[&a, "-limit.stack.size=-1"]),
        1,
        "invalid stack size '-1'",
    );
    // the old names are unknown options
    fails(
        cli(&[&a, "--stack_size=32M"]),
        1,
        "unknown option '--stack_size=32M'",
    );
    fails(
        cli(&[&a, "-limit.stack_size=32M"]),
        1,
        "unknown option '-limit.stack_size=32M'",
    );
    fails(
        cli(&[&a, "-limit.stack_size"]),
        1,
        "unknown option '-limit.stack_size'",
    );
}

#[cfg(target_os = "linux")]
#[test]
fn cli_stack_size_too_big_for_the_machine() {
    let d = tmp("cli_stack_big", &[("a.rax", "hi")]);
    let exe = env!("CARGO_BIN_EXE_compile");
    let o = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -v 200000 && exec '{exe}' run '{}' -limit.stack.size=1G",
            d.join("a.rax").display()
        ))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(
        err.contains("cannot start the interpreter thread (1024 MB stack)"),
        "{err}"
    );
}

// ------------------------------------------------------------ limits in the config (-data) file

fn with_limit(limit: &str) -> Interpreter {
    let mut i = Interpreter::new();
    i.config
        .merge(json::parse(&format!("{{\"limit\": {limit}}}")).unwrap());
    i
}

const REC: &str =
    "{{function($n): mixed}}{{if($n > 0)}}{{return rec($n - 1)}}{{/if}}{{return 'done'}}{{/function}}";

#[test]
fn config_limit_call_depth() {
    let d = tmp("cfg_depth", &[("Function/rec.rax", REC)]);
    let mut i = with_limit(r#"{"call": {"depth": 10}}"#);
    i.base_dir = d.clone();
    assert_eq!(i.run_source("{{rec(9)}}").unwrap(), "done");
    has(
        i.run_source("{{rec(10)}}").unwrap_err(),
        "recursion limit exceeded in rec()",
    );
    // a larger depth than the default
    let mut i = with_limit(r#"{"call": {"depth": 1500}, "stack": {"size": "512M"}}"#);
    i.base_dir = d.clone();
    assert_eq!(i.run_source("{{rec(1499)}}").unwrap(), "done");
    has(
        i.run_source("{{rec(1500)}}").unwrap_err(),
        "recursion limit exceeded",
    );
    // the config overrides the field, and the field applies without a config entry
    let mut i = Interpreter::new();
    i.base_dir = d;
    i.max_depth = 5;
    has(
        i.run_source("{{rec(5)}}").unwrap_err(),
        "recursion limit exceeded",
    );
    i.config
        .merge(json::parse(r#"{"limit": {"call": {"depth": 50}}}"#).unwrap());
    assert_eq!(i.run_source("{{rec(20)}}").unwrap(), "done");
}

#[test]
fn config_limit_expression_depth() {
    let mut i = with_limit(r#"{"expression": {"depth": 20}}"#);
    assert_eq!(
        i.run_source(&format!("{{{{{}}}}}", parens(20))).unwrap(),
        "1"
    );
    has(
        i.run_source(&format!("{{{{{}}}}}", parens(21)))
            .unwrap_err(),
        "expression nested deeper than 20 levels",
    );
    let mut i = with_limit(r#"{"expression": {"depth": 600}}"#);
    assert_eq!(
        i.run_source(&format!("{{{{{}}}}}", parens(600))).unwrap(),
        "1"
    );
    has(
        i.run_source(&format!("{{{{{}}}}}", parens(601)))
            .unwrap_err(),
        "deeper than 600 levels",
    );
    // calls and arrays are limited by the same setting (the tokenizer counts one more level than the parser)
    let mut i = with_limit(r#"{"expression": {"depth": 10}}"#);
    has(
        i.run_source(&format!(
            "{{{{{}1{}}}}}",
            "count(".repeat(30),
            ")".repeat(30)
        ))
        .unwrap_err(),
        "deeper than 10 levels",
    );
    // the field works too, and a config-less run afterwards is back to the default 1024
    let mut i = Interpreter::new();
    i.max_expr_depth = 8;
    has(
        i.run_source(&format!("{{{{{}}}}}", parens(9))).unwrap_err(),
        "deeper than 8 levels",
    );
    let mut j = Interpreter::new();
    assert_eq!(
        j.run_source(&format!("{{{{{}}}}}", parens(1024))).unwrap(),
        "1"
    );
}

#[test]
fn config_limit_does_not_leak_between_runs() {
    let mut i = with_limit(r#"{"expression": {"depth": 5}, "call": {"depth": 3}}"#);
    has(
        i.run_source(&format!("{{{{{}}}}}", parens(6))).unwrap_err(),
        "deeper than 5 levels",
    );
    i.config
        .merge(json::parse(r#"{"limit": {"expression": {"depth": 100}}}"#).unwrap());
    assert_eq!(
        i.run_source(&format!("{{{{{}}}}}", parens(50))).unwrap(),
        "1"
    );
    // compile() on this thread still uses the default
    assert!(compile(&format!("{{{{{}}}}}", parens(100))).is_ok());
}

#[test]
fn config_limit_stack_size() {
    let mut i = with_limit(r#"{"stack": {"size": "64M"}}"#);
    assert_eq!(i.run_source("{{1 + 1}}").unwrap(), "2");
    let mut i = with_limit(r#"{"stack": {"size": 67108864}}"#);
    assert_eq!(i.run_source("{{1 + 1}}").unwrap(), "2");
    let mut i = with_limit(r#"{"stack": {"size": "9999999G"}}"#);
    has(
        i.run_source("1").unwrap_err(),
        "cannot start the interpreter thread",
    );
}

#[test]
fn config_limit_errors() {
    let run = |limit: &str| with_limit(limit).run_source("x").unwrap_err();
    has(run("5"), "config 'limit' must be an object");
    has(run("[1]"), "config 'limit' must be an object");
    has(run(r#""64M""#), "config 'limit' must be an object");
    has(
        run(r#"{"stack": {"size": true}}"#),
        "config 'limit.stack.size' must be a size",
    );
    has(
        run(r#"{"stack": {"size": 1.5}}"#),
        "config 'limit.stack.size' must be a size",
    );
    has(
        run(r#"{"stack": {"size": []}}"#),
        "config 'limit.stack.size' must be a size",
    );
    has(
        run(r#"{"stack": {"size": "lots"}}"#),
        "config 'limit.stack.size': invalid stack size 'lots'",
    );
    has(
        run(r#"{"stack": {"size": "100K"}}"#),
        "config 'limit.stack.size': stack size '100K' is too small",
    );
    has(
        run(r#"{"stack": {"size": 5}}"#),
        "config 'limit.stack.size': stack size '5' is too small",
    );
    has(
        run(r#"{"call": {"depth": 0}}"#),
        "config 'limit.call.depth' must be an integer from 1 to 100000",
    );
    has(
        run(r#"{"call": {"depth": -4}}"#),
        "config 'limit.call.depth' must be an integer",
    );
    has(
        run(r#"{"call": {"depth": 100001}}"#),
        "config 'limit.call.depth' must be an integer",
    );
    has(
        run(r#"{"call": {"depth": "9"}}"#),
        "config 'limit.call.depth' must be an integer",
    );
    has(
        run(r#"{"call": {"depth": 2.5}}"#),
        "config 'limit.call.depth' must be an integer",
    );
    has(
        run(r#"{"expression": {"depth": 0}}"#),
        "config 'limit.expression.depth' must be an integer from 1 to 100000",
    );
    has(
        run(r#"{"expression": {"depth": null}}"#),
        "config 'limit.expression.depth' must be an integer",
    );
    has(run(r#"{"depth": 5}"#), "unknown config 'limit.depth' (use stack.size, call.depth, expression.depth, string.size or steps)");
    // the old name, and a `call` entry of the wrong shape
    has(run(r#"{"call_depth": 9}"#), "unknown config 'limit.call_depth' (use stack.size, call.depth, expression.depth, string.size or steps)");
    has(
        run(r#"{"call": 9}"#),
        "config 'limit.call' must be an object, as in {\"depth\": 500}",
    );
    has(
        run(r#"{"call": {"deep": 9}}"#),
        "unknown config 'limit.call.deep' (use depth)",
    );
    assert_eq!(
        with_limit(r#"{"call": {}}"#).run_source("ok").unwrap(),
        "ok"
    );
    for old in ["stack_size", "expression_depth"] {
        has(run(&format!(r#"{{"{old}": 1}}"#)), &format!("unknown config 'limit.{old}' (use stack.size, call.depth, expression.depth, string.size or steps)"));
    }
    has(
        run(r#"{"stack": "32M"}"#),
        "config 'limit.stack' must be an object, as in {\"size\": \"32M\"}",
    );
    has(
        run(r#"{"stack": {"depth": 1}}"#),
        "unknown config 'limit.stack.depth' (use size)",
    );
    has(
        run(r#"{"expression": 9}"#),
        "config 'limit.expression' must be an object, as in {\"depth\": 128}",
    );
    has(
        run(r#"{"expression": {"size": 9}}"#),
        "unknown config 'limit.expression.size' (use depth)",
    );
    assert_eq!(
        with_limit(r#"{"stack": {}, "expression": {}}"#)
            .run_source("ok")
            .unwrap(),
        "ok"
    );
    // a null entry means "not set", and an empty one changes nothing
    assert_eq!(with_limit("null").run_source("ok").unwrap(), "ok");
    assert_eq!(with_limit("{}").run_source("ok").unwrap(), "ok");
    // every entry point checks it
    let mut i = with_limit("5");
    has(
        i.run_value(&json::parse("{}").unwrap()).unwrap_err(),
        "config 'limit' must be an object",
    );
    let d = tmp("cfg_limit_file", &[("a.rax", "x")]);
    has(
        i.run_file(d.join("a.rax")).unwrap_err(),
        "config 'limit' must be an object",
    );
}

#[test]
fn cli_limits_from_the_data_file() {
    let d = tmp(
        "cli_limits",
        &[
            ("Function/rec.rax", REC),
            ("r.rax", "{{rec(20)}}"),
            ("deep.json", r#"{"limit": {"call": {"depth": 10}}}"#),
            (
                "wide.json",
                r#"{"limit": {"call": {"depth": 5000}, "stack": {"size": "1G"}, "expression": {"depth": 300}}}"#,
            ),
            ("bad.json", r#"{"limit": {"call": {"depth": 0}}}"#),
            ("size.json", r#"{"limit": {"stack": {"size": "64M"}}}"#),
            ("tiny.json", r#"{"limit": {"stack": {"size": "100K"}}}"#),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(
        cli(&[&p("r.rax"), &format!("-data={}", p("deep.json"))]),
        1,
        "recursion limit exceeded in rec()",
    );
    let c = cli(&[&p("r.rax"), &format!("-data={}", p("wide.json"))]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    fails(
        cli(&[&p("r.rax"), &format!("-data={}", p("bad.json"))]),
        1,
        "config 'limit.call.depth' must be an integer",
    );
    fails(
        cli(&[&p("r.rax"), &format!("-data={}", p("tiny.json"))]),
        1,
        "config 'limit.stack.size': stack size '100K' is too small",
    );
    assert_eq!(
        cli(&[&p("r.rax"), &format!("-data={}", p("size.json"))]).out,
        "done"
    );
    // the flag overrides the file, whatever the order: the file's 100K would be rejected, the flag's 64M is fine
    let (tiny, r) = (format!("-data={}", p("tiny.json")), p("r.rax"));
    for a in [
        vec!["-limit.stack.size=64M", &tiny, &r],
        vec![&tiny, &r, "-limit.stack.size=64M"],
    ] {
        let c = cli(&a);
        assert_eq!(c.code, Some(0), "{a:?}: {}", c.err);
        assert_eq!(c.out, "done");
    }
}

#[test]
fn config_limit_steps() {
    let count = "{{for($i = 0; $i < 100; $i++)}}{{/for}}done";
    let mut i = with_limit(r#"{"steps": 50}"#);
    has(
        i.run_source(count).unwrap_err(),
        "step limit exceeded (infinite loop?)",
    );
    let mut i = with_limit(r#"{"steps": 1000}"#);
    assert_eq!(i.run_source(count).unwrap(), "done");
    // every construct counts: plain statements, for, while and foreach
    let mut i = with_limit(r#"{"steps": 30}"#);
    let statements: String = (0..40).map(|_| "{{$a = 1}}").collect();
    for src in [
        statements.as_str(),
        "{{for($i = 0;; $i++)}}{{/for}}",
        "{{while(true)}}{{/while}}",
        "{{foreach([1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36] as $x)}}{{/foreach}}",
    ] {
        has(i.run_source(src).unwrap_err(), "step limit exceeded");
    }
    // each run starts counting again
    let mut i = with_limit(r#"{"steps": 60}"#);
    for _ in 0..5 {
        assert_eq!(
            i.run_source("{{for($i = 0; $i < 20; $i++)}}{{/for}}ok")
                .unwrap(),
            "ok"
        );
    }
    // a limit above the default
    let mut i = with_limit(r#"{"steps": 6000000}"#);
    assert_eq!(
        i.run_source("{{for($i = 0; $i < 5100000; $i++)}}{{/for}}done")
            .unwrap(),
        "done"
    );
    // the field, overridden by the config
    let mut i = Interpreter::new();
    i.max_steps = 10;
    has(i.run_source(count).unwrap_err(), "step limit exceeded");
    i.config
        .merge(json::parse(r#"{"limit": {"steps": 1000}}"#).unwrap());
    assert_eq!(i.run_source(count).unwrap(), "done");
}

#[test]
fn config_limit_steps_errors() {
    let run = |limit: &str| with_limit(limit).run_source("x").unwrap_err();
    has(
        run(r#"{"steps": 0}"#),
        "config 'limit.steps' must be a positive integer",
    );
    has(
        run(r#"{"steps": -1}"#),
        "config 'limit.steps' must be a positive integer",
    );
    has(
        run(r#"{"steps": "5"}"#),
        "config 'limit.steps' must be a positive integer",
    );
    has(
        run(r#"{"steps": 1.5}"#),
        "config 'limit.steps' must be a positive integer",
    );
    has(
        run(r#"{"steps": null}"#),
        "config 'limit.steps' must be a positive integer",
    );
    has(
        run(r#"{"steps": true}"#),
        "config 'limit.steps' must be a positive integer",
    );
}

#[test]
fn cli_steps_from_the_data_file() {
    let d = tmp(
        "cli_steps",
        &[
            ("loop.rax", "{{for($i = 0; $i < 1000; $i++)}}{{/for}}done"),
            ("low.json", r#"{"limit": {"steps": 100}}"#),
            ("high.json", r#"{"limit": {"steps": 5000}}"#),
            ("bad.json", r#"{"limit": {"steps": 0}}"#),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(
        cli(&[&p("loop.rax"), &format!("-data={}", p("low.json"))]),
        1,
        "step limit exceeded",
    );
    assert_eq!(
        cli(&[&p("loop.rax"), &format!("-data={}", p("high.json"))]).out,
        "done"
    );
    assert_eq!(cli(&[&p("loop.rax")]).out, "done");
    fails(
        cli(&[&p("loop.rax"), &format!("-data={}", p("bad.json"))]),
        1,
        "config 'limit.steps' must be a positive integer",
    );
}

#[test]
fn cli_old_double_dash_names_are_rejected_with_a_hint() {
    let d = tmp("cli_old_flags", &[("a.rax", "hi")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    fails(
        cli(&[&a, "--functions", "dir"]),
        1,
        "'--functions' is now '-functions=dir'",
    );
    fails(
        cli(&["--functions", "dir", &a]),
        1,
        "'--functions' is now '-functions=dir'",
    );
    fails(
        cli(&[&a, "--set", "x=1"]),
        1,
        "'--set' is now '-set=name=value'",
    );
}

#[test]
fn cli_functions_and_set_options() {
    let d = tmp(
        "cli_new_flags",
        &[
            ("main.rax", "{{shout($x)}}"),
            (
                "lib/shout.rax",
                "{{function($a): mixed}}{{return upper($a)}}{{/function}}",
            ),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    let c = cli(&[
        &p("main.rax"),
        &format!("-functions={}", p("lib")),
        "-set=x=hello",
    ]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(c.out, "HELLO");
    let c = cli(&[
        "-set=x=abc",
        &format!("-functions={}", p("lib")),
        &p("main.rax"),
    ]);
    assert_eq!(c.out, "ABC");
}

// ------------------------------------------------------------ -tokenize (compile to json) and -compile (compile and execute)

#[test]
fn cli_compile_executes_to_stdout_or_into_a_file() {
    let d = tmp(
        "cli_compile_opt",
        &[
            ("a.rax", "{{$n}}|{{config('x')}}"),
            ("data.json", "{\"x\": 7}"),
            ("div.rax", "a\n{{1 / 0}}"),
            ("main.rax", "{{shout($x)}}"),
            (
                "lib/shout.rax",
                "{{function($a): mixed}}{{return upper($a)}}{{/function}}",
            ),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    // stdout, the same as run
    let a = cli(&[
        &p("a.rax"),
        &format!("-data={}", p("data.json")),
        "-set=n=5",
    ]);
    let b = cli(&[
        &p("a.rax"),
        &format!("-data={}", p("data.json")),
        "-set=n=5",
    ]);
    assert_eq!((a.code, a.out.as_str()), (Some(0), "5|7"));
    assert_eq!((b.code, b.out.as_str()), (Some(0), "5|7"));
    // a file: nothing on stdout, the output in the file; the output name may come before the options or after
    let out = d.join("out.txt");
    for args in [
        vec![
            &p("a.rax"),
            out.to_str().unwrap(),
            &format!("-data={}", p("data.json")),
            "-set=n=6",
        ],
        vec![
            &p("a.rax"),
            &format!("-data={}", p("data.json")),
            "-set=n=6",
            out.to_str().unwrap(),
        ],
        vec![
            &p("a.rax"),
            out.to_str().unwrap(),
            &format!("-data={}", p("data.json")),
            "-set=n=6",
        ],
    ] {
        let _ = std::fs::remove_file(&out);
        let c = cli(&args);
        assert_eq!(
            (c.code, c.out.as_str()),
            (Some(0), ""),
            "{args:?}: {}",
            c.err
        );
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "6|7");
    }
    let c = cli(&[
        &p("main.rax"),
        &format!("-functions={}", p("lib")),
        "-set=x=hi",
        "-limit.stack.size=16M",
    ]);
    assert_eq!(c.out, "HI");
    // errors: a failed run writes no file
    let _ = std::fs::remove_file(&out);
    fails(
        cli(&[&p("div.rax"), out.to_str().unwrap()]),
        1,
        "division by zero (line 2)",
    );
    assert!(!out.exists());
    fails(cli(&[&p("div.rax")]), 1, "division by zero (line 2)");
    fails(cli(&[]), 2, "usage: compile <file.rax|file.json> [output]");
    fails(
        cli(&[&p("a.rax"), "-functions"]),
        1,
        "-functions needs a directory",
    );
    fails(
        cli(&[&p("a.rax"), "--set", "x=1"]),
        1,
        "'--set' is now '-set=name=value'",
    );
    // the output path cannot be written (it is a directory)
    fails(cli(&[&p("a.rax"), d.to_str().unwrap()]), 1, "error: ");
    // a .json made by the program `tokenize` runs too
    let json = d.join("a.json");
    std::fs::write(
        &json,
        compile(&std::fs::read_to_string(p("a.rax")).unwrap())
            .unwrap()
            .to_json(true),
    )
    .unwrap();
    assert_eq!(cli(&[json.to_str().unwrap(), "-set=n=1"]).out, "1|");
}

// ------------------------------------------------------------ -input= / -input[]= and -output= / -output[]=

fn setup_io(name: &str) -> (PathBuf, impl Fn(&str) -> String) {
    let d = tmp(
        name,
        &[
            ("a.rax", "A{{1 + 1}}"),
            ("b.rax", "B{{2 * 3}}"),
            ("c.rax", "C{{$x}}"),
            ("bad.rax", "{{ $x"),
            ("div.rax", "{{1 / 0}}"),
        ],
    );
    let dir = d.clone();
    (d, move |f: &str| dir.join(f).to_string_lossy().to_string())
}

#[test]
fn input_option_single_file() {
    let (d, p) = setup_io("io_single");
    // -compile: the same as the plain argument, to stdout and to a file
    assert_eq!(cli(&[&format!("-input={}", p("a.rax"))]).out, "A2");
    assert_eq!(cli(&[&format!("-input={}", p("a.rax"))]).out, "A2");
    let out = d.join("o.txt");
    let c = cli(&[&format!("-input={}", p("a.rax")), out.to_str().unwrap()]);
    assert_eq!((c.code, c.out.as_str()), (Some(0), ""));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "A2");
    let _ = std::fs::remove_file(&out);
    let c = cli(&[
        &format!("-input={}", p("a.rax")),
        &format!("-output={}", out.display()),
    ]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "A2");
    // options anywhere, together with the other options
    let c = cli(&[
        "-set=x=9",
        &format!("-input={}", p("c.rax")),
        "-limit.stack.size=16M",
    ]);
    assert_eq!(c.out, "C9");
}

#[test]
fn input_array_runs_every_file_on_its_own_interpreter() {
    let (d, p) = setup_io("io_array");
    let args = |extra: &[&str]| -> Vec<String> {
        let mut a: Vec<String> = vec![
            format!("-input[]={}", p("a.rax")),
            format!("-input[]={}", p("b.rax")),
        ];
        a.extend(extra.iter().map(|s| s.to_string()));
        a
    };
    let run = |a: Vec<String>| {
        let r: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
        cli(&r)
    };
    // stdout: one output after the other
    assert_eq!(run(args(&[])).out, "A2B6");
    // one output file per input
    let (o1, o2) = (d.join("o1.txt"), d.join("o2.txt"));
    let c = run(args(&[
        &format!("-output[]={}", o1.display()),
        &format!("-output[]={}", o2.display()),
    ]));
    assert_eq!((c.code, c.out.as_str()), (Some(0), ""), "{}", c.err);
    assert_eq!(std::fs::read_to_string(&o1).unwrap(), "A2");
    assert_eq!(std::fs::read_to_string(&o2).unwrap(), "B6");
    // a variable set in the first file is not visible in the second (own interpreter), -set reaches both
    let (d2, p2) = setup_io("io_array_vars");
    std::fs::write(d2.join("set.rax"), "{{$v = 5}}").unwrap();
    std::fs::write(d2.join("get.rax"), "[{{$v}}|{{$w}}]").unwrap();
    let c = cli(&[
        &format!("-input[]={}", p2("set.rax")),
        &format!("-input[]={}", p2("get.rax")),
        "-set=w=7",
    ]);
    assert_eq!(c.out, "[|7]");
    // one entry is fine too
    assert_eq!(cli(&[&format!("-input[]={}", p("a.rax"))]).out, "A2");
}

#[test]
fn first_failing_input_stops_the_rest() {
    let (d, p) = setup_io("io_stop");
    let (o1, o2) = (d.join("s1.txt"), d.join("s2.txt"));
    let c = cli(&[
        &format!("-input[]={}", p("a.rax")),
        &format!("-input[]={}", p("div.rax")),
        &format!("-input[]={}", p("b.rax")),
        &format!("-output[]={}", o1.display()),
        &format!("-output[]={}", o2.display()),
        &format!("-output[]={}", d.join("s3.txt").display()),
    ]);
    assert_eq!(c.code, Some(1));
    assert!(c.err.contains("division by zero"), "{}", c.err);
    assert_eq!(std::fs::read_to_string(&o1).unwrap(), "A2"); // finished before the failure
    assert!(!o2.exists() && !d.join("s3.txt").exists());
    fails(
        cli(&[
            &format!("-input[]={}", p("a.rax")),
            &format!("-input[]={}", p("bad.rax")),
        ]),
        1,
        "unterminated tag",
    );
}

#[test]
fn input_and_output_option_errors() {
    let (d, p) = setup_io("io_errors");
    let i = |f: &str| format!("-input={}", p(f));
    let ia = |f: &str| format!("-input[]={}", p(f));
    // malformed options
    {
        fails(
            cli(&["-input"]),
            1,
            "-input needs a file: -input=file or -input[]=file",
        );
        fails(cli(&["-input[]"]), 1, "-input needs a file");
        fails(cli(&["-input="]), 1, "-input= needs a file");
        fails(cli(&["-input[]="]), 1, "-input[]= needs a file");
        fails(cli(&[&i("a.rax"), "-output"]), 1, "-output needs a file");
        fails(cli(&[&i("a.rax"), "-output="]), 1, "-output= needs a file");
        fails(
            cli(&[&i("a.rax"), &i("b.rax")]),
            1,
            "-input= was given twice; use -input[]= for several files",
        );
        fails(
            cli(&[&i("a.rax"), &ia("b.rax")]),
            1,
            "-input= and -input[]= cannot be mixed",
        );
        fails(
            cli(&[&ia("a.rax"), &i("b.rax")]),
            1,
            "-input= and -input[]= cannot be mixed",
        );
        fails(
            cli(&[&i("a.rax"), "-output=x.txt", "-output=y.txt"]),
            1,
            "-output= was given twice",
        );
        fails(
            cli(&[&i("a.rax"), "-output=x.txt", "-output[]=y.txt"]),
            1,
            "-output= and -output[]= cannot be mixed",
        );
        // output counts
        fails(
            cli(&[&ia("a.rax"), &ia("b.rax"), "-output[]=only.txt"]),
            1,
            "2 input file(s) but 1 output file(s)",
        );
        fails(
            cli(&[&ia("a.rax"), "-output[]=x", "-output[]=y"]),
            1,
            "1 input file(s) but 2 output file(s)",
        );
        fails(
            cli(&[&ia("a.rax"), &ia("b.rax"), "out-positional.txt"]),
            1,
            "2 input file(s) but 1 output file(s)",
        );
        // plain arguments fill the open slots, anything beyond is unexpected
        fails(
            cli(&[&i("a.rax"), "o1", "o2"]),
            1,
            "unexpected argument 'o2'",
        );
        fails(
            cli(&[&i("a.rax"), "-output=o1", "o2"]),
            1,
            "unexpected argument 'o2'",
        );
        fails(cli(&["a.rax", "o1", "o2"]), 1, "unexpected argument 'o2'");
        fails(cli(&[&i("nope.rax")]), 1, "nope.rax");
    }
    // nothing was created by the failed attempts
    assert!(!d.join("out-positional.txt").exists() && !d.join("only.txt").exists());
    // without any input: usage
    fails(
        cli(&["-output=x.txt"]),
        2,
        "usage: compile <file.rax|file.json> [output]",
    );
}

// ------------------------------------------------------------ one data file for all inputs, or one per input

fn setup_data(name: &str) -> (PathBuf, impl Fn(&str) -> String) {
    let d = tmp(
        name,
        &[
            ("a.rax", "A={{config('x')}}"),
            ("b.rax", "B={{config('x')}}"),
            ("c.rax", "C={{config('x')}}"),
            ("d1.json", r#"{"x": 1}"#),
            ("d2.json", r#"{"x": 2}"#),
            ("d3.json", r#"{"x": 3}"#),
            ("lim.json", r#"{"limit": {"steps": 0}}"#),
            ("bad.json", "{oops"),
        ],
    );
    let dir = d.clone();
    (d, move |f: &str| dir.join(f).to_string_lossy().to_string())
}

#[test]
fn one_data_file_is_used_for_every_input() {
    let (_d, p) = setup_data("data_one");
    let ia = |f: &str| format!("-input[]={}", p(f));
    for data in [
        vec![format!("-data={}", p("d1.json"))],
        vec![format!("-data[]={}", p("d1.json"))],
    ] {
        let mut args = vec![ia("a.rax"), ia("b.rax"), ia("c.rax")];
        args.extend(data);
        let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let c = cli(&a);
        assert_eq!(c.code, Some(0), "{a:?}: {}", c.err);
        assert_eq!(c.out, "A=1B=1C=1");
    }
}

#[test]
fn several_data_files_match_the_inputs_in_order() {
    let (d, p) = setup_data("data_many");
    let ia = |f: &str| format!("-input[]={}", p(f));
    // `-data[]=file`, once per input
    let sets: Vec<Vec<String>> = vec![vec![
        format!("-data[]={}", p("d1.json")),
        format!("-data[]={}", p("d2.json")),
        format!("-data[]={}", p("d3.json")),
    ]];
    for data in sets {
        let mut args = vec![ia("a.rax"), ia("b.rax"), ia("c.rax")];
        args.extend(data);
        let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let c = cli(&a);
        assert_eq!(c.code, Some(0), "{a:?}: {}", c.err);
        assert_eq!(c.out, "A=1B=2C=3");
    }
    // the order of the data files is the order of the inputs
    let c = cli(&[
        &ia("a.rax"),
        &ia("b.rax"),
        &format!("-data[]={}", p("d3.json")),
        &format!("-data[]={}", p("d1.json")),
    ]);
    assert_eq!(c.out, "A=3B=1");
    // with output files
    let (o1, o2) = (d.join("o1.txt"), d.join("o2.txt"));
    cli(&[
        &ia("a.rax"),
        &ia("b.rax"),
        &format!("-data[]={}", p("d2.json")),
        &format!("-data[]={}", p("d3.json")),
        &format!("-output[]={}", o1.display()),
        &format!("-output[]={}", o2.display()),
    ]);
    assert_eq!(std::fs::read_to_string(&o1).unwrap(), "A=2");
    assert_eq!(std::fs::read_to_string(&o2).unwrap(), "B=3");
    // one input and one data file is the plain case
    assert_eq!(
        cli(&[&p("a.rax"), &format!("-data={}", p("d2.json"))]).out,
        "A=2"
    );
    assert_eq!(
        cli(&[
            &format!("-input={}", p("a.rax")),
            &format!("-data={}", p("d2.json"))
        ])
        .out,
        "A=2"
    );
    // no data at all
    assert_eq!(cli(&[&ia("a.rax"), &ia("b.rax")]).out, "A=B=");
}

#[test]
fn data_file_count_must_match_the_input_count() {
    let (_d, p) = setup_data("data_count");
    let ia = |f: &str| format!("-input[]={}", p(f));
    fails(
        cli(&[
            &ia("a.rax"),
            &ia("b.rax"),
            &ia("c.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data[]={}", p("d2.json")),
        ]),
        1,
        "2 data file(s) but 3 input file(s): give one data file for all inputs, or one per input",
    );
    fails(
        cli(&[
            &ia("a.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data[]={}", p("d2.json")),
        ]),
        1,
        "2 data file(s) but 1 input file(s)",
    );
    fails(
        cli(&[
            &p("a.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data[]={}", p("d2.json")),
        ]),
        1,
        "2 data file(s) but 1 input file(s)",
    );
    fails(
        cli(&[
            &ia("a.rax"),
            &ia("b.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data[]={}", p("d2.json")),
            &format!("-data[]={}", p("d3.json")),
        ]),
        1,
        "3 data file(s) but 2 input file(s)",
    );
    // nothing ran
    let c = cli(&[
        &ia("a.rax"),
        &ia("b.rax"),
        &format!("-data={}", p("d1.json")),
        &format!("-data={}", p("d2.json")),
        &format!("-data={}", p("d3.json")),
    ]);
    assert_eq!(c.out, "");
}

#[test]
fn data_option_errors() {
    let (_d, p) = setup_data("data_errors");
    let ia = |f: &str| format!("-input[]={}", p(f));
    fails(
        cli(&[&p("a.rax"), "-data"]),
        1,
        "-data needs a file: -data=file or -data[]=file",
    );
    // the old form with a space is not accepted
    fails(
        cli(&[&p("a.rax"), "-data", &p("d1.json")]),
        1,
        "-data needs a file: -data=file or -data[]=file",
    );
    fails(
        cli(&[&p("a.rax"), "-data[]"]),
        1,
        "-data needs a file: -data=file or -data[]=file",
    );
    fails(cli(&[&p("a.rax"), "-data="]), 1, "-data= needs a file");
    fails(cli(&[&p("a.rax"), "-data[]="]), 1, "-data[]= needs a file");
    fails(
        cli(&[
            &p("a.rax"),
            &format!("-data={}", p("d1.json")),
            &format!("-data={}", p("d2.json")),
        ]),
        1,
        "-data= was given twice; use -data[]= for several files",
    );
    fails(
        cli(&[
            &ia("a.rax"),
            &ia("b.rax"),
            &format!("-data={}", p("d1.json")),
            &format!("-data[]={}", p("d2.json")),
        ]),
        1,
        "-data= and -data[]= cannot be mixed",
    );
    fails(
        cli(&[
            &ia("a.rax"),
            &ia("b.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data={}", p("d2.json")),
        ]),
        1,
        "-data= and -data[]= cannot be mixed",
    );
    // a data file that cannot be read or parsed, alone or as one of several
    fails(
        cli(&[&p("a.rax"), &format!("-data={}", p("nope.json"))]),
        1,
        "nope.json",
    );
    fails(
        cli(&[&p("a.rax"), &format!("-data={}", p("bad.json"))]),
        1,
        "bad.json",
    );
    fails(
        cli(&[
            &ia("a.rax"),
            &ia("b.rax"),
            &format!("-data[]={}", p("d1.json")),
            &format!("-data[]={}", p("bad.json")),
        ]),
        1,
        "bad.json",
    );
    // each data file is checked when its input runs: a bad `limit` in the second stops there, the first input already ran
    let c = cli(&[
        &ia("a.rax"),
        &ia("b.rax"),
        &format!("-data[]={}", p("d1.json")),
        &format!("-data[]={}", p("lim.json")),
    ]);
    assert_eq!(c.code, Some(1));
    assert_eq!(c.out, "A=1");
    assert!(
        c.err
            .contains("config 'limit.steps' must be a positive integer"),
        "{}",
        c.err
    );
}

#[test]
fn data_files_with_their_own_limits_apply_to_their_input_only() {
    let (d, p) = setup_data("data_limits");
    std::fs::write(
        d.join("loop.rax"),
        "{{for($i = 0; $i < 1000; $i++)}}{{/for}}done",
    )
    .unwrap();
    std::fs::write(d.join("low.json"), r#"{"limit": {"steps": 100}}"#).unwrap();
    // first input has the default limit and finishes, second has 100 steps and fails
    let c = cli(&[
        &format!("-input[]={}", p("loop.rax")),
        &format!("-input[]={}", p("loop.rax")),
        &format!("-data[]={}", p("d1.json")),
        &format!("-data[]={}", p("low.json")),
    ]);
    assert_eq!(c.code, Some(1));
    assert_eq!(c.out, "done");
    assert!(c.err.contains("step limit exceeded"), "{}", c.err);
}

// ------------------------------------------------------------ at most 1024 files per -input, -output and -data

#[test]
fn input_output_and_data_accept_at_most_1024_files() {
    let d = tmp(
        "max_files",
        &[("a.rax", "{{config('x')}}"), ("d.json", r#"{"x": 1}"#)],
    );
    let a = d.join("a.rax").to_string_lossy().to_string();
    let data = d.join("d.json").to_string_lossy().to_string();
    let outdir = d.join("out");
    std::fs::create_dir_all(&outdir).unwrap();
    let out = |n: usize| {
        outdir
            .join(format!("{n}.txt"))
            .to_string_lossy()
            .to_string()
    };
    let many = |name: &str, n: usize, f: &dyn Fn(usize) -> String| -> Vec<String> {
        (0..n).map(|i| format!("-{name}[]={}", f(i))).collect()
    };

    // exactly 1024 of each works: every input gets its own data file and its own output file
    let mut args: Vec<String> = vec![];
    args.extend(many("input", 1024, &|_| a.clone()));
    args.extend(many("data", 1024, &|_| data.clone()));
    args.extend(many("output", 1024, &out));
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let c = cli(&refs);
    assert_eq!((c.code, c.out.as_str()), (Some(0), ""), "{}", c.err);
    assert_eq!(std::fs::read_to_string(out(0)).unwrap(), "1");
    assert_eq!(std::fs::read_to_string(out(1023)).unwrap(), "1");
    assert!(!outdir.join("1024.txt").exists());

    // one more is rejected before anything runs
    {
        let mut args: Vec<String> = vec![];
        args.extend(many("input", 1025, &|_| a.clone()));
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        fails(cli(&refs), 1, "-input accepts at most 1024 files");
        let mut args: Vec<String> = vec![format!("-input={a}")];
        args.extend(many("output", 1025, &out));
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        fails(cli(&refs), 1, "-output accepts at most 1024 files");
    }
    let mut args: Vec<String> = vec![format!("-input={a}")];
    args.extend(many("data", 1025, &|_| data.clone()));
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    fails(cli(&refs), 1, "-data accepts at most 1024 files");
    // the repeated `-data[]=` form, with one input, counts too
    let mut args: Vec<String> = vec![format!("-input={a}")];
    for _ in 0..1025 {
        args.push(format!("-data[]={data}"));
    }
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    fails(cli(&refs), 1, "-data accepts at most 1024 files");
}

#[test]
fn functions_and_set_use_the_equals_form() {
    let d = tmp(
        "eq_forms",
        &[
            ("main.rax", "{{up($a)}}|{{low($a)}}|{{$user.name}}|{{$eq}}"),
            (
                "one/up.rax",
                "{{function($s): mixed}}{{return upper($s)}}{{/function}}",
            ),
            (
                "two/low.rax",
                "{{function($s): mixed}}{{return lower($s)}}{{/function}}",
            ),
            (
                "two/up.rax",
                "{{function($s): mixed}}{{return 'shadowed'}}{{/function}}",
            ),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    // -functions[]= and -set[]= can be repeated, the directories are searched in order; -set takes dotted names and values with '='
    let c = cli(&[
        &p("main.rax"),
        &format!("-functions[]={}", p("one")),
        &format!("-functions[]={}", p("two")),
        "-set[]=a=Hello",
        "-set[]=user.name=Ada",
        "-set[]=eq=x=y",
    ]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(c.out, "HELLO|hello|Ada|x=y");
    // the later directory wins when it is listed first
    let c = cli(&[
        &p("main.rax"),
        &format!("-functions[]={}", p("two")),
        &format!("-functions[]={}", p("one")),
        "-set=a=Hi",
    ]);
    assert_eq!(c.out, "shadowed|hi||");
}

#[test]
fn functions_and_set_follow_the_single_and_array_rules() {
    let d = tmp("fs_rules", &[("a.rax", "{{$x}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    {
        // bare, empty and malformed values
        fails(
            cli(&[&a, "-functions[]"]),
            1,
            "-functions needs a directory: -functions=dir or -functions[]=dir",
        );
        fails(
            cli(&[&a, "-functions[]="]),
            1,
            "-functions[]= needs a directory",
        );
        fails(
            cli(&[&a, "-set[]"]),
            1,
            "-set needs name=value: -set=name=value or -set[]=name=value",
        );
        fails(cli(&[&a, "-set[]="]), 1, "-set[]= needs name=value");
        fails(
            cli(&[&a, "-set[]=novalue"]),
            1,
            "-set= needs name=value, as in -set=name=value",
        );
        // once for `=`, any number for `[]=`, never both
        fails(
            cli(&[&a, "-functions=x", "-functions=y"]),
            1,
            "-functions= was given twice; use -functions[]= for several directories",
        );
        fails(
            cli(&[&a, "-functions=x", "-functions[]=y"]),
            1,
            "-functions= and -functions[]= cannot be mixed",
        );
        fails(
            cli(&[&a, "-functions[]=x", "-functions=y"]),
            1,
            "-functions= and -functions[]= cannot be mixed",
        );
        fails(
            cli(&[&a, "-set=a=1", "-set=b=2"]),
            1,
            "-set= was given twice; use -set[]= for several values",
        );
        fails(
            cli(&[&a, "-set=a=1", "-set[]=b=2"]),
            1,
            "-set= and -set[]= cannot be mixed",
        );
        fails(
            cli(&[&a, "-set[]=a=1", "-set=b=2"]),
            1,
            "-set= and -set[]= cannot be mixed",
        );
    }
    // the array forms work, and later values of the same name win
    let c = cli(&[&a, "-set[]=x=1", "-set[]=x=2", "-functions[]=nowhere"]);
    assert_eq!((c.code, c.out.as_str()), (Some(0), "2"), "{}", c.err);
    // more than 1024 is fine for these two (the default limit is 20000)
    let mut args: Vec<String> = vec![a.clone()];
    args.extend((0..2000).map(|i| format!("-set[]=v{i}={i}")));
    args.extend((0..2000).map(|i| format!("-functions[]=dir{i}")));
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    assert_eq!(cli(&refs).code, Some(0));
}

// ------------------------------------------------------------ -functions[]= / -set[]= count: 20000, raised or lowered with -limit.functions= / -limit.set=

fn run_with(a: &str, extra: Vec<String>) -> Cli {
    let mut args: Vec<String> = vec![a.to_string()];
    args.extend(extra);
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    cli(&refs)
}

#[test]
fn functions_and_set_default_to_20000_values() {
    let d = tmp("max_many", &[("a.rax", "{{$v0}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    let sets = |n: usize| {
        (0..n)
            .map(|i| format!("-set[]=v{i}={i}"))
            .collect::<Vec<_>>()
    };
    let dirs = |n: usize| {
        (0..n)
            .map(|i| format!("-functions[]=/nowhere/{i}"))
            .collect::<Vec<_>>()
    };
    // exactly 20000 directories work; one more is rejected, with the way to raise it
    let c = run_with(&a, dirs(20_000));
    assert_eq!((c.code, c.out.as_str()), (Some(0), ""), "{}", c.err);
    fails(
        run_with(&a, dirs(20_001)),
        1,
        "-functions accepts at most 20000 directories (raise it with -limit.functions=N)",
    );
    fails(
        run_with(&a, sets(20_001)),
        1,
        "-set accepts at most 20000 values (raise it with -limit.set=N)",
    );
}

#[test]
fn limit_functions_and_limit_set_change_the_count() {
    let d = tmp("max_flags", &[("a.rax", "{{$v0}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    let sets = |n: usize| {
        (0..n)
            .map(|i| format!("-set[]=v{i}={i}"))
            .collect::<Vec<_>>()
    };
    let dirs = |n: usize| {
        (0..n)
            .map(|i| format!("-functions[]=/nowhere/{i}"))
            .collect::<Vec<_>>()
    };
    let with = |mut v: Vec<String>, flag: &str| {
        v.push(flag.to_string());
        v
    };
    // lowered: exactly the limit works, one more does not; the flag may come before or after the values
    assert_eq!(run_with(&a, with(sets(50), "-limit.set=50")).code, Some(0));
    fails(
        run_with(&a, with(sets(51), "-limit.set=50")),
        1,
        "-set accepts at most 50 values (raise it with -limit.set=N)",
    );
    fails(
        run_with(&a, [vec!["-limit.set=50".to_string()], sets(51)].concat()),
        1,
        "-set accepts at most 50 values",
    );
    assert_eq!(
        run_with(&a, with(dirs(30), "-limit.functions=30")).code,
        Some(0)
    );
    fails(
        run_with(&a, with(dirs(31), "-limit.functions=30")),
        1,
        "-functions accepts at most 30 directories (raise it with -limit.functions=N)",
    );
    // raised above the default
    let c = run_with(&a, with(dirs(20_050), "-limit.functions=20050"));
    assert_eq!(c.code, Some(0), "{}", c.err);
    fails(
        run_with(&a, with(dirs(20_050), "-limit.functions=20049")),
        1,
        "accepts at most 20049 directories",
    );
    // the two flags are independent
    fails(
        run_with(
            &a,
            [
                sets(11),
                dirs(5),
                vec!["-limit.set=10".into(), "-limit.functions=500".into()],
            ]
            .concat(),
        ),
        1,
        "-set accepts at most 10 values",
    );
    assert_eq!(
        run_with(
            &a,
            [
                sets(10),
                dirs(500),
                vec!["-limit.set=10".into(), "-limit.functions=500".into()]
            ]
            .concat()
        )
        .code,
        Some(0)
    );
    // the top of the range
    assert_eq!(
        run_with(
            &a,
            vec!["-limit.set=1000000".into(), "-limit.functions=1".into()]
        )
        .code,
        Some(0)
    );
    // works in -compile too, and the other options keep their fixed limit
    let c = cli(&[
        &format!("-input={a}"),
        "-limit.set=2",
        "-set[]=v0=1",
        "-set[]=v1=2",
        "-set[]=v2=3",
    ]);
    assert_eq!(c.code, Some(1));
    assert!(c.err.contains("-set accepts at most 2 values"), "{}", c.err);
}

#[test]
fn max_flag_errors() {
    let d = tmp("max_flag_errors", &[("a.rax", "x")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    for flag in ["-limit.functions", "-limit.set"] {
        fails(
            run_with(&a, vec![flag.into()]),
            1,
            &format!("{flag} needs a number: {flag}=N"),
        );
        for bad in [
            "",
            "0",
            "-5",
            "1.5",
            "abc",
            "1000001",
            "99999999999999999999",
        ] {
            fails(
                run_with(&a, vec![format!("{flag}={bad}")]),
                1,
                &format!("{flag}= needs a whole number from 1 to 1000000, as in {flag}=50000"),
            );
        }
        fails(
            run_with(&a, vec![format!("{flag}=5"), format!("{flag}=6")]),
            1,
            &format!("{flag}= was given twice"),
        );
    }
}

// ------------------------------------------------------------ a reader that closes the pipe early (`raxon_rax ... | head -1`)

/// Starts the binary, reads the first line of its stdout, closes the pipe and waits. Returns (first line, exit code, stderr).
fn read_first_line_then_close(args: &[&str]) -> (String, Option<i32>, String) {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_compile"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    {
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        reader.read_line(&mut first).unwrap();
    } // the reader is dropped here: the pipe is closed while the program is still writing
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let status = child.wait().unwrap();
    (first, status.code(), err)
}

#[test]
fn closing_the_pipe_early_is_quiet() {
    // about 1 MB of output, far more than a pipe holds, so the program is still writing when the reader leaves
    let d = tmp(
        "pipe",
        &[(
            "big.rax",
            "{{for($i = 0; $i < 100000; $i++)}}line {{$i}} of the output\n{{/for}}",
        )],
    );
    let big = d.join("big.rax").to_string_lossy().to_string();

    let (first, code, err) = read_first_line_then_close(&[&format!("-input={big}")]);
    assert_eq!(first, "line 0 of the output\n");
    assert_eq!(err, "", "nothing may be printed on stderr, got: {err}");
    assert_eq!(
        code,
        Some(141),
        "exit code of a closed pipe is 128 + SIGPIPE"
    );

    let (first, code, err) = read_first_line_then_close(&[&big]);
    assert_eq!(
        (first.as_str(), err.as_str(), code),
        ("line 0 of the output\n", "", Some(141))
    );
}

#[test]
fn a_reader_that_reads_everything_still_gets_everything() {
    let d = tmp(
        "pipe_full",
        &[(
            "big.rax",
            "{{for($i = 0; $i < 20000; $i++)}}line {{$i}}\n{{/for}}",
        )],
    );
    let big = d.join("big.rax").to_string_lossy().to_string();
    let c = cli(&[&format!("-input={big}")]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(c.out.lines().count(), 20000);
    assert!(c.out.ends_with("line 19999\n"));
}

// ------------------------------------------------------------ fixes from the bug check: things that used to slip through

#[test]
fn a_stack_size_above_isize_max_is_too_large_not_negative() {
    let d = tmp(
        "stack_huge",
        &[
            ("a.rax", "hi"),
            (
                "huge.json",
                r#"{"limit": {"stack": {"size": "9000000000G"}}}"#,
            ),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    let c = cli(&[&p("a.rax"), "-limit.stack.size=9000000000G"]);
    assert_eq!(c.code, Some(1));
    assert_eq!(
        c.err.trim_end(),
        "error: stack size '9000000000G' is too large"
    );
    fails(
        cli(&[&p("a.rax"), "-limit.stack.size=17179869183G"]),
        1,
        "is too large",
    );
    fails(
        cli(&[&p("a.rax"), &format!("-data={}", p("huge.json"))]),
        1,
        "config 'limit.stack.size': stack size '9000000000G' is too large",
    );
    assert_eq!(
        raxon_compile::interp::parse_size(&(isize::MAX as usize).to_string()),
        Ok(isize::MAX as usize)
    );
    assert!(
        raxon_compile::interp::parse_size(&(isize::MAX as usize + 1).to_string())
            .unwrap_err()
            .contains("is too large")
    );
}

#[test]
fn the_stack_size_flag_does_not_hide_a_broken_limit_config() {
    let d = tmp(
        "flag_hides",
        &[
            ("a.rax", "hi"),
            ("str.json", r#"{"limit": "x"}"#),
            ("key.json", r#"{"limit": {"bogus": 1}}"#),
            ("steps.json", r#"{"limit": {"steps": 0}}"#),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for (f, want) in [
        ("str.json", "config 'limit' must be an object"),
        ("key.json", "unknown config 'limit.bogus'"),
        (
            "steps.json",
            "config 'limit.steps' must be a positive integer",
        ),
    ] {
        fails(
            cli(&[
                &p("a.rax"),
                &format!("-data={}", p(f)),
                "-limit.stack.size=32M",
            ]),
            1,
            want,
        );
    }
    // the library: the override replaces the config size (even one that would be rejected), the rest is still checked
    let mut i = raxon_compile::Interpreter::new();
    i.config.set("limit.stack.size", "100K");
    i.stack_size_override = Some(64 * 1024 * 1024);
    assert_eq!(i.run_source("ok").unwrap(), "ok");
    i.config.set("limit.bogus", 1);
    has(
        i.run_source("ok").unwrap_err(),
        "unknown config 'limit.bogus'",
    );
}

#[test]
fn a_data_file_must_be_a_json_object() {
    let d = tmp(
        "data_object",
        &[
            ("a.rax", "hi{{$x}}"),
            ("arr.json", "[1, 2]"),
            ("num.json", "5"),
            ("null.json", "null"),
            ("str.json", r#""s""#),
            ("empty.json", "{}"),
            ("x.json", r#"{"x": 1}"#),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for f in ["arr.json", "num.json", "null.json", "str.json"] {
        fails(
            cli(&[&p("a.rax"), &format!("-data={}", p(f))]),
            1,
            &format!("{f}: a data file must be a json object ({{...}})"),
        );
    }
    // one bad file among several stops before anything runs
    let c = cli(&[
        &format!("-input[]={}", p("a.rax")),
        &format!("-input[]={}", p("a.rax")),
        &format!("-data[]={}", p("x.json")),
        &format!("-data[]={}", p("arr.json")),
    ]);
    assert_eq!((c.code, c.out.as_str()), (Some(1), ""));
    assert_eq!(
        cli(&[&p("a.rax"), &format!("-data={}", p("empty.json"))]).out,
        "hi"
    );
}

#[test]
fn a_set_name_cannot_be_empty() {
    let d = tmp("set_empty", &[("a.rax", "{{$a.b}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    for s in ["-set==5", "-set=.a=1", "-set=a..b=1", "-set=a.=1", "-set=."] {
        let want = if s == "-set=." {
            "-set= needs name=value"
        } else {
            "-set= needs a name before the ="
        };
        fails(cli(&[&a, s]), 1, want);
    }
    fails(cli(&[&a, "-set[]=a=1", "-set[]==2"]), 1, "'=2'");
    assert_eq!(cli(&[&a, "-set=a.b=1"]).out, "1");
}

#[test]
fn modulo_by_a_float_zero_says_modulo() {
    has(run_err("{{1.5 % 0}}"), "modulo by zero");
    has(run_err("{{1 % 0.0}}"), "modulo by zero");
    has(run_err("{{$a = 4.5}}{{$a %= 0}}"), "modulo by zero");
    has(run_err("{{1.5 / 0}}"), "division by zero");
}

// ------------------------------------------------------------ fixes from the second bug check

#[test]
fn json_rejects_what_is_not_json() {
    for w in [
        "+5", "01", "-01", ".5", "1.", "1e", "1e+", "nan", "NaN", "inf", "-inf", "infinity",
        "0x10", "1_000",
    ] {
        has(json_err(&format!("[{w}]")), &format!("bad token '{w}'"));
    }
    has(json_err(r#""\x""#), r"bad escape '\x' at 1");
    has(json_err(r#""\'""#), r"bad escape '\''");
    has(json_err("\"\\u+1ab\""), "bad \\u escape");
    has(json_err("[1,]"), "expected a value at 3");
    has(json_err("{\"a\":}"), "expected a value at 5");
    has(json_err("[,1]"), "expected a value at 1");
    has(json_err("[1, tru]"), "bad token 'tru' at 4");
    has(json_err("{\"a\": 1,}"), "expected string at");
    has(json_err("[1\u{a0}]"), "bad token"); // only JSON whitespace separates values
                                             // what is JSON still parses
    let v = json::parse(r#"[0, -0, 12, -3, 1.5, -0.25, 1e5, 2E-3, 1.5e+2, "\/\\\"", true, null]"#)
        .unwrap();
    assert_eq!(
        v.to_json(false),
        r#"[0,0,12,-3,1.5,-0.25,100000.0,0.002,150.0,"/\\\"",true,null]"#
    );
}

#[test]
fn json_surrogate_pairs_make_one_character() {
    assert_eq!(json::parse(r#""\ud83d\ude00""#).unwrap(), Value::from("😀"));
    assert_eq!(
        json::parse(r#""a\uD83D\uDE00b""#).unwrap(),
        Value::from("a😀b")
    );
    // a lone or broken surrogate becomes U+FFFD, and what follows it is kept
    assert_eq!(
        json::parse(r#""\ud800x""#).unwrap(),
        Value::from("\u{fffd}x")
    );
    assert_eq!(json::parse(r#""\ude00""#).unwrap(), Value::from("\u{fffd}"));
    assert_eq!(
        json::parse(r#""\ud800\u0041""#).unwrap(),
        Value::from("\u{fffd}A")
    );
}

#[test]
fn json_nesting_is_capped_instead_of_overflowing_the_stack() {
    let nest = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
    // 1000 levels need about 2.3 MB of stack in a debug build: more than a test thread has (2 MB), less than the main thread (8 MB)
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || {
            assert!(json::parse(&nest(json::MAX_JSON_DEPTH)).is_ok());
            has(
                json_err(&nest(json::MAX_JSON_DEPTH + 1)),
                "nested deeper than 1000 levels at 1000",
            );
            has(
                json_err(&format!("{}1{}", "{\"a\":".repeat(1001), "}".repeat(1001))),
                "nested deeper than 1000 levels",
            );
        })
        .unwrap()
        .join()
        .unwrap();
    // 300000 levels used to abort the whole program with a stack overflow: a -data file and a compiled .json input
    let d = tmp(
        "json_deep",
        &[
            ("a.rax", "hi"),
            ("deep.json", &format!("{{\"x\":{}}}", nest(300_000))),
            ("prog.json", &nest(300_000)),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    fails(
        cli(&[&p("a.rax"), &format!("-data={}", p("deep.json"))]),
        1,
        "deep.json: nested deeper than 1000 levels at 1004",
    );
    fails(
        cli(&[&p("prog.json")]),
        1,
        "nested deeper than 1000 levels at 1000",
    );
}

#[test]
fn a_set_name_has_at_most_1000_parts() {
    let d = tmp("set_parts", &[("a.rax", "ok")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    let name = |n: usize| vec!["a"; n].join(".");
    assert_eq!(cli(&[&a, &format!("-set={}=1", name(1000))]).out, "ok");
    fails(
        cli(&[&a, &format!("-set={}=1", name(1001))]),
        1,
        "-set= name has more than 1000 parts",
    );
    // 60000 parts used to overflow the stack of a debug build
    fails(
        cli(&[&a, &format!("-set={}=1", name(60_000))]),
        1,
        "-set= name has more than 1000 parts",
    );
}

#[test]
fn array_assignments_in_a_template() {
    let run = |s: &str| Interpreter::new().run_source(s).unwrap();
    assert_eq!(run("{{$a = [1,2,3]}}{{$a.0 = 9}}{{json($a)}}"), "[9,2,3]");
    assert_eq!(run("{{$a = [1,2,3]}}{{$a.3 = 9}}{{json($a)}}"), "[1,2,3,9]");
    assert_eq!(
        run("{{$a = [1,2,3]}}{{$a.5 = 9}}{{json($a)}}{{count($a)}}"),
        r#"{"0":1,"1":2,"2":3,"5":9}4"#
    );
    assert_eq!(run("{{$a = [1]}}{{$a.3000000000 = 1}}{{count($a)}}"), "2");
    assert_eq!(
        run("{{json([1.0, 0.1, 1e300, 1.5])}}"),
        "[1.0,0.1,1e300,1.5]"
    );
}

// ------------------------------------------------------------ -limit.call.depth=

#[test]
fn cli_call_depth_flag() {
    let d = tmp(
        "cli_call_depth",
        &[
            ("Function/rec.rax", REC),
            ("r9.rax", "{{rec(9)}}"),
            ("r10.rax", "{{rec(10)}}"),
            ("r20.rax", "{{rec(20)}}"),
            ("r4095.rax", "{{rec(4095)}}"),
            ("r4096.rax", "{{rec(4096)}}"),
            ("r5999.rax", "{{rec(5999)}}"),
            ("five.json", r#"{"limit": {"call": {"depth": 5}}}"#),
            ("zero.json", r#"{"limit": {"call": {"depth": 0}}}"#),
            (
                "zero_bad.json",
                r#"{"limit": {"call": {"depth": 0}, "steps": 0}}"#,
            ),
        ],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    // the default is MAX_DEPTH (4096): rec(4095) is 4096 nested calls
    assert_eq!(cli(&[&p("r4095.rax")]).out, "done");
    fails(
        cli(&[&p("r4096.rax")]),
        1,
        "recursion limit exceeded in rec()",
    );
    // lower it
    assert_eq!(cli(&[&p("r9.rax"), "-limit.call.depth=10"]).out, "done");
    fails(
        cli(&[&p("r10.rax"), "-limit.call.depth=10"]),
        1,
        "recursion limit exceeded in rec()",
    );
    // raise it: 6000 simple calls fit in the default stack
    let c = cli(&[&p("r5999.rax"), "-limit.call.depth=6000"]);
    assert_eq!((c.code, c.out.as_str()), (Some(0), "done"), "{}", c.err);
    // it wins over the data file, whatever the order
    let five = format!("-data={}", p("five.json"));
    fails(cli(&[&p("r20.rax"), &five]), 1, "recursion limit exceeded");
    for a in [
        vec!["-limit.call.depth=50", &five, &p("r20.rax")],
        vec![&five, &p("r20.rax"), "-limit.call.depth=50"],
    ] {
        let c = cli(&a);
        assert_eq!(
            (c.code, c.out.as_str()),
            (Some(0), "done"),
            "{a:?}: {}",
            c.err
        );
    }
    // the file's call.depth is replaced, so not checked; the rest of `limit` still is
    fails(
        cli(&[&p("r9.rax"), &format!("-data={}", p("zero.json"))]),
        1,
        "config 'limit.call.depth' must be an integer from 1 to 100000",
    );
    assert_eq!(
        cli(&[
            &p("r9.rax"),
            &format!("-data={}", p("zero.json")),
            "-limit.call.depth=10"
        ])
        .out,
        "done"
    );
    fails(
        cli(&[
            &p("r9.rax"),
            &format!("-data={}", p("zero_bad.json")),
            "-limit.call.depth=10",
        ]),
        1,
        "config 'limit.steps' must be a positive integer",
    );
    // with several inputs it applies to every one
    let c = cli(&[
        &format!("-input[]={}", p("r9.rax")),
        &format!("-input[]={}", p("r10.rax")),
        "-limit.call.depth=10",
    ]);
    assert_eq!((c.code, c.out.as_str()), (Some(1), "done"));
    assert!(
        c.err.contains("recursion limit exceeded in rec()"),
        "{}",
        c.err
    );
}

#[test]
fn cli_call_depth_flag_errors() {
    let d = tmp("cli_call_depth_err", &[("a.rax", "hi")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    fails(
        cli(&[&a, "-limit.call.depth"]),
        1,
        "-limit.call.depth needs a number: -limit.call.depth=N",
    );
    for bad in [
        "",
        "0",
        "-5",
        "1.5",
        "abc",
        "100001",
        "99999999999999999999",
    ] {
        fails(cli(&[&a, &format!("-limit.call.depth={bad}")]), 1,
            "-limit.call.depth= needs a whole number from 1 to 100000, as in -limit.call.depth=50000");
    }
    fails(
        cli(&[&a, "-limit.call.depth=5", "-limit.call.depth=6"]),
        1,
        "-limit.call.depth= was given twice",
    );
    assert_eq!(cli(&[&a, "-limit.call.depth=100000"]).out, "hi");
    // -tokenize does not run anything, so the option is unknown there
}

#[test]
fn call_depth_override_in_the_library() {
    let d = tmp("call_depth_lib", &[("Function/rec.rax", REC)]);
    let mut i = Interpreter::new();
    i.base_dir = d;
    i.config.set("limit.call.depth", 5);
    i.call_depth_override = Some(20);
    assert_eq!(i.run_source("{{rec(19)}}").unwrap(), "done");
    has(
        i.run_source("{{rec(20)}}").unwrap_err(),
        "recursion limit exceeded in rec()",
    );
    i.call_depth_override = None;
    has(
        i.run_source("{{rec(5)}}").unwrap_err(),
        "recursion limit exceeded in rec()",
    );
}

// ------------------------------------------------------------ nesting the stack cannot hold, loops, names, numbers

#[test]
fn nesting_too_deep_for_the_stack_is_an_error_not_a_crash() {
    // 50000 nested {{if}} blocks used to overflow the stack and abort the whole program
    let ifs = |n: usize| format!("{}x{}", "{{if(true)}}".repeat(n), "{{/if}}".repeat(n));
    let mut i = Interpreter::new();
    i.stack_size = 1 << 20;
    has(
        i.run_source(&ifs(50_000)).unwrap_err(),
        "nested too deeply for the 1 MB stack (raise limit.stack.size)",
    );
    // and so did a stack smaller than the expression limit needs: 1024 parentheses on a 1 MB stack
    has(
        i.run_source(&format!("{{{{{}}}}}", parens(1024)))
            .unwrap_err(),
        "nested too deeply for the 1 MB stack",
    );
    // on the default stack the same interpreter runs both
    i.stack_size = raxon_compile::interp::STACK_SIZE;
    assert_eq!(
        i.run_source(&format!("{{{{{}}}}}", parens(1024))).unwrap(),
        "1"
    );
    assert_eq!(i.run_source(&ifs(1000)).unwrap(), "x");
}

#[test]
fn a_long_elseif_chain_does_not_nest() {
    // each {{elseif}} used to be an {{if}} inside the previous {{else}}, so 100000 of them overflowed the stack
    let mut src = String::from("{{$x = 30000}}{{if($x == 1)}}a");
    for n in 2..=30000 {
        src.push_str(&format!("{{{{elseif($x == {n})}}}}b{n}"));
    }
    src.push_str("{{else}}none{{/if}}");
    assert_eq!(run_ok(&src), "b30000");
    assert_eq!(run_ok(&src.replacen("30000}}", "0}}", 1)), "none");
}

#[test]
fn break_and_continue_outside_a_loop() {
    // they used to end the page (or the function) without a word
    has(
        run_err("{{break}}after"),
        "{{break}} can only be used inside while, for or foreach (line 1)",
    );
    has(
        run_err("a\n{{if(true)}}{{continue}}{{/if}}"),
        "{{continue}} can only be used inside while, for or foreach (line 2)",
    );
    let d = tmp("break_fn", &[
        ("Function/f.rax", "{{function(): mixed}}{{break}}{{/function}}"),
        ("Function/g.rax", "{{function(): mixed}}{{foreach([1, 2, 3] as $v)}}{{if($v == 2)}}{{break}}{{/if}}{{$v}}{{/foreach}}{{/function}}"),
        ("a.rax", "{{f()}}"),
        ("b.rax", "{{g()}}"),
    ]);
    has(
        Interpreter::new().run_file(d.join("a.rax")).unwrap_err(),
        "{{break}} can only be used inside while, for or foreach",
    );
    assert_eq!(Interpreter::new().run_file(d.join("b.rax")).unwrap(), "1");
}

#[test]
fn a_variable_name_ends_before_a_dot_that_starts_an_operator() {
    // `$a.= 'x'` used to be read as the variable `a.` and replaced $a with 'x'
    assert_eq!(run_ok("{{$a = 'p'}}{{$a.= 'x'}}{{$a}}"), "px");
    assert_eq!(run_ok("{{$a = 'p'}}{{$a.'x'}}"), "px");
    assert_eq!(
        run_ok("{{$a = ['b' => 1, 'c' => [7]]}}{{$a.b.= 'x'}}{{$a.b}}|{{$a.c.0}}"),
        "1x|7"
    );
    // a name never starts with a dot or holds two in a row (these were silently read as $a)
    has(run_err("{{$.a = 1}}"), "empty variable name");
    has(run_err("{{$a..b = 1}}"), "unexpected '.' in expression");
}

#[test]
fn inf_and_nan_are_not_numeric_strings() {
    // Rust's float reader takes these words, so they used to count as numbers
    has(run_err("{{'nan' * 1}}"), "'nan' is not numeric");
    has(run_err("{{'inf' - 1}}"), "'inf' is not numeric");
    has(run_err("{{(int)'infinity'}}"), "'infinity' is not numeric");
    assert_eq!(
        run_ok("{{' 1e3 ' * 1}}|{{'-.5' * 2}}|{{'+7' - 1}}"),
        "1000.0|-1.0|6"
    );
}

#[test]
fn cli_set_words_stay_text() {
    let d = tmp("cli_set_words", &[("a.rax", "{{type($x)}}:{{$x}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    assert_eq!(cli(&[&a, "-set=x=nan"]).out, "string:nan");
    assert_eq!(cli(&[&a, "-set=x=inf"]).out, "string:inf");
    assert_eq!(cli(&[&a, "-set=x=-2.5e1"]).out, "float:-25.0");
}

#[cfg(unix)]
#[test]
fn cli_argument_that_is_not_utf8() {
    // used to panic (exit 101)
    use std::os::unix::ffi::OsStrExt;
    let bad = std::ffi::OsStr::from_bytes(b"\xff.rax");
    let o = Command::new(env!("CARGO_BIN_EXE_compile"))
        .args([bad])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr)
        .contains("error: argument is not valid UTF-8: \u{fffd}.rax"));
}

#[test]
fn a_reused_interpreter_loads_functions_from_the_new_directory() {
    // functions used to be remembered by name across runs, so the second file got the first directory's f()
    let d = tmp(
        "reuse_dirs",
        &[
            (
                "one/Function/f.rax",
                "{{function(): mixed}}one{{/function}}",
            ),
            ("one/a.rax", "{{f()}}"),
            (
                "two/Function/f.rax",
                "{{function(): mixed}}two{{/function}}",
            ),
            ("two/a.rax", "{{f()}}"),
        ],
    );
    let mut i = Interpreter::new();
    assert_eq!(i.run_file(d.join("one/a.rax")).unwrap(), "one");
    assert_eq!(i.run_file(d.join("two/a.rax")).unwrap(), "two");
}

#[test]
fn double_not_prints_a_boolean() {
    // `{{!!$a}}` used to print $a itself
    assert_eq!(
        run_ok("{{$a = 5}}{{!!$a}}|{{!$a}}|{{!!!$a}}|{{!!$b}}|{{$a}}"),
        "true|false|false|false|5"
    );
}

#[test]
fn increment_and_decrement_are_always_numeric() {
    // `++` used `+`, which appends to a string: '5' became '51'
    assert_eq!(run_ok("{{$n = '5'}}{{$n++}}{{$n}}|{{$m = '5'}}{{$m--}}{{$m}}|{{$f = 1.5}}{{$f++}}{{$f}}|{{$z++}}{{$z}}"), "6|4|2.5|1");
    has(
        run_err("{{$s = 'a'}}{{$s++}}"),
        "'a' is not numeric (line 1)",
    );
    assert_eq!(
        run_ok("{{for($i = '0'; $i < 3; $i++)}}{{$i}}{{/for}}"),
        "012"
    );
}

#[test]
fn json_repeated_keys_and_control_characters() {
    // a repeated key used to give an object with both entries, and lookups found the first value
    let v = json::parse(r#"{"a": 1, "b": 2, "a": 3}"#).unwrap();
    assert_eq!(v.to_json(false), r#"{"a":3,"b":2}"#);
    has(json_err("\"a\u{1}b\""), "control character in string at 2");
    has(
        json_err("\"line\nbreak\""),
        "control character in string at 5",
    );
    assert_eq!(
        json::parse(r#""tab\tnew\nline""#).unwrap(),
        Value::from("tab\tnew\nline")
    );
}

#[test]
fn deep_compiled_json_on_a_small_stack_is_an_error_not_a_crash() {
    // reading 990 levels needs about 2.2 MB in a debug build: on a 1 MB stack `require` used to crash
    let deep = format!("{{\"1\":{}{}}}", "[".repeat(990), "]".repeat(990));
    let d = tmp(
        "deep_require",
        &[("deep.json", &deep), ("a.rax", "{{require('deep.json')}}")],
    );
    let mut i = Interpreter::new();
    i.stack_size = 1 << 20;
    let e = i.run_file(d.join("a.rax")).unwrap_err();
    // the release build reads it within 1 MB and then rejects the shape; the debug build runs out of stack first
    assert!(
        e.contains("nested too deeply for the 1 MB stack") || e.contains("unknown node"),
        "{e}"
    );
}

#[test]
fn casts_with_spaces_and_in_any_case() {
    // `(int) $a = '7'` used to be read as an expression (unexpected '='); only `(int)$a = '7'` was a cast assignment
    assert_eq!(run_ok("{{(int) $a = '7'}}{{type($a)}}|{{( float )  $b = 2}}{{$b}}|{{(int) $c += '2.5'}}{{$c}}"), "int|2.0|2");
    assert_eq!(
        run_ok("{{$a = '5'}}{{(int)$a}}|{{(int) $a}}|{{( int )$a}}|{{type($a)}}"),
        "5|5|5|string"
    );
    // upper case casts used to be read as a word in parentheses: `(INT)'5'` was an error
    assert_eq!(run_ok("{{(INT)'5'}}|{{type((Int) '5')}}|{{$a = 3}}{{(STRING)$a = 4}}{{type($a)}}|{{!(BOOL) 0}}"), "5|int|string|true");
    // an unknown cast keeps its name as written; with a space only one word counts as a cast
    has(run_err("{{(FOO)$a}}"), "unknown cast (FOO)");
    has(run_err("{{(foo) $a}}"), "unknown cast (foo)");
    has(run_err("{{($x) $a}}"), "unexpected '$a' in expression");
}

#[test]
fn cli_output_must_not_overwrite_an_input_or_another_output() {
    // `-tokenize a.rax a.rax` used to replace the source with its json; two inputs to one output kept only the second
    let d = tmp(
        "cli_overwrite",
        &[("a.rax", "A"), ("b.rax", "B"), ("data.json", "{}")],
    );
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    let dot = format!("{}/./a.rax", d.to_string_lossy());
    fails(cli(&[&p("a.rax"), &dot]), 1, "is also the input file");
    fails(
        cli(&[&p("a.rax"), &p("a.rax")]),
        1,
        "is also the input file",
    );
    fails(
        cli(&[
            &p("a.rax"),
            &p("data.json"),
            &format!("-data={}", p("data.json")),
        ]),
        1,
        "is also the data file",
    );
    let (o, i1, i2) = (
        format!("-output[]={}", p("out.txt")),
        format!("-input[]={}", p("a.rax")),
        format!("-input[]={}", p("b.rax")),
    );
    fails(cli(&[&i1, &i2, &o, &o]), 1, "output file '");
    fails(cli(&[&i1, &i2, &o, &o]), 1, "is given twice");
    // nothing was written over
    assert_eq!(std::fs::read_to_string(d.join("a.rax")).unwrap(), "A");
    assert_eq!(std::fs::read_to_string(d.join("data.json")).unwrap(), "{}");
    assert!(!d.join("out.txt").exists());
    // a new output file next to the input is fine
    assert_eq!(cli(&[&p("a.rax"), &p("a.txt")]).code, Some(0));
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "A");
}

// ------------------------------------------------------------ limit.string.size

#[test]
fn growing_strings_and_arrays_stop_at_the_string_size_limit() {
    // these used to take all the memory and abort the program ("memory allocation failed")
    let doubling = |body: &str| {
        format!(
            "{{{{$s = 'x'}}}}{{{{$a = [1]}}}}{{{{for($i = 0; $i < 64; $i++)}}}}{body}{{{{/for}}}}"
        )
    };
    let mut i = Interpreter::new();
    i.max_string_size = 64 * 1024;
    let kb64 = "longer than 64 KB (raise limit.string.size)";
    has(
        i.run_source(&doubling("{{$s .= $s}}")).unwrap_err(),
        &format!("string {kb64}"),
    );
    has(
        i.run_source(&doubling("{{$s = $s . $s}}")).unwrap_err(),
        &format!("string {kb64}"),
    );
    has(
        i.run_source(&doubling("{{$s = $s + $s}}")).unwrap_err(),
        &format!("string {kb64}"),
    );
    has(
        i.run_source(&doubling("{{$t = $s}}{{$s .= $t}}"))
            .unwrap_err(),
        &format!("string {kb64}"),
    );
    has(
        i.run_source(&doubling("{{$a = $a + $a}}")).unwrap_err(),
        "array larger than 64 KB (raise limit.string.size)",
    );
    // shared copies: tiny in memory, but 2^64 items as text
    let shared = doubling("{{$a = [$a, $a]}}");
    for show in [
        "{{$j = json($a)}}",
        "{{$a}}",
        "{{$j = (string)$a}}",
        "{{$j = $a . ''}}",
        "{{$j = length($a . '')}}",
    ] {
        has(
            i.run_source(&format!("{shared}{show}")).unwrap_err(),
            &format!("string {kb64}"),
        );
    }
    // printing a short string many times: the output itself is held to the limit
    has(
        i.run_source("{{for($i = 0; $i < 100000; $i++)}}0123456789{{/for}}")
            .unwrap_err(),
        &format!("output {kb64}"),
    );
    // a case change can make a string longer: 400 x 'ŉ' is 800 bytes, its upper case 1200
    i.max_string_size = 1024;
    has(
        i.run_source(&format!("{{{{$u = upper('{}')}}}}", "ŉ".repeat(400)))
            .unwrap_err(),
        "string longer than 1 KB",
    );
    // up to the limit is fine, and the interpreter is fine afterwards
    i.max_string_size = 10 * 1024;
    assert_eq!(
        i.run_source(
            "{{$s = 'xxxxxxxxxx'}}{{for($i = 0; $i < 10; $i++)}}{{$s .= $s}}{{/for}}{{length($s)}}"
        )
        .unwrap(),
        "10240"
    );
    has(
        i.run_source("{{$s = 'xxxxxxxxxx'}}{{for($i = 0; $i < 11; $i++)}}{{$s .= $s}}{{/for}}")
            .unwrap_err(),
        "string longer than 10 KB",
    );
    assert_eq!(
        Interpreter::new()
            .run_source(&format!("{{{{length('{}')}}}}", "x".repeat(20000)))
            .unwrap(),
        "20000"
    );
}

#[test]
fn config_limit_string_size() {
    let run = |limit: &str, src: &str| {
        let mut i = Interpreter::new();
        i.config
            .merge(json::parse(&format!(r#"{{"limit": {limit}}}"#)).unwrap());
        i.run_source(src)
    };
    let grow = "{{$s = 'xxxxxxxxxxxxxxxx'}}{{for($i = 0; $i < 8; $i++)}}{{$s .= $s}}{{/for}}{{length($s)}}"; // 4096 bytes
    assert_eq!(run(r#"{"string": {"size": "4K"}}"#, grow).unwrap(), "4096");
    assert_eq!(run(r#"{"string": {"size": 4096}}"#, grow).unwrap(), "4096");
    has(
        run(r#"{"string": {"size": "2K"}}"#, grow).unwrap_err(),
        "string longer than 2 KB (raise limit.string.size)",
    );
    has(
        run(r#"{"string": {"size": 4000}}"#, grow).unwrap_err(),
        "string longer than 4000 bytes",
    );
    has(
        run(r#"{"string": {"size": true}}"#, grow).unwrap_err(),
        "config 'limit.string.size' must be a size such as \"256M\" or a number of bytes",
    );
    has(run(r#"{"string": {"size": "12X"}}"#, grow).unwrap_err(), "config 'limit.string.size': invalid string size '12X' (use bytes or a K, M or G suffix, e.g. 256M)");
    has(
        run(r#"{"string": {"size": 100}}"#, grow).unwrap_err(),
        "config 'limit.string.size': string size '100' is too small (minimum 1K)",
    );
    has(
        run(r#"{"string": {"length": 5}}"#, grow).unwrap_err(),
        "unknown config 'limit.string.length' (use size)",
    );
    has(
        run(r#"{"string": "1M"}"#, grow).unwrap_err(),
        "config 'limit.string' must be an object, as in {\"size\": \"256M\"}",
    );
    has(run(r#"{"string_size": 5}"#, grow).unwrap_err(), "unknown config 'limit.string_size' (use stack.size, call.depth, expression.depth, string.size or steps)");
    // the override (the CLI flag) wins and replaces the key, so a bad value there is not checked
    let mut i = Interpreter::new();
    i.config
        .merge(json::parse(r#"{"limit": {"string": {"size": true}}}"#).unwrap());
    i.string_size_override = Some(8192);
    assert_eq!(i.run_source(grow).unwrap(), "4096");
    // public parser
    assert_eq!(
        raxon_compile::interp::parse_string_size("256M").unwrap(),
        raxon_compile::interp::MAX_STRING_SIZE
    );
}

#[test]
fn cli_limit_string_size() {
    let d = tmp("cli_string_size", &[("a.rax", "{{$s = 'xxxxxxxxxxxxxxxx'}}{{for($i = 0; $i < 8; $i++)}}{{$s .= $s}}{{/for}}{{length($s)}}"),
                                     ("small.json", r#"{"limit": {"string": {"size": "2K"}}}"#)]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    let data = format!("-data={}", d.join("small.json").to_string_lossy());
    assert_eq!(cli(&[&a]).out, "4096");
    fails(
        cli(&[&a, "-limit.string.size=2K"]),
        1,
        "error: string longer than 2 KB (raise limit.string.size) (line 1)",
    );
    fails(cli(&[&a, &data]), 1, "string longer than 2 KB");
    // the flag wins over the data file, in either order
    assert_eq!(cli(&[&a, &data, "-limit.string.size=4K"]).out, "4096");
    assert_eq!(cli(&["-limit.string.size=4K", &a, &data]).out, "4096");
    fails(
        cli(&[&a, "-limit.string.size"]),
        1,
        "-limit.string.size needs a size, e.g. -limit.string.size=256M",
    );
    fails(
        cli(&[&a, "-limit.string.size=12X"]),
        1,
        "invalid string size '12X'",
    );
    fails(
        cli(&[&a, "-limit.string.size=1"]),
        1,
        "string size '1' is too small (minimum 1K)",
    );
    fails(
        cli(&[&a, "-limit.string.size=1K", "-limit.string.size=2K"]),
        1,
        "-limit.string.size= was given twice",
    );
}

#[test]
fn comparing_values_built_from_shared_copies_ends() {
    // `$a == $b` after 64 doublings used to run practically forever (2^64 items, though only 65 distinct arrays)
    let grow = |a: &str, b: &str| {
        format!("{{{{$a = [{a}]}}}}{{{{$b = [{b}]}}}}{{{{for($i = 0; $i < 64; $i++)}}}}{{{{$a = [$a, $a]}}}}{{{{$b = [$b, $b]}}}}{{{{/for}}}}")
    };
    assert_eq!(
        run_ok(&format!(
            "{}{{{{$a == $b}}}}|{{{{$a === $b}}}}|{{{{$a != $b}}}}",
            grow("1", "1")
        )),
        "true|true|false"
    );
    assert_eq!(
        run_ok(&format!(
            "{}{{{{$a == $b}}}}|{{{{$a !== $b}}}}",
            grow("1", "2")
        )),
        "false|true"
    );
    assert_eq!(
        run_ok(&format!(
            "{}{{{{$a = [$a, 1]}}}}{{{{$b = [$b, 2]}}}}{{{{$a == $b}}}}",
            grow("1", "1")
        )),
        "false"
    );
    // NaN stays unequal to itself; infinity is equal
    assert_eq!(run_ok("{{$x = [(1e308 * 10)]}}{{$x == $x}}|{{$n = [0 * (1e308 * 10)]}}{{$n == $n}}|{{$m = $n}}{{$n === $m}}"), "true|false|false");
}

#[test]
fn append_errors() {
    // `[]` appends to an array, an object or null only, as in PHP
    for (set, ty) in [
        ("5", "an int"),
        ("1.5", "a float"),
        ("'ab'", "a string"),
        ("''", "a string"),
        ("true", "true"),
    ] {
        let e = run_err(&format!("{{{{$x = {set}}}}}{{{{$x[] = 1}}}}"));
        assert!(
            e.contains(&format!(
                "cannot append to $x: it is {ty} ([] appends to an array, an object or null)"
            )),
            "{set}: {e}"
        );
    }
    // `[]` anywhere but on its own before `=`
    for src in [
        "{{$r[] == 1}}",
        "{{$x = $r[]}}",
        "{{(int) $r[] = 1}}",
        "{{$r[]}}",
        "{{$r[][0] = 1}}",
    ] {
        let e = run_err(src);
        assert!(
            e.contains("[] has no key: it can only append, as in {{$r[] = value}}"),
            "{src}: {e}"
        );
    }
}

#[test]
fn int_and_float_casts_of_non_numeric_text_are_errors() {
    // Deliberately unlike PHP: PHP casts `(int) 'abc'` and `(int) ''` to 0, and `(int) '5 apples'` to 5 (with a warning
    // for the leading number). rax follows its own rule for arithmetic, where non-numeric text is an error
    // (`'abc' - 1`), so a cast of it is the same error.
    for text in ["abc", "5 apples", "", " ", "0x1A", "1_000", "inf", "nan"] {
        let want = format!("'{text}' is not numeric");
        for src in [
            format!("{{{{(int) '{text}'}}}}"),
            format!("{{{{(integer) '{text}'}}}}"),
            format!("{{{{(float) '{text}'}}}}"),
            format!("{{{{(double) '{text}'}}}}"),
            format!("{{{{$a = '{text}'}}}}{{{{(int) $a}}}}"),
            format!("{{{{(int) $a = '{text}'}}}}"),
            format!("{{{{'{text}' - 1}}}}"),
            format!("{{{{'{text}' * 2}}}}"),
        ] {
            has(run_err(&src), &want);
        }
    }
    // numeric text casts as PHP does, spaces and tabs around it included
    assert_eq!(
        Interpreter::new()
            .run_source(
                "{{(int) '5'}} {{(int) ' 5 '}} {{(int) '1e3'}} {{(int) '-2.9'}} {{(float) '.5'}}"
            )
            .unwrap(),
        "5 5 1000 -2 0.5"
    );
}

#[test]
fn append_and_function_tag_errors() {
    // `[]` in a `for` clause: the same errors as on its own
    let brackets = "[] has no key: it can only append, as in {{$r[] = value}}";
    has(
        run_err("{{for($r[] == 1; $i < 1; $i++)}}{{/for}}"),
        brackets,
    );
    has(
        run_err("{{$x = 5}}{{for($x[] = 1; false; )}}{{/for}}"),
        "cannot append to $x: it is an int",
    );
    // a name in the function tag, as in PHP
    for src in [
        "{{function cmp($a)}}{{/function}}",
        "{{function cmp()}}x{{/function}}",
    ] {
        has(run_err(src), "a function has no name in its tag: write {{function($a, $b): string}} in its own file, name.rax, and the file name is the function's name");
    }
}

#[test]
fn cli_empty_set_value_before_a_bare_argument() {
    // `-set=a= 5` without quotes: the shell splits off ` 5`, which used to become the output file `5`
    let d = tmp("cli_empty_set", &[("a.rax", "{{json($a ?? 'none')}}")]);
    let p = |f: &str| d.join(f).to_string_lossy().to_string();
    for set in ["-set=a=", "-set[]=a="] {
        fails(cli(&[&p("a.rax"), set, "5"]), 1,
              &format!("{set} has an empty value and is followed by '5', which would be the output file: for the value ' 5' quote the whole option (\"{set} 5\"); for an empty value and an output file, give the output first or as -output=5"));
        assert!(
            !std::path::Path::new("5").exists() && !d.join("5").exists(),
            "no file 5 is written"
        );
    }
    // quoted, the value is ` 5`
    let c = cli(&[&p("a.rax"), "-set=a= 5"]);
    assert_eq!((c.code, c.out.as_str()), (Some(0), "\" 5\""), "{}", c.err);
    // an empty value with the output first, as -output=, or after another option in between
    for args in [
        vec![p("a.rax"), p("out1.txt"), "-set=a=".into()],
        vec![
            p("a.rax"),
            "-set=a=".into(),
            format!("-output={}", p("out2.txt")),
        ],
    ] {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut all = vec![];
        all.extend(args);
        let c = cli(&all);
        assert_eq!(c.code, Some(0), "{}", c.err);
    }
    assert_eq!(std::fs::read_to_string(d.join("out1.txt")).unwrap(), "\"\"");
    assert_eq!(std::fs::read_to_string(d.join("out2.txt")).unwrap(), "\"\"");
    // a value that ends with `=` is not empty
    let c = cli(&[&p("a.rax"), "-set=a=x=", &p("out3.txt")]);
    assert_eq!(c.code, Some(0), "{}", c.err);
    assert_eq!(
        std::fs::read_to_string(d.join("out3.txt")).unwrap(),
        "\"x=\""
    );
}

#[test]
fn cli_set_values_as_the_readme_shows() {
    // the table in README.md, "What -set= gives the variable"
    let d = tmp("cli_set_values", &[("a.rax", "{{type($a)}} {{json($a)}} {{json($a === null)}} {{json($a === '')}} {{json($a == null)}}")]);
    let a = d.join("a.rax").to_string_lossy().to_string();
    for (set, want) in [
        (Some("-set=a="), "string \"\" false true true"),
        (Some("-set=a=null"), "null null true false true"),
        (Some("-set=a=''"), "string \"''\" false false false"),
        (None, "null null true false true"),
    ] {
        let mut args = vec![a.as_str()];
        args.extend(set);
        let c = cli(&args);
        assert_eq!(
            (c.code, c.out.as_str()),
            (Some(0), want),
            "{set:?}: {}",
            c.err
        );
    }
}

#[test]
fn unicode_escape_errors() {
    // `\u{...}` in double quotes must name a Unicode character, as in PHP
    for hex in [
        "D800",
        "DFFF",
        "110000",
        "",
        "zz",
        "+41",
        "1234567",
        "000000000000110000",
    ] {
        has(run_err(&format!("{{{{\"\\u{{{hex}}}\"}}}}")), &format!("invalid \\u{{{hex}}} escape: not a Unicode character (use \\u{{0}} to \\u{{10FFFF}}, no surrogates)"));
    }
    has(
        run_err("{{\"\\u{41\"}}"),
        "unterminated \\u{...} escape: write \\u{41}",
    );
    has(compile_err("{{\"\\u{D800}\"}}"), "invalid \\u{D800} escape");
}

#[test]
fn a_string_cannot_end_with_a_lone_backslash() {
    // `\'` escapes the quote, as in PHP, so `'C:\'` never ends: the string runs past the `}}`
    let hint = |q: char| {
        format!("(a backslash before {q} escapes it: to end a string with a backslash, write two, as in {q}C:\\\\{q})")
    };
    for (src, col) in [
        ("{{'C:\\'}}", 3),
        ("{{$p = 'C:\\'}}", 8),
        ("a{{json('C:\\')}}b", 9),
    ] {
        let e = run_err(src);
        has(e.clone(), &format!("unterminated string in the tag at line 1, column {}: the string at line 1, column {col} runs past the }}}}", if src.starts_with('a') { 2 } else { 1 }));
        has(e, &hint('\''));
        has(compile_err(src), "unterminated string in the tag");
    }
    let e = run_err("{{\"C:\\\"}}");
    has(e.clone(), "unterminated string in the tag at line 1, column 1: the string at line 1, column 3 runs past the }}");
    has(e, &hint('"'));
    // on a later line, the line and column of the tag and of the string
    has(run_err("x\ny {{$a = 1 . 'C:\\'}} z"), "unterminated string in the tag at line 2, column 3: the string at line 2, column 14 runs past the }}");
    // a later quote closes the string, so the tag runs on to the next `}}`: the error that follows says why
    for src in ["{{'C:\\'}} it's {{1}}", "{{$p = 'C:\\'}} it's {{1}}"] {
        has(run_err(src), "; this tag runs on past a }}, as a backslash before ' escaped the quote that should have ended a string: to end a string with a backslash, write two, as in 'C:\\\\'");
    }
    // `\'` does not escape a double quote, so `"a\'}}b"` is a whole string: an error in its tag gets no hint
    let e = run_err("{{\"a\\'}}b\" +}}");
    has(e.clone(), "unexpected end of expression");
    assert!(!e.contains("backslash"), "{e}");
    // a string that never closes, without a backslash: no hint about one
    let e = run_err("{{'abc}}");
    has(e.clone(), "unterminated string in the tag at line 1, column 1: the string at line 1, column 3 runs past the }}");
    assert!(!e.contains("backslash"), "{e}");
    has(run_err("{{"), "unterminated tag at line 1, column 1");
    // two backslashes end the string with one; a string may hold an escaped quote and `}}`
    let mut i = Interpreter::new();
    assert_eq!(
        i.run_source("{{'C:\\\\'}}|{{\"C:\\\\\"}}|{{'a\\'}}b'}}|{{json('a\\'}}b')}}")
            .unwrap(),
        "C:\\|C:\\|a'}}b|\"a'}}b\""
    );
}

#[test]
fn power_modulo_and_short_ternary_errors() {
    // `%` makes both sides whole numbers, so a divisor below 1 is zero, as in PHP
    has(run_err("{{1 % 0.5}}"), "modulo by zero (line 1)");
    has(run_err("{{$a = 4}}{{$a %= 0.9}}"), "modulo by zero");
    has(run_err("{{2 ** 'x'}}"), "'x' is not numeric (line 1)");
    has(run_err("{{2 ** [1]}}"), "array is not numeric");
    has(run_err("{{2 **}}"), "unexpected end of expression");
    has(run_err("{{** 2}}"), "unexpected '**' in expression");
    has(run_err("{{json(3 ?:)}}"), "unexpected end of expression");
    // a long `**` chain is capped as deep nesting, not a crash
    let chain = format!("{{{{json(2{})}}}}", " ** 1".repeat(5000));
    has(run_err(&chain), "expression nested deeper than 1024 levels");
}

#[test]
fn literal_block_errors() {
    has(
        compile_err("{{literal}}no end"),
        "{{literal}} without {{/literal}} (line 1, column 1)",
    );
    has(
        run_err("x\n {{literal}}{{$a}}"),
        "{{literal}} without {{/literal}} (line 2, column 2)",
    );
    // `{{/ literal}}` is not the closing tag
    has(
        run_err("{{literal}}a{{/ literal}}"),
        "{{literal}} without {{/literal}}",
    );
    has(run_err("{{/literal}}"), "unexpected {{/literal}}");
}

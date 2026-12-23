//! What `compile` does and the original `raxon_rax` did not: elements in brackets, modifiers, bit operators and the
//! other syntax of the newer tokenizer.
use raxon_compile::{compile, json, Interpreter};

/// With the function files of this crate (`Function/*.rax`).
fn external() -> Interpreter {
    let mut i = Interpreter::new();
    i.function_dirs
        .push(concat!(env!("CARGO_MANIFEST_DIR"), "/Function").into());
    i
}

fn run(src: &str) -> String {
    Interpreter::new()
        .run_source(src)
        .unwrap_or_else(|e| panic!("{src}: {e}"))
}

#[track_caller]
fn fails(src: &str, want: &str) {
    let e = Interpreter::new().run_source(src).unwrap_err();
    assert!(e.contains(want), "{src}: expected '{want}' in: {e}");
}

#[track_caller]
fn all(cases: &[(&str, &str)]) {
    for (src, want) in cases {
        assert_eq!(run(src), *want, "{src}");
    }
}

#[test]
fn an_item_is_read_with_brackets() {
    all(&[
        ("{{$l = [1, 2, 3]}}{{$l[2]}}{{$l['1']}}{{$i = 0}}{{$l[$i]}}", "321"),
        ("{{$u = ['name' => 'Ada', 'tags' => ['x', 'y']]}}{{$u['name']}} {{$u['tags'][1]}} {{$u.tags[0]}}", "Ada y x"),
        ("{{$l = [1, 2]}}{{$l[0] + $l[1] * 2}}", "5"),
        ("{{$l = [1, 2]}}{{-$l[1]}} {{!$l[1]}} {{$l[count($l) - 1]}}", "-2 false 2"),
        ("{{[4, 5][1]}} {{(['a' => 6])['a']}}", "5 6"),
        // an item that is not there is null
        ("{{$l = [1]}}{{$l[5] ?? 'none'}} {{$none['x']['y'] ?? 'none'}} {{type($l['x'])}}", "none none null"),
        ("{{$n = 5}}{{type($n[0])}}", "null"),
        // a dot in a key separates two keys, as in `$u.a.b`
        ("{{$u = ['a' => ['b' => 7]]}}{{$k = 'a.b'}}{{$u[$k]}} {{$u.a.b}}", "7 7"),
        // true is 1, false is 0
        ("{{$l = ['no', 'yes']}}{{$l[true]}} {{$l[1 > 2]}}", "yes no"),
        // a character of a string
        ("{{$s = 'héllo'}}{{$s[1]}}{{$s[-1]}}{{$s['0']}}{{type($s[9])}}", "éohnull"),
        ("{{foreach([[1, 2], [3, 4]] as $r)}}{{$r[1]}}{{/foreach}}", "24"),
        ("{{$u = ['l' => [1, 2]]}}{{foreach($u['l'] as $x)}}{{$x}}{{/foreach}}", "12"),
    ]);
    fails("{{$l = [1]}}{{$l[[1]]}}", "an array cannot be a key");
    fails("{{$s = 'abc'}}{{$s['x']}}", "needs a number as its key");
}

#[test]
fn an_element_is_assigned_with_brackets() {
    let show = |src: &str| run(&format!("{src}{{{{json($a)}}}}"));
    for (src, want) in [
        // Input/Rax/Array.rax
        (
            "{{$a[] = 2}}{{$two = 2}}{{$a[$two] = 3}}",
            r#"{"0":2,"2":3}"#,
        ),
        ("{{$a = [1, 2]}}{{$a[1] = 5}}{{$a[2] = 6}}", "[1,5,6]"),
        ("{{$a[0] = 1}}{{$a[1] = 2}}", "[1,2]"),
        (
            "{{$a['x']['y'] = 1}}{{$a['x']['z'] = 2}}",
            r#"{"x":{"y":1,"z":2}}"#,
        ),
        ("{{$a['l'][] = 1}}{{$a['l'][] = 2}}", r#"{"l":[1,2]}"#),
        ("{{$a = null}}{{$a[0][0] = 1}}", "[[1]]"),
        // every operator
        (
            "{{$a = [1, 'x', 8]}}{{$a[0] += 4}}{{$a[1] .= 'y'}}{{$a[2]++}}",
            r#"[5,"xy",9]"#,
        ),
        (
            "{{$a['n'] ??= 1}}{{$a['n'] ??= 2}}{{$a['m']++}}",
            r#"{"n":1,"m":1}"#,
        ),
        ("{{(int)$a['n'] = '7'}}", r#"{"n":7}"#),
        // an element keeps its place
        (
            "{{$a = ['x' => 1, 'y' => 2]}}{{$a['x'] = 3}}",
            r#"{"x":3,"y":2}"#,
        ),
        // keys
        ("{{$a[true] = 1}}{{$a[false] = 0}}", r#"{"1":1,"0":0}"#),
        ("{{$a[null] = 1}}", r#"{"":1}"#),
        ("{{$k = 'x.y'}}{{$a[$k] = 1}}", r#"{"x":{"y":1}}"#),
        ("{{$i = 1}}{{$a[$i + 1] = 'two'}}", r#"{"2":"two"}"#),
        // a copy does not change with it
        ("{{$a = [1]}}{{$b = $a}}{{$b[0] = 2}}", "[1]"),
        ("{{$a.b = [1]}}{{$a.b[0] = 2}}", r#"{"b":[2]}"#),
        ("{{for($a[0] = 0; $a[0] < 3; $a[0]++)}}{{/for}}", "[3]"),
        (
            "{{for($i = 0; $i < 2; $a['l'][] = $i)}}{{$i++}}{{/for}}",
            r#"{"l":[1,2]}"#,
        ),
    ] {
        assert_eq!(show(src), want, "{src}");
    }
    fails(
        "{{$a = 'text'}}{{$a[0] = 'x'}}",
        "cannot set an element of $a: a string has no elements (line 1)",
    );
    fails("{{$a = [5]}}{{$a[0]['x'] = 1}}", "an int has no elements");
    fails(
        "{{$a = [5]}}{{$a[0][] = 1}}",
        "cannot append to $a: it is an int",
    );
    fails("{{$a[[1]] = 1}}", "an array cannot be a key");
}

#[test]
fn a_modifier_calls_a_function_with_the_value_before_it() {
    let d = std::env::temp_dir().join(format!("raxon_compile_mod_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for (name, body) in [(
        "my.glue",
        "function($s, $t, $u = ''): mixed { return $s . $t . $u; }",
    )] {
        std::fs::write(d.join(format!("{name}.rax")), body).unwrap();
    }
    for (src, want) in [
        // Input/Rax/Modifier.rax, with a function file
        (
            "{{$s = 'test1'}}{{$s|>upper|>lower|>my.glue:'23'}}",
            "test123",
        ),
        ("{{'a'|>my.glue:'b':'c'}}", "abc"),
        ("{{$x = 'a'|>upper}}{{$x}}", "A"),
        // it belongs to the one value before it
        ("{{'a' . 'b'|>upper}} {{('a' . 'b')|>upper}}", "aB AB"),
        ("{{1 + [1, 2]|>count}} {{-[1, 2]|>count}}", "3 -2"),
        (
            "{{$l = ['a', 'b']}}{{$l[1]|>upper}} {{$l|>count + 1}}",
            "B 3",
        ),
        ("{{true ? 'a'|>my.glue:'b' : 'c'}}", "ab"),
        ("{{upper('a'|>my.glue:('b' . 'c'))}}", "ABC"),
        ("{{[1, 2]|>json[0]}}", "["),
    ] {
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        assert_eq!(
            i.run_source(src).unwrap_or_else(|e| panic!("{src}: {e}")),
            want,
            "{src}"
        );
    }
    std::fs::remove_dir_all(&d).unwrap();
    fails("a\n{{'x'|>nope}}", "unknown function 'nope' (line 2)");
    fails("{{'x'|>upper:1}}", "upper() expects 1 argument, got 2");
    fails(
        &format!("{{{{'x'{}}}}}", "|>upper".repeat(1100)),
        "nested deeper than 1024 levels (raise limit.expression.depth)",
    );
}

#[test]
fn external_functions() {
    let get = |src: &str| external().run_source(src);
    for (src, want) in [
        // Input/Rax/Modifier.rax and Input/Rax/Array.rax
        ("{{$string = 'test1'}}\n{{$string|>string.to.upper|>string.to.lower|>string.concat:'23'}}", "test123"),
        ("{{$data[] = 2}}\n{{$two = 2}}\n{{$data[$two] = 3}}\n{{debug($data)}}", "{\n    \"0\": 2,\n    \"2\": 3\n}"),
        ("{{string.to.upper('héy')}} {{string.to.lower('HÉY')}}", "HÉY héy"),
        ("{{string.concat('a')}} {{string.concat('a', 1, 2.5, null, true)}}", "a a12.5true"),
        // text has quotes and null is visible, so the types can be told apart
        ("{{debug('5')}} {{debug(5)}} {{debug(null)}} {{debug(false)}} {{debug([])}}", "\"5\" 5 null false []"),
        ("{{debug(1, 'a')}}", "1\n\"a\""),
        ("[{{trim(\" \\t é x \\n\")}}] [{{trim('')}}] [{{trim('   ')}}] {{' a'|>trim}}", "[é x] [] [] a"),
    ] {
        assert_eq!(get(src).unwrap_or_else(|e| panic!("{src}: {e}")), want, "{src}");
    }
    // debug() writes the same text as the JSON writer
    let text = r#"{"a":[1,[],{"b":null,"c.d":"x\"y\n"}],"":1.0,"1":{"e":{}},"é":[[["z"]]]}"#;
    let mut i = external();
    let value = json::parse(text).unwrap();
    i.set("v", value.clone());
    assert_eq!(i.run_source("{{debug($v)}}").unwrap(), value.to_json(true));
    // they are files: without their folder they are unknown, and an own file with the same name replaces them
    for f in [
        "string.to.upper",
        "string.to.lower",
        "string.concat",
        "trim",
        "debug",
        "day.type",
    ] {
        let mut i = Interpreter::new();
        i.base_dir = std::env::temp_dir(); // not the folder of this crate, which has them in `Function`
        let e = i.run_source(&format!("{{{{{f}('a')}}}}")).unwrap_err();
        assert!(e.contains(&format!("unknown function '{f}'")), "{f}: {e}");
        let e = get(&format!("{{{{{f}()}}}}")).unwrap_err();
        assert!(e.contains("missing argument $"), "{f}: {e}");
    }
}
#[test]
fn return_with_a_value_in_parentheses() {
    let d = std::env::temp_dir().join(format!("raxon_compile_return_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let get = |tag: &str| {
        std::fs::write(
            d.join("f.rax"),
            format!("function($a): mixed {{\n{tag}\n}}"),
        )
        .unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        i.run_source("{{f('a')}}")
    };
    for (tag, want) in [
        ("return ($a);", "a"),
        ("return($a);", "a"),
        ("return ($a) . 'b';", "ab"),
        ("return ($a . 'x') . ($a . 'y');", "axay"),
        ("return (true ? '[' : '{') . $a;", "[a"),
        ("return (1 + 2) * 3;", "9"),
        ("return ([4, 5])[1];", "5"),
        ("return ($a)|>upper;", "A"),
        ("return;", ""),
    ] {
        assert_eq!(
            get(tag).unwrap_or_else(|e| panic!("{tag}: {e}")),
            want,
            "{tag}"
        );
    }
    for tag in ["return ();", "return (1, 2);"] {
        assert!(get(tag).is_err(), "{tag}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_function_has_a_return_type() {
    let d = std::env::temp_dir().join(format!("raxon_compile_types_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // the type of a value that f() gives, for a function tag and its contents
    let get = |ty: &str, body: &str| {
        std::fs::write(
            d.join("f.rax"),
            format!("function($a = 1){ty} {{ {body} }}"),
        )
        .unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        i.run_source("{{$v = f()}}{{type($v)}} {{json($v)}}")
    };
    for (ty, body, want) in [
        (": string", "return 'a';", "string \"a\""),
        (":STRING", "return 'a';", "string \"a\""),
        (": int", "return 5;", "int 5"),
        (": integer", "return 5;", "int 5"),
        (": bool", "return 1 > 2;", "boolean false"),
        (": boolean", "return 1 > 2;", "boolean false"),
        (": ?boolean", "return null;", "null null"),
        (": integer|boolean", "return true;", "boolean true"),
        (": double", "return 1.5;", "float 1.5"),
        (": array", "return [1];", "array [1]"),
        (": array", "return ['k' => 1];", "object {\"k\":1}"),
        (": object", "return ['k' => 1];", "object {\"k\":1}"),
        (": null", "return null;", "null null"),
        (": ?int", "return null;", "null null"),
        (": ?int", "return 5;", "int 5"),
        (": int | string | null", "return 'a';", "string \"a\""),
        (": mixed", "return 1.5;", "float 1.5"),
        (": mixed", "", "null null"),
        // an int fits in a float, as in PHP
        (": float", "return 5;", "float 5.0"),
        (": int|float", "return 5;", "int 5"),
        // without `{{return}}` it is the text that was printed
        (": string", "echo 'b', $a;", "string \"b1\""),
        (": string", "echo \" \\n \";", "string \"\""),
        (": ?string", "", "null null"),
        (": void", "return;", "null null"),
        (": void", "", "null null"),
        (": void", "echo 'text';", "string \"text\""),
    ] {
        assert_eq!(
            get(ty, body).unwrap_or_else(|e| panic!("{ty} {body}: {e}")),
            want,
            "{ty} {body}"
        );
    }
    for (ty, body, want) in [
        (
            "",
            "return 1;",
            "a function needs a return type, as in function($a): string { ... }",
        ),
        (
            ": int",
            "return 'a';",
            "f() must return int, not string (line 1)",
        ),
        // nothing is converted
        (": int", "return '5';", "f() must return int, not string"),
        (": int", "return 1.0;", "f() must return int, not float"),
        (
            ": string",
            "return 5;",
            "f() must return string, not int",
        ),
        (": string", "return;", "f() must return string, not null"),
        (
            ": int|float",
            "return null;",
            "f() must return int|float, not null",
        ),
        (
            ": object",
            "return [1];",
            "f() must return object, not array",
        ),
        (": void", "return 1;", "f() must return void, not int"),
        (
            ": int",
            "",
            "f() must return int, but it ended without return",
        ),
        (": int", "echo 5;", "f() must return int, not string"),
        // a type that is not right
        (": text", "", "unknown return type 'text' (use string, int, integer, float, double, bool, boolean, array,"),
        (":", "", "a return type ends where a name belongs"),
        (": int|", "", "a return type ends where a name belongs"),
        (": ?", "", "a return type ends where a name belongs"),
        (": int string", "", "unexpected 'string' in a return type"),
        (": 'int'", "", "in a return type"),
        (": integer", "return 'a';", "f() must return integer, not string"),
        (": boolean", "return 1;", "f() must return boolean, not int"),
        (": ?int|string", "", "a return type with ? has one name"),
        (": ?mixed", "", "mixed and void stand alone"),
        (": void|int", "", "mixed and void stand alone"),
        (
            " string",
            "",
            "expected ': type' after function(...), got 'string'",
        ),
    ] {
        let e = get(ty, body).unwrap_err();
        assert!(e.contains(want), "{ty} {body}: expected '{want}' in: {e}");
    }
    // a block
    std::fs::write(
        d.join("f.rax"),
        "function(): string { echo '[', $content, ']'; }",
    )
    .unwrap();
    let mut i = Interpreter::new();
    i.function_dirs.push(d.clone());
    assert_eq!(i.run_source("{{f()}}a{{/f}}").unwrap(), "[a]");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_function_can_have_argument_types() {
    let d = std::env::temp_dir().join(format!("raxon_compile_arguments_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // calls f() with these parameters and arguments: the type and value of $a
    let get = |params: &str, args: &str| {
        std::fs::write(
            d.join("f.rax"),
            format!("function({params}): string {{ return type($a) . ' ' . json($a); }}"),
        )
        .unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        i.run_source(&format!("\n{{{{f({args})}}}}"))
            .map(|s| s.trim().to_string())
    };
    for (params, args, want) in [
        ("string $a", "'x'", "string \"x\""),
        ("STRING $a", "'x'", "string \"x\""),
        ("int $a", "5", "int 5"),
        ("integer $a", "5", "int 5"),
        ("bool $a", "true", "boolean true"),
        ("boolean $a", "false", "boolean false"),
        ("float $a", "1.5", "float 1.5"),
        ("array $a", "[1]", "array [1]"),
        ("array $a", "['k' => 1]", "object {\"k\":1}"),
        ("object $a", "['k' => 1]", "object {\"k\":1}"),
        ("null $a", "null", "null null"),
        ("mixed $a", "null", "null null"),
        ("?int $a", "null", "null null"),
        ("? int $a", "5", "int 5"),
        ("int|string|null $a", "'x'", "string \"x\""),
        ("null | int $a", "null", "null null"),
        // an int fits in a float
        ("float $a", "5", "float 5.0"),
        ("double $a", "5", "float 5.0"),
        ("int|float $a", "5", "int 5"),
        // defaults, and with and without a type
        ("int $a = 1 + 1", "", "int 2"),
        ("?int $a = null", "", "null null"),
        ("$b, int $a", "'x', 5", "int 5"),
        ("int $b, $a = [1, 2]", "5", "array [1,2]"),
        (
            "array $a = ['k' => 1], string $b = ','",
            "",
            "object {\"k\":1}",
        ),
        // extra arguments have no type
        ("int $a", "5, 'x'", "int 5"),
    ] {
        assert_eq!(
            get(params, args).unwrap_or_else(|e| panic!("{params} {args}: {e}")),
            want,
            "{params} {args}"
        );
    }
    for (params, args, want) in [
        ("int $a", "'x'", "f() expects int for $a, not string"),
        ("int $a", "'x'", "(line 2)"),
        // nothing is converted
        ("int $a", "'5'", "f() expects int for $a, not string"),
        ("int $a", "5.0", "f() expects int for $a, not float"),
        ("string $a", "5", "f() expects string for $a, not int"),
        ("boolean $a", "1", "f() expects boolean for $a, not int"),
        ("object $a", "[1]", "f() expects object for $a, not array"),
        ("int $a", "null", "f() expects int for $a, not null"),
        ("int|float $a", "null", "f() expects int|float for $a, not null"),
        ("$b, ?int $a", "1, 'x'", "f() expects ?int for $a, not string"),
        ("int $a", "", "missing argument $a for f()"),
        // a default has to fit as well
        ("int $a = null", "", "f() expects int for $a, not null"),
        // a type that is not right
        ("text $a", "1", "unknown argument type 'text' (use string, int, integer, float, double, bool, boolean, array, object, null, mixed)"),
        ("void $a", "1", "void is no argument type"),
        ("? $a", "1", "an argument type ends where a name belongs"),
        ("int| $a", "1", "an argument type ends where a name belongs"),
        ("int string $a", "1", "unexpected 'string' in an argument type"),
        ("'int' $a", "1", "in an argument type"),
        ("(int) $a", "1", "in an argument type"),
        ("?int|string $a", "1", "an argument type with ? has one name"),
        ("?mixed $a", "1", "mixed and void stand alone as an argument type"),
        ("$a int", "1", "expected '=' after parameter"),
        ("int", "1", "function parameters must be variables"),
    ] {
        let e = get(params, args).unwrap_err();
        assert!(e.contains(want), "{params} {args}: expected '{want}' in: {e}");
    }
    // $arguments has the converted value; a code block, a modifier and a block tag check the types too
    let run = |file: &str, src: &str| {
        std::fs::write(d.join("f.rax"), file).unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        i.run_source(src)
    };
    let code = "function (float $a, ?string $b = null): string { return json($arguments); }";
    assert_eq!(run(code, "{{f(1, 'x', 2)}}").unwrap(), "[1.0,\"x\",2]");
    assert_eq!(run(code, "{{1|>f}}").unwrap(), "[1.0]");
    let e = run(code, "{{1|>f:2}}").unwrap_err();
    assert!(e.contains("f() expects ?string for $b, not int"), "{e}");
    let block = "function(string $a): string { echo $a, '[', $content, ']'; }";
    assert_eq!(run(block, "{{f('x')}}a{{/f}}").unwrap(), "x[a]");
    let e = run(block, "{{f(1)}}a{{/f}}").unwrap_err();
    assert!(e.contains("f() expects string for $a, not int"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn foreach_gives_whole_number_keys_as_int() {
    all(&[
        ("{{foreach([5 => 'a', 7 => 'b'] as $k => $v)}}{{$k + 1}} {{type($k)}};{{/foreach}}", "6 int;8 int;"),
        ("{{$a = [1, 2]}}{{$a['x'] = 3}}{{foreach($a as $k => $v)}}{{json($k)}} {{/foreach}}", "0 1 \"x\" "),
        // as PHP: only as an int is written
        (
            "{{foreach(['-5' => 1, '007' => 2, '-0' => 3, '1e3' => 4, '+1' => 5, '' => 6, '9223372036854775807' => 7, '9223372036854775808' => 8] as $k => $v)}}{{json($k)}} {{/foreach}}",
            "-5 \"007\" \"-0\" \"1e3\" \"+1\" \"\" 9223372036854775807 \"9223372036854775808\" ",
        ),
        // the key finds its item again
        ("{{$a = [5 => 'a', 'k' => 'b']}}{{foreach($a as $k => $v)}}{{$a[$k]}}{{/foreach}}", "ab"),
    ]);
}

#[test]
fn stray_tags_and_functions_name_their_line() {
    fails("\n\n{{else}}", "unexpected {{else}} (line 3)");
    fails("\n{{/if}}\n\n", "unexpected {{/if}} (line 2)");
    fails(
        "{{if(1)}}\n{{/if}}\n{{elseif(1)}}",
        "unexpected {{elseif}} (line 3)",
    );
    fails(
        "\n{{function(): int}}{{return 1}}{{/function}}",
        "function() can only be used in its own function file (line 2)",
    );
}

#[test]
fn a_function_file_holds_one_function() {
    let dir = std::env::temp_dir().join(format!("raxon_one_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // what f() gives with this function file
    let run = |file: &str, src: &str| {
        std::fs::write(dir.join("f.rax"), file).unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(dir.clone());
        i.run_source(src)
    };
    let one = "function(): int { return 1; }";
    let two = "function(): int { return 2; }";
    for (file, line) in [
        (format!("{one}\n{two}"), 2),
        (format!("{one}{two}"), 1),
        // the same function twice, and three of them: the second is named
        (format!("{one}\n\n{one}"), 3),
        (format!("{one}\n{two}\n{one}"), 2),
        (format!("// text\n{one} /*\n*/ {two}"), 3),
    ] {
        for src in [
            "{{f()}}",
            "{{1|>f}}",
            "{{$a = f()}}",
            "{{code}}f();{{/code}}",
        ] {
            let e = run(&file, src).unwrap_err();
            let want =
                format!("f.rax: a second function(...): a file holds one function (line {line})");
            assert!(
                e.contains(&want),
                "{file}\n{src}: expected '{want}' in: {e}"
            );
        }
    }
    // comments around one function are fine, also with a tag in them
    for file in [
        one.to_string(),
        format!("\n/* {two} */\n{one} // {two}"),
        format!("// {{{{/code}}}} {two}\n{one}\n# {{{{code}}}}"),
    ] {
        assert_eq!(
            run(&file, "{{f()}}{{f()}}").unwrap_or_else(|e| panic!("{file}: {e}")),
            "11",
            "{file}"
        );
    }
    // a file that is never called is not read
    assert_eq!(
        run(&format!("{one}{two}"), "{{if(0)}}{{f()}}{{/if}}x").unwrap(),
        "x"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_void_function_prints_in_a_code_block() {
    let dir = std::env::temp_dir().join(format!("raxon_void_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in [
        (
            "show",
            "function($a): void { echo '<', $a, '>'; if ($a == 2) { return; } echo '!'; }",
        ),
        ("outer", "function(): void { show(1); show(2); }"),
        ("text", "function(): string { echo 'text'; }"),
        ("any", "function(): mixed { echo 'any'; }"),
        ("quiet", "function(): void { $a = 1; }"),
    ] {
        std::fs::write(dir.join(format!("{name}.rax")), text).unwrap();
    }
    let run = |src: &str| {
        let mut i = Interpreter::new();
        i.function_dirs.push(dir.clone());
        i.run_source(src)
    };
    for (src, want) in [
        // `return` keeps what was printed, also in a tag
        ("{{show(1)}}{{show(2)}}", "<1>!<2>"),
        ("{{code}}show(1); show(2); 3|>show;{{/code}}", "<1>!<2><3>!"),
        ("{{code}}outer();{{/code}} {{outer()}}", "<1>!<2> <1>!<2>"),
        // once, not twice
        (
            "{{code}}echo show(1); $a = show(2); echo '=', $a;{{/code}}",
            "<1>!=<2>",
        ),
        // other functions give a value, which is dropped
        ("{{code}}text(); any(); quiet(); upper('a');{{/code}}", ""),
    ] {
        assert_eq!(
            run(src).unwrap_or_else(|e| panic!("{src}: {e}")),
            want,
            "{src}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bit_operators() {
    all(&[
        ("{{12 & 10}} {{12 | 3}} {{12 ^ 10}} {{1 << 4}} {{-16 >> 2}} {{~5}}", "8 15 6 16 -4 -6"),
        ("{{1 << 64}} {{1 << 63}} {{5 >> 64}} {{-5 >> 99}}", "0 -9223372036854775808 0 -1"),
        ("{{'6' & 3.9}} {{true | 4}}", "2 5"),
        // the order of PHP 8
        ("{{1 + 1 << 2}} {{'a' . 1 << 2}} {{1 | 2 & 2 == 2}} {{1 | 6 ^ 3}}", "8 a4 1 5"),
        ("{{$a = 12}}{{$a &= 10}}{{$a}} {{$a |= 1}}{{$a}} {{$a ^= 3}}{{$a}} {{$a <<= 2}}{{$a}} {{$a >>= 3}}{{$a}}", "8 9 10 40 5"),
        ("{{for($i = 1; $i < 20; $i <<= 1)}}{{$i}} {{/for}}", "1 2 4 8 16 "),
    ]);
    fails("{{1 << -1}}", "bit shift by a negative number");
    fails("{{'x' & 1}}", "'x' is not numeric");
}

#[test]
fn the_newer_tokenizer() {
    all(&[
        ("{{1 <> 2}} {{1 <> 1}}", "true false"),
        ("{{-2 ** 2}} {{(-2) ** 2}} {{2 ** -1}}", "-4 4 0.5"),
        ("{{$i = 5}}{{$x = 1. + 2}}{{$x}} {{(int) .5}}", "3.0 0"),
        (
            "{{$x = 1 /* one */ + 2 // three}}{{$x}}{{/* nothing */}}",
            "3",
        ),
        // `??=` does not evaluate its right side when it is not needed
        ("{{$a = 1}}{{$a ??= nope()}}{{$a}}", "1"),
    ]);
    fails("{{(1 + 2}}", "unclosed '('");
    fails("{{$a?->b}}", "unexpected '?->' in expression");
}

#[test]
fn compiled_json_of_the_newer_tokenizer_runs() {
    let src = "{{$a['x'][0] = 'v'}}{{$a['x'][0]|>upper}} {{$n |= 6}}{{$n}} {{-2 ** 2}}";
    let text = compile(src).unwrap().to_json(true);
    let out = Interpreter::new()
        .run_value(&json::parse(&text).unwrap())
        .unwrap();
    assert_eq!(out, "V 6 -4");
}

#[test]
fn a_line_with_only_comments_is_removed() {
    all(&[
        ("a\n{{/* c */}}\nb", "a\nb"),
        ("{{// c}}\na\n  {{# c}}  \nb\n", "a\nb\n"),
        ("a\n{{/* c */}}{{// d}} {{$x = 1}}\nb", "a\nb"),
        ("a\r\n{{/* c */}}\r\nb", "a\r\nb"),
        ("a\n{{/* one\n   two */}}\nb", "a\nb"),
        ("{{if(1)}}\n  {{/* c */}}\n  a\n{{/if}}\n", "  a\n"),
        ("\u{feff}{{/* c */}}\na", "a"),
        // empty lines of the template stay, and so do lines that print something
        ("a\n\n{{/* c */}}\n\nb", "a\n\n\nb"),
        (
            "a{{/* c */}}\nb {{/* c */}} c\n{{1}}{{/* c */}}\nd",
            "a\nb  c\n1\nd",
        ),
        ("a\n{{null}}{{/* c */}}\nb", "a\n\nb"),
        // in a literal block it is text
        ("{{literal}}\n{{/* c */}}\n{{/literal}}", "{{/* c */}}\n"),
    ]);
    // the same from compiled JSON
    let text = compile("a\n {{/* c */}}\nb").unwrap().to_json(false);
    let out = Interpreter::new().run_value(&json::parse(&text).unwrap());
    assert_eq!(out.unwrap(), "a\nb");
}

#[test]
fn the_literal_tags_can_be_printed() {
    all(&[
        // in quotes it is a string, not a tag
        ("{{'{{/literal}}'}}", "{{/literal}}"),
        ("{{\"{{/literal}}\"}}", "{{/literal}}"),
        // inside a block: close it, print the text and open it again
        (
            "{{literal}}a {{$x}} {{/literal}}{{'{{/literal}}'}}{{literal}} b {{$y}}{{/literal}}",
            "a {{$x}} {{/literal}} b {{$y}}",
        ),
        // a whole block
        (
            "{{'{{literal}}'}}{{literal}}{{$x}}{{/literal}}{{'{{/literal}}'}}",
            "{{literal}}{{$x}}{{/literal}}",
        ),
    ]);
    // a block ends at the first `{{/literal}}`, also when that is in quotes
    fails(
        "{{literal}}{{'{{/literal}}'}}{{/literal}}",
        "unexpected {{/literal}}",
    );
    fails("{{/literal}}", "unexpected {{/literal}}");
}

#[test]
fn a_code_block_runs_statements() {
    all(&[
        ("{{code}}echo 'a';{{/code}}", "a"),
        ("{{code}}print 'a'; print('b'); print ('c') . 'd';{{/code}}", "abcd"),
        ("{{code}}echo 1, ' ', 2 + 3, null, true;{{/code}}", "1 5true"),
        // the last statement may go without `;`
        ("{{code}}$a = 1; echo $a{{/code}}", "1"),
        ("{{code}}{{/code}}", ""),
        // only echo and print print
        ("{{code}}$a = 1; $a; 5; upper('a'); $a + 1;{{/code}}", ""),
        ("{{code}}$a['x'][] = 5; (int) $b = '7'; $b++; echo json($a), $b;{{/code}}", "{\"x\":[5]}8"),
        // variables are those of the template
        ("{{$a = 1}}{{code}}$a += 2;{{/code}}{{$a}}", "3"),
        ("{{code}}if (0) { echo 1; } else if (1) { echo 2; } else { echo 3; }{{/code}}", "2"),
        ("{{code}}foreach (['a' => 1, 'b' => 2] as $k => $v) { echo $k, $v; }{{/code}}", "a1b2"),
        ("{{code}}for ($i = 0; $i < 9; $i++) { if ($i == 1) { continue; } if ($i > 3) { break; } echo $i; }{{/code}}", "023"),
        ("{{code}}$i = 3; while ($i > 0) { echo $i; $i--; }{{/code}}", "321"),
        // an if in an if, each with its own else
        ("{{code}}if (1) { if (0) { echo 1; } else { echo 2; } } else { echo 3; } echo 4;{{/code}}", "24"),
        ("{{code}}if (0) { } ; if (1) { } echo 1;{{/code}}", "1"),
        // strings and comments may hold anything
        ("{{code}}echo '{{/code}} { } ;'; /* {{/code}} ' */ # it's }}\n// }\necho \"\\\"}\";{{/code}}", "{{/code}} { } ;\"}"),
        ("{{code}}echo 1; // the end {{/code}}2", "12"),
        // around and between tags
        ("{{foreach([1, 2, 3] as $x)}}{{code}}if ($x == 2) { continue; } echo $x;{{/code}},{{/foreach}}", "1,3,"),
        ("{{code}}echo 1; return; echo 2;{{/code}}3", "1"),
        ("{{literal}}{{code}}echo 1;{{/code}}{{/literal}}", "{{code}}echo 1;{{/code}}"),
        // the lines of a block that prints nothing are removed
        ("a\n{{code}}\n$a = 1;\n\nif ($a) { $a = 2; }\n{{/code}}\nb", "a\nb"),
        ("a\n{{code}}\n    echo 'x';\n{{/code}}\nb", "a\nx\nb"),
    ]);
    // the same from compiled JSON
    let text = compile("{{code}}upper('a'); echo 1, 2;{{/code}}")
        .unwrap()
        .to_json(false);
    let out = Interpreter::new().run_value(&json::parse(&text).unwrap());
    assert_eq!(out.unwrap(), "12");
}

#[test]
fn a_switch_in_a_code_block() {
    let get = |code: &str| {
        Interpreter::new()
            .run_source(&format!("{{{{code}}}}{code}{{{{/code}}}}"))
            .unwrap_or_else(|e| panic!("{code}: {e}"))
    };
    // without break it goes on into the next case; default is used when nothing is equal
    let fall = |v: &str| {
        get(&format!("switch ({v}) {{ case 1: echo 'one '; case 2: case 3: echo 'two-three '; break; default: echo 'other '; case 4: echo 'four '; }} echo 'end';"))
    };
    assert_eq!(fall("1"), "one two-three end");
    assert_eq!(fall("2"), "two-three end");
    assert_eq!(fall("3"), "two-three end");
    assert_eq!(fall("4"), "four end");
    assert_eq!(fall("5"), "other four end");
    // compared as `==` does
    assert_eq!(fall("'1'"), "one two-three end");
    assert_eq!(fall("'a'"), "other four end");
    for (code, want) in [
        ("switch (1) { }", ""),
        ("switch (1) { case 2: echo 'a'; }", ""),
        ("switch (null) { case false: echo 'a'; }", "a"),
        ("$a = 5; switch (true) { case $a < 3: echo 'low'; break; case $a < 9: echo 'mid'; break; default: echo 'high'; }", "mid"),
        // a `:` that does not end the case
        ("switch ('b:') { case 'a:': echo 1; break; case \"b:\": echo 2; }", "2"),
        ("switch (2) { case true ? 2 : 3: echo 'a'; }", "a"),
        ("switch (2) { case 0 ?: 2: echo 'a'; }", "a"),
        ("switch (2) { case $x ?? 2: echo 'a'; }", "a"),
        ("switch (2) { case ['k' => 2]['k']: echo 'a'; }", "a"),
        ("switch ('A') { case 'a'|>upper: echo 'a'; }", "a"),
        ("switch (1) { case(1): echo 'a'; break; case'b':echo 'b'; }", "a"),
        ("switch (3) { case 1: // :\n case /* 2: */ 3 : echo 'a'; default : ; }", "a"),
        // the values are read in order, and only as far as needed
        ("switch (1) { case 1: echo 'a'; break; case 1 / 0: echo 'b'; }", "a"),
        // in loops: break and continue both end the switch, as in PHP
        ("foreach ([1, 2, 3] as $x) { switch ($x) { case 2: continue; default: echo $x; break; } echo ';'; }", "1;;3;"),
        ("switch (1) { case 1: echo 'a'; if (1) { continue; } echo 'b'; default: echo 'c'; } echo 'd';", "ad"),
        ("foreach ([1, 2] as $x) { switch (1) { case 1: switch (2) { case 2: continue; } echo $x; } echo ';'; }", "1;2;"),
        // a loop in a switch has its own
        ("switch (1) { case 1: foreach ([1, 2, 3] as $x) { if ($x == 2) { continue; } echo $x; } echo 'a'; }", "13a"),
        ("foreach ([1, 2, 3] as $x) { switch ($x) { case 1: echo 'a'; } if ($x == 2) { continue; } echo $x; }", "a13"),
        ("switch (1) { case 1: foreach ([1, 2, 3] as $x) { if ($x == 2) { break; } echo $x; } echo 'a'; }", "1a"),
        ("switch (1) { case 1: switch (2) { case 2: echo 'a'; break; } echo 'b'; break; case 3: echo 'c'; }", "ab"),
        ("switch (1) { case 1: if (1) { echo 'a'; break; } echo 'b'; }", "a"),
        ("switch (1) { case 1: echo 'a'; return; } echo 'b';", "a"),
    ] {
        assert_eq!(get(code), want, "{code}");
    }
    for (code, want) in [
        (
            "switch (1) { case 1: } continue;",
            "can only be used inside while, for or foreach",
        ),
        (
            "switch (1) { case 1: } break;",
            "can only be used inside while, for or foreach",
        ),
        ("switch (1, 2) { }", "expected exactly one condition"),
        (
            "switch (1) { case 1, 2: }",
            "unexpected ',' in expression (line 1)",
        ),
        ("switch (1) { case 1:\ncase 1 / 0: }\n", ""),
        (
            "switch (2) { case 1:\ncase 1 / 0: }",
            "division by zero (line 1)",
        ),
    ] {
        let r = Interpreter::new().run_source(&format!("{{{{code}}}}{code}{{{{/code}}}}"));
        if want.is_empty() {
            assert_eq!(r.unwrap(), "", "{code}");
        } else {
            let e = r.unwrap_err();
            assert!(e.contains(want), "{code}: expected '{want}' in: {e}");
        }
    }
    // in a tag these are the names of functions, also next to a code block with a switch
    fails(
        "{{switch(1)}}{{code}}switch (1) { }{{/code}}",
        "unknown function 'switch'",
    );
    fails("{{case(1)}}", "unknown function 'case'");
    // the same from compiled JSON
    let text = compile("{{code}}switch (2) { case 1: echo 1; default: echo 2; }{{/code}}")
        .unwrap()
        .to_json(false);
    let out = Interpreter::new().run_value(&json::parse(&text).unwrap());
    assert_eq!(out.unwrap(), "2");
}

#[test]
fn errors_in_a_code_block() {
    fails(
        "{{code}}\n$a = 1;\necho 1 / 0;{{/code}}",
        "division by zero (line 3)",
    );
    fails("{{code}}\nf();{{/code}}", "unknown function 'f' (line 2)");
    fails(
        "{{code}}$a = 1\n$b = 2;{{/code}}",
        "unexpected '$b' in expression; is a ';' missing before it? (line 1)",
    );
    fails(
        "{{code}}echo 'a' 'b';{{/code}}",
        "is a ';' missing before it?",
    );
    // an operator in a wrong place is no missing `;`
    for op in ["echo $a = 5;", "$a = $b => 1;", "++$a;", "$a = 1 , 2;"] {
        let e = Interpreter::new()
            .run_source(&format!("{{{{code}}}}{op}{{{{/code}}}}"))
            .unwrap_err();
        assert!(
            e.starts_with("unexpected '") && !e.contains("missing"),
            "{op}: {e}"
        );
    }
    fails(
        "{{code}}break;{{/code}}",
        "can only be used inside while, for or foreach",
    );
    fails("{{/code}}", "unexpected {{/code}}");
    fails(
        "{{if(1)}}{{code}}echo 1;{{/if}}{{/code}}",
        "unexpected '{{'",
    );
    // outside a code block echo is no statement
    fails("{{echo('a')}}", "unknown function 'echo'");
    // very deep nesting is an error, not a crash
    let deep = format!(
        "{{{{code}}}}{}{}{{{{/code}}}}",
        "if (1) {".repeat(200_000),
        "}".repeat(200_000)
    );
    assert!(Interpreter::new().run_source(&deep).is_err());
}

#[test]
fn a_function_file_is_code() {
    let dir = std::env::temp_dir().join(format!("raxon_code_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Function")).unwrap();
    for (name, text) in [
        ("sum", "// adds\nfunction ($a, $b = 1): int {\n    if ($b == 0) { return $a; }\n    return $a + $b;\n}\n"),
        ("Function/twice", "\u{feff}function($a): integer { return sum($a, $a); }"),
        ("hello", "function($name): string { echo 'Hello ', $name; }"),
        // `{{/code}}` ends nothing here
        ("tag", "function(): string { // {{/code}}\n return '{{/code}}'; }"),
        // errors
        ("old", "\n {{function(): int}}{{return 1}}{{/function}}"),
        ("block", "{{code}}function(): int { return 1; }{{/code}}"),
        ("late", "function(): int { return 1; }\n{{/code}}"),
        ("quote", "function(): string {\n return 'a; }"),
        ("comment", "function(): int { return 1; }\n/* x"),
        ("open", "function(): int { return 1;"),
        ("fault", "function(): int {\n\n return 1 / 0; }"),
        ("nothing", ""),
    ] {
        std::fs::write(dir.join(format!("{name}.rax")), text).unwrap();
    }
    let mut i = Interpreter::new();
    i.function_dirs.push(dir.clone());
    i.base_dir = dir.clone();
    let mut run = |src: &str| i.run_source(src);
    assert_eq!(
        run("{{sum(1)}} {{sum(2, 0)}} {{tag()}} {{code}}echo twice(4), ' ', hello('Ada'); hello('nobody');{{/code}}").unwrap(),
        "2 2 {{/code}} 8 Hello Ada"
    );
    for (src, want) in [
        ("{{old()}}", "old.rax: unexpected '{{': a function file is code, without tags: function($a): string { ... } (line 2, column 2)"),
        ("{{block()}}", "block.rax: unexpected '{{': a function file is code"),
        ("{{late()}}", "late.rax: unexpected '{{': a code block holds statements, not tags (line 2, column 1)"),
        ("{{quote()}}", "quote.rax: unterminated string in a code block (line 2, column 9)"),
        ("{{comment()}}", "comment.rax: unterminated comment: /* has no */ (line 2, column 1)"),
        ("{{open()}}", "open.rax: the { of 'function' has no }"),
        ("{{fault()}}", "division by zero (line 3) (in fault())"),
        ("{{nothing()}}", "nothing.rax: no function: write function($a): string { ... }"),
        // not a template, so it can't be run as one
        ("{{require('Function/twice.rax')}}", "function() can only be used in its own function file"),
    ] {
        let e = run(src).unwrap_err();
        assert!(e.contains(want), "{src}: expected '{want}' in: {e}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_new_sample_templates_run() {
    let run = |file: &str| {
        let path = format!("{}/tests/Rax/{file}", env!("CARGO_MANIFEST_DIR"));
        external()
            .run_file(path)
            .unwrap_or_else(|e| panic!("{file}: {e}"))
            .replace('\r', "")
    };
    assert_eq!(
        run("Switch.rax").trim_end(),
        "3;\nMonday: workday, go to work\nfriday: almost weekend, finish early\nSUNDAY: weekend, sleep in\n3: workday, go to work\n6: weekend, sleep in\nsomeday: unknown day, check the calendar"
    );
    assert_eq!(run("Array.rax").trim(), "{\n    \"0\": 2,\n    \"2\": 3\n}");
    assert_eq!(run("Modifier.rax").trim(), "test123");
    assert!(run("Config.rax").contains("\"template\": \"\""));
}

#[test]
fn a_cast_gives_an_argument_its_type() {
    // square(int|float $n)
    let run = |src: &str| {
        let mut i = Interpreter::new();
        i.function_dirs
            .push(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/Rax/Function").into());
        i.run_source(src)
    };
    for (src, want) in [
        ("{{square((int) '5')}}", "25"),
        ("{{type(square((int) '5'))}}", "int"),
        ("{{square((int) '-5')}}", "25"),
        ("{{square((float) '1.5')}}", "2.25"),
        ("{{$a = '5'}}{{square((int) $a)}} {{type($a)}}", "25 string"),
        // the cast is for '5' only
        ("{{square((int) '5' + 1)}}", "36"),
        ("{{((int) '5')|>square}}", "25"),
        ("{{code}}echo square((int) '5');{{/code}}", "25"),
    ] {
        assert_eq!(
            run(src).unwrap_or_else(|e| panic!("{src}: {e}")),
            want,
            "{src}"
        );
    }
    let no_text = "square() expects int|float for $n, not string (line 1)";
    for (src, want) in [
        ("{{square('5')}}", no_text),
        // a modifier takes the one value before it, so this is `(int) square('5')`
        ("{{(int) '5'|>square}}", no_text),
        ("{{square((int) 'abc')}}", "'abc' is not numeric"),
    ] {
        let e = run(src).unwrap_err();
        assert!(e.contains(want), "{src}: expected '{want}' in: {e}");
    }
}

#[test]
fn break_and_continue_with_a_number() {
    all(&[
        // in tags
        ("{{foreach([1, 2, 3] as $a)}}{{foreach([1, 2, 3] as $b)}}{{if($b == 2)}}{{continue 2}}{{/if}}{{$a}}{{$b}} {{/foreach}}x{{/foreach}}", "11 21 31 "),
        ("{{foreach([1, 2, 3] as $a)}}{{foreach([1, 2, 3] as $b)}}{{if($b == 2)}}{{break 2}}{{/if}}{{$a}}{{$b}} {{/foreach}}x{{/foreach}}y", "11 y"),
        ("{{foreach([1, 2] as $a)}}{{$a}}{{break 1}}{{/foreach}}", "1"),
        ("{{foreach([1, 2] as $a)}}{{$a}}{{break(1)}}{{/foreach}}{{while(1)}}{{break (1)}}{{/while}}", "1"),
        // the step of a `for` and the condition of a `while` still run
        ("{{for($i = 0; $i < 3; $i++)}}{{while(true)}}{{$i}}{{continue 2}}{{/while}}x{{/for}}{{$i}}", "0123"),
        ("{{$i = 0}}{{while($i < 3)}}{{$i++}}{{for(;;)}}{{$i}}{{continue 2}}{{/for}}x{{/while}}", "123"),
        // a switch counts as a level
        ("{{code}}foreach ([1, 2, 3] as $x) { switch ($x) { case 2: continue 2; default: echo $x; } echo ';'; }{{/code}}", "1;3;"),
        ("{{code}}foreach ([1, 2, 3] as $x) { switch ($x) { case 2: break 2; default: echo $x; } echo ';'; }{{/code}}", "1;"),
        ("{{code}}foreach ([1, 2] as $x) { foreach ([1, 2] as $y) { switch (1) { case 1: echo $x; continue 3; } } echo 'n'; }{{/code}}", "12"),
        ("{{code}}switch (1) { case 1: foreach ([1, 2] as $x) { echo $x; break 2; } echo 'n'; } echo 'z';{{/code}}", "1z"),
        // the loop is made of tags, the statement is in a code block
        ("{{foreach([1, 2, 3] as $a)}}{{code}}switch ($a) { case 2: continue 2; }{{/code}}{{$a}}{{/foreach}}", "13"),
    ]);
    let number = "takes a whole number from 1, as in ";
    for (src, want) in [
        (
            "{{foreach([1] as $a)}}{{break 2}}{{/foreach}}",
            "cannot break 2 levels: there are 1 around it (line 1)",
        ),
        (
            "{{code}}\nwhile (1) { switch (1) { case 1:\ncontinue 3; } }{{/code}}",
            "cannot continue 3 levels: there are 2 around it (line 3)",
        ),
        (
            "{{while(1)}}{{break 9223372036854775807}}{{/while}}",
            "cannot break 9223372036854775807 levels",
        ),
        (
            "{{break 2}}",
            "{{break}} can only be used inside while, for or foreach (line 1)",
        ),
        ("{{while(1)}}{{break 0}}{{/while}}", number),
        ("{{while(1)}}{{break -1}}{{/while}}", number),
        ("{{while(1)}}{{continue 1.5}}{{/while}}", number),
        ("{{while(1)}}{{continue 1 + 1}}{{/while}}", number),
        (
            "{{while(1)}}{{break '1'}}{{/while}}",
            "unexpected ''1'' after break",
        ),
        // a `;` is missing
        (
            "{{code}}while (1) { break\n$a = 1; }{{/code}}",
            "unexpected '$a' after break; is a ';' missing before it?",
        ),
        (
            "{{code}}while (1) { break\nf(1); }{{/code}}",
            "unexpected 'f' after break; is a ';' missing before it?",
        ),
        (
            "{{code}}switch (1) { case 1: break\ncase 2: echo 1; }{{/code}}",
            "unexpected 'case' after break; is a ';' missing before it?",
        ),
    ] {
        fails(src, want);
    }
}

#[test]
fn continue_in_a_switch_gives_a_warning() {
    let mut i = Interpreter::new();
    let mut warnings = |src: &str| {
        i.run_source(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        i.warnings.clone()
    };
    // the texts are those of PHP
    let one = "\"continue\" targeting switch is equivalent to \"break\"";
    let two = "\"continue 2\" targeting switch is equivalent to \"break 2\"";
    let hint = |n: u8| format!(". Did you mean to use \"continue {n}\"?");
    for (code, want) in [
        (
            "switch (1) { case 1: continue; }",
            vec![format!("{one} (line 1)")],
        ),
        // also when it is not reached, and once for each place, not for each round
        (
            "foreach ([1, 2] as $x) {\nswitch ($x) { case 1: continue;\ncase 3: continue 1; }}",
            vec![
                format!("{one}{} (line 2)", hint(2)),
                format!("{one}{} (line 3)", hint(2)),
            ],
        ),
        (
            "foreach ([1] as $x) { switch (1) { case 1: foreach ([1] as $y) { continue 2; } } }",
            vec![format!("{two}{} (line 1)", hint(3))],
        ),
        (
            "switch (1) { case 1: foreach ([1] as $y) { continue 2; } }",
            vec![format!("{two} (line 1)")],
        ),
        // for a loop, or `break`: no warning
        (
            "foreach ([1] as $x) { switch (1) { case 1: continue 2; case 2: break; } continue; }",
            vec![],
        ),
        (
            "switch (1) { case 1: foreach ([1] as $x) { continue; } }",
            vec![],
        ),
    ] {
        assert_eq!(
            warnings(&format!("{{{{code}}}}{code}{{{{/code}}}}")),
            want,
            "{code}"
        );
    }

    // from a function file and a file of `require`, once, and the program writes them to stderr
    let dir = std::env::temp_dir().join(format!("raxon_warn_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Function")).unwrap();
    let path = |name: &str| dir.join(name).to_string_lossy().to_string();
    let code = "{{code}}\nswitch (1) { case 1: continue; }{{/code}}";
    for (name, text) in [
        (
            "Function/f.rax",
            "function(): int { switch (1) { case 1: continue; } return 5; }",
        ),
        ("part.rax", code),
        (
            "main.rax",
            "{{foreach([1, 2] as $x)}}{{f()}}{{require('part.rax')}}{{/foreach}}",
        ),
        ("error.rax", "{{require('part.rax')}}{{1 / 0}}"),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let run = |name: &str| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_compile"))
            .arg(path(name))
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    };
    let part = format!("warning: {}: {one} (line 2)\n", path("part.rax"));
    let function = format!("warning: {}: {one} (line 1)\n", path("Function/f.rax"));
    assert_eq!(
        run("main.rax"),
        (Some(0), "55".into(), format!("{function}{part}"))
    );
    assert_eq!(
        run("error.rax"),
        (
            Some(1),
            "".into(),
            format!("{part}error: division by zero (line 1)\n")
        )
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn break_and_continue_with_a_variable() {
    // $break = 5 ends five loops: only the outer one goes on, as it is the sixth
    let five = |statement: &str| {
        format!(
            "{{{{code}}}}$break = 5;
            foreach ([1, 2] as $a) {{
                foreach ([1, 2] as $b) {{
                    for ($c = 1; $c < 3; $c++) {{
                        while (true) {{
                            foreach ([1, 2] as $d) {{
                                foreach ([1, 2] as $e) {{
                                    echo $a, $b, $c, $d, $e, ' ';
                                    {statement}
                                }}
                                echo 'd';
                            }}
                            echo 'w';
                        }}
                        echo 'c';
                    }}
                    echo 'b';
                }}
                echo 'a ';
            }}
            echo 'end';{{{{/code}}}}"
        )
    };
    for statement in [
        "break $break;",
        "break 5;",
        "break ($break);",
        "break($break);",
    ] {
        assert_eq!(run(&five(statement)), "11111 a 21111 a end", "{statement}");
    }
    // `continue` goes on with the next round of the fifth: $b
    for statement in ["continue $break;", "continue 5;"] {
        assert_eq!(
            run(&five(statement)),
            "11111 12111 a 21111 22111 a end",
            "{statement}"
        );
    }
    all(&[
        // in tags, and with an item
        ("{{$break = 2}}{{foreach([1, 2] as $a)}}{{foreach([1, 2] as $b)}}{{$a}}{{$b}}{{break $break}}{{/foreach}}x{{/foreach}}y", "11y"),
        ("{{$n = ['up' => 2]}}{{foreach([1, 2] as $a)}}{{foreach([1, 2] as $b)}}{{$a}}{{$b}} {{continue $n['up']}}{{/foreach}}x{{/foreach}}", "11 21 "),
        ("{{$n.up = 2}}{{while(1)}}{{while(1)}}{{break $n.up}}{{/while}}x{{/while}}y", "y"),
        // read when it runs, so it can be another number each time
        ("{{code}}foreach ([1, 2, 3] as $n) { foreach ([1, 2] as $x) { echo $n, $x, ' '; if ($n < 3) { break $n; } } echo 'n '; }{{/code}}", "11 n 21 "),
        ("{{code}}$n = 2; foreach ([1, 2, 3] as $x) { switch ($x) { case 2: continue $n; default: echo $x; } echo ';'; }{{/code}}", "1;3;"),
        // not reached, so not looked at
        ("{{while(1)}}{{if(0)}}{{break $nothing}}{{/if}}x{{break}}{{/while}}", "x"),
    ]);
    for (src, want) in [
        (
            "{{$break = 5}}\n{{while(1)}}{{while(1)}}\n{{break $break}}{{/while}}{{/while}}",
            "cannot break 5 levels: there are 2 around it (line 3)",
        ),
        (
            "{{$n = 0}}{{while(1)}}{{break $n}}{{/while}}",
            "break takes a whole number from 1, not 0 (line 1)",
        ),
        (
            "{{$n = -1}}{{while(1)}}{{continue $n}}{{/while}}",
            "continue takes a whole number from 1, not -1",
        ),
        (
            "{{$n = '1'}}{{while(1)}}{{break $n}}{{/while}}",
            "break takes a whole number from 1, not string",
        ),
        (
            "{{while(1)}}{{break $n}}{{/while}}",
            "break takes a whole number from 1, not null",
        ),
        (
            "{{$n = 1}}{{break $n}}",
            "{{break}} can only be used inside while, for or foreach",
        ),
        (
            "{{$n = 1}}{{while(1)}}{{break $n + 1}}{{/while}}",
            "unexpected '$n' after break",
        ),
    ] {
        fails(src, want);
    }
}

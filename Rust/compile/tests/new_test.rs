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
        "{{function($s, $t, $u = '')}}{{return $s . $t . $u}}{{/function}}",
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
            format!("{{{{function($a)}}}}\n{tag}\n{{{{/function}}}}"),
        )
        .unwrap();
        let mut i = Interpreter::new();
        i.function_dirs.push(d.clone());
        i.run_source("{{f('a')}}")
    };
    for (tag, want) in [
        ("{{return ($a)}}", "a"),
        ("{{return($a)}}", "a"),
        ("{{return ($a) . 'b'}}", "ab"),
        ("{{return ($a . 'x') . ($a . 'y')}}", "axay"),
        ("{{return (true ? '[' : '{') . $a}}", "[a"),
        ("{{return (1 + 2) * 3}}", "9"),
        ("{{return ([4, 5])[1]}}", "5"),
        ("{{return ($a)|>upper}}", "A"),
        ("{{return}}", ""),
    ] {
        assert_eq!(
            get(tag).unwrap_or_else(|e| panic!("{tag}: {e}")),
            want,
            "{tag}"
        );
    }
    for tag in ["{{return ()}}", "{{return (1, 2)}}"] {
        assert!(get(tag).is_err(), "{tag}");
    }
    std::fs::remove_dir_all(&d).unwrap();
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

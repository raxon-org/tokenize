//! `array.binarysearch.record` / `array.binarysearch.list`: every operator checked against a plain linear scan.
use raxon_compile::search::{matches, Op};
use raxon_compile::{Interpreter, Value};

fn run(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap()
}
fn err(src: &str) -> String {
    Interpreter::new().run_source(src).unwrap_err()
}
fn ints(v: &[i64]) -> Vec<Value> {
    v.iter().map(|&i| Value::Int(i)).collect()
}

#[test]
fn every_operator_matches_a_linear_scan() {
    // sorted lists with runs of duplicates, gaps, one item, none; targets below, inside, between and above
    let mut lists: Vec<Vec<i64>> = vec![
        vec![],
        vec![5],
        vec![1, 1, 1],
        vec![1, 2, 2, 2, 3, 5, 5, 8],
        (0..50).map(|i| i / 3 * 2).collect(),
    ];
    let mut seed = 7u64; // a small deterministic generator for more lists
    for len in [10, 33, 100] {
        let mut l: Vec<i64> = (0..len)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                (seed >> 33) as i64 % 20
            })
            .collect();
        l.sort();
        lists.push(l);
    }
    for l in &lists {
        let list = ints(l);
        for t in -1..=21 {
            let target = Value::Int(t);
            let cases: Vec<(&str, Box<dyn Fn(i64) -> bool>)> = vec![
                ("===", Box::new(move |x| x == t)),
                ("==", Box::new(move |x| x == t)),
                ("!==", Box::new(move |x| x != t)),
                ("!=", Box::new(move |x| x != t)),
                (">", Box::new(move |x| x > t)),
                (">=", Box::new(move |x| x >= t)),
                ("<", Box::new(move |x| x < t)),
                ("<=", Box::new(move |x| x <= t)),
            ];
            for (op, keep) in cases {
                let want: Vec<usize> = (0..l.len()).filter(|&i| keep(l[i])).collect();
                let got: Vec<usize> = matches(&list, &Op::new(op, &target).unwrap()).collect();
                assert_eq!(got, want, "{op} {t} in {l:?}");
            }
            for e in t..=t + 6 {
                let between = Value::array(vec![Value::Int(t), Value::Int(e)]);
                let want: Vec<usize> = (0..l.len()).filter(|&i| l[i] > t && l[i] < e).collect();
                assert_eq!(
                    matches(&list, &Op::new("> <", &between).unwrap()).collect::<Vec<_>>(),
                    want,
                    "> < {t}..{e} in {l:?}"
                );
                let want: Vec<usize> = (0..l.len()).filter(|&i| l[i] >= t && l[i] <= e).collect();
                let text = Value::from(format!("{t}..{e}"));
                assert_eq!(
                    matches(&list, &Op::new(">=<", &text).unwrap()).collect::<Vec<_>>(),
                    want,
                    ">=< {t}..{e} in {l:?}"
                );
            }
        }
    }
}

#[test]
fn prefix_search_matches_a_linear_scan() {
    let mut words = vec![
        "", "a", "ab", "abc", "abd", "b", "ba", "bab", "bb", "c", "ca", "caa",
    ];
    words.sort();
    let list: Vec<Value> = words.iter().map(|w| Value::from(*w)).collect();
    for p in ["", "a", "ab", "abc", "abz", "b", "ba", "c", "ca", "d", "0"] {
        let want: Vec<usize> = (0..words.len())
            .filter(|&i| words[i].starts_with(p))
            .collect();
        assert_eq!(
            matches(&list, &Op::new("strictly-start", &Value::from(p)).unwrap())
                .collect::<Vec<_>>(),
            want,
            "{p}"
        );
        let upper = Value::from(p.to_uppercase());
        assert_eq!(
            matches(&list, &Op::new("start", &upper).unwrap()).collect::<Vec<_>>(),
            want,
            "start {p}"
        );
    }
}

#[test]
fn record_and_list_from_rax() {
    let l = "{{$l = [1, 2, 2, 2, 3, 5, 5, 8]}}";
    // record: the first match, or false (index 0 is a match: compare with `=== false`)
    assert_eq!(run(&format!("{l}{{{{array.binarysearch.record($l, 2)}}}}|{{{{array.binarysearch.record($l, 1)}}}}|{{{{array.binarysearch.record($l, 4)}}}}")), "1|0|false");
    assert_eq!(run(&format!("{l}{{{{array.binarysearch.record($l, 2, 0, '>')}}}}|{{{{array.binarysearch.record($l, 9, null, '<')}}}}")), "4|0");
    // count limits the search to the first items (0 or null: all)
    assert_eq!(run(&format!("{l}{{{{array.binarysearch.record($l, 5, 5)}}}}|{{{{array.binarysearch.record($l, 5, 6)}}}}|{{{{array.binarysearch.record($l, 5, 100)}}}}")), "false|5|5");
    // list: all matches, ascending
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, 2))}}}}|{{{{json(array.binarysearch.list($l, 2, '>='))}}}}|{{{{json(array.binarysearch.list($l, 4))}}}}")), "[1,2,3]|[1,2,3,4,5,6,7]|[]");
    // limit and offset
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, 2, '>=', 0, 3))}}}}|{{{{json(array.binarysearch.list($l, 2, '>=', 0, 3, 2))}}}}|{{{{json(array.binarysearch.list($l, 2, '>=', 0, 0, 5))}}}}")), "[1,2,3]|[3,4,5]|[6,7]");
    // === needs the same type, == does not
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, 2.0))}}}}|{{{{json(array.binarysearch.list($l, 2.0, '=='))}}}}|{{{{json(array.binarysearch.list($l, '2', '=='))}}}}")), "[]|[1,2,3]|[1,2,3]");
    // between: [begin, end] or 'begin..end'
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, [2, 5], '> <'))}}}}|{{{{json(array.binarysearch.list($l, '2..5', '>=<'))}}}}|{{{{json(array.binarysearch.list($l, [5, 2], '>=<'))}}}}")), "[4]|[1,2,3,4,5,6]|[]");
    // text
    let w = "{{$w = ['Apple', 'apricot', 'Banana', 'blue', 'cherry']}}";
    assert_eq!(run(&format!("{w}{{{{json(array.binarysearch.list($w, 'AP', 'start'))}}}}|{{{{json(array.binarysearch.list($w, 'b', 'start'))}}}}|{{{{array.binarysearch.record($w, 'cherry')}}}}")), "[0,1]|[2,3]|4");
    assert_eq!(run("{{json(array.binarysearch.list(['Apple', 'Apricot', 'Banana'], 'Ap', 'strictly-start'))}}|{{json(array.binarysearch.list([], 1))}}"), "[0,1]|[]");
}

#[test]
fn search_errors() {
    let l = "{{$l = [1, 2, 3]}}";
    let has = |e: String, want: &str| assert!(e.contains(want), "expected '{want}' in: {e}");
    has(err("{{array.binarysearch.list([1])}}"), "array.binarysearch.list() expects 2 to 6 arguments (list, target, operator, count, limit, offset), got 1");
    has(err("{{array.binarysearch.record([1], 1, 0, '==', 9)}}"), "array.binarysearch.record() expects 2 to 4 arguments (list, target, count, operator), got 5");
    has(
        err("{{array.binarysearch.record(5, 1)}}"),
        "array.binarysearch.record() expects a sorted list (array) as its first argument",
    );
    has(
        err("{{array.binarysearch.list(['a' => 1], 1)}}"),
        "array.binarysearch.list() expects a sorted list (array)",
    );
    has(err(&format!("{l}{{{{array.binarysearch.list($l, 1, 'like')}}}}")), "unknown operator 'like' (use '===' '==' '!==' '!=' '>' '>=' '<' '<=' '> <' '>=<', their Filter names ('strictly-equal', ");
    // the Filter operators a binary search cannot answer
    for op in [
        "in",
        "not-in",
        "before",
        "after",
        "strictly-before",
        "strictly-after",
        "partial",
        "not-partial",
        "not-start",
        "strictly-not-start",
        "end",
        "not-end",
        "strictly-end",
        "strictly-not-end",
        "in.array",
    ] {
        has(err(&format!("{l}{{{{array.binarysearch.list($l, 1, '{op}')}}}}")), &format!("operator '{op}' cannot be used in a binary search: its matches are not neighbours in a sorted list"));
    }
    has(
        err(&format!("{l}{{{{array.binarysearch.list($l, 1, 5)}}}}")),
        "array.binarysearch.list() operator must be text",
    );
    has(
        err(&format!("{l}{{{{array.binarysearch.list($l, 2, '> <')}}}}")),
        "a between search needs [begin, end] or 'begin..end' as the target",
    );
    has(
        err(&format!(
            "{l}{{{{array.binarysearch.list($l, '2-5', '>=<')}}}}"
        )),
        "a between search needs",
    );
    has(
        err(&format!("{l}{{{{array.binarysearch.record($l, 1, -1)}}}}")),
        "array.binarysearch.record() count must be a whole number from 0",
    );
    has(
        err(&format!(
            "{l}{{{{array.binarysearch.list($l, 1, '>', 0, -1)}}}}"
        )),
        "array.binarysearch.list() limit must be a whole number from 0",
    );
    has(
        err(&format!(
            "{l}{{{{array.binarysearch.list($l, 1, '>', 0, 0, 'x')}}}}"
        )),
        "array.binarysearch.list() offset must be a whole number from 0",
    );
}

#[test]
fn a_million_items() {
    // 1000 searches in a million sorted numbers: each is about 20 comparisons
    let list: Vec<Value> = (0..1_000_000).map(|i| Value::Int(i * 2)).collect();
    for k in 0..1000i64 {
        let t = Value::Int(k * 1999);
        let got: Vec<usize> = matches(&list, &Op::new("===", &t).unwrap()).collect();
        let want: Vec<usize> = if k * 1999 % 2 == 0 {
            vec![(k * 1999 / 2) as usize]
        } else {
            vec![]
        };
        assert_eq!(got, want);
    }
    assert_eq!(
        matches(&list, &Op::new(">", &Value::Int(1_999_990)).unwrap()).count(),
        4
    );
}

#[test]
fn filter_operator_names_are_the_same_as_the_symbols() {
    // the names from Php/Filter.php (Filter::OPERATOR_*), as the PHP traits accepted them
    let names = [
        ("===", "strictly-equal"),
        ("===", "strictly-exact"),
        ("==", "equal"),
        ("==", "exact"),
        ("!==", "not-strictly-equal"),
        ("!==", "not-strictly-exact"),
        ("!=", "not-equal"),
        ("!=", "not-exact"),
        (">", "greater-than"),
        (">", "gt"),
        (">=", "greater-than-equal"),
        (">=", "gte"),
        ("<", "lower-than"),
        ("<", "lt"),
        ("<=", "lower-than-equal"),
        ("<=", "lte"),
    ];
    let lists = [
        vec![],
        vec![1, 2, 2, 2, 3, 5, 5, 8],
        (0..40).map(|i| i / 4).collect::<Vec<i64>>(),
    ];
    for l in &lists {
        let list = ints(l);
        for t in -1..=10 {
            let t = Value::Int(t);
            for (symbol, name) in names {
                let a: Vec<usize> = matches(&list, &Op::new(symbol, &t).unwrap()).collect();
                let b: Vec<usize> = matches(&list, &Op::new(name, &t).unwrap()).collect();
                assert_eq!(a, b, "{name} is {symbol}");
            }
        }
        for range in ["2..5", "0..9", "5..2"] {
            let r = Value::from(range);
            for (symbol, name) in [("> <", "between"), (">=<", "between-equals")] {
                let a: Vec<usize> = matches(&list, &Op::new(symbol, &r).unwrap()).collect();
                assert_eq!(
                    a,
                    matches(&list, &Op::new(name, &r).unwrap()).collect::<Vec<_>>(),
                    "{name} is {symbol}"
                );
            }
        }
    }
    // from .rax, with the default operator of the PHP (Filter::OPERATOR_STRICTLY_EQUAL)
    assert_eq!(run("{{$l = [1, 2, 2, 3]}}{{json(array.binarysearch.list($l, 2, 'strictly-equal'))}}|{{array.binarysearch.record($l, 2, 0, 'gt')}}|{{json(array.binarysearch.list($l, '1..3', 'between'))}}"), "[1,2]|3|[1,2]");
}

#[test]
fn targets_that_cannot_be_compared() {
    let nan = "{{$nan = 0 * (1e308 * 10)}}";
    // `<` cannot compare NaN: nothing is above, below or between it, and nothing equals it
    let l = "{{$l = [1, 2, 3]}}";
    for op in [">", ">=", "<", "<=", "==", "==="] {
        assert_eq!(
            run(&format!(
                "{nan}{l}{{{{json(array.binarysearch.list($l, $nan, '{op}'))}}}}"
            )),
            "[]",
            "NaN {op}"
        );
        assert_eq!(
            run(&format!(
                "{nan}{l}{{{{json(array.binarysearch.list($l, [$nan], '{op}'))}}}}"
            )),
            if op.starts_with('<') { "[0,1,2]" } else { "[]" },
            "[NaN] {op}"
        );
    }
    assert_eq!(
        run(&format!(
            "{nan}{l}{{{{json(array.binarysearch.list($l, $nan, '!='))}}}}"
        )),
        "[0,1,2]"
    );
    assert_eq!(
        run(&format!(
            "{nan}{l}{{{{json(array.binarysearch.list($l, [0, $nan], '>=<'))}}}}"
        )),
        "[]"
    );
    assert_eq!(
        run(&format!(
            "{nan}{l}{{{{json(array.binarysearch.list($l, [$nan, 9], '> <'))}}}}"
        )),
        "[]"
    );
    // a list holding NaN in an array: the target cannot be ordered, so every item is tested
    assert_eq!(
        run(&format!(
            "{nan}{{{{json(array.binarysearch.list([[1], [$nan], [2]], [$nan], '=='))}}}}"
        )),
        "[]"
    );
}

#[test]
fn arrays_in_the_order_of_php() {
    // PHP 8 orders arrays by size, then item by item, and every number below every array: the search finds what a
    // foreach with the same operator finds
    let reference = |list: &str, target: &str, op: &str| {
        run(&format!("{{{{$r = []}}}}{{{{foreach({list} as $i => $x)}}}}{{{{if($x {op} {target})}}}}{{{{$r[] = $i}}}}{{{{/if}}}}{{{{/foreach}}}}{{{{json($r)}}}}"))
    };
    let cases = [
        ("[1, 2, 3]", "[2]"),
        ("[[1], [2], [2], [1, 0], [1, 5], [2, 0]]", "[2]"),
        ("[[1], [2], [2], [1, 0], [1, 5], [2, 0]]", "[1, 5]"),
        ("[[1], [2], [2], [1, 0], [1, 5], [2, 0]]", "[0, 0, 0]"),
        ("[1, 2, [0], [5], [1, 1]]", "[0]"),
        ("[1, 2, [0], [5], [1, 1]]", "2"),
        ("[['a' => 1], ['a' => 2], ['a' => 3]]", "['a' => 2]"),
    ];
    for (list, target) in cases {
        for op in [">", ">=", "<", "<=", "==", "===", "!="] {
            let got = run(&format!(
                "{{{{json(array.binarysearch.list({list}, {target}, '{op}'))}}}}"
            ));
            assert_eq!(got, reference(list, target, op), "{list} {op} {target}");
        }
    }
    assert_eq!(run("{{json(array.binarysearch.list([[1], [2], [2], [1, 0]], [2], '=='))}}|{{array.binarysearch.record([[1], [2]], [2])}}|{{json(array.binarysearch.list([[1], [2], [3, 0]], [[1], [3, 0]], '>=<'))}}"), "[1,2]|1|[0,1,2]");
}

#[test]
fn start_compares_the_lower_case_text() {
    // `İ` is two characters in lower case (`i` and a combining dot): the prefix is cut from the lower case text, which
    // the list is sorted by, so `iy` (sorted before `i̇x`) is found and `İx` is not a match for `iy`
    assert_eq!(run("{{json(array.binarysearch.list(['iy', 'İx'], 'i', 'start'))}}|{{json(array.binarysearch.list(['iy', 'İx'], 'i̇', 'start'))}}|{{json(array.binarysearch.list(['a', 'iy', 'İx', 'z'], 'iy', 'start'))}}"), "[0,1]|[1]|[1]");
}

#[test]
fn text_in_a_list_of_numbers() {
    // PHP 8: a number and text that is not a number compare as text (`1 < 'x'`, as `'1' < 'x'`); the search finds what
    // a foreach with the same operator finds
    let reference = |list: &str, target: &str, op: &str| {
        run(&format!("{{{{$r = []}}}}{{{{foreach({list} as $i => $x)}}}}{{{{if($x {op} {target})}}}}{{{{$r[] = $i}}}}{{{{/if}}}}{{{{/foreach}}}}{{{{json($r)}}}}"))
    };
    for (list, target) in [
        ("[1, 2, 3]", "'x'"),
        ("[1, 2, 3, 'a', 'b']", "2"),
        ("[1, 2, 3, 'a', 'b']", "'a'"),
        ("[1, 2, 10, 'a']", "'10'"),
        ("['', -1, 0, 'a']", "''"),
        ("['', -1, 0, 'a']", "0"),
    ] {
        for op in [">", ">=", "<", "<=", "==", "==="] {
            let got = run(&format!(
                "{{{{json(array.binarysearch.list({list}, {target}, '{op}'))}}}}"
            ));
            assert_eq!(got, reference(list, target, op), "{list} {op} {target}");
        }
    }
    assert_eq!(run("{{json(array.binarysearch.list([1, 2, 3], 'x', '<'))}}|{{json(array.binarysearch.list([1, 2, 3], 'x', '>'))}}|{{json(array.binarysearch.list([1, 2, 3, 'a', 'b'], '1..9', '>=<'))}}"), "[0,1,2]|[]|[0,1,2]");
}

#[test]
fn numeric_strings_sort_as_numbers() {
    // PHP 8: two numeric strings compare as numbers, so ['1', '2', '9', '10', '100'] is sorted
    let l = "{{$l = ['1', '2', '9', '10', '10.0', '1e1', '100']}}";
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, '10', '=='))}}}}|{{{{json(array.binarysearch.list($l, '10', '==='))}}}}|{{{{json(array.binarysearch.list($l, 10, '=='))}}}}|{{{{json(array.binarysearch.list($l, '9', '>'))}}}}|{{{{json(array.binarysearch.list($l, '2..10', '>=<'))}}}}")), "[3,4,5]|[3]|[3,4,5]|[3,4,5,6]|[1,2,3,4,5]");
}

#[test]
fn count_limit_and_offset_as_php_int() {
    // PHP's `?int` takes a whole float and numeric text too: `2.0`, `'2'`, `' 2 '`, `'2.0'`, `'2e0'` are 2
    let l = "{{$l = [1, 2, 2, 2, 2, 3]}}";
    for two in ["2", "2.0", "'2'", "' 2 '", "'2.0'", "'2e0'"] {
        assert_eq!(
            run(&format!(
                "{l}{{{{json(array.binarysearch.list($l, 2, '===', 0, {two}, {two}))}}}}"
            )),
            "[3,4]",
            "limit and offset {two}"
        );
        assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, 2, '===', {two}))}}}}|{{{{array.binarysearch.record($l, 3, {two})}}}}")), "[1]|false", "count {two}");
    }
    assert_eq!(run(&format!("{l}{{{{json(array.binarysearch.list($l, 2, '===', '0', '0', '0'))}}}}|{{{{json(array.binarysearch.list($l, 2, '===', null, null, null))}}}}")), "[1,2,3,4]|[1,2,3,4]");
    // still not a whole number from 0
    for bad in [
        "-1",
        "-1.0",
        "'-1'",
        "1.5",
        "'1.5'",
        "'x'",
        "''",
        "true",
        "[1]",
        "1e300 * 1e300",
    ] {
        for (call, what) in [
            (format!("list($l, 2, '===', 0, {bad})"), "limit"),
            (format!("list($l, 2, '===', 0, 0, {bad})"), "offset"),
            (format!("list($l, 2, '===', {bad})"), "count"),
            (format!("record($l, 2, {bad})"), "count"),
        ] {
            let e = err(&format!("{l}{{{{array.binarysearch.{call}}}}}"));
            assert!(
                e.contains(&format!("{what} must be a whole number from 0")),
                "{call}: {e}"
            );
        }
    }
}

#[test]
fn loose_equal_to_null_and_booleans() {
    // `==` with null or a boolean is truthiness, not order: every loosely equal item is found, as `==` says
    for (list, target) in [
        ("['', 'a', 'b']", "null"),
        ("['a', 'b']", "true"),
        ("[0, 1, 2]", "true"),
        ("[0, 1, 2]", "false"),
        ("[null, 0, '', 'a', [], [1]]", "null"),
        ("[null, 0, '', 'a', [], [1]]", "false"),
        ("[null, 0, '', 'a', [], [1]]", "true"),
    ] {
        let want = run(&format!("{{{{$l = {list}}}}}{{{{$r = []}}}}{{{{foreach($l as $i => $x)}}}}{{{{if($x == {target})}}}}{{{{$r[] = $i}}}}{{{{/if}}}}{{{{/foreach}}}}{{{{json($r)}}}}"));
        assert_eq!(
            run(&format!(
                "{{{{json(array.binarysearch.list({list}, {target}, '=='))}}}}"
            )),
            want,
            "{list} == {target}"
        );
        assert_ne!(want, "[]", "{list} == {target}");
    }
    assert_eq!(run("{{array.binarysearch.record(['', 'a'], true, 0, '==')}}|{{json(array.binarysearch.list(['a', 'b'], true, '===', 0))}}"), "1|[]");
}

#[test]
fn numbers_in_text_follow_the_language() {
    // count, limit, offset and between parts are numeric strings as `==` and `-` see them: PHP's whitespace around
    // them is fine, a no-break space is not
    assert_eq!(run("{{json(array.binarysearch.list([1, 2, 3], 2, '>=', 0, ' 1\t', '\n1'))}}|{{json(array.binarysearch.list([1, 2, 3], ' 1 .. 2 ', '>=<'))}}"), "[2]|[0,1]");
    let e = err("{{json(array.binarysearch.list([1, 2, 3], 2, '===', 0, '\u{a0}1'))}}");
    assert!(e.contains("limit must be a whole number from 0"), "{e}");
    // `'\u{a0}1'` stays text: below every number, written out (`'1' > '\u{a0}1'` byte by byte is false: 0x31 < 0xC2)
    assert_eq!(run("{{json(array.binarysearch.list([1, 2, 3], '\u{a0}1..2', '>=<'))}}|{{json(['\u{a0}1' == 1])}}"), "[]|[false]");
}

#[test]
fn booleans_and_null_in_the_list() {
    // `<` and `==` agree on booleans and null (both by truthiness), so they are found by any target in a sorted list
    assert_eq!(run("{{json(array.binarysearch.list([false, true], 'x', '=='))}}|{{json(array.binarysearch.list([false, true], 1, '=='))}}|{{json(array.binarysearch.list([null, false, 0, 1, true, 2], 2, '=='))}}|{{json(array.binarysearch.list([null, 1, 2], -1, '>'))}}"),
               "[1]|[1]|[4,5]|[1,2]");
    // a boolean target in a list sorted by value: -1 and 1 are both true, so every item is tested
    assert_eq!(run("{{json(array.binarysearch.list([-1, 0, 1], true, '=='))}}|{{json(array.binarysearch.list([-1, 0, 1], false, '=='))}}"), "[0,2]|[1]");
}

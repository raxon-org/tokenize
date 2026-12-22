use raxon_data::{Data, Value};

fn s(v: &str) -> Value {
    Value::from(v)
}

#[test]
fn set_and_get_nested() {
    let mut d = Data::new();
    d.set("a.b.c", 5);
    assert_eq!(d.get("a.b.c"), Some(&Value::Int(5)));
    assert!(d.has("a.b"));
    assert!(!d.has("a.x"));
    assert_eq!(d.get("nope"), None);
}

#[test]
fn set_returns_stored_value() {
    let mut d = Data::new();
    assert_eq!(d.set("x", "y"), Some(s("y")));
}

#[test]
fn set_overwrites_and_moves_key_to_end() {
    let mut d = Data::new();
    d.set("a", 1);
    d.set("b", 2);
    d.set("a", 3);
    let keys: Vec<String> = d.data().entries().into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, vec!["b", "a"]);
    assert_eq!(d.get("a"), Some(&Value::Int(3)));
}

#[test]
fn append_with_brackets() {
    let mut d = Data::new();
    d.set("list[]", "a");
    d.set("list[]", "b");
    assert_eq!(d.count("list"), 2);
    assert_eq!(d.get("list.0"), Some(&s("a")));
    assert_eq!(d.get("list.1"), Some(&s("b")));
}

#[test]
fn bracket_keys_and_variable_keys() {
    let mut d = Data::new();
    d.set("name", "bob");
    d.set("user[id][$name]", 7);
    assert_eq!(d.get("user.id.bob"), Some(&Value::Int(7)));
    d.set("map[fixed]", true);
    assert_eq!(d.get("map.fixed"), Some(&Value::Bool(true)));
}

#[test]
fn delete_and_extract() {
    let mut d = Data::new();
    d.set("a.b", 1);
    d.set("a.c", 2);
    assert!(d.delete("a.b"));
    assert!(!d.delete("a.b"));
    assert_eq!(d.extract("a.c"), Some(Value::Int(2)));
    assert!(!d.has("a.c"));
    assert_eq!(d.extract("a.c"), None);
}

#[test]
fn has_property_ignores_null() {
    let mut d = Data::new();
    d.set("a", Value::Null);
    assert!(d.has("a"));
    assert!(!d.has_property("a"));
    d.set("b", 1);
    assert!(d.has_property("b"));
}

#[test]
fn index_and_count() {
    let mut d = Data::new();
    assert_eq!(d.index("none"), 0);
    d.set("l.0", "x");
    d.set("l.5", "y");
    assert_eq!(d.index("l"), 6);
    d.set("o.foo", 1);
    d.set("o.bar", 1);
    assert_eq!(d.index("o"), 0); // named keys do not count, as in PHP
    assert_eq!(d.count("o"), 2);
    assert_eq!(d.count("missing"), 0);
}

#[test]
fn select_matches_criteria() {
    let item = |id: i64, kind: &str| {
        let mut x = Data::new();
        x.set("id", id);
        x.set("kind", kind);
        x.data().clone()
    };
    let mut d = Data::new();
    d.set(
        "items",
        Value::array(vec![item(1, "a"), item(2, "b"), item(3, "a")]),
    );
    let found = d.select("items", &[("kind", s("a"))]);
    assert_eq!(found.len(), 2);
    assert!(d.select("items", &[("kind", s("zzz"))]).is_empty());
    assert!(d.select("", &[]).is_empty());
    assert!(d.select("missing", &[("kind", s("a"))]).is_empty());
}

#[test]
fn merge_objects_and_new_from_value() {
    let mut a = Data::new();
    a.set("x", 1);
    let mut b = Data::new();
    b.set("y", 2);
    b.set("x", 9);
    a.merge(b.data().clone());
    assert_eq!(a.get("x"), Some(&Value::Int(9)));
    assert_eq!(a.get("y"), Some(&Value::Int(2)));
    let c = Data::from_value(b.data().clone());
    assert_eq!(c.get("y"), Some(&Value::Int(2)));
}

#[test]
fn copy_clear_reset() {
    let mut d = Data::new();
    d.set("a", 1);
    d.copy();
    d.set("b", 2);
    assert!(!d.is_empty());
    d.reset(false);
    assert!(d.has("a"));
    assert!(!d.has("b"));
    d.reset(true);
    assert!(d.is_empty());
    d.set("z", 1);
    d.clear();
    assert!(d.is_empty());
}

#[test]
fn do_not_nest_key_keeps_dotted_key() {
    let mut d = Data::new();
    assert!(!d.do_not_nest_key(None));
    d.do_not_nest_key(Some(true));
    d.set("a.b", 1);
    let keys: Vec<String> = d.data().entries().into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, vec!["a.b"]);
}

#[test]
fn patch_nested_key_flattens() {
    let mut d = Data::new();
    d.set("a.b.c", 1);
    d.set("a.d", 2);
    d.set("top", 3);
    let mut flat = Data::new();
    flat.do_not_nest_key(Some(true));
    flat.merge(Value::object());
    let mut src = d.clone();
    src.do_not_nest_key(Some(true));
    let patched = src.patch_nested_key();
    let find = |k: &str| {
        patched
            .entries()
            .into_iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(find("a.b.c"), Some(Value::Int(1)));
    assert_eq!(find("a.d"), Some(Value::Int(2)));
    assert_eq!(find("top"), Some(Value::Int(3)));
}

#[test]
fn remove_null_recursive() {
    let mut d = Data::new();
    d.set("a", Value::Null);
    d.set("b.c", Value::Null);
    d.set("b.d", 1);
    d.set("l", Value::array(vec![Value::Null, Value::Int(1)]));
    d.remove_null();
    assert!(!d.has("a"));
    assert!(!d.has("b.c"));
    assert!(d.has("b.d"));
    assert_eq!(d.count("l"), 1);
}

#[test]
fn parameter_lookup() {
    let args = ["app", "test", "test2", "test.csv", "-v", "name=Bob"];
    assert_eq!(Data::parameter(&args, "test", 0), Some(Value::Bool(true)));
    assert_eq!(Data::parameter(&args, "TEST2", 1), Some(s("test.csv")));
    assert_eq!(Data::parameter(&args, "test2", -1), Some(s("test")));
    assert_eq!(Data::parameter(&args, "name", 0), Some(s("Bob")));
    assert_eq!(Data::parameter(&args, "missing", 0), None);
    assert_eq!(Data::parameter(&args, "name", 5), None);
    assert_eq!(
        Data::parameter(&args, "Raxon\\Module\\app", 0),
        Some(Value::Bool(true))
    );
}

#[test]
fn flags_parsing() {
    let f = Data::flags(&[
        "--force",
        "--count=3",
        "--ratio=1.5",
        "--on=true",
        "--off=false",
        "--none=null",
        "--name=x",
        "-v",
        "plain",
        "--a.b=1",
    ]);
    let d = Data::from_value(f);
    assert_eq!(d.get("force"), Some(&Value::Bool(true)));
    assert_eq!(d.get("count"), Some(&Value::Int(3)));
    assert_eq!(d.get("ratio"), Some(&Value::Float(1.5)));
    assert_eq!(d.get("on"), Some(&Value::Bool(true)));
    assert_eq!(d.get("off"), Some(&Value::Bool(false)));
    assert_eq!(d.get("none"), Some(&Value::Null));
    assert_eq!(d.get("name"), Some(&s("x")));
    assert_eq!(d.get("a.b"), Some(&Value::Int(1)));
    assert!(!d.has("v"));
}

#[test]
fn options_parsing() {
    let o = Data::options(&["-v", "-n=5", "--long", "word", "-s=text"]);
    let d = Data::from_value(o);
    assert_eq!(d.get("v"), Some(&Value::Bool(true)));
    assert_eq!(d.get("n"), Some(&Value::Int(5)));
    assert_eq!(d.get("s"), Some(&s("text")));
    assert!(!d.has("long"));
    assert!(!d.has("word"));
}

#[test]
fn json_output() {
    let mut d = Data::new();
    d.set("a", 1);
    d.set("b.c", "x\"y");
    d.set("l", Value::array(vec![Value::Bool(true), Value::Null]));
    assert_eq!(
        d.data().to_json(false),
        r#"{"a":1,"b":{"c":"x\"y"},"l":[true,null]}"#
    );
    let pretty = d.data().to_json(true);
    assert!(pretty.starts_with("{\n    \"a\": 1,"));
}

#[test]
fn write_to_file() {
    let dir = std::env::temp_dir().join(format!("raxon_data_test_{}", std::process::id()));
    let url = dir.join("nested/out.json");
    let mut d = Data::new();
    d.set("a.b", 1);
    let n = d.write(&url, true).unwrap();
    let content = std::fs::read_to_string(&url).unwrap();
    assert_eq!(content, r#"{"a":{"b":1}}"#);
    assert_eq!(n, content.len());
    let n2 = d.write(&url, false).unwrap();
    assert!(n2 > n);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn setting_an_array_element_replaces_it_in_place() {
    // used to remove the element first, which shifted the rest: [1,2,3] with 0 = 9 became [9,3]
    let mut d = Data::new();
    d.set("a", Value::array(vec![1.into(), 2.into(), 3.into()]));
    d.set("a.0", 9);
    assert_eq!(d.get("a").unwrap().to_json(false), "[9,2,3]");
    d.set("a.1", 8);
    d.set("a.3", 7); // the next index appends
    assert_eq!(d.get("a").unwrap().to_json(false), "[9,8,3,7]");
    d.set(
        "m",
        Value::array(vec![Value::array(vec![1.into(), 2.into()])]),
    );
    d.set("m.0.1", 5);
    assert_eq!(d.get("m").unwrap().to_json(false), "[[1,5]]");
    // an object key still moves to the end, like PHP
    d.set("o.x", 1);
    d.set("o.y", 2);
    d.set("o.x", 3);
    assert_eq!(d.get("o").unwrap().to_json(false), r#"{"y":2,"x":3}"#);
}

#[test]
fn an_index_past_the_end_makes_the_array_an_object() {
    // used to fill the gap with nulls: index 3000000000 aborted the program trying to allocate them
    let mut d = Data::new();
    d.set("a", Value::array(vec![1.into(), 2.into()]));
    d.set("a.5", 9);
    assert_eq!(d.get("a").unwrap().to_json(false), r#"{"0":1,"1":2,"5":9}"#);
    d.set("b", Value::array(vec![1.into()]));
    d.set("b.3000000000", 1);
    assert_eq!(d.count("b"), 2);
    assert_eq!(d.get("b.3000000000"), Some(&Value::Int(1)));
}

#[test]
fn long_paths_do_not_use_the_stack() {
    let path = vec!["a"; 100_000].join(".");
    let mut v = Value::Null;
    let segs: Vec<&str> = path.split('.').collect();
    v.set_path(&segs, Value::Int(1));
    assert_eq!(v.get_path(&segs), Some(&Value::Int(1)));
    assert!(v.delete_path(&segs));
    std::mem::forget(v); // dropping a 100000-deep value would recurse; only the path functions are tested here
}

#[test]
fn floats_stay_floats_in_json() {
    let v = Value::array(vec![
        1.0.into(),
        0.1.into(),
        1e300.into(),
        (-0.0).into(),
        f64::NAN.into(),
        2.into(),
    ]);
    assert_eq!(v.to_json(false), "[1.0,0.1,1e300,-0.0,null,2]");
}

#[test]
fn comparing_values_built_from_shared_copies_is_fast() {
    // `[a, a]` 64 times is 2^64 leaves but only 65 distinct arrays; comparing used to visit every leaf (forever)
    let doubled = |leaf: Value| {
        let mut v = Value::array(vec![leaf]);
        for _ in 0..64 {
            v = Value::array(vec![v.clone(), v]);
        }
        v
    };
    let (a, b, c) = (doubled(1.into()), doubled(1.into()), doubled(2.into()));
    assert!(a == b);
    assert!(a != c);
    // a difference after the shared part is still found
    assert!(Value::array(vec![a.clone(), 1.into()]) != Value::array(vec![b.clone(), 2.into()]));
    // objects too
    let mut o = Value::object_from(vec![("k".into(), 1.into())]);
    for _ in 0..64 {
        o = Value::object_from(vec![("x".into(), o.clone()), ("y".into(), o)]);
    }
    let mut p = Value::object_from(vec![("k".into(), 1.into())]);
    for _ in 0..64 {
        p = Value::object_from(vec![("x".into(), p.clone()), ("y".into(), p)]);
    }
    assert!(o == p);
    // a long string in many places is compared once per pair of copies
    let long = Value::from("x".repeat(1 << 20));
    let copy = Value::from("x".repeat(1 << 20));
    assert!(Value::array(vec![long.clone(); 100_000]) == Value::array(vec![copy.clone(); 100_000]));
    assert!(
        Value::array(vec![long; 100_000])
            != Value::array(vec![Value::from("y".repeat(1 << 20)); 100_000])
    );
    // NaN is still never equal, also to itself through a shared copy
    let nan = doubled(f64::NAN.into());
    assert!(nan != nan.clone());
    assert!(doubled(f64::INFINITY.into()) == doubled(f64::INFINITY.into()));
}

#[test]
fn a_named_key_on_an_array_keeps_its_items() {
    // `$a.x = 5` on [1, 2] used to replace the array with {"x": 5}
    let mut d = Data::new();
    d.set("a", Value::array(vec![1.into(), 2.into()]));
    d.set("a.x", 5);
    assert_eq!(d.data().to_json(false), r#"{"a":{"0":1,"1":2,"x":5}}"#);
    d.set("l", Value::array(vec![Value::array(vec![1.into()])]));
    d.set("l.0.k.m", 2);
    assert_eq!(
        d.get("l").unwrap().to_json(false),
        r#"[{"0":1,"k":{"m":2}}]"#
    );
    // an index in range still sets in place, and the next index appends
    d.set("n", Value::array(vec![1.into(), 2.into()]));
    d.set("n.1", 9);
    d.set("n.2", 3);
    assert_eq!(d.get("n").unwrap().to_json(false), "[1,9,3]");
}

#[test]
fn merging_a_large_object_is_fast() {
    // merging searched the whole list for every key: 100000 keys took 36 s
    let big = |from: usize| {
        Value::object_from(
            (from..from + 100_000)
                .map(|i| (format!("k{i}"), Value::Int(i as i64)))
                .collect(),
        )
    };
    let mut d = Data::new();
    d.merge(big(0));
    d.merge(big(50_000)); // half the keys exist (replaced in place), half are new (added at the end)
    assert_eq!(d.count(""), 150_000); // an empty path is the whole data
    let Value::Object(o) = d.data() else { panic!() };
    assert_eq!(o.len(), 150_000);
    assert_eq!(o[0].0, "k0");
    assert_eq!(o[149_999], ("k149999".to_string(), Value::Int(149_999)));
    assert_eq!(d.get("k60000"), Some(&Value::Int(60_000)));
}

#[test]
fn remove_null_and_patch_nested_key_on_deep_and_shared_data() {
    // both were recursive: data nested 200000 levels deep overflowed the stack
    let mut deep = Value::array(vec![1.into(), Value::Null]);
    for _ in 0..200_000 {
        deep = Value::array(vec![deep, Value::Null]);
    }
    let mut d = Data::from_value(Value::object_from(vec![("a".into(), deep)]));
    d.remove_null();
    let mut v = d.get("a").unwrap();
    let mut levels = 0;
    while let Value::Array(a) = v {
        assert_eq!(a.len(), 1);
        v = &a[0];
        levels += 1;
    }
    assert_eq!((levels, v), (200_001, &Value::Int(1)));

    let mut deep = Value::Int(7);
    for _ in 0..200_000 {
        deep = Value::object_from(vec![("k".into(), deep)]);
    }
    let mut src = Data::from_value(Value::object_from(vec![("a".into(), deep)]));
    src.do_not_nest_key(Some(true));
    let flat = src.patch_nested_key();
    let Value::Object(o) = &flat else { panic!() };
    assert_eq!(o.len(), 1);
    assert_eq!(o[0].0, format!("a{}", ".k".repeat(200_000)));
    assert_eq!(o[0].1, Value::Int(7));

    // remove_null cleans a shared array once: [a, a] 64 times is 2^64 items but 65 arrays
    let mut shared = Value::array(vec![1.into(), Value::Null]);
    for _ in 0..64 {
        shared = Value::array(vec![shared.clone(), shared, Value::Null]);
    }
    let mut d = Data::from_value(Value::object_from(vec![("s".into(), shared)]));
    d.remove_null();
    let mut v = d.get("s").unwrap();
    for _ in 0..64 {
        let Value::Array(a) = v else { panic!() };
        assert_eq!(a.len(), 2);
        v = &a[1];
    }
    assert_eq!(v, &Value::array(vec![1.into()]));
}

#[test]
fn append_below_an_element() {
    let mut d = Data::new();
    d.set("two", 2);
    assert_eq!(d.set("a[b][]", 1), Some(Value::Int(1)));
    d.set("a[b][]", 2);
    d.set("a[$two][]", 3);
    d.set("a[$two][]", 4);
    d.set("a.b[]", 5);
    assert_eq!(
        d.data().to_json(false),
        r#"{"two":2,"a":{"b":{"0":1,"1":2,"2":5},"2":{"0":3,"1":4}}}"#
    );
}

#[test]
fn a_key_after_an_append_is_kept() {
    let mut d = Data::new();
    d.set("a[][x]", 1);
    d.set("a[][x]", 2);
    d.set("a[][]", 3);
    d.set("a[].y", 4);
    assert_eq!(
        d.data().to_json(false),
        r#"{"a":{"0":{"x":1},"1":{"x":2},"2":{"0":3},"3":{"y":4}}}"#
    );
    d.set("b[c].d[e]", 5);
    assert_eq!(d.get("b.c.d.e"), Some(&Value::Int(5)));
}

#[test]
fn an_append_never_overwrites() {
    // setting a key again moves it to the end, so the last key is not the highest
    let mut d = Data::new();
    d.set("a[4]", "four");
    d.set("a[5]", "five");
    d.set("a[4]", "FOUR");
    d.set("a[]", "new");
    assert_eq!(d.index("a"), 7);
    assert_eq!(
        d.data().to_json(false),
        r#"{"a":{"5":"five","4":"FOUR","6":"new"}}"#
    );
    // no index is left above the largest int: nothing is stored
    let mut d = Data::new();
    d.set("a[9223372036854775807]", 1);
    assert_eq!(d.set("a[]", 2), None);
    assert_eq!(
        d.data().to_json(false),
        r#"{"a":{"9223372036854775807":1}}"#
    );
    // on an array the items stay an array
    let mut d = Data::from_value(Value::object_from(vec![(
        "l".into(),
        Value::array(vec![1.into(), 2.into()]),
    )]));
    d.set("l[]", 3);
    assert_eq!(d.get("l").unwrap().to_json(false), "[1,2,3]");
}

#[test]
fn an_unset_variable_as_key_is_the_empty_key() {
    let mut d = Data::new();
    d.set("a[x]", 1);
    assert_eq!(d.set("a[$missing]", 2), Some(Value::Int(2)));
    assert_eq!(d.data().to_json(false), r#"{"a":{"x":1,"":2}}"#);
    // the same key again, also through a null or an empty variable: replaced, not added
    d.set("n", Value::Null);
    d.set("e", "");
    d.set("a[$n]", 3);
    d.set("a[$e]", 4);
    assert_eq!(d.get("a").unwrap().to_json(false), r#"{"x":1,"":4}"#);
    // below it, and appending below it
    let mut d = Data::new();
    d.set("a[$missing][y]", 1);
    d.set("b[$missing][]", 1);
    d.set("b[$missing][]", 2);
    assert_eq!(
        d.data().to_json(false),
        r#"{"a":{"":{"y":1}},"b":{"":{"0":1,"1":2}}}"#
    );
    // the items of an array stay
    let mut d = Data::from_value(Value::object_from(vec![(
        "l".into(),
        Value::array(vec![1.into(), 2.into()]),
    )]));
    d.set("l[$missing]", 3);
    assert_eq!(d.get("l").unwrap().to_json(false), r#"{"0":1,"1":2,"":3}"#);
    // a flat key is left as it was written
    let mut d = Data::new();
    d.do_not_nest_key(Some(true));
    d.set("a.b", 1);
    d.set("a[$missing]", 2);
    assert_eq!(d.data().to_json(false), r#"{"a.b":1,"a.":2}"#);
}

#[test]
fn an_append_with_flat_keys_never_overwrites() {
    let mut d = Data::new();
    d.do_not_nest_key(Some(true));
    d.set("a[]", 1);
    d.set("a[]", 2);
    d.set("ab.7", 0); // another name that starts the same
    d.set("a[][x]", 3);
    d.set("a.2.y", 4); // the same item as a.2.x
    d.set("a[]", 5);
    d.set("a[b][]", 6);
    d.set("a[b][]", 7);
    assert_eq!(
        d.data().to_json(false),
        r#"{"a.0":1,"a.1":2,"ab.7":0,"a.2.x":3,"a.2.y":4,"a.3":5,"a.b.0":6,"a.b.1":7}"#
    );
    assert_eq!(d.index("a.b"), 2);
    assert_eq!(d.index("none"), 0);
    // the highest index counts, not the last
    d.set("c.5", 1);
    d.set("c.2", 1);
    d.set("c[]", 1);
    assert!(matches!(d.data(), Value::Object(o) if o.last().unwrap().0 == "c.6"));
    d.set("m[9223372036854775807]", 1);
    assert_eq!(d.set("m[]", 2), None);
    // nested data from before the switch counts too
    let mut d = Data::new();
    d.set("a[]", 1);
    d.do_not_nest_key(Some(true));
    d.set("a[]", 2);
    d.set("a[]", 3);
    assert_eq!(d.data().to_json(false), r#"{"a":{"0":1},"a.1":2,"a.2":3}"#);
}

#[test]
fn a_flag_without_a_name_is_skipped() {
    // an empty name used to replace every flag before it
    let json = |v: Value| v.to_json(false);
    assert_eq!(
        json(Data::flags(&["--a=1", "--", "--b=2", "x"])),
        r#"{"a":1,"b":2}"#
    );
    assert_eq!(json(Data::flags(&["--a=1", "--=2", "--.=3"])), r#"{"a":1}"#);
    assert_eq!(json(Data::options(&["-a=1", "-", "-=2"])), r#"{"a":1}"#);
    assert_eq!(json(Data::flags(&["--"])), "{}");
}

#[test]
fn setting_an_empty_name_stores_nothing() {
    for flat in [false, true] {
        let mut d = Data::new();
        d.do_not_nest_key(Some(flat));
        d.set("a", 1);
        assert_eq!(d.set("", 5), None);
        assert_eq!(d.set(".", 5), None);
        assert_eq!(d.data().to_json(false), r#"{"a":1}"#);
        // an append to the data itself has a name: the index
        assert_eq!(d.set("[]", 6), Some(Value::Int(6)));
        assert_eq!(d.count(""), 2);
    }
    // flat keys need an object to be stored in
    let mut d = Data::from_value(Value::array(vec![1.into()]));
    d.do_not_nest_key(Some(true));
    assert_eq!(d.set("a", 2), None);
    assert_eq!(d.data().to_json(false), "[1]");
}

#[test]
fn only_a_plain_number_is_a_list_index() {
    let list = || {
        Data::from_value(Value::object_from(vec![(
            "l".into(),
            Value::array(vec![1.into(), 2.into(), 3.into()]),
        )]))
    };
    for key in ["01", "+1", "00", "1x"] {
        let name = format!("l.{key}");
        let mut d = list();
        assert_eq!(d.get(&name), None, "{key}");
        assert_eq!(d.get_mut(&name), None, "{key}");
        assert!(!d.delete(&name), "{key}");
        d.set(&name, "X");
        assert_eq!(
            d.data().to_json(false),
            format!(r#"{{"l":{{"0":1,"1":2,"2":3,"{key}":"X"}}}}"#)
        );
    }
    let mut d = list();
    d.set("l.0", 7);
    d.set("l.1", 8);
    d.set("l.3", 9);
    assert_eq!(d.data().to_json(false), r#"{"l":[7,8,3,9]}"#);
}

#[test]
fn flat_keys_can_be_read_and_deleted() {
    let mut d = Data::new();
    d.set("n.x", 0); // nested, from before the option
    d.set("a.b", 0);
    d.do_not_nest_key(Some(true));
    d.set("a.b", 1);
    d.set("list[]", 2);
    assert_eq!(d.get("a.b"), Some(&Value::Int(1)));
    assert_eq!(d.get("list.0"), Some(&Value::Int(2)));
    assert_eq!(d.get("n.x"), Some(&Value::Int(0)));
    assert!(d.has("a.b") && d.has_property("a.b") && !d.has("a.c"));
    *d.get_mut("a.b").unwrap() = 3.into();
    // a deleted key is gone, not replaced by the nested value it was hiding
    assert_eq!(d.extract("a.b"), Some(Value::Int(3)));
    assert!(!d.has("a.b"));
    assert!(!d.delete("a.b"));
    assert!(d.delete("n.x"));
    assert_eq!(d.data().to_json(false), r#"{"n":{},"a":{},"list.0":2}"#);
    // a name without a dot is one place, not a flat and a nested one: one item goes
    let mut d = Data::from_value(Value::array(vec![1.into(), 2.into(), 3.into()]));
    d.do_not_nest_key(Some(true));
    assert!(d.delete("0"));
    assert_eq!(d.data().to_json(false), "[2,3]");
}

#[test]
fn patch_nested_key_keeps_the_names() {
    let inner = Value::object_from(vec![("".into(), 3.into()), ("k[0]".into(), 4.into())]);
    let mut d = Data::from_value(Value::object_from(vec![
        ("x[]".into(), 1.into()),
        ("".into(), 2.into()),
        ("p[$q]".into(), inner),
        ("m.n".into(), 5.into()),
    ]));
    // nested: a dotted key becomes levels, everything else stays
    assert_eq!(
        d.patch_nested_key().to_json(false),
        r#"{"x[]":1,"":2,"p[$q]":{"":3,"k[0]":4},"m":{"n":5}}"#
    );
    d.do_not_nest_key(Some(true));
    assert_eq!(
        d.patch_nested_key().to_json(false),
        r#"{"x[]":1,"":2,"p[$q].":3,"p[$q].k[0]":4,"m.n":5}"#
    );
}

#[test]
fn a_dot_in_a_bracket_key_separates_keys() {
    // documented in Docs/data.md: not as in PHP, where `x.y` would be one key
    let mut d = Data::new();
    d.set("k", "x.y");
    d.set("a[$k]", 1);
    d.set("a[x.z]", 2);
    assert_eq!(d.get("a").unwrap().to_json(false), r#"{"x":{"y":1,"z":2}}"#);
}

#[test]
fn an_append_counts_only_plain_numbers() {
    // what PHP 8.4 does with the same keys
    for flat in [false, true] {
        for (keys, want) in [
            (&["x"][..], 0),
            (&["5", "x"], 6),
            (&["x", "5"], 6),
            (&["01"], 0),
            (&["007", "2"], 3),
            (&["+7"], 0),
            (&["-0"], 0),
            (&["-5"], -4),
            (&["-5", "0"], 1),
            (&["99999999999999999999"], 0),
        ] {
            let mut d = Data::new();
            d.do_not_nest_key(Some(flat));
            for key in keys {
                d.set(&format!("a.{key}"), "old");
            }
            assert_eq!(d.index("a"), want, "{keys:?}");
            d.set("a[]", "new");
            assert_eq!(d.get(&format!("a.{want}")), Some(&Value::from("new")));
            for key in keys {
                assert_eq!(d.get(&format!("a.{key}")), Some(&Value::from("old")));
            }
        }
    }
}

#[test]
fn a_bool_as_a_key_is_one_or_zero() {
    let mut d = Data::new();
    d.set("yes", true);
    d.set("no", false);
    d.set("a[$yes]", "y");
    d.set("a[$no]", "n");
    assert_eq!(d.get("a").unwrap().to_json(false), r#"{"1":"y","0":"n"}"#);
    // the text `true` is not a bool
    d.set("text", "true");
    d.set("a[$text]", "t");
    assert_eq!(d.get("a.true"), Some(&Value::from("t")));
    // documented in Docs/data.md: a dot separates keys, also that of a float
    d.set("f", 1.7);
    d.set("b[$f]", 1);
    assert_eq!(d.get("b").unwrap().to_json(false), r#"{"1":{"7":1}}"#);
}

#[test]
fn appending_many_items_is_fast() {
    // copying every key for each append took 2.7 seconds for 8000 items in a release build
    for flat in [false, true] {
        let mut d = Data::new();
        d.do_not_nest_key(Some(flat));
        let start = std::time::Instant::now();
        for i in 0..3000 {
            d.set("l[]", i);
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        assert_eq!(d.index("l"), 3000);
        assert_eq!(d.get("l.2999"), Some(&Value::Int(2999)));
    }
    // a list counts its items
    let mut d = Data::new();
    d.set("l", Value::array(vec![]));
    d.set("l[]", 1);
    d.set("l[]", 2);
    assert_eq!(d.data().to_json(false), r#"{"l":[1,2]}"#);
}

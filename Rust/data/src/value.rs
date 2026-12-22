//! A small dynamic value type standing in for PHP's mixed/stdClass/array data.
//!
//! Arrays and objects are shared (`Arc`) and copied on write, like PHP's copy-on-write arrays: copying a value
//! (`$b = $a`, passing it to a function, reading it in an expression) only bumps a reference count, and the items
//! are copied the first time one of the copies is changed (`Arc::make_mut`).

use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Shared like arrays; `Arc<String>` rather than `Arc<str>` so `.=` can append in place when nothing else shares it.
    String(Arc<String>),
    Array(Arc<Vec<Value>>),
    /// Insertion ordered object (like stdClass).
    Object(Arc<Vec<(String, Value)>>),
}

/// `key` as an index of a list. Only a number written the usual way is one, as in PHP: `01` and `+1` are named keys,
/// not item 1.
fn list_index(key: &str) -> Option<usize> {
    let plain = key == "0" || (!key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit()));
    if plain {
        key.parse().ok()
    } else {
        None
    }
}

impl Value {
    pub fn object() -> Value {
        Value::Object(Arc::default())
    }

    /// An array value from its items.
    pub fn array(items: Vec<Value>) -> Value {
        Value::Array(Arc::new(items))
    }

    /// An object value from its key/value pairs, in order.
    pub fn object_from(pairs: Vec<(String, Value)>) -> Value {
        Value::Object(Arc::new(pairs))
    }

    pub fn is_scalar(&self) -> bool {
        matches!(
            self,
            Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
        )
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Value::String(s) = self {
            Some(s)
        } else {
            None
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        if let Value::Int(i) = self {
            Some(*i)
        } else {
            None
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }

    /// Key/value pairs of an object or array (array keys are their indexes).
    pub fn entries(&self) -> Vec<(String, &Value)> {
        match self {
            Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn get_path(&self, segs: &[&str]) -> Option<&Value> {
        // a loop, not recursion: a path with many parts (`-set=a.a.a...`) cannot overflow the stack
        let mut cur = self;
        for first in segs {
            cur = match cur {
                Value::Object(o) => o.iter().find(|(k, _)| k == first).map(|(_, v)| v),
                Value::Array(a) => list_index(first).and_then(|i| a.get(i)),
                _ => None,
            }?;
        }
        Some(cur)
    }

    /// The value at a path, to change in place. Shared arrays and objects on the way are copied first (copy on write).
    pub fn get_path_mut(&mut self, segs: &[&str]) -> Option<&mut Value> {
        let mut cur = self;
        for first in segs {
            cur = match cur {
                // look first, so a shared array or object is only copied when the path is really there
                Value::Object(o) => match o.iter().position(|(k, _)| k == first) {
                    Some(pos) => Some(&mut Arc::make_mut(o)[pos].1),
                    None => None,
                },
                Value::Array(a) => match list_index(first) {
                    Some(i) if i < a.len() => Some(&mut Arc::make_mut(a)[i]),
                    _ => None,
                },
                _ => None,
            }?;
        }
        Some(cur)
    }

    /// Set a value at a path, creating intermediate objects ("child" mode).
    /// An array index past the end turns the array into an object keyed by index (like a sparse PHP array),
    /// so `$a.3000000000 = 1` does not try to fill three billion nulls. A key that is not an index (`$a.x = 5` on
    /// `[1, 2]`) does the same, so the items stay: `{"0": 1, "1": 2, "x": 5}`, as a PHP array would hold them.
    pub fn set_path(&mut self, segs: &[&str], value: Value) {
        let mut cur = self;
        for first in segs {
            if let Value::Array(a) = cur {
                if list_index(first).is_none_or(|i| i > a.len()) {
                    let items = Arc::unwrap_or_clone(std::mem::take(a));
                    *cur = Value::Object(Arc::new(
                        items
                            .into_iter()
                            .enumerate()
                            .map(|(i, v)| (i.to_string(), v))
                            .collect(),
                    ));
                }
            }
            if !matches!(cur, Value::Object(_))
                && !matches!(cur, Value::Array(_) if list_index(first).is_some())
            {
                *cur = Value::object();
            }
            cur = match cur {
                Value::Object(o) => {
                    let o = Arc::make_mut(o); // copies the items only if another value shares them
                    let pos = match o.iter().position(|(k, _)| k == first) {
                        Some(pos) => pos,
                        None => {
                            o.push((first.to_string(), Value::Null));
                            o.len() - 1
                        }
                    };
                    &mut o[pos].1
                }
                Value::Array(a) => {
                    let a = Arc::make_mut(a);
                    let i = list_index(first).expect("an index: checked above");
                    if i == a.len() {
                        a.push(Value::Null);
                    }
                    &mut a[i]
                }
                _ => unreachable!(),
            };
        }
        *cur = value;
    }

    /// Remove the value at a path. Returns true when something was removed.
    pub fn delete_path(&mut self, segs: &[&str]) -> bool {
        let Some((last, parents)) = segs.split_last() else {
            return false;
        };
        let Some(parent) = self.get_path_mut(parents) else {
            return false;
        };
        match parent {
            Value::Object(o) => match o.iter().position(|(k, _)| k == last) {
                Some(pos) => {
                    Arc::make_mut(o).remove(pos);
                    true
                }
                None => false,
            },
            Value::Array(a) => match list_index(last) {
                Some(i) if i < a.len() => {
                    Arc::make_mut(a).remove(i);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Serialize as JSON. `pretty` uses 4-space indentation like PHP's JSON_PRETTY_PRINT.
    /// Uses an explicit stack instead of recursion, so a deeply nested value cannot overflow the thread's stack.
    pub fn to_json(&self, pretty: bool) -> String {
        self.to_json_max(pretty, usize::MAX).unwrap_or_default()
    }

    /// `to_json`, but `None` as soon as the text grows past `max` bytes. A value built from shared copies
    /// (`$a = [$a, $a]` in a loop) is small in memory but can print to far more text than the machine holds.
    pub fn to_json_max(&self, pretty: bool, max: usize) -> Option<String> {
        enum Job<'a> {
            Value(&'a Value, usize),
            Text(&'static str),
            Newline(usize),
            Key(&'a str),
        }
        let mut out = String::new();
        let mut jobs = vec![Job::Value(self, 0)];
        while let Some(job) = jobs.pop() {
            if out.len() > max {
                return None;
            }
            match job {
                Job::Text(t) => out.push_str(t),
                Job::Newline(d) => {
                    if pretty {
                        out.push('\n');
                        out.push_str(&"    ".repeat(d));
                    }
                }
                Job::Key(k) => {
                    escape_json(k, &mut out);
                    out.push_str(if pretty { ": " } else { ":" });
                }
                Job::Value(v, depth) => match v {
                    Value::Null => out.push_str("null"),
                    Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                    Value::Int(i) => out.push_str(&i.to_string()),
                    // `{:?}` keeps a float a float (`1.0`) and writes large or tiny ones with an exponent (`1e300`), all valid JSON
                    Value::Float(f) if f.is_finite() => out.push_str(&format!("{f:?}")),
                    Value::Float(_) => out.push_str("null"),
                    Value::String(s) => escape_json(s, &mut out),
                    Value::Array(a) if a.is_empty() => out.push_str("[]"),
                    Value::Object(o) if o.is_empty() => out.push_str("{}"),
                    // pushed in reverse: the last job pushed is the first one written
                    Value::Array(a) => {
                        out.push('[');
                        jobs.push(Job::Text("]"));
                        jobs.push(Job::Newline(depth));
                        for (i, x) in a.iter().enumerate().rev() {
                            jobs.push(Job::Value(x, depth + 1));
                            jobs.push(Job::Newline(depth + 1));
                            if i > 0 {
                                jobs.push(Job::Text(","));
                            }
                        }
                    }
                    Value::Object(o) => {
                        out.push('{');
                        jobs.push(Job::Text("}"));
                        jobs.push(Job::Newline(depth));
                        for (i, (k, x)) in o.iter().enumerate().rev() {
                            jobs.push(Job::Value(x, depth + 1));
                            jobs.push(Job::Key(k));
                            jobs.push(Job::Newline(depth + 1));
                            if i > 0 {
                                jobs.push(Job::Text(","));
                            }
                        }
                    }
                },
            }
        }
        if out.len() > max {
            return None;
        }
        Some(out)
    }
}

/// Structural equality, like the derived one (so `NaN != NaN`), but with an explicit stack instead of recursion.
impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        let mut pairs = vec![(self, other)];
        // Pairs of shared arrays or objects already compared. The result is the AND of all pairs, so comparing a pair
        // again cannot change it: skipping repeats keeps `NaN != NaN` and turns a value built from shared copies
        // (`$a = [$a, $a]` 64 times: 2^64 items, 64 distinct arrays) from 2^64 steps into 64. A pair can only repeat
        // when both sides are shared (an `Arc` in several places), so values without sharing record nothing.
        let mut seen: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
        fn shared<T>(a: &Arc<T>, b: &Arc<T>) -> Option<(usize, usize)> {
            (Arc::strong_count(a) > 1 && Arc::strong_count(b) > 1)
                .then(|| (Arc::as_ptr(a) as usize, Arc::as_ptr(b) as usize))
        }
        while let Some(pair) = pairs.pop() {
            match pair {
                (Value::Null, Value::Null) => {}
                (Value::Bool(a), Value::Bool(b)) if a == b => {}
                (Value::Int(a), Value::Int(b)) if a == b => {}
                (Value::Float(a), Value::Float(b)) if a == b => {}
                // a long string held in many places (`[$s, $s, ...]`) is compared once per pair of copies, not once per item
                (Value::String(a), Value::String(b)) if a.len() == b.len() => {
                    if let Some(key) = shared(a, b) {
                        if !seen.insert(key) {
                            continue;
                        }
                    }
                    if a != b {
                        return false;
                    }
                }
                (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                    if let Some(key) = shared(a, b) {
                        if !seen.insert(key) {
                            continue;
                        }
                    }
                    pairs.extend(a.iter().zip(b.iter()))
                }
                (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
                    if let Some(key) = shared(a, b) {
                        if !seen.insert(key) {
                            continue;
                        }
                    }
                    for ((ka, va), (kb, vb)) in a.iter().zip(b.iter()) {
                        if ka != kb {
                            return false;
                        }
                        pairs.push((va, vb));
                    }
                }
                _ => return false,
            }
        }
        true
    }
}

/// Dropping a nested value one level at a time: the derived drop recurses once per level, and a value nested a few
/// hundred thousand levels deep (cheap to build now that copies are shared) would overflow the stack.
/// Only items this value owns alone are taken apart; a shared array or object just loses one reference.
impl Drop for Value {
    fn drop(&mut self) {
        fn take(v: &mut Value, into: &mut Vec<Value>) {
            match v {
                Value::Array(a) => {
                    if let Some(items) = Arc::get_mut(a) {
                        into.append(items);
                    }
                }
                Value::Object(o) => {
                    if let Some(items) = Arc::get_mut(o) {
                        into.extend(items.drain(..).map(|(_, x)| x));
                    }
                }
                _ => {}
            }
        }
        let mut rest = vec![];
        take(self, &mut rest);
        while let Some(mut v) = rest.pop() {
            take(&mut v, &mut rest);
        } // each `v` is dropped here with no items left, so this drop does not go any deeper
    }
}

fn escape_json(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(Arc::new(s.to_string()))
    }
}
impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(Arc::new(s))
    }
}
impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Value::Int(i)
    }
}
impl From<i32> for Value {
    fn from(i: i32) -> Self {
        Value::Int(i as i64)
    }
}
impl From<f64> for Value {
    fn from(f: f64) -> Self {
        Value::Float(f)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

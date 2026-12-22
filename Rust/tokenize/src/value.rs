//! The dynamic value the tokenizer builds, and its JSON writer.
//! Extracted from `raxon_data::value` (Rust/data/src/value.rs): only the parts the tokenizer uses
//! (building values, reading them back, `to_json`). The path setters and deleters the interpreter needs are left out.
//!
//! Arrays and objects are shared (`Arc`), so copying a value only bumps a reference count.

use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Arc<String>),
    Array(Arc<Vec<Value>>),
    /// Insertion ordered object (like stdClass).
    Object(Arc<Vec<(String, Value)>>),
}

impl Value {
    /// An array value from its items.
    pub fn array(items: Vec<Value>) -> Value {
        Value::Array(Arc::new(items))
    }

    /// An object value from its key/value pairs, in order.
    pub fn object_from(pairs: Vec<(String, Value)>) -> Value {
        Value::Object(Arc::new(pairs))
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
        // a loop, not recursion: a path with many parts cannot overflow the stack
        let mut cur = self;
        for first in segs {
            cur = match cur {
                Value::Object(o) => o.iter().find(|(k, _)| k == first).map(|(_, v)| v),
                Value::Array(a) => first.parse::<usize>().ok().and_then(|i| a.get(i)),
                _ => None,
            }?;
        }
        Some(cur)
    }

    /// Serialize as JSON. `pretty` uses 4-space indentation like PHP's JSON_PRETTY_PRINT.
    /// Uses an explicit stack instead of recursion, so a deeply nested value cannot overflow the thread's stack.
    pub fn to_json(&self, pretty: bool) -> String {
        enum Job<'a> {
            Value(&'a Value, usize),
            Text(&'static str),
            Newline(usize),
            Key(&'a str),
        }
        let mut out = String::new();
        let mut jobs = vec![Job::Value(self, 0)];
        while let Some(job) = jobs.pop() {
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
        out
    }
}

/// Structural equality (so `NaN != NaN`), with an explicit stack instead of recursion.
impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        let mut pairs = vec![(self, other)];
        while let Some(pair) = pairs.pop() {
            match pair {
                (Value::Null, Value::Null) => {}
                (Value::Bool(a), Value::Bool(b)) if a == b => {}
                (Value::Int(a), Value::Int(b)) if a == b => {}
                (Value::Float(a), Value::Float(b)) if a == b => {}
                (Value::String(a), Value::String(b)) if a == b => {}
                (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                    pairs.extend(a.iter().zip(b.iter()))
                }
                (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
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

/// Dropping a nested value one level at a time: the derived drop recurses once per level, and a deeply nested
/// value would overflow the stack. Only items this value owns alone are taken apart.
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
        }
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

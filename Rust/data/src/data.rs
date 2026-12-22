use crate::value::Value;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

fn segs(attribute: &str) -> Vec<&str> {
    attribute.split('.').filter(|s| !s.is_empty()).collect()
}

fn value_to_key(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.to_string(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Float(f)) => f.to_string(),
        // as in PHP, where `$a[true]` is `$a[1]`
        Some(Value::Bool(b)) => i64::from(*b).to_string(),
        _ => String::new(),
    }
}

/// `key` as an int, only when written the usual way, as in PHP: not `01`, `+7` or `-0`.
fn int_key(key: &str) -> Option<i64> {
    let digits = key.strip_prefix('-').unwrap_or(key);
    let plain = key == "0"
        || (!digits.is_empty()
            && !digits.starts_with('0')
            && digits.bytes().all(|b| b.is_ascii_digit()));
    if plain {
        key.parse().ok()
    } else {
        None
    }
}

/// Port of the PHP `Data` class.
#[derive(Debug, Clone)]
pub struct Data {
    data: Value,
    do_not_nest_key: bool,
    copy: Option<Value>,
    is_debug: bool,
}

impl Default for Data {
    fn default() -> Self {
        Data {
            data: Value::object(),
            do_not_nest_key: false,
            copy: None,
            is_debug: false,
        }
    }
}

impl Data {
    pub const FLAGS: &'static str = "flags";
    pub const OPTIONS: &'static str = "options";

    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_value(value: Value) -> Self {
        let mut d = Self::new();
        d.merge(value);
        d
    }

    // ---------- static CLI helpers ----------

    /// `Data::parameter`: look up `parameter` in CLI style arguments.
    /// Returns `Some(Bool(true))` for a bare parameter, `Some(String)` for
    /// `name=value` or a positional `offset`, `None` when absent.
    pub fn parameter(args: &[&str], parameter: &str, offset: i64) -> Option<Value> {
        let parameter = if parameter.contains('\\') {
            parameter
                .replace('\\', "/")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string()
        } else {
            parameter.to_string()
        };
        for (key, arg) in args.iter().enumerate() {
            if arg.starts_with('-') {
                continue;
            }
            let arg = arg.trim_end();
            let mut name = arg;
            let mut value: Option<String> = None;
            if let Some((n, v)) = arg.split_once('=') {
                name = n;
                value = Some(v.to_string());
            }
            if name.to_lowercase() == parameter.to_lowercase() {
                if offset != 0 {
                    let idx = key as i64 + offset;
                    if idx < 0 || idx as usize >= args.len() {
                        return None;
                    }
                    value = Some(args[idx as usize].trim().to_string());
                }
                return Some(match value {
                    Some(v) => Value::from(v.trim()),
                    None => Value::Bool(true),
                });
            }
        }
        None
    }

    /// `Data::flags`: parse `--name[=value]` arguments.
    pub fn flags(args: &[&str]) -> Value {
        Self::parse_dashed(args, true)
    }

    /// `Data::options`: parse `-name[=value]` arguments (not `--`).
    pub fn options(args: &[&str]) -> Value {
        Self::parse_dashed(args, false)
    }

    fn parse_dashed(args: &[&str], double: bool) -> Value {
        let mut result = Data::new();
        for arg in args {
            let stripped = if double {
                arg.strip_prefix("--")
            } else if arg.starts_with("--") {
                None
            } else {
                arg.strip_prefix('-')
            };
            let Some(param) = stripped else { continue };
            let (name, value) = match param.split_once('=') {
                Some((n, v)) => (n, Self::cast(v)),
                None => (param, Value::Bool(true)),
            };
            // no name (`--`, `-`, `--=x`): not a flag. An empty path is the whole result, so it would replace every flag
            let path = segs(name);
            if !path.is_empty() {
                result.data.set_path(&path, value);
            }
        }
        result.data
    }

    fn cast(v: &str) -> Value {
        if let Ok(i) = v.parse::<i64>() {
            return Value::Int(i);
        }
        if let Ok(f) = v.parse::<f64>() {
            if f.is_finite() && !v.is_empty() {
                return Value::Float(f);
            }
        }
        match v {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "null" => Value::Null,
            _ => Value::from(v),
        }
    }

    // ---------- core accessors ----------

    pub fn data(&self) -> &Value {
        &self.data
    }

    pub fn is_debug(&mut self, is_debug: bool) {
        self.is_debug = is_debug;
    }

    /// Merge `value` into the data (PHP `data($array_or_object)`).
    /// Objects are merged key by key; anything else replaces the data.
    pub fn merge(&mut self, mut value: Value) {
        // into nothing (the usual first merge of a data file): take the source as it is
        if matches!(&self.data, Value::Object(t) if t.is_empty())
            && matches!(value, Value::Object(_))
        {
            self.data = value;
            return;
        }
        match (&mut self.data, &mut value) {
            (Value::Object(target), Value::Object(source)) => {
                let target = Arc::make_mut(target);
                // find keys through an index: searching the list for every key made a 100000-key file take 36 s
                let mut pos: std::collections::HashMap<String, usize> = target
                    .iter()
                    .enumerate()
                    .map(|(i, (k, _))| (k.clone(), i))
                    .collect();
                for (k, v) in Arc::unwrap_or_clone(std::mem::take(source)) {
                    match pos.get(&k) {
                        Some(&i) => target[i].1 = v,
                        None => {
                            pos.insert(k.clone(), target.len());
                            target.push((k, v));
                        }
                    }
                }
            }
            (slot, _) => *slot = value,
        }
    }

    ///
    /// With `do_not_nest_key` the flat key `attribute` comes first, then nested data (from before the option was on).
    pub fn get(&self, attribute: &str) -> Option<&Value> {
        self.data.get_path(&self.path_of(attribute))
    }

    /// The value at `attribute`, to change in place (no `[]` or `[$key]` forms, and the key keeps its place).
    pub fn get_mut(&mut self, attribute: &str) -> Option<&mut Value> {
        let path = self.path_of(attribute);
        self.data.get_path_mut(&path)
    }

    pub fn has(&self, attribute: &str) -> bool {
        self.get(attribute).is_some()
    }

    /// Like `has`, but only true when the path exists and is not null.
    pub fn has_property(&self, attribute: &str) -> bool {
        matches!(self.get(attribute), Some(v) if !v.is_null())
    }

    /// The keys of an attribute with brackets: `a[b][$c]` is `a`, `b` and the value of `c`, and each `[]` is the
    /// next free index of what stands before it, so `a[b][]` and `a[][x]` work too. A `$c` that is not set (or null, or
    /// empty) is the key `""`, as in PHP; leaving it out would replace all of `a[b]`. `None` when there is no free index
    /// left (the highest key is the largest int; PHP refuses to append there as well).
    fn bracket_path(&self, attribute: &str) -> Option<Vec<String>> {
        let dotted = |text: &str| {
            segs(text)
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let Some((base, mut rest)) = attribute.split_once('[') else {
            return Some(dotted(attribute));
        };
        let mut path = dotted(base);
        loop {
            // the key ends at the `]` that closes it; without one it is the rest of the text
            let mut depth = 1;
            let close = rest
                .char_indices()
                .find(|(_, c)| {
                    match c {
                        '[' => depth += 1,
                        ']' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map(|(i, _)| i);
            let (key, after) = match close {
                Some(i) => (&rest[..i], &rest[i + 1..]),
                None => (rest, ""),
            };
            let part = match key.strip_prefix('$') {
                Some(var) => value_to_key(self.get(var)),
                None if key.is_empty() && close.is_some() => self
                    .next_index(&path.iter().map(String::as_str).collect::<Vec<_>>())?
                    .to_string(),
                None => key.to_string(),
            };
            let keys = dotted(&part);
            if keys.is_empty() {
                path.push(part);
            } else {
                path.extend(keys);
            }
            // text between two brackets is part of the path: `a[b].c[d]`
            let Some((between, next)) = after.split_once('[') else {
                path.extend(dotted(after));
                return Some(path);
            };
            path.extend(dotted(between));
            rest = next;
        }
    }

    /// Set a value. Supports `a.b.c`, `a[]` (append), and `a[b][$c]` where
    /// `$c` is resolved from the data itself, in any combination (`a[b][]`, `a[][x]`). Returns the stored value,
    /// or `None` when nothing could be stored: there is no name (`""`), or no free index is left for `[]`.
    ///
    /// A `.` always separates two keys, also inside brackets and in the value of `$c`: with `$c` = `x.y`, `a[$c]` is
    /// `a.x.y`. PHP would use the one key `x.y`.
    pub fn set(&mut self, attribute: &str, value: impl Into<Value>) -> Option<Value> {
        let value = value.into();
        let keys = self.bracket_path(attribute)?;
        // an empty path is the whole data: setting it would replace everything
        if keys.is_empty() {
            return None;
        }
        if self.do_not_nest_key {
            let attribute = if attribute.contains('[') {
                keys.join(".")
            } else {
                attribute.to_string()
            };
            return self.store_flat(attribute, value.clone()).then_some(value);
        }
        let path: Vec<&str> = keys.iter().map(String::as_str).collect();
        self.store(&path, value);
        self.data.get_path(&path).cloned()
    }

    /// Stores under the key as it is, dots and all. `false` when the data is a list or a single value, without keys.
    fn store_flat(&mut self, key: String, value: Value) -> bool {
        let Value::Object(o) = &mut self.data else {
            return false;
        };
        let o = Arc::make_mut(o);
        match o.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => o.push((key, value)),
        }
        true
    }

    fn store(&mut self, path: &[&str], value: Value) {
        // an object key is re-inserted at the end, like PHP; an array element is replaced in place: PHP's unset()
        // keeps the other elements where they are, while removing it here would shift them and lose one
        if let Some((_, parent)) = path.split_last() {
            if matches!(self.data.get_path(parent), Some(Value::Object(_))) {
                self.data.delete_path(path);
            }
        }
        self.data.set_path(path, value);
    }

    /// Removes the value at `attribute`; with `do_not_nest_key` both the flat key and a nested value.
    pub fn delete(&mut self, attribute: &str) -> bool {
        let path = segs(attribute);
        let flat =
            self.do_not_nest_key && path != [attribute] && self.data.delete_path(&[attribute]);
        self.data.delete_path(&path) || flat
    }

    /// Where `attribute` is: with `do_not_nest_key` the one flat key if there is one, otherwise its dotted parts.
    fn path_of<'a>(&self, attribute: &'a str) -> Vec<&'a str> {
        if self.do_not_nest_key && self.data.get_path(&[attribute]).is_some() {
            vec![attribute]
        } else {
            segs(attribute)
        }
    }

    /// Get then delete.
    pub fn extract(&mut self, attribute: &str) -> Option<Value> {
        let got = self.get(attribute).cloned();
        self.delete(attribute);
        got
    }

    /// Items of the array at `attribute` whose fields match the criteria.
    /// Like the PHP original, an item is added once per matching criterion.
    pub fn select(&self, attribute: &str, criteria: &[(&str, Value)]) -> Vec<Value> {
        let mut found = Vec::new();
        if attribute.is_empty() {
            return found;
        }
        let Some(Value::Array(items)) = self.get(attribute) else {
            return found;
        };
        for item in items.iter() {
            let select = Data::from_value(item.clone());
            for (key, expected) in criteria {
                if select.get(key) == Some(expected) {
                    found.push(item.clone());
                }
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        match &self.data {
            Value::Object(o) => o.is_empty(),
            Value::Array(a) => a.is_empty(),
            Value::Null => true,
            _ => false,
        }
    }

    pub fn clear(&mut self) {
        self.data = Value::object();
    }

    pub fn copy(&mut self) {
        self.copy = Some(self.data.clone());
    }

    /// Clear, then restore the copy unless `to_empty`.
    pub fn reset(&mut self, to_empty: bool) {
        self.clear();
        if !to_empty {
            if let Some(copy) = self.copy.clone() {
                self.merge(copy);
            }
        }
    }

    /// Next free index of the array/object at `attribute`, as in PHP: one above the highest number among its keys, in
    /// whatever order they are, or 0 without one. Named keys (`x`, and also `01` and `+7`) do not count.
    pub fn index(&self, attribute: &str) -> i64 {
        self.next_index(&segs(attribute)).unwrap_or(i64::MAX)
    }

    /// `None` when the largest int is already a key.
    fn next_index(&self, path: &[&str]) -> Option<i64> {
        // no copies of the keys: they made appending to a long list take most of its time
        let mut highest = match self.data.get_path(path) {
            Some(Value::Array(a)) => (a.len() as i64).checked_sub(1).filter(|n| *n >= 0),
            Some(Value::Object(o)) => o.iter().filter_map(|(k, _)| int_key(k)).max(),
            _ => None,
        };
        if self.do_not_nest_key {
            // the items of `a` are flat keys here: `a.0`, `a.1.x`
            let prefix = path.iter().map(|p| format!("{p}.")).collect::<String>();
            if let (Value::Object(o), false) = (&self.data, path.is_empty()) {
                let flat = o
                    .iter()
                    .filter_map(|(k, _)| k.strip_prefix(&prefix))
                    .filter_map(|rest| int_key(rest.split('.').next().unwrap_or(rest)))
                    .max();
                highest = highest.max(flat);
            }
        }
        match highest {
            Some(n) => n.checked_add(1),
            None => Some(0),
        }
    }

    pub fn count(&self, attribute: &str) -> usize {
        self.get(attribute).map(|v| v.entries().len()).unwrap_or(0)
    }

    pub fn do_not_nest_key(&mut self, value: Option<bool>) -> bool {
        if let Some(v) = value {
            self.do_not_nest_key = v;
        }
        self.do_not_nest_key
    }

    /// Flatten nested data into dotted keys (e.g. `a.b.c`).
    pub fn patch_nested_key(&self) -> Value {
        let mut result = Data::new();
        result.do_not_nest_key(Some(self.do_not_nest_key));
        Self::patch(&self.data, &mut result);
        result.data
    }

    /// Every scalar leaf of `data` under its dotted key, in order (null and empty arrays or objects give nothing).
    /// Walks with an explicit stack, so deeply nested data cannot overflow the stack.
    fn patch(data: &Value, result: &mut Data) {
        // the keys are stored directly, not with `set`, which gives brackets and an empty name a meaning (`x[]` is an
        // ordinary key here). Flat, a key stays as it is; nested, `a..b` is `a.b` as in every path
        let flat = result.do_not_nest_key;
        let name = |k: String| if flat { k } else { segs(&k).join(".") };
        // pushed in reverse, so the first entry is handled first (the same order as the recursive version)
        let mut todo: Vec<(String, &Value)> = data
            .entries()
            .into_iter()
            .rev()
            .map(|(k, v)| (name(k), v))
            .collect();
        while let Some((key, value)) = todo.pop() {
            if value.is_scalar() {
                if flat {
                    result.store_flat(key, value.clone());
                } else {
                    result.store(&key.split('.').collect::<Vec<_>>(), value.clone());
                }
            } else {
                todo.extend(
                    value
                        .entries()
                        .into_iter()
                        .rev()
                        .map(|(k, v)| (format!("{key}.{}", name(k)), v)),
                );
            }
        }
    }

    /// Write the data as JSON to `url`, creating the directory if needed.
    /// `compact` writes a single line, otherwise pretty printed.
    /// Returns the number of bytes written.
    pub fn write(&self, url: impl AsRef<Path>, compact: bool) -> io::Result<usize> {
        let url = url.as_ref();
        if let Some(dir) = url.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir)?;
            }
        }
        let json = self.data.to_json(!compact);
        fs::write(url, &json)?;
        Ok(json.len())
    }

    /// Remove null values from the data, at every level.
    /// Walks with an explicit stack (deeply nested data cannot overflow the stack) and cleans an array or object that
    /// appears in several places (shared copies, `$a = [$a, $a]`) once, so that kind of value takes linear time.
    pub fn remove_null(&mut self) {
        use std::collections::HashMap;
        enum Job<'a> {
            Enter(&'a Value),
            Array(&'a Arc<Vec<Value>>, usize),
            Object(&'a Arc<Vec<(String, Value)>>, usize),
        }
        let addr = |v: &Value| match v {
            Value::Array(a) if Arc::strong_count(a) > 1 => Some(Arc::as_ptr(a) as usize),
            Value::Object(o) if Arc::strong_count(o) > 1 => Some(Arc::as_ptr(o) as usize),
            _ => None,
        };
        let data = std::mem::replace(&mut self.data, Value::Null);
        let mut done: HashMap<usize, Value> = HashMap::new(); // shared array or object -> its cleaned copy
        let mut jobs = vec![Job::Enter(&data)];
        let mut results: Vec<Value> = vec![];
        while let Some(job) = jobs.pop() {
            match job {
                Job::Enter(v) => {
                    if let Some(cleaned) = addr(v).and_then(|p| done.get(&p)) {
                        results.push(cleaned.clone());
                        continue;
                    }
                    match v {
                        Value::Array(a) => {
                            let kept: Vec<&Value> = a.iter().filter(|x| !x.is_null()).collect();
                            jobs.push(Job::Array(a, kept.len()));
                            jobs.extend(kept.into_iter().rev().map(Job::Enter));
                        }
                        Value::Object(o) => {
                            let kept: Vec<&Value> =
                                o.iter().map(|(_, x)| x).filter(|x| !x.is_null()).collect();
                            jobs.push(Job::Object(o, kept.len()));
                            jobs.extend(kept.into_iter().rev().map(Job::Enter));
                        }
                        other => results.push(other.clone()),
                    }
                }
                Job::Array(a, n) => {
                    let items = results.split_off(results.len() - n);
                    let v = Value::array(items);
                    if Arc::strong_count(a) > 1 {
                        done.insert(Arc::as_ptr(a) as usize, v.clone());
                    }
                    results.push(v);
                }
                Job::Object(o, n) => {
                    let items = results.split_off(results.len() - n);
                    let keys = o
                        .iter()
                        .filter(|(_, x)| !x.is_null())
                        .map(|(k, _)| k.clone());
                    let v = Value::object_from(keys.zip(items).collect());
                    if Arc::strong_count(o) > 1 {
                        done.insert(Arc::as_ptr(o) as usize, v.clone());
                    }
                    results.push(v);
                }
            }
        }
        self.data = results.pop().unwrap_or(Value::Null);
    }
}

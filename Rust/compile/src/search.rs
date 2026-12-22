//! Binary search in a sorted list: the built-ins `array.binarysearch.record` and `array.binarysearch.list`, ported
//! from the PHP traits `Array_Binarysearch_Record` and `Array_Binarysearch_List` (`Input/Php/`).
//!
//! In a sorted list the items an operator matches are one or two runs of neighbours: `>= 5` is everything from the
//! first item not below 5 to the end, `== 5` the run of fives. So each run is found with two binary searches
//! (O(log n)) for its edges, and the indexes are returned in ascending order.
//!
//! The list must be sorted by the same comparison `<` uses: numbers by value, strings by their bytes. For `start` it
//! must be sorted case-insensitively (by the lower case text), for `strictly-start` by the text.
//!
//! Every operator can also be given by its name from `Php/Filter.php`, as the PHP code did with the `Filter::OPERATOR_*`
//! constants: `strictly-equal` or `strictly-exact` for `===`, `greater-than` or `gt` for `>`, `between` for `> <`, and so on.
use crate::interp::{compare, display, loose_eq, numeric_string};
use raxon_data::Value;
use std::cmp::Ordering;

/// What to look for, from the operator and the target.
pub enum Op {
    /// `===`: the same type and value.
    StrictlyEqual(Value),
    /// `==`: loosely equal.
    Equal(Value),
    /// `!==`
    NotStrictlyEqual(Value),
    /// `!=`
    NotEqual(Value),
    /// `>`
    GreaterThan(Value),
    /// `>=`
    GreaterThanEqual(Value),
    /// `<`
    LowerThan(Value),
    /// `<=`
    LowerThanEqual(Value),
    /// `> <`: above the first and below the second, both excluded.
    Between(Value, Value),
    /// `>=<`: from the first up to the second, both included.
    BetweenEquals(Value, Value),
    /// `strictly-start`: the text starts with this, case-sensitive.
    StrictlyStart(String),
    /// `start`: the text starts with this, ignoring case.
    Start(String),
}

/// The operators, for error messages.
pub const OPERATORS: &str = "'===' '==' '!==' '!=' '>' '>=' '<' '<=' '> <' '>=<', their Filter names ('strictly-equal', 'equal', 'not-strictly-equal', 'not-equal', 'greater-than', 'greater-than-equal', 'lower-than', 'lower-than-equal', 'between', 'between-equals', ...), 'start' or 'strictly-start'";

impl Op {
    /// The search for `operator` and `target`. A between target is `[begin, end]` or the text `'begin..end'`
    /// (numeric parts become numbers, as in PHP: `'10..20'` is 10 to 20).
    pub fn new(operator: &str, target: &Value) -> Result<Op, String> {
        let t = target.clone();
        Ok(match operator {
            // each symbol, then its names from `Php/Filter.php` (`Filter::OPERATOR_STRICTLY_EQUAL` is `strictly-equal`, ...)
            "===" | "strictly-equal" | "strictly-exact" => Op::StrictlyEqual(t),
            "==" | "equal" | "exact" => Op::Equal(t),
            "!==" | "not-strictly-equal" | "not-strictly-exact" => Op::NotStrictlyEqual(t),
            "!=" | "not-equal" | "not-exact" => Op::NotEqual(t),
            ">" | "greater-than" | "gt" => Op::GreaterThan(t),
            ">=" | "greater-than-equal" | "gte" => Op::GreaterThanEqual(t),
            "<" | "lower-than" | "lt" => Op::LowerThan(t),
            "<=" | "lower-than-equal" | "lte" => Op::LowerThanEqual(t),
            "> <" | "between" => {
                let (b, e) = range(target)?;
                Op::Between(b, e)
            }
            ">=<" | "between-equals" => {
                let (b, e) = range(target)?;
                Op::BetweenEquals(b, e)
            }
            "strictly-start" => Op::StrictlyStart(display(target)?),
            "start" => Op::Start(display(target)?.to_lowercase()),
            // the other Filter operators: their matches are not neighbours in a sorted list
            "in" | "not-in" | "before" | "after" | "strictly-before" | "strictly-after"
            | "partial" | "not-partial" | "not-start" | "strictly-not-start" | "end"
            | "not-end" | "strictly-end" | "strictly-not-end" | "in.array" => {
                return Err(format!("operator '{operator}' cannot be used in a binary search: its matches are not neighbours in a sorted list (use {OPERATORS})"));
            }
            o => return Err(format!("unknown operator '{o}' (use {OPERATORS})")),
        })
    }
}

/// `[begin, end]` or `'begin..end'`.
fn range(target: &Value) -> Result<(Value, Value), String> {
    let usage = "a between search needs [begin, end] or 'begin..end' as the target";
    match target {
        Value::Array(a) if a.len() == 2 => Ok((a[0].clone(), a[1].clone())),
        Value::String(s) => {
            let (b, e) = s.split_once("..").ok_or(usage)?;
            let part = |p: &str| numeric_string(p).unwrap_or_else(|| Value::from(p));
            Ok((part(b), part(e)))
        }
        _ => Err(usage.into()),
    }
}

/// `a < b` as a total order for the search: values `<` cannot compare (NaN, arrays with different keys)
/// count as larger.
fn cmp(a: &Value, b: &Value) -> Ordering {
    compare(a, b).unwrap_or(Ordering::Greater)
}

/// Index of the first item not below `t`.
fn lower(list: &[Value], t: &Value) -> usize {
    list.partition_point(|x| cmp(x, t) == Ordering::Less)
}
/// Index of the first item above `t`.
fn upper(list: &[Value], t: &Value) -> usize {
    list.partition_point(|x| cmp(x, t) != Ordering::Greater)
}

/// The first `n` characters of an item's text, for `start` of its lower case text: lower case first, as lower casing can
/// change the length (`İ` is two characters in lower case), and only then is the result a prefix of what the list is
/// sorted by.
fn prefix(v: &Value, n: usize, lower_case: bool) -> String {
    let s = display(v).unwrap_or_default();
    let s = if lower_case { s.to_lowercase() } else { s };
    s.chars().take(n).collect()
}

/// Whether `<` can compare `v` at all: not NaN, nor an array holding NaN.
fn comparable(v: &Value) -> bool {
    compare(v, v).is_some()
}

/// Whether `x` matches `op`, item by item: for a target `<` cannot compare, where there is no run to find.
fn test(x: &Value, op: &Op) -> bool {
    use Ordering::{Equal, Greater, Less};
    let c = |t: &Value| compare(x, t);
    match op {
        Op::StrictlyEqual(t) => x == t,
        Op::Equal(t) => loose_eq(x, t),
        Op::NotStrictlyEqual(t) => x != t,
        Op::NotEqual(t) => !loose_eq(x, t),
        Op::GreaterThan(t) => c(t) == Some(Greater),
        Op::GreaterThanEqual(t) => matches!(c(t), Some(Greater | Equal)),
        Op::LowerThan(t) => c(t) == Some(Less),
        Op::LowerThanEqual(t) => matches!(c(t), Some(Less | Equal)),
        Op::Between(b, e) => c(b) == Some(Greater) && c(e) == Some(Less),
        Op::BetweenEquals(b, e) => {
            matches!(c(b), Some(Greater | Equal)) && matches!(c(e), Some(Less | Equal))
        }
        Op::StrictlyStart(p) => prefix(x, p.chars().count(), false) == *p,
        Op::Start(p) => prefix(x, p.chars().count(), true) == *p,
    }
}

/// The indexes of the items `op` matches, ascending. Lazy, so a `limit` stops the work early.
pub fn matches<'a>(list: &'a [Value], op: &'a Op) -> Box<dyn Iterator<Item = usize> + 'a> {
    let n = list.len();
    // a target `<` cannot compare (NaN, an array holding NaN) has no place in the sort order: nothing is above or below
    // it, so every item is tested
    let targets: Vec<&Value> = match op {
        Op::Between(b, e) | Op::BetweenEquals(b, e) => vec![b, e],
        Op::StrictlyEqual(t)
        | Op::Equal(t)
        | Op::GreaterThan(t)
        | Op::GreaterThanEqual(t)
        | Op::LowerThan(t)
        | Op::LowerThanEqual(t) => vec![t],
        _ => vec![],
    };
    // `==` with `null` or a boolean goes by truthiness (`null == 0`, `true == 'a'`, `true == 2`), and a list sorted by value
    // is not sorted by truthiness: in `[-1, 0, 1]` both `-1` and `1` are `true`, so those matches are no run
    let by_truth = matches!(op, Op::Equal(Value::Null | Value::Bool(_)));
    if by_truth || !targets.into_iter().all(comparable) {
        return Box::new((0..n).filter(move |&i| test(&list[i], op)));
    }
    match op {
        // the run of equal items; `===` also needs the same type (`1` and `1.0` sort together)
        Op::StrictlyEqual(t) => {
            Box::new((lower(list, t)..upper(list, t)).filter(move |&i| list[i] == *t))
        }
        Op::Equal(t) => {
            Box::new((lower(list, t)..upper(list, t)).filter(move |&i| loose_eq(&list[i], t)))
        }
        // everything outside that run, and anything inside it that is not equal
        Op::NotStrictlyEqual(t) => Box::new((0..n).filter(move |&i| list[i] != *t)),
        Op::NotEqual(t) => Box::new((0..n).filter(move |&i| !loose_eq(&list[i], t))),
        // the run above or below; an item `<` cannot compare with the target (NaN, arrays with different keys) sorts
        // as larger, so it lands in the run without matching: each one is still tested
        Op::GreaterThan(t) => Box::new((upper(list, t)..n).filter(move |&i| test(&list[i], op))),
        Op::GreaterThanEqual(t) => {
            Box::new((lower(list, t)..n).filter(move |&i| test(&list[i], op)))
        }
        Op::LowerThan(t) => Box::new(0..lower(list, t)),
        Op::LowerThanEqual(t) => Box::new(0..upper(list, t)),
        Op::Between(b, e) => {
            let from = upper(list, b);
            Box::new((from..lower(list, e).max(from)).filter(move |&i| test(&list[i], op)))
        }
        Op::BetweenEquals(b, e) => {
            let from = lower(list, b);
            Box::new((from..upper(list, e).max(from)).filter(move |&i| test(&list[i], op)))
        }
        Op::StrictlyStart(p) | Op::Start(p) => {
            let (len, lower_case) = (p.chars().count(), matches!(op, Op::Start(_)));
            let from = list.partition_point(|x| prefix(x, len, lower_case).as_str() < p.as_str());
            let to = list.partition_point(|x| prefix(x, len, lower_case).as_str() <= p.as_str());
            Box::new(from..to.max(from))
        }
    }
}

/// `count`, `limit` or `offset` as a number from 0, as PHP's `?int` takes it: null is 0, and a whole float (`2.0`) or
/// numeric text (`'2'`, `' 2 '`, `'2.0'`) is that number. A fraction, a negative number, other text, a boolean or an
/// array is not one.
fn whole(v: Option<&Value>) -> Option<usize> {
    let from_f64 = |f: f64| {
        (f.is_finite() && f.fract() == 0.0 && f >= 0.0 && f < 9.007_199_254_740_992e15)
            .then_some(f as usize)
    };
    match v {
        None | Some(Value::Null) => Some(0),
        Some(Value::Int(n)) => usize::try_from(*n).ok(),
        Some(Value::Float(f)) => from_f64(*f),
        Some(Value::String(s)) => match numeric_string(s)? {
            Value::Int(n) => usize::try_from(n).ok(),
            Value::Float(f) => from_f64(f),
            _ => None,
        },
        Some(_) => None,
    }
}

/// The list and how much of it to search: `count` 0 (or null) is all of it, as in PHP; a larger one is the whole list.
fn searched<'a>(name: &str, list: &'a Value, count: Option<&Value>) -> Result<&'a [Value], String> {
    let Value::Array(items) = list else {
        return Err(format!(
            "{name}() expects a sorted list (array) as its first argument"
        ));
    };
    let Some(n) = whole(count) else {
        return Err(format!(
            "{name}() count must be a whole number from 0 (0 searches the whole list)"
        ));
    };
    Ok(if n == 0 {
        &items[..]
    } else {
        &items[..n.min(items.len())]
    })
}

fn operator(name: &str, v: Option<&Value>) -> Result<String, String> {
    match v {
        None | Some(Value::Null) => Ok("===".into()),
        Some(Value::String(s)) => Ok(s.to_string()),
        Some(_) => Err(format!(
            "{name}() operator must be text, one of {OPERATORS}"
        )),
    }
}

/// `array.binarysearch.record(list, target, count = 0, operator = '===')`: the index of the first match, or `false`.
/// The arguments are in the PHP order (`count` before `operator`).
pub fn record(args: &[Value]) -> Result<Value, String> {
    let name = "array.binarysearch.record";
    if !(2..=4).contains(&args.len()) {
        return Err(format!(
            "{name}() expects 2 to 4 arguments (list, target, count, operator), got {}",
            args.len()
        ));
    }
    let list = searched(name, &args[0], args.get(2))?;
    let op = Op::new(&operator(name, args.get(3))?, &args[1])?;
    let first = matches(list, &op).next();
    Ok(first.map_or(Value::Bool(false), |i| Value::Int(i as i64)))
}

/// `array.binarysearch.list(list, target, operator = '===', count = 0, limit = 0, offset = 0)`: the indexes of all
/// matches, ascending; with `limit` above 0 at most that many, after skipping the first `offset`.
pub fn list(args: &[Value]) -> Result<Value, String> {
    let name = "array.binarysearch.list";
    if !(2..=6).contains(&args.len()) {
        return Err(format!("{name}() expects 2 to 6 arguments (list, target, operator, count, limit, offset), got {}", args.len()));
    }
    let items = searched(name, &args[0], args.get(3))?;
    let op = Op::new(&operator(name, args.get(2))?, &args[1])?;
    let number = |k: usize, what: &str| {
        whole(args.get(k)).ok_or_else(|| format!("{name}() {what} must be a whole number from 0"))
    };
    let (limit, offset) = (number(4, "limit")?, number(5, "offset")?);
    let found = matches(items, &op).skip(offset);
    let found: Vec<usize> = if limit > 0 {
        found.take(limit).collect()
    } else {
        found.collect()
    };
    Ok(Value::array(
        found.into_iter().map(|i| Value::Int(i as i64)).collect(),
    ))
}

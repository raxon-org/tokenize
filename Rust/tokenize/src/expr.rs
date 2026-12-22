//! Expression tokenizer: strings, int64, float64, booleans, null, variables, arrays, methods, symbols.
use crate::value::Value;

/// Default deepest nesting of calls, arrays, parentheses, ternaries and operator chains in one expression.
/// `Options::nesting` (`-limit.nesting=`) changes it for the thread that tokenizes.
pub const MAX_EXPR_DEPTH: usize = 1024;

thread_local! {
    static NEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_EXPR_DEPTH) };
}

/// The expression nesting limit of the current thread.
pub fn expr_limit() -> usize {
    LIMIT.with(|l| l.get())
}
/// Sets the expression nesting limit of the current thread.
pub fn set_expr_limit(n: usize) {
    LIMIT.with(|l| l.set(n));
}

pub fn too_deep() -> String {
    format!(
        "expression nested deeper than {} levels (raise it with -limit.nesting=)",
        expr_limit()
    )
}

thread_local! {
    /// Lowest stack address the recursion may reach on this thread (0: not guarded), and the stack size for the message.
    static FLOOR: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Address of a local variable: how far down the stack this call is (the stack grows down). No unsafe code: only the
/// address is read, never what it points to.
#[inline(never)]
fn stack_addr() -> usize {
    let x = 0u8;
    std::hint::black_box(&x) as *const u8 as usize
}

/// Called first on a new thread with a `size` byte stack: from then on `stack_check` fails before the stack runs out.
/// The margin (a quarter of the stack, at most 1 MB) covers the deepest Rust calls between two checks.
pub fn guard_stack(size: usize) {
    let margin = (size / 4).min(1 << 20);
    FLOOR.with(|f| f.set((stack_addr().saturating_sub(size - margin), size)));
}

/// Every recursion (statements, blocks, expressions, the tokenizer) checks here, so a stack that is too small for the
/// limits (`-limit.memory=1M` with deep nesting) gives an error instead of aborting the program.
pub fn stack_check() -> Result<(), String> {
    let (floor, size) = FLOOR.with(|f| f.get());
    if floor != 0 && stack_addr() < floor {
        return Err(format!("nested too deeply for the {} stack (raise it with -limit.memory=, e.g. -limit.memory=64M)", show_size(size)));
    }
    Ok(())
}

fn show_size(n: usize) -> String {
    if n % (1 << 20) == 0 {
        format!("{} MB", n >> 20)
    } else {
        format!("{} KB", n >> 10)
    }
}

/// End of a variable name that starts at `s`: name characters, where a `.` only belongs to the name when a name
/// character follows it (`$a.b`, `$a.0`); a name never starts with one. So `$a.= 'x'` is `$a .= 'x'` and `$a.'x'` is `$a . 'x'`.
pub fn var_name_end(c: &[char], s: usize) -> usize {
    let mut i = s;
    while i < c.len() && is_ident(c[i]) {
        if c[i] == '.' && (i == s || !c.get(i + 1).is_some_and(|&n| is_ident(n) && n != '.')) {
            break;
        }
        i += 1;
    }
    i
}

/// Counts how deep `tokenize` currently recurses (nested `[...]` and `name(...)` arguments).
struct Nest;
impl Nest {
    fn enter() -> Result<Nest, String> {
        stack_check()?;
        let n = NEST.with(|d| {
            d.set(d.get() + 1);
            d.get()
        });
        let guard = Nest; // dropped on every exit path, restoring the counter
        if n > expr_limit() {
            return Err(too_deep());
        }
        Ok(guard)
    }
}
impl Drop for Nest {
    fn drop(&mut self) {
        NEST.with(|d| d.set(d.get() - 1));
    }
}

pub fn obj(items: Vec<(&str, Value)>) -> Value {
    Value::Object(std::sync::Arc::new(
        items.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    ))
}

/// Position data of the enclosing `{{ }}` tag, copied onto method tokens.
#[derive(Clone)]
pub struct TagInfo {
    pub tag: String,
    pub line: usize,
    pub length: usize,
    pub start: usize,
    pub end: usize,
}

pub fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.' || c == '\\'
}

/// A whole name (of a method, or a part of a marker): starts with a letter, `_` or `\`, holds only name characters,
/// every `.` is followed by a name character (as in a variable name), and it does not end with `\`. So `foo`, `a.b`
/// and `\Ns\f` are names, but `1`, `.`, `a.` and `a\` are not.
pub fn is_name(c: &[char]) -> bool {
    match (c.first(), c.last()) {
        (Some(&f), Some(&l)) => {
            (f.is_alphabetic() || f == '_' || f == '\\')
                && l != '\\'
                && var_name_end(c, 0) == c.len()
        }
        _ => false,
    }
}

/// Reads digits of `radix` from `i`, where a `_` may only stand between two digits (`1_000`), as in PHP. Returns
/// where the digits end, or an error for a misplaced `_` (`1_`, `1__0`, `1_.5`); `s` is where the number starts.
fn digits(c: &[char], s: usize, mut i: usize, radix: u32) -> Result<usize, String> {
    let start = i;
    while i < c.len() {
        if c[i].is_digit(radix) {
            i += 1;
        } else if c[i] == '_' && i > start && c.get(i + 1).is_some_and(|n| n.is_digit(radix)) {
            i += 2;
        } else {
            break;
        }
    }
    if c.get(i) == Some(&'_') {
        let mut e = i;
        while e < c.len() && (c[e].is_alphanumeric() || c[e] == '_' || c[e] == '.') {
            e += 1;
        }
        let text: String = c[s..e].iter().collect();
        return Err(format!(
            "bad number '{text}': a _ may only stand between two digits, as in 1_000"
        ));
    }
    Ok(i)
}

/// Index of the bracket closing the one at `open`, ignoring quoted text.
pub fn find_close(c: &[char], open: usize) -> Option<usize> {
    let (o, cl) = match c[open] {
        '(' => ('(', ')'),
        '[' => ('[', ']'),
        '{' => ('{', '}'),
        _ => return None,
    };
    let mut depth = 0;
    let mut i = open;
    while i < c.len() {
        match c[i] {
            '\'' | '"' => i = skip_quote(c, i)?,
            x if x == o => depth += 1,
            x if x == cl => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Index of the closing quote for the quote at `i`.
fn skip_quote(c: &[char], i: usize) -> Option<usize> {
    let q = c[i];
    let mut j = i + 1;
    while j < c.len() {
        if c[j] == '\\' {
            j += 2;
            continue;
        }
        if c[j] == q {
            return Some(j);
        }
        j += 1;
    }
    None
}

/// Split on top-level commas (not inside quotes or brackets). Slices are kept raw.
/// One trailing comma is allowed, as in PHP (`f(1, 2,)`); an empty argument anywhere else (`f(1,,2)`, `f(,1)`)
/// is an error instead of being dropped without a word.
pub fn split_args(c: &[char]) -> Result<Vec<String>, String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            ',' => {
                out.push(std::mem::take(&mut cur));
                i += 1;
                continue;
            }
            '\'' | '"' => {
                let e = skip_quote(c, i).unwrap_or(c.len() - 1);
                cur.extend(&c[i..=e]);
                i = e + 1;
                continue;
            }
            '(' | '[' | '{' => {
                let e = find_close(c, i).unwrap_or(c.len() - 1);
                cur.extend(&c[i..=e]);
                i = e + 1;
                continue;
            }
            x => cur.push(x),
        }
        i += 1;
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur);
    }
    if out.len() > 1 && out.last().is_some_and(|s| s.trim().is_empty()) {
        out.pop();
    } // the trailing comma
    if out.iter().any(|s| s.trim().is_empty()) {
        return Err("empty argument".into());
    }
    Ok(out)
}

/// Words that may stand before a parenthesis without calling a method: `$x as ($y)`, `true (1)`. Without a space
/// in between (`as(1)`) they are still method calls, as before.
pub fn is_keyword(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "as" | "and" | "or" | "xor" | "instanceof" | "true" | "false" | "null"
    )
}

/// `{string, array}` pair. `raw` is stored as given.
pub fn value_of(raw: &str, info: &TagInfo, unknown: bool) -> Result<Value, String> {
    let c: Vec<char> = raw.chars().collect();
    Ok(obj(vec![
        ("string", Value::from(raw)),
        ("array", Value::Array(tokenize(&c, info, unknown)?.into())),
    ]))
}

fn symbol(s: &str) -> Value {
    obj(vec![("type", "symbol".into()), ("value", s.into())])
}

/// The text of a quoted string, its escapes applied, as PHP does. Single quotes: only `\\` and `\'`. Double quotes:
/// `\n \t \r \\ \" \v \e \f \$`, an octal byte `\0`..`\777` (1 to 3 digits), a hex byte `\x41` (1 or 2 digits) and a
/// Unicode character `\u{1F600}`; the bytes of `\x` and octal escapes are read as UTF-8 together (`"\xC3\xA9"` is `é`),
/// and bytes that are not UTF-8 become U+FFFD. Any other backslash stays, as in PHP (`"C:\dir"` is `C:\dir`).
fn unescape(body: &[char], double: bool) -> Result<String, String> {
    let mut out: Vec<u8> = Vec::with_capacity(body.len());
    let push = |out: &mut Vec<u8>, ch: char| {
        let mut b = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
    };
    let mut j = 0;
    while j < body.len() {
        let ch = body[j];
        if ch != '\\' || j + 1 >= body.len() {
            push(&mut out, ch);
            j += 1;
            continue;
        }
        let e = body[j + 1];
        j += 2;
        match e {
            // in single quotes only `\\` and `\'`, as in PHP (`'a\nb'` is a, backslash, n, b)
            '\\' | '\'' if !double => push(&mut out, e),
            _ if !double => {
                push(&mut out, '\\');
                push(&mut out, e);
            }
            'n' => push(&mut out, '\n'),
            't' => push(&mut out, '\t'),
            'r' => push(&mut out, '\r'),
            '\\' | '"' => push(&mut out, e),
            'v' if double => push(&mut out, '\u{0b}'),
            'e' if double => push(&mut out, '\u{1b}'),
            'f' if double => push(&mut out, '\u{0c}'),
            '$' if double => push(&mut out, '$'),
            '0'..='7' if double => {
                // up to 3 octal digits; above \377 the byte wraps, as in PHP (`\400` is `\0`)
                let mut n = e.to_digit(8).expect("octal");
                let mut k = 0;
                while k < 2 && j < body.len() && body[j].is_digit(8) {
                    n = n * 8 + body[j].to_digit(8).expect("octal");
                    j += 1;
                    k += 1;
                }
                out.push((n & 0xff) as u8);
            }
            'x' if double && j < body.len() && body[j].is_ascii_hexdigit() => {
                let mut n = body[j].to_digit(16).expect("hex");
                j += 1;
                if j < body.len() && body[j].is_ascii_hexdigit() {
                    n = n * 16 + body[j].to_digit(16).expect("hex");
                    j += 1;
                }
                out.push(n as u8);
            }
            'u' if double && body.get(j) == Some(&'{') => {
                let close = body[j..]
                    .iter()
                    .position(|&c| c == '}')
                    .map(|p| j + p)
                    .ok_or("unterminated \\u{...} escape: write \\u{41}")?;
                let hex: String = body[j + 1..close].iter().collect();
                let digits = hex.trim_start_matches('0'); // leading zeros are fine, as in PHP (`\u{0041}`)
                let digits = if digits.is_empty() && !hex.is_empty() {
                    "0"
                } else {
                    digits
                };
                let ch = u32::from_str_radix(digits, 16).ok().filter(|_| !digits.is_empty() && digits.len() <= 6 && digits.chars().all(|c| c.is_ascii_hexdigit())).and_then(char::from_u32)
                    .ok_or_else(|| format!("invalid \\u{{{hex}}} escape: not a Unicode character (use \\u{{0}} to \\u{{10FFFF}}, no surrogates)"))?;
                push(&mut out, ch);
                j = close + 1;
            }
            // not an escape: the backslash stays (`\x` without hex digits, `\u` without `{`, `\q`; in single quotes `\$`)
            o => {
                push(&mut out, '\\');
                push(&mut out, o);
            }
        }
    }
    Ok(match String::from_utf8(out) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}

/// The value of the digits `body` (no sign, no `_`) in `radix`: an int, or past int64 a float, as in PHP
/// (`0xFFFFFFFFFFFFFFFF`). `text` is the number as written, for the error.
fn radix_int(body: &str, radix: u32, neg: bool, text: &str) -> Result<Value, String> {
    match i128::from_str_radix(body, radix)
        .ok()
        .map(|n| i64::try_from(if neg { -n } else { n }))
    {
        Some(Ok(n)) => Ok(Value::Int(n)),
        _ => {
            let f = body.chars().fold(0f64, |f, x| {
                f * radix as f64 + x.to_digit(radix).expect("digit") as f64
            });
            if !f.is_finite() {
                return Err(format!(
                    "number too large: '{text}' (the largest is about 1.8e308)"
                ));
            }
            Ok(Value::Float(if neg { -f } else { f }))
        }
    }
}

/// The token of a number read by `radix_int`: `int`, or `float` when it did not fit.
fn int_token(v: Value) -> Value {
    let ty = if matches!(v, Value::Int(_)) {
        "int"
    } else {
        "float"
    };
    obj(vec![
        ("type", ty.into()),
        ("value", v.clone()),
        ("execute", v),
    ])
}

pub fn tokenize(c: &[char], info: &TagInfo, unknown: bool) -> Result<Vec<Value>, String> {
    let _nest = Nest::enter()?;
    let mut out = vec![];
    let mut i = 0;
    let mut prev_value = false;
    let mut ternary = vec![0usize]; // `?` symbols still waiting for their `:`, for each open parenthesis
    let mut parens = 0usize; // grouping parentheses still open
    let mut before_operand = false; // after a cast or a word such as `and`: a value follows, so `.5` is a number
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        let operand = std::mem::take(&mut before_operand);
        // modifiers: `|>name` and `|>name:argument:argument`
        if ch == '|' && c.get(i + 1) == Some(&'>') {
            if !prev_value {
                return Err("missing value before '|>'".into());
            }
            let (token, e) = modifier(c, i, ternary.last().is_some_and(|n| *n > 0), info)?;
            out.push(token);
            i = e;
            prev_value = true;
            continue;
        }
        // strings
        if ch == '\'' || ch == '"' {
            let e = skip_quote(c, i).ok_or("unterminated string")?;
            let raw: String = c[i..=e].iter().collect();
            let exec = unescape(&c[i + 1..e], ch == '"')?;
            out.push(obj(vec![
                ("type", "string".into()),
                ("value", raw.into()),
                ("execute", exec.into()),
                (
                    if ch == '\'' {
                        "is_single_quoted"
                    } else {
                        "is_double_quoted"
                    },
                    true.into(),
                ),
            ]));
            i = e + 1;
            prev_value = true;
            continue;
        }
        // numbers: int64 / float64 decimals, and `0x1F` hex, `0o17` octal and `0b101` binary integers, as in PHP
        let digit_at = |k: usize| c.get(k).is_some_and(|x| x.is_ascii_digit());
        let starts_number = ch.is_ascii_digit()
            || (ch == '-'
                && !prev_value
                && (digit_at(i + 1) || (c.get(i + 1) == Some(&'.') && digit_at(i + 2))))
            || (ch == '.' && digit_at(i + 1) && (!prev_value || operand));
        // `**` goes before a minus sign, as in PHP: `-2 ** 2` is -(2 ** 2), so there the `-` is a symbol of its own
        if starts_number && ch == '-' {
            let next = skip_space(c, number_end(c, i + 1));
            if c.get(next) == Some(&'*') && c.get(next + 1) == Some(&'*') {
                out.push(symbol("-"));
                i += 1;
                continue;
            }
        }
        if starts_number {
            let s = i;
            if c[i] == '-' {
                i += 1;
            }
            let radix = match (c.get(i), c.get(i + 1)) {
                (Some('0'), Some('x' | 'X')) => 16,
                (Some('0'), Some('o' | 'O')) => 8,
                (Some('0'), Some('b' | 'B')) => 2,
                _ => 10,
            };
            if radix != 10 {
                let d = i + 2;
                let e = digits(c, s, d, radix)?;
                // `0x` without digits, or a digit that does not belong (`0b12`, `0x1G`): an error, not a guess
                let mut end = e;
                while end < c.len() && (c[end].is_alphanumeric() || c[end] == '_') {
                    end += 1;
                }
                let text: String = c[s..end].iter().collect();
                if e == d || end > e {
                    return Err(format!("bad number '{text}'"));
                }
                let body: String = c[d..e].iter().filter(|x| **x != '_').collect();
                out.push(int_token(radix_int(&body, radix, c[s] == '-', &text)?));
                i = e;
                prev_value = true;
                continue;
            }
            let int_start = i;
            i = digits(c, s, i, 10)?;
            if c.get(i) == Some(&'.') && c.get(i + 1) == Some(&'_') {
                digits(c, s, i + 1, 10)?;
            } // `1._5`
            let mut float = false;
            if c.get(i) == Some(&'.') && digit_at(i + 1) {
                float = true;
                i = digits(c, s, i + 1, 10)?;
            } else if i > int_start && ends_in_dot(c, i) {
                float = true; // `1.` and `1.e3`
                i += 1;
            }
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                let mut k = i + 1;
                if k < c.len() && (c[k] == '+' || c[k] == '-') {
                    k += 1;
                }
                if digit_at(k) {
                    i = digits(c, s, k, 10)?;
                    float = true;
                }
            }
            let text: String = c[s..i].iter().filter(|x| **x != '_').collect();
            // an int with a leading 0 is octal, as in PHP: `0755` is 493. A float stays decimal (`0755.5`, `09e1`).
            let body: String = c[int_start..i].iter().filter(|x| **x != '_').collect();
            if !float && body.len() > 1 && body.starts_with('0') {
                if body.chars().any(|x| x == '8' || x == '9') {
                    return Err(format!("bad number '{text}': a leading 0 makes it octal (digits 0 to 7); write {} for the decimal number", body.trim_start_matches('0')));
                }
                out.push(int_token(radix_int(&body, 8, c[s] == '-', &text)?));
                prev_value = true;
                continue;
            }
            let (ty, v) = if float {
                (
                    "float",
                    Value::Float(
                        text.parse::<f64>()
                            .map_err(|_| format!("bad float '{text}'"))?,
                    ),
                )
            } else {
                match text.parse::<i64>() {
                    Ok(n) => ("int", Value::Int(n)),
                    Err(_) => (
                        "float",
                        Value::Float(
                            text.parse::<f64>()
                                .map_err(|_| format!("bad number '{text}'"))?,
                        ),
                    ),
                }
            };
            // `1e400` reads as infinity, which JSON can only write as null: the number would be lost without a word
            if let Value::Float(f) = &v {
                if !f.is_finite() {
                    return Err(format!(
                        "number too large: '{text}' (the largest is about 1.8e308)"
                    ));
                }
            }
            out.push(obj(vec![
                ("type", ty.into()),
                ("value", v.clone()),
                ("execute", v),
            ]));
            prev_value = true;
            continue;
        }
        // variables
        if ch == '$' {
            let s = i + 1;
            i = var_name_end(c, s);
            if i == s {
                return Err("empty variable name".into());
            }
            let name: String = c[s..i].iter().collect();
            out.push(obj(vec![
                ("type", "variable".into()),
                ("value", format!("${name}").into()),
                ("name", name.into()),
            ]));
            prev_value = true;
            continue;
        }
        // identifiers: method / boolean / null / bare word
        if ch.is_alphabetic() || ch == '_' || ch == '\\' {
            let s = i;
            // the same rule as a variable name: a `.` belongs to the word only when a name character follows it,
            // so `a. 1` is the word `a`, the symbol `.` and `1` (not the word `a.`)
            i = var_name_end(c, s);
            let word: String = c[s..i].iter().collect();
            // spaces may come before the `(` of a method call (`foo (1)`), except after a keyword (`as ($x)`)
            let mut open = i;
            while c.get(open).is_some_and(|x| x.is_whitespace()) {
                open += 1;
            }
            if c.get(open) == Some(&'(') && (open == i || !is_keyword(&word)) {
                i = open;
                let e = find_close(c, i).ok_or_else(|| format!("unclosed '(' after {word}"))?;
                let args = split_args(&c[i + 1..e]).map_err(|e| format!("{e} in {word}(...)"))?;
                let mut argument = vec![];
                for a in args {
                    argument.push(value_of(&a, info, true)?);
                }
                let mut items = vec![
                    ("type", Value::from("method")),
                    (
                        "method",
                        obj(vec![
                            ("name", word.into()),
                            ("argument", Value::Array(argument.into())),
                        ]),
                    ),
                ];
                if unknown {
                    items.push(("tag", "".into()));
                    items.push(("line", "unknown".into()));
                    items.push(("length", "unknown".into()));
                    items.push(("column", obj(vec![("start", 0.into()), ("end", 0.into())])));
                } else {
                    items.push(("tag", info.tag.clone().into()));
                    items.push(("line", (info.line as i64).into()));
                    items.push(("length", (info.length as i64).into()));
                    items.push((
                        "column",
                        obj(vec![
                            ("start", (info.start as i64).into()),
                            ("end", (info.end as i64).into()),
                        ]),
                    ));
                }
                out.push(obj(items));
                i = e + 1;
            } else {
                before_operand = is_operator_word(&c[s..i]);
                match word.to_lowercase().as_str() {
                    "true" => out.push(obj(vec![
                        ("type", "boolean".into()),
                        ("value", true.into()),
                        ("execute", true.into()),
                    ])),
                    "false" => out.push(obj(vec![
                        ("type", "boolean".into()),
                        ("value", false.into()),
                        ("execute", false.into()),
                    ])),
                    "null" => out.push(obj(vec![
                        ("type", "null".into()),
                        ("value", Value::Null),
                        ("execute", Value::Null),
                    ])),
                    _ => out.push(obj(vec![
                        ("type", "string".into()),
                        ("value", word.clone().into()),
                        ("execute", word.into()),
                        ("is_raw", true.into()),
                    ])),
                }
            }
            prev_value = true;
            continue;
        }
        // array literal
        if ch == '[' {
            let e = find_close(c, i).ok_or("unclosed '['")?;
            let raw: String = c[i..=e].iter().collect();
            let mut inner = vec![symbol("[")];
            // `false`, not `unknown`: methods inside an array literal carry the tag's position, even in an argument, as the
            // reference output (Input/Json/Example.json) has it
            inner.extend(tokenize(&c[i + 1..e], info, false)?);
            inner.push(symbol("]"));
            out.push(obj(vec![
                ("type", "array".into()),
                ("string", raw.into()),
                ("array", Value::Array(inner.into())),
            ]));
            i = e + 1;
            prev_value = true;
            continue;
        }
        // symbols
        let rest: String = c[i..c.len().min(i + 3)].iter().collect();
        let sym = [
            "===", "!==", "<=>", "??=", "**=", "<<=", ">>=", "?->", "...",
        ]
        .iter()
        .find(|s| rest.starts_with(**s))
        .copied()
        .or_else(|| {
            [
                "=>", "==", "!=", "<>", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "**", "*=",
                "/=", "%=", ".=", "&=", "|=", "^=", "??", "->", "::", "<<", ">>",
            ]
            .iter()
            .find(|s| rest.starts_with(**s))
            .copied()
        });
        let s: String = match sym {
            Some(s) => s.to_string(),
            None => ch.to_string(),
        };
        i += s.chars().count();
        prev_value = match s.as_str() {
            ")" => true,
            // after a value it is `$a++`, still a value: the `-` in `$a++ -1` subtracts
            "++" | "--" => prev_value,
            _ => false,
        };
        // a `[` and its `]` were read as an array above, so a `]` here has no `[`
        match s.as_str() {
            "(" => parens += 1,
            ")" if parens == 0 => return Err("')' without '('".into()),
            ")" => {
                parens -= 1;
                before_operand = ends_in_cast_type(&out);
            }
            "]" => return Err("']' without '['".into()),
            _ => {}
        }
        match s.as_str() {
            "(" | "{" => ternary.push(0),
            ")" | "}" => {
                if ternary.len() > 1 {
                    ternary.pop();
                }
            }
            "?" => {
                if let Some(n) = ternary.last_mut() {
                    *n += 1;
                }
            }
            ":" => {
                if let Some(n) = ternary.last_mut() {
                    *n = n.saturating_sub(1);
                }
            }
            _ => {}
        }
        out.push(symbol(&s));
    }
    if parens > 0 {
        return Err("unclosed '('".into());
    }
    Ok(out)
}

/// Whether the `.` at `dot`, after the digits of an int, belongs to the number, as in PHP: `1.` is 1.0 and `1.e3` is
/// 1000.0. Not before a value: `1.'a'`, `1. $a` and `1..5` (errors in PHP) join two texts. In `1. . 2` the first dot
/// belongs to the number and the second joins.
fn ends_in_dot(c: &[char], dot: usize) -> bool {
    if c.get(dot) != Some(&'.') {
        return false;
    }
    if matches!(c.get(dot + 1), Some('e' | 'E')) {
        let sign = usize::from(matches!(c.get(dot + 2), Some('+' | '-')));
        if c.get(dot + 2 + sign).is_some_and(|x| x.is_ascii_digit()) {
            return true;
        }
    }
    let next = skip_space(c, dot + 1);
    match c.get(next) {
        Some('\'' | '"' | '$' | '(' | '[') => false,
        Some('.') => !c.get(next + 1).is_some_and(|x| x.is_ascii_digit()),
        Some('!') => c.get(next + 1) == Some(&'='),
        Some(&x) if is_ident(x) => is_operator_word(&c[next..var_name_end(c, next)]),
        _ => true,
    }
}

/// Whether `out` ends in `(` and a cast type, so that the `)` after it makes a cast: `(int)`.
fn ends_in_cast_type(out: &[Value]) -> bool {
    let [.., open, word] = out else {
        return false;
    };
    let text = |t: &Value, kind: &str| {
        (t.get_path(&["type"]).and_then(|v| v.as_str()) == Some(kind))
            .then(|| t.get_path(&["value"]).and_then(|v| v.as_str()))
            .flatten()
            .map(str::to_lowercase)
    };
    // a quoted `('int')` keeps its quotes in `value`, so it is not a type name
    text(open, "symbol").is_some_and(|s| s == "(")
        && text(word, "string").is_some_and(|w| is_cast_type(&w))
}

fn skip_space(c: &[char], mut i: usize) -> usize {
    while c.get(i).is_some_and(|x| x.is_whitespace()) {
        i += 1;
    }
    i
}

/// The modifier whose `|>` is at `at`, and where it ends. An argument is one value (`value_end`), so in
/// `$a|>f:1 + 2` the `+ 2` is added to the result; `$a|>f:(1 + 2)` passes 3. Inside a ternary (`in_ternary`) a `:`
/// after a space is the ternary's own: `$x ? $a|>f:1 : 2`.
fn modifier(
    c: &[char],
    at: usize,
    in_ternary: bool,
    info: &TagInfo,
) -> Result<(Value, usize), String> {
    let s = skip_space(c, at + 2);
    let mut i = var_name_end(c, s);
    if !is_name(&c[s..i]) {
        return Err("missing modifier name after '|>'".into());
    }
    let name: String = c[s..i].iter().collect();
    if c.get(i) == Some(&'(') {
        return Err(format!(
            "modifier {name} takes its arguments after a ':', as in |>{name}:1"
        ));
    }
    let mut argument = vec![];
    loop {
        let colon = skip_space(c, i);
        if c.get(colon) != Some(&':') || (in_ternary && colon > i) {
            break;
        }
        let start = skip_space(c, colon + 1);
        let end = value_end(c, start)?;
        if end == start {
            return Err(format!("missing argument after ':' in |>{name}"));
        }
        let raw: String = c[start..end].iter().collect();
        argument.push(value_of(&raw, info, true)?);
        i = end;
    }
    let raw: String = c[at..i].iter().collect();
    Ok((
        obj(vec![
            ("type", "modifier".into()),
            ("string", raw.into()),
            (
                "modifier",
                obj(vec![
                    ("name", name.into()),
                    ("argument", Value::Array(argument.into())),
                ]),
            ),
        ]),
        i,
    ))
}

/// Where the one value that starts at `s` ends: a string, number, variable, word, method call, `[...]` or `(...)`, with
/// any `!`, `-` or `(cast)` before it and `[index]`, `->name`, `?->name` or `::name` after it. Returns `s` when there is none.
fn value_end(c: &[char], s: usize) -> Result<usize, String> {
    let close = |open: usize| {
        find_close(c, open)
            .map(|e| e + 1)
            .ok_or_else(|| format!("unclosed '{}'", c[open]))
    };
    // a word, and the arguments when it is a method call (the same rule as in `tokenize`)
    let word = |s: usize| {
        let e = var_name_end(c, s);
        let open = skip_space(c, e);
        let keyword = is_keyword(&c[s..e].iter().collect::<String>());
        if e > s && c.get(open) == Some(&'(') && (open == e || !keyword) {
            close(open)
        } else {
            Ok(e)
        }
    };
    let mut i = s;
    loop {
        match c.get(i) {
            Some('!' | '-') => i = skip_space(c, i + 1),
            Some('(') => {
                let e = close(i)?;
                let next = skip_space(c, e);
                let inner = c[i + 1..e - 1]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_lowercase();
                let is_word = !inner.is_empty() && inner.chars().all(char::is_alphabetic);
                // before a `$` any word is a cast, as in a tag; before another value only a PHP type is: `(x) - 1` is not
                let casts = match c.get(next) {
                    Some('$') => is_word,
                    Some('\'' | '"' | '(' | '[' | '!' | '-' | '.') => {
                        is_cast_type(&inner)
                            && (c[next] != '.'
                                || c.get(next + 1).is_some_and(|n| n.is_ascii_digit()))
                    }
                    Some(x) if x.is_alphanumeric() || matches!(x, '_' | '\\') => {
                        is_cast_type(&inner) && !is_operator_word(&c[next..var_name_end(c, next)])
                    }
                    _ => false,
                };
                if casts {
                    i = next;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    let mut e = match c.get(i) {
        Some('\'' | '"') => skip_quote(c, i).ok_or("unterminated string")? + 1,
        Some('(' | '[') => close(i)?,
        Some('$') => var_name_end(c, i + 1).max(i + 1),
        Some(x)
            if x.is_ascii_digit()
                || (*x == '.' && c.get(i + 1).is_some_and(|n| n.is_ascii_digit())) =>
        {
            number_end(c, i)
        }
        Some(x) if x.is_alphabetic() || *x == '_' || *x == '\\' => word(i)?,
        _ => return Ok(s),
    };
    loop {
        let arrow = e + usize::from(c.get(e) == Some(&'?') && c.get(e + 1) == Some(&'-')); // the `->` of `?->`
        let two = (c.get(arrow), c.get(arrow + 1));
        if two.0 == Some(&'[') {
            e = close(e)?;
        } else if matches!(two, (Some('-'), Some('>')) | (Some(':'), Some(':'))) {
            let from = arrow + 2 + usize::from(c.get(arrow + 2) == Some(&'$'));
            let end = word(from)?;
            if end == from {
                return Ok(e);
            }
            e = end;
        } else {
            return Ok(e);
        }
    }
}

/// The type names PHP casts to.
fn is_cast_type(word: &str) -> bool {
    matches!(
        word,
        "int"
            | "integer"
            | "float"
            | "double"
            | "string"
            | "bool"
            | "boolean"
            | "array"
            | "object"
            | "binary"
    )
}

/// Words that stand between two values: `(int) as $x` is not a cast of `as`.
fn is_operator_word(word: &[char]) -> bool {
    matches!(
        word.iter().collect::<String>().to_lowercase().as_str(),
        "as" | "and" | "or" | "xor" | "instanceof"
    )
}

/// Where the number at `s` ends, letters and `_` that do not belong to it included: `tokenize` reports those.
fn number_end(c: &[char], s: usize) -> usize {
    let decimal = !(c[s] == '0' && matches!(c.get(s + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B')));
    let digit = |k: usize| c.get(k).is_some_and(|x| x.is_ascii_digit());
    let mut i = s;
    let mut whole = decimal; // only digits so far
    while i < c.len() {
        let sign = decimal && i > s && matches!(c[i], '+' | '-') && matches!(c[i - 1], 'e' | 'E');
        let last_dot = whole && c[i] == '.' && ends_in_dot(c, i);
        whole = whole && (c[i].is_ascii_digit() || c[i] == '_');
        if c[i].is_alphanumeric()
            || c[i] == '_'
            || ((c[i] == '.' || sign) && digit(i + 1))
            || last_dot
        {
            i += 1;
        } else {
            break;
        }
    }
    i
}

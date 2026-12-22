//! Minimal JSON reader: `-data` files and compiled `.json` inputs.
use raxon_tokenize::Value;

/// Deepest nesting of arrays and objects a JSON document may have. Each level is a nested call, so without a cap a
/// file like `[[[[...` (a few hundred thousand levels) overflows the stack and aborts the program.
pub const MAX_JSON_DEPTH: usize = 1000;

pub fn parse(s: &str) -> Result<Value, String> {
    let c: Vec<char> = s.chars().collect();
    let mut p = 0;
    let v = value(&c, &mut p, 0)?;
    ws(&c, &mut p);
    if p != c.len() {
        return Err(format!("trailing data at {p}"));
    }
    Ok(v)
}

/// JSON whitespace only: space, tab, newline, carriage return.
fn ws(c: &[char], p: &mut usize) {
    while *p < c.len() && matches!(c[*p], ' ' | '\t' | '\n' | '\r') {
        *p += 1;
    }
}

fn value(c: &[char], p: &mut usize, depth: usize) -> Result<Value, String> {
    ws(c, p);
    let ch = *c.get(*p).ok_or("unexpected end")?;
    if (ch == '{' || ch == '[') && depth >= MAX_JSON_DEPTH {
        return Err(format!("nested deeper than {MAX_JSON_DEPTH} levels at {p}"));
    }
    if ch == '{' || ch == '[' {
        raxon_tokenize::expr::stack_check()?;
    } // a compiled .json read by `require` on a small stack
    match ch {
        '{' => {
            *p += 1;
            let mut items: Vec<(String, Value)> = vec![];
            // a repeated key replaces the earlier value, as JSON readers do (PHP, JavaScript), instead of keeping both
            let mut seen: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            ws(c, p);
            if c.get(*p) == Some(&'}') {
                *p += 1;
                return Ok(Value::Object(items.into()));
            }
            loop {
                ws(c, p);
                let k = string(c, p)?;
                ws(c, p);
                if c.get(*p) != Some(&':') {
                    return Err(format!("expected ':' at {p}"));
                }
                *p += 1;
                let v = value(c, p, depth + 1)?;
                match seen.get(&k) {
                    Some(&i) => items[i].1 = v,
                    None => {
                        seen.insert(k.clone(), items.len());
                        items.push((k, v));
                    }
                }
                ws(c, p);
                match c.get(*p) {
                    Some(',') => *p += 1,
                    Some('}') => {
                        *p += 1;
                        break;
                    }
                    _ => return Err(format!("expected ',' or '}}' at {p}")),
                }
            }
            Ok(Value::Object(items.into()))
        }
        '[' => {
            *p += 1;
            let mut items = vec![];
            ws(c, p);
            if c.get(*p) == Some(&']') {
                *p += 1;
                return Ok(Value::Array(items.into()));
            }
            loop {
                items.push(value(c, p, depth + 1)?);
                ws(c, p);
                match c.get(*p) {
                    Some(',') => *p += 1,
                    Some(']') => {
                        *p += 1;
                        break;
                    }
                    _ => return Err(format!("expected ',' or ']' at {p}")),
                }
            }
            Ok(Value::Array(items.into()))
        }
        '"' => Ok(Value::from(string(c, p)?)),
        _ => {
            let start = *p;
            while *p < c.len() && !",]}: \n\r\t".contains(c[*p]) {
                *p += 1;
            }
            let w: String = c[start..*p].iter().collect();
            match w.as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                "null" => Ok(Value::Null),
                _ if is_number(&w) => w
                    .parse::<i64>()
                    .map(Value::Int)
                    .or_else(|_| w.parse::<f64>().map(Value::Float))
                    .map_err(|_| format!("bad token '{w}' at {start}")),
                // nothing where a value belongs: `[1,]`, `{"a":}`, `[,1]`
                "" => Err(format!("expected a value at {start}")),
                _ => Err(format!("bad token '{w}' at {start}")),
            }
        }
    }
}

/// The JSON number grammar: `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`.
/// Rust's own parsers also take `+5`, `01`, `.5`, `inf` and `NaN`, which are not JSON.
fn is_number(w: &str) -> bool {
    let b = w.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    if b.get(i) == Some(&b'-') {
        i += 1;
    }
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

/// Four hex digits after `\u`.
fn hex4(c: &[char], p: &mut usize) -> Result<u32, String> {
    let h = c.get(*p..*p + 4).ok_or("bad \\u escape")?;
    if !h.iter().all(char::is_ascii_hexdigit) {
        return Err(format!("bad \\u escape at {p}"));
    }
    *p += 4;
    Ok(h.iter().fold(0, |n, d| n * 16 + d.to_digit(16).unwrap()))
}

fn string(c: &[char], p: &mut usize) -> Result<String, String> {
    if c.get(*p) != Some(&'"') {
        return Err(format!("expected string at {p}"));
    }
    *p += 1;
    let mut s = String::new();
    loop {
        let ch = *c.get(*p).ok_or("unterminated string")?;
        *p += 1;
        match ch {
            '"' => return Ok(s),
            '\\' => {
                let e = *c.get(*p).ok_or("bad escape")?;
                *p += 1;
                match e {
                    'n' => s.push('\n'),
                    't' => s.push('\t'),
                    'r' => s.push('\r'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    '"' | '\\' | '/' => s.push(e),
                    'u' => {
                        let n = hex4(c, p)?;
                        // a character above U+FFFF is written as two escapes, a surrogate pair: "\ud83d\ude00"
                        let n = if (0xD800..0xDC00).contains(&n)
                            && c.get(*p) == Some(&'\\')
                            && c.get(*p + 1) == Some(&'u')
                        {
                            let mut q = *p + 2;
                            match hex4(c, &mut q)? {
                                lo @ 0xDC00..=0xDFFF => {
                                    *p = q;
                                    0x10000 + ((n - 0xD800) << 10) + (lo - 0xDC00)
                                }
                                _ => n,
                            }
                        } else {
                            n
                        };
                        s.push(char::from_u32(n).unwrap_or('\u{fffd}')); // a lone surrogate becomes U+FFFD
                    }
                    o => return Err(format!("bad escape '\\{o}' at {}", *p - 2)),
                }
            }
            o if (o as u32) < 0x20 => {
                return Err(format!(
                    "control character in string at {} (write it as an escape such as \\n)",
                    *p - 1
                ))
            }
            o => s.push(o),
        }
    }
}

//! Runs compiled `.rax` JSON (or `.rax` source). User functions live in their own `.rax` files:
//! calling `name(...)` loads `<dir>/name.rax`, which holds one `function($a, $b = 1): mixed { ... }`, as code without tags.
use crate::json;
use crate::source::{compile_function_here, compile_here as compile, rename_limits};
use raxon_data::{Data, Value};
use raxon_tokenize::expr::{
    expr_limit, guard_stack, set_expr_limit, stack_check, too_deep, MAX_EXPR_DEPTH,
};
use raxon_tokenize::parser::is_function_file;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ---------------------------------------------------------------- expressions

#[derive(Debug, Clone)]
pub enum Expr {
    Lit(Value),
    Var(String),
    Call(String, Vec<Expr>),
    /// `$a[$k]`: the item, or null when there is none.
    Item(Box<Expr>, Box<Expr>),
    Array(Vec<(Option<Expr>, Expr)>),
    Unary(String, Box<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
}

fn ty(v: &Value) -> &str {
    v.get_path(&["type"]).and_then(|x| x.as_str()).unwrap_or("")
}
fn sval(v: &Value) -> &str {
    v.get_path(&["value"])
        .and_then(|x| x.as_str())
        .unwrap_or("")
}
fn is_sym(v: &Value, s: &str) -> bool {
    ty(v) == "symbol" && sval(v) == s
}
fn tokens(v: &Value) -> &[Value] {
    match v.get_path(&["array"]) {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}
fn describe(v: &Value) -> String {
    match v.get_path(&["value"]) {
        Some(Value::String(s)) => s.to_string(),
        Some(o) => o.to_json(false),
        None => ty(v).to_string(),
    }
}

fn prec(op: &str) -> Option<u8> {
    Some(match op {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "==" | "!=" | "<>" | "===" | "!==" | "<=>" => 7,
        "<" | ">" | "<=" | ">=" => 8,
        // as PHP 8: `+` and `-` bind tighter than `<<`, and that tighter than `.`, so `'a' . 1 + 2` is `a3`
        "." => 9,
        "<<" | ">>" => 10,
        "+" | "-" => 11,
        "*" | "/" | "%" => 12,
        _ => return None,
    })
}

struct P<'a> {
    t: &'a [Value],
    i: usize,
    depth: usize,
}

pub fn parse_expr(toks: &[Value]) -> Result<Expr, String> {
    parse_expr_at(toks, 0)
}

/// `depth` is the nesting of the enclosing expressions (call arguments and array items start a new level).
fn parse_expr_at(toks: &[Value], depth: usize) -> Result<Expr, String> {
    let mut p = P {
        t: toks,
        i: 0,
        depth,
    };
    let e = p.ternary()?;
    if p.i < toks.len() {
        // `{{function name($a)}}`, as in PHP: rax names a function by its file
        if p.i == 1
            && ty(&toks[0]) == "string"
            && sval(&toks[0]) == "function"
            && ty(&toks[1]) == "method"
        {
            return Err("a function has no name in its tag: write function($a, $b): string { ... } in its own file, name.rax, and the file name is the function's name".into());
        }
        return Err(format!(
            "unexpected '{}' in expression",
            describe(&toks[p.i])
        ));
    }
    Ok(e)
}

impl<'a> P<'a> {
    /// Run `f` one level deeper; the tree depth (and so the evaluation recursion) stays within the expression limit.
    fn nest<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        stack_check()?;
        if self.depth + 1 > expr_limit() {
            return Err(too_deep());
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }
    fn peek_sym(&self) -> Option<&'a str> {
        let t: &'a [Value] = self.t;
        t.get(self.i).filter(|v| ty(v) == "symbol").map(|v| sval(v))
    }
    fn ternary(&mut self) -> Result<Expr, String> {
        let c = self.bin(1)?;
        if self.peek_sym() == Some("?") {
            self.i += 1;
            // `a ?: b`, as PHP: `a` when it is true, otherwise `b` (`a` is evaluated once); `? :` with a space too
            if self.peek_sym() == Some(":") {
                self.i += 1;
                let b = self.nest(|p| p.ternary())?;
                return Ok(Expr::Bin("?:".into(), Box::new(c), Box::new(b)));
            }
            let a = self.nest(|p| p.ternary())?;
            if self.peek_sym() != Some(":") {
                return Err("expected ':' in ternary".into());
            }
            self.i += 1;
            let b = self.nest(|p| p.ternary())?;
            return Ok(Expr::Ternary(Box::new(c), Box::new(a), Box::new(b)));
        }
        Ok(c)
    }
    fn bin(&mut self, min: u8) -> Result<Expr, String> {
        let mut lhs = self.unary()?;
        let mut chain = 0;
        while let Some(op) = self.peek_sym() {
            let Some(p) = prec(op) else { break };
            if p < min {
                break;
            }
            self.i += 1;
            chain += 1; // a left-leaning chain `a + b + c ...` is a tree as deep as it is long
            if self.depth + chain > expr_limit() {
                return Err(too_deep());
            }
            let rhs = self.nest(|s| if op == "??" { s.bin(p) } else { s.bin(p + 1) })?;
            lhs = Expr::Bin(op.to_string(), Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        // cast: (int) (float) (string) (bool) (array)
        if let (Some(a), Some(b), Some(c)) = (
            self.t.get(self.i),
            self.t.get(self.i + 1),
            self.t.get(self.i + 2),
        ) {
            if is_sym(a, "(")
                && ty(b) == "string"
                && is_sym(c, ")")
                && matches!(
                    sval(b).to_ascii_lowercase().as_str(),
                    "int"
                        | "integer"
                        | "float"
                        | "double"
                        | "string"
                        | "bool"
                        | "boolean"
                        | "array"
                        | "object"
                )
            {
                let cast = format!("({})", sval(b));
                self.i += 3;
                let e = self.nest(|p| p.unary())?;
                return Ok(Expr::Unary(cast, Box::new(e)));
            }
        }
        if let Some(op @ ("!" | "-" | "+" | "~")) = self.peek_sym() {
            self.i += 1;
            let e = self.nest(|p| p.unary())?;
            return Ok(Expr::Unary(op.to_string(), Box::new(e)));
        }
        self.power()
    }
    /// `a ** b`, as PHP: it binds tighter than the unary operators on its left (`-2 ** 2` is -4, `(int) '2.5' ** 2` is
    /// 6) and groups to the right (`2 ** 3 ** 2` is 2 ** 9); the exponent may have a sign (`2 ** -1`).
    fn power(&mut self) -> Result<Expr, String> {
        let literal = self
            .t
            .get(self.i)
            .is_some_and(|t| matches!(ty(t), "int" | "float"));
        let base = self.primary()?;
        if self.peek_sym() == Some("**") {
            self.i += 1;
            let exp = self.nest(|p| p.unary())?;
            // the tokenizer reads `-2` as one number; PHP's `-2 ** 2` is `-(2 ** 2)`, so the sign goes outside
            let negative = match &base {
                Expr::Lit(Value::Int(i)) if literal && *i < 0 => Some(
                    i.checked_neg()
                        .map_or(Value::Float(-(*i as f64)), Value::Int),
                ),
                Expr::Lit(Value::Float(f)) if literal && f.is_sign_negative() => {
                    Some(Value::Float(-f))
                }
                _ => None,
            };
            if let Some(n) = negative {
                let pow = Expr::Bin("**".into(), Box::new(Expr::Lit(n)), Box::new(exp));
                return Ok(Expr::Unary("-".into(), Box::new(pow)));
            }
            return Ok(Expr::Bin("**".into(), Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }
    /// A value with the `[key]` and the modifiers after it: `$a|>f:1` calls `f($a, 1)`, and `$a|>f|>g` calls `g(f($a))`. They belong to
    /// the one value before them, so `-$a|>f` is `-(f($a))` and `1 + $a|>f` is `1 + f($a)`.
    fn primary(&mut self) -> Result<Expr, String> {
        let mut e = self.value()?;
        let mut chain = 0;
        while let Some(t) = self
            .t
            .get(self.i)
            .filter(|t| matches!(ty(t), "modifier" | "array"))
        {
            self.i += 1;
            chain += 1; // a chain of them is a tree as deep as it is long
            if self.depth + chain > expr_limit() {
                return Err(too_deep());
            }
            if ty(t) == "array" {
                e = Expr::Item(Box::new(e), Box::new(parse_key(t, self.depth + 1)?));
                continue;
            }
            let name = t
                .get_path(&["modifier", "name"])
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let mut args = vec![e];
            if let Some(Value::Array(a)) = t.get_path(&["modifier", "argument"]) {
                for arg in a.iter() {
                    args.push(parse_expr_at(tokens(arg), self.depth + 1)?);
                }
            }
            e = Expr::Call(name, args);
        }
        Ok(e)
    }
    fn value(&mut self) -> Result<Expr, String> {
        let t = self.t.get(self.i).ok_or("unexpected end of expression")?;
        self.i += 1;
        let lit = |k: &str| t.get_path(&[k]).cloned().unwrap_or(Value::Null);
        match ty(t) {
            "string" => Ok(Expr::Lit(lit("execute"))),
            "int" | "float" | "boolean" => Ok(Expr::Lit(lit("value"))),
            "null" => Ok(Expr::Lit(Value::Null)),
            "variable" => Ok(Expr::Var(
                t.get_path(&["name"])
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            )),
            "method" => {
                let name = t
                    .get_path(&["method", "name"])
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut args = vec![];
                if let Some(Value::Array(a)) = t.get_path(&["method", "argument"]) {
                    for arg in a.iter() {
                        args.push(parse_expr_at(tokens(arg), self.depth + 1)?);
                    }
                }
                Ok(Expr::Call(name, args))
            }
            "array" => parse_array(tokens(t), self.depth + 1),
            "symbol" if sval(t) == "(" => {
                let e = self.nest(|p| p.ternary())?;
                if self.peek_sym() != Some(")") {
                    return Err("expected ')'".into());
                }
                self.i += 1;
                Ok(e)
            }
            _ => Err(format!("unexpected '{}' in expression", describe(t))),
        }
    }
}

/// The key in `[key]` after a value or a variable.
fn parse_key(t: &Value, level: usize) -> Result<Expr, String> {
    let toks = tokens(t);
    if toks.len() < 2 {
        return Err("bad array".into());
    }
    if toks.len() == 2 {
        return Err(APPEND_ONLY.into());
    }
    parse_expr_at(&toks[1..toks.len() - 1], level)
}

const APPEND_ONLY: &str = "[] has no key: it can only append, as in {{$r[] = value}}";

fn parse_array(toks: &[Value], level: usize) -> Result<Expr, String> {
    stack_check()?;
    if level > expr_limit() {
        return Err(too_deep());
    }
    if toks.len() < 2 {
        return Err("bad array".into());
    }
    let inner = &toks[1..toks.len() - 1];
    let mut parts: Vec<&[Value]> = vec![];
    let (mut depth, mut start) = (0i32, 0usize);
    for (i, t) in inner.iter().enumerate() {
        if is_sym(t, "(") {
            depth += 1;
        } else if is_sym(t, ")") {
            depth -= 1;
        } else if is_sym(t, ",") && depth == 0 {
            parts.push(&inner[start..i]);
            start = i + 1;
        }
    }
    parts.push(&inner[start..]);
    let mut items = vec![];
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        let (mut d, mut arrow) = (0i32, None);
        for (i, t) in part.iter().enumerate() {
            if is_sym(t, "(") {
                d += 1;
            } else if is_sym(t, ")") {
                d -= 1;
            } else if is_sym(t, "=>") && d == 0 {
                arrow = Some(i);
                break;
            }
        }
        match arrow {
            Some(i) => items.push((
                Some(parse_expr_at(&part[..i], level)?),
                parse_expr_at(&part[i + 1..], level)?,
            )),
            None => items.push((None, parse_expr_at(part, level)?)),
        }
    }
    Ok(Expr::Array(items))
}

// ---------------------------------------------------------------- program tree

#[derive(Debug)]
pub enum Node {
    Text(String),
    /// `is_not`: `Some(true)` for `{{!$a}}`, `Some(false)` for `{{!!$a}}` (both print a boolean), `None` for `{{$a}}`.
    /// `index`: the keys of `{{$a[$k]['x'] = 1}}`, outermost first; empty for a plain variable.
    Var {
        line: usize,
        is_not: Option<bool>,
        op: Option<String>,
        name: String,
        index: Vec<Expr>,
        cast: Option<String>,
        value: Option<Expr>,
    },
    Call {
        line: usize,
        name: String,
        args: Vec<Expr>,
    },
    /// `{{name(args)}} body {{/name}}`: the rendered body is passed to the function as `$content`.
    Block {
        line: usize,
        name: String,
        function: String,
        args: Vec<Expr>,
        body: Vec<Node>,
    },
    Expr {
        line: usize,
        e: Expr,
    },
    /// A value on its own in a code block, such as `f($a);`: its result is not printed, only what a `void` function prints.
    Run {
        line: usize,
        e: Expr,
    },
    Return {
        line: usize,
        e: Option<Expr>,
    },
    /// `{{if}}` with its `{{elseif}}` branches in order (a flat list, so a long chain does not nest), then `{{else}}`.
    If {
        line: usize,
        branches: Vec<(Expr, Vec<Node>)>,
        els: Vec<Node>,
    },
    /// `switch` in a code block: each `case` with its value, or `None` for `default`, in order.
    Switch {
        line: usize,
        value: Expr,
        cases: Vec<(Option<Expr>, Vec<Node>)>,
    },
    While {
        line: usize,
        cond: Expr,
        body: Vec<Node>,
    },
    For {
        line: usize,
        init: Option<Box<Node>>,
        cond: Option<Expr>,
        step: Option<Box<Node>>,
        body: Vec<Node>,
    },
    Foreach {
        line: usize,
        expr: Expr,
        key: Option<String>,
        value: String,
        body: Vec<Node>,
    },
    /// How many loops and `switch` it ends; `continue` goes on with the last of them.
    Break(usize),
    Continue(usize),
    /// The same with a variable for the number; `around` is the highest it may be.
    JumpBy {
        line: usize,
        is_break: bool,
        levels: Expr,
        around: usize,
    },
    Function {
        line: usize,
        def: Arc<FuncDef>,
    },
}

/// The type of an argument or of what a function returns: `string`, `?int`, `int|float`.
#[derive(Debug)]
pub struct Type {
    /// As written, for errors.
    text: String,
    /// The names it allows, in lower case and without aliases; `?int` is `null` and `int`.
    names: Vec<&'static str>,
}

const TYPES: &str =
    "string, int, integer, float, double, bool, boolean, array, object, null, mixed";

impl Type {
    /// Reads the tokens after `function(...)`.
    fn returned(toks: &[Value]) -> Result<Type, String> {
        if toks.is_empty() {
            return Err(format!("a function needs a return type, as in function($a): string {{ ... }} (use {TYPES} or void; ?int for int or null; int|float for either)"));
        }
        if !is_sym(&toks[0], ":") {
            return Err(format!(
                "expected ': type' after function(...), got '{}'",
                describe(&toks[0])
            ));
        }
        Type::parse(&toks[1..], "return")
    }

    /// Reads the tokens of a type. `what` is what it is the type of, for errors: `return` or `argument`.
    fn parse(mut toks: &[Value], what: &str) -> Result<Type, String> {
        let a = if what == "argument" { "an" } else { "a" };
        let mut r = Type {
            text: String::new(),
            names: vec![],
        };
        let optional = toks.first().is_some_and(|t| is_sym(t, "?"));
        if optional {
            r.text.push('?');
            r.names.push("null");
            toks = &toks[1..];
        }
        // a name, and then `|` and a name any number of times
        for (i, t) in toks.iter().enumerate() {
            if i % 2 == 1 {
                if !is_sym(t, "|") {
                    return Err(format!("unexpected '{}' in {a} {what} type", describe(t)));
                }
                r.text.push('|');
                continue;
            }
            let word = match ty(t) {
                "null" => "null",
                "string" if t.get_path(&["is_raw"]).and_then(|x| x.as_bool()) == Some(true) => {
                    sval(t)
                }
                _ => return Err(format!("unexpected '{}' in {a} {what} type", describe(t))),
            };
            let name = match word.to_ascii_lowercase().as_str() {
                "string" => "string",
                "int" | "integer" => "int",
                "float" | "double" => "float",
                "bool" | "boolean" => "boolean",
                "array" => "array",
                "object" => "object",
                "null" => "null",
                "mixed" => "mixed",
                "void" => "void",
                _ => {
                    let void = if what == "return" { " or void" } else { "" };
                    return Err(format!("unknown {what} type '{word}' (use {TYPES}{void})"));
                }
            };
            r.text.push_str(word);
            r.names.push(name);
        }
        if toks.len() % 2 == 0 {
            return Err(format!("{a} {what} type ends where a name belongs"));
        }
        if optional && toks.len() > 1 {
            return Err(format!(
                "{a} {what} type with ? has one name: write null| in front instead of ? in '{}'",
                r.text
            ));
        }
        if r.names.len() > 1 && (r.allows("mixed") || r.allows("void")) {
            return Err(format!(
                "mixed and void stand alone as {a} {what} type, not in '{}'",
                r.text
            ));
        }
        if what == "argument" && r.allows("void") {
            return Err("void is no argument type: use null or mixed".into());
        }
        Ok(r)
    }

    fn allows(&self, name: &str) -> bool {
        self.names.contains(&name)
    }

    /// The value when its type is allowed, and otherwise the name of its type. An int becomes a float when only that is
    /// allowed, as in PHP; nothing else is converted.
    fn accept(&self, v: Value) -> Result<Value, &'static str> {
        let got = type_name(&v);
        match &v {
            _ if self.allows("mixed") || self.allows(got) => Ok(v),
            Value::Null if self.allows("void") => Ok(v),
            Value::Int(i) if self.allows("float") => Ok(Value::Float(*i as f64)),
            // an array with keys is an array in PHP
            Value::Object(_) if self.allows("array") => Ok(v),
            _ => Err(got),
        }
    }

    /// The value a call gives, or an error when `{{return}}` gave another type.
    fn check(&self, name: &str, v: Value) -> Result<Value, String> {
        self.accept(v)
            .map_err(|got| format!("{name}() must return {}, not {got}", self.text))
    }

    /// The value of a call that ended without `{{return}}`: the text it printed.
    fn printed(&self, name: &str, text: String) -> Result<Value, String> {
        let blank = text.trim().is_empty();
        if blank && ["null", "void", "mixed"].iter().any(|n| self.allows(n)) {
            return Ok(Value::Null);
        }
        if self.allows("string") {
            return Ok(Value::from(if blank { String::new() } else { text }));
        }
        if blank {
            return Err(format!(
                "{name}() must return {}, but it ended without return",
                self.text
            ));
        }
        if self.allows("void") {
            return Ok(Value::from(text));
        }
        self.check(name, Value::from(text))
    }
}

/// The name `type()` gives.
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `$a`, `string $a` or `int $a = 1` between the parentheses of a function.
#[derive(Debug)]
pub struct Param {
    pub name: String,
    pub kind: Option<Type>,
    pub default: Option<Expr>,
}

#[derive(Debug)]
pub struct FuncDef {
    pub params: Vec<Param>,
    pub returns: Type,
    pub body: Vec<Node>,
}

fn node_line(n: &Node) -> Option<usize> {
    match n {
        Node::Var { line, .. }
        | Node::Call { line, .. }
        | Node::Block { line, .. }
        | Node::Expr { line, .. }
        | Node::Run { line, .. }
        | Node::Return { line, .. }
        | Node::If { line, .. }
        | Node::Switch { line, .. }
        | Node::JumpBy { line, .. }
        | Node::While { line, .. }
        | Node::For { line, .. }
        | Node::Foreach { line, .. }
        | Node::Function { line, .. } => Some(*line),
        _ => None,
    }
}

#[derive(Clone)]
/// `runaway`: the tag ran on past a `}}` because a backslash escaped the quote that should have ended a string
/// (`{{'C:\'}} it's {{1}}`): the quote, for a hint in its errors.
struct Item {
    line: usize,
    kind: Kind,
    runaway: Option<char>,
    /// A statement of a code block, for a hint about a missing `;`.
    is_code: bool,
}
#[derive(Clone)]
enum Kind {
    Text(String),
    /// A tag with only a comment. The tokenizer leaves it out; it shows as a gap between the columns of its neighbours.
    Comment,
    Marker(String, bool),
    Method(String, Vec<Vec<Value>>),
    /// `{{function(...): type}}`: the parameters, and the tokens after the parenthesis.
    Function(Vec<Vec<Value>>, Vec<Value>),
    Var {
        is_not: Option<bool>,
        op: Option<String>,
        name: String,
        index: Vec<Vec<Value>>,
        cast: Option<String>,
        value: Option<Vec<Value>>,
    },
    Expr(Vec<Value>),
    /// `break` or `continue`, and the tokens after it.
    Jump(String, Vec<Value>),
    /// `echo` and `print` in a code block: the values to print.
    Echo(Vec<Vec<Value>>),
    /// A call or another value on its own in a code block, which prints nothing.
    RunCall(String, Vec<Vec<Value>>),
    RunExpr(Vec<Value>),
    /// `switch` with its parts. Only in a code block: in a tag these names are those of functions.
    Switch(Vec<Vec<Value>>),
    Case(Vec<Vec<Value>>),
    Default,
    EndSwitch,
}

/// `break` and `continue`, also with a number after it, with or without parentheses.
fn jump_kind(kind: Kind) -> Kind {
    let is_jump = |name: &str| matches!(name, "break" | "continue");
    match kind {
        Kind::Marker(name, false) if is_jump(&name) => Kind::Jump(name, vec![]),
        Kind::Method(name, mut args) if is_jump(&name) && args.len() == 1 => {
            Kind::Jump(name, args.remove(0))
        }
        Kind::Expr(toks)
            if ["break", "continue"]
                .iter()
                .any(|w| starts_with_word(&toks, w)) =>
        {
            Kind::Jump(sval(&toks[0]).to_string(), toks[1..].to_vec())
        }
        other => other,
    }
}

/// What a statement of a code block is: as its tag, but only `echo` and `print` print.
fn code_kind(kind: Kind) -> Kind {
    match kind {
        Kind::Method(name, args) => match name.as_str() {
            "echo" | "print" => Kind::Echo(args),
            "if" | "elseif" | "while" | "for" | "foreach" => Kind::Method(name, args),
            "switch" => Kind::Switch(args),
            "case" => Kind::Case(args),
            _ => Kind::RunCall(name, args),
        },
        Kind::Marker(name, false) if name == "default" => Kind::Default,
        Kind::Marker(name, true) if name == "switch" => Kind::EndSwitch,
        // reading a variable does nothing
        Kind::Var { op: None, .. } => Kind::Comment,
        Kind::Expr(toks) if !is_return(&toks) => Kind::RunExpr(toks),
        other => other,
    }
}

/// The number after `break` or `continue`, when there are that many loops and `switch` around it.
fn jump_levels(name: &str, levels: i64, around: usize) -> Result<usize, String> {
    match usize::try_from(levels) {
        Ok(n) if n > 0 && n <= around => Ok(n),
        Ok(n) if n > around => Err(format!(
            "cannot {name} {levels} levels: there are {around} around it"
        )),
        _ => Err(format!("{name} takes a whole number from 1, not {levels}")),
    }
}

/// Whether the tokens start with the word `return`.
fn is_return(toks: &[Value]) -> bool {
    starts_with_word(toks, "return")
}

fn starts_with_word(toks: &[Value], word: &str) -> bool {
    toks.first().is_some_and(|t| {
        ty(t) == "string"
            && sval(t) == word
            && t.get_path(&["is_raw"]).and_then(|x| x.as_bool()) == Some(true)
    })
}

fn toks_of(v: Option<&Value>) -> Vec<Value> {
    v.map(|x| tokens(x).to_vec()).unwrap_or_default()
}

/// Where a node of the compiled JSON starts and ends, each as line and column. `None` when it doesn't say.
fn place(n: &Value) -> Option<((i64, i64), (i64, i64))> {
    let int = |path: &[&str]| n.get_path(path).and_then(|x| x.as_i64());
    let (first, last) = match int(&["line"]) {
        Some(l) => (l, l),
        None => (int(&["line", "start"])?, int(&["line", "end"])?),
    };
    // a text with a line end has the columns of each line, everything else one start and end
    let column = |line: i64, side: &str| {
        int(&["column", side]).or_else(|| int(&["column", &line.to_string(), side]))
    };
    Some((
        (first, column(first, "start")?),
        (last, column(last, "end")?),
    ))
}

fn items_from_json(root: &Value) -> Result<Vec<Item>, String> {
    let Value::Object(lines) = root else {
        return Err("compiled json must be an object keyed by line number".into());
    };
    let mut sorted: Vec<(usize, &Value)> = vec![];
    for (k, v) in lines.iter() {
        sorted.push((k.parse().map_err(|_| format!("bad line key '{k}'"))?, v));
    }
    sorted.sort_by_key(|(k, _)| *k);
    let mut items = vec![];
    let mut end = Some((1, 1)); // where the node before ends: line and column
    for (key, nodes) in sorted {
        let Value::Array(nodes) = nodes else {
            return Err(format!("line {key}: expected array"));
        };
        for n in nodes.iter() {
            let line = match n.get_path(&["line"]) {
                Some(Value::Int(i)) => *i as usize,
                Some(o) => o
                    .get_path(&["start"])
                    .and_then(|x| x.as_i64())
                    .unwrap_or(key as i64) as usize,
                None => key,
            };
            let place = place(n);
            if let (Some(end), Some((start, _))) = (end, place) {
                if start != end {
                    items.push(Item {
                        line: end.0 as usize,
                        kind: Kind::Comment,
                        runaway: None,
                        is_code: false,
                    });
                }
            }
            end = place.map(|(_, end)| end);
            let kind = if let Some(Value::String(t)) = n.get_path(&["text"]) {
                Kind::Text(t.to_string())
            } else if let Some(m) = n.get_path(&["marker"]) {
                Kind::Marker(
                    m.get_path(&["name"])
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    m.get_path(&["is_close"])
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false),
                )
            } else if let Some(m) = n.get_path(&["method"]) {
                let name = m
                    .get_path(&["name"])
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                let args = match m.get_path(&["argument"]) {
                    Some(Value::Array(a)) => a.iter().map(|x| toks_of(Some(x))).collect(),
                    _ => vec![],
                };
                if name == "return" {
                    Kind::Expr(return_value(&args, &[])?)
                } else if name == "function" {
                    Kind::Function(args, vec![])
                } else {
                    Kind::Method(name, args)
                }
            } else if let Some(v) = n.get_path(&["variable"]) {
                Kind::Var {
                    is_not: v.get_path(&["is_not"]).and_then(|x| x.as_bool()),
                    op: v
                        .get_path(&["operator"])
                        .and_then(|x| x.as_str())
                        .map(String::from),
                    name: v
                        .get_path(&["name"])
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    index: match v.get_path(&["index"]) {
                        Some(Value::Array(a)) => a.iter().map(|x| toks_of(Some(x))).collect(),
                        _ => vec![],
                    },
                    cast: v
                        .get_path(&["cast"])
                        .and_then(|x| x.as_str())
                        .map(String::from),
                    value: v.get_path(&["value"]).map(|x| tokens(x).to_vec()),
                }
            } else if let Some(e) = n.get_path(&["expression"]) {
                let toks = tokens(e);
                let method = toks.first().and_then(|t| t.get_path(&["method"]));
                let name = method
                    .and_then(|m| m.get_path(&["name"]))
                    .and_then(|x| x.as_str());
                match (method, name) {
                    (Some(m), Some(name @ ("return" | "function"))) => {
                        let args: Vec<_> = match m.get_path(&["argument"]) {
                            Some(Value::Array(a)) => a.iter().map(|x| toks_of(Some(x))).collect(),
                            _ => vec![],
                        };
                        if name == "return" {
                            Kind::Expr(return_value(&args, &toks[1..])?)
                        } else {
                            Kind::Function(args, toks[1..].to_vec())
                        }
                    }
                    _ => Kind::Expr(toks.to_vec()),
                }
            } else {
                return Err(format!("line {line}: unknown node"));
            };
            let is_code = n.get_path(&["is_code"]).and_then(|x| x.as_bool()) == Some(true);
            let kind = jump_kind(kind);
            let kind = if is_code { code_kind(kind) } else { kind };
            let tag = n.get_path(&["tag"]).and_then(|t| t.as_str()).unwrap_or("");
            let runaway = raxon_tokenize::parser::runaway_quote_in(tag);
            items.push(Item {
                line,
                kind,
                runaway,
                is_code,
            });
        }
    }
    Ok(items)
}

/// Block name -> function that renders it.
pub type Blocks = HashMap<String, String>;

enum Term {
    Eof,
    Else,
    ElseIf(Expr),
    /// The next part of a `switch`; `None` is `default`.
    Case(Option<Expr>),
    End(String),
}

/// `around` has the loops and `switch` around the tag being read, for `break` and `continue`; `true` is a `switch`.
struct Builder {
    items: Vec<Item>,
    i: usize,
    blocks: Blocks,
    around: Vec<bool>,
    warnings: Vec<String>,
}

impl Builder {
    fn block(&mut self) -> Result<(Vec<Node>, Term), String> {
        stack_check()?;
        let mut nodes = vec![];
        while self.i < self.items.len() {
            let it = self.items[self.i].clone();
            self.i += 1;
            let line = it.line;
            let runaway = it.runaway;
            let is_code = it.is_code;
            let at = move |e: String| {
                match runaway {
                Some(q) => format!("{e} (line {line}); this tag runs on past a }}}}, as a backslash before {q} escaped the quote that should have ended a string: to end a string with a backslash, write two, as in {q}C:\\\\{q}"),
                // two values in a row, not an operator in a wrong place
                None if is_code
                    && e.strip_prefix("unexpected '")
                        .and_then(|e| e.chars().next())
                        .is_some_and(|c| c.is_alphanumeric() || matches!(c, '$' | '_' | '\'' | '"')) =>
                {
                    format!("{e}; is a ';' missing before it? (line {line})")
                }
                None => format!("{e} (line {line})"),
            }
            };
            match it.kind {
                Kind::Text(t) => nodes.push(Node::Text(t)),
                Kind::Comment => {}
                Kind::Marker(name, true) => return Ok((nodes, Term::End(name))),
                Kind::Marker(name, false) => match name.as_str() {
                    "else" => return Ok((nodes, Term::Else)),
                    "return" => nodes.push(Node::Return { line, e: None }),
                    // `{{literal}} ... {{/literal}}`: the compiler made its contents text, which prints as written.
                    // `{{code}} ... {{/code}}`: it made a node of every statement
                    "literal" | "code" => {
                        let (body, t) = self.block()?;
                        expect_end(t, &name, line)?;
                        nodes.extend(body);
                    }
                    _ => {}
                },
                Kind::Jump(name, toks) => {
                    nodes.push(self.jump(&name, &toks, line).map_err(at)?);
                }
                Kind::Function(args, returns) => {
                    let mut params = vec![];
                    for a in &args {
                        let i = a
                            .iter()
                            .position(|t| ty(t) == "variable")
                            .ok_or_else(|| at("function parameters must be variables".into()))?;
                        let kind = match i {
                            0 => None,
                            _ => Some(Type::parse(&a[..i], "argument").map_err(at)?),
                        };
                        let a = &a[i..];
                        let name = a[0]
                            .get_path(&["name"])
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        let default = if a.len() > 1 {
                            if !is_sym(&a[1], "=") {
                                return Err(at("expected '=' after parameter".into()));
                            }
                            Some(parse_expr(&a[2..]).map_err(at)?)
                        } else {
                            None
                        };
                        params.push(Param {
                            name,
                            kind,
                            default,
                        });
                    }
                    let returns = Type::returned(&returns).map_err(at)?;
                    let (body, t) = {
                        // a loop around the function file's tag does not surround its body
                        let outer = std::mem::take(&mut self.around);
                        let r = self.block();
                        self.around = outer;
                        r?
                    };
                    expect_end(t, "function", line)?;
                    nodes.push(Node::Function {
                        line,
                        def: Arc::new(FuncDef {
                            params,
                            returns,
                            body,
                        }),
                    });
                }
                Kind::Method(name, args) => match name.as_str() {
                    "if" => {
                        let cond = single(&args).map_err(at)?;
                        nodes.push(self.parse_if(line, cond)?);
                    }
                    "elseif" => {
                        let cond = single(&args).map_err(at)?;
                        return Ok((nodes, Term::ElseIf(cond)));
                    }
                    "foreach" => {
                        let usage = "foreach expects 'list as $value' or 'list as $key => $value'";
                        if args.len() != 1 {
                            return Err(at(usage.into()));
                        }
                        let a = &args[0];
                        let pos = a
                            .iter()
                            .position(|t| {
                                ty(t) == "string"
                                    && sval(t) == "as"
                                    && t.get_path(&["is_raw"]).and_then(|x| x.as_bool())
                                        == Some(true)
                            })
                            .ok_or_else(|| at(usage.into()))?;
                        let expr = parse_expr(&a[..pos]).map_err(at)?;
                        let var = |t: &Value| -> Option<String> {
                            if ty(t) == "variable" {
                                t.get_path(&["name"])
                                    .and_then(|x| x.as_str())
                                    .map(String::from)
                            } else {
                                None
                            }
                        };
                        let rest = &a[pos + 1..];
                        let (key, value) = match rest.len() {
                            1 => (None, var(&rest[0])),
                            3 if is_sym(&rest[1], "=>") => match var(&rest[0]) {
                                Some(k) => (Some(k), var(&rest[2])),
                                None => (None, None),
                            },
                            _ => (None, None),
                        };
                        let value = value.ok_or_else(|| at(usage.into()))?;
                        let (body, t) = self.loop_body()?;
                        expect_end(t, "foreach", line)?;
                        nodes.push(Node::Foreach {
                            line,
                            expr,
                            key,
                            value,
                            body,
                        });
                    }
                    "for" => {
                        let usage = "for expects 'init; condition; step'";
                        if args.len() != 1 {
                            return Err(at(usage.into()));
                        }
                        let parts: Vec<&[Value]> = args[0].split(|t| is_sym(t, ";")).collect();
                        if parts.len() != 3 {
                            return Err(at(usage.into()));
                        }
                        let init = if parts[0].is_empty() {
                            None
                        } else {
                            Some(Box::new(stmt(parts[0], line).map_err(at)?))
                        };
                        let cond = if parts[1].is_empty() {
                            None
                        } else {
                            Some(parse_expr(parts[1]).map_err(at)?)
                        };
                        let step = if parts[2].is_empty() {
                            None
                        } else {
                            Some(Box::new(stmt(parts[2], line).map_err(at)?))
                        };
                        let (body, t) = self.loop_body()?;
                        expect_end(t, "for", line)?;
                        nodes.push(Node::For {
                            line,
                            init,
                            cond,
                            step,
                            body,
                        });
                    }
                    "while" => {
                        let cond = single(&args).map_err(at)?;
                        let (body, t) = self.loop_body()?;
                        expect_end(t, "while", line)?;
                        nodes.push(Node::While { line, cond, body });
                    }
                    _ => {
                        let mut exprs = vec![];
                        for a in &args {
                            exprs.push(parse_expr(a).map_err(at)?);
                        }
                        if let Some(function) = self.blocks.get(&name).cloned() {
                            let (body, t) = self.block()?;
                            expect_end(t, &name, line)?;
                            nodes.push(Node::Block {
                                line,
                                name,
                                function,
                                args: exprs,
                                body,
                            });
                        } else {
                            nodes.push(Node::Call {
                                line,
                                name,
                                args: exprs,
                            });
                        }
                    }
                },
                Kind::Var {
                    is_not,
                    op,
                    name,
                    index,
                    cast,
                    value,
                } => {
                    let index = index
                        .iter()
                        .map(|k| parse_expr(k))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(&at)?;
                    let value = match value {
                        Some(t) => Some(parse_expr(&t).map_err(at)?),
                        None => None,
                    };
                    nodes.push(Node::Var {
                        line,
                        is_not,
                        op,
                        name,
                        index,
                        cast,
                        value,
                    });
                }
                Kind::Expr(toks) => {
                    if is_return(&toks) {
                        let e = if toks.len() > 1 {
                            Some(parse_expr(&toks[1..]).map_err(at)?)
                        } else {
                            None
                        };
                        nodes.push(Node::Return { line, e });
                    } else {
                        nodes.push(Node::Expr {
                            line,
                            e: parse_expr(&toks).map_err(at)?,
                        });
                    }
                }
                Kind::Switch(args) => {
                    let value = single(&args).map_err(at)?;
                    nodes.push(self.parse_switch(line, value)?);
                }
                Kind::Case(args) => {
                    let value = single(&args).map_err(|e| format!("{e} (line {line})"))?;
                    return Ok((nodes, Term::Case(Some(value))));
                }
                Kind::Default => return Ok((nodes, Term::Case(None))),
                Kind::EndSwitch => return Ok((nodes, Term::End("switch".into()))),
                Kind::Echo(args) => {
                    for a in &args {
                        nodes.push(Node::Expr {
                            line,
                            e: parse_expr(a).map_err(at)?,
                        });
                    }
                }
                Kind::RunCall(name, args) => {
                    let args = args
                        .iter()
                        .map(|a| parse_expr(a))
                        .collect::<Result<_, _>>()
                        .map_err(at)?;
                    nodes.push(Node::Run {
                        line,
                        e: Expr::Call(name, args),
                    });
                }
                Kind::RunExpr(toks) => nodes.push(Node::Run {
                    line,
                    e: parse_expr(&toks).map_err(at)?,
                }),
            }
        }
        Ok((nodes, Term::Eof))
    }

    /// The body of a `while`, `for` or `foreach`, where `{{break}}` and `{{continue}}` may be used.
    fn loop_body(&mut self) -> Result<(Vec<Node>, Term), String> {
        self.around.push(false);
        let r = self.block();
        self.around.pop();
        r
    }

    /// `break` or `continue`, with how many loops and `switch` it ends: 1 when `toks` is empty.
    fn jump(&mut self, name: &str, toks: &[Value], line: usize) -> Result<Node, String> {
        if self.around.is_empty() {
            return Err(format!(
                "{{{{{name}}}}} can only be used inside while, for or foreach"
            ));
        }
        let number = match toks {
            [open, n @ .., close] if is_sym(open, "(") && is_sym(close, ")") => n,
            _ => toks,
        };
        // the number in a variable, or in an item of one: known when it runs
        if number.first().is_some_and(|t| ty(t) == "variable") {
            if let Ok(levels @ (Expr::Var(_) | Expr::Item(..))) = parse_expr(number) {
                return Ok(Node::JumpBy {
                    line,
                    is_break: name == "break",
                    levels,
                    around: self.around.len(),
                });
            }
        }
        // a statement without its `;`
        if let Some(t) = toks
            .first()
            .filter(|t| matches!(ty(t), "string" | "variable" | "method"))
        {
            let text = match ty(t) {
                "method" => t
                    .get_path(&["method", "name"])
                    .and_then(|n| n.as_str())
                    .unwrap_or(""),
                _ => sval(t),
            };
            return Err(format!("unexpected '{text}' after {name}"));
        }
        let levels = match number {
            [] => Some(1),
            [n] if ty(n) == "int" => n
                .get_path(&["value"])
                .and_then(|n| n.as_i64())
                .filter(|n| *n > 0),
            _ => None,
        }
        .ok_or_else(|| format!("{name} takes a whole number from 1, as in {name} 2"))?;
        let levels = jump_levels(name, levels, self.around.len())?;
        let target = self.around.len() - levels;
        if name == "break" {
            return Ok(Node::Break(levels));
        }
        // the warnings of PHP
        if self.around[target] {
            let n = if levels == 1 {
                String::new()
            } else {
                format!(" {levels}")
            };
            let hint = if target > 0 {
                format!(". Did you mean to use \"continue {}\"?", levels + 1)
            } else {
                String::new()
            };
            self.warnings.push(format!(
                "\"continue{n}\" targeting switch is equivalent to \"break{n}\"{hint} (line {line})"
            ));
        }
        Ok(Node::Continue(levels))
    }

    /// The parts of a `switch` up to its end.
    fn parse_switch(&mut self, line: usize, value: Expr) -> Result<Node, String> {
        self.around.push(true);
        let (before, mut t) = self.block()?;
        if !before.is_empty() {
            return Err(format!(
                "a switch starts with 'case ...:' or 'default:' (line {line})"
            ));
        }
        let mut cases = vec![];
        while let Term::Case(case) = t {
            let (body, next) = self.block()?;
            cases.push((case, body));
            t = next;
        }
        self.around.pop();
        expect_end(t, "switch", line)?;
        Ok(Node::Switch { line, value, cases })
    }

    /// Reads the branches in a loop, not by recursion, so any number of `{{elseif}}` works.
    fn parse_if(&mut self, line: usize, cond: Expr) -> Result<Node, String> {
        let mut branches = vec![];
        let mut cond = cond;
        loop {
            let (body, t) = self.block()?;
            branches.push((cond, body));
            match t {
                Term::End(n) if n == "if" => {
                    return Ok(Node::If {
                        line,
                        branches,
                        els: vec![],
                    })
                }
                Term::Else => {
                    let (els, t2) = self.block()?;
                    expect_end(t2, "if", line)?;
                    return Ok(Node::If {
                        line,
                        branches,
                        els,
                    });
                }
                Term::ElseIf(next) => cond = next,
                _ => return Err(format!("if without {{{{/if}}}} (line {line})")),
            }
        }
    }
}

/// A `for` init/step clause: `$i = 0`, `$i += 2`, `$i++`, `$r[$i] = 1`, `$r[] = 1`.
fn stmt(toks: &[Value], line: usize) -> Result<Node, String> {
    let first = toks
        .first()
        .filter(|t| ty(t) == "variable")
        .ok_or("expected a variable assignment")?;
    let name = first
        .get_path(&["name"])
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    // `$r[] = value` appends, as on its own (an empty `[]` token right after the variable)
    let empty = |t: &Value| {
        ty(t) == "array" && matches!(tokens(t), [a, b] if is_sym(a, "[") && is_sym(b, "]"))
    };
    // the keys of `$r[$k]['x'] = value`: every `[...]` that is not empty
    let mut index = vec![];
    while let Some(t) = toks
        .get(1 + index.len())
        .filter(|t| ty(t) == "array" && !empty(t))
    {
        index.push(parse_key(t, 0)?);
    }
    let toks = &toks[index.len()..];
    if toks.len() > 3 && empty(&toks[1]) && is_sym(&toks[2], "=") {
        return Ok(Node::Var {
            line,
            is_not: None,
            op: Some("[]=".into()),
            name,
            index,
            cast: None,
            value: Some(parse_expr(&toks[3..])?),
        });
    }
    if toks.get(1).is_some_and(|t| ty(t) == "array") {
        return Err(APPEND_ONLY.into());
    }
    let op = toks
        .get(1)
        .filter(|t| ty(t) == "symbol")
        .map(|t| sval(t).to_string())
        .ok_or("expected an operator after the variable")?;
    let value = match op.as_str() {
        "++" | "--" if toks.len() == 2 => None,
        "=" | "+=" | "-=" | "*=" | "**=" | "/=" | "%=" | ".=" | "??=" | "&=" | "|=" | "^="
        | "<<=" | ">>="
            if toks.len() > 2 =>
        {
            Some(parse_expr(&toks[2..])?)
        }
        _ => return Err(format!("unsupported statement near '{op}'")),
    };
    Ok(Node::Var {
        line,
        is_not: None,
        op: Some(op),
        name,
        index,
        cast: None,
        value,
    })
}

fn single(args: &[Vec<Value>]) -> Result<Expr, String> {
    if args.len() != 1 {
        return Err("expected exactly one condition".into());
    }
    parse_expr(&args[0])
}

fn expect_end(t: Term, name: &str, line: usize) -> Result<(), String> {
    match t {
        Term::End(n) if n == name => Ok(()),
        _ => Err(format!("{name} without {{{{/{name}}}}} (line {line})")),
    }
}

/// The tokens of `return (a) …`: the tokenizer reads `return (a)` as a call, but it is the word `return` and a value
/// that starts with a parenthesis.
fn return_value(args: &[Vec<Value>], rest: &[Value]) -> Result<Vec<Value>, String> {
    let token = |s: &str| crate::json::parse(s);
    let mut toks = vec![
        token(r#"{"type": "string", "value": "return", "execute": "return", "is_raw": true}"#)?,
        token(r#"{"type": "symbol", "value": "("}"#)?,
    ];
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            toks.push(token(r#"{"type": "symbol", "value": ","}"#)?);
        }
        toks.extend_from_slice(a);
    }
    toks.push(token(r#"{"type": "symbol", "value": ")"}"#)?);
    toks.extend_from_slice(rest);
    Ok(toks)
}

/// Tags that print nothing themselves: control flow, assignments, `return`, `require`, block markers.
fn is_silent(k: &Kind, blocks: &Blocks) -> bool {
    match k {
        Kind::Marker(..) | Kind::Function(..) | Kind::Comment | Kind::Jump(..) => true,
        Kind::Method(n, _) => {
            matches!(
                n.as_str(),
                "if" | "elseif" | "while" | "for" | "foreach" | "require"
            ) || blocks.contains_key(n)
        }
        Kind::Var { op, .. } => op.is_some(),
        Kind::Expr(toks) => is_return(toks),
        Kind::RunCall(..) | Kind::RunExpr(_) => true,
        Kind::Switch(_) | Kind::Case(_) | Kind::Default | Kind::EndSwitch => true,
        Kind::Text(_) | Kind::Echo(_) => false,
    }
}

/// A line holding only silent tags (plus whitespace) is removed completely, including its
/// indentation and newline, so control tags don't leave blank lines or stray spaces in the output.
fn strip_standalone(items: Vec<Item>, blocks: &Blocks) -> Vec<Item> {
    fn flush(line: &mut Vec<Item>, out: &mut Vec<Item>, blocks: &Blocks) {
        let tags = line
            .iter()
            .filter(|i| !matches!(i.kind, Kind::Text(_)))
            .count();
        let standalone = tags > 0
            && line.iter().all(|i| match &i.kind {
                Kind::Text(t) => t.trim().is_empty(),
                k => is_silent(k, blocks),
            });
        for it in line.drain(..) {
            if standalone && matches!(it.kind, Kind::Text(_)) {
                continue;
            }
            out.push(it);
        }
    }
    let mut out = Vec::with_capacity(items.len());
    let mut line: Vec<Item> = vec![];
    for it in items {
        let ends = matches!(&it.kind, Kind::Text(t) if t.ends_with('\n'));
        line.push(it);
        if ends {
            flush(&mut line, &mut out, blocks);
        }
    }
    flush(&mut line, &mut out, blocks);
    out
}

/// Build the executable tree from compiled JSON.
///
/// `declared` maps block name -> function name (from the `block` config entry). When `None`, every
/// call that has a matching closing tag (`{{name(...)}} ... {{/name}}`) is a block calling `name`.
pub fn build(root: &Value, declared: Option<&Blocks>) -> Result<Vec<Node>, String> {
    build_with(root, declared, &mut vec![])
}

/// `build`, which also adds what is allowed but probably a mistake to `warnings`.
fn build_with(
    root: &Value,
    declared: Option<&Blocks>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Node>, String> {
    let items = items_from_json(root)?;
    let blocks: Blocks = match declared {
        Some(d) => d.clone(),
        None => items
            .iter()
            .filter_map(|it| match &it.kind {
                Kind::Marker(n, true) => Some((n.clone(), n.clone())),
                _ => None,
            })
            .collect(),
    };
    let items = strip_standalone(items, &blocks);
    let mut b = Builder {
        items,
        i: 0,
        blocks,
        around: vec![],
        warnings: vec![],
    };
    let r = b.block();
    warnings.append(&mut b.warnings);
    let (nodes, t) = r?;
    // the tag that ended it
    let line = b.i.checked_sub(1).map_or(1, |i| b.items[i].line);
    match t {
        Term::Eof => Ok(nodes),
        Term::End(n) if declared.is_some() => Err(format!(
            "unexpected {{{{/{n}}}}} ('{n}' is not declared in the config 'block' entry) (line {line})"
        )),
        Term::End(n) => Err(format!("unexpected {{{{/{n}}}}} (line {line})")),
        Term::Else => Err(format!("unexpected {{{{else}}}} (line {line})")),
        Term::ElseIf(_) => Err(format!("unexpected {{{{elseif}}}} (line {line})")),
        Term::Case(_) => Err(format!("'case' or 'default' without 'switch' (line {line})")),
    }
}

// ---------------------------------------------------------------- values

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && &**s != "0",
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Default largest string (and array, see `check_array`) one run may make, in bytes; config `limit.string.size`.
pub const MAX_STRING_SIZE: usize = 256 * 1024 * 1024;

thread_local! {
    /// The string size limit of the current thread: the run sets it on its interpreter thread, like the expression limit.
    static STRING_LIMIT: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_STRING_SIZE) };
}

fn string_limit() -> usize {
    STRING_LIMIT.with(|l| l.get())
}

fn show_size(n: usize) -> String {
    if n % (1 << 20) == 0 {
        format!("{} MB", n >> 20)
    } else if n % 1024 == 0 {
        format!("{} KB", n >> 10)
    } else {
        format!("{n} bytes")
    }
}

fn too_long(what: &str) -> String {
    format!(
        "{what} longer than {} (raise limit.string.size)",
        show_size(string_limit())
    )
}

/// Fails when a string of `n` bytes would pass the limit. Checked before the string is made, so a string that doubles
/// in a loop stops with an error instead of taking all the memory and aborting the program.
fn check_len(n: usize) -> Result<(), String> {
    if n > string_limit() {
        Err(too_long("string"))
    } else {
        Ok(())
    }
}

/// An array of `n` items: each takes `size_of::<Value>()` bytes, held to the same limit (`$a = $a + $a` doubles too).
fn check_array(n: usize) -> Result<(), String> {
    if n.saturating_mul(std::mem::size_of::<Value>()) > string_limit() {
        return Err(format!(
            "array larger than {} (raise limit.string.size)",
            show_size(string_limit())
        ));
    }
    Ok(())
}

/// The text of a value; an array or object is its JSON, which may not pass the string size limit.
pub fn display(v: &Value) -> Result<String, String> {
    Ok(match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::String(s) => s.to_string(),
        o => o
            .to_json_max(false, string_limit())
            .ok_or_else(|| too_long("string"))?,
    })
}

/// `a . b`: the joined text, within the string size limit.
fn concat(a: &Value, b: &Value) -> Result<Value, String> {
    let (x, y) = (display(a)?, display(b)?);
    check_len(x.len() + y.len())?;
    Ok(Value::from(x + &y))
}

enum Num {
    I(i64),
    F(f64),
}

fn num(v: &Value) -> Result<Num, String> {
    match v {
        Value::Int(i) => Ok(Num::I(*i)),
        Value::Float(f) => Ok(Num::F(*f)),
        Value::Bool(b) => Ok(Num::I(*b as i64)),
        Value::Null => Ok(Num::I(0)),
        Value::String(s) => match numeric_string(s) {
            Some(Value::Int(i)) => Ok(Num::I(i)),
            Some(Value::Float(f)) => Ok(Num::F(f)),
            _ => Err(format!("'{s}' is not numeric")),
        },
        _ => Err("array is not numeric".into()),
    }
}

/// The number written in `t`: an int64, or a float such as `1.5`, `.5`, `-2e3`; `None` when it is not a number.
/// Words that Rust's float reader also takes (`inf`, `infinity`, `nan`) are not numbers here.
pub fn parse_number(t: &str) -> Option<Value> {
    if let Ok(i) = t.parse::<i64>() {
        return Some(Value::Int(i));
    }
    let digits_only = t.bytes().any(|b| b.is_ascii_digit())
        && t.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'));
    if digits_only {
        t.parse::<f64>().ok().map(Value::Float)
    } else {
        None
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    match num(v) {
        Ok(Num::I(i)) => Some(i as f64),
        Ok(Num::F(f)) => Some(f),
        Err(_) => None,
    }
}

/// A number without its decimals, as `(int)` makes it; infinity and NaN are 0, as in PHP.
fn whole(n: Num) -> i64 {
    match n {
        Num::I(i) => i,
        Num::F(f) => {
            if f.is_finite() {
                f as i64
            } else {
                0
            }
        }
    }
}

pub fn arith(op: &str, a: &Value, b: &Value) -> Result<Value, String> {
    if op == "+" {
        if let (Value::Array(x), Value::Array(y)) = (a, b) {
            check_array(x.len() + y.len())?;
            return Ok(Value::Array(Arc::new(
                x.iter().chain(y.iter()).cloned().collect(),
            )));
        }
        if matches!(a, Value::String(_)) || matches!(b, Value::String(_)) {
            return concat(a, b);
        }
    }
    if op == "%" {
        // as PHP: both sides become whole numbers first, as `(int)` makes them (`7.5 % 2` is 1, `1 % 0.5` is modulo by
        // zero); the sign follows the left side
        let (x, y) = (whole(num(a)?), whole(num(b)?));
        if y == 0 {
            return Err("modulo by zero".into());
        }
        return Ok(Value::Int(x.checked_rem(y).unwrap_or(0)));
    }
    if op == "**" {
        return Ok(power(num(a)?, num(b)?));
    }
    if matches!(op, "&" | "|" | "^" | "<<" | ">>") {
        // as PHP: on whole numbers; a shift by 64 or more leaves 0 (or -1 for `>>` on a negative number)
        let (x, y) = (whole(num(a)?), whole(num(b)?));
        return Ok(Value::Int(match op {
            "&" => x & y,
            "|" => x | y,
            "^" => x ^ y,
            _ if y < 0 => return Err("bit shift by a negative number".into()),
            "<<" => {
                if y > 63 {
                    0
                } else {
                    x << y
                }
            }
            _ => x >> y.min(63),
        }));
    }
    match (num(a)?, num(b)?) {
        (Num::I(x), Num::I(y)) => {
            let r = match op {
                "+" => x.checked_add(y),
                "-" => x.checked_sub(y),
                "*" => x.checked_mul(y),
                "/" => {
                    if y == 0 {
                        return Err("division by zero".into());
                    }
                    if x.checked_rem(y) == Some(0) {
                        x.checked_div(y)
                    } else {
                        return Ok(Value::Float(x as f64 / y as f64));
                    }
                }
                "%" => {
                    if y == 0 {
                        return Err("modulo by zero".into());
                    }
                    Some(x.checked_rem(y).unwrap_or(0))
                }
                _ => return Err(format!("unknown operator {op}")),
            };
            Ok(match r {
                Some(i) => Value::Int(i),
                None => {
                    let (x, y) = (x as f64, y as f64);
                    Value::Float(match op {
                        "+" => x + y,
                        "-" => x - y,
                        "*" => x * y,
                        _ => x / y,
                    })
                }
            })
        }
        (x, y) => {
            let f = |n: Num| match n {
                Num::I(i) => i as f64,
                Num::F(f) => f,
            };
            let (x, y) = (f(x), f(y));
            if op == "/" && y == 0.0 {
                return Err("division by zero".into());
            }
            if op == "%" && y == 0.0 {
                return Err("modulo by zero".into());
            }
            Ok(Value::Float(match op {
                "+" => x + y,
                "-" => x - y,
                "*" => x * y,
                "/" => x / y,
                "%" => x % y,
                _ => return Err(format!("unknown operator {op}")),
            }))
        }
    }
}

/// `x ** y`, as PHP: a whole number when both are whole, the exponent is not negative and the result fits in an int64;
/// otherwise a float (`2 ** -1` is 0.5, `2 ** 63` is 9.223372036854776e18, `0 ** -1` is INF).
fn power(x: Num, y: Num) -> Value {
    if let (Num::I(x), Num::I(y)) = (&x, &y) {
        let (x, y) = (*x, *y);
        if y >= 0 {
            // 0, 1 and -1 never overflow, whatever the exponent
            let r = match x {
                0 => Some(if y == 0 { 1 } else { 0 }),
                1 => Some(1),
                -1 => Some(if y % 2 == 0 { 1 } else { -1 }),
                _ => u32::try_from(y).ok().and_then(|y| x.checked_pow(y)),
            };
            if let Some(r) = r {
                return Value::Int(r);
            }
        }
    }
    let f = |n: Num| match n {
        Num::I(i) => i as f64,
        Num::F(f) => f,
    };
    Value::Float(f(x).powf(f(y)))
}

/// The number in a PHP 8 numeric string: a number (`'10'`, `'1.5'`, `'.5'`, `'1e3'`, `'-2'`) with optional whitespace
/// around it (spaces, tabs, line breaks, `\v`, `\f`, as PHP's own list; not other Unicode spaces). `None` when it is not
/// one: `''`, `'abc'`, `'5 apples'`, `'0x1A'`, `'inf'`.
pub fn numeric_string(s: &str) -> Option<Value> {
    parse_number(s.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']))
}

/// Two numbers, exactly when both are ints.
fn compare_numbers(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        _ => as_f64(a)?.partial_cmp(&as_f64(b)?),
    }
}

/// `<`, `>`, `<=`, `>=` (and so the order of a binary search), with PHP 8's rules for strings:
///
/// * two numeric strings compare as numbers (`'10' > '9'`, `'1e1' == '10'`), any other two strings by their bytes;
/// * a number and a numeric string compare as numbers; a number and any other string compare as text: the number is
///   written out and compared byte by byte (`10 < 'abc'`, as `'10' < 'abc'`);
/// * `null` and a string: `null` is `''` (`null < 'a'`).
///
/// Arrays and objects as PHP 8 orders arrays (`compare_containers`); an array against `null` or a boolean by truthiness,
/// against any other value greater. Everything else as before; `None`
/// for NaN and for arrays that cannot be compared (a key of the left one missing in the right one). A boolean or `null`
/// against a number or a boolean compares both sides as booleans, as PHP 8 does (`null` against text is `''`).
pub(crate) fn compare(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Array(_) | Value::Object(_), Value::Array(_) | Value::Object(_)) => {
            compare_containers(a, b)
        }
        _ => compare_mixed(a, b),
    }
}

/// An array or object against a scalar, as PHP 8 orders them: against `null` or a boolean both sides are their
/// truthiness (`[] <=> false` is 0, `[1] > null`); against any other value the array is greater (`[] > 99`).
fn compare_mixed(a: &Value, b: &Value) -> Option<Ordering> {
    let container = |v: &Value| matches!(v, Value::Array(_) | Value::Object(_));
    let truth = |v: &Value| matches!(v, Value::Null | Value::Bool(_));
    match (container(a), container(b)) {
        (true, false) if truth(b) => Some(truthy(a).cmp(&truthy(b))),
        (false, true) if truth(a) => Some(truthy(a).cmp(&truthy(b))),
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        _ => compare_scalars(a, b),
    }
}

/// Two arrays or objects, as PHP 8 orders arrays: the one with fewer items is smaller; with as many, the items are
/// compared in the left one's key order and the first that differ decide (`[1, 2] < [1, 3]`, `[9] < [1, 1]`). A key of
/// the left one that the right one lacks makes them incomparable (`None`: `<` and `>` are both false). An array's keys
/// are its indexes, so `[1, 2]` and `['0' => 1, '1' => 2]` compare item by item. Walks with an explicit stack, so deep
/// nesting cannot overflow it, and a pair of shared copies found equal once is not compared again.
fn compare_containers(a: &Value, b: &Value) -> Option<Ordering> {
    use std::collections::{HashMap, HashSet};
    fn len(v: &Value) -> usize {
        match v {
            Value::Array(x) => x.len(),
            Value::Object(x) => x.len(),
            _ => 0,
        }
    }
    fn shared(v: &Value) -> Option<usize> {
        match v {
            Value::Array(x) if Arc::strong_count(x) > 1 => Some(Arc::as_ptr(x) as usize),
            Value::Object(x) if Arc::strong_count(x) > 1 => Some(Arc::as_ptr(x) as usize),
            _ => None,
        }
    }
    /// One pair of containers being compared: the next item of `x` is `i`; `by_key` finds the items of an object `y`
    /// when the keys are not in the same order.
    struct Frame<'a> {
        x: &'a Value,
        y: &'a Value,
        i: usize,
        by_key: Option<HashMap<&'a str, &'a Value>>,
    }
    fn frame<'a>(x: &'a Value, y: &'a Value) -> Frame<'a> {
        let by_key = match (x, y) {
            (Value::Object(p), Value::Object(q))
                if p.iter().zip(q.iter()).all(|((k1, _), (k2, _))| k1 == k2) =>
            {
                None
            }
            (_, Value::Object(q)) => Some(q.iter().map(|(k, v)| (k.as_str(), v)).collect()),
            _ => None,
        };
        Frame { x, y, i: 0, by_key }
    }
    /// The item of `f.y` with the key of item `i` of `f.x`, and the item of `f.x`; `None` when `f.y` lacks the key.
    fn pair<'a>(f: &Frame<'a>, i: usize) -> Option<(&'a Value, &'a Value)> {
        let (key, xv): (std::borrow::Cow<str>, &Value) = match f.x {
            Value::Array(p) => (i.to_string().into(), &p[i]),
            Value::Object(p) => (p[i].0.as_str().into(), &p[i].1),
            _ => return None,
        };
        let yv = match (f.y, &f.by_key) {
            (_, Some(m)) => *m.get(key.as_ref())?,
            (Value::Array(q), None) => match f.x {
                Value::Array(_) => &q[i],
                _ => key
                    .parse::<usize>()
                    .ok()
                    .filter(|n| n.to_string() == key)
                    .and_then(|n| q.get(n))?, // an index as PHP keys it
            },
            (Value::Object(q), None) => &q[i].1, // same keys in the same order
            _ => return None,
        };
        Some((xv, yv))
    }
    let pointers = |x: &Value, y: &Value| shared(x).zip(shared(y));
    if len(a) != len(b) {
        return Some(len(a).cmp(&len(b)));
    }
    let mut equal: HashSet<(usize, usize)> = HashSet::new();
    let mut stack = vec![frame(a, b)];
    while let Some(f) = stack.last_mut() {
        if f.i == len(f.x) {
            let f = stack.pop().expect("frame");
            if let Some(p) = pointers(f.x, f.y) {
                equal.insert(p);
            }
            continue;
        }
        let i = f.i;
        f.i += 1;
        let (xv, yv) = pair(f, i)?; // a missing key: incomparable
        if matches!(xv, Value::Array(_) | Value::Object(_))
            && matches!(yv, Value::Array(_) | Value::Object(_))
        {
            if len(xv) != len(yv) {
                return Some(len(xv).cmp(&len(yv)));
            }
            let same = match (xv, yv) {
                (Value::Array(p), Value::Array(q)) => Arc::ptr_eq(p, q),
                (Value::Object(p), Value::Object(q)) => Arc::ptr_eq(p, q),
                _ => false,
            };
            if !same && !pointers(xv, yv).is_some_and(|p| equal.contains(&p)) {
                stack.push(frame(xv, yv));
            }
        } else {
            match compare_mixed(xv, yv)? {
                Ordering::Equal => {}
                o => return Some(o),
            }
        }
    }
    Some(Ordering::Equal)
}

/// Two values that are not both arrays or objects.
fn compare_scalars(a: &Value, b: &Value) -> Option<Ordering> {
    use Value::{Float, Int, Null, String as Text};
    match (a, b) {
        (Int(x), Int(y)) => Some(x.cmp(y)),
        (Text(x), Text(y)) => match (numeric_string(x), numeric_string(y)) {
            (Some(p), Some(q)) => compare_numbers(&p, &q),
            _ => Some(x.as_bytes().cmp(y.as_bytes())),
        },
        (Null, Text(s)) => Some("".cmp(s.as_str())),
        (Text(s), Null) => Some(s.as_str().cmp("")),
        // PHP 8: a boolean or null against anything else (a number, a boolean, null) compares both sides as booleans,
        // false before true (`true <=> 2` is 0, `null < -1`, `false < 0.5`); NaN is true
        (Value::Bool(_) | Null, _) | (_, Value::Bool(_) | Null) => Some(truthy(a).cmp(&truthy(b))),
        (Int(_) | Float(_), Text(s)) => match numeric_string(s) {
            Some(n) => compare_numbers(a, &n),
            None => Some(display(a).ok()?.as_bytes().cmp(s.as_bytes())),
        },
        (Text(s), Int(_) | Float(_)) => match numeric_string(s) {
            Some(n) => compare_numbers(&n, b),
            None => Some(s.as_bytes().cmp(display(b).ok()?.as_bytes())),
        },
        _ => as_f64(a)?.partial_cmp(&as_f64(b)?),
    }
}

/// `==` on two values that are not both arrays or objects.
fn loose_eq_scalar(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Null, Value::String(s)) | (Value::String(s), Value::Null) => s.is_empty(),
        // null with an array: both are booleans, as in PHP (`[] == null`, `[1] != null`)
        (Value::Null, Value::Array(_) | Value::Object(_))
        | (Value::Array(_) | Value::Object(_), Value::Null) => truthy(a) == truthy(b),
        (Value::Bool(_), _) | (_, Value::Bool(_)) => truthy(a) == truthy(b),
        (Value::Array(_) | Value::Object(_), _) | (_, Value::Array(_) | Value::Object(_)) => false,
        // strings with each other or with a number: PHP 8, as `compare` (`'1' == '01'`, `'1e1' == '10'`, `'abc' != 0`)
        (Value::String(_), _) | (_, Value::String(_)) => compare(a, b) == Some(Ordering::Equal),
        _ => matches!((as_f64(a), as_f64(b)), (Some(x), Some(y)) if x == y),
    }
}

/// `==`, as in PHP: arrays and objects are equal when they hold the same keys with loosely equal values, so
/// `[1] == [1.0]` (`===` stays strict: `[1] === [1.0]` is false). An array's keys are its indexes, so `[1, 2]` equals
/// `['0' => 1, '1' => 2]`, and the key order of two objects does not matter (`['a' => 1, 'b' => 2] == ['b' => 2, 'a' => 1]`).
/// A container compared with `true`/`false` is its truthiness, as before; with any other scalar it is not equal.
/// Walks with an explicit stack (deeply nested values cannot overflow it) and compares a pair of shared copies once,
/// like `Value`'s `==`, so values built from shared copies (`$a = [$a, $a]` 64 times) compare in milliseconds.
pub(crate) fn loose_eq(a: &Value, b: &Value) -> bool {
    use std::collections::{HashMap, HashSet};
    /// The address of a shared array or object, `None` when it is not one (only shared pairs can repeat).
    fn shared(v: &Value) -> Option<usize> {
        match v {
            Value::Array(x) if Arc::strong_count(x) > 1 => Some(Arc::as_ptr(x) as usize),
            Value::Object(x) if Arc::strong_count(x) > 1 => Some(Arc::as_ptr(x) as usize),
            _ => None,
        }
    }
    let mut pairs = vec![(a, b)];
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    while let Some((a, b)) = pairs.pop() {
        let both_containers = matches!(a, Value::Array(_) | Value::Object(_))
            && matches!(b, Value::Array(_) | Value::Object(_));
        if !both_containers {
            if !loose_eq_scalar(a, b) {
                return false;
            }
            continue;
        }
        if let (Some(x), Some(y)) = (shared(a), shared(b)) {
            if !seen.insert((x, y)) {
                continue;
            }
        }
        match (a, b) {
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                pairs.extend(x.iter().zip(y.iter()));
            }
            (Value::Object(x), Value::Object(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                if x.iter().zip(y.iter()).all(|((k1, _), (k2, _))| k1 == k2) {
                    pairs.extend(x.iter().zip(y.iter()).map(|((_, v1), (_, v2))| (v1, v2)));
                // same key order: the usual case
                } else {
                    let by_key: HashMap<&str, &Value> =
                        y.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    for (k, v) in x.iter() {
                        match by_key.get(k.as_str()) {
                            Some(w) => pairs.push((v, w)),
                            None => return false,
                        }
                    }
                }
            }
            (Value::Array(arr), Value::Object(obj)) | (Value::Object(obj), Value::Array(arr)) => {
                if arr.len() != obj.len() {
                    return false;
                }
                let by_key: HashMap<&str, &Value> =
                    obj.iter().map(|(k, v)| (k.as_str(), v)).collect();
                for (i, v) in arr.iter().enumerate() {
                    match by_key.get(i.to_string().as_str()) {
                        Some(w) => pairs.push((v, w)),
                        None => return false,
                    }
                }
            }
            _ => unreachable!("both are arrays or objects"),
        }
    }
    true
}

/// `c` in any case: `(INT)` is `(int)`, as in PHP.
fn cast_value(c: &str, v: &Value) -> Result<Value, String> {
    Ok(match c.to_ascii_lowercase().as_str() {
        "int" | "integer" => Value::Int(whole(num(v)?)),
        "float" | "double" => match num(v)? {
            Num::I(i) => Value::Float(i as f64),
            Num::F(f) => Value::Float(f),
        },
        // a boolean is "1" or "0" (PHP: "1" or ""), so it turns back into the same boolean; printing still writes true/false
        "string" => match v {
            Value::Bool(b) => Value::from(if *b { "1" } else { "0" }),
            _ => Value::from(display(v)?),
        },
        "bool" | "boolean" => Value::Bool(truthy(v)),
        // as PHP: `(array) null` is empty, and an object keyed 0, 1, 2, ... in order is a list again (`(array) (object) [1]`)
        "array" => match v {
            Value::Array(_) => v.clone(),
            Value::Null => Value::Array(Arc::new(vec![])),
            Value::Object(o) if o.iter().enumerate().all(|(i, (k, _))| *k == i.to_string()) => {
                Value::Array(Arc::new(o.iter().map(|(_, x)| x.clone()).collect()))
            }
            Value::Object(_) => v.clone(),
            o => Value::Array(Arc::new(vec![o.clone()])),
        },
        "object" => match v {
            Value::Object(_) => v.clone(),
            Value::Array(a) => Value::Object(Arc::new(
                a.iter()
                    .enumerate()
                    .map(|(i, x)| (i.to_string(), x.clone()))
                    .collect(),
            )),
            Value::Null => Value::object(),
            o => Value::Object(Arc::new(vec![("scalar".to_string(), o.clone())])),
        },
        _ => return Err(format!("unknown cast ({c})")),
    })
}

fn binop(op: &str, a: &Value, b: &Value) -> Result<Value, String> {
    Ok(match op {
        "+" | "-" | "*" | "/" | "%" | "**" | "&" | "|" | "^" | "<<" | ">>" => arith(op, a, b)?,
        "." => concat(a, b)?,
        "==" => Value::Bool(loose_eq(a, b)),
        "!=" | "<>" => Value::Bool(!loose_eq(a, b)),
        "===" => Value::Bool(a == b),
        "!==" => Value::Bool(a != b),
        "<" => Value::Bool(compare(a, b) == Some(Ordering::Less)),
        ">" => Value::Bool(compare(a, b) == Some(Ordering::Greater)),
        "<=" => Value::Bool(matches!(
            compare(a, b),
            Some(Ordering::Less | Ordering::Equal)
        )),
        ">=" => Value::Bool(matches!(
            compare(a, b),
            Some(Ordering::Greater | Ordering::Equal)
        )),
        // PHP's spaceship: -1, 0 or 1. 0 exactly when `==` holds (`1 <=> 1.0`, `true <=> 2`, `[1] <=> [1.0]`), otherwise the
        // order of `<`; values `<` cannot order (arrays, NaN) that are not equal give 1, as PHP does for uncomparable values
        "<=>" => Value::Int(if loose_eq(a, b) {
            0
        } else {
            match compare(a, b) {
                Some(Ordering::Less) => -1,
                _ => 1,
            }
        }),
        _ => return Err(format!("unknown operator {op}")),
    })
}

// ---------------------------------------------------------------- interpreter

enum Flow {
    Next,
    Return(Value),
    /// The loops and `switch` still to end.
    Break(usize),
    Continue(usize),
}

impl Flow {
    /// What is left of it after the loop or `switch` it came out of.
    fn outward(self) -> Flow {
        match self {
            Flow::Break(n) => Flow::Break(n - 1),
            Flow::Continue(n) => Flow::Continue(n - 1),
            f => f,
        }
    }
}

/// Deepest nesting of function calls and `require`s.
pub const MAX_DEPTH: usize = 4096;
/// Stack of the interpreter thread. Virtual memory: pages are only used when the recursion gets there.
/// Measured per call level: 19 to 38 KB in a debug build (from a block call up to a call inside foreach/while/if), so
/// MAX_DEPTH (4096) levels need up to about 152 MB of the 256 MB; a release build uses 2.5 to 4.5 KB per level, up to
/// about 18 MB of the 32 MB. Both hold about 7000 levels of the heaviest calls. See "Stack size" in the README.
pub const STACK_SIZE: usize = if cfg!(debug_assertions) {
    256 * 1024 * 1024
} else {
    32 * 1024 * 1024
};
/// Default number of steps (statements and loop iterations) one run may take; config `limit.steps`.
pub const MAX_STEPS: u64 = 5_000_000;

pub struct Interpreter {
    /// Stack size in bytes of the thread that compiles and runs (default `STACK_SIZE`; config `limit.stack.size`).
    pub stack_size: usize,
    /// Stack size that wins over config `limit.stack.size` (the CLI flag `-limit.stack.size=`); the rest of the `limit` config is still checked.
    pub stack_size_override: Option<usize>,
    /// Call depth that wins over config `limit.call.depth` (the CLI flag `-limit.call.depth=`); 1 to `MAX_LIMIT`.
    pub call_depth_override: Option<usize>,
    /// Deepest nesting of function calls and `require`s (default `MAX_DEPTH`; config `limit.call.depth`).
    pub max_depth: usize,
    /// Deepest nesting inside one expression (default `MAX_EXPR_DEPTH`; config `limit.expression.depth`).
    pub max_expr_depth: usize,
    /// Most steps (statements and loop iterations) one run may take (default `MAX_STEPS`; config `limit.steps`).
    pub max_steps: u64,
    /// Largest string, array or output one run may make, in bytes (default `MAX_STRING_SIZE`; config `limit.string.size`).
    pub max_string_size: usize,
    /// String size that wins over config `limit.string.size` (the CLI flag `-limit.string.size=`).
    pub string_size_override: Option<usize>,
    /// Values returned by `config('a.b')`.
    pub config: Data,
    /// Directories searched for `<name>.rax` function files (`<base_dir>/Function` is always searched last).
    pub function_dirs: Vec<PathBuf>,
    /// Directory `require()` paths are relative to; set by `run_file`.
    pub base_dir: PathBuf,
    /// What the last run found that is allowed but probably a mistake, such as `continue` in a `switch`: once for every place.
    pub warnings: Vec<String>,
    warned: HashSet<PathBuf>, // the files whose warnings are in `warnings`
    depth_limit: usize,       // effective call depth of the current run (field or config)
    steps_limit: u64,         // effective step limit of the current run (field or config)
    scopes: Vec<Data>,
    out: Vec<String>,
    funcs: HashMap<String, Arc<FuncDef>>,
    depth: usize,
    steps: u64,
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

impl Interpreter {
    pub fn new() -> Self {
        Interpreter {
            stack_size: STACK_SIZE,
            stack_size_override: None,
            call_depth_override: None,
            max_depth: MAX_DEPTH,
            max_expr_depth: MAX_EXPR_DEPTH,
            max_steps: MAX_STEPS,
            max_string_size: MAX_STRING_SIZE,
            string_size_override: None,
            depth_limit: MAX_DEPTH,
            steps_limit: MAX_STEPS,
            config: Data::new(),
            function_dirs: vec![],
            base_dir: PathBuf::from("."),
            warnings: vec![],
            warned: HashSet::new(),
            scopes: vec![Data::new()],
            out: vec![],
            funcs: HashMap::new(),
            depth: 0,
            steps: 0,
        }
    }

    /// Set a global variable (dotted names allowed).
    pub fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.scopes[0].set(name, value);
    }
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.scopes[0].get(name)
    }

    /// Runs `f` on a thread with a `STACK_SIZE` stack. Every rax call is several nested Rust calls (up to about 38 KB
    /// in a debug build), so `MAX_DEPTH` levels need far more than a default thread (2 MB) or the main thread (8 MB).
    /// Compiling, building the tree and running all happen inside, so the tree is dropped there too.
    fn on_big_stack<R: Send>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<R, String> + Send,
    ) -> Result<R, String> {
        self.warnings.clear();
        self.warned.clear();
        let l = self.limits()?;
        // functions are loaded once per run: the next run may have another directory, other dirs or edited files
        self.funcs.clear();
        self.depth_limit = l.call_depth;
        self.steps_limit = l.steps;
        with_stack(l.stack_size, move || {
            set_expr_limit(l.expression_depth); // the limit is per thread: this is the thread that compiles, builds and runs
            STRING_LIMIT.with(|s| s.set(l.string_size));
            f(self)
        })
    }

    /// Effective limits: the config `limit` entry overrides the fields. Every key is optional:
    /// `"limit": {"stack": {"size": "32M"}, "call": {"depth": 500}, "expression": {"depth": 128}, "steps": 1000000}`,
    /// read as `limit.stack.size`, `limit.call.depth`, `limit.expression.depth` and `limit.steps`.
    fn limits(&self) -> Result<Limits, String> {
        let mut l = Limits {
            stack_size: self.stack_size,
            call_depth: self.max_depth,
            expression_depth: self.max_expr_depth,
            steps: self.max_steps,
            string_size: self.max_string_size,
        };
        /// The one key of a nested entry such as `"call": {"depth": 500}`; `None` when it is not given.
        fn inner<'a>(
            v: &'a Value,
            group: &str,
            key: &str,
            example: &str,
        ) -> Result<Option<&'a Value>, String> {
            let Value::Object(o) = v else {
                return Err(format!(
                    "config 'limit.{group}' must be an object, as in {{\"{key}\": {example}}}"
                ));
            };
            let mut found = None;
            for (k, v) in o.iter() {
                if k == key {
                    found = Some(v)
                } else {
                    return Err(format!("unknown config 'limit.{group}.{k}' (use {key})"));
                }
            }
            Ok(found)
        }
        match self.config.get("limit") {
            None | Some(Value::Null) => {}
            Some(Value::Object(o)) => {
                for (k, v) in o.iter() {
                    match k.as_str() {
                        "stack" => {
                            let Some(v) = inner(v, "stack", "size", "\"32M\"")? else { continue };
                            if self.stack_size_override.is_some() { continue; } // replaced by the override, so not checked
                            let text = match v {
                                Value::Int(n) => n.to_string(),
                                Value::String(s) => s.to_string(),
                                _ => return Err("config 'limit.stack.size' must be a size such as \"32M\" or a number of bytes".into()),
                            };
                            l.stack_size = parse_size(&text).map_err(|e| format!("config 'limit.stack.size': {e}"))?;
                        }
                        "call" => {
                            let Some(v) = inner(v, "call", "depth", "500")? else { continue };
                            if self.call_depth_override.is_some() { continue; } // replaced by the override, so not checked
                            l.call_depth = level(v, "call.depth")?;
                        }
                        "expression" => {
                            let Some(v) = inner(v, "expression", "depth", "128")? else { continue };
                            l.expression_depth = level(v, "expression.depth")?;
                        }
                        "string" => {
                            let Some(v) = inner(v, "string", "size", "\"256M\"")? else { continue };
                            if self.string_size_override.is_some() { continue; } // replaced by the override, so not checked
                            let text = match v {
                                Value::Int(n) => n.to_string(),
                                Value::String(s) => s.to_string(),
                                _ => return Err("config 'limit.string.size' must be a size such as \"256M\" or a number of bytes".into()),
                            };
                            l.string_size = parse_string_size(&text).map_err(|e| format!("config 'limit.string.size': {e}"))?;
                        }
                        "steps" => l.steps = match v {
                            Value::Int(n) if *n >= 1 => *n as u64,
                            _ => return Err("config 'limit.steps' must be a positive integer".into()),
                        },
                        other => return Err(format!("unknown config 'limit.{other}' (use stack.size, call.depth, expression.depth, string.size or steps)")),
                    }
                }
            }
            Some(_) => return Err("config 'limit' must be an object".into()),
        }
        if let Some(s) = self.stack_size_override {
            l.stack_size = s;
        }
        if let Some(d) = self.call_depth_override {
            l.call_depth = d;
        }
        if let Some(s) = self.string_size_override {
            l.string_size = s;
        }
        Ok(l)
    }

    pub fn run_file(&mut self, path: impl AsRef<Path>) -> Result<String, String> {
        let path = path.as_ref().to_path_buf();
        self.on_big_stack(move |me| {
            if let Some(parent) = path.parent() {
                me.base_dir = parent.to_path_buf();
            }
            let blocks = me.declared_blocks()?;
            let nodes = me.load(&path, blocks.as_ref(), load_nodes)?;
            me.run_nodes(&nodes)
        })
    }

    pub fn run_source(&mut self, src: &str) -> Result<String, String> {
        self.on_big_stack(|me| {
            let blocks = me.declared_blocks()?;
            let nodes = build_with(&compile(src)?, blocks.as_ref(), &mut me.warnings)?;
            me.run_nodes(&nodes)
        })
    }

    /// Run an already compiled json structure.
    pub fn run_value(&mut self, compiled: &Value) -> Result<String, String> {
        self.on_big_stack(|me| {
            let blocks = me.declared_blocks()?;
            let nodes = build_with(compiled, blocks.as_ref(), &mut me.warnings)?;
            me.run_nodes(&nodes)
        })
    }

    fn run_nodes(&mut self, nodes: &[Node]) -> Result<String, String> {
        self.steps = 0;
        self.out.push(String::new());
        let r = self.exec_block(nodes);
        let s = self.out.pop().unwrap_or_default();
        r?;
        Ok(s)
    }

    /// Blocks declared in the config `block` entry, as block name -> function name.
    /// `"block": ["script", "style"]` maps each name to itself; `"block": {"css": "html.style"}` maps to another function.
    /// `None` when the config has no `block` entry (every call with a closing tag is then a block).
    fn declared_blocks(&self) -> Result<Option<Blocks>, String> {
        let mut map = Blocks::new();
        match self.config.get("block") {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::Array(a)) => {
                for v in a.iter() {
                    let n = v
                        .as_str()
                        .ok_or("config 'block' list must contain only names")?;
                    map.insert(n.to_string(), n.to_string());
                }
            }
            Some(Value::Object(o)) => {
                for (k, v) in o.iter() {
                    let f = v
                        .as_str()
                        .ok_or_else(|| format!("config 'block.{k}' must be a function name"))?;
                    map.insert(k.clone(), f.to_string());
                }
            }
            Some(_) => {
                return Err(
                    "config 'block' must be a list of names or a name => function map".into(),
                )
            }
        }
        Ok(Some(map))
    }

    fn scope(&self) -> &Data {
        self.scopes.last().expect("scope")
    }
    /// Adds printed text to the current output (the page, a function's text or a block's content), within the string size limit.
    fn emit(&mut self, s: &str) -> Result<(), String> {
        if let Some(b) = self.out.last_mut() {
            if b.len() + s.len() > string_limit() {
                return Err(too_long("output"));
            }
            b.push_str(s);
        }
        Ok(())
    }

    fn exec_block(&mut self, nodes: &[Node]) -> Result<Flow, String> {
        for n in nodes {
            match self.exec(n)? {
                Flow::Next => {}
                f => return Ok(f),
            }
        }
        Ok(Flow::Next)
    }

    fn exec(&mut self, n: &Node) -> Result<Flow, String> {
        stack_check()?;
        self.steps += 1;
        if self.steps > self.steps_limit {
            return Err("step limit exceeded (infinite loop?)".into());
        }
        self.exec_inner(n).map_err(|e| match node_line(n) {
            Some(l) if !e.contains("(line ") => format!("{e} (line {l})"),
            _ => e,
        })
    }

    fn exec_inner(&mut self, n: &Node) -> Result<Flow, String> {
        match n {
            Node::Text(t) => self.emit(t)?,
            // `$s .= text` appends in place when nothing else shares the string, so building a long string in a loop
            // is linear; reading the old value first (as below) would hold a second reference and force a copy each time
            Node::Var {
                op,
                name,
                index,
                cast: None,
                value: Some(e),
                ..
            } if index.is_empty() && op.as_deref() == Some(".=") => {
                let rhs = display(&self.eval(e)?)?;
                let scope = self.scopes.last_mut().expect("scope");
                match scope.get_mut(name) {
                    Some(Value::String(s)) => {
                        check_len(s.len() + rhs.len())?;
                        Arc::make_mut(s).push_str(&rhs) // copies once if `$t = $s` shares it
                    }
                    _ => {
                        let cur = match scope.get(name) {
                            Some(v) => display(v)?,
                            None => String::new(),
                        };
                        check_len(cur.len() + rhs.len())?;
                        scope.set(name, Value::from(cur + &rhs));
                    }
                }
            }
            // `$r[] = value` and `$r['x'][] = value`
            Node::Var {
                op,
                name,
                index,
                cast: None,
                value: Some(e),
                ..
            } if op.as_deref() == Some("[]=") => {
                let path = self.element_path(index)?;
                let keys: Vec<&str> = path.iter().map(String::as_str).collect();
                let item = self.eval(e)?;
                append(
                    element(self.scopes.last_mut().expect("scope"), name, &keys)?,
                    item,
                    name,
                )?;
            }
            Node::Var {
                is_not,
                op,
                name,
                index,
                cast,
                value,
                ..
            } => {
                let path = self.element_path(index)?;
                let keys: Vec<&str> = path.iter().map(String::as_str).collect();
                let cur = self
                    .scope()
                    .get(name)
                    .and_then(|v| v.get_path(&keys))
                    .cloned();
                match op.as_deref() {
                    None => {
                        let mut v = cur.unwrap_or(Value::Null);
                        if let Some(c) = cast {
                            v = cast_value(c, &v)?;
                        }
                        let s = match is_not {
                            Some(not) => display(&Value::Bool(truthy(&v) != *not))?,
                            None => display(&v)?,
                        };
                        self.emit(&s)?;
                    }
                    Some(o) => {
                        let cur_v = cur.unwrap_or(Value::Null);
                        let new = match o {
                            // as PHP: booleans do not change, `null++` is 1 and `null--` stays null
                            // the right side is not evaluated, as in PHP
                            "??=" if !cur_v.is_null() => cur_v,
                            "++" | "--"
                                if matches!(cur_v, Value::Bool(_))
                                    || (o == "--" && cur_v.is_null()) =>
                            {
                                cur_v
                            }
                            // always a number: `+` would append to a string (`'5'` would become `51`); null counts as 0
                            "++" | "--" => {
                                let n = match num(&cur_v)? {
                                    Num::I(i) => Value::Int(i),
                                    Num::F(f) => Value::Float(f),
                                };
                                arith(if o == "++" { "+" } else { "-" }, &n, &Value::Int(1))?
                            }
                            _ => {
                                let e = value.as_ref().ok_or("missing value")?;
                                let rhs = self.eval(e)?;
                                match o {
                                    "=" => rhs,
                                    "+=" => arith("+", &cur_v, &rhs)?,
                                    "-=" => arith("-", &cur_v, &rhs)?,
                                    "*=" => arith("*", &cur_v, &rhs)?,
                                    "**=" => arith("**", &cur_v, &rhs)?,
                                    "/=" => arith("/", &cur_v, &rhs)?,
                                    "%=" => arith("%", &cur_v, &rhs)?,
                                    ".=" => concat(&cur_v, &rhs)?,
                                    "&=" | "|=" | "^=" | "<<=" | ">>=" => {
                                        arith(&o[..o.len() - 1], &cur_v, &rhs)?
                                    }
                                    "??=" => rhs,
                                    _ => return Err(format!("unknown operator {o}")),
                                }
                            }
                        };
                        let new = match cast {
                            Some(c) => cast_value(c, &new)?,
                            None => new,
                        };
                        let scope = self.scopes.last_mut().expect("scope");
                        if keys.is_empty() {
                            scope.set(name, new);
                        } else {
                            *element(scope, name, &keys)? = new;
                        }
                    }
                }
            }
            Node::Call { name, args, .. } => {
                let mut vals = vec![];
                for a in args {
                    vals.push(self.eval(a)?);
                }
                let r = self.call(name, vals)?;
                if !r.is_null() {
                    let s = display(&r)?;
                    self.emit(&s)?;
                }
            }
            Node::Block {
                function,
                args,
                body,
                ..
            } => {
                let mut vals = vec![];
                for a in args {
                    vals.push(self.eval(a)?);
                }
                self.out.push(String::new());
                let flow = self.exec_block(body);
                let content = self.out.pop().unwrap_or_default();
                match flow? {
                    Flow::Next => {}
                    other => return Ok(other),
                }
                let r = self.call_with(function, vals, Some(content))?;
                if !r.is_null() {
                    let s = display(&r)?;
                    self.emit(&s)?;
                }
            }
            Node::Expr { e, .. } => {
                let v = self.eval(e)?;
                if !v.is_null() {
                    let s = display(&v)?;
                    self.emit(&s)?;
                }
            }
            Node::Run { e, .. } => {
                let v = self.eval(e)?;
                // the text a `void` function printed; it has no value that could be dropped
                if let (Expr::Call(name, _), Value::String(s)) = (e, &v) {
                    if self
                        .funcs
                        .get(name)
                        .is_some_and(|f| f.returns.allows("void"))
                    {
                        self.emit(s)?;
                    }
                }
            }
            Node::Return { e, .. } => {
                let v = match e {
                    Some(e) => self.eval(e)?,
                    None => Value::Null,
                };
                return Ok(Flow::Return(v));
            }
            Node::If { branches, els, .. } => {
                for (cond, body) in branches {
                    let c = self.eval(cond)?;
                    if truthy(&c) {
                        return self.exec_block(body);
                    }
                }
                return self.exec_block(els);
            }
            Node::Switch { value, cases, .. } => {
                let value = self.eval(value)?;
                // the first that is equal, and otherwise `default`, wherever that is
                let mut found = None;
                for (i, (case, _)) in cases.iter().enumerate() {
                    if let Some(case) = case {
                        if loose_eq(&value, &self.eval(case)?) {
                            found = Some(i);
                            break;
                        }
                    }
                }
                let found = found.or_else(|| cases.iter().position(|(case, _)| case.is_none()));
                // from there on through all that follow, until a `break` or, the same here as in PHP, a `continue`
                for (_, body) in found.map_or(&[][..], |i| &cases[i..]) {
                    match self.exec_block(body)? {
                        Flow::Next => {}
                        Flow::Break(1) | Flow::Continue(1) => break,
                        f => return Ok(f.outward()),
                    }
                }
            }
            Node::Foreach {
                expr,
                key,
                value,
                body,
                ..
            } => {
                let items: Vec<(Value, Value)> = match &self.eval(expr)? {
                    Value::Array(a) => a
                        .iter()
                        .enumerate()
                        .map(|(i, x)| (Value::Int(i as i64), x.clone()))
                        .collect(),
                    Value::Object(o) => o.iter().map(|(k, x)| (key_value(k), x.clone())).collect(),
                    Value::Null => vec![],
                    _ => return Err("foreach expects an array or object".into()),
                };
                for (k, x) in items {
                    self.steps += 1;
                    if self.steps > self.steps_limit {
                        return Err("step limit exceeded (infinite loop?)".into());
                    }
                    let scope = self.scopes.last_mut().expect("scope");
                    scope.set(value, x);
                    if let Some(key) = key {
                        scope.set(key, k);
                    }
                    match self.exec_block(body)? {
                        Flow::Next | Flow::Continue(1) => {}
                        Flow::Break(1) => break,
                        f => return Ok(f.outward()),
                    }
                }
            }
            Node::For {
                init,
                cond,
                step,
                body,
                ..
            } => {
                if let Some(i) = init {
                    self.exec_inner(i)?;
                }
                loop {
                    self.steps += 1;
                    if self.steps > self.steps_limit {
                        return Err("step limit exceeded (infinite loop?)".into());
                    }
                    if let Some(c) = cond {
                        let v = self.eval(c)?;
                        if !truthy(&v) {
                            break;
                        }
                    }
                    match self.exec_block(body)? {
                        Flow::Next | Flow::Continue(1) => {}
                        Flow::Break(1) => break,
                        f => return Ok(f.outward()),
                    }
                    if let Some(s) = step {
                        self.exec_inner(s)?;
                    }
                }
            }
            Node::While { cond, body, .. } => loop {
                self.steps += 1;
                if self.steps > self.steps_limit {
                    return Err("step limit exceeded (infinite loop?)".into());
                }
                let c = self.eval(cond)?;
                if !truthy(&c) {
                    break;
                }
                match self.exec_block(body)? {
                    Flow::Next | Flow::Continue(1) => {}
                    Flow::Break(1) => break,
                    f => return Ok(f.outward()),
                }
            },
            Node::Break(n) => return Ok(Flow::Break(*n)),
            Node::Continue(n) => return Ok(Flow::Continue(*n)),
            Node::JumpBy {
                is_break,
                levels,
                around,
                ..
            } => {
                let name = if *is_break { "break" } else { "continue" };
                let levels = match self.eval(levels)? {
                    Value::Int(n) => jump_levels(name, n, *around)?,
                    v => {
                        return Err(format!(
                            "{name} takes a whole number from 1, not {}",
                            type_name(&v)
                        ))
                    }
                };
                return Ok(if *is_break {
                    Flow::Break(levels)
                } else {
                    Flow::Continue(levels)
                });
            }
            Node::Function { .. } => {
                return Err("function() can only be used in its own function file".into())
            }
        }
        Ok(Flow::Next)
    }

    /// The keys of `$a[$k]['x']` as a path. A `.` in a key separates two keys, as in `Data::set`, so that every element
    /// can be read as `$a.x.y`. `true` is the key `1`, `false` is `0` and null is `""`, as in PHP.
    fn element_path(&mut self, index: &[Expr]) -> Result<Vec<String>, String> {
        let mut path = vec![];
        for k in index {
            key_path(&self.eval(k)?, &mut path)?;
        }
        Ok(path)
    }

    fn eval(&mut self, e: &Expr) -> Result<Value, String> {
        if !matches!(e, Expr::Lit(_) | Expr::Var(_)) {
            stack_check()?;
        } // only the kinds that go deeper
        Ok(match e {
            Expr::Lit(v) => v.clone(),
            Expr::Var(n) => self.scope().get(n).cloned().unwrap_or(Value::Null),
            Expr::Call(name, args) => {
                let mut vals = vec![];
                for a in args {
                    vals.push(self.eval(a)?);
                }
                self.call(name, vals)?
            }
            Expr::Item(v, key) => {
                let v = self.eval(v)?;
                item(&v, &self.eval(key)?)?
            }
            Expr::Array(items) => {
                let keyed = items.iter().any(|(k, _)| k.is_some());
                if keyed {
                    let mut out: Vec<(String, Value)> = vec![];
                    for (idx, (k, v)) in items.iter().enumerate() {
                        let key = match k {
                            Some(k) => display(&self.eval(k)?)?,
                            None => idx.to_string(),
                        };
                        let val = self.eval(v)?;
                        match out.iter_mut().find(|(ek, _)| *ek == key) {
                            Some(slot) => slot.1 = val,
                            None => out.push((key, val)),
                        }
                    }
                    Value::Object(out.into())
                } else {
                    let mut out = vec![];
                    for (_, v) in items {
                        out.push(self.eval(v)?);
                    }
                    Value::Array(out.into())
                }
            }
            Expr::Unary(op, x) => {
                let v = self.eval(x)?;
                match op.as_str() {
                    c if c.starts_with('(') => cast_value(&c[1..c.len() - 1], &v)?,
                    "!" => Value::Bool(!truthy(&v)),
                    "~" => Value::Int(!whole(num(&v)?)),
                    // as PHP, `-$x` is `$x * -1`: `-0.0` keeps its sign (`0 - 0.0` would be `0.0`)
                    "-" => arith("*", &v, &Value::Int(-1))?,
                    _ => match num(&v)? {
                        Num::I(i) => Value::Int(i),
                        Num::F(f) => Value::Float(f),
                    },
                }
            }
            Expr::Bin(op, a, b) => match op.as_str() {
                "&&" => {
                    let l = self.eval(a)?;
                    if !truthy(&l) {
                        Value::Bool(false)
                    } else {
                        Value::Bool(truthy(&self.eval(b)?))
                    }
                }
                "||" => {
                    let l = self.eval(a)?;
                    if truthy(&l) {
                        Value::Bool(true)
                    } else {
                        Value::Bool(truthy(&self.eval(b)?))
                    }
                }
                "??" => {
                    let l = self.eval(a)?;
                    if l.is_null() {
                        self.eval(b)?
                    } else {
                        l
                    }
                }
                "?:" => {
                    let l = self.eval(a)?;
                    if truthy(&l) {
                        l
                    } else {
                        self.eval(b)?
                    }
                }
                _ => {
                    let l = self.eval(a)?;
                    let r = self.eval(b)?;
                    binop(op, &l, &r)?
                }
            },
            Expr::Ternary(c, a, b) => {
                let cv = self.eval(c)?;
                if truthy(&cv) {
                    self.eval(a)?
                } else {
                    self.eval(b)?
                }
            }
        })
    }

    // ------------------------------------------------------------ calls

    fn call(&mut self, name: &str, args: Vec<Value>) -> Result<Value, String> {
        self.call_with(name, args, None)
    }

    /// `content` is the rendered body of a block call, exposed to the function as `$content`.
    fn call_with(
        &mut self,
        name: &str,
        args: Vec<Value>,
        content: Option<String>,
    ) -> Result<Value, String> {
        // exactly one: an extra argument (`upper($a, $b)`) is a mistake, not something to ignore
        let one = |args: &[Value]| -> Result<Value, String> {
            match args {
                [a] => Ok(a.clone()),
                _ => Err(format!("{name}() expects 1 argument, got {}", args.len())),
            }
        };
        match name {
            "count" => Ok(Value::Int(match &one(&args)? {
                Value::Array(a) => a.len(),
                Value::Object(o) => o.len(),
                _ => 0,
            } as i64)),
            "length" => Ok(Value::Int(match &one(&args)? {
                Value::Array(a) => a.len(),
                Value::Object(o) => o.len(),
                v => display(v)?.chars().count(),
            } as i64)),
            // a few characters grow when changing case (`ß` → `SS`), so the result is checked too
            "upper" => {
                let s = display(&one(&args)?)?.to_uppercase();
                check_len(s.len())?;
                Ok(Value::from(s))
            }
            "lower" => {
                let s = display(&one(&args)?)?.to_lowercase();
                check_len(s.len())?;
                Ok(Value::from(s))
            }
            "json" => Ok(Value::from(
                one(&args)?
                    .to_json_max(false, string_limit())
                    .ok_or_else(|| too_long("string"))?,
            )),
            "type" => Ok(Value::from(type_name(&one(&args)?))),
            "config" => Ok(self
                .config
                .get(&display(&one(&args)?)?)
                .cloned()
                .unwrap_or(Value::Null)),
            // binary search in a sorted list (search.rs), ported from the PHP traits
            "array.binarysearch.record" => crate::search::record(&args),
            "array.binarysearch.list" => crate::search::list(&args),
            "require" => {
                // `require(file)` shares the variables of the caller; `require(file, data)` gives the file its own, filled from `data`
                let (file, data) = match &args[..] {
                    [f] => (f, None),
                    [f, d] => (f, Some(match d {
                        Value::Object(_) => Data::from_value(d.clone()),
                        Value::Array(a) if a.is_empty() => Data::new(), // `[]`: no variables
                        _ => return Err("require() expects an object of variables as argument 2, as in ['name' => 1]".into()),
                    })),
                    _ => return Err(format!("require() expects 1 or 2 arguments, got {}", args.len())),
                };
                let p = display(file)?;
                let path = if Path::new(&p).is_absolute() {
                    PathBuf::from(&p)
                } else {
                    self.base_dir.join(&p)
                };
                let blocks = self.declared_blocks()?;
                let nodes = self.load(&path, blocks.as_ref(), load_nodes)?;
                if self.depth >= self.depth_limit {
                    return Err("recursion limit exceeded".into());
                }
                self.depth += 1;
                let own_scope = data.is_some();
                if let Some(d) = data {
                    self.scopes.push(d);
                }
                let r = self.exec_block(&nodes);
                if own_scope {
                    self.scopes.pop();
                }
                self.depth -= 1;
                r.map(|_| Value::Null)
            }
            _ => {
                let def = self.load_function(name)?;
                self.invoke(name, &def, args, content)
            }
        }
    }

    /// Reads a file with `read`. Its warnings count once, also when it is read again.
    fn load(
        &mut self,
        path: &Path,
        blocks: Option<&Blocks>,
        read: fn(&Path, Option<&Blocks>, &mut Vec<String>) -> Result<Vec<Node>, String>,
    ) -> Result<Vec<Node>, String> {
        let mut warnings = vec![];
        let nodes = read(path, blocks, &mut warnings);
        if !warnings.is_empty() && self.warned.insert(path.to_path_buf()) {
            let file = path.display();
            self.warnings
                .extend(warnings.iter().map(|w| format!("{file}: {w}")));
        }
        nodes
    }

    fn load_function(&mut self, name: &str) -> Result<Arc<FuncDef>, String> {
        if let Some(f) = self.funcs.get(name) {
            return Ok(f.clone());
        }
        let mut dirs = self.function_dirs.clone();
        dirs.push(self.base_dir.join("Function"));
        for dir in dirs {
            let path = dir.join(format!("{name}.rax"));
            if !path.is_file() {
                continue;
            }
            let blocks = self.declared_blocks()?;
            let nodes = self
                .load(&path, blocks.as_ref(), load_function_nodes)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let mut found: Option<Arc<FuncDef>> = None;
            for n in nodes {
                if let Node::Function { line, def } = n {
                    if found.is_some() {
                        return Err(format!(
                            "{}: a second function(...): a file holds one function (line {line})",
                            path.display()
                        ));
                    }
                    found = Some(def);
                }
            }
            if let Some(f) = found {
                self.funcs.insert(name.to_string(), f.clone());
                return Ok(f);
            }
            return Err(format!(
                "{}: no function: write function($a): string {{ ... }}",
                path.display()
            ));
        }
        Err(format!("unknown function '{name}'"))
    }

    fn invoke(
        &mut self,
        name: &str,
        def: &FuncDef,
        args: Vec<Value>,
        content: Option<String>,
    ) -> Result<Value, String> {
        if self.depth >= self.depth_limit {
            return Err(format!("recursion limit exceeded in {name}()"));
        }
        self.depth += 1;
        self.scopes.push(Data::new());
        self.out.push(String::new());
        let r = self.invoke_inner(name, def, args, content);
        let buf = self.out.pop().unwrap_or_default();
        self.scopes.pop();
        self.depth -= 1;
        match r? {
            // `{{return}}` in a `void` function only ends it: what it printed stays
            Flow::Return(Value::Null) if def.returns.allows("void") => {
                def.returns.printed(name, buf)
            }
            Flow::Return(v) => def.returns.check(name, v),
            _ => def.returns.printed(name, buf),
        }
    }

    fn invoke_inner(
        &mut self,
        name: &str,
        def: &FuncDef,
        mut args: Vec<Value>,
        content: Option<String>,
    ) -> Result<Flow, String> {
        for (i, param) in def.params.iter().enumerate() {
            let pname = &param.name;
            let mut v = match (args.get(i), &param.default) {
                (Some(v), _) => v.clone(),
                (None, Some(d)) => self.eval(d)?,
                (None, None) => return Err(format!("missing argument ${pname} for {name}()")),
            };
            if let Some(kind) = &param.kind {
                v = kind.accept(v).map_err(|got| {
                    format!("{name}() expects {} for ${pname}, not {got}", kind.text)
                })?;
                // `$arguments` has the int that became a float too
                if let Some(arg) = args.get_mut(i) {
                    *arg = v.clone();
                }
            }
            self.scopes.last_mut().expect("scope").set(pname, v);
        }
        if let Some(c) = content {
            self.scopes.last_mut().expect("scope").set("content", c);
        }
        self.scopes
            .last_mut()
            .expect("scope")
            .set("arguments", Value::Array(args.into()));
        self.exec_block(&def.body).map_err(|e| add_frame(e, name))
    }
}

/// A key as `foreach` gives it: an int when it is written as one, as in PHP (`5` and `-5`, not `05`, `-0` or `1.5`).
fn key_value(key: &str) -> Value {
    match key.parse::<i64>() {
        Ok(i) if i.to_string() == key => Value::Int(i),
        _ => Value::from(key.to_string()),
    }
}

/// Adds the keys that `key` stands for to `path` (see `element_path`).
fn key_path(key: &Value, path: &mut Vec<String>) -> Result<(), String> {
    let key = match key {
        Value::Bool(b) => i64::from(*b).to_string(),
        Value::Array(_) | Value::Object(_) => return Err("an array cannot be a key".into()),
        v => display(v)?,
    };
    let from = path.len();
    path.extend(key.split('.').filter(|k| !k.is_empty()).map(str::to_string));
    if path.len() == from {
        path.push(key);
    }
    Ok(())
}

/// `v[key]`, as PHP: an item of an array, or a character of a string (from the end when negative); null when there is none.
fn item(v: &Value, key: &Value) -> Result<Value, String> {
    if let Value::String(s) = v {
        let i = whole(
            num(key)
                .map_err(|_| "a character of a string needs a number as its key".to_string())?,
        );
        let n = if i < 0 {
            s.chars().count() as i64 + i
        } else {
            i
        };
        let found = usize::try_from(n).ok().and_then(|n| s.chars().nth(n));
        return Ok(found.map_or(Value::Null, |c| Value::from(c.to_string())));
    }
    let mut path = vec![];
    key_path(key, &mut path)?;
    Ok(
        v.get_path(&path.iter().map(String::as_str).collect::<Vec<_>>())
            .cloned()
            .unwrap_or(Value::Null),
    )
}

/// The element at `keys` of the variable `name`, to write to. What does not exist yet (or is null or false) becomes an
/// array on the way, as in PHP; a number, a string or `true` has no elements.
fn element<'a>(scope: &'a mut Data, name: &str, keys: &[&str]) -> Result<&'a mut Value, String> {
    if scope.get(name).is_none() {
        scope.set(name, Value::Null);
    }
    let mut cur = scope
        .get_mut(name)
        .ok_or_else(|| format!("cannot set an element of ${name}"))?;
    for key in keys {
        let size = match cur {
            Value::Null | Value::Bool(false) => {
                *cur = Value::array(vec![]);
                0
            }
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            other => {
                return Err(format!(
                    "cannot set an element of ${name}: {} has no elements",
                    kind(other)
                ))
            }
        };
        if cur.get_path(&[key]).is_none() {
            check_array(size + 1)?;
            cur.set_path(&[key], Value::Null); // a key that does not follow on makes a list an object
        }
        cur = cur.get_path_mut(&[key]).expect("just made");
    }
    Ok(cur)
}

/// `$r[] = value` in place, as in PHP: to an array; to an object (a sparse array) under the next index (the largest
/// index + 1, or 0); null or false becomes a list of the one value.
fn append(slot: &mut Value, item: Value, name: &str) -> Result<(), String> {
    match slot {
        Value::Array(a) => {
            check_array(a.len() + 1)?;
            Arc::make_mut(a).push(item); // copies once if `$s = $r` shares it
        }
        Value::Object(o) => {
            check_array(o.len() + 1)?;
            let next = o
                .iter()
                .filter_map(|(k, _)| k.parse::<i64>().ok().filter(|n| n.to_string() == *k)) // an index as PHP keys it: `5`, not `05` or `+5`
                .max()
                .map_or(Ok(0), |m| {
                    m.checked_add(1).ok_or_else(|| {
                        format!("cannot append to ${name}: the next index is past {m}")
                    })
                })?;
            Arc::make_mut(o).push((next.to_string(), item));
        }
        Value::Null | Value::Bool(false) => *slot = Value::array(vec![item]),
        other => {
            return Err(format!(
                "cannot append to ${name}: it is {} ([] appends to an array, an object or null)",
                kind(other)
            ))
        }
    }
    Ok(())
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Bool(_) => "true",
        Value::Int(_) => "an int",
        Value::Float(_) => "a float",
        _ => "a string",
    }
}

fn load_nodes(
    path: &Path,
    blocks: Option<&Blocks>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Node>, String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let compiled = if path.extension().map_or(false, |e| e == "json") {
        json::parse(&src)?
    } else if is_function_file(path) {
        compile_function_here(&src)?
    } else {
        compile(&src)?
    };
    build_with(&compiled, blocks, warnings)
}

/// The nodes of a function file, whatever the name of its folder is.
fn load_function_nodes(
    path: &Path,
    blocks: Option<&Blocks>,
    warnings: &mut Vec<String>,
) -> Result<Vec<Node>, String> {
    let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    build_with(&compile_function_here(&src)?, blocks, warnings)
}

/// Appends `(in name())` to an error. Only the innermost `MAX_FRAMES` frames are listed, so a recursion
/// error does not repeat the function name once per level.
fn add_frame(e: String, name: &str) -> String {
    const MAX_FRAMES: usize = 5;
    if e.ends_with(" ...") {
        return e;
    }
    if e.matches(" (in ").count() >= MAX_FRAMES {
        return format!("{e} ...");
    }
    format!("{e} (in {name}())")
}

/// Runs `f` on a thread with a `STACK_SIZE` stack (see `Interpreter::on_big_stack`).
pub(crate) fn with_big_stack<R: Send>(
    f: impl FnOnce() -> Result<R, String> + Send,
) -> Result<R, String> {
    with_stack(STACK_SIZE, f)
}

/// Runs `f` on a thread with a stack of `size` bytes.
pub(crate) fn with_stack<R: Send>(
    size: usize,
    f: impl FnOnce() -> Result<R, String> + Send,
) -> Result<R, String> {
    std::thread::scope(|s| {
        let handle = std::thread::Builder::new()
            .name("raxon-interpreter".into())
            .stack_size(size)
            .spawn_scoped(s, move || {
                guard_stack(size);
                f().map_err(rename_limits)
            })
            .map_err(|e| {
                format!(
                    "cannot start the interpreter thread ({} MB stack): {e}",
                    size >> 20
                )
            })?;
        match handle.join() {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// Smallest accepted `-limit.stack.size`.
pub const MIN_STACK_SIZE: usize = 1024 * 1024;

/// Parses a stack size: bytes (`33554432`) or with a suffix `K`, `M`, `G` (`32M`, `2g`, `512k`, `32MB`); at least 1 MB.
pub fn parse_size(s: &str) -> Result<usize, String> {
    parse_bytes(s, "stack size", "32M", MIN_STACK_SIZE, "1M")
}

/// Smallest accepted `limit.string.size`.
pub const MIN_STRING_SIZE: usize = 1024;

/// Parses a string size, written like a stack size (`256M`, `1G`, `65536`); at least 1 KB.
pub fn parse_string_size(s: &str) -> Result<usize, String> {
    parse_bytes(s, "string size", "256M", MIN_STRING_SIZE, "1K")
}

/// A number of bytes, with an optional `K`, `M` or `G` suffix; `what` names it in the errors.
fn parse_bytes(
    s: &str,
    what: &str,
    example: &str,
    min: usize,
    min_text: &str,
) -> Result<usize, String> {
    let t = s.trim();
    let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (num, suffix) = t.split_at(digits);
    let unit: usize = match suffix.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        "g" | "gb" => 1024 * 1024 * 1024,
        _ => {
            return Err(format!(
                "invalid {what} '{s}' (use bytes or a K, M or G suffix, e.g. {example})"
            ))
        }
    };
    let n: usize = num.parse().map_err(|_| {
        format!("invalid {what} '{s}' (use bytes or a K, M or G suffix, e.g. {example})")
    })?;
    let bytes = n
        .checked_mul(unit)
        .ok_or_else(|| format!("{what} '{s}' is too large"))?;
    if bytes > isize::MAX as usize {
        return Err(format!("{what} '{s}' is too large"));
    }
    if bytes < min {
        return Err(format!("{what} '{s}' is too small (minimum {min_text})"));
    }
    Ok(bytes)
}

/// The limits of one run.
struct Limits {
    stack_size: usize,
    call_depth: usize,
    expression_depth: usize,
    steps: u64,
    string_size: usize,
}

/// Highest accepted `limit.call.depth` / `limit.expression.depth`.
pub const MAX_LIMIT: i64 = 100_000;

fn level(v: &Value, key: &str) -> Result<usize, String> {
    match v {
        Value::Int(n) if (1..=MAX_LIMIT).contains(n) => Ok(*n as usize),
        _ => Err(format!(
            "config 'limit.{key}' must be an integer from 1 to {MAX_LIMIT}"
        )),
    }
}

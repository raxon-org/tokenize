//! `.rax` source -> token structure, by the crate `raxon_tokenize`. That crate has a `Value` of its own; here its result
//! becomes the `raxon_data::Value` the interpreter works with, the same as when a compiled `.json` file is read.
use raxon_data::Value;
use raxon_tokenize::{expr::stack_check, Value as Token};

/// Compiles on a thread with a large stack, so the nesting limit is safe on any caller thread.
pub fn compile(source: &str) -> Result<Value, String> {
    crate::interp::with_big_stack(|| compile_here(source))
}

/// Compiles on the current thread, with its expression limit and stack guard.
pub(crate) fn compile_here(source: &str) -> Result<Value, String> {
    value(&raxon_tokenize::parser::compile_here(source)?)
}

/// `compile_here` for a function file, which is code without tags.
pub(crate) fn compile_function_here(source: &str) -> Result<Value, String> {
    value(&raxon_tokenize::parser::compile_function_here(source)?)
}

fn value(token: &Token) -> Result<Value, String> {
    stack_check()?;
    Ok(match token {
        Token::Null => Value::Null,
        Token::Bool(b) => Value::Bool(*b),
        Token::Int(i) => Value::Int(*i),
        Token::Float(f) => Value::Float(*f),
        Token::String(s) => Value::String(s.clone()),
        Token::Array(a) => Value::array(a.iter().map(value).collect::<Result<_, _>>()?),
        Token::Object(o) => Value::object_from(
            o.iter()
                .map(|(k, v)| Ok((k.clone(), value(v)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

/// The errors of the tokenizer name its own command line options; here the limits have other names.
pub(crate) fn rename_limits(e: String) -> String {
    e.replace(
        "(raise it with -limit.nesting=)",
        "(raise limit.expression.depth)",
    )
    .replace(
        "(raise it with -limit.memory=, e.g. -limit.memory=64M)",
        "(raise limit.stack.size)",
    )
}

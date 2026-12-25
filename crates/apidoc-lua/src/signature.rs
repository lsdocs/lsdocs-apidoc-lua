//! Signatures, as the annotations of Lua write them.

use lsdocs_apidoc::{Item, ItemKind, Param, Signature};

/// The signature of `item`: `shapes.area(s: Square): number`,
/// `Square:scale(by: number)`, `class Square: Shape`, `Mode = "r" | "w"`.
pub(crate) fn signature(item: &Item) -> String {
    let signature = item.signature.clone().unwrap_or_default();
    if let Some(text) = signature.text {
        return text;
    }
    let generics = match signature.generics.as_slice() {
        [] => String::new(),
        some => format!("<{}>", some.join(", ")),
    };
    let name = item.path.last().map(String::as_str).unwrap_or_default();
    let qualified = qualified(&item.path, item.kind == ItemKind::Method);
    match &item.kind {
        kind if kind.is_module() => format!("module {}", item.qualified(".")),
        kind if kind.is_callable() => {
            let mut out = String::new();
            for modifier in &signature.modifiers {
                out.push_str(modifier);
                out.push(' ');
            }
            out.push_str(&qualified);
            out.push_str(&generics);
            out.push_str(&call(&signature));
            out
        }
        ItemKind::Class => {
            let bases = match item.bases.as_slice() {
                [] => String::new(),
                some => format!(": {}", some.join(", ")),
            };
            format!("class {}{generics}{bases}", item.qualified("."))
        }
        ItemKind::Enum => {
            let key = if item.extra.contains_key("key") {
                "(key) "
            } else {
                ""
            };
            format!("enum {key}{}", item.qualified("."))
        }
        ItemKind::TypeAlias => match &item.ty {
            Some(ty) => format!("alias {}{generics} = {ty}", item.qualified(".")),
            None => format!("alias {}{generics}", item.qualified(".")),
        },
        ItemKind::Variant => typed(name.to_owned(), item),
        _ => typed(qualified, item),
    }
}

/// `path` with its separators: none before a key in brackets, and a colon
/// before the name of a method.
fn qualified(path: &[String], is_method: bool) -> String {
    let mut out = String::new();
    for (i, part) in path.iter().enumerate() {
        if i > 0 && !part.starts_with('[') {
            let is_last = i + 1 == path.len();
            out.push(if is_method && is_last { ':' } else { '.' });
        }
        out.push_str(part);
    }
    out
}

/// `name` with the type and the value of `item`.
fn typed(name: String, item: &Item) -> String {
    let mut out = name;
    if item.extra.contains_key("optional") {
        out.push('?');
    }
    if let Some(ty) = &item.ty {
        out.push_str(": ");
        out.push_str(ty);
    }
    if let Some(value) = &item.value {
        out.push_str(" = ");
        out.push_str(value);
    }
    out
}

/// The parameters of `signature` and what it returns.
pub(crate) fn call(signature: &Signature) -> String {
    let params: Vec<String> = signature.params.iter().map(param).collect();
    let returns = signature.returns.as_deref();
    let returns = returns.map(|r| format!(": {r}")).unwrap_or_default();
    format!("({}){returns}", params.join(", "))
}

fn param(param: &Param) -> String {
    match &param.ty {
        Some(ty) => format!("{}: {ty}", param.name),
        None => param.name.clone(),
    }
}

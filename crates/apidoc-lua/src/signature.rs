//! Signatures, as the annotations of Lua write them.

use std::borrow::Cow;

use lsdocs_apidoc::{Item, ItemKind, Param, ParamKind, Signature};
use lsdocs_apidoc_plugin::{Construct, default_describe};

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
    let mut out = param.name.clone();
    if let Some(ty) = &param.ty {
        out.push_str(": ");
        out.push_str(ty);
    }
    if let Some(default) = &param.default {
        out.push_str(" = ");
        out.push_str(default);
    }
    out
}

/// `name` with a dot for the colon of a method: `Square:scale` is `scale` in
/// `Square`.
pub(crate) fn read_name(name: &str) -> Cow<'_, str> {
    match name.split_once(':') {
        Some((table, method))
            if !table.is_empty() && method.starts_with(|c: char| c.is_alphabetic() || c == '_') =>
        {
            Cow::Owned(format!("{table}.{method}"))
        }
        _ => Cow::Borrowed(name),
    }
}

/// Reads the `text` of a signature, as [`signature`] writes it, of something
/// that is a `construct`. The word for what it is (`class`) may be left out.
pub(crate) fn describe(construct: &Construct, text: &str, scope: &[String]) -> Option<Item> {
    let kind = construct.kind.clone();
    let word = |text: &str, word: &str| {
        let rest = text.strip_prefix(word)?;
        rest.starts_with(' ').then(|| rest.trim_start().to_owned())
    };
    let text = text.trim();
    let own = word(text, &construct.name);
    let text = own
        .as_deref()
        .filter(|_| !kind.is_callable())
        .unwrap_or(text);
    let keyed = matches!(kind, ItemKind::Enum)
        .then(|| word(text, "(key)"))
        .flatten();
    let is_async = kind.is_callable().then(|| word(text, "async")).flatten();
    let text = keyed.as_deref().or(is_async.as_deref()).unwrap_or(text);
    // Up to what follows the name and its generics.
    let head = |end: char| {
        let mut depth = 0usize;
        text.char_indices().find_map(|(at, c)| {
            match c {
                '<' | '[' => depth += 1,
                '>' | ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
            (depth == 0 && c == end).then(|| (&text[..at], text[at + 1..].trim()))
        })
    };
    let mut item = match kind {
        ItemKind::Class => {
            let (name, bases) = head(':').unwrap_or((text, ""));
            // As the shared notation has them.
            let bases = if bases.is_empty() {
                String::new()
            } else {
                format!("({bases})")
            };
            default_describe(kind, &format!("{}{bases}", name.trim()), scope, ".")?
        }
        ItemKind::TypeAlias => {
            let (name, ty) = head('=').unwrap_or((text, ""));
            let mut item = default_describe(kind, name.trim(), scope, ".")?;
            item.ty = Some(ty.to_owned()).filter(|t| !t.is_empty());
            item
        }
        ItemKind::Field | ItemKind::Variable => {
            // `Square[string]?: integer`
            let end = [':', '='].map(|c| head(c).map_or(text.len(), |(name, _)| name.len()));
            let (name, rest) = text.split_at(end[0].min(end[1]));
            let name = name.trim_end();
            let optional = name.strip_suffix('?');
            let name = optional.unwrap_or(name);
            let (name, key) = name.split_at(name.find('[').unwrap_or(name.len()));
            let mut item = default_describe(kind, &format!("{name}{rest}"), scope, ".")?;
            if !key.is_empty() {
                item.path.push(key.to_owned());
            }
            if optional.is_some() {
                item.extra.insert("optional".to_owned(), String::new());
            }
            item
        }
        kind if kind.is_callable() => {
            let end = text.find(|c: char| matches!(c, '(' | '<') || c.is_whitespace());
            let (name, rest) = text.split_at(end.unwrap_or(text.len()));
            let text = format!("{}{rest}", read_name(name));
            default_describe(kind, &text, scope, ".")?
        }
        _ => default_describe(kind, text, scope, ".")?,
    };
    for param in item.signature.iter_mut().flat_map(|s| &mut s.params) {
        if param.kind == ParamKind::Variadic && param.name.is_empty() {
            param.name = "...".to_owned();
        }
    }
    if is_async.is_some() {
        let signature = item.signature.get_or_insert_default();
        signature.modifiers.push("async".to_owned());
    }
    if keyed.is_some() {
        item.extra.insert("key".to_owned(), String::new());
    }
    item.construct = Some(construct.name.clone());
    Some(item)
}

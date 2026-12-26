//! The names of types in signatures, as links to what they stand for.
//!
//! [`crate::annotations`] marks them where it reads types; the signatures
//! put together from these tell where they end up.

use std::collections::HashSet;

use emmylua_parser::{
    LuaAstNode, LuaDocConditionalType, LuaDocFuncType, LuaDocGenericDecl, LuaDocInferType,
    LuaDocMappedType, LuaDocTag, LuaSyntaxNode,
};
use lsdocs_apidoc::marks::{linked, mark, plain};
use lsdocs_apidoc::{Item, ItemKind, Signature};

/// What the language has itself, which is documented nowhere unless a file
/// of the project declares it.
const BUILTIN: [&str; 17] = [
    "any",
    "boolean",
    "false",
    "function",
    "integer",
    "lightuserdata",
    "never",
    "nil",
    "number",
    "self",
    "string",
    "table",
    "thread",
    "true",
    "unknown",
    "userdata",
    "void",
];

/// `name`, of a type in the annotation around `node`, marked unless it is a
/// type parameter declared there (`fun<T>(x: T)`).
pub(crate) fn marked(name: &str, node: &LuaSyntaxNode) -> String {
    let is_tag = |node: &LuaSyntaxNode| LuaDocTag::can_cast(node.kind().into());
    let is_declared = node
        .ancestors()
        .skip(1)
        .take_while(|around| !is_tag(around))
        .flat_map(|around| declared_by(&around))
        .filter_map(|decl| decl.get_name_token())
        .any(|own| own.get_name_text() == name);
    if is_declared {
        name.to_owned()
    } else {
        mark(name, name)
    }
}

/// The type parameters the type `node` itself declares, for what is in it.
fn declared_by(node: &LuaSyntaxNode) -> Vec<LuaDocGenericDecl> {
    if let Some(function) = LuaDocFuncType::cast(node.clone()) {
        let list = function.get_generic_decl_list();
        list.iter().flat_map(|l| l.get_generic_decl()).collect()
    } else if let Some(mapped) = LuaDocMappedType::cast(node.clone()) {
        let key = mapped.get_key().map(|key| key.syntax().clone());
        let mut within = key.iter().flat_map(|key| key.descendants());
        within
            .find_map(LuaDocGenericDecl::cast)
            .into_iter()
            .collect()
    } else if LuaDocConditionalType::can_cast(node.kind().into()) {
        let inferred = node.descendants().filter_map(LuaDocInferType::cast);
        inferred.filter_map(|i| i.get_generic_decl()).collect()
    } else {
        Vec::new()
    }
}

/// `ty`, a type as it is written, with its names marked if it is made of
/// nothing but names, `[]`, `|` and `?`.
pub(crate) fn marked_text(ty: &str) -> String {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    if !ty.chars().all(|c| is_name(c) || "[]|?".contains(c)) {
        return ty.to_owned();
    }
    let mut out = String::new();
    let mut rest = ty;
    while !rest.is_empty() {
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        if !name.is_empty() {
            out.push_str(&mark(name, name));
        }
        let next = after.find(is_name).unwrap_or(after.len());
        out.push_str(&after[..next]);
        rest = &after[next..];
    }
    out
}

/// Gives the names of types in `item` and all in it their whole ones: that of
/// a type in what they are in, or in what that is in, if `is_type` knows it.
pub(crate) fn qualify(item: &mut Item, is_type: &dyn Fn(&str) -> bool) {
    let path = item.path.join(".");
    each_type(item, &mut |text| {
        let mut names = Vec::new();
        linked(text, |name| {
            names.push(name.to_owned());
            None
        });
        names.sort_unstable();
        names.dedup();
        for name in names {
            let mut around = Some(path.as_str());
            while let Some(within) = around {
                let whole = format!("{within}.{name}");
                if is_type(&whole) {
                    *text = text.replace(&mark(&name, &name), &mark(whole, &name));
                    break;
                }
                around = within.rsplit_once('.').map(|(before, _)| before);
            }
        }
    });
    for one in item.overloads.iter_mut().chain(&mut item.members) {
        qualify(one, is_type);
    }
}

/// Where types are documented.
pub(crate) struct Targets<'a> {
    /// The names of those the project declares.
    pub types: &'a HashSet<String>,
    /// The path of a type by its name.
    pub path_of: &'a dyn Fn(&str) -> Vec<String>,
    /// The paths of the classes that are modules.
    pub merged: &'a HashSet<Vec<String>>,
}

impl Targets<'_> {
    /// Makes the marked names in `item` and all in it links, and takes the
    /// marks off. `generics` are the type parameters of what it is in.
    pub fn link(&self, item: &mut Item, generics: &[String]) {
        // A type in another has none of its type parameters.
        let is_type = item.kind.is_type() || item.kind == ItemKind::TypeAlias;
        let mut generics = if is_type {
            Vec::new()
        } else {
            generics.to_vec()
        };
        // Those of a function with overloads are in the first of them.
        let signatures = [Some(&*item), item.overloads.first()];
        let signatures = signatures.into_iter().flatten().flat_map(|i| &i.signature);
        generics.extend(signatures.flat_map(|s| &s.generics).map(|g| name_of(g)));
        let (_, links) = linked(&crate::signature::signature(item), |name| {
            if generics.iter().any(|g| g == name)
                || BUILTIN.contains(&name) && !self.types.contains(name)
            {
                return None;
            }
            let path = (self.path_of)(name);
            // A class that is a module is found as that.
            let role = if self.merged.contains(&path) {
                "obj"
            } else {
                "type"
            };
            Some((path, role.to_owned()))
        });
        clean(item);
        if !links.is_empty() {
            item.signature.get_or_insert_default().links = links;
        }
        for one in item.overloads.iter_mut().chain(&mut item.members) {
            self.link(one, &generics);
        }
    }
}

/// The name of the type parameter `generic`: `T` of `const T: table`.
fn name_of(generic: &str) -> String {
    let generic = plain(generic);
    let generic = generic.strip_prefix("const ").unwrap_or(&generic);
    let is_name = |c: &char| c.is_alphanumeric() || *c == '_';
    generic.chars().take_while(is_name).collect()
}

/// Takes the marks off the types of `item`.
fn clean(item: &mut Item) {
    each_type(item, &mut |text| *text = plain(text));
}

/// Changes each text of `item` with types in it.
fn each_type(item: &mut Item, change: &mut dyn FnMut(&mut String)) {
    item.ty.iter_mut().for_each(&mut *change);
    item.bases.iter_mut().for_each(&mut *change);
    if let Some(Signature {
        generics,
        params,
        returns,
        ..
    }) = &mut item.signature
    {
        generics.iter_mut().for_each(&mut *change);
        returns.iter_mut().for_each(&mut *change);
        let params = params.iter_mut().flat_map(|p| &mut p.ty);
        params.for_each(change);
    }
}

/// The paths of the classes of `items` that are modules.
pub(crate) fn merged<'i>(
    items: impl Iterator<Item = &'i Item>,
    modules: &HashSet<Vec<String>>,
) -> HashSet<Vec<String>> {
    items
        .filter(|item| item.kind == ItemKind::Class && modules.contains(&item.path))
        .map(|item| item.path.clone())
        .collect()
}

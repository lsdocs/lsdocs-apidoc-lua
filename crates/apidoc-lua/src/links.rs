//! The names of types in signatures, as links to what they stand for.
//!
//! [`crate::annotations`] marks them where it reads types; the signatures
//! put together from these tell where they end up.

use std::collections::HashSet;

use emmylua_parser::{LuaAstNode, LuaDocGenericDecl, LuaDocTag, LuaSyntaxNode};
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
        .flat_map(|around| around.descendants())
        .filter_map(LuaDocGenericDecl::cast)
        .filter_map(|decl| decl.get_name_token())
        .any(|own| own.get_name_text() == name);
    if is_declared {
        name.to_owned()
    } else {
        mark(name, name)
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
        let mut generics = generics.to_vec();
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

/// The name of the type parameter `generic`: `T` of `T: table`.
fn name_of(generic: &str) -> String {
    let generic = plain(generic);
    let is_name = |c: &char| c.is_alphanumeric() || *c == '_';
    generic.chars().take_while(is_name).collect()
}

/// Takes the marks off the types of `item`.
fn clean(item: &mut Item) {
    let clean = |text: &mut String| *text = plain(text);
    item.ty.iter_mut().for_each(clean);
    item.bases.iter_mut().for_each(clean);
    if let Some(Signature {
        generics,
        params,
        returns,
        ..
    }) = &mut item.signature
    {
        generics.iter_mut().for_each(clean);
        returns.iter_mut().for_each(clean);
        params.iter_mut().flat_map(|p| &mut p.ty).for_each(clean);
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

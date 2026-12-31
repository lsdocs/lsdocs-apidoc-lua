//! First-party plugin documenting Lua APIs from their source code.
//!
//! The source is parsed, never run. What annotations (LuaCATS, as the
//! language servers for Lua read them) say of parameters, types and classes
//! is in the signatures; the other text of the comments is shown as the
//! `jsdoc` style reads it.

mod annotations;
mod exports;
mod extract;
mod files;
mod items;
mod links;
mod scope;
mod signature;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::path::Path;

use emmylua_parser::LuaLanguageLevel;
use lsdocs_apidoc::{DocStyle, Item, ItemKind};
use lsdocs_apidoc_plugin::{
    Construct, Extracted, Language, OwnName, RoleDecl, Run, ScopeKind, Vocabulary,
};
use lsdocs_plugin_sdk::Plugin;
use lsdocs_plugin_sdk::protocol::{Diagnostic, Severity};
use serde_json::Value;

/// The plugin, as registered with the host.
pub fn plugin() -> Plugin {
    lsdocs_apidoc_plugin::plugin(Lua, env!("CARGO_PKG_VERSION"))
}

/// The version of the language the `version` setting names.
fn level(options: &Value) -> Result<LuaLanguageLevel, String> {
    const LEVELS: [(&str, LuaLanguageLevel); 6] = [
        ("5.1", LuaLanguageLevel::Lua51),
        ("5.2", LuaLanguageLevel::Lua52),
        ("5.3", LuaLanguageLevel::Lua53),
        ("5.4", LuaLanguageLevel::Lua54),
        ("5.5", LuaLanguageLevel::Lua55),
        ("jit", LuaLanguageLevel::LuaJIT),
    ];
    let Some(version) = options.get("version") else {
        return Ok(LuaLanguageLevel::Lua54);
    };
    let version = version.as_str().ok_or("`version` must be a string")?;
    let found = LEVELS.iter().find(|(name, _)| *name == version);
    found.map(|(_, level)| *level).ok_or_else(|| {
        let names: Vec<String> = LEVELS.iter().map(|(n, _)| format!("`{n}`")).collect();
        format!(
            "`version` must be one of {}, not `{version}`",
            names.join(", ")
        )
    })
}

/// A warning.
fn problem(message: String) -> Diagnostic {
    Diagnostic {
        severity: Severity::Warning,
        message,
        code: Some("apidoc-lua".into()),
        ..Diagnostic::default()
    }
}

/// Lua.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lua;

impl Language for Lua {
    fn domain(&self) -> &str {
        "lua"
    }

    fn name(&self) -> &str {
        "Lua"
    }

    fn code_language(&self) -> &str {
        "lua"
    }

    fn settings(&self) -> &[(&str, lsdocs_plugin_sdk::config::Kind)] {
        use lsdocs_plugin_sdk::config::Kind;
        &[
            ("paths", Kind::Array),
            ("version", Kind::String),
            ("annotations", Kind::String),
        ]
    }

    fn doc_style(&self) -> DocStyle {
        DocStyle::Jsdoc
    }

    fn extract(&self, options: &Value, root: &Path, run: &Run) -> Result<Extracted, String> {
        let paths = files::paths(options)?;
        let level = level(options)?;
        extract::extract(&paths, level, root, run)
    }

    fn cache_key(&self) -> String {
        "6".to_owned()
    }

    fn signature(&self, item: &Item) -> String {
        signature::signature(item)
    }

    fn signature_names(&self, item: &Item) -> Vec<[u32; 2]> {
        let search = OwnName {
            signature: &self.signature(item),
            name: item.path.last().map_or("", String::as_str),
            separators: &[".", ":"],
            links: &self.signature_links(item),
            // `m.Shape = Shape`: its own name is the first.
            is_reexport: false,
        };
        search.find()
    }

    fn reexports_are_names(&self) -> bool {
        true
    }

    /// `Square:scale` is `scale` in `Square`.
    fn read_name<'n>(&self, name: &'n str) -> Cow<'n, str> {
        signature::read_name(name)
    }

    fn describe(&self, construct: &Construct, signature: &str, scope: &[String]) -> Option<Item> {
        signature::describe(construct, signature, scope)
    }

    fn vocabulary(&self) -> Vocabulary {
        use ItemKind::*;
        let construct = Construct::new;
        Vocabulary {
            constructs: vec![
                construct("module", Module, "module").scope(ScopeKind::Names),
                construct("class", Class, "class"),
                construct("function", Function, "function"),
                construct("method", Method, "method"),
                construct("field", Field, "field"),
                construct("variable", Variable, "variable"),
                construct("alias", TypeAlias, "alias"),
                construct("enum", Enum, "enum"),
            ],
            scope_directive: Some("current-module".into()),
            roles: vec![
                RoleDecl::new("func", &["function", "method", "class"]),
                RoleDecl::new("meth", &["method", "function"]),
                RoleDecl::new("class", &["class"]),
                RoleDecl::new("field", &["field"]),
                RoleDecl::new("data", &["variable", "field"]),
                RoleDecl::new("alias", &["alias"]),
                RoleDecl::new("enum", &["enum"]),
                RoleDecl::new("type", &["class", "alias", "enum"]),
                RoleDecl::new("mod", &["module"]),
                RoleDecl::new("obj", &[]),
            ],
            ..Vocabulary::default()
        }
    }
}

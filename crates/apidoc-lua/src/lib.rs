//! First-party plugin documenting Lua APIs from their source code.
//!
//! It does not read any source yet: it only declares the `lua` domain.

mod annotations;
mod extract;
mod files;
mod items;
mod scope;
mod signature;
#[cfg(test)]
mod tests;

use std::path::Path;

use emmylua_parser::LuaLanguageLevel;
use lsdocs_apidoc::{DocStyle, Item, ItemKind};
use lsdocs_apidoc_plugin::{Construct, Extracted, Language, RoleDecl, Run, ScopeKind, Vocabulary};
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
        &[("paths", Kind::Array), ("version", Kind::String)]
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
        "1".to_owned()
    }

    fn signature(&self, item: &Item) -> String {
        signature::signature(item)
    }

    fn reexports_are_names(&self) -> bool {
        true
    }

    fn vocabulary(&self) -> Vocabulary {
        Vocabulary {
            constructs: vec![
                Construct::new("module", ItemKind::Module, "module").scope(ScopeKind::Names),
            ],
            scope_directive: Some("current-module".into()),
            roles: vec![RoleDecl::new("mod", &["module"]), RoleDecl::new("obj", &[])],
            ..Vocabulary::default()
        }
    }
}

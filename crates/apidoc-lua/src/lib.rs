//! First-party plugin documenting Lua APIs from their source code.
//!
//! It does not read any source yet: it only declares the `lua` domain.

use std::path::Path;

use lsdocs_apidoc::ItemKind;
use lsdocs_apidoc_plugin::{Construct, Extracted, Language, RoleDecl, Run, ScopeKind, Vocabulary};
use lsdocs_plugin_sdk::Plugin;
use serde_json::Value;

/// The plugin, as registered with the host.
pub fn plugin() -> Plugin {
    lsdocs_apidoc_plugin::plugin(Lua, env!("CARGO_PKG_VERSION"))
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

    fn extract(&self, _options: &Value, _root: &Path, _run: &Run) -> Result<Extracted, String> {
        Ok(Extracted::default())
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

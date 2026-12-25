//! The Lua files of the `paths` setting, and the modules they are.

use std::path::{Path, PathBuf};

use lsdocs_plugin_sdk::protocol::Diagnostic;
use serde_json::Value;

/// A file to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LuaFile {
    /// Where it is.
    pub path: PathBuf,
    /// How it is shown: as `paths` writes its entry.
    pub shown: String,
    /// The module it is by its path: `["shapes", "round"]`.
    pub module: Vec<String>,
}

/// What [`find`] found.
#[derive(Debug, Default)]
pub(crate) struct Files {
    pub files: Vec<LuaFile>,
    /// The entries and directories looked in, for when a file is added.
    pub looked_in: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}

/// The paths of the `paths` setting: each a string, or a table with a
/// `path` (and the syntax keys, which the framework reads).
pub(crate) fn paths(options: &Value) -> Result<Vec<String>, String> {
    const MESSAGE: &str =
        "`paths` must be a list of paths or `{ path, doc_format, doc_style }` tables";
    let Some(entries) = options.get("paths") else {
        return Err("the `paths` option is missing".into());
    };
    entries
        .as_array()
        .ok_or(MESSAGE)?
        .iter()
        .map(|entry| match entry {
            Value::String(path) => Ok(path.clone()),
            Value::Object(table) => table
                .get("path")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("{MESSAGE}: an entry has no `path`")),
            _ => Err(MESSAGE.to_owned()),
        })
        .collect()
}

/// The Lua files at `paths` (relative to `root`), in order: every `.lua`
/// file below a directory, named by its path in it. An entry inside another
/// adds nothing (it is there for its settings).
pub(crate) fn find(paths: &[String], root: &Path) -> Files {
    let mut found = Files::default();
    for path in top_level(paths, root) {
        let full = root.join(&path);
        let shown = path.trim_end_matches(['/', '\\']).to_owned();
        found.looked_in.push(shown.clone());
        if full.is_dir() {
            walk(&full, &shown, &[], &mut found);
        } else if full.is_file() {
            let module = module_of(&full, &[]);
            found.files.push(LuaFile {
                path: full,
                shown,
                module,
            });
        } else {
            let message = format!("no such file or directory: {path}");
            found.diagnostics.push(crate::problem(message));
        }
    }
    found
}

/// Adds the files in `dir`, which is `within` its entry, and below it.
fn walk(dir: &Path, shown: &str, within: &[String], found: &mut Files) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for entry in entries {
        let Some(name) = entry.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let shown = format!("{shown}/{name}");
        if entry.is_dir() {
            found.looked_in.push(shown.clone());
            let mut within = within.to_vec();
            within.push(name);
            walk(&entry, &shown, &within, found);
        } else if name.ends_with(".lua") {
            let module = module_of(&entry, within);
            found.files.push(LuaFile {
                path: entry,
                shown,
                module,
            });
        }
    }
}

/// The module `file` is, `within` its entry: `init.lua` is its directory.
fn module_of(file: &Path, within: &[String]) -> Vec<String> {
    let name = |path: Option<&Path>| {
        let name = path.and_then(Path::file_stem);
        name.map(|n| n.to_string_lossy().into_owned())
    };
    let stem = name(Some(file)).unwrap_or_default();
    if stem != "init" {
        return [within, &[stem]].concat();
    }
    if within.is_empty() {
        // A directory's name has no extension to leave out.
        let dir = file.parent().and_then(Path::file_name);
        return vec![dir.map_or(stem, |d| d.to_string_lossy().into_owned())];
    }
    within.to_vec()
}

/// `paths` without those inside a directory another one names (or
/// repeating one), in order. A path that does not exist is kept: it is
/// reported.
fn top_level(paths: &[String], root: &Path) -> Vec<String> {
    let normal: Vec<String> = paths.iter().map(|p| normalise(p)).collect();
    paths
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            let own = &normal[*i];
            !normal.iter().enumerate().any(|(j, other)| {
                let below = own.strip_prefix(other.as_str());
                let inside = other != own
                    && (other.is_empty() || below.is_some_and(|rest| rest.starts_with('/')))
                    && root.join(other).is_dir();
                inside || (own == other && j < *i)
            })
        })
        .map(|(_, p)| p.clone())
        .collect()
}

/// `path` with `/` separators, without `.` segments or a trailing `/`,
/// and with each `..` folded into the segment before it.
fn normalise(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "." => {}
            "" if !parts.is_empty() => {}
            ".." if parts.last().is_some_and(|p| !matches!(*p, ".." | "")) => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

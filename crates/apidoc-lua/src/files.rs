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
    /// How its comments are written, if a setting says so.
    pub written: Option<Written>,
}

/// What the annotations in comments are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Written {
    /// Those of the language servers (`---@param`).
    #[default]
    LuaCats,
    /// LDoc's tags (`-- @tparam`).
    Ldoc,
}

impl Written {
    /// What the setting `annotations` in `table` says, if it is there.
    fn setting(table: &Value) -> Result<Option<Self>, String> {
        let Some(value) = table.get("annotations") else {
            return Ok(None);
        };
        match value.as_str() {
            Some("luacats") => Ok(Some(Self::LuaCats)),
            Some("ldoc") => Ok(Some(Self::Ldoc)),
            Some(other) => Err(format!(
                "`annotations` must be `luacats` or `ldoc`, not `{other}`"
            )),
            None => Err("`annotations` must be a string".to_owned()),
        }
    }
}

/// The settings that say what to read.
#[derive(Debug, Clone)]
pub(crate) struct Paths {
    /// The entries of `paths`.
    entries: Vec<Entry>,
    /// How comments are written where no entry says.
    written: Option<Written>,
}

/// An entry of the `paths` setting.
#[derive(Debug, Clone)]
struct Entry {
    path: String,
    written: Option<Written>,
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
/// `path`, `annotations` (and the syntax keys, which the framework reads).
pub(crate) fn paths(options: &Value) -> Result<Paths, String> {
    const MESSAGE: &str =
        "`paths` must be a list of paths or `{ path, annotations, doc_format, doc_style }` tables";
    let Some(entries) = options.get("paths") else {
        return Err("the `paths` option is missing".into());
    };
    let entries = entries
        .as_array()
        .ok_or(MESSAGE)?
        .iter()
        .map(|entry| {
            let path = match entry {
                Value::String(path) => path,
                Value::Object(table) => table
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{MESSAGE}: an entry has no `path`"))?,
                _ => return Err(MESSAGE.to_owned()),
            };
            Ok(Entry {
                path: path.to_owned(),
                written: Written::setting(entry)?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Paths {
        entries,
        written: Written::setting(options)?,
    })
}

/// The Lua files at `paths` (relative to `root`), in order: every `.lua`
/// file below a directory, named by its path in it. An entry inside another
/// adds nothing (it is there for its settings).
pub(crate) fn find(read: &Paths, root: &Path) -> Files {
    let mut found = Files::default();
    let paths: Vec<String> = read.entries.iter().map(|e| e.path.clone()).collect();
    for path in top_level(&paths, root) {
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
                written: None,
            });
        } else {
            let message = format!("no such file or directory: {path}");
            found.diagnostics.push(crate::problem(message));
        }
    }
    for file in &mut found.files {
        file.written = written(&file.shown, &read.entries).or(read.written);
    }
    found
}

/// How the comments of the file at `path` are written: as the entry that
/// names the most of it says, of those that do.
fn written(path: &str, entries: &[Entry]) -> Option<Written> {
    let path = normalise(path);
    let holds = |entry: &&Entry| {
        let of = normalise(&entry.path);
        let below = path.strip_prefix(of.as_str());
        of.is_empty() || below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let telling = entries.iter().rev().filter(|entry| entry.written.is_some());
    let nearest = telling
        .filter(holds)
        .max_by_key(|entry| normalise(&entry.path).len());
    nearest.and_then(|entry| entry.written)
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
                written: None,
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

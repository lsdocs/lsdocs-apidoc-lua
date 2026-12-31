#![allow(clippy::unwrap_used, clippy::panic)]

mod annotations;
mod classes;
mod exports;
mod ldoc;
mod ldoc_items;
mod links;
mod members;
mod modules;
mod own_names;
mod pages;
mod reported;

use std::path::PathBuf;

use lsdocs_apidoc::{Item, ItemKind, Visibility};
use lsdocs_apidoc_plugin::{Extracted, Language, Run};
use serde_json::{Value, json};

use super::Lua;
use super::signature::signature;

/// A fresh directory with `files` in it.
fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    // A directory per call: tests run in parallel.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("lsdocs-lua-{label}{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// What the plugin extracts from `files` with `settings`.
fn extract_with(files: &[(&str, &str)], settings: &Value) -> Result<Extracted, String> {
    let dir = project("x", files);
    let found = Lua.extract(settings, &dir, &Run::detached());
    let _ = std::fs::remove_dir_all(&dir);
    found
}

/// The items of `files`, all of the directory `src`, and the problems.
fn extract(files: &[(&str, &str)]) -> (Vec<Item>, Vec<String>) {
    let found = extract_with(files, &json!({"paths": ["src"]})).unwrap();
    let problems = messages(&found);
    (found.items, problems)
}

fn messages(found: &Extracted) -> Vec<String> {
    let messages = found.diagnostics.iter().map(|d| d.message.clone());
    messages.collect()
}

/// The names of `items` and all in them, in order.
fn names(items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    all.map(|i| i.qualified(".")).collect()
}

fn find<'a>(items: &'a [Item], path: &str) -> &'a Item {
    items
        .iter()
        .flat_map(Item::walk)
        .find(|i| i.qualified(".") == path)
        .unwrap_or_else(|| panic!("no {path} in {:?}", names(items)))
}

/// The signatures of `items` and all in them but modules, in order.
fn signatures(items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    all.filter(|i| i.kind != ItemKind::Module)
        .map(signature)
        .collect()
}

/// The items of the module `m` with the source `source`, which has no
/// problem.
fn module(source: &str) -> Vec<Item> {
    let (items, problems) = extract(&[("src/m.lua", source)]);
    assert_eq!(problems, [""; 0]);
    items
}

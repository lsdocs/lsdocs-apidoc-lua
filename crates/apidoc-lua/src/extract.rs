//! Lua source to API items, statically (no code runs).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use emmylua_parser::{LuaAstNode, LuaComment, LuaLanguageLevel, LuaParser, ParserConfig};
use lsdocs_apidoc::{Item, ItemKind, Location};
use lsdocs_apidoc_plugin::{Extracted, Run};
use lsdocs_plugin_sdk::protocol::Diagnostic;

use crate::files::{self, LuaFile};
use crate::items::{Builder, Placed, in_order};
use crate::problem;
use crate::scope::Scope;

/// Extracts the modules at `paths` (relative to `root`), written in the
/// version `level` of Lua. Reports progress per file through `run`, and is
/// `Err` once it is cancelled.
pub(crate) fn extract(
    paths: &[String],
    level: LuaLanguageLevel,
    root: &Path,
    run: &Run,
) -> Result<Extracted, String> {
    let found = files::find(paths, root);
    let mut out = Extracted {
        files: found.looked_in,
        diagnostics: found.diagnostics,
        ..Extracted::default()
    };
    let mut read: Vec<Module> = Vec::new();
    let total = found.files.len();
    for (i, file) in found.files.iter().enumerate() {
        if run.cancelled() {
            return Err("cancelled".into());
        }
        let percent = u8::try_from(i * 100 / total.max(1)).ok();
        run.progress(&file.shown, percent);
        out.files.push(file.shown.clone());
        match std::fs::read_to_string(&file.path) {
            Ok(source) => read.push(module(file, source, level, &mut out.diagnostics)),
            Err(e) => out
                .diagnostics
                .push(problem(format!("cannot read {}: {e}", file.shown))),
        }
    }
    out.items = nested(put_together(read));
    Ok(out)
}

/// `modules`, each a member of the one its name is in, if there is one.
fn nested(mut modules: Vec<Item>) -> Vec<Item> {
    modules.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out: Vec<Item> = Vec::new();
    // Those in a module come right after it.
    while let Some(module) = modules.pop() {
        let parent = modules
            .iter_mut()
            .rev()
            .filter(|m| m.path.len() < module.path.len())
            .find(|m| module.path.starts_with(&m.path));
        match parent {
            Some(parent) => {
                // They come here last first, and before what is in it.
                let own = parent.members.iter().filter(|m| !m.kind.is_module());
                let at = own.count();
                parent.members.insert(at, module);
            }
            None => out.push(module),
        }
    }
    out.reverse();
    out
}

/// A file being read.
struct Source<'a> {
    text: &'a str,
    shown: &'a str,
}

impl Source<'_> {
    fn line(&self, at: usize) -> u32 {
        let before = self.text.as_bytes().iter().take(at);
        let lines = before.filter(|b| **b == b'\n').count();
        u32::try_from(lines + 1).unwrap_or(u32::MAX)
    }

    fn location(&self, at: usize) -> Location {
        Location {
            file: self.shown.to_owned(),
            line: Some(self.line(at)),
        }
    }

    fn problem(&self, at: usize, message: &str) -> Diagnostic {
        problem(format!("{}:{}: {message}", self.shown, self.line(at)))
    }
}

/// What a file documents.
struct Module {
    /// The module, without members.
    item: Item,
    members: Vec<Placed>,
    /// The types it declares, each at a path of its name alone.
    types: Vec<Placed>,
    /// The type it returns, if that is all it returns.
    returned: Option<String>,
}

/// The module `file` is, its text being `text`.
fn module(
    file: &LuaFile,
    text: String,
    level: LuaLanguageLevel,
    problems: &mut Vec<Diagnostic>,
) -> Module {
    // As long, so positions stay what they are.
    let text = match text.strip_prefix('\u{feff}') {
        Some(rest) => format!("   {rest}"),
        None => text,
    };
    let source = Source {
        text: &text,
        shown: &file.shown,
    };
    let tree = LuaParser::parse(&text, ParserConfig::with_level(level));
    let root = tree.get_red_root();
    let comments: Vec<LuaComment> = root.descendants().filter_map(LuaComment::cast).collect();
    report(&source, &tree, &comments, problems);
    let block = tree.get_chunk_node().get_block();
    let scope = Scope::read(block.as_ref(), &comments, &text);
    let named = scope.meta.clone().flatten().filter(|name| name != "_");
    let path = named.as_ref().map_or_else(
        || file.module.clone(),
        |name| name.split('.').map(str::to_owned).collect(),
    );
    let mut item = Item::new(ItemKind::Module, path);
    item.location = Some(source.location(0));
    let location = |at: usize| source.location(at);
    let mut builder = Builder::new(&scope, &location);
    let members = builder.module(&mut item, named.is_some());
    let types = builder.types();
    let mut found = builder.problems;
    found.sort();
    found.dedup();
    problems.extend(
        found
            .iter()
            .map(|(at, message)| source.problem(*at, message)),
    );
    let returned = scope.returned_type().map(str::to_owned);
    Module {
        item,
        members,
        types,
        returned,
    }
}

/// The modules of `read`, with their members: one for all the files of a
/// name, and types where their names say.
fn put_together(mut read: Vec<Module>) -> Vec<Item> {
    let modules: HashSet<Vec<String>> = read.iter().map(|m| m.item.path.clone()).collect();
    let is_class = |item: &Item| item.kind == ItemKind::Class;
    let types = read.iter().flat_map(|m| &m.types);
    let classes: HashSet<String> = types
        .filter(|(_, item)| is_class(item))
        .map(|(_, item)| item.path[0].clone())
        .collect();
    let returned: HashMap<Vec<String>, String> = read
        .iter()
        .filter_map(|m| Some((m.item.path.clone(), m.returned.clone()?)))
        .collect();
    let types: HashSet<String> = read
        .iter()
        .flat_map(|m| &m.types)
        .map(|(_, item)| item.path[0].clone())
        .collect();
    // Classes that are modules, and more of a type declared before.
    let mut more: Vec<Item> = Vec::new();
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    for module in &mut read {
        let mut own: Vec<Placed> = Vec::new();
        for (at, mut item) in std::mem::take(&mut module.types) {
            let path = path_of(&item.path[0], &classes, &modules);
            rebase(&mut item, 1, &path);
            if is_class(&item) && modules.contains(&path) || !seen.insert(path) {
                more.push(item);
            } else {
                own.push((at, item));
            }
        }
        // Those in a class of the same file are its members.
        own.sort_by_key(|(at, item)| (std::cmp::Reverse(item.path.len()), *at));
        let mut left: Vec<Placed> = Vec::new();
        for (at, item) in own {
            let item = own_members(item, &mut left);
            left.push((at, item));
        }
        module.members.extend(left);
        // A field that is another module is that.
        module
            .members
            .retain(|(_, item)| !modules.contains(&item.path));
        for (_, item) in &mut module.members {
            let Some(of) = item.reexport_of.take() else {
                continue;
            };
            let name = match of.as_slice() {
                [name] if types.contains(name) => Some(name),
                _ => returned.get(&of),
            };
            item.reexport_of = match name {
                Some(name) => Some(path_of(name, &classes, &modules)),
                None => modules.contains(&of).then_some(of),
            };
            if item.reexport_of.is_none() {
                // Of a module that is not documented only the name is known.
                item.kind = ItemKind::Variable;
                item.signature = None;
            }
        }
        module
            .members
            .retain(|(_, item)| item.reexport_of.as_ref() != Some(&item.path));
    }
    let mut out: Vec<Item> = Vec::new();
    for module in read {
        let mut item = module.item;
        item.members = in_order(module.members);
        match out.iter_mut().find(|m| m.path == item.path) {
            Some(known) => merge(known, item),
            None => out.push(item),
        }
    }
    for mut item in more {
        if modules.contains(&item.path) && is_class(&item) {
            for member in &mut item.members {
                if member.kind == ItemKind::Field {
                    member.kind = ItemKind::Variable;
                }
            }
        }
        let known = out.iter_mut().find_map(|m| find(m, &item.path));
        if let Some(known) = known {
            merge(known, item);
        }
    }
    out
}

/// `item` with those of `left` whose paths are in its own.
fn own_members(mut item: Item, left: &mut Vec<Placed>) -> Item {
    if item.kind == ItemKind::Class {
        let (own, rest) = std::mem::take(left)
            .into_iter()
            .partition(|(_, other)| other.path.starts_with(&item.path));
        *left = rest;
        item.members.extend(in_order(own));
    }
    item
}

/// The path of the type `name`: its parts, as far as there are classes or
/// modules of those before.
fn path_of(name: &str, classes: &HashSet<String>, modules: &HashSet<Vec<String>>) -> Vec<String> {
    let parts: Vec<String> = name.split('.').map(str::to_owned).collect();
    if modules.contains(&parts) {
        return parts;
    }
    for (dot, _) in name.rmatch_indices('.') {
        let (outer, own) = (&name[..dot], &name[dot + 1..]);
        let is_class = classes.contains(outer);
        let parts: Vec<String> = outer.split('.').map(str::to_owned).collect();
        if is_class || modules.contains(&parts) {
            let mut path = if is_class {
                path_of(outer, classes, modules)
            } else {
                parts
            };
            path.push(own.to_owned());
            return path;
        }
    }
    vec![name.to_owned()]
}

/// Puts `path` for the first `len` parts of the path of `item`, and of all
/// in it.
fn rebase(item: &mut Item, len: usize, path: &[String]) {
    let own = item.path.split_off(len.min(item.path.len()));
    item.path = path.to_vec();
    item.path.extend(own);
    for inner in item.members.iter_mut().chain(&mut item.overloads) {
        rebase(inner, len, path);
    }
}

fn find<'i>(item: &'i mut Item, path: &[String]) -> Option<&'i mut Item> {
    if item.path == path {
        return Some(item);
    }
    item.members.iter_mut().find_map(|m| find(m, path))
}

/// Adds `other`, more of what `known` is.
fn merge(known: &mut Item, other: Item) {
    if known.docs.is_none() && other.docs.is_some() {
        known.docs = other.docs;
        known.docs_map = other.docs_map;
        known.docs_nodes = other.docs_nodes;
        // Its text is there.
        known.location = other.location;
    }
    for base in other.bases {
        if !known.bases.contains(&base) {
            known.bases.push(base);
        }
    }
    known.sections.extend(other.sections);
    known.signature = known.signature.take().or(other.signature);
    known.ty = known.ty.take().or(other.ty);
    known.extra.extend(other.extra);
    for member in other.members {
        match known.members.iter_mut().find(|m| m.path == member.path) {
            Some(first) if first.docs.is_none() && member.docs.is_some() => {
                let members = std::mem::take(&mut first.members);
                *first = member;
                first.members.extend(members);
            }
            Some(_) => {}
            None => known.members.push(member),
        }
    }
}

/// Reports what cannot be parsed of `source`: the first mistake in its code,
/// as others may come of it, and each line of annotations with one.
fn report(
    source: &Source<'_>,
    tree: &emmylua_parser::LuaSyntaxTree,
    comments: &[LuaComment],
    problems: &mut Vec<Diagnostic>,
) {
    let mut lines = Vec::new();
    let mut is_code_reported = false;
    for error in tree.get_errors() {
        let mut at = usize::from(error.range.start());
        let in_comment = comments.iter().any(|c| {
            let range = c.get_range();
            range.start() <= error.range.start() && error.range.start() <= range.end()
        });
        if in_comment {
            // Something is missing at the end of a line, not at the start
            // of the one after.
            let before = source.text.get(..at).unwrap_or_default();
            let text = before.trim_end_matches(|c: char| c == '-' || c.is_whitespace());
            if before[text.len()..].contains('\n') {
                at = text.len();
            }
        }
        let line = source.line(at);
        if in_comment && !lines.contains(&line) {
            lines.push(line);
            let message = format!("this annotation is not understood: {}", error.message);
            problems.push(source.problem(at, &message));
        } else if !in_comment && !is_code_reported {
            is_code_reported = true;
            problems.push(source.problem(at, &error.message));
        }
    }
}

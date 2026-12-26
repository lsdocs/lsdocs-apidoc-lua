//! Lua source to API items, statically (no code runs).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use emmylua_parser::{
    LuaAstNode, LuaComment, LuaLanguageLevel, LuaParseErrorKind, LuaParser, ParserConfig,
};
use lsdocs_apidoc::{Item, ItemKind, Location, Visibility};
use lsdocs_apidoc_plugin::{Extracted, GroupDocs, Run};
use lsdocs_plugin_sdk::protocol::Diagnostic;

use crate::annotations::{Section, ldoc};
use crate::exports::Moves;
use crate::files::{self, LuaFile, Paths, Written};
use crate::items::{Builder, Placed, in_order, merge, take_docs};
use crate::links::{self, Targets};
use crate::problem;
use crate::scope::Scope;

/// Extracts the modules at `paths` (relative to `root`), written in the
/// version `level` of Lua. Reports progress per file through `run`, and is
/// `Err` once it is cancelled.
pub(crate) fn extract(
    paths: &Paths,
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
            Ok(source) => {
                let read_file = || {
                    let mut problems = Vec::new();
                    let module = module(file, source, level, &mut problems);
                    (module, problems)
                };
                match on_large_stack(read_file) {
                    Ok((module, problems)) => {
                        read.push(module);
                        out.diagnostics.extend(problems);
                    }
                    Err(e) => out
                        .diagnostics
                        .push(problem(format!("cannot parse {}: {e}", file.shown))),
                }
            }
            Err(e) => out
                .diagnostics
                .push(problem(format!("cannot read {}: {e}", file.shown))),
        }
    }
    if let Some(hint) = read.iter().find_map(|module| module.hint.as_ref()) {
        out.diagnostics.push(problem(hint.clone()));
    }
    // What else is said of a module comes after what is said of it first.
    read.sort_by_key(|module| module.is_part);
    for module in &mut read {
        out.groups.append(&mut module.groups);
    }
    out.items = nested(put_together(read));
    // A class is known by its name until it is placed.
    let classes = out.items.iter().flat_map(Item::walk);
    let classes = classes.filter(|item| item.kind.is_type() || item.kind.is_module());
    let paths: HashMap<String, &Vec<String>> = classes
        .map(|item| (item.path.join("."), &item.path))
        .collect();
    for group in &mut out.groups {
        if let [name] = &group.scope[..]
            && let Some(path) = paths.get(name)
        {
            group.scope = (*path).clone();
        }
    }
    Ok(out)
}

/// What `read` gives, run where there is room for code nested deeply: the
/// parser calls itself for each level.
fn on_large_stack<T: Send>(read: impl FnOnce() -> T + Send) -> Result<T, String> {
    const SIZE: usize = 256 * 1024 * 1024;
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(SIZE);
        let running = thread.spawn_scoped(scope, read);
        let running = running.map_err(|e| e.to_string())?;
        running
            .join()
            .map_err(|_| "the parser failed on it".to_owned())
    })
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
    /// Where its lines end.
    ends: Vec<usize>,
}

impl Source<'_> {
    fn line(&self, at: usize) -> u32 {
        let lines = self.ends.partition_point(|end| *end < at);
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
    /// What to say if its comments are LDoc's, but not read so.
    hint: Option<String>,
    /// What is said of its groups.
    groups: Vec<GroupDocs>,
    /// Whether it is a part of a module with a file of its own.
    is_part: bool,
    is_ldoc: bool,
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
        ends: text.match_indices('\n').map(|(at, _)| at).collect(),
    };
    let tree = LuaParser::parse(&text, ParserConfig::with_level(level));
    let root = tree.get_red_root();
    let comments: Vec<LuaComment> = root.descendants().filter_map(LuaComment::cast).collect();
    let written = file.written.unwrap_or_default();
    let is_broken = report(&source, &tree, &comments, written, problems);
    let block = tree.get_chunk_node().get_block();
    let scope = Scope::read(
        block.as_ref(),
        &comments,
        &text,
        written,
        is_broken,
        &file.module,
    );
    let named = scope.meta.clone().flatten().filter(|name| name != "_");
    let tag = scope.module.clone().unwrap_or_default();
    // That of a class is its own.
    let of_tag = tag.name.filter(|_| !tag.is_class);
    let path = named.as_ref().or(of_tag.as_ref()).map_or_else(
        || file.module.clone(),
        |name| name.split('.').map(str::to_owned).collect(),
    );
    let mut item = Item::new(ItemKind::Module, path);
    item.location = Some(source.location(0));
    let is_private = file.module.iter().any(|name| name.starts_with('_'));
    if is_private && scope.meta.is_none() && of_tag.is_none() {
        item.visibility = Visibility::Private;
    }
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
    // Those of a class are what is in it.
    let holder = match (tag.is_class, &returned) {
        (true, Some(class)) => vec![class.clone()],
        _ => item.path.clone(),
    };
    let groups = scope.sections().iter().filter_map(|(at, section)| {
        let Section::Group { name, title, docs } = section else {
            return None;
        };
        let is_said = !(title.is_empty() && docs.text.is_empty());
        is_said.then(|| GroupDocs {
            name: name.clone(),
            title: Some(title.clone()).filter(|t| !t.is_empty()),
            docs: Some(docs.text.clone()).filter(|t| !t.is_empty()),
            docs_map: docs.map.clone(),
            docs_nodes: docs.nodes.clone(),
            scope: holder.clone(),
            location: Some(source.location(*at)),
            ..GroupDocs::default()
        })
    });
    let groups = groups.collect();
    Module {
        groups,
        is_part: tag.is_part,
        is_ldoc: scope.is_ldoc(),
        item,
        members,
        types,
        returned,
        hint: hint(&source, &comments).filter(|_| file.written.is_none()),
    }
}

/// Where a tag of `comments` is that only LDoc has, and what to set.
fn hint(source: &Source<'_>, comments: &[LuaComment]) -> Option<String> {
    let mut found = comments.iter().map(|c| ldoc::only_here(c, source.text));
    let (at, name) = found.find_map(|found| found)?;
    Some(format!(
        "{}:{}: `@{name}` is a tag of LDoc, whose comments are read with the setting \
         `annotations = \"ldoc\"`",
        source.shown,
        source.line(at)
    ))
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
    let returned: HashMap<Vec<String>, Vec<String>> = read
        .iter()
        .filter_map(|m| {
            let ty = m.returned.as_ref()?;
            Some((m.item.path.clone(), path_of(ty, &classes, &modules)))
        })
        .collect();
    let types: HashSet<String> = read
        .iter()
        .flat_map(|m| &m.types)
        .map(|(_, item)| item.path[0].clone())
        .collect();
    // In LDoc's comments, names are those of what they are in.
    for module in read.iter_mut().filter(|module| module.is_ldoc) {
        for (_, item) in module.members.iter_mut().chain(&mut module.types) {
            links::qualify(item, &|name| types.contains(name));
        }
    }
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
        let holders: HashSet<Vec<String>> = own
            .iter()
            .flat_map(|(_, item)| (1..item.path.len()).map(|len| item.path[..len].to_vec()))
            .collect();
        let mut left: Vec<Placed> = Vec::new();
        for (at, mut item) in own {
            if holders.contains(&item.path) {
                item = own_members(item, &mut left);
            }
            left.push((at, item));
        }
        module.members.extend(left);
    }
    // By their names.
    let by_name = |name: &String| {
        let is_type = types.contains(name);
        is_type.then(|| path_of(name, &classes, &modules))
    };
    let members = read.iter_mut().flat_map(|m| &mut m.members);
    for item in members.map(|(_, item)| item).chain(&mut more) {
        find_names(item, &by_name);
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
    let merged = links::merged(more.iter(), &modules);
    for mut item in more {
        let is_module = is_class(&item) && modules.contains(&item.path);
        if is_module {
            for member in &mut item.members {
                if member.kind == ItemKind::Field {
                    member.kind = ItemKind::Variable;
                }
            }
        }
        // Not what only has its name.
        let known = if is_module {
            out.iter_mut().find(|m| m.path == item.path)
        } else {
            out.iter_mut().find_map(|m| find_type(m, &item.path))
        };
        if let Some(known) = known {
            merge(known, item);
        }
    }
    let moves = Moves::new(&out, &returned);
    moves.apply(&mut out);
    settle(&mut out);
    let merged = merged.iter().map(|path| moves.path_of(path)).collect();
    let targets = Targets {
        types: &types,
        path_of: &|name| moves.path_of(&path_of(name, &classes, &modules)),
        merged: &merged,
    };
    for item in &mut out {
        targets.link(item, &[]);
    }
    out
}

/// Gives the names in `item`, itself included, of types the paths of these.
fn find_names(item: &mut Item, by_name: &dyn Fn(&String) -> Option<Vec<String>>) {
    if let Some([name]) = item.reexport_of.as_deref()
        && let Some(path) = by_name(name)
    {
        item.reexport_of = Some(path);
    }
    for member in &mut item.members {
        find_names(member, by_name);
    }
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

fn is_type(item: &Item) -> bool {
    item.kind.is_type() || item.kind == ItemKind::TypeAlias
}

/// The type at `path` in `item`.
fn find_type<'i>(item: &'i mut Item, path: &[String]) -> Option<&'i mut Item> {
    if item.path == path && is_type(item) {
        return Some(item);
    }
    item.members.iter_mut().find_map(|m| find_type(m, path))
}

/// Leaves out what is documented twice: a field of a module that is another
/// module, or one of its types.
fn settle(modules: &mut [Item]) {
    let is_field = |m: &Item| m.kind == ItemKind::Variable || m.reexport_of.is_some();
    // Names of types of other modules, by which these go themselves.
    let mut names: Vec<Item> = Vec::new();
    for i in 0..modules.len() {
        let mut members: Vec<Item> = Vec::new();
        let mut fields: Vec<Item> = Vec::new();
        for member in std::mem::take(&mut modules[i].members) {
            let has_module = modules.iter().any(|m| m.path == member.path);
            if is_field(&member) && has_module {
                fields.push(member);
            } else {
                members.push(member);
            }
        }
        // What is said of a private field is not for all.
        fields.retain(|field| field.visibility == Visibility::Public);
        for mut field in fields {
            let module = modules.iter_mut().find(|m| m.path == field.path);
            match module {
                Some(module) if module.docs.is_none() => take_docs(module, &mut field),
                _ if field.docs.is_some() => members.push(field),
                _ => {}
            }
        }
        let of_types: HashSet<Vec<String>> = members
            .iter()
            .filter(|m| is_type(m))
            .map(|m| m.path.clone())
            .collect();
        let (fields, mut members): (Vec<Item>, Vec<Item>) = members
            .into_iter()
            .partition(|m| is_field(m) && of_types.contains(&m.path));
        for mut field in fields {
            if field.reexport_of.is_some() {
                field.signature = None;
            }
            let known = members.iter_mut().find(|m| m.path == field.path);
            if let Some(known) = known {
                merge(known, field);
            }
        }
        let (own, members) = members
            .into_iter()
            .partition(|m| m.reexport_of.as_ref() == Some(&m.path));
        names.extend::<Vec<Item>>(own);
        modules[i].members = members;
    }
    for mut name in names {
        let ty = modules.iter_mut().find_map(|m| find_type(m, &name.path));
        if let Some(ty) = ty.filter(|ty| ty.docs.is_none() && name.docs.is_some()) {
            take_docs(ty, &mut name);
        }
    }
}

/// Reports what cannot be parsed of `source`: the first mistake in its code,
/// as others may come of it, and each line of annotations with one.
/// Whether there is one in the code.
fn report(
    source: &Source<'_>,
    tree: &emmylua_parser::LuaSyntaxTree,
    comments: &[LuaComment],
    written: Written,
    problems: &mut Vec<Diagnostic>,
) -> bool {
    let mut lines = Vec::new();
    let mut is_code_reported = false;
    for error in tree.get_errors() {
        // LDoc's tags are none of the parser's.
        if written == Written::Ldoc && error.kind == LuaParseErrorKind::DocError {
            continue;
        }
        let mut at = usize::from(error.range.start());
        let start = error.range.start();
        // Nor what it takes for its own; a comment that is not closed is.
        let is_inside =
            |c: &LuaComment| c.get_range().contains(start) && c.get_range().start() < start;
        if written == Written::Ldoc && comments.iter().any(is_inside) {
            continue;
        }
        let in_comment = written == Written::LuaCats
            && comments.iter().any(|c| {
                let range = c.get_range();
                range.start() <= start && start <= range.end()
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
        if in_comment && lines.contains(&line) {
            continue;
        }
        if in_comment {
            lines.push(line);
            let message = format!("this annotation is not understood: {}", error.message);
            problems.push(source.problem(at, &message));
        } else if !is_code_reported {
            is_code_reported = true;
            problems.push(source.problem(at, &error.message));
        }
    }
    is_code_reported
}

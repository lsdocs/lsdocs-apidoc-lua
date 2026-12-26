//! What a module, or a class or a table in one, takes from another module:
//! `area = require("impl").area`.
//!
//! What everyone can see where it is defined stays there, and the other
//! names lead to it. What is in a private file is documented where a public
//! module exports it. A type goes by the name in its annotation all the
//! same.

use std::collections::{HashMap, HashSet};

use lsdocs_apidoc::{Item, ItemKind, Visibility};

use crate::items::{REEXPORT, merge, only_a_name, take_docs};

type Path = Vec<String>;

/// How many names may lead from one to another.
const STEPS: usize = 64;

/// How long the path of what goes elsewhere may be: private tables may hold
/// one another.
const DEPTH: usize = 16;

/// What is at a path.
struct Entry {
    kind: ItemKind,
    visibility: Visibility,
    /// The module it is in: its number. Its own, for a module.
    module: usize,
    /// Whether it and what it is in are public, but for the module.
    is_open: bool,
    /// What it is another name of, as it is written.
    of: Option<Path>,
}

impl Entry {
    /// Which of the items at a path is the one it names: a type comes before
    /// a field with it, and that before a name of something else.
    fn rank(&self) -> u8 {
        match self.kind {
            _ if self.of.is_some() => 0,
            _ if is_type(&self.kind) || self.kind.is_module() => 2,
            _ => 1,
        }
    }
}

/// Another name of something.
struct Export {
    path: Path,
    module: usize,
    is_open: bool,
    /// What it leads to where that is defined; `None` if nothing is known
    /// of it.
    target: Option<Path>,
}

/// Where everything is documented in the end.
pub(crate) struct Moves {
    entries: HashMap<Path, Entry>,
    modules: Vec<Path>,
    exports: Vec<Export>,
    /// The new paths of what is documented elsewhere than in its module, and
    /// by which name that is.
    moved: HashMap<Path, (Path, Path)>,
    /// The modules that are public, or are by now.
    shown: HashSet<usize>,
}

impl Moves {
    /// For `modules`, each of a path of its own. `returned` is the paths of
    /// the types that modules return.
    pub fn new(modules: &[Item], returned: &HashMap<Path, Path>) -> Self {
        let mut moves = Self {
            entries: HashMap::new(),
            modules: modules.iter().map(|m| m.path.clone()).collect(),
            exports: Vec::new(),
            moved: HashMap::new(),
            shown: HashSet::new(),
        };
        for (i, module) in modules.iter().enumerate() {
            if module.visibility == Visibility::Public {
                moves.shown.insert(i);
            }
            moves.enter(module, i, true);
        }
        for i in 0..moves.exports.len() {
            let path = moves.exports[i].path.clone();
            let of = moves.exports[i].target.take();
            let is_it = moves.entries.get(&path).is_some_and(|e| e.of.is_none());
            // It may lead to the type that has this very name.
            let mut seen: HashSet<Path> = (!is_it).then_some(path).into_iter().collect();
            let target = of.and_then(|of| moves.chase(&of, returned, &mut seen).ok().flatten());
            moves.exports[i].target = target;
        }
        moves.decide();
        moves
    }

    /// Adds `item`, of the module `module`, and what is in it.
    fn enter(&mut self, item: &Item, module: usize, is_open: bool) {
        let is_open = is_open && (item.kind.is_module() || item.visibility == Visibility::Public);
        if let Some(of) = &item.reexport_of {
            self.exports.push(Export {
                path: item.path.clone(),
                module,
                is_open,
                target: Some(of.clone()),
            });
        }
        let entry = Entry {
            kind: item.kind.clone(),
            visibility: item.visibility,
            module,
            is_open,
            of: item.reexport_of.clone(),
        };
        match self.entries.get(&item.path) {
            Some(known) if known.rank() >= entry.rank() => {}
            _ => {
                self.entries.insert(item.path.clone(), entry);
            }
        }
        for member in &item.members {
            self.enter(member, module, is_open);
        }
    }

    /// The path of the item `path` leads to, if there is one; `Err` for
    /// names that lead to each other.
    fn chase(
        &self,
        path: &Path,
        returned: &HashMap<Path, Path>,
        seen: &mut HashSet<Path>,
    ) -> Result<Option<Path>, ()> {
        // They may do so by ever longer paths.
        if !seen.insert(path.clone()) || seen.len() > STEPS {
            return Err(());
        }
        if let Some(ty) = returned.get(path) {
            return Ok(Some(ty.clone()));
        }
        if let Some(entry) = self.entries.get(path) {
            let Some(of) = &entry.of else {
                return Ok(Some(path.clone()));
            };
            // Of nothing known, it is all there is.
            let found = self.chase(of, returned, seen)?;
            return Ok(found.or_else(|| Some(path.clone())));
        }
        for len in (1..path.len()).rev() {
            let (outer, rest) = path.split_at(len);
            let outer = outer.to_vec();
            let of = self.entries.get(&outer).and_then(|e| e.of.as_ref());
            for of in [of, returned.get(&outer)].into_iter().flatten() {
                let full: Path = of.iter().chain(rest).cloned().collect();
                if let Some(found) = self.chase(&full, returned, seen)? {
                    return Ok(Some(found));
                }
            }
        }
        Ok(None)
    }

    /// Whether `export` is a name in a class or a table, not in a module.
    fn is_held(&self, export: &Export) -> bool {
        let (_, holder) = export.path.split_last().unwrap_or((&String::new(), &[]));
        let holder = self.entries.get(holder);
        holder.is_some_and(|e| !e.kind.is_module())
    }

    /// Finds what is documented where it is exported: in the module of the
    /// shortest path, or else in a class or table there. The other names are
    /// links to it.
    fn decide(&mut self) {
        let mut order: Vec<usize> = (0..self.exports.len()).collect();
        order.sort_by_key(|&i| {
            let export = &self.exports[i];
            let path = &self.modules[export.module];
            let len = path.iter().map(String::len).sum::<usize>();
            (self.is_held(export), path.len(), len)
        });
        // Modules and types first: what is in one is documented there. What
        // moves may export more.
        while self.move_all(&order, &ItemKind::is_module)
            || self.move_all(&order, &is_type)
            || self.move_all(&order, &|_| true)
        {}
    }

    /// Moves those that are exported and `wanted`. Whether there are any.
    fn move_all(&mut self, order: &[usize], wanted: &dyn Fn(&ItemKind) -> bool) -> bool {
        let mut is_any = false;
        for &i in order {
            let export = &self.exports[i];
            let Some(target) = &export.target else {
                continue;
            };
            let is_open = export.is_open && self.shown.contains(&export.module);
            if !is_open && !self.is_shown_elsewhere(&export.path) || self.is_shown(target) {
                continue;
            }
            let Some(entry) = self
                .entries
                .get(target)
                .filter(|e| e.of.is_none() && wanted(&e.kind))
            else {
                continue;
            };
            // Private by more than its name.
            let own = target.last().map_or("", String::as_str);
            let is_said = entry.visibility != Visibility::Public && !own.starts_with('_');
            if is_said && !entry.kind.is_module() {
                continue;
            }
            let by = self.path_of(&export.path);
            let is_taken = by != *target && self.entries.get(&by).is_some_and(|e| e.rank() == 2);
            // A class or a table holds no modules.
            if entry.kind.is_module() && (is_taken || self.is_held(export)) {
                continue;
            }
            if by.len() > DEPTH && !is_type(&entry.kind) {
                continue;
            }
            let is_apart = is_taken || !target.starts_with(&self.modules[entry.module]);
            let to = if is_type(&entry.kind) && is_apart {
                target.clone()
            } else {
                by
            };
            if entry.kind.is_module() {
                self.shown.insert(entry.module);
            }
            self.moved.insert(target.clone(), (to, export.path.clone()));
            is_any = true;
        }
        is_any
    }

    /// Whether the item at `path` is public, there or where it goes.
    fn is_shown(&self, path: &Path) -> bool {
        let is_open = |e: &Entry| e.is_open && self.shown.contains(&e.module);
        self.entries.get(path).is_some_and(is_open) || self.is_shown_elsewhere(path)
    }

    /// Whether the item at `path` goes elsewhere, and is public there.
    fn is_shown_elsewhere(&self, path: &Path) -> bool {
        let is_public = |path: &[String]| {
            let entry = self.entries.get(path);
            entry.is_none_or(|e| e.visibility == Visibility::Public)
        };
        self.step(path).is_some_and(|(len, _)| {
            // And so is what it is in there.
            (len + 1..=path.len()).all(|len| is_public(&path[..len]))
        })
    }

    /// The part of `path` that goes elsewhere, and where to.
    fn step(&self, path: &Path) -> Option<(usize, &Path)> {
        let module = self.entries.get(path).map(|e| e.module);
        (1..=path.len()).rev().find_map(|len| {
            let outer = &path[..len];
            let (to, _) = self.moved.get(outer)?;
            // A module in a module is one of its own.
            let is_other = self.entries.get(outer).is_some_and(|e| {
                e.kind.is_module() && module.is_some_and(|module| module != e.module)
            });
            (!is_other).then_some((len, to))
        })
    }

    /// Where what is at `path` is documented.
    pub fn path_of(&self, path: &Path) -> Path {
        match self.step(path) {
            Some((len, to)) => to.iter().chain(&path[len..]).cloned().collect(),
            None => path.clone(),
        }
    }

    /// Puts everything in `modules` where it is documented.
    pub fn apply(&self, modules: &mut [Item]) {
        let mut arriving = Arriving::default();
        for module in modules.iter_mut() {
            self.take(module, &mut arriving);
        }
        for export in &self.exports {
            // Not a hidden name of nothing known.
            let is_known = |of: &&Path| {
                self.is_shown(of) || self.entries.get(*of).is_some_and(|e| e.of.is_none())
            };
            let target = export.target.as_ref().filter(is_known);
            let target = target.map(|of| Target {
                path: self.path_of(of),
                is_moved: self.step(of).is_some(),
                is_shown: self.is_shown(of),
            });
            arriving.targets.insert(&export.path, target);
        }
        for (from, (_, by)) in &self.moved {
            if self.modules.contains(from) {
                arriving.whole.insert(by, None);
            }
        }
        for module in modules.iter_mut() {
            self.settle(module, &mut arriving);
            module.members.append(&mut arriving.types);
        }
        let mut names: Vec<Item> = Vec::new();
        for module in modules.iter_mut() {
            let Some((to, by)) = self.moved.get(&module.path) else {
                continue;
            };
            let from = module.path.clone();
            names.push(name_for(module, to));
            rebase(module, &from, to);
            module.visibility = Visibility::Public;
            let field = arriving.whole.get_mut(by).and_then(Option::as_mut);
            if let Some(field) = field.filter(|field| field.docs.is_some()) {
                take_docs(module, field);
            }
        }
        for name in names {
            let holders = modules
                .iter_mut()
                .filter(|m| name.path.starts_with(&m.path));
            if let Some(holder) = holders.max_by_key(|m| m.path.len()) {
                holder.members.push(name);
            }
        }
    }

    /// Takes what is documented elsewhere out of `item`, and leaves its name
    /// there.
    fn take<'m>(&'m self, item: &mut Item, arriving: &mut Arriving<'m>) {
        let members = std::mem::take(&mut item.members);
        let names = members.iter().filter(|m| m.reexport_of.is_some());
        let names: HashSet<Path> = names.map(|m| m.path.clone()).collect();
        for mut member in members {
            self.take(&mut member, arriving);
            let kind = self.entries.get(&member.path).map(|e| &e.kind);
            let is_it = kind == Some(&member.kind) && member.reexport_of.is_none();
            let moved = self.moved.get(&member.path).filter(|_| is_it);
            let Some((to, by)) = moved else {
                item.members.push(member);
                continue;
            };
            if *to != member.path && !names.contains(&member.path) {
                item.members.push(name_for(&member, to));
            }
            member.visibility = Visibility::Public;
            arriving.items.insert(by, member);
        }
    }

    /// Makes the names in `item` lead to what they stand for, and puts what
    /// is documented by one there.
    fn settle(&self, item: &mut Item, arriving: &mut Arriving<'_>) {
        // Of data, by what it is in.
        let data = match item.kind {
            ItemKind::Class => ItemKind::Field,
            _ => ItemKind::Variable,
        };
        let is_table = !item.kind.is_module() && !is_type(&item.kind);
        for mut member in std::mem::take(&mut item.members) {
            let is_empty = member.members.is_empty();
            self.settle(&mut member, arriving);
            let is_said = member.docs.is_some() || member.ty.is_some();
            if is_table && !is_empty && !is_said && member.reexport_of.is_none() {
                // It is there for these.
                let is_hidden =
                    |m: &Item| m.reexport_of.is_some() && m.visibility == Visibility::Private;
                if member.members.is_empty() {
                    continue;
                }
                if member.members.iter().all(is_hidden) {
                    member.visibility = Visibility::Private;
                }
            }
            let is_name = member.reexport_of.is_some();
            let target = arriving.targets.get(&member.path).filter(|_| is_name);
            let Some(target) = target.cloned() else {
                item.members.push(member);
                continue;
            };
            let Some(Target {
                path: target,
                is_moved,
                is_shown,
            }) = target
            else {
                // Only the name is known. In a table that is not worth one.
                if !is_table || member.docs.is_some() || !member.members.is_empty() {
                    only_a_name(&mut member, data.clone());
                    item.members.push(member);
                }
                continue;
            };
            if let Some(field) = arriving.whole.get_mut(&member.path) {
                *field = Some(member);
                continue;
            }
            if let Some(mut new) = arriving.items.remove(&member.path) {
                let is_type = is_type(&new.kind);
                self.settle(&mut new, arriving);
                if matches!(
                    new.kind,
                    ItemKind::Field | ItemKind::Variant | ItemKind::Variable
                ) {
                    new.kind = data.clone();
                    new.construct = None;
                }
                let from = new.path.clone();
                rebase(&mut new, &from, &self.path_of(&from));
                // What the module adds to it, or writes anew.
                for mut own in std::mem::take(&mut member.members) {
                    rebase(&mut own, &member.path, &new.path);
                    if own.reexport_of.as_ref() == Some(&own.path) {
                        continue; // The same as is there.
                    }
                    match new.members.iter_mut().find(|m| m.path == own.path) {
                        Some(known) if own.reexport_of.is_some() => *known = own,
                        Some(known) => {
                            std::mem::swap(known, &mut own);
                            merge(known, own);
                        }
                        None => new.members.push(own),
                    }
                }
                if !is_type {
                    if member.docs.is_some() {
                        take_docs(&mut new, &mut member);
                    }
                    new.extra.append(&mut member.extra);
                    new.sections.append(&mut member.sections);
                }
                if !is_type {
                    item.members.push(new);
                    continue;
                }
                // Types are in modules, whatever holds them.
                if item.kind.is_module() {
                    item.members.push(new);
                } else {
                    arriving.types.push(new);
                }
            }
            if !member.members.is_empty() {
                // More than a name.
                only_a_name(&mut member, data.clone());
                item.members.push(member);
                continue;
            }
            let path = self.path_of(&member.path);
            if is_moved {
                lead_to(&mut member, &path, &target);
            }
            if is_table && !is_shown {
                member.visibility = Visibility::Private;
            }
            let is_it = path == target;
            member.reexport_of = Some(target);
            if is_it && !item.kind.is_module() {
                member.path = path;
                // What is said there is of the module or type itself.
                arriving.types.push(member);
            } else {
                item.members.push(member);
            }
        }
    }
}

/// What a name leads to.
#[derive(Clone)]
struct Target {
    path: Path,
    /// Whether it is documented elsewhere than where it is defined.
    is_moved: bool,
    is_shown: bool,
}

/// What is put where names are, by these.
#[derive(Default)]
struct Arriving<'m> {
    items: HashMap<&'m Path, Item>,
    /// What each name leads to.
    targets: HashMap<&'m Path, Option<Target>>,
    /// The names of whole modules, with the field each was once found.
    whole: HashMap<&'m Path, Option<Item>>,
    /// The types out of the names in classes and tables, and the names there
    /// that are those of modules and types themselves.
    types: Vec<Item>,
}

/// The name `item` had, for what is at `to` now.
fn name_for(item: &Item, to: &Path) -> Item {
    let mut name = Item::new(ItemKind::Other(REEXPORT.to_owned()), item.path.clone());
    name.location.clone_from(&item.location);
    name.visibility = item.visibility;
    lead_to(&mut name, &item.path, to);
    name.reexport_of = Some(to.clone());
    name
}

/// Makes the signature of `item`, a name at `path`, say it is that of `to`.
fn lead_to(item: &mut Item, path: &Path, to: &Path) {
    let text = format!("{} = {}", path.join("."), to.join("."));
    item.signature.get_or_insert_default().text = Some(text);
}

fn is_type(kind: &ItemKind) -> bool {
    kind.is_type() || *kind == ItemKind::TypeAlias
}

/// Puts `to` for `from` at the start of the paths of `item` and all in it.
fn rebase(item: &mut Item, from: &Path, to: &Path) {
    if let Some(rest) = item.path.strip_prefix(&from[..]) {
        item.path = to.iter().chain(rest).cloned().collect();
        if let Some(of) = item.reexport_of.clone() {
            let path = item.path.clone();
            lead_to(item, &path, &of);
        }
    }
    for inner in item.members.iter_mut().chain(&mut item.overloads) {
        rebase(inner, from, to);
    }
}

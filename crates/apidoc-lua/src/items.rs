//! The names of a file as API items.

use lsdocs_apidoc::{Item, ItemKind, Location, Param, ParamKind, Signature, Visibility};

use crate::annotations::{Annotations, Declares, FieldDoc, joined};
use crate::scope::{Scope, Slot, SlotId, Value};

/// What the apidoc library calls a name for what is documented elsewhere.
const REEXPORT: &str = "re-export";

/// An item and where in the file it is.
pub(crate) type Placed = (usize, Item);

/// Where a name is, which says what of it is shown and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum In {
    Module,
    /// A table in a module: of undocumented data nothing is shown.
    Table,
    Class,
    Enum,
}

/// Builds the items of a file.
pub(crate) struct Builder<'a> {
    pub scope: &'a Scope<'a>,
    /// Where the byte at a position is.
    pub location: &'a dyn Fn(usize) -> Location,
    /// What is wrong, with where.
    pub problems: Vec<(usize, String)>,
    /// The tables being read, as one may hold itself.
    reading: Vec<SlotId>,
}

impl<'a> Builder<'a> {
    pub fn new(scope: &'a Scope<'a>, location: &'a dyn Fn(usize) -> Location) -> Self {
        Self {
            scope,
            location,
            problems: Vec::new(),
            reading: Vec::new(),
        }
    }

    /// Reads what `module`, a new item, is.
    pub fn module(&mut self, module: &mut Item, is_named_by_meta: bool) -> Vec<Placed> {
        if let Some(said) = &self.scope.introduction {
            self.describe(module, said);
        }
        let mut members = Vec::new();
        if let Some(returned) = self.scope.returned {
            let table = self.scope.follow(returned);
            let own = [returned, table].map(|id| &self.scope.slots[id]);
            for said in own.iter().filter_map(|s| s.said.as_ref()) {
                self.describe(module, said);
            }
            // A class is an item of its own.
            if own.iter().all(|s| s.ty.is_none()) {
                members.extend(self.members(table, &module.path, In::Module));
            }
        }
        if self.scope.meta.is_some() {
            for id in &self.scope.globals {
                let path = vec![self.scope.slots[*id].name.clone()];
                self.global(*id, path, module, is_named_by_meta, &mut members);
            }
        }
        members
    }

    /// Adds the global `id` at `path` of a `---@meta` file to `members`, or
    /// what is in it if it is only there to hold that.
    fn global(
        &mut self,
        id: SlotId,
        path: Vec<String>,
        module: &mut Item,
        is_named_by_meta: bool,
        members: &mut Vec<Placed>,
    ) {
        let slot = &self.scope.slots[id];
        if slot.ty.is_some() || self.reading.contains(&id) {
            return;
        }
        let holds_module = is_named_by_meta && module.path.starts_with(&path);
        if slot.is_declared && !holds_module {
            members.extend(self.member(id, path, In::Module));
            return;
        }
        if path == module.path
            && let Some(said) = &slot.said
        {
            self.describe(module, said);
        }
        self.reading.push(id);
        for field in &slot.fields {
            let mut path = path.clone();
            path.push(self.scope.slots[*field].name.clone());
            self.global(*field, path, module, is_named_by_meta, members);
        }
        self.reading.pop();
    }

    /// The items of the types the file declares, each at a path of its
    /// name alone.
    pub fn types(&mut self) -> Vec<Placed> {
        let mut out = Vec::new();
        for ty in &self.scope.types {
            let said = &ty.said;
            let (kind, name) = match &said.declares {
                Declares::Class(name) => (ItemKind::Class, name),
                Declares::Alias(name) => (ItemKind::TypeAlias, name),
                Declares::Enum(name) => (ItemKind::Enum, name),
                Declares::Following => continue,
            };
            if name.is_empty() {
                continue;
            }
            let mut item = Item::new(kind, vec![name.clone()]);
            item.location = Some((self.location)(said.at));
            self.describe(&mut item, said);
            let own = name.rsplit('.').next().unwrap_or(name);
            item.visibility = said.visibility.unwrap_or(by_name(own));
            item.bases.clone_from(&said.bases);
            if !said.generics.is_empty() {
                item.signature = Some(Signature {
                    generics: said.generics.clone(),
                    ..Signature::default()
                });
            }
            if !said.operators.is_empty() {
                let all = said.operators.iter().map(|o| format!("- ``{o}``"));
                let all: Vec<String> = all.collect();
                item.sections.push(("Operators".to_owned(), all.join("\n")));
            }
            let table = ty.slot.map(|id| self.scope.follow(id));
            let members = match item.kind {
                ItemKind::Class => self.class_members(&item.path, &said.fields, table),
                ItemKind::Enum => {
                    if said.is_key {
                        item.extra.insert("key".to_owned(), String::new());
                    }
                    table.map_or_else(Vec::new, |t| self.members(t, &item.path, In::Enum))
                }
                _ => {
                    item.ty.clone_from(&said.ty);
                    Vec::new()
                }
            };
            item.members = in_order(members);
            out.push((said.at, item));
        }
        out
    }

    /// The members of a class with the annotated `fields` and the `table`.
    fn class_members(
        &mut self,
        path: &[String],
        fields: &[FieldDoc],
        table: Option<SlotId>,
    ) -> Vec<Placed> {
        let assigned = table.map_or_else(Vec::new, |t| self.members(t, path, In::Class));
        let mut out: Vec<Placed> = Vec::new();
        for field in fields {
            let mut path = path.to_vec();
            path.push(field.name.clone());
            if out.iter().any(|(_, known)| known.path == path) {
                continue;
            }
            let mut item = Item::new(ItemKind::Field, path);
            item.location = Some((self.location)(field.at));
            item.visibility = field.visibility.unwrap_or(by_name(&field.name));
            item.ty = Some(field.ty.clone()).filter(|t| !t.is_empty());
            if field.optional {
                item.extra.insert("optional".to_owned(), String::new());
            }
            set_docs(&mut item, &field.docs);
            out.push((field.at, item));
        }
        for (at, mut item) in assigned {
            let Some((_, known)) = out.iter_mut().find(|(_, known)| known.path == item.path) else {
                out.push((at, item));
                continue;
            };
            if item.kind.is_callable() {
                let field = fields.iter().find(|f| Some(&f.name) == item.path.last());
                if let Some(typed) = field.and_then(|f| f.signature.as_ref())
                    && item.overloads.is_empty()
                {
                    fill(item.signature.get_or_insert_default(), typed);
                }
            } else {
                item.ty = item.ty.take().or(known.ty.take());
                item.extra.append(&mut known.extra);
            }
            if item.docs.is_none() {
                item.docs = known.docs.take();
                item.docs_map = std::mem::take(&mut known.docs_map);
                item.docs_nodes = std::mem::take(&mut known.docs_nodes);
            }
            if item.visibility == Visibility::Public {
                item.visibility = known.visibility;
            }
            *known = item;
        }
        out
    }

    /// What is in the table `table` at `path`.
    fn members(&mut self, table: SlotId, path: &[String], within: In) -> Vec<Placed> {
        if self.reading.contains(&table) {
            return Vec::new();
        }
        self.reading.push(table);
        let mut out = Vec::new();
        for id in &self.scope.slots[table].fields {
            let mut path = path.to_vec();
            path.push(self.scope.slots[*id].name.clone());
            out.extend(self.member(*id, path, within));
        }
        self.reading.pop();
        out
    }

    /// The item of the name `id`, at `path`; none if it is one elsewhere,
    /// or not worth one.
    fn member(&mut self, id: SlotId, path: Vec<String>, within: In) -> Option<Placed> {
        let scope = self.scope;
        let slot = &scope.slots[id];
        let of = &scope.slots[scope.follow(id)];
        if let Some(ty) = slot.ty.or(of.ty) {
            let name = scope.types[ty].said.declares.name()?;
            return (within == In::Module)
                .then(|| self.elsewhere(slot, path, vec![name.to_owned()]));
        }
        if let Value::Module(name) = &of.value
            && within == In::Module
            && slot.said.is_none()
        {
            let name = name.split(['.', '/']).map(str::to_owned).collect();
            return Some(self.elsewhere(slot, path, name));
        }
        // Its own comment, or that of what it stands for.
        let origin = if slot.said.is_some() { slot } else { of };
        let said = origin.said.as_ref();
        let params = match &of.value {
            Value::Function(params) => Some(params.as_slice()),
            _ => None,
        };
        let is_function = params.is_some() || said.is_some_and(Annotations::is_callable);
        let kind = match within {
            In::Enum => ItemKind::Variant,
            _ if is_function && slot.is_method => ItemKind::Method,
            _ if is_function => ItemKind::Function,
            In::Class => ItemKind::Field,
            _ => ItemKind::Variable,
        };
        let is_table =
            slot.name != of.name || matches!(of.value, Value::Table) || !of.fields.is_empty();
        let mut item = Item::new(kind, path);
        if within == In::Enum {
            item.construct = Some("field".to_owned());
        }
        if !is_function && is_table {
            let members = self.members(scope.follow(id), &item.path, In::Table);
            item.members = in_order(members);
        }
        if within == In::Table && !is_function && said.is_none() && item.members.is_empty() {
            return None;
        }
        // Positions in the comment are those of its file, which is this one.
        let place = if slot.said.is_none() && is_function {
            of
        } else {
            slot
        };
        item.location = Some((self.location)(place.at));
        item.visibility = by_name(&slot.name);
        if let Some(said) = said {
            self.describe(&mut item, said);
        }
        if is_function && within != In::Enum {
            self.callable(&mut item, slot, params, said);
        } else {
            if let Value::Literal(value) = &of.value {
                item.value = Some(value.clone());
            }
            item.ty = said.and_then(|s| s.ty.clone());
        }
        Some((slot.at, item))
    }

    /// The name `slot` at `path` for what is documented at `of`.
    fn elsewhere(&self, slot: &Slot, path: Vec<String>, of: Vec<String>) -> Placed {
        let mut item = Item::new(ItemKind::Other(REEXPORT.to_owned()), path);
        item.location = Some((self.location)(slot.at));
        item.visibility = by_name(&slot.name);
        item.signature = Some(Signature {
            text: Some(format!("{} = {}", item.path.join("."), of.join("."))),
            ..Signature::default()
        });
        item.reexport_of = Some(of);
        (slot.at, item)
    }

    /// Gives `item` its signatures: of the parameters `params`, if they are
    /// known, and what is `said` of them.
    fn callable(
        &mut self,
        item: &mut Item,
        slot: &Slot,
        params: Option<&[String]>,
        said: Option<&Annotations>,
    ) {
        let nothing = Annotations::default();
        let said = said.unwrap_or(&nothing);
        let mut signature = Signature {
            generics: said.generics.clone(),
            params: said.params.clone(),
            returns: joined(&said.returns),
            modifiers: said.modifiers.clone(),
            ..Signature::default()
        };
        if let Some(params) = params {
            let documented = std::mem::take(&mut signature.params);
            for (param, at) in documented.iter().zip(&said.params_at) {
                let name = bare(&param.name);
                let is_self = name == "self" && slot.is_method;
                if !is_self && !params.iter().any(|p| p == name) {
                    let message = format!("`{}` has no parameter `{name}`", slot.written);
                    self.problems.push((*at, message));
                }
            }
            signature.params = params.iter().map(|name| new_param(name)).collect();
            fill_params(&mut signature.params, &documented);
        }
        item.signature = Some(signature);
        for overload in &said.overloads {
            let mut other = Item::new(item.kind.clone(), item.path.clone());
            other.signature = Some(overload.clone());
            other.location.clone_from(&item.location);
            other.visibility = item.visibility;
            item.add_overload(other);
        }
    }

    /// Gives `item` what is `said` of it, whatever it is.
    fn describe(&self, item: &mut Item, said: &Annotations) {
        if item.docs.is_none() {
            set_docs(item, &said.docs);
        }
        if let Some(visibility) = said.visibility {
            item.visibility = visibility;
        }
        if let Some(version) = &said.version {
            let section = ("Lua version".to_owned(), version.clone());
            item.sections.push(section);
        }
        item.extra.extend(said.extra.clone());
    }
}

fn set_docs(item: &mut Item, docs: &crate::annotations::DocText) {
    if !docs.text.is_empty() {
        item.docs = Some(docs.text.clone());
        item.docs_map.clone_from(&docs.map);
        item.docs_nodes.clone_from(&docs.nodes);
    }
}

/// `items` in the order of the source.
pub(crate) fn in_order(mut items: Vec<Placed>) -> Vec<Item> {
    items.sort_by_key(|(at, _)| *at);
    items.into_iter().map(|(_, item)| item).collect()
}

/// Who can use what is called `name`, if nothing else says so.
fn by_name(name: &str) -> Visibility {
    if name.starts_with('_') {
        Visibility::Private
    } else {
        Visibility::Public
    }
}

/// The name of a parameter without the `?` of an optional one.
fn bare(name: &str) -> &str {
    name.strip_suffix('?').unwrap_or(name)
}

fn new_param(name: &str) -> Param {
    Param {
        name: name.to_owned(),
        kind: if name == "..." {
            ParamKind::Variadic
        } else {
            ParamKind::Normal
        },
        ..Param::default()
    }
}

/// Gives `params` what `known` says of those of their names.
fn fill_params(params: &mut [Param], known: &[Param]) {
    for param in params.iter_mut().filter(|p| p.ty.is_none()) {
        let found = known.iter().find(|k| bare(&k.name) == bare(&param.name));
        if let Some(found) = found {
            *param = found.clone();
        }
    }
}

/// Gives `signature` what it does not say and `known` does.
fn fill(signature: &mut Signature, known: &Signature) {
    fill_params(&mut signature.params, &known.params);
    if signature.returns.is_none() {
        signature.returns.clone_from(&known.returns);
    }
    if signature.generics.is_empty() {
        signature.generics.clone_from(&known.generics);
    }
    if signature.modifiers.is_empty() {
        signature.modifiers.clone_from(&known.modifiers);
    }
}

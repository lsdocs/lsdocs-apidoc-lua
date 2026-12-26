//! The names of a file as API items.

use lsdocs_apidoc::{Item, ItemKind, Location, Param, ParamKind, Signature, Visibility};

use crate::annotations::{Annotations, Declares, FieldDoc, joined};
use crate::scope::{Scope, Slot, SlotId, Value};

/// What the apidoc library calls a name for what is documented elsewhere.
pub(crate) const REEXPORT: &str = "re-export";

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

/// How deep tables in tables are read: names may be shared by many.
const DEPTH: usize = 8;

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
                ItemKind::Class => {
                    let mut all =
                        table.map_or_else(Vec::new, |t| self.members(t, &item.path, In::Class));
                    for id in &ty.more {
                        let mut path = item.path.clone();
                        path.push(self.scope.slots[*id].name.clone());
                        all.extend(self.member(*id, path, In::Class));
                    }
                    self.with_fields(&item.path, &said.fields, all, &ItemKind::Field)
                }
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

    /// The members of the class or table at `path`, `assigned` in the code,
    /// with the annotated `fields`, each a `kind`.
    fn with_fields(
        &self,
        path: &[String],
        fields: &[FieldDoc],
        assigned: Vec<Placed>,
        kind: &ItemKind,
    ) -> Vec<Placed> {
        let mut out: Vec<Placed> = Vec::new();
        for field in fields {
            let mut path = path.to_vec();
            path.push(field.name.clone());
            let mut item = Item::new(kind.clone(), path);
            item.location = Some((self.location)(field.at));
            item.visibility = field.visibility.unwrap_or(by_name(&field.name));
            item.ty = Some(field.ty.clone()).filter(|t| !t.is_empty());
            // For the function it may be given.
            item.signature.clone_from(&field.signature);
            item.value.clone_from(&field.default);
            if field.optional {
                item.extra.insert("optional".to_owned(), String::new());
            }
            set_docs(&mut item, &field.docs);
            match out.iter_mut().find(|(_, known)| known.path == item.path) {
                Some((_, known)) => declare_again(known, item),
                None => out.push((field.at, item)),
            }
        }
        for (at, mut item) in assigned {
            let Some((_, known)) = out.iter_mut().find(|(_, known)| known.path == item.path) else {
                out.push((at, item));
                continue;
            };
            merge(
                &mut item,
                std::mem::replace(known, Item::new(ItemKind::Field, Vec::new())),
            );
            *known = item;
        }
        out
    }

    /// What is in the table `table` at `path`.
    fn members(&mut self, table: SlotId, path: &[String], within: In) -> Vec<Placed> {
        if self.reading.len() >= DEPTH || self.reading.contains(&table) {
            return Vec::new();
        }
        self.reading.push(table);
        let mut out = Vec::new();
        for id in &self.scope.slots[table].fields {
            if self.scope.moved.contains(id) {
                continue;
            }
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
        let is_typed = |said: &Annotations| said.is_callable() || said.ty.is_some();
        // In a class, a field has the type written over it.
        let is_field =
            within != In::Module && slot.ty.is_none() && slot.said.as_ref().is_some_and(is_typed);
        if let Some(ty) = slot.ty.or(of.ty).filter(|_| !is_field) {
            let name = scope.types[ty].said.declares.name()?;
            // Not in itself, as in `T.__index = T`.
            let is_own =
                within != In::Module && (1..=path.len()).any(|len| path[..len].join(".") == name);
            return (within != In::Enum && !is_own)
                .then(|| self.elsewhere(slot, path, vec![name.to_owned()]));
        }
        if let Value::Module(name) = &of.value
            && within != In::Enum
            && !is_field
        {
            return Some(self.elsewhere(slot, path, module_path(name)));
        }
        // With parameters or a type of its own it is documented here.
        let own = slot.said.as_ref().or(of.said.as_ref());
        if let Value::Member(module, names) = &of.value
            && within != In::Enum
            && !own.is_some_and(is_typed)
        {
            let mut name = module_path(module);
            name.extend_from_slice(names);
            let (at, mut item) = self.elsewhere(slot, path, name);
            if slot.said.is_none()
                && let Some(said) = own
            {
                self.describe(&mut item, said);
            }
            // What is added to it here.
            let members = self.members(scope.follow(id), &item.path, In::Table);
            item.members = in_order(members);
            return Some((at, item));
        }
        // Its own comment, or that of what it stands for.
        let origin = scope.origin(id);
        let said = origin.said.as_ref();
        let params = match &of.value {
            Value::Function(params) => Some(params.as_slice()),
            _ => None,
        };
        let is_function = params.is_some() || said.is_some_and(Annotations::is_callable);
        let kind = match within {
            In::Enum if params.is_none() => ItemKind::Variant,
            _ if is_function && slot.is_method => ItemKind::Method,
            _ if is_function => ItemKind::Function,
            In::Class => ItemKind::Field,
            _ => ItemKind::Variable,
        };
        let is_table =
            slot.name != of.name || matches!(of.value, Value::Table) || !of.fields.is_empty();
        let mut item = Item::new(kind, path);
        let is_value = item.kind == ItemKind::Variant;
        if is_value {
            item.construct = Some("field".to_owned());
        }
        // Those of a class are its own.
        if !is_function && is_table && of.ty.is_none() {
            let mut members = self.members(scope.follow(id), &item.path, In::Table);
            // All it had is in a type.
            let is_left = |field: &SlotId| !scope.moved.contains(field);
            if !of.is_declared
                && said.is_none()
                && !of.fields.is_empty()
                && !of.fields.iter().any(is_left)
            {
                return None;
            }
            if let Some(said) = said.filter(|_| scope.is_ldoc()) {
                let kind = ItemKind::Variable;
                members = self.with_fields(&item.path, &said.fields, members, &kind);
                // Those the code says nothing of are not among its own.
                for (_, member) in members.iter_mut().filter(|(_, m)| m.value.is_none()) {
                    let own = of.fields.iter().map(|field| &scope.slots[*field]);
                    let own = own.into_iter().find(|slot| slot.name == member.name());
                    if let Some(Value::Literal(value)) = own.map(|slot| &slot.value) {
                        member.value = Some(value.clone());
                    }
                }
            }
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
        item.groups = scope.groups(said, origin.at);
        if let Some(said) = said {
            self.describe(&mut item, said);
        }
        if is_function && !is_value {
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
        item.groups = self.scope.groups(slot.said.as_ref(), slot.at);
        if let Some(said) = &slot.said {
            self.describe(&mut item, said);
        }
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
            if let Some(typed) = &said.signature {
                fill(&mut signature, typed);
            }
        }
        let or_returns = said.or_returns.iter().map(|returns| Signature {
            returns: joined(returns),
            ..signature.clone()
        });
        let overloads: Vec<Signature> = or_returns.chain(said.overloads.clone()).collect();
        item.signature = Some(signature);
        for overload in overloads {
            let mut other = Item::new(item.kind.clone(), item.path.clone());
            other.signature = Some(overload);
            drop_self(&mut other);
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
            let section = ("Lua version".to_owned(), format!("``{version}``"));
            item.sections.push(section);
        }
        item.extra.extend(said.extra.clone());
    }
}

/// The path of the module that `require` finds by `name`.
fn module_path(name: &str) -> Vec<String> {
    name.split(['.', '/']).map(str::to_owned).collect()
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

/// Makes `item`, a name for something else, one of which only that is known.
pub(crate) fn only_a_name(item: &mut Item, kind: ItemKind) {
    item.kind = kind;
    item.signature = None;
    item.reexport_of = None;
}

/// Whether something is said of `item`.
fn is_documented(item: &Item) -> bool {
    item.docs.is_some() || item.overloads.iter().any(|o| o.docs.is_some())
}

/// Gives `item` the text of `other`, and the file it is in.
pub(crate) fn take_docs(item: &mut Item, other: &mut Item) {
    item.docs = other.docs.take();
    item.docs_map = std::mem::take(&mut other.docs_map);
    item.docs_nodes = std::mem::take(&mut other.docs_nodes);
    let file = |item: &Item| item.location.as_ref().map(|l| l.file.clone());
    if file(item) != file(other) {
        item.location = other.location.take();
    }
}

/// Adds the declaration `other` of the field `known`: of a function it is
/// one more way to call it.
fn declare_again(known: &mut Item, mut other: Item) {
    let is_called = known.signature.is_some() || !known.overloads.is_empty();
    if !is_called || other.signature.is_none() {
        merge(known, other);
        return;
    }
    let (ty, extra) = (known.ty.take(), known.extra.clone());
    let is_first = known.overloads.is_empty();
    other.kind = known.kind.clone();
    known.add_overload(other);
    if let Some(first) = known.overloads.first_mut().filter(|_| is_first) {
        first.ty = ty;
        first.extra = extra;
    }
}

/// Leaves out the `self` that a type written for the method `item` has: the
/// colon of its name says it.
fn drop_self(item: &mut Item) {
    if let Some(signature) = item.signature.as_mut()
        && item.kind == ItemKind::Method
        && signature.params.first().is_some_and(|p| p.name == "self")
    {
        signature.params.remove(0);
    }
}

/// `overloads` of a field, as those of the function `of` it is.
fn of_function(overloads: Vec<Item>, of: &Item) -> Vec<Item> {
    let own = overloads.into_iter().map(|mut one| {
        one.kind = of.kind.clone();
        one.ty = None;
        one.extra.clear();
        drop_self(&mut one);
        one
    });
    own.collect()
}

/// Adds what `other` says of the same thing to `known`. The text of the one
/// that has some is shown, or else that of `known`.
pub(crate) fn merge(known: &mut Item, mut other: Item) {
    let holds_others = |item: &Item| item.kind.is_type() || item.kind.is_module();
    // What is declared here is no name of something else.
    if known.reexport_of.is_some() != other.reexport_of.is_some()
        && !holds_others(known)
        && !holds_others(&other)
    {
        for item in [&mut *known, &mut other] {
            if item.reexport_of.is_some() {
                only_a_name(item, ItemKind::Field);
            }
        }
        if !known.kind.is_callable() && !other.kind.is_callable() {
            // As the one that was declared.
            let is_variable = [&*known, &other]
                .iter()
                .any(|i| i.kind == ItemKind::Variable);
            if is_variable {
                known.kind = ItemKind::Variable;
            }
        }
    }
    // A function is more than the field that declares it.
    let is_better = if known.kind.is_callable() == other.kind.is_callable() {
        !is_documented(known) && is_documented(&other)
    } else {
        other.kind.is_callable()
    };
    if is_better && !holds_others(known) {
        std::mem::swap(known, &mut other);
    }
    if !is_documented(known) && is_documented(&other) {
        take_docs(known, &mut other);
    }
    known.merged_docs.extend(other.docs);
    known.merged_docs.extend(other.merged_docs);
    if known.visibility == Visibility::Public {
        known.visibility = other.visibility;
    }
    if known.kind.is_callable() {
        if let Some(theirs) = &other.signature
            && known.overloads.is_empty()
        {
            fill(known.signature.get_or_insert_default(), theirs);
        }
        if !other.kind.is_callable() && !other.overloads.is_empty() {
            let says_more =
                |s: &Signature| s.returns.is_some() || s.params.iter().any(|p| p.ty.is_some());
            let is_told = known.signature.as_ref().is_some_and(says_more);
            let overloads = of_function(std::mem::take(&mut other.overloads), known);
            if is_told || !known.overloads.is_empty() {
                for one in overloads {
                    known.add_overload(one);
                }
            } else {
                known.signature = None;
                known.overloads = overloads;
            }
        }
    } else {
        known.signature = known.signature.take().or(other.signature);
        known.ty = known.ty.take().or(other.ty);
        known.value = known.value.take().or(other.value);
        if known.ty.is_none() && known.overloads.is_empty() {
            known.overloads = std::mem::take(&mut other.overloads);
        }
    }
    for base in other.bases {
        if !known.bases.contains(&base) {
            known.bases.push(base);
        }
    }
    for (title, text) in other.sections {
        match known.sections.iter_mut().find(|(t, _)| *t == title) {
            Some((_, all)) if *all == text => {}
            Some((_, all)) => {
                all.push('\n');
                all.push_str(&text);
            }
            None => known.sections.push((title, text)),
        }
    }
    for (key, value) in other.extra {
        known.extra.entry(key).or_insert(value);
    }
    for member in other.members {
        match known.members.iter_mut().find(|m| m.path == member.path) {
            Some(first) => merge(first, member),
            None => known.members.push(member),
        }
    }
}

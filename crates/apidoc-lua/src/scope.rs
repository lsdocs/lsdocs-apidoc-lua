//! The names a file gives to what, read from its statements without
//! running them.

use std::collections::{HashMap, HashSet};

use emmylua_parser::{
    BinaryOperator, LuaAstNode, LuaBlock, LuaCallExpr, LuaClosureExpr, LuaComment, LuaExpr,
    LuaIndexExpr, LuaIndexKey, LuaKind, LuaLiteralExpr, LuaLiteralToken, LuaStat, LuaSyntaxNode,
    LuaTableExpr, LuaTokenKind, LuaVarExpr, UnaryOperator,
};

use crate::annotations::ldoc::{self, Note};
use crate::annotations::{Annotations, Declares, ModuleTag, Name, Place, Section, read};
use crate::files::Written;

/// How many names may stand for one another in a row.
const DEPTH: usize = 32;

/// A name, by its place in [`Scope::slots`].
pub(crate) type SlotId = usize;

/// What a name is given.
#[derive(Debug, Clone, Default)]
pub(crate) enum Value {
    /// Nothing yet.
    #[default]
    None,
    /// A function with these parameters.
    Function(Vec<String>),
    /// A table; what is in it is in the name's fields.
    Table,
    /// What another name is given.
    Same(SlotId),
    /// A number, a string or a boolean, as written.
    Literal(String),
    /// The module of this name.
    Module(String),
    /// What a module `require` finds has under these names, one in another.
    Member(String, Vec<String>),
    /// Something only running the code tells.
    Unknown,
}

/// A name, and all known of it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Slot {
    pub name: String,
    /// It as the source writes it, with what it is in.
    pub written: String,
    /// Where it is given its value.
    pub at: usize,
    /// Whether it is given one, or only used.
    pub is_declared: bool,
    pub value: Value,
    /// Whether it is written after a colon, so called with its table.
    pub is_method: bool,
    /// What its comment says.
    pub said: Option<Annotations>,
    /// The type its comment declares, by its place in [`Scope::types`].
    pub ty: Option<usize>,
    /// The names in it.
    pub fields: Vec<SlotId>,
    /// Whether it is a local variable of the file.
    is_local: bool,
    /// What plain comments beside its parameters say, or the one beside it.
    notes: Vec<Note>,
}

/// A type an annotation declares.
#[derive(Debug, Clone)]
pub(crate) struct Type {
    pub said: Annotations,
    /// The variable it is of, if any.
    pub slot: Option<SlotId>,
    /// What is said to be in it, but is not in its table.
    pub more: Vec<SlotId>,
}

/// A comment of the file.
#[derive(Debug, Default)]
struct Noted {
    start: usize,
    end: usize,
    said: Option<Annotations>,
    types: Vec<usize>,
    /// Whether it is over or beside some code.
    is_used: bool,
    /// The name it is over, if it says itself of what it is, and that is not
    /// known to be the same.
    over: Option<SlotId>,
}

impl Noted {
    fn has_text(&self) -> bool {
        self.said.is_some() || !self.types.is_empty()
    }

    fn place(&self) -> Option<Place> {
        self.said.as_ref().map(|said| said.place)
    }

    fn is_of_module(&self) -> bool {
        self.place() == Some(Place::Module)
    }

    /// The name it says it is of, without those before.
    fn name(&self) -> Option<&str> {
        let name = self.said.as_ref()?.name.as_ref()?;
        name.parts.last().map(String::as_str)
    }
}

/// The names of a file.
#[derive(Debug, Default)]
pub(crate) struct Scope<'s> {
    text: &'s str,
    pub slots: Vec<Slot>,
    pub types: Vec<Type>,
    pub globals: Vec<SlotId>,
    /// What the file returns.
    pub returned: Option<SlotId>,
    /// The module `---@meta` names, `Some(None)` if it names none.
    pub meta: Option<Option<String>>,
    /// What the first doc comment says, if it is over no code.
    pub introduction: Option<Annotations>,
    locals: HashMap<String, SlotId>,
    comments: Vec<Noted>,
    written: Written,
    /// What LDoc's tags say of the file.
    pub module: Option<ModuleTag>,
    /// Where each section starts, and what it is.
    sections: Vec<(usize, Section)>,
    /// The names that are in a type and not where the code has them.
    pub moved: HashSet<SlotId>,
}

/// What starts at or before `at`, the last of `sections`, and its place.
fn section_at(sections: &[(usize, Section)], at: usize) -> Option<&(usize, Section)> {
    let i = sections.partition_point(|(start, _)| *start <= at);
    i.checked_sub(1).map(|i| &sections[i])
}

impl<'s> Scope<'s> {
    /// Reads the statements of `block` and the `comments` of its file, whose
    /// text is `text`, its comments `written` so; `is_broken` if some of it is
    /// not Lua. The file is the module `path`.
    pub fn read(
        block: Option<&LuaBlock>,
        comments: &[LuaComment],
        text: &'s str,
        written: Written,
        is_broken: bool,
        path: &[String],
    ) -> Self {
        let mut scope = Self {
            text,
            written,
            ..Self::default()
        };
        for comment in comments {
            scope.note(comment, written);
        }
        if let Some(block) = block {
            scope.block(block);
            scope.returns(block);
            if is_broken && scope.returned.is_none() {
                scope.recover(block);
            }
        }
        if written == Written::Ldoc {
            scope.place_named(path, is_broken);
        }
        let code = block.and_then(|b| b.get_stats().next());
        let code = code.map_or(usize::MAX, |stat| start_of(&stat));
        let mut of_module = scope.comments.iter().filter(|c| c.is_of_module());
        let of_module = of_module.next();
        let first = || {
            let mut comments = scope.comments.iter();
            comments
                .find(|c| c.has_text())
                .filter(|c| !c.is_used && c.start < code && c.name().is_none())
        };
        let introduction = of_module.or_else(first);
        scope.introduction = introduction.and_then(|c| c.said.clone());
        scope
    }

    /// The name of the type of what the file returns.
    pub fn returned_type(&self) -> Option<&str> {
        let returned = self.returned?;
        let slots = [returned, self.follow(returned)];
        let ty = slots.iter().find_map(|id| self.slots[*id].ty)?;
        self.types[ty].said.declares.name()
    }

    fn note(&mut self, comment: &LuaComment, written: Written) {
        let range = comment.get_range();
        let start = usize::from(range.start());
        let whole = self.text.get(start..range.end().into()).unwrap_or_default();
        let mut noted = Noted {
            start,
            end: start + whole.trim_end().len(),
            ..Noted::default()
        };
        let found = match written {
            Written::LuaCats => read(comment, self.text),
            Written::Ldoc => ldoc::read(comment, self.text),
        };
        self.meta = self.meta.take().or(found.meta);
        if let Some(section) = found.section {
            self.sections.push((start, section));
        }
        let is_class = found.module.as_ref().is_some_and(|tag| tag.is_class);
        self.module = self.module.take().or(found.module);
        let is_first = !self.comments.iter().any(Noted::has_text);
        for mut said in found.said {
            if is_class {
                // Its name is known later.
                said.declares = Declares::Class(String::new());
                said.place = Place::Beside;
            }
            if is_first && said.place == Place::Next {
                // It may be of the module.
                said.place = Place::Beside;
            }
            if said.declares == Declares::Following {
                noted.said = Some(said);
            } else {
                noted.types.push(self.types.len());
                self.types.push(Type {
                    said,
                    slot: None,
                    more: Vec::new(),
                });
            }
        }
        self.comments.push(noted);
    }

    /// The comment right over the code from `start` to `end`, which gives
    /// `id` a value, or else the doc comment after it on its last line.
    fn comment_of(&mut self, id: SlotId, start: usize, end: usize) -> Option<&Noted> {
        let name = self.slots[id].name.clone();
        // One that says of what it is may be of other code.
        let is_named = |c: &Noted| c.name().is_none_or(|n| n == name);
        let may_be = |c: &Noted| c.has_text() && !c.is_of_module();
        let above = self.comments.partition_point(|c| c.end <= start);
        let is_above = |c: &Noted| {
            let line = self.text[..c.start].rfind('\n').map_or(0, |i| i + 1);
            let gap = &self.text[c.end..start];
            let is_near = gap.matches('\n').count() <= 1 || c.place() == Some(Place::Next);
            is_blank(&self.text[line..c.start]) && is_blank(gap) && is_near
        };
        let is_beside = |c: &Noted| {
            let gap = &self.text[end..c.start];
            !gap.contains('\n') && is_blank(&gap.replace([',', ';'], " "))
        };
        let above = above.checked_sub(1).filter(|i| {
            let comment = &self.comments[*i];
            may_be(comment) && is_above(comment)
        });
        if let Some(i) = above.filter(|i| self.comments[*i].name().is_some()) {
            self.comments[i].over = Some(id);
        }
        let above = above.filter(|i| is_named(&self.comments[*i]));
        let beside = || {
            let i = self.comments.partition_point(|c| c.start < end);
            let found = self.comments.get(i)?;
            (may_be(found) && is_named(found) && is_beside(found)).then_some(i)
        };
        let found = above.or_else(beside)?;
        // A name of the file alone is not yet the one it says.
        let is_elsewhere = self.slots[id].is_local && self.comments[found].name().is_some();
        self.comments[found].is_used = !is_elsewhere;
        self.comments.get(found)
    }

    fn block(&mut self, block: &LuaBlock) {
        for stat in block.get_stats() {
            self.statement(&stat);
        }
    }

    /// Reads a block with locals of its own.
    fn inner_block(&mut self, block: Option<LuaBlock>) {
        if let Some(block) = block {
            let locals = self.locals.clone();
            self.block(&block);
            self.locals = locals;
        }
    }

    fn statement(&mut self, stat: &LuaStat) {
        let (start, end) = (start_of(stat), end_of(stat));
        match stat {
            LuaStat::LocalStat(local) => {
                let names = local.get_local_name_list();
                let names: Vec<_> = names.filter_map(|n| n.get_name_token()).collect();
                let values: Vec<Slot> = local.get_value_exprs().map(|e| self.value(&e)).collect();
                let mut values = values.into_iter();
                for (i, name) in names.iter().enumerate() {
                    let id = self.slot(name.get_name_text(), name.get_name_text());
                    self.slots[id].is_local = true;
                    self.locals.insert(name.get_name_text().to_owned(), id);
                    let given = values.next().unwrap_or_default();
                    self.give(id, given, start, (i == 0).then_some(end));
                }
            }
            LuaStat::AssignStat(assign) => {
                let (names, values) = assign.get_var_and_expr_list();
                let values: Vec<Slot> = values.iter().map(|e| self.value(e)).collect();
                let mut values = values.into_iter();
                for (i, name) in names.iter().enumerate() {
                    let given = values.next().unwrap_or(Slot {
                        value: Value::Unknown,
                        ..Slot::default()
                    });
                    if let Some(id) = self.named(name) {
                        self.give(id, given, start, (i == 0).then_some(end));
                    }
                }
            }
            LuaStat::FuncStat(function) => {
                let id = function.get_func_name().and_then(|name| self.named(&name));
                if let (Some(id), Some(closure)) = (id, function.get_closure()) {
                    let given = self.closure(&closure);
                    self.give(id, given, start, Some(end));
                }
            }
            LuaStat::LocalFuncStat(function) => {
                let name = function.get_local_name().and_then(|n| n.get_name_token());
                if let (Some(name), Some(closure)) = (name, function.get_closure()) {
                    let id = self.slot(name.get_name_text(), name.get_name_text());
                    self.slots[id].is_local = true;
                    self.locals.insert(name.get_name_text().to_owned(), id);
                    let given = self.closure(&closure);
                    self.give(id, given, start, Some(end));
                }
            }
            LuaStat::IfStat(choice) => {
                self.inner_block(choice.get_block());
                for clause in choice.get_all_clause() {
                    self.inner_block(clause.get_block());
                }
            }
            LuaStat::DoStat(block) => self.inner_block(block.get_block()),
            LuaStat::CallExprStat(call) => {
                // `module("shapes")`
                let named = call.get_call_expr().filter(|call| {
                    let name = call.get_prefix_expr();
                    matches!(name, Some(LuaExpr::NameExpr(n)) if n.get_name_text().as_deref() == Some("module"))
                });
                let name = named.and_then(|call| required_by(&call));
                if let Some(name) = name.filter(|_| self.written == Written::Ldoc) {
                    self.module.get_or_insert_default().name.get_or_insert(name);
                }
            }
            _ => {}
        }
    }

    /// Reads what `block` returns.
    fn returns(&mut self, block: &LuaBlock) {
        let last = block.get_stats().filter_map(|stat| match stat {
            LuaStat::ReturnStat(stat) => Some(stat),
            _ => None,
        });
        let Some(stat) = last.last() else { return };
        let Some(value) = stat.get_expr_list().next() else {
            return;
        };
        let given = self.value(&value);
        let id = self.slot("", "");
        let (start, end) = (start_of(&stat), end_of(&stat));
        self.give(id, given, start, Some(end));
        self.returned = Some(id);
    }

    /// Finds what the file of `block` returns when a mistake hides it: a
    /// `return` at its end is then in the function or the table that is not
    /// closed, or in no code at all. If the file does not end in one, it is
    /// the first table with documented names in it, or else with names.
    fn recover(&mut self, block: &LuaBlock) {
        let returns = block
            .descendants::<LuaStat>()
            .filter_map(|stat| match stat {
                LuaStat::ReturnStat(stat) => Some(stat),
                _ => None,
            });
        let last = returns.last().filter(|stat| {
            let rest = self.text.get(end_of(stat)..).unwrap_or_default();
            is_blank(rest)
        });
        if let Some(last) = last {
            let blocks = last.syntax().ancestors().filter_map(LuaBlock::cast);
            let mut blocks: Vec<LuaBlock> = blocks.collect();
            // That of the file is read.
            blocks.pop();
            for inner in blocks.iter().rev() {
                self.block(inner);
            }
            if let Some(inner) = blocks.first() {
                self.returns(inner);
            }
            let is_table = |id| matches!(self.slots[self.follow(id)].value, Value::Table);
            self.returned = self.returned.filter(|id| is_table(*id));
            return;
        }
        let holds_names = |id: &SlotId| {
            let slot = &self.slots[*id];
            slot.ty.is_none() && !slot.fields.is_empty()
        };
        if let Some(written) = last_return(self.text) {
            let found = self.local_or_global(written);
            self.returned = found.filter(|id| {
                let of = self.follow(*id);
                matches!(self.slots[of].value, Value::Table) || !self.slots[of].fields.is_empty()
            });
            return;
        }
        let mut locals: Vec<SlotId> = self.locals.values().copied().collect();
        locals.sort_unstable();
        locals.retain(holds_names);
        let is_documented = |id: &&SlotId| {
            let mut fields = self.slots[**id].fields.iter();
            fields.any(|field| self.slots[*field].said.is_some())
        };
        self.returned = locals
            .iter()
            .find(is_documented)
            .or(locals.first())
            .copied();
    }

    fn slot(&mut self, name: &str, written: &str) -> SlotId {
        self.slots.push(Slot {
            name: name.to_owned(),
            written: written.to_owned(),
            ..Slot::default()
        });
        self.slots.len() - 1
    }

    /// What `id` stands for, if for another name.
    pub fn follow(&self, id: SlotId) -> SlotId {
        let mut id = id;
        for _ in 0..DEPTH {
            match self.slots[id].value {
                Value::Same(other) => id = other,
                _ => break,
            }
        }
        id
    }

    /// Where `id` is documented: itself, or what it stands for.
    pub fn origin(&self, id: SlotId) -> &Slot {
        let slot = &self.slots[id];
        if slot.said.is_some() {
            slot
        } else {
            &self.slots[self.follow(id)]
        }
    }

    /// Whether the comments are LDoc's.
    pub fn is_ldoc(&self) -> bool {
        self.written == Written::Ldoc
    }

    /// The name `name` stands for, new if there is none yet.
    fn named(&mut self, name: &LuaVarExpr) -> Option<SlotId> {
        let at = start_of(name);
        match name {
            LuaVarExpr::NameExpr(name) => {
                let name = name.get_name_text()?;
                if let Some(id) = self.local_or_global(&name) {
                    return Some(id);
                }
                let id = self.slot(&name, &name);
                self.slots[id].at = at;
                self.globals.push(id);
                Some(id)
            }
            LuaVarExpr::IndexExpr(index) => {
                let table = match index.get_prefix_expr()? {
                    LuaExpr::NameExpr(name) => self.named(&LuaVarExpr::NameExpr(name))?,
                    LuaExpr::IndexExpr(index) => self.named(&LuaVarExpr::IndexExpr(index))?,
                    _ => return None,
                };
                let key = index_key(index)?;
                let is_method = index.get_index_token().is_some_and(|t| t.is_colon());
                let id = self.field(table, &key, &index.get_text());
                if !self.slots[id].is_declared && self.slots[id].at == 0 {
                    self.slots[id].at = at;
                }
                self.slots[id].is_method |= is_method && !self.slots[id].is_declared;
                Some(id)
            }
        }
    }

    fn local_or_global(&self, name: &str) -> Option<SlotId> {
        let global = || self.globals.iter().find(|id| self.slots[**id].name == name);
        self.locals.get(name).or_else(global).copied()
    }

    /// The name `key` in the table `table`, new if there is none yet.
    fn field(&mut self, table: SlotId, key: &str, written: &str) -> SlotId {
        let table = self.follow(table);
        if let Some(id) = self.field_named(table, key) {
            return id;
        }
        let id = self.slot(key, written);
        self.slots[table].fields.push(id);
        id
    }

    fn field_named(&self, table: SlotId, key: &str) -> Option<SlotId> {
        let mut fields = self.slots[table].fields.iter();
        fields.find(|id| self.slots[**id].name == key).copied()
    }

    /// Gives `id` what `given` is, at `start`. The comment is that of the
    /// code from there to `end`. Of several values, the first with a comment
    /// is documented.
    fn give(&mut self, id: SlotId, given: Slot, start: usize, end: Option<usize>) {
        // An alias is of no code, and a class of nothing but a table.
        let is_returned = self.slots[id].name.is_empty();
        let may_have_type = match given.value {
            Value::Function(_) | Value::Literal(_) => false,
            Value::Table => true,
            _ => !is_returned,
        };
        let comment = end.and_then(|end| self.comment_of(id, start, end));
        let (said, types) =
            comment.map_or((None, Vec::new()), |c| (c.said.clone(), c.types.clone()));
        let is_alias = |ty: usize| matches!(self.types[ty].said.declares, Declares::Alias(_));
        let ty = types
            .into_iter()
            .rev()
            .find(|ty| may_have_type && !is_alias(*ty));
        if let Some(ty) = ty {
            let declared = &mut self.types[ty];
            declared.slot = declared.slot.or(Some(id));
        }
        let is_itself = matches!(given.value, Value::Same(other) if self.follow(other) == id);
        // What a comment over it says that has another name for it.
        let above = self.comments.partition_point(|c| c.end <= start);
        let above = above.checked_sub(1).map(|i| &self.comments[i]);
        let above = above.filter(|c| c.over == Some(id));
        let is_noted = above
            .and_then(|c| c.said.as_ref())
            .is_some_and(|said| !said.is_function && said.fields.is_empty());
        let slot = &mut self.slots[id];
        let is_documented = slot.said.is_some() || slot.ty.is_some();
        let is_first = !slot.is_declared || matches!(slot.value, Value::None);
        if is_first || !is_documented && (said.is_some() || ty.is_some()) {
            slot.at = start;
            if !is_itself {
                slot.value = given.value;
            }
            slot.is_method = slot.is_method && !slot.is_declared;
            slot.said = said.or(slot.said.take());
            slot.ty = ty.or(slot.ty);
        }
        slot.is_declared = true;
        // Only what is documented shows them.
        if let Some(said) = slot.said.as_mut().filter(|said| said.params.is_empty()) {
            ldoc::add_notes(said, given.notes);
        }
        let said = slot.said.as_ref();
        let may_note = said.map_or(is_noted, |said| said.fields.is_empty());
        for field in given.fields {
            let note = self.slots[field].notes.pop();
            if let Some(note) = note.filter(|_| may_note && self.slots[field].said.is_none()) {
                self.slots[field].said = Some(note.of_field());
            }
            let table = self.follow(id);
            match self.field_named(table, &self.slots[field].name) {
                None => self.slots[table].fields.push(field),
                Some(known) if !self.slots[known].is_declared => {
                    let new = std::mem::take(&mut self.slots[field]);
                    let fields = std::mem::take(&mut self.slots[known].fields);
                    self.slots[known] = new;
                    self.slots[known].fields.extend(fields);
                }
                Some(_) => {}
            }
        }
    }

    /// What `expr` is, as a name without one.
    fn value(&mut self, expr: &LuaExpr) -> Slot {
        let of = |value: Value| Slot {
            value,
            ..Slot::default()
        };
        match expr {
            LuaExpr::ClosureExpr(closure) => self.closure(closure),
            LuaExpr::TableExpr(table) => Slot {
                fields: self.table(table),
                ..of(Value::Table)
            },
            LuaExpr::NameExpr(name) => {
                let found = name.get_name_text().and_then(|n| self.local_or_global(&n));
                of(found.map_or(Value::Unknown, Value::Same))
            }
            LuaExpr::IndexExpr(_) => {
                let found = self.known(expr, 0);
                // One only named so far may be the module's own.
                let known = found.filter(|id| self.slots[self.follow(*id)].is_declared);
                match (known, self.required(expr, 0)) {
                    (None, Some((module, names))) => of(Value::Member(module, names)),
                    _ => of(found.map_or(Value::Unknown, Value::Same)),
                }
            }
            LuaExpr::ParenExpr(inner) => match inner.get_expr() {
                Some(inner) => self.value(&inner),
                None => of(Value::Unknown),
            },
            // It returns the table it is given.
            LuaExpr::CallExpr(call) if call.is_setmetatable() => match first_argument(call) {
                Some(table) => self.value(&table),
                None => of(Value::Unknown),
            },
            LuaExpr::CallExpr(call) if call.is_require() => {
                of(required_by(call).map_or(Value::Unknown, Value::Module))
            }
            // `M or {}`
            LuaExpr::BinaryExpr(binary) => match binary.get_exprs() {
                Some((_, right @ (LuaExpr::TableExpr(_) | LuaExpr::ClosureExpr(_))))
                    if binary.get_op_token().map(|t| t.get_op()) == Some(BinaryOperator::OpOr) =>
                {
                    self.value(&right)
                }
                _ => of(Value::Unknown),
            },
            LuaExpr::LiteralExpr(literal) => match literal.get_literal() {
                Some(LuaLiteralToken::Nil(_)) => of(Value::None),
                Some(
                    LuaLiteralToken::String(_)
                    | LuaLiteralToken::Number(_)
                    | LuaLiteralToken::Bool(_),
                ) => of(literal_text(literal.get_text())),
                _ => of(Value::Unknown),
            },
            LuaExpr::UnaryExpr(unary) => {
                let is_minus =
                    unary.get_op_token().map(|t| t.get_op()) == Some(UnaryOperator::OpUnm);
                match unary.get_expr() {
                    Some(LuaExpr::LiteralExpr(_)) if is_minus => of(literal_text(unary.get_text())),
                    _ => of(Value::Unknown),
                }
            }
            _ => of(Value::Unknown),
        }
    }

    /// The name `expr` is, if there is one.
    fn known(&self, expr: &LuaExpr, depth: usize) -> Option<SlotId> {
        match expr {
            LuaExpr::NameExpr(name) => self.local_or_global(&name.get_name_text()?),
            LuaExpr::IndexExpr(index) if depth < DEPTH => {
                let table = self.known(&index.get_prefix_expr()?, depth + 1)?;
                self.field_named(self.follow(table), &index_key(index)?)
            }
            _ => None,
        }
    }

    /// The module `expr` is of, and the names it is under there: none for
    /// the module itself.
    fn required(&self, expr: &LuaExpr, depth: usize) -> Option<(String, Vec<String>)> {
        if depth >= DEPTH {
            return None;
        }
        match expr {
            LuaExpr::ParenExpr(inner) => self.required(&inner.get_expr()?, depth + 1),
            LuaExpr::CallExpr(call) if call.is_require() => Some((required_by(call)?, Vec::new())),
            LuaExpr::NameExpr(name) => {
                let id = self.local_or_global(&name.get_name_text()?)?;
                match &self.slots[self.follow(id)].value {
                    Value::Module(module) => Some((module.clone(), Vec::new())),
                    Value::Member(module, names) => Some((module.clone(), names.clone())),
                    _ => None,
                }
            }
            LuaExpr::IndexExpr(index) => {
                let (module, mut names) = self.required(&index.get_prefix_expr()?, depth + 1)?;
                names.push(index_key(index)?);
                Some((module, names))
            }
            _ => None,
        }
    }

    /// What the plain comment after the code that ends at `end` says, if the
    /// comments are LDoc's.
    fn note_after(&self, end: usize) -> Option<Note> {
        let is_read = self.written == Written::Ldoc;
        is_read.then(|| Note::after(self.text, end)).flatten()
    }

    /// The function `closure`, with what is noted of its parameters.
    fn closure(&self, closure: &LuaClosureExpr) -> Slot {
        let params = closure.get_params_list();
        let params = params.iter().flat_map(|p| p.get_params());
        let mut names = Vec::new();
        let mut notes = Vec::new();
        for param in params {
            let name = if param.is_dots() {
                "...".to_owned()
            } else if let Some(name) = param.get_name_token() {
                name.get_name_text().to_owned()
            } else {
                continue;
            };
            if let Some(note) = self.note_after(end_of(&param)) {
                notes.push(Note {
                    name: name.clone(),
                    ..note
                });
            }
            names.push(name);
        }
        Slot {
            value: Value::Function(names),
            notes,
            ..Slot::default()
        }
    }

    /// The names in the table `table`.
    fn table(&mut self, table: &LuaTableExpr) -> Vec<SlotId> {
        let mut out = Vec::new();
        for field in table.get_fields() {
            let name = match commented_key(field.syntax()) {
                Some(name) => name,
                None if field.is_assign_field() => field.get_field_key().as_ref().and_then(key),
                None => None,
            };
            let Some(name) = name else {
                continue;
            };
            let Some(value) = field.get_value_expr() else {
                continue;
            };
            let given = self.value(&value);
            let id = self.slot(&name, &name);
            self.give(id, given, start_of(&field), Some(end_of(&field)));
            self.slots[id].notes = self.note_after(end_of(&field)).into_iter().collect();
            out.push(id);
        }
        out
    }
}

/// What is after the `return` that the last line of `text` with code is, if
/// it is one.
fn last_return(text: &str) -> Option<&str> {
    let code = |line: &'_ str| line.split("--").next().map_or(0, str::len);
    let lines = text.lines().map(|line| line[..code(line)].trim());
    let last = lines.rev().find(|line| !line.is_empty())?;
    let value = last.strip_prefix("return")?;
    let is_other_name = value.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    (!is_other_name).then(|| value.trim_end_matches(';').trim())
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

fn literal_text(text: String) -> Value {
    if text.contains('\n') {
        Value::Unknown
    } else {
        Value::Literal(text)
    }
}

/// Where the code of `node` starts, after a comment in it.
fn start_of(node: &impl LuaAstNode) -> usize {
    let tokens = node.syntax().children_with_tokens();
    let code = tokens.into_iter().find(|child| {
        let is_comment = child
            .as_node()
            .is_some_and(|n| LuaComment::can_cast(n.kind().into()));
        let is_space = child.as_token().is_some_and(|t| t.text().trim().is_empty());
        !is_comment && !is_space
    });
    let start = code.map_or_else(|| node.get_range().start(), |c| c.text_range().start());
    start.into()
}

fn end_of(node: &impl LuaAstNode) -> usize {
    node.get_range().end().into()
}

/// The name of the module `call`, of `require`, is for.
fn required_by(call: &LuaCallExpr) -> Option<String> {
    let Some(LuaExpr::LiteralExpr(name)) = first_argument(call) else {
        return None;
    };
    match name.get_literal() {
        Some(LuaLiteralToken::String(name)) => Some(name.get_value()),
        _ => None,
    }
}

fn first_argument(call: &LuaCallExpr) -> Option<LuaExpr> {
    call.get_args_list()?.get_args().next()
}

/// The name after the last dot or in the last brackets of `index`.
fn index_key(index: &LuaIndexExpr) -> Option<String> {
    match commented_key(index.syntax()) {
        Some(name) => name,
        None => key(&index.get_index_key()?),
    }
}

/// The name in the brackets of `node` if a comment is before it there:
/// the parser fails on that.
fn commented_key(node: &LuaSyntaxNode) -> Option<Option<String>> {
    let children = node.children_with_tokens();
    let mut within = children
        .skip_while(|child| child.kind() != LuaKind::Token(LuaTokenKind::TkLeftBracket))
        .filter_map(|child| child.into_node());
    let is_comment = |node: &LuaSyntaxNode| LuaComment::can_cast(node.kind().into());
    within.next().filter(is_comment)?;
    let found = within.find(|node| !is_comment(node));
    let literal = found.and_then(LuaLiteralExpr::cast);
    Some(match literal.and_then(|l| l.get_literal()) {
        Some(LuaLiteralToken::String(name)) => named_by(name.get_value()),
        _ => None,
    })
}

/// The name `key` is, if it is one.
fn key(key: &LuaIndexKey) -> Option<String> {
    match key {
        LuaIndexKey::Name(name) => named_by(name.get_name_text().to_owned()),
        LuaIndexKey::String(name) => named_by(name.get_value()),
        _ => None,
    }
}

/// `name` as a part of a path.
fn named_by(name: String) -> Option<String> {
    let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    Some(if is_name { name } else { format!("[{name:?}]") })
}

/// What LDoc's comments say of where names are.
impl Scope<'_> {
    /// Puts what the comments name where they say, in the module whose file
    /// is `path`.
    fn place_named(&mut self, path: &[String], is_broken: bool) {
        let tag = self.module.clone().unwrap_or_default();
        let module = tag.name.clone().unwrap_or_else(|| path.join("."));
        self.find_returned(&tag, is_broken);
        self.name_types(&module, tag.is_class);
        self.add_named(&module, &tag);
        self.fill_types();
    }

    /// Finds the table the module is in, if the file does not return it.
    fn find_returned(&mut self, tag: &ModuleTag, is_broken: bool) {
        let is_table = |slot: &Slot| matches!(slot.value, Value::Table) || !slot.fields.is_empty();
        let is_known = |id| {
            let slot = &self.slots[self.follow(id)];
            is_table(slot) || slot.ty.is_some()
        };
        if self.returned.is_some_and(is_known) {
            return;
        }
        let alias = tag.alias.as_deref().and_then(|a| self.local_or_global(a));
        if alias.is_some() {
            self.returned = alias;
            return;
        }
        if self.returned.is_some() || is_broken {
            return;
        }
        // Its globals, if something is said of them.
        let globals = self.globals.iter().copied();
        let fields = globals.filter(|id| self.is_documented(*id, 0)).collect();
        let id = self.slot("", "");
        self.slots[id].value = Value::Table;
        self.slots[id].fields = fields;
        self.returned = Some(id);
    }

    /// Whether something is said of `id`, or of what is in it.
    fn is_documented(&self, id: SlotId, depth: usize) -> bool {
        let slot = &self.slots[id];
        slot.said.is_some()
            || depth < DEPTH
                && slot
                    .fields
                    .iter()
                    .any(|f| self.is_documented(*f, depth + 1))
    }

    /// Gives the types the names they have outside the file, and their
    /// tables.
    fn name_types(&mut self, module: &str, is_class: bool) {
        let mut tables: HashMap<String, SlotId> = HashMap::new();
        let of_module = self.returned.map(|id| self.follow(id));
        let of_module = of_module.map(|id| self.slots[id].fields.clone());
        let locals = (0..self.slots.len()).filter(|id| self.slots[*id].is_local);
        let globals = self.globals.iter().copied();
        for id in locals.chain(globals).chain(of_module.into_iter().flatten()) {
            let slot = &self.slots[id];
            let is_table = matches!(slot.value, Value::Table) || !slot.fields.is_empty();
            if is_table && slot.ty.is_none() {
                tables.entry(slot.name.clone()).or_insert(id);
            }
        }
        for ty in 0..self.types.len() {
            let Declares::Class(name) = self.types[ty].said.declares.clone() else {
                continue;
            };
            if name.is_empty() && is_class {
                self.types[ty].said.declares = Declares::Class(module.to_owned());
                let table = self.returned.map(|id| self.follow(id));
                self.types[ty].slot = table;
                if let Some(table) = table {
                    self.slots[table].ty = Some(ty);
                }
                continue;
            }
            if self.types[ty].slot.is_none() {
                // The table of that name.
                let found = tables.get(&name).copied();
                if let Some(id) = found.filter(|id| self.slots[*id].ty.is_none()) {
                    self.slots[id].ty = Some(ty);
                    self.types[ty].slot = Some(id);
                }
            }
            let prefix = format!("{module}.");
            if !name.starts_with(&prefix) {
                let whole = format!("{prefix}{name}");
                self.types[ty].said.declares = Declares::Class(whole);
            }
        }
    }

    /// The type whose section `at` is in.
    fn type_at(&self, at: usize) -> Option<usize> {
        let (start, section) = section_at(&self.sections, at)?;
        let comment = self.comments.binary_search_by_key(start, |c| c.start);
        self.comments[comment.ok()?]
            .types
            .first()
            .copied()
            .filter(|_| *section == Section::Type)
    }

    /// Adds what the comments name and no code is.
    fn add_named(&mut self, module: &str, tag: &ModuleTag) {
        let Some(returned) = self.returned else {
            return;
        };
        let table = self.follow(returned);
        for i in 0..self.comments.len() {
            let comment = &self.comments[i];
            if comment.is_used {
                continue;
            }
            let over = comment.over;
            let Some(mut said) = comment.said.clone() else {
                continue;
            };
            let Some(Name { parts, has_colon }) = said.name.clone() else {
                continue;
            };
            let at = comment.start;
            let written = parts.join(".");
            let of_module = [Some(module), tag.alias.as_deref(), Some("M"), Some("_M")];
            let own = self.slots[table].name.clone();
            let of_module = of_module.into_iter().flatten().chain([own.as_str()]);
            let inner = of_module
                .filter(|name| !name.is_empty())
                .find_map(|name| written.strip_prefix(name)?.strip_prefix('.'));
            let inner = inner.unwrap_or(&written);
            let mut names: Vec<&str> = inner.split('.').collect();
            let Some(name) = names.pop() else {
                continue;
            };
            let ty = if names.is_empty() {
                self.type_at(at).filter(|_| said.within.is_none())
            } else {
                let holder = names.join(".");
                let whole = format!("{module}.{holder}");
                self.types.iter().position(|ty| {
                    let own = ty.said.declares.name();
                    own == Some(&whole) || own == Some(&holder)
                })
            };
            let is_in_type = ty.is_some() || tag.is_class;
            let is_method = has_colon || parts.len() == 1 && is_in_type && !said.is_static;
            // The code it is over, if that is what it says.
            let over = over.filter(|id| {
                let slot = &self.slots[*id];
                match slot.value {
                    Value::Function(_) => said.is_function && slot.name == name,
                    Value::Table => !said.is_function && slot.ty.is_none(),
                    _ => false,
                }
            });
            // With what is noted in the code.
            if let Some(whole) = over.and_then(|id| self.slots[id].said.clone()) {
                said = whole;
            }
            let id = match ty {
                Some(ty) => {
                    let of_type = self.types[ty].slot.map(|id| self.follow(id));
                    match of_type {
                        Some(table) => self.field(table, name, &written),
                        None => {
                            let id = self.slot(name, &written);
                            self.types[ty].more.push(id);
                            id
                        }
                    }
                }
                None => {
                    let mut table = table;
                    for holder in names {
                        table = self.field(table, holder, holder);
                    }
                    self.field(table, name, &written)
                }
            };
            let slot = &mut self.slots[id];
            if slot.said.is_some() {
                continue;
            }
            if matches!(slot.value, Value::None | Value::Unknown) {
                slot.value = if let Some(over) = over.filter(|over| *over != id) {
                    Value::Same(over)
                } else if said.is_function {
                    let names = said.params.iter();
                    let names = names.map(|p| p.name.trim_end_matches('?').to_owned());
                    Value::Function(names.collect())
                } else {
                    Value::Table
                };
                slot.is_method = is_method;
            }
            slot.at = at;
            slot.is_declared = true;
            slot.said = Some(said);
        }
    }

    /// Finds what is in the section of a type, and not in its table.
    fn fill_types(&mut self) {
        if !self
            .types
            .iter()
            .any(|ty| ty.said.declares.name().is_some())
        {
            return;
        }
        let mut holders: HashMap<SlotId, SlotId> = HashMap::new();
        for (id, slot) in self.slots.iter().enumerate() {
            holders.extend(slot.fields.iter().map(|field| (*field, id)));
        }
        let tables = self.types.iter().filter_map(|ty| ty.slot);
        let mut own: HashSet<SlotId> = tables.map(|id| self.follow(id)).collect();
        own.extend(self.types.iter().flat_map(|ty| &ty.more));
        let mut found: Vec<(SlotId, usize)> = Vec::new();
        for (id, slot) in self.slots.iter().enumerate() {
            let origin = self.origin(id);
            let is_free = |said: &Annotations| said.within.is_none();
            if origin.said.as_ref().is_some_and(is_free)
                && !slot.is_local
                && !slot.name.is_empty()
                && slot.ty.is_none()
                && self.slots[self.follow(id)].ty.is_none()
                && let Some(ty) = self.type_at(origin.at)
            {
                found.push((id, ty));
            }
        }
        let all: HashSet<SlotId> = found.iter().map(|(id, _)| *id).collect();
        for (id, ty) in found {
            let mut around = Some(id);
            let mut is_inside = own.contains(&id);
            for _ in 0..DEPTH {
                around = around.and_then(|id| holders.get(&id).copied());
                is_inside |= around.is_some_and(|id| own.contains(&id) || all.contains(&id));
            }
            if !is_inside {
                self.moved.insert(id);
                self.types[ty].more.push(id);
            }
        }
    }

    /// The groups of what is `said`, at `at`.
    pub fn groups(&self, said: Option<&Annotations>, at: usize) -> Vec<String> {
        let within = said.and_then(|said| said.within.as_ref());
        let named = |(_, section): &(usize, Section)| match (section, within) {
            (Section::Group { name, title, .. }, Some(within)) => {
                (within == name || within == title).then(|| name.clone())
            }
            (Section::Group { name, .. }, None) => Some(name.clone()),
            _ => None,
        };
        let found = match within {
            Some(within) => {
                let own = self.sections.iter().find_map(named);
                own.or_else(|| Some(within.clone()))
            }
            None => section_at(&self.sections, at).and_then(named),
        };
        found.into_iter().collect()
    }

    /// The sections that say something of their groups, and where they are.
    pub fn sections(&self) -> &[(usize, Section)] {
        &self.sections
    }
}

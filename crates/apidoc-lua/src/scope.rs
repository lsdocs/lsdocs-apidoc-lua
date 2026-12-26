//! The names a file gives to what, read from its statements without
//! running them.

use std::collections::HashMap;

use emmylua_parser::{
    BinaryOperator, LuaAstNode, LuaBlock, LuaCallExpr, LuaClosureExpr, LuaComment, LuaExpr,
    LuaIndexExpr, LuaIndexKey, LuaKind, LuaLiteralExpr, LuaLiteralToken, LuaStat, LuaSyntaxNode,
    LuaTableExpr, LuaTokenKind, LuaVarExpr, UnaryOperator,
};

use crate::annotations::{Annotations, Declares, Place, ldoc, read};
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
}

/// A type an annotation declares.
#[derive(Debug, Clone)]
pub(crate) struct Type {
    pub said: Annotations,
    /// The variable it is of, if any.
    pub slot: Option<SlotId>,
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
}

impl<'s> Scope<'s> {
    /// Reads the statements of `block` and the `comments` of its file, whose
    /// text is `text`, its comments `written` so; `is_broken` if some of it is
    /// not Lua.
    pub fn read(
        block: Option<&LuaBlock>,
        comments: &[LuaComment],
        text: &'s str,
        written: Written,
        is_broken: bool,
    ) -> Self {
        let mut scope = Self {
            text,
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
        let code = block.and_then(|b| b.get_stats().next());
        let code = code.map_or(usize::MAX, |stat| start_of(&stat));
        let of_module = scope.comments.iter().find(|c| c.is_of_module());
        let first = || {
            let mut comments = scope.comments.iter();
            comments
                .find(|c| c.has_text())
                .filter(|c| !c.is_used && c.start < code)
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
        let is_first = !self.comments.iter().any(Noted::has_text);
        for mut said in found.said {
            if is_first && said.place == Place::Next {
                // It may be of the module.
                said.place = Place::Beside;
            }
            if said.declares == Declares::Following {
                noted.said = Some(said);
            } else {
                noted.types.push(self.types.len());
                self.types.push(Type { said, slot: None });
            }
        }
        self.comments.push(noted);
    }

    /// The comment right over the code from `start` to `end`, or else the
    /// doc comment after it on its last line.
    fn comment_of(&mut self, start: usize, end: usize) -> Option<&Noted> {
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
            comment.has_text() && !comment.is_of_module() && is_above(comment)
        });
        let beside = || {
            let i = self.comments.partition_point(|c| c.start < end);
            let found = self.comments.get(i)?;
            (found.has_text() && !found.is_of_module() && is_beside(found)).then_some(i)
        };
        let found = above.or_else(beside)?;
        self.comments[found].is_used = true;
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
                    self.give(id, of_closure(&closure), start, Some(end));
                }
            }
            LuaStat::LocalFuncStat(function) => {
                let name = function.get_local_name().and_then(|n| n.get_name_token());
                if let (Some(name), Some(closure)) = (name, function.get_closure()) {
                    let id = self.slot(name.get_name_text(), name.get_name_text());
                    self.locals.insert(name.get_name_text().to_owned(), id);
                    self.give(id, of_closure(&closure), start, Some(end));
                }
            }
            LuaStat::IfStat(choice) => {
                self.inner_block(choice.get_block());
                for clause in choice.get_all_clause() {
                    self.inner_block(clause.get_block());
                }
            }
            LuaStat::DoStat(block) => self.inner_block(block.get_block()),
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
        let comment = end.and_then(|end| self.comment_of(start, end));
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
        for field in given.fields {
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
            LuaExpr::ClosureExpr(closure) => of_closure(closure),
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

fn of_closure(closure: &LuaClosureExpr) -> Slot {
    let params = closure.get_params_list();
    let params = params.iter().flat_map(|p| p.get_params());
    let names = params.filter_map(|p| {
        if p.is_dots() {
            return Some("...".to_owned());
        }
        p.get_name_token().map(|n| n.get_name_text().to_owned())
    });
    Slot {
        value: Value::Function(names.collect()),
        ..Slot::default()
    }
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

//! What a doc comment (`---`) says: the facts of its annotations, and its
//! text, written as the shared `jsdoc` style reads it, with a map to the
//! source.

pub(crate) mod ldoc;

use std::collections::BTreeMap;

use emmylua_parser::{
    LuaAstNode, LuaAstToken, LuaComment, LuaDocFieldKey, LuaDocFuncType, LuaDocGenericDeclList,
    LuaDocTag, LuaDocType, LuaDocTypeList, LuaKind, LuaSyntaxKind, LuaSyntaxNode, LuaTokenKind,
    VisibilityKind,
};
use lsdocs_apidoc::marks::plain;
use lsdocs_apidoc::{
    DocNode, DocSpan, Param, ParamKind, RecordedNode, Signature, Visibility, placeholder,
};

use crate::links::{marked, marked_text};

/// The text of a doc comment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DocText {
    pub text: String,
    /// Where it comes from in the source.
    pub map: Vec<DocSpan>,
    /// What its placeholders stand for.
    pub nodes: Vec<RecordedNode>,
}

/// What annotations are about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Declares {
    /// The code they stand over.
    #[default]
    Following,
    /// `---@class Name`
    Class(String),
    /// `---@alias Name`
    Alias(String),
    /// `---@enum Name`
    Enum(String),
}

impl Declares {
    /// The name of the type declared.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Following => None,
            Self::Class(name) | Self::Alias(name) | Self::Enum(name) => Some(name),
        }
    }
}

/// A `---@field`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FieldDoc {
    /// Its name; `[string]` for a key that is none.
    pub name: String,
    pub optional: bool,
    pub ty: String,
    /// What the type says of calling it, if it is a function's.
    pub signature: Option<Signature>,
    pub visibility: Option<Visibility>,
    pub docs: DocText,
    /// The value it has if nothing else is given.
    pub default: Option<String>,
    /// Where it is in the source.
    pub at: usize,
}

/// What a doc comment says of one thing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Annotations {
    pub declares: Declares,
    /// Where they are in the source: the annotation declaring a type, or
    /// the comment.
    pub at: usize,
    pub docs: DocText,
    /// The parameters documented, the name of an optional one ending in
    /// `?`, and where each is.
    pub params: Vec<Param>,
    pub params_at: Vec<usize>,
    /// The types of the values returned.
    pub returns: Vec<String>,
    /// Those it may return instead.
    pub or_returns: Vec<Vec<String>>,
    pub generics: Vec<String>,
    pub overloads: Vec<Signature>,
    /// The type of a variable, or what an alias stands for.
    pub ty: Option<String>,
    /// What that type says of calling it, if it is a function's.
    pub signature: Option<Signature>,
    pub bases: Vec<String>,
    pub fields: Vec<FieldDoc>,
    /// What can be done with a class's objects, each as an expression and
    /// its type.
    pub operators: Vec<String>,
    /// Whether the keys of an enum are its values.
    pub is_key: bool,
    pub visibility: Option<Visibility>,
    pub modifiers: Vec<String>,
    pub version: Option<String>,
    pub extra: BTreeMap<String, String>,
    pub place: Place,
    /// Whether they say it is a function.
    pub is_function: bool,
    /// What they are of, whatever code is near.
    pub name: Option<Name>,
    /// Whether a function in a type is no method.
    pub is_static: bool,
    /// The group it is in, whatever section it is in.
    pub within: Option<String>,
}

/// The name a comment gives what it is of: `Square:scale`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Name {
    pub parts: Vec<String>,
    /// Whether a colon is before the last part.
    pub has_colon: bool,
}

/// What a comment about no code in particular starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Section {
    /// A group of items.
    Group {
        name: String,
        title: String,
        docs: DocText,
    },
    /// The members of the type the comment declares.
    Type,
    /// Nothing: it only ends the one before.
    End,
}

/// What a comment says of its file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ModuleTag {
    pub name: Option<String>,
    /// Whether the module of that name has a file of its own too.
    pub is_part: bool,
    /// Whether it is a class.
    pub is_class: bool,
    /// The table it is in, if the file does not say so.
    pub alias: Option<String>,
}

/// What code a comment is of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// That right after it, or beside it.
    #[default]
    Beside,
    /// The next, even after blank lines.
    Next,
    /// None: it is of the module.
    Module,
}

impl Annotations {
    /// Whether they say nothing.
    fn is_empty(&self) -> bool {
        *self
            == Self {
                at: self.at,
                place: self.place,
                ..Self::default()
            }
    }

    /// Whether they are of something that can be called.
    pub fn is_callable(&self) -> bool {
        self.is_function
            || !self.params.is_empty()
            || !self.returns.is_empty()
            || !self.overloads.is_empty()
    }
}

/// What a comment says.
#[derive(Debug, Clone, Default)]
pub(crate) struct Comment {
    /// Of the code after it, or of the types it declares, in order.
    pub said: Vec<Annotations>,
    /// Whether it is a `---@meta` file's, and the module that names.
    pub meta: Option<Option<String>>,
    pub section: Option<Section>,
    pub module: Option<ModuleTag>,
}

/// A line of a doc comment, or the rest of one.
#[derive(Debug, Clone, Copy)]
struct Line<'s> {
    text: &'s str,
    /// Where `text` is in the source.
    at: usize,
}

impl<'s> Line<'s> {
    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn end(&self) -> usize {
        self.at + self.text.len()
    }

    /// The line from the byte `at` of the source.
    fn from(&self, at: usize) -> Self {
        let cut = at.saturating_sub(self.at).min(self.text.len());
        self.cut(cut)
    }

    /// Without its first `cut` bytes.
    fn cut(&self, cut: usize) -> Self {
        Self {
            text: self.text.get(cut..).unwrap_or_default(),
            at: self.at + cut,
        }
    }

    fn trimmed(&self) -> Self {
        self.cut(self.text.len() - self.text.trim_start().len())
    }
}

/// The lines of the doc comments (`---`) in `comment`, without the dashes.
/// Those of other comments (`--`, `--[[ ]]`) and those of dashes only are
/// left out.
fn lines<'s>(comment: &LuaComment, source: &'s str) -> Vec<Line<'s>> {
    let range = range_of(comment.syntax());
    let mut out = Vec::new();
    let mut at = range.0;
    // What ends the long comment the line is in.
    let mut closing: Option<String> = None;
    let whole = source.get(range.0..range.1).unwrap_or_default();
    for raw in whole.split_inclusive('\n') {
        let line = Line {
            text: raw.trim_end(),
            at,
        };
        at += raw.len();
        if let Some(end) = &closing {
            if line.text.contains(end.as_str()) {
                closing = None;
            }
            continue;
        }
        let line = line.trimmed();
        if let Some(level) = long_comment(line.text) {
            let end = format!("]{level}]");
            if !line.text.contains(&end) {
                closing = Some(end);
            }
            continue;
        }
        let is_rule = line.text.len() > 3 && line.text.chars().all(|c| c == '-');
        if line.text.starts_with("---") && !is_rule {
            out.push(line.cut(3));
        }
    }
    out
}

/// The `=` signs of the long comment that `text` opens.
fn long_comment(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("--[")?;
    let level = rest.len() - rest.trim_start_matches('=').len();
    rest[level..].starts_with('[').then(|| &rest[..level])
}

fn range_of(node: &LuaSyntaxNode) -> (usize, usize) {
    let range = node.text_range();
    (range.start().into(), range.end().into())
}

/// The blank ones of `lines`, but not those in a fenced block of code.
fn breaks(lines: &[Line<'_>]) -> impl Iterator<Item = usize> {
    let mut fence: Option<(char, usize)> = None;
    lines.iter().enumerate().filter_map(move |(i, line)| {
        let text = line.text.trim();
        match fence {
            Some((mark, len)) => {
                if text.len() >= len && text.chars().all(|c| c == mark) {
                    fence = None;
                }
            }
            None => fence = opened_fence(text),
        }
        (fence.is_none() && text.is_empty()).then_some(i)
    })
}

/// The mark and the length of the fence `text` opens a block of code with.
fn opened_fence(text: &str) -> Option<(char, usize)> {
    let mark = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let after = text.trim_start_matches(mark);
    let len = text.len() - after.len();
    let is_code = mark == '`' && after.contains('`');
    (len >= 3 && !is_code).then_some((mark, len))
}

/// `lines` without blank ones around them and the indentation they share.
fn dedent<'s>(lines: &[Line<'s>]) -> Vec<Line<'s>> {
    let Some(first) = lines.iter().position(|l| !l.is_blank()) else {
        return Vec::new();
    };
    let last = lines.iter().rposition(|l| !l.is_blank()).unwrap_or(first);
    let lines = &lines[first..=last];
    let indent = |l: &Line| l.text.len() - l.text.trim_start_matches([' ', '\t']).len();
    let filled = lines.iter().filter(|l| !l.is_blank());
    let shared = filled.map(indent).min().unwrap_or(0);
    let cut = |l: &Line<'s>| {
        if l.is_blank() {
            l.cut(l.text.len())
        } else {
            l.cut(shared)
        }
    };
    lines.iter().map(cut).collect()
}

impl DocText {
    /// Adds `text`, which is not in the source.
    fn add(&mut self, text: &str) {
        // Only signatures link the types in them.
        self.text.push_str(&plain(text));
    }

    /// Adds `lines`, those after the first indented by `indent`.
    fn add_lines(&mut self, lines: &[Line<'_>], indent: &str) {
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                self.add("\n");
                if !line.is_blank() {
                    self.add(indent);
                }
            }
            self.add_line(*line);
        }
    }

    /// Adds `line`, its links to names (`[text](lua://Name)`) as references.
    fn add_line(&mut self, mut line: Line<'_>) {
        while let Some((start, end, node)) = name_link(line.text) {
            self.copy(&line.text[..start], line.at);
            self.reference(node, &line.text[start..end], line.at + start);
            line = line.cut(end);
        }
        self.copy(line.text, line.at);
    }

    /// Adds `node`, written as `original` at `at` in the source.
    fn reference(&mut self, node: DocNode, original: &str, at: usize) {
        let token = placeholder(self.nodes.len());
        self.map(token.len(), at, original.len());
        self.add(&token);
        self.nodes.push(RecordedNode {
            node,
            original: original.to_owned(),
        });
    }

    /// Adds `other`.
    fn append(&mut self, other: Self) {
        let from = self.text.len();
        let first = self.nodes.len();
        let mut text = other.text;
        let mut map = other.map;
        // The last first: a number may get longer.
        for i in (0..other.nodes.len()).rev() {
            let (old, new) = (placeholder(i), placeholder(first + i));
            let Some(at) = text.find(&old) else { continue };
            text.replace_range(at..at + old.len(), &new);
            let more = u32::try_from(new.len() - old.len()).unwrap_or_default();
            let end = u32::try_from(at + old.len()).unwrap_or(u32::MAX);
            for bound in map.iter_mut().flat_map(|span| &mut span.text) {
                if *bound >= end {
                    *bound += more;
                }
            }
        }
        let from = u32::try_from(from).unwrap_or(u32::MAX);
        self.map.extend(map.into_iter().map(|mut span| {
            span.text = span.text.map(|at| at.saturating_add(from));
            span
        }));
        self.text.push_str(&text);
        self.nodes.extend(other.nodes);
    }

    /// Adds `text`, which is at `at` in the source.
    fn copy(&mut self, text: &str, at: usize) {
        self.map(text.len(), at, text.len());
        self.add(text);
    }

    /// Maps the next `len` bytes to the `of` bytes at `at` in the source.
    fn map(&mut self, len: usize, at: usize, of: usize) {
        let from = self.text.len();
        let span = [from, from + len, at, at + of].map(u32::try_from);
        if let [Ok(from), Ok(to), Ok(start), Ok(end)] = span
            && to > from
        {
            self.map.push(DocSpan {
                text: [from, to],
                source: [start, end],
            });
        }
    }

    /// Starts a new paragraph, if there is one before it.
    fn paragraph(&mut self) {
        if !self.text.is_empty() {
            self.add("\n\n");
        }
    }
}

/// The first link to a name in `text`: where it starts and ends, and the
/// reference it is.
fn name_link(text: &str) -> Option<(usize, usize, DocNode)> {
    const TO: &str = "](lua://";
    let mut from = 0;
    loop {
        let middle = from + text[from..].find(TO)?;
        let target = middle + TO.len();
        let end = target + text[target..].find(')')?;
        from = target;
        // The bracket this one closes.
        let mut depth = 0usize;
        let open = text[..middle].char_indices().rev().find(|(_, c)| {
            match c {
                ']' => depth += 1,
                '[' if depth == 0 => return true,
                '[' => depth -= 1,
                _ => {}
            }
            false
        });
        let Some((start, _)) = open else { continue };
        let title = text[start + 1..middle].trim().trim_matches('`');
        let node = DocNode::Role {
            domain: "lua".to_owned(),
            role: "obj".to_owned(),
            target: text[target..end].trim().to_owned(),
            title: Some(title.to_owned()).filter(|t| !t.is_empty()),
        };
        return Some((start, end + 1, node));
    }
}

/// A value a type may have, and its text.
type Choice<'s> = (String, Option<Line<'s>>);

/// Takes the values a type goes on with (`| "x" # text`) off `lines`. They
/// may be after a paragraph of text.
fn take_choices<'s>(lines: &mut Vec<Line<'s>>) -> Vec<Choice<'s>> {
    // Not the row of a table, which has a space before it.
    let starts_one = |l: &&Line| l.text.starts_with('|');
    let end = breaks(lines).next().unwrap_or(lines.len());
    let Some(start) = lines[..end].iter().position(|l| starts_one(&l)) else {
        return Vec::new();
    };
    let len = lines[start..].iter().take_while(starts_one).count();
    let read = |line: Line<'s>| {
        // `|>` and `|+` mark defaults.
        let line = line.trimmed().cut(1);
        let marks = line.text.len() - line.text.trim_start_matches(['>', '+']).len();
        let line = line.cut(marks).trimmed();
        let end = comment_in(line.text);
        let text = unmarked(line.cut(end).trimmed());
        let value = line.text[..end].trim().to_owned();
        (value, Some(text).filter(|l| !l.is_blank()))
    };
    lines.drain(start..start + len).map(read).collect()
}

/// Where the text after the type `text` starts, at a `#` that is in no
/// string; its end if there is none.
fn comment_in(text: &str) -> usize {
    let mut quote = None;
    let mut is_escaped = false;
    for (at, c) in text.char_indices() {
        match (c, quote) {
            _ if is_escaped => is_escaped = false,
            ('\\', Some(_)) => is_escaped = true,
            (_, Some(open)) if c == open => quote = None,
            ('"' | '\'' | '`', None) => quote = Some(c),
            ('#', None) => return at,
            _ => {}
        }
    }
    text.len()
}

/// `ty` or one of `choices`.
fn with_choices(ty: Option<String>, choices: &[Choice<'_>]) -> Option<String> {
    let choices = choices.iter().map(|(value, _)| value.clone());
    let all: Vec<String> = ty.into_iter().chain(choices).collect();
    (!all.is_empty()).then(|| all.join(" | "))
}

/// `choices` if one of them has a text: else the type says it all.
fn told(choices: Vec<Choice<'_>>) -> Vec<Choice<'_>> {
    if choices.iter().any(|(_, text)| text.is_some()) {
        choices
    } else {
        Vec::new()
    }
}

/// A tag and the lines that go with it.
struct Tagged<'s> {
    tag: LuaDocTag,
    at: usize,
    /// Its own line, from the `@`.
    written: Line<'s>,
    /// The text after what it says, on the same line.
    own: Option<Line<'s>>,
    /// The lines up to the next tag.
    rest: Vec<Line<'s>>,
    /// The values its type may have, on lines of their own.
    choices: Vec<Choice<'s>>,
}

impl<'s> Tagged<'s> {
    /// Its text: its own and the lines right after it, up to a blank one.
    /// What is after that is none of it.
    fn text(&self) -> (Vec<Line<'s>>, &[Line<'s>]) {
        let end = breaks(&self.rest).next();
        let (goes_on, after) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        let mut lines: Vec<Line> = self.own.iter().copied().collect();
        lines.extend(dedent(goes_on));
        (lines, after)
    }

    /// Whether it declares a type.
    fn is_type(&self) -> bool {
        let tag = &self.tag;
        matches!(
            tag,
            LuaDocTag::Class(_) | LuaDocTag::Alias(_) | LuaDocTag::Enum(_)
        )
    }

    /// Whether the lines right above it are its text, and not that of what
    /// is before it.
    fn takes_lines_above(&self) -> bool {
        self.is_type() || matches!(self.tag, LuaDocTag::Field(_)) && self.own.is_none()
    }

    /// Whether it is about the code after the comment, so not about a type
    /// declared before it there; `in_class` if that is a class.
    fn is_of_code(&self, in_class: bool) -> bool {
        match &self.tag {
            LuaDocTag::Param(_)
            | LuaDocTag::Return(_)
            | LuaDocTag::Generic(_)
            | LuaDocTag::Async(_)
            | LuaDocTag::Nodiscard(_) => true,
            LuaDocTag::Overload(_) | LuaDocTag::Type(_) => !in_class,
            _ => self.is_vararg(),
        }
    }

    /// Whether it can only be a part of a type.
    fn is_in_type(&self) -> bool {
        matches!(self.tag, LuaDocTag::Field(_) | LuaDocTag::Operator(_))
    }

    fn is_vararg(&self) -> bool {
        matches!(self.tag, LuaDocTag::Other(_)) && self.written.text.starts_with("@vararg ")
    }

    /// Whether it is passed on as it is written, with all its lines.
    fn is_other(&self) -> bool {
        matches!(self.tag, LuaDocTag::Other(_) | LuaDocTag::Readonly(_))
    }
}

/// The tags of `comment`, whose lines are `lines`, and the lines before
/// the first.
fn tagged<'s>(comment: &LuaComment, lines: &[Line<'s>]) -> (Vec<Line<'s>>, Vec<Tagged<'s>>) {
    let tags: Vec<(LuaDocTag, usize, usize)> = comment
        .get_doc_tags()
        .filter_map(|tag| {
            let at = range_of(tag.syntax()).0;
            let line = lines.iter().position(|l| l.at < at && at <= l.end())?;
            Some((tag, at, line))
        })
        .collect();
    let first = tags.first().map_or(lines.len(), |(_, _, line)| *line);
    let head = lines[..first].to_vec();
    let mut out: Vec<Tagged> = Vec::new();
    for (i, (tag, at, line)) in tags.iter().enumerate() {
        let next = tags.get(i + 1).map_or(lines.len(), |(_, _, line)| *line);
        let end = end_of(tag, lines);
        let last = lines.iter().rposition(|l| l.at < end).unwrap_or(*line);
        let last = last.max(*line);
        let own = unmarked(lines[last].from(end).trimmed());
        let mut rest = lines.get(last + 1..next).unwrap_or_default().to_vec();
        let choices = if has_type(tag) {
            take_choices(&mut rest)
        } else {
            Vec::new()
        };
        out.push(Tagged {
            tag: tag.clone(),
            at: *at,
            written: lines[*line].from(at.saturating_sub(1)),
            own: Some(own).filter(|l| !l.is_blank()),
            rest,
            choices,
        });
    }
    (head, out)
}

/// Whether `tag` ends in a type.
fn has_type(tag: &LuaDocTag) -> bool {
    matches!(
        tag,
        LuaDocTag::Alias(_)
            | LuaDocTag::Param(_)
            | LuaDocTag::Field(_)
            | LuaDocTag::Return(_)
            | LuaDocTag::Type(_)
    )
}

/// A tag's text without the `#` that may start it.
fn unmarked(line: Line<'_>) -> Line<'_> {
    match line.text.strip_prefix('#') {
        Some(rest) if !rest.starts_with('#') => line.cut(1).trimmed(),
        _ => line,
    }
}

/// Where what `tag` says ends and its text starts.
fn end_of(tag: &LuaDocTag, lines: &[Line<'_>]) -> usize {
    let (start, end) = range_of(tag.syntax());
    // The text of its last value is on the line of that.
    let after_choices = |ty: Option<LuaDocType>| {
        let last = one_of(ty.as_ref()?)?.into_iter().next_back()?;
        let (at, _) = range_of(&last);
        lines.iter().find(|l| at <= l.end()).map(Line::end)
    };
    match tag {
        LuaDocTag::Alias(alias) => after_choices(alias.get_type()).unwrap_or(end),
        LuaDocTag::Type(ty) => after_choices(ty.get_type_list().last()).unwrap_or(end),
        LuaDocTag::Param(param) => after_choices(param.get_type()).unwrap_or(end),
        LuaDocTag::Field(field) => after_choices(field.get_type()).unwrap_or(end),
        // Its type may be over several lines, but a name is on the same
        // one.
        LuaDocTag::Return(_) => values(tag.syntax()).last().map_or(end, |v| v.end),
        LuaDocTag::Meta(meta) => meta_name(meta).map_or(start + "meta".len(), |n| {
            n.syntax().text_range().end().into()
        }),
        LuaDocTag::Deprecated(_) => start + "deprecated".len(),
        LuaDocTag::See(_) => start + "see".len(),
        LuaDocTag::Version(_) => start + "version".len(),
        _ => end,
    }
}

/// The module `meta` names, on the same line: what is on the next is text.
fn meta_name(meta: &emmylua_parser::LuaDocTagMeta) -> Option<emmylua_parser::LuaNameToken> {
    let name = meta.get_name_token()?;
    let mut between = meta.syntax().children_with_tokens();
    let new_line = LuaKind::Token(LuaTokenKind::TkEndOfLine);
    let is_on_next = between
        .by_ref()
        .take_while(|child| child.text_range().end() <= name.syntax().text_range().start())
        .any(|child| child.kind() == new_line);
    (!is_on_next).then_some(name)
}

/// A value a `@return` gives.
struct Value<'s> {
    ty: String,
    choices: Vec<Choice<'s>>,
    name: Option<String>,
    end: usize,
}

/// The values the `@return` at `node` gives.
fn values<'s>(node: &LuaSyntaxNode) -> Vec<Value<'s>> {
    let mut out: Vec<Value> = Vec::new();
    let mut new_line = false;
    for child in node.children_with_tokens() {
        if let Some(ty) = child.as_node().cloned().and_then(LuaDocType::cast) {
            out.push(Value {
                ty: text_of(ty.syntax()),
                choices: Vec::new(),
                name: None,
                end: range_of(ty.syntax()).1,
            });
            new_line = false;
        } else if let (Some(token), Some(value)) = (child.as_token(), out.last_mut()) {
            match token.kind().into() {
                LuaTokenKind::TkEndOfLine => new_line = true,
                LuaTokenKind::TkRightParen if value.name.is_none() => {
                    value.end = token.text_range().end().into();
                }
                LuaTokenKind::TkName if !new_line && value.name.is_none() => {
                    value.name = Some(token.text().to_owned());
                    value.end = token.text_range().end().into();
                }
                _ => {}
            }
        }
    }
    out
}

/// A type, or part of an annotation, as written, on one line. The names of
/// types in it are marked, for signatures to have links there.
pub(crate) fn text_of(node: &LuaSyntaxNode) -> String {
    let mut out = String::new();
    write(node, &mut out, &mut None);
    // The bracket that opens a type at its start is not in the type's node.
    let mut depth = 0i32;
    let mut missing = 0i32;
    let tokens = node.descendants_with_tokens();
    for token in tokens.filter_map(|child| child.into_token()) {
        match token.kind().into() {
            LuaTokenKind::TkLeftParen => depth += 1,
            LuaTokenKind::TkRightParen => depth -= 1,
            _ => {}
        }
        missing = missing.max(-depth);
    }
    for _ in 0..missing {
        out.insert(0, '(');
    }
    out
}

/// Adds the text of `node` to `out`. `gap` is what is between it and the
/// last token: whether the line ends there.
fn write(node: &LuaSyntaxNode, out: &mut String, gap: &mut Option<bool>) {
    if let Some(union) = LuaDocType::cast(node.clone())
        && let Some(values) = one_of(&union)
    {
        let values: Vec<String> = values.iter().map(text_of).collect();
        out.push_str(&values.join(" | "));
        return;
    }
    for child in node.children_with_tokens() {
        if let Some(node) = child.as_node() {
            if node.kind() != LuaKind::Syntax(LuaSyntaxKind::DocDescription) {
                write(node, out, gap);
            }
            continue;
        }
        let Some(token) = child.as_token() else {
            continue;
        };
        match token.kind().into() {
            LuaTokenKind::TkWhitespace => *gap = gap.or(Some(false)),
            LuaTokenKind::TkEndOfLine | LuaTokenKind::TkDocContinue => *gap = Some(true),
            _ => {
                let is_type = node.kind() == LuaKind::Syntax(LuaSyntaxKind::TypeName)
                    && token.kind() == LuaKind::Token(LuaTokenKind::TkName);
                let text = token.text();
                let new_line = gap.take();
                let joined = new_line == Some(true)
                    && (out.ends_with(['(', '[', '{', '<']) || text.starts_with([')', ']', '>']));
                if new_line.is_some() && !out.is_empty() && !joined {
                    out.push(' ');
                }
                if is_type {
                    out.push_str(&marked(text, node));
                } else {
                    out.push_str(text);
                }
            }
        }
    }
}

/// The types in `list`.
fn types_of(list: &LuaDocTypeList) -> Vec<String> {
    let types = list.syntax().children().map(|child| {
        // One with a name.
        let inner = (!LuaDocType::can_cast(child.kind().into()))
            .then(|| child.children().find_map(LuaDocType::cast))
            .flatten();
        inner.map_or_else(|| text_of(&child), |ty| text_of(ty.syntax()))
    });
    types.collect()
}

fn generics_of(list: Option<LuaDocGenericDeclList>) -> Vec<String> {
    let list = list
        .iter()
        .flat_map(LuaDocGenericDeclList::get_generic_decl);
    list.map(|decl| text_of(decl.syntax())).collect()
}

/// A parameter called `name`, or `...`.
fn param(name: &str, is_optional: bool, ty: Option<LuaDocType>) -> Param {
    let is_variadic = name == "...";
    Param {
        name: if is_optional && !is_variadic {
            format!("{name}?")
        } else {
            name.to_owned()
        },
        ty: ty.map(|t| text_of(t.syntax())).filter(|t| !t.is_empty()),
        kind: if is_variadic {
            ParamKind::Variadic
        } else {
            ParamKind::Normal
        },
        ..Param::default()
    }
}

/// The types of the values returned, as a signature has them.
pub(crate) fn joined(types: &[String]) -> Option<String> {
    match types {
        [] => None,
        [one] => Some(one.clone()),
        several => Some(format!("({})", several.join(", "))),
    }
}

/// The signature of `fun(...)`.
fn signature_of(function: &LuaDocFuncType) -> Signature {
    let params = function.get_params().map(|p| {
        let name = p.get_name_token();
        let name = name.as_ref().map_or("...", |n| n.get_name_text());
        param(name, p.is_nullable(), p.get_type())
    });
    let returns = function.get_return_type_list();
    Signature {
        generics: generics_of(function.get_generic_decl_list()),
        params: params.collect(),
        returns: joined(&returns.map(|r| types_of(&r)).unwrap_or_default()),
        modifiers: function
            .is_async()
            .then(|| "async".to_owned())
            .into_iter()
            .collect(),
        ..Signature::default()
    }
}

/// The values of a type written over several lines (`---| "x" # text`),
/// each with its text, if one has any.
fn choices<'s>(
    ty: Option<&LuaDocType>,
    lines: &[Line<'s>],
    more: &[Choice<'s>],
) -> Vec<Choice<'s>> {
    let mut out = Vec::new();
    for value in ty.and_then(one_of).unwrap_or_default() {
        let (_, end) = range_of(&value);
        let line = lines.iter().find(|l| end <= l.end());
        let text = line.map(|l| unmarked(l.from(end).trimmed()));
        out.push((text_of(&value), text.filter(|l| !l.is_blank())));
    }
    out.extend_from_slice(more);
    told(out)
}

/// The values of a type written over several lines.
fn one_of(ty: &LuaDocType) -> Option<Vec<LuaSyntaxNode>> {
    let LuaDocType::MultiLineUnion(union) = ty else {
        return None;
    };
    let fields = union.get_fields();
    Some(fields.map(|f| f.syntax().clone()).collect())
}

fn visibility(kind: VisibilityKind) -> Visibility {
    match kind {
        VisibilityKind::Public => Visibility::Public,
        VisibilityKind::Protected => Visibility::Protected,
        VisibilityKind::Private => Visibility::Private,
        VisibilityKind::Internal | VisibilityKind::Package => Visibility::Internal,
    }
}

/// An operator of the class `name`, as an expression and its type.
fn operator(name: &str, operator: &str, params: &[String], returns: Option<String>) -> String {
    let binary = match operator {
        "add" => "+",
        "sub" => "-",
        "mul" => "*",
        "div" => "/",
        "mod" => "%",
        "pow" => "^",
        "idiv" => "//",
        "band" => "&",
        "bor" => "|",
        "bxor" => "~",
        "shl" => "<<",
        "shr" => ">>",
        "concat" => "..",
        "eq" => "==",
        "lt" => "<",
        "le" => "<=",
        _ => "",
    };
    let shown = match (operator, params) {
        ("unm", _) => format!("-{name}"),
        ("len", _) => format!("#{name}"),
        ("bnot", _) => format!("~{name}"),
        ("index", [key, ..]) => format!("{name}[{key}]"),
        ("call", params) => format!("{name}({})", params.join(", ")),
        (_, [other, ..]) if !binary.is_empty() => format!("{name} {binary} {other}"),
        (_, params) => format!(
            "{operator}({})",
            [&[name.to_owned()], params].concat().join(", ")
        ),
    };
    match returns {
        Some(ty) => format!("{shown}: {ty}"),
        None => shown,
    }
}

/// Whether `word`, where the name of a returned value goes, starts a
/// sentence about it.
fn starts_a_sentence(word: &str) -> bool {
    if !word.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return true;
    }
    const WORDS: [&str; 16] = [
        "a", "an", "all", "any", "both", "each", "false", "how", "if", "nil", "the", "this",
        "true", "what", "when", "whether",
    ];
    WORDS.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// The text of a tag, for the `jsdoc` style.
enum TagText<'s> {
    /// What starts it, its lines and the values its type may have.
    Tag(String, Vec<Line<'s>>, Vec<Choice<'s>>),
    /// The values returned are here.
    Returns,
}

/// What is read of one thing, before its text is put together.
#[derive(Default)]
struct Reading<'s> {
    said: Annotations,
    body: Vec<Vec<Line<'s>>>,
    choices: Vec<Choice<'s>>,
    tags: Vec<TagText<'s>>,
    returns: Vec<(Value<'s>, Vec<Line<'s>>)>,
}

impl<'s> Reading<'s> {
    fn add_body(&mut self, lines: &[Line<'s>]) {
        let lines = dedent(lines);
        if !lines.is_empty() {
            self.body.push(lines);
        }
    }

    /// Adds the text of a tag that has none of its own: it is that of what
    /// the comment is about.
    fn add_text(&mut self, tag: &Tagged<'s>, rest: &[Line<'s>]) {
        let mut lines: Vec<Line> = tag.own.iter().copied().collect();
        let goes_on = rest.first().is_some_and(|l| !l.is_blank());
        if goes_on {
            lines.extend(dedent(rest));
        }
        if !lines.is_empty() {
            self.body.push(lines);
        }
        if !goes_on {
            self.add_body(rest);
        }
    }

    /// The annotations, their text put together.
    fn done(mut self) -> Annotations {
        let mut docs = DocText::default();
        for lines in &self.body {
            docs.paragraph();
            docs.add_lines(lines, "");
        }
        if !self.choices.is_empty() {
            docs.paragraph();
            add_choices(&mut docs, &self.choices, "");
        }
        // The signature has the types.
        let is_told = |(value, lines): &(Value, Vec<Line>)| {
            value.name.is_some() || !lines.is_empty() || !value.choices.is_empty()
        };
        if !self.returns.iter().any(is_told) {
            self.tags.retain(|t| !matches!(t, TagText::Returns));
        }
        if !self.tags.is_empty() {
            docs.paragraph();
        }
        for (i, tag) in self.tags.iter().enumerate() {
            if i > 0 {
                docs.add("\n");
            }
            match tag {
                TagText::Tag(start, lines, choices) => {
                    docs.add(start);
                    docs.add_lines(lines, "");
                    if !choices.is_empty() {
                        docs.add(if lines.is_empty() { "" } else { "\n\n" });
                        add_choices(&mut docs, choices, "");
                    }
                }
                TagText::Returns => add_returns(&mut docs, &self.returns),
            }
        }
        self.said.returns = self.returns.into_iter().map(|(v, _)| v.ty).collect();
        self.said.docs = docs;
        self.said
    }
}

/// Adds a list of `choices`, its lines after the first indented by
/// `indent`.
fn add_choices(docs: &mut DocText, choices: &[Choice<'_>], indent: &str) {
    for (i, (value, text)) in choices.iter().enumerate() {
        if i > 0 {
            docs.add("\n");
            docs.add(indent);
        }
        docs.add(&format!("- ``{value}``"));
        if let Some(text) = text {
            docs.add(": ");
            docs.add_line(*text);
        }
    }
}

/// Adds what is said of the values returned: of one its text, of several a
/// list.
fn add_returns(docs: &mut DocText, returns: &[(Value<'_>, Vec<Line<'_>>)]) {
    docs.add("@returns");
    let is_list = returns.len() > 1;
    for (value, lines) in returns {
        docs.add(if is_list { "\n- " } else { " " });
        let indent = if is_list { "  " } else { "" };
        match &value.name {
            // It is the first word of the text.
            Some(name) if starts_a_sentence(name) => {
                docs.copy(name, value.end - name.len());
                if !lines.is_empty() {
                    docs.add(" ");
                }
            }
            Some(name) => {
                docs.add("``");
                docs.copy(name, value.end - name.len());
                docs.add(if lines.is_empty() { "``" } else { "``: " });
            }
            None if lines.is_empty() => docs.add(&format!("``{}``", value.ty)),
            None => {}
        }
        docs.add_lines(lines, indent);
        if !value.choices.is_empty() {
            docs.add("\n\n");
            docs.add(indent);
            add_choices(docs, &value.choices, indent);
        }
    }
}

/// The last lines of `rest` with no blank one after or between them, and
/// those before.
fn last_paragraph<'l, 's>(rest: &'l [Line<'s>]) -> (&'l [Line<'s>], &'l [Line<'s>]) {
    let start = breaks(rest).last().map_or(0, |i| i + 1);
    rest.split_at(start)
}

/// Of each of `tags`, whether what is about the code after the comment
/// starts there, and what is about a type declared before it ends.
fn code_starts(tags: &[Tagged<'_>]) -> Vec<bool> {
    let mut out = vec![false; tags.len()];
    // Whether the type is a class, and where what must be its own ends.
    let mut now: Option<(bool, usize)> = None;
    for (i, tag) in tags.iter().enumerate() {
        if tag.is_type() {
            now = Some((matches!(tag.tag, LuaDocTag::Class(_)), i + 1));
        } else if let Some((in_class, end)) = &mut now {
            if tag.is_in_type() {
                *end = i + 1;
            } else if tag.is_of_code(*in_class) {
                out[*end] = true;
                now = None;
            }
        }
    }
    out
}

/// What `comment`, of `source`, says.
pub(crate) fn read(comment: &LuaComment, source: &str) -> Comment {
    let lines = lines(comment, source);
    let (head, mut tags) = tagged(comment, &lines);
    // The lines above some tags are theirs.
    let mut above: Vec<Vec<Line>> = tags.iter().map(|_| Vec::new()).collect();
    let starts = code_starts(&tags);
    for i in 0..tags.len() {
        let Some(last) = i.checked_sub(1).filter(|last| !tags[*last].is_other()) else {
            continue;
        };
        if starts[i] {
            let rest = &mut tags[last].rest;
            // The text of a field goes on up to a blank line.
            let own = breaks(rest).next().unwrap_or(0);
            let is_field = matches!(tags[last].tag, LuaDocTag::Field(_));
            above[i] = tags[last].rest.split_off(if is_field { own } else { 0 });
            continue;
        }
        let is_field = |tag: &Tagged| matches!(tag.tag, LuaDocTag::Field(_));
        let is_of_neither = is_field(&tags[i]) && is_field(&tags[last]) && tags[last].own.is_none();
        if tags[i].takes_lines_above() || is_of_neither {
            let (before, own) = last_paragraph(&tags[last].rest);
            above[i] = own.to_vec();
            tags[last].rest = before.to_vec();
        }
    }
    let mut meta = None;
    let mut done = Vec::new();
    let mut now = Reading::default();
    now.said.at = range_of(comment.syntax()).0;
    now.add_body(&head);
    for ((tag, above), starts_code) in tags.iter().zip(above).zip(starts) {
        let is_in_type = now.said.declares != Declares::Following;
        if tag.is_type() || starts_code {
            if is_in_type {
                done.push(std::mem::take(&mut now).done());
            }
            now.said.at = tag.at;
            now.add_body(&above);
        }
        now.read(tag, &above, &lines, &mut meta);
    }
    done.push(now.done());
    done.retain(|said| !said.is_empty());
    Comment {
        said: done,
        meta,
        ..Comment::default()
    }
}

impl<'s> Reading<'s> {
    /// Reads `tag`, with the lines `above` that are its text.
    fn read(
        &mut self,
        tag: &Tagged<'s>,
        above: &[Line<'s>],
        lines: &[Line<'s>],
        meta: &mut Option<Option<String>>,
    ) {
        let said = &mut self.said;
        let name_of = |name: Option<emmylua_parser::LuaNameToken>| {
            name.map(|n| n.get_name_text().to_owned())
                .unwrap_or_default()
        };
        match &tag.tag {
            LuaDocTag::Class(class) => {
                said.declares = Declares::Class(name_of(class.get_name_token()));
                said.generics = generics_of(class.get_generic_decl());
                said.bases = class.get_supers().map(|s| types_of(&s)).unwrap_or_default();
            }
            LuaDocTag::Alias(alias) => {
                said.declares = Declares::Alias(name_of(alias.get_name_token()));
                said.generics = generics_of(alias.get_generic_decl_list());
                let ty = alias.get_type();
                let shown = ty.as_ref().map(|t| text_of(t.syntax()));
                said.ty = with_choices(shown, &tag.choices);
                self.choices = choices(ty.as_ref(), lines, &tag.choices);
            }
            LuaDocTag::Enum(named) => {
                said.declares = Declares::Enum(name_of(named.get_name_token()));
                let flag = named.get_type_flag().map(|f| text_of(f.syntax()));
                said.is_key = flag.is_some_and(|f| f.contains("key"));
            }
            LuaDocTag::Type(ty) => {
                let types: Vec<String> = ty.get_type_list().map(|t| text_of(t.syntax())).collect();
                let shown = Some(types.join(", ")).filter(|t| !t.is_empty());
                said.ty = with_choices(shown, &tag.choices);
                let last = ty.get_type_list().last();
                self.choices = choices(last.as_ref(), lines, &tag.choices);
                if let Some(LuaDocType::Func(function)) = ty.get_type_list().next() {
                    said.signature = Some(signature_of(&function));
                }
            }
            LuaDocTag::Generic(generic) => {
                said.generics
                    .extend(generics_of(generic.get_generic_decl_list()));
            }
            LuaDocTag::Param(named) => {
                let name = match named.get_name_token() {
                    Some(name) => name.get_name_text().to_owned(),
                    None if named.is_vararg() => "...".to_owned(),
                    None => return,
                };
                let ty = named.get_type();
                let choices = choices(ty.as_ref(), lines, &tag.choices);
                let mut param = param(&name, named.is_nullable(), ty);
                param.ty = with_choices(param.ty, &tag.choices);
                said.params.push(param);
                said.params_at.push(tag.at);
                let (text, after) = tag.text();
                if !text.is_empty() || !choices.is_empty() {
                    let start = format!("@param {name} ");
                    self.tags.push(TagText::Tag(start, text, choices));
                }
                self.add_body(after);
                return;
            }
            LuaDocTag::Return(_) => {
                let (text, after) = tag.text();
                let mut values = values(tag.tag.syntax());
                let mut last = values.pop();
                if let Some(last) = &mut last {
                    let ty = std::mem::take(&mut last.ty);
                    last.ty = with_choices(Some(ty), &tag.choices).unwrap_or_default();
                    last.choices = told(tag.choices.clone());
                }
                let first = self.returns.is_empty();
                self.returns
                    .extend(values.into_iter().map(|v| (v, Vec::new())));
                self.returns.extend(last.map(|v| (v, text)));
                if first && !self.returns.is_empty() {
                    self.tags.push(TagText::Returns);
                }
                self.add_body(after);
                return;
            }
            LuaDocTag::Field(field) => {
                self.said.fields.extend(field_of(field, tag, above, lines));
                return;
            }
            LuaDocTag::Overload(overload) => {
                if let Some(LuaDocType::Func(function)) = overload.get_type() {
                    let signature = signature_of(&function);
                    match &said.declares {
                        // What calling the class gives.
                        Declares::Class(name) => {
                            said.operators.push(plain(&call(name, &signature)));
                        }
                        _ => said.overloads.push(signature),
                    }
                }
            }
            LuaDocTag::Operator(op) => {
                let name = name_of(op.get_name_token());
                let params = op.get_param_list().map(|p| types_of(&p));
                let returns = op.get_return_type().map(|t| text_of(t.syntax()));
                let class = said.declares.name().unwrap_or_default();
                let shown = operator(class, &name, &params.unwrap_or_default(), returns);
                said.operators.push(plain(&shown));
            }
            LuaDocTag::Visibility(vis) => {
                let kind = vis.get_visibility_token().and_then(|t| t.get_visibility());
                said.visibility = kind.map(visibility);
            }
            LuaDocTag::Async(_) => said.modifiers.push("async".to_owned()),
            LuaDocTag::Nodiscard(_) => {
                said.extra.insert("nodiscard".to_owned(), String::new());
            }
            LuaDocTag::Version(_) => {
                said.version = tag.own.map(|own| own.text.to_owned());
                let rest = tag.rest.clone();
                self.add_body(&rest);
                return;
            }
            LuaDocTag::Meta(named) => {
                *meta = Some(meta_name(named).map(|n| n.get_name_text().to_owned()));
            }
            LuaDocTag::Deprecated(_) | LuaDocTag::See(_) => {
                let (mut text, after) = tag.text();
                let is_see = matches!(tag.tag, LuaDocTag::See(_));
                let mut start = if is_see { "@see" } else { "@deprecated" }.to_owned();
                if text.is_empty() {
                    text.clear();
                } else {
                    start.push(' ');
                }
                self.tags.push(TagText::Tag(start, text, Vec::new()));
                self.add_body(after);
                return;
            }
            _ if tag.is_vararg() => {
                let (mut text, after) = tag.text();
                let own = tag.written.cut("@vararg ".len()).trimmed();
                let end = own.text.find(' ').unwrap_or(own.text.len());
                let mut param = param("...", false, None);
                param.ty = Some(marked_text(&own.text[..end]));
                said.params.push(param);
                said.params_at.push(tag.at);
                let own = unmarked(own.cut(end).trimmed());
                text.splice(
                    ..usize::from(tag.own.is_some()),
                    Some(own).filter(|l| !l.is_blank()),
                );
                if !text.is_empty() {
                    let start = "@param ... ".to_owned();
                    self.tags.push(TagText::Tag(start, text, Vec::new()));
                }
                self.add_body(after);
                return;
            }
            _ if tag.is_other() => {
                let mut lines = vec![tag.written];
                // The blank lines right after it are in it too.
                let blank = tag.rest.iter().take_while(|l| l.is_blank()).count();
                let rest = dedent(&tag.rest);
                if !rest.is_empty() {
                    let blank = &tag.rest[..blank];
                    lines.extend(blank.iter().map(|l| l.cut(l.text.len())));
                    lines.extend(rest);
                }
                self.tags
                    .push(TagText::Tag(String::new(), lines, Vec::new()));
                return;
            }
            // `@diagnostic`, `@cast` and the like say nothing to a reader.
            _ => {
                let rest = tag.rest.clone();
                self.add_body(&rest);
                return;
            }
        }
        self.add_text(tag, &tag.rest);
    }
}

/// Calling the class `name`, as an expression and its type.
fn call(name: &str, signature: &Signature) -> String {
    format!("{name}{}", crate::signature::call(signature))
}

/// The field `field` declares, with the lines `above` it.
fn field_of(
    field: &emmylua_parser::LuaDocTagField,
    tag: &Tagged<'_>,
    above: &[Line<'_>],
    lines: &[Line<'_>],
) -> Option<FieldDoc> {
    let name = match field.get_field_key()? {
        LuaDocFieldKey::Name(name) => name.get_name_text().to_owned(),
        LuaDocFieldKey::String(key) => format!("[{}]", key.syntax().text()),
        LuaDocFieldKey::Integer(key) => format!("[{}]", key.syntax().text()),
        LuaDocFieldKey::Type(key) => format!("[{}]", plain(&text_of(key.syntax()))),
    };
    // The last type is the field's; the first may be the key's.
    let types = field.syntax().children().filter_map(LuaDocType::cast);
    let ty = types.last();
    let mut docs = DocText::default();
    let above = dedent(above);
    docs.add_lines(&above, "");
    let mut own: Vec<Line> = tag.own.iter().copied().collect();
    let goes_on = !own.is_empty() && tag.rest.first().is_some_and(|l| !l.is_blank());
    let rest = dedent(&tag.rest);
    if goes_on {
        own.extend(rest.iter().copied());
    }
    for text in [own, if goes_on { Vec::new() } else { rest }] {
        if !text.is_empty() {
            docs.paragraph();
            docs.add_lines(&text, "");
        }
    }
    let choices = choices(ty.as_ref(), lines, &tag.choices);
    if !choices.is_empty() {
        docs.paragraph();
        add_choices(&mut docs, &choices, "");
    }
    let token = field.get_visibility_token();
    Some(FieldDoc {
        name,
        optional: field.is_nullable(),
        signature: match &ty {
            Some(LuaDocType::Func(function)) => Some(signature_of(function)),
            _ => None,
        },
        ty: with_choices(ty.map(|t| text_of(t.syntax())), &tag.choices).unwrap_or_default(),
        visibility: token.and_then(|t| t.get_visibility()).map(visibility),
        docs,
        default: None,
        at: tag.at,
    })
}

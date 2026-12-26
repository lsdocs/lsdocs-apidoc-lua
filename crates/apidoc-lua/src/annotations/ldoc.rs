//! What a comment of LDoc says, as [`super::Annotations`]: `---` and the
//! lines after it, or `--[[-- ... ]]`, with LDoc's own tags.

use emmylua_parser::{LuaAstNode, LuaComment};
use lsdocs_apidoc::marks::mark;
use lsdocs_apidoc::{DocNode, Param, Visibility};

use super::{
    Annotations, Comment, Declares, DocText, FieldDoc, Line, ModuleTag, Name, Place, Section,
    dedent, opened_fence, param, range_of,
};

/// The tags no other annotations have.
const ONLY_LDOC: [&str; 6] = [
    "tparam",
    "treturn",
    "tfield",
    "classmod",
    "submodule",
    "section",
];

/// The tags of comments that are not read: of no code, or of functions in a
/// function.
const UNREAD: [&str; 4] = ["factory", "topic", "example", "file"];

/// The tags of comments about their file.
const MODULE: [&str; 4] = ["module", "script", "classmod", "submodule"];

/// A tag, and what goes with it up to the next.
struct Tag<'s> {
    name: &'s str,
    /// What is in brackets after its name: `opt`, `type=int`.
    modifiers: Vec<(&'s str, Option<&'s str>)>,
    at: usize,
    /// The rest of its own line.
    own: Line<'s>,
    rest: Vec<Line<'s>>,
}

impl<'s> Tag<'s> {
    /// The tag `line` starts with.
    fn read(line: Line<'s>) -> Option<Self> {
        let line = line.trimmed();
        let after = line.text.strip_prefix('@')?;
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let end = after.find(|c| !is_name(c)).unwrap_or(after.len());
        let (name, after) = after.split_at(end);
        let mut own = line.cut(1 + end);
        let mut modifiers = Vec::new();
        if let Some(inner) = after.strip_prefix('[') {
            let end = inner.find(']')?;
            modifiers = inner[..end]
                .split(',')
                .map(|one| match one.split_once('=') {
                    Some((key, value)) => (key.trim(), Some(value.trim())),
                    None => (one.trim(), None),
                })
                .collect();
            own = own.cut(end + 2);
        }
        let is_tag = !name.is_empty() && own.text.chars().next().is_none_or(char::is_whitespace);
        is_tag.then(|| Self {
            name,
            modifiers,
            at: line.at,
            own: own.trimmed(),
            rest: Vec::new(),
        })
    }

    fn modifier(&self, key: &str) -> Option<Option<&'s str>> {
        let found = self.modifiers.iter().find(|(k, _)| *k == key);
        found.map(|(_, value)| *value)
    }

    fn is_optional(&self) -> bool {
        self.modifier("opt").is_some() || self.modifier("optchain").is_some()
    }

    /// The default of a parameter.
    fn default(&self) -> Option<&'s str> {
        self.modifier("opt").flatten().filter(|v| !v.is_empty())
    }

    /// The group of values it is in, for one about a value returned.
    fn group(&self) -> Option<usize> {
        self.modifiers.iter().find_map(|(key, _)| key.parse().ok())
    }

    /// The type it gives, and the rest of its line.
    fn typed(&self) -> (Option<&'s str>, Line<'s>) {
        let named = match self.name {
            "tparam" | "treturn" | "tfield" => {
                let end = end_of_type(self.own.text);
                let ty = Some(&self.own.text[..end]).filter(|t| !t.is_empty());
                return (ty, self.own.cut(end).trimmed());
            }
            "string" => Some("string"),
            "number" => Some("number"),
            "int" => Some("integer"),
            "bool" => Some("boolean"),
            "func" => Some("function"),
            "tab" => Some("table"),
            "thread" => Some("thread"),
            _ => None,
        };
        (named.or(self.modifier("type").flatten()), self.own)
    }

    /// The text that starts with `own` and goes on over the lines after it.
    fn text(&self, own: Line<'s>) -> Vec<Line<'s>> {
        let mut lines: Vec<Line> = Some(own).filter(|l| !l.is_blank()).into_iter().collect();
        let rest = dedent(&self.rest);
        if !lines.is_empty() && !rest.is_empty() {
            // The blank ones right after it are in it too.
            let blank = self.rest.iter().take_while(|l| l.is_blank());
            lines.extend(blank.map(|l| l.cut(l.text.len())));
        }
        lines.extend(rest);
        lines
    }
}

/// Where the type `text` starts with ends: at a space in no brackets.
fn end_of_type(text: &str) -> usize {
    let mut depth = 0i32;
    for (at, c) in text.char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => return at,
            _ => {}
        }
    }
    text.len()
}

/// `ty` as signatures show it, the names of types in it marked: `string?`
/// for `?string`.
fn shown_type(ty: &str) -> String {
    let (ty, is_optional) = match ty.strip_prefix('?') {
        Some(rest) => (rest.strip_prefix('|').unwrap_or(rest), !rest.contains('|')),
        None => (ty.strip_prefix('!').unwrap_or(ty), false),
    };
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let mut out = String::new();
    let mut rest = ty;
    while let Some(c) = rest.chars().next() {
        let end = if matches!(c, '"' | '\'') {
            // A string is no name.
            rest[1..].find(c).map_or(rest.len(), |i| i + 2)
        } else {
            let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let name = &rest[..end];
            let is_key = rest[end..].trim_start().starts_with('=');
            if name.starts_with(|c: char| c.is_alphabetic() || c == '_') && !is_key {
                out.push_str(&mark(name, name));
                rest = &rest[end..];
                continue;
            }
            end.max(c.len_utf8())
        };
        out.push_str(&rest[..end]);
        rest = &rest[end..];
    }
    if is_optional {
        out.push('?');
    }
    out
}

/// The dashes `text` starts with.
fn dashes(text: &str) -> usize {
    text.len() - text.trim_start_matches('-').len()
}

/// The lines of the comment of LDoc that starts in `comment`, without
/// dashes and brackets.
fn lines<'s>(comment: &LuaComment, source: &'s str) -> Vec<Line<'s>> {
    let (mut at, end) = range_of(comment.syntax());
    let whole = source.get(at..end).unwrap_or_default();
    let mut raw = Vec::new();
    for text in whole.split_inclusive('\n') {
        raw.push(Line {
            text: text.trim_end(),
            at,
        });
        at += text.len();
    }
    let mut out = Vec::new();
    let mut raw = raw.into_iter().map(|l| (l, l.trimmed()));
    while let Some((_, line)) = raw.next() {
        if let Some(level) = super::long_comment(line.text) {
            let opened = line.cut(level.len() + 4);
            let end = format!("]{level}]");
            // `--]]` closes it too.
            let before = |line: &'s str| match line.trim_end() {
                text if text.ends_with("--") => text.trim_end_matches('-').trim_end(),
                _ => line,
            };
            let is_doc = opened.text.starts_with('-');
            let first = opened.cut(dashes(opened.text));
            let mut inner = Vec::new();
            let mut now = Some(first);
            while let Some(line) = now {
                if let Some(until) = line.text.find(&end) {
                    inner.push(Line {
                        text: before(&line.text[..until]),
                        ..line
                    });
                    break;
                }
                inner.push(line);
                now = raw.next().map(|(whole, _)| whole);
            }
            if is_doc {
                // The first is not indented as the others are.
                let rest = inner.split_off(1);
                out.extend(inner.iter().map(Line::trimmed).filter(|l| !l.is_blank()));
                let blank = rest.iter().take_while(|l| l.is_blank());
                let blank: Vec<Line> = blank.copied().collect();
                out.extend(blank);
                out.extend(dedent(&rest));
                return out;
            }
        } else if line.text.starts_with("---") {
            // `--- text ---` is a heading of the code.
            if line.text.ends_with("--") && dashes(line.text) < line.text.len() {
                continue;
            }
            out.push(line.cut(dashes(line.text)));
            for (_, line) in raw.by_ref() {
                if super::long_comment(line.text).is_some() {
                    break;
                }
                out.push(line.cut(dashes(line.text)));
            }
            return out;
        }
    }
    out
}

/// The text before the first tag of `lines`, and the tags.
fn tagged(lines: Vec<Line<'_>>) -> (Vec<Line<'_>>, Vec<Tag<'_>>) {
    let mut head = Vec::new();
    let mut tags: Vec<Tag> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in lines {
        let is_code = fence.is_some();
        let tag = Tag::read(line).filter(|_| !is_code);
        // A tag's own line may open one.
        let text = tag.as_ref().map_or(line.text.trim(), |tag| tag.own.text);
        match fence {
            Some((mark, len)) => {
                if text.len() >= len && text.chars().all(|c| c == mark) {
                    fence = None;
                }
            }
            None => fence = opened_fence(text),
        }
        match tag {
            Some(tag) => tags.push(tag),
            None => tags
                .last_mut()
                .map_or(&mut head, |tag| &mut tag.rest)
                .push(line),
        }
    }
    (head, tags)
}

/// The first tag in `comment` that only LDoc has, and where it is.
pub(crate) fn only_here<'s>(comment: &LuaComment, source: &'s str) -> Option<(usize, &'s str)> {
    let (_, tags) = tagged(lines(comment, source));
    let found = tags.iter().find(|tag| ONLY_LDOC.contains(&tag.name))?;
    Some((found.at, found.name))
}

/// A value returned.
struct Value<'s> {
    group: usize,
    ty: Option<String>,
    text: Vec<Line<'s>>,
}

/// What code the comment with `tags` is of.
fn place(tags: &[Tag<'_>]) -> Place {
    let has = |names: &[&str]| tags.iter().any(|tag| names.contains(&tag.name));
    if has(&MODULE) {
        Place::Module
    } else if has(&["function", "lfunction", "table", "annotation"]) {
        // It may be of none.
        Place::Beside
    } else {
        Place::Next
    }
}

/// The name `text` starts with.
fn word(text: &str) -> &str {
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | ':' | '-');
    let end = text.find(|c| !is_name(c)).unwrap_or(text.len());
    &text[..end]
}

/// `text`, on one line, with the names or titles of its references.
fn title_of(lines: &[Line<'_>]) -> String {
    let lines: Vec<&str> = lines.iter().map(|l| l.text.trim()).collect();
    let text = lines.join(" ");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some((before, after)) = rest.split_once("@{") {
        let Some((inner, after)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        let shown = inner.rsplit('|').next().unwrap_or(inner);
        out.push_str(shown.trim_start_matches('\\').trim());
        rest = after;
    }
    out.push_str(rest);
    let out = out.trim();
    out.strip_suffix('.').unwrap_or(out).to_owned()
}

/// The first sentence of `lines`, or else what is before a blank one, and
/// the rest.
fn first_sentence<'s>(lines: &[Line<'s>]) -> (Vec<Line<'s>>, Vec<Line<'s>>) {
    let lines = dedent(lines);
    for (i, line) in lines.iter().enumerate() {
        let is_end = |at: usize| {
            let after = &line.text[at + 1..];
            let is_last = after.trim().is_empty();
            if is_last {
                i + 1 < lines.len()
            } else {
                after.starts_with(char::is_whitespace)
            }
        };
        let found = line.text.match_indices(['.', '?']).map(|(at, _)| at);
        if let Some(at) = found.into_iter().find(|at| is_end(*at)) {
            let mut first = lines[..i].to_vec();
            first.push(Line {
                text: &line.text[..=at],
                at: line.at,
            });
            let mut rest = vec![line.cut(at + 1).trimmed()];
            rest.extend(&lines[i + 1..]);
            return (first, rest);
        }
    }
    let blank = lines.iter().position(Line::is_blank);
    let (first, rest) = lines.split_at(blank.unwrap_or(lines.len()));
    (first.to_vec(), rest.to_vec())
}

/// What the tags `tags` say the comment is of: whether that is a function,
/// and its name.
fn named(tags: &[Tag<'_>]) -> (Option<bool>, Option<Name>) {
    let mut kind = None;
    let mut name = "";
    for tag in tags {
        match tag.name {
            "function" | "lfunction" | "table" => {
                kind = Some(tag.name != "table");
                name = word(tag.own.text);
            }
            // As luadoc had it.
            "class" if matches!(tag.own.text, "function" | "table") => {
                kind = Some(tag.own.text == "function");
            }
            "name" if name.is_empty() => name = word(tag.own.text),
            _ => {}
        }
    }
    let parts: Vec<String> = name.split(['.', ':']).map(str::to_owned).collect();
    let is_whole = parts.iter().all(|part| !part.is_empty());
    let name = Name {
        has_colon: name.rfind(':') > name.rfind('.'),
        parts,
    };
    (kind, Some(name).filter(|_| is_whole))
}

/// What the comment with `tags` says of its file.
fn module_tag(tags: &[Tag<'_>]) -> Option<ModuleTag> {
    let tag = tags.iter().find(|tag| MODULE.contains(&tag.name))?;
    let text = |tag: &Tag<'_>| Some(word(tag.own.text).to_owned()).filter(|n| !n.is_empty());
    let alias = tags.iter().find(|tag| tag.name == "alias");
    Some(ModuleTag {
        name: text(tag),
        is_part: tag.name == "submodule",
        is_class: tag.name == "classmod",
        alias: alias.and_then(text),
    })
}

/// The field `tag` is about, `at` there.
fn field(tag: &Tag<'_>) -> Option<FieldDoc> {
    let (ty, own) = tag.typed();
    let end = own.text.find(char::is_whitespace);
    let end = end.unwrap_or(own.text.len());
    let name = own.text[..end].to_owned();
    let docs = text_of("", &tag.text(own.cut(end).trimmed()));
    (!name.is_empty()).then(|| FieldDoc {
        name,
        optional: tag.is_optional() && tag.default().is_none(),
        ty: ty.map(shown_type).unwrap_or_default(),
        docs,
        default: tag.default().map(str::to_owned),
        at: tag.at,
        ..FieldDoc::default()
    })
}

/// What a comment beside a parameter or a field in the code says of it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Note {
    /// The name of the parameter.
    pub name: String,
    pub at: usize,
    pub ty: Option<String>,
    pub docs: DocText,
}

impl Note {
    /// The comment after the code that ends at `end` of `source`: on its
    /// line, and those below in the same column.
    pub fn after(source: &str, end: usize) -> Option<Self> {
        let column = |at: usize| at - source[..at].rfind('\n').map_or(0, |i| i + 1);
        let next = |at: usize| {
            let rest = source.get(at..)?;
            let line = rest.split('\n').next().unwrap_or(rest).trim_end();
            let line = Line { text: line, at };
            let is_plain =
                |l: &Line<'_>| l.text.starts_with("--") && super::long_comment(l.text).is_none();
            Some(line).filter(is_plain)
        };
        let rest = source.get(end..)?;
        let skipped = |c: char| matches!(c, ' ' | '\t' | ',' | ';' | '\r');
        let at = end + rest.len() - rest.trim_start_matches(skipped).len();
        let mut lines = Vec::new();
        let mut now = next(at);
        while let Some(line) = now {
            lines.push(line.cut(dashes(line.text)).trimmed());
            now = source[line.at..].find('\n').and_then(|i| {
                let start = line.at + i + 1;
                let rest = &source[start..];
                let at = start + rest.len() - rest.trim_start_matches([' ', '\t']).len();
                next(at).filter(|_| column(at) == column(line.at))
            });
        }
        let mut ty = None;
        let first = lines.first_mut()?;
        // Before a colon, if it is no text.
        if let Some((before, _)) = first.text.split_once(':')
            && !before.is_empty()
            && end_of_type(before) == before.len()
        {
            ty = Some(shown_type(before));
            *first = first.cut(before.len() + 1).trimmed();
        }
        lines.retain(|l| !l.is_blank());
        Some(Self {
            name: String::new(),
            at,
            ty,
            docs: text_of("", &lines),
        })
    }

    /// What it says of a field.
    pub fn of_field(self) -> Annotations {
        Annotations {
            at: self.at,
            ty: self.ty,
            docs: self.docs,
            ..Annotations::default()
        }
    }
}

/// Adds the `notes` on the parameters of a function to what is `said` of it.
pub(crate) fn add_notes(said: &mut Annotations, notes: Vec<Note>) {
    for (i, note) in notes.into_iter().enumerate() {
        said.params.push(Param {
            ty: note.ty,
            ..param(&note.name, false, None)
        });
        said.params_at.push(note.at);
        if note.docs.text.is_empty() {
            continue;
        }
        if i == 0 {
            said.docs.paragraph();
        } else {
            said.docs.add("\n");
        }
        said.docs.add(&format!("@param {} ", note.name));
        said.docs.append(note.docs);
    }
}

/// What `comment`, of `source`, says.
pub(crate) fn read(comment: &LuaComment, source: &str) -> Comment {
    let (mut head, tags) = tagged(lines(comment, source));
    if tags.iter().any(|tag| UNREAD.contains(&tag.name)) {
        return Comment::default();
    }
    let section = tags.iter().find(|t| matches!(t.name, "section" | "type"));
    let section = section.map(|tag| (tag.name == "type", word(tag.own.text)));
    let mut title = String::new();
    match section {
        Some((_, "end")) => {
            return Comment {
                section: Some(Section::End),
                ..Comment::default()
            };
        }
        Some((false, _)) => {
            let (first, rest) = first_sentence(&head);
            title = title_of(&first);
            head = rest;
        }
        _ => {}
    }
    let module = module_tag(&tags);
    let (function, name) = named(&tags);
    let mut said = Annotations {
        at: range_of(comment.syntax()).0,
        place: place(&tags),
        is_function: function == Some(true),
        name: name.filter(|_| section.is_none() && module.is_none()),
        ..Annotations::default()
    };
    // Those of a table are its fields.
    let is_table = function == Some(false);
    let mut body = DocText::default();
    add_references(&mut body, &dedent(&head), "");
    let mut texts: Vec<DocText> = Vec::new();
    let mut examples: Vec<DocText> = Vec::new();
    let mut returned: Vec<Value> = Vec::new();
    // Where the text of what is returned goes.
    let mut returns_at = None;
    for tag in &tags {
        let mut add = |start: &str, own: Line<'_>| {
            texts.push(text_of(start, &tag.text(own)));
        };
        match tag.name {
            "field" | "tfield" => said.fields.extend(field(tag)),
            "param" | "tparam" if is_table => said.fields.extend(field(tag)),
            "param" | "tparam" | "string" | "number" | "int" | "bool" | "func" | "tab"
            | "thread" => {
                let (ty, own) = tag.typed();
                let ty = ty.map(shown_type);
                let end = own.text.find(char::is_whitespace);
                let end = end.unwrap_or(own.text.len());
                let name = &own.text[..end];
                if name.is_empty() {
                    continue;
                }
                let own = own.cut(end).trimmed();
                let is_field = name != "..." && name.contains('.');
                if is_field {
                    add(&field_start(name, ty.as_deref(), tag), own);
                    continue;
                }
                let is_optional = tag.is_optional() && tag.default().is_none();
                said.params.push(Param {
                    ty,
                    default: tag.default().map(str::to_owned),
                    ..param(name, is_optional, None)
                });
                said.params_at.push(tag.at + 1);
                if !tag.text(own).is_empty() {
                    add(&format!("@param {name} "), own);
                }
            }
            "return" | "treturn" => {
                returns_at.get_or_insert(texts.len());
                let (ty, own) = tag.typed();
                let mut value = Value {
                    group: tag.group().unwrap_or(1),
                    ty: ty.map(shown_type),
                    text: tag.text(own),
                };
                // `@return[2] nil`
                if value.ty.is_none() && matches!(value.text[..], [Line { text: "nil", .. }]) {
                    value.ty = Some("nil".to_owned());
                    value.text.clear();
                }
                returned.push(value);
            }
            "error" => {
                returns_at.get_or_insert(texts.len());
                let last = returned.iter().map(|v| v.group).max().unwrap_or(1);
                let group = tag.group().unwrap_or(last.saturating_add(1));
                let value = |ty: &str, text| Value {
                    group,
                    ty: Some(ty.to_owned()),
                    text,
                };
                returned.push(value("nil", Vec::new()));
                returned.push(value("string", tag.text(tag.own)));
            }
            "raise" => add(&untyped("@throws ", &tag.text(tag.own)), tag.own),
            "see" => add("@see ", tag.own),
            "release" => add("@Release ", tag.own),
            "fixme" => add("@Fixme ", tag.own),
            "warning" => add("@Warning ", tag.own),
            "usage" => examples.push(usage(tag)),
            "summary" | "description" => {
                body.paragraph();
                add_references(&mut body, &tag.text(tag.own), "");
            }
            "within" => {
                said.within = Some(tag.own.text.trim().to_owned()).filter(|n| !n.is_empty());
            }
            "constructor" | "static" => said.is_static = true,
            "local" | "private" | "lfunction" => said.visibility = Some(Visibility::Private),
            // Of what the comment is, or for LDoc alone.
            "module" | "script" | "classmod" | "submodule" | "function" | "table" | "section"
            | "type" | "annotation" | "class" | "name" | "classmethod" | "export" | "alias"
            | "pragma" | "set" | "charset" | "include" | "comment" => {}
            other => add(&format!("@{other} "), tag.own),
        }
    }
    let mut groups: Vec<usize> = returned.iter().map(|v| v.group).collect();
    groups.sort_unstable();
    groups.dedup();
    let groups: Vec<Vec<&Value>> = groups
        .iter()
        .map(|group| returned.iter().filter(|v| v.group == *group).collect())
        .collect();
    let mut types = groups.iter().map(|group| types_of(group));
    said.returns = types.next().unwrap_or_default();
    said.or_returns = types.filter(|types| !types.is_empty()).collect();
    if let Some(at) = returns_at
        && returned.iter().any(|v| !v.text.is_empty())
    {
        texts.insert(at, returns_text(&groups));
    }
    texts.extend(examples);
    for (i, text) in texts.into_iter().enumerate() {
        if i == 0 {
            body.paragraph();
        } else {
            body.add("\n");
        }
        body.append(text);
    }
    said.docs = body;
    let section = match section {
        // It ends the one before all the same.
        Some((_, "")) => {
            said = Annotations::default();
            Some(Section::End)
        }
        Some((false, name)) => Some(Section::Group {
            name: name.to_owned(),
            title,
            docs: std::mem::take(&mut said).docs,
        }),
        Some((true, name)) => {
            said.declares = Declares::Class(name.to_owned());
            Some(Section::Type)
        }
        None => None,
    };
    Comment {
        said: Some(said).filter(|s| !s.is_empty()).into_iter().collect(),
        section,
        module,
        ..Comment::default()
    }
}

/// What the tag of a field of a parameter becomes: `@param {ty} [a.b=2] `.
fn field_start(name: &str, ty: Option<&str>, tag: &Tag<'_>) -> String {
    let ty = ty.map(|ty| format!("{{{ty}}} ")).unwrap_or_default();
    let name = match tag.default() {
        Some(default) => format!("[{name}={default}]"),
        None if tag.is_optional() => format!("[{name}]"),
        None => name.to_owned(),
    };
    format!("@param {ty}{name} ")
}

/// The types of the values of `group`, or none if none of them has one.
fn types_of(group: &[&Value<'_>]) -> Vec<String> {
    if group.iter().all(|v| v.ty.is_none()) {
        return Vec::new();
    }
    let ty = |v: &&Value| v.ty.clone().unwrap_or_else(|| "any".to_owned());
    group.iter().map(ty).collect()
}

/// What is said of the values returned: one of `groups`, each all that is
/// returned at once.
fn returns_text(groups: &[Vec<&Value<'_>>]) -> DocText {
    let mut docs = DocText::default();
    docs.add("@returns");
    let add = |docs: &mut DocText, value: &Value, indent: &str| match &value.ty {
        Some(ty) if value.text.is_empty() => docs.add(&format!("``{ty}``")),
        None if value.text.is_empty() => docs.add("``any``"),
        _ => add_references(docs, &value.text, indent),
    };
    match groups {
        [group] if group.len() == 1 => {
            docs.add(&untyped(" ", &group[0].text));
            add(&mut docs, group[0], "");
        }
        [group] => {
            for value in group {
                docs.add("\n- ");
                add(&mut docs, value, "  ");
            }
        }
        _ => {
            for (i, group) in groups.iter().enumerate() {
                let or = if i == 0 { "" } else { "or" };
                docs.add("\n- ");
                docs.add(or);
                if let [value] = group[..] {
                    docs.add(if i == 0 { "" } else { " " });
                    add(&mut docs, value, "  ");
                    continue;
                }
                docs.add(if i == 0 { "all of:" } else { ":" });
                for value in group {
                    docs.add("\n  - ");
                    add(&mut docs, value, "    ");
                }
            }
        }
    }
    docs
}

/// `start` for `lines`, whose first brace would be of a type after it.
fn untyped(start: &str, lines: &[Line<'_>]) -> String {
    let has_brace = lines.first().is_some_and(|l| l.text.starts_with('{'));
    format!("{start}{}", if has_brace { "\\" } else { "" })
}

/// `start` and the text `lines` after it.
fn text_of(start: &str, lines: &[Line<'_>]) -> DocText {
    let mut docs = DocText::default();
    docs.add(if lines.is_empty() {
        start.trim_end()
    } else {
        start
    });
    add_references(&mut docs, lines, "");
    docs
}

/// The example `tag` gives: code, unless it has fences of its own.
fn usage(tag: &Tag<'_>) -> DocText {
    let lines = tag.text(tag.own);
    if lines.iter().any(|l| opened_fence(l.text.trim()).is_some()) {
        // The text on the tag's line would be a title.
        let is_first = opened_fence(lines[0].text.trim()).is_some();
        return text_of(if is_first { "@example\n" } else { "@example " }, &lines);
    }
    let mut docs = DocText::default();
    docs.add("@example\n```lua\n");
    for line in &lines {
        docs.copy(line.text, line.at);
        docs.add("\n");
    }
    docs.add("```");
    docs
}

/// Adds `lines`, those after the first indented by `indent`, with
/// `@{name|text}` as references.
fn add_references(docs: &mut DocText, lines: &[Line<'_>], indent: &str) {
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            docs.add("\n");
            if !line.is_blank() {
                docs.add(indent);
            }
        }
        let mut line = *line;
        while let Some(start) = line.text.find("@{") {
            let Some(len) = line.text[start..].find('}') else {
                break;
            };
            docs.copy(&line.text[..start], line.at);
            let original = &line.text[start..=start + len];
            let inner = &original[2..len];
            let at = line.at + start;
            if let Some(name) = inner.strip_prefix('\\') {
                docs.add("@{");
                docs.copy(name, at + 3);
                docs.add("}");
            } else if inner.split('|').next().is_none_or(|t| t.trim().is_empty()) {
                docs.copy(original, at);
            } else {
                let (target, title) = match inner.split_once('|') {
                    Some((target, title)) => (target, Some(title.trim().to_owned())),
                    None => (inner, None),
                };
                let node = DocNode::Role {
                    domain: "lua".to_owned(),
                    role: "obj".to_owned(),
                    target: target.trim().to_owned(),
                    title: title.filter(|t| !t.is_empty()),
                };
                docs.reference(node, original, at);
            }
            line = line.cut(start + len + 1);
        }
        docs.add_line(line);
    }
}

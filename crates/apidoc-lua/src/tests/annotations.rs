//! What a comment says: its text as the `jsdoc` style writes it, where
//! that comes from, and the facts of its annotations.

use emmylua_parser::{LuaAstNode, LuaComment, LuaParser, ParserConfig};
use lsdocs_apidoc::marks::plain;
use lsdocs_apidoc::{DocNode, Param, ParamKind, Signature, Visibility, placeholder};

use crate::annotations::{Annotations, Declares, read};

/// What the comments of `source` say.
fn all(source: &str) -> Vec<Annotations> {
    let tree = LuaParser::parse(source, ParserConfig::default());
    let root = tree.get_red_root();
    let comments = root.descendants().filter_map(LuaComment::cast);
    let said = comments.flat_map(|c| read(&c, source).said);
    said.map(without_marks).collect()
}

/// `said` without the marks of the names of types.
fn without_marks(mut said: Annotations) -> Annotations {
    let clean = |text: &mut String| *text = plain(text);
    let clean_signature = |signature: &mut Signature| {
        signature.generics.iter_mut().for_each(clean);
        signature.returns.iter_mut().for_each(clean);
        let types = signature.params.iter_mut().flat_map(|p| &mut p.ty);
        types.for_each(clean);
    };
    let types = said.params.iter_mut().flat_map(|p| &mut p.ty);
    types.chain(&mut said.ty).for_each(clean);
    said.returns.iter_mut().for_each(clean);
    said.generics.iter_mut().for_each(clean);
    said.bases.iter_mut().for_each(clean);
    said.fields.iter_mut().for_each(|f| clean(&mut f.ty));
    said.overloads.iter_mut().for_each(clean_signature);
    said
}

fn one(source: &str) -> Annotations {
    let mut all = all(source);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn text(source: &str) -> String {
    one(source).docs.text
}

fn shown(params: &[Param]) -> Vec<String> {
    let shown = |p: &Param| match &p.ty {
        Some(ty) => format!("{}: {ty}", p.name),
        None => p.name.clone(),
    };
    params.iter().map(shown).collect()
}

#[test]
fn text_is_kept() {
    assert_eq!(text("--- One.\n"), "One.");
    assert_eq!(text("---One.\n---Two.\n"), "One.\nTwo.");
    assert_eq!(
        text("--- A list:\n---\n--- - one\n---   more\n---\n---     code\n"),
        "A list:\n\n- one\n  more\n\n    code"
    );
    // Not doc comments, or rules.
    assert_eq!(all("-- Plain.\n--[[ Long.\n--- not this\n]]\n").len(), 0);
    assert_eq!(
        text("----------\n--- One.\n-- not me\n----------\n"),
        "One."
    );
    // Indented with the code.
    assert_eq!(text("do\n  --- One.\n  ---   Two.\nend"), "One.\n  Two.");
}

#[test]
fn parameters_are_facts_and_text() {
    let read = one(concat!(
        "--- Scales.\n",
        "---@param by T By how much.\n",
        "---@param opts? { a: string } # The options,\n",
        "---  and more.\n",
        "---@param plain string\n",
        "---@param ... any The rest.\n",
    ));
    assert_eq!(
        read.docs.text,
        "Scales.\n\n@param by By how much.\n@param opts The options,\nand more.\n\
         @param ... The rest."
    );
    assert_eq!(
        shown(&read.params),
        ["by: T", "opts?: { a: string }", "plain: string", "...: any"]
    );
    assert_eq!(read.params[3].kind, ParamKind::Variadic);
}

#[test]
fn returns_are_one_value_or_a_list() {
    let of = |source: &str| {
        let read = one(source);
        (read.returns.clone(), read.docs.text)
    };
    let types = |types: &[&str]| types.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        of("---@return string # a b\n"),
        (types(&["string"]), "@returns a b".into())
    );
    assert_eq!(
        of("---@return string\n"),
        (types(&["string"]), String::new())
    );
    assert_eq!(
        of("---@return Square scaled The scaled one.\n"),
        (
            types(&["Square"]),
            "@returns ``scaled``: The scaled one.".into()
        )
    );
    // Prose, though the first word is where a name would be.
    assert_eq!(of("---@return number The area.\n").1, "@returns The area.");
    assert_eq!(
        of(
            "---@return Square? scaled The new one,\n--- or none.\n---@return string? err\n\
            ---@return integer\n"
        ),
        (
            types(&["Square?", "string?", "integer"]),
            "@returns\n- ``scaled``: The new one,\n  or none.\n- ``err``\n- ``integer``".into()
        )
    );
    assert_eq!(of("---@return number x, number y Both.\n").0.len(), 2);
}

#[test]
fn text_after_tags_is_body() {
    assert_eq!(
        text(
            "---@param a string One\n--- two.\n---\n--- After.\n---@return string\n--- Not a value.\n"
        ),
        "After.\n\n@param a One\ntwo.\n@returns Not a value."
    );
    assert_eq!(text("---@async\n--- Body.\n---@nodiscard\n"), "Body.");
    assert_eq!(
        text("---@type integer How many.\n--- More.\n"),
        "How many.\nMore."
    );
    assert_eq!(
        text("---@diagnostic disable-next-line: x\n--- Body.\n"),
        "Body."
    );
}

#[test]
fn other_tags_are_as_written() {
    let source = "--- Body.\n---@usage foo()\n---   bar()\n---\n--- baz()\n---@group helpers\n\
                  ---@see Square.side and more\n---@deprecated Use `grow`.\n";
    assert_eq!(
        text(source),
        "Body.\n\n@usage foo()\n  bar()\n\nbaz()\n@group helpers\n\
         @see Square.side and more\n@deprecated Use `grow`."
    );
    assert_eq!(text("---@deprecated\n"), "@deprecated");
}

#[test]
fn flags() {
    let read = one("---@async\n---@nodiscard\n---@private\n---@version >5.2, JIT\n");
    assert_eq!(read.modifiers, ["async"]);
    assert_eq!(read.visibility, Some(Visibility::Private));
    assert!(read.extra.contains_key("nodiscard"));
    assert_eq!(read.version.as_deref(), Some(">5.2, JIT"));
    let of = |tag: &str| one(&format!("---@{tag}\n")).visibility;
    assert_eq!(of("protected"), Some(Visibility::Protected));
    assert_eq!(of("package"), Some(Visibility::Internal));
    assert_eq!(of("public"), Some(Visibility::Public));
}

#[test]
fn generics_and_overloads() {
    let read = one(concat!(
        "---@generic T: number, U\n",
        "---@param a T\n",
        "---@overload fun(a: string, b?: U, ...: any): string, integer?\n",
        "---@overload fun()\n",
    ));
    assert_eq!(read.generics, ["T: number", "U"]);
    assert_eq!(read.overloads.len(), 2);
    assert_eq!(
        shown(&read.overloads[0].params),
        ["a: string", "b?: U", "...: any"]
    );
    assert_eq!(
        read.overloads[0].returns.as_deref(),
        Some("(string, integer?)")
    );
    assert_eq!(read.overloads[1].returns, None);
}

#[test]
fn types_are_on_one_line() {
    let ty = |source: &str| one(source).ty.unwrap();
    assert_eq!(
        ty("---@type table<string,  Square[]>\n"),
        "table<string, Square[]>"
    );
    assert_eq!(
        ty("---@type fun(a: string,\n---  b: integer): \"x\" | nil\n"),
        "fun(a: string, b: integer): \"x\" | nil"
    );
}

#[test]
fn a_class() {
    let read = one(concat!(
        "--- A shape.\n",
        "---@class (exact) Square<T>: Shape, Other<T> And more.\n",
        "---\n",
        "--- Last.\n",
        "---@field side number Length.\n",
        "---@field private secret? string\n",
        "---@field [string] integer keyed\n",
        "---@field [\"a b\"] integer\n",
        "---@field on fun(x: number)\n",
        "---@operator add(Square): Square\n",
        "---@operator unm: Square\n",
        "---@operator call(string): boolean\n",
        "---@overload fun(side: number): Square\n",
        "---@group shapes\n",
    ));
    assert_eq!(read.declares, Declares::Class("Square".into()));
    assert_eq!(read.generics, ["T"]);
    assert_eq!(read.bases, ["Shape", "Other<T>"]);
    assert_eq!(
        read.docs.text,
        "A shape.\n\nAnd more.\n\nLast.\n\n@group shapes"
    );
    let fields: Vec<_> = read
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.ty.as_str(), f.docs.text.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("side", "number", "Length."),
            ("secret", "string", ""),
            ("[string]", "integer", "keyed"),
            ("[\"a b\"]", "integer", ""),
            ("on", "fun(x: number)", ""),
        ]
    );
    assert_eq!(read.fields[1].visibility, Some(Visibility::Private));
    let optional: Vec<_> = read.fields.iter().filter(|f| f.optional).collect();
    assert_eq!(optional.len(), 1);
    assert_eq!(optional[0].name, "secret");
    assert_eq!(
        read.operators,
        [
            "Square + Square: Square",
            "-Square: Square",
            "Square(string): boolean",
            "Square(side: number): Square"
        ]
    );
}

#[test]
fn lines_above_a_field_are_its_text() {
    let read = one(concat!(
        "---@class Opts\n",
        "--- The options.\n",
        "---\n",
        "--- How wide.\n",
        "---@field width number\n",
        "--- How high,\n",
        "--- in cells.\n",
        "---@field height number\n",
        "---@field deep number How deep,\n",
        "--- or not.\n",
        "---@field last number The last.\n",
        "--- Really.\n",
    ));
    assert_eq!(read.docs.text, "The options.");
    let texts: Vec<_> = read.fields.iter().map(|f| f.docs.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "How wide.",
            "How high,\nin cells.",
            "How deep,\nor not.",
            "The last.\nReally."
        ]
    );
}

#[test]
fn aliases_and_enums() {
    let read = one("--- A mode.\n---@alias Mode<T> \"r\" | T How.\n");
    assert_eq!(read.declares, Declares::Alias("Mode".into()));
    assert_eq!(read.ty.as_deref(), Some("\"r\" | T"));
    assert_eq!(read.generics, ["T"]);
    assert_eq!(read.docs.text, "A mode.\n\nHow.");
    let read = one("---@alias Mode\n---| \"r\" # Read.\n---| \"w\"\n--- More.\n");
    assert_eq!(read.ty.as_deref(), Some("\"r\" | \"w\""));
    assert_eq!(read.docs.text, "More.\n\n- ``\"r\"``: Read.\n- ``\"w\"``");
    // Without texts, the type says it all.
    assert_eq!(text("---@alias Mode\n---| \"r\"\n---| \"w\"\n"), "");
    // So do those of parameters and fields.
    let read = one("---@param how string\n---| \"r\" # Read.\n---| \"w\" # Write.\n--- More.\n");
    assert_eq!(
        read.docs.text,
        "@param how More.\n\n- ``\"r\"``: Read.\n- ``\"w\"``: Write."
    );
    assert_eq!(read.params[0].ty.as_deref(), Some("string | \"r\" | \"w\""));
    let read = one("---@return string mode\n---| \"a # b\" # Read.\n---|> \"w\"\n");
    assert_eq!(read.returns, ["string | \"a # b\" | \"w\""]);
    assert_eq!(
        read.docs.text,
        "@returns ``mode``\n\n- ``\"a # b\"``: Read.\n- ``\"w\"``"
    );
    let read = one("---@class A\n---@field how\n---| \"r\" # Read.\n---| \"w\"\n--- More.\n");
    assert_eq!(
        read.fields[0].docs.text,
        "More.\n\n- ``\"r\"``: Read.\n- ``\"w\"``"
    );
    let read = one("---@enum (key) Level\n");
    assert_eq!(read.declares, Declares::Enum("Level".into()));
    assert!(read.is_key);
}

#[test]
fn a_comment_may_declare_several() {
    let read = all(concat!(
        "--- First.\n---@alias A string\n--- Second.\n---@alias B number\n",
        "---@class C\n---@field x A\n",
    ));
    let said: Vec<_> = read
        .iter()
        .map(|r| (r.declares.clone(), r.docs.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (Declares::Alias("A".into()), "First."),
            (Declares::Alias("B".into()), "Second."),
            (Declares::Class("C".into()), ""),
        ]
    );
    assert_eq!(read[2].fields.len(), 1);
}

#[test]
fn links_are_references() {
    let source =
        "--- See [side](lua://Square.side), [x](https://x.y) and [`a`](lua://Square:grow).\n";
    let read = one(source);
    assert_eq!(
        read.docs.text,
        format!(
            "See {}, [x](https://x.y) and {}.",
            placeholder(0),
            placeholder(1)
        )
    );
    let role = |target: &str, title: &str| DocNode::Role {
        domain: "lua".into(),
        role: "obj".into(),
        target: target.into(),
        title: Some(title.into()),
    };
    assert_eq!(read.docs.nodes[0].node, role("Square.side", "side"));
    assert_eq!(read.docs.nodes[0].original, "[side](lua://Square.side)");
    assert_eq!(read.docs.nodes[1].node, role("Square:grow", "a"));
}

#[test]
fn positions_are_those_of_the_source() {
    let lines = [
        "--- One \u{e9}.",
        "---@param a string The first",
        "---  goes on, see [b](lua://b).",
        "---@return number # The *sum*.",
        "---@return string? err",
        "function f(a) end",
    ];
    for source in [lines.join("\n"), lines.join("\r\n")] {
        let read = one(&source);
        assert!(!read.docs.text.contains('\r'));
        let mut last = 0;
        let mut words = String::new();
        for span in &read.docs.map {
            let [from, to] = span.text.map(|n| n as usize);
            let [start, end] = span.source.map(|n| n as usize);
            assert!(from >= last);
            last = to;
            let (text, was) = (&read.docs.text[from..to], &source[start..end]);
            if text.starts_with('\u{E000}') {
                assert_eq!(was, "[b](lua://b)");
            } else {
                assert_eq!(text, was);
            }
            words.push_str(was);
        }
        for part in [
            "One \u{e9}.",
            "The first",
            "goes on, see ",
            "The *sum*.",
            "err",
        ] {
            assert!(words.contains(part), "{part} not in {words}");
        }
    }
}

//! The `lua` domain, and what pages of it show.

use lsdocs_apidoc_plugin::Vocabulary;
use lsdocs_parser_markdown::myst;
use lsdocs_plugin_sdk::Setup;
use lsdocs_plugin_sdk::doctree::{Node, plain_text};
use lsdocs_plugin_sdk::protocol::{InitializeParams, ProjectInfo};
use lsdocs_plugin_sdk::testing::{TestRun, context_with_parsers, run};

use super::*;
use crate::plugin;

pub(super) const SHAPES: &str = r#"--- Shapes.
--- See [scaling](lua://Square:scale).

--- A shape with four equal sides.
---@class Square: Shape
---@field side number Its length.
---@operator add(Square): Square
local Square = {}

--- Scales it.
---
--- ```lua
--- s:scale(2)
--- ```
---@param by number By how much.
---@return Square scaled The new one.
---@see Square.side
---@group sizes
function Square:scale(by) end

---@alias Mode
---| "r" # Read.
---| "w" # Write.

---@enum Level
local Level = { LOW = 1 }

local M = { Square = Square, Level = Level }

--- The area.
---@param s Square The square.
---@param mode string
---| "r" # Read.
---@return number area
---@return string? err
---@deprecated Use `s.side`.
function M.area(s, mode) end

M.PI = 3.14

return M
"#;

/// The directives and roles `plugin` declares.
fn declared_syntax(
    plugin: &lsdocs_plugin_sdk::Plugin,
    init: &Setup,
) -> lsdocs_plugin_sdk::protocol::Syntax {
    let defines = serde_json::to_value(plugin.capabilities_for(init).defines).unwrap();
    let syntax = json!({"directives": defines["directives"], "roles": defines["roles"]});
    serde_json::from_value(syntax).unwrap()
}

/// Runs the plugin with `settings` over `files` and the Markdown page
/// `page`.
pub(super) async fn build_with(files: &[(&str, &str)], settings: Value, page: &str) -> TestRun {
    let dir = project("p", files);
    let plugin = plugin();
    let init = Setup::with_settings(
        InitializeParams {
            project: ProjectInfo {
                root: Some(dir.to_string_lossy().into_owned()),
                ..ProjectInfo::default()
            },
            ..InitializeParams::default()
        },
        settings,
    );
    let declared = declared_syntax(&plugin, &init);
    let (doc, diagnostics) = myst::parse_with_syntax("page.md", page, &declared);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let parsers = vec![myst::plugin(), lsdocs_parser_rst::plugin()];
    let ctx = context_with_parsers(&plugin, &init, parsers);
    let out = run(&plugin, &ctx, vec![doc]).await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The same with `SHAPES`, as the module `shapes`.
async fn build(page: &str) -> TestRun {
    let settings = json!({"paths": ["src"]});
    build_with(&[("src/shapes.lua", SHAPES)], settings, page).await
}

/// What is wrong on any page, or with the project.
pub(super) fn wrong(out: &TestRun) -> Vec<String> {
    let of_pages = out.documents.iter().flat_map(|(_, found)| found);
    let all = of_pages.chain(&out.project_diagnostics);
    all.map(|d| d.message.clone()).collect()
}

fn links(out: &TestRun) -> Vec<String> {
    let links = out.documents[0].0.descendants();
    let links = links.filter_map(|n| match n {
        Node::Link(l) => Some(format!("{} -> {}", plain_text(&l.children), l.url)),
        _ => None,
    });
    links.collect()
}

fn text(out: &TestRun) -> String {
    plain_text(&out.documents[0].0.children)
}

/// All of the first page, with the signatures.
pub(super) fn whole(out: &TestRun) -> String {
    let page = serde_json::to_string_pretty(&out.documents[0].0).unwrap();
    page.replace("\\\"", "\"")
}

/// The names and kinds of the items on the pages, but not other names
/// modules have for them.
fn targets(out: &TestRun) -> Vec<String> {
    let entries = out.entries("link-targets").into_iter();
    let of = |value: &Value, key: &str| value[key].as_str().unwrap().to_owned();
    let entries = entries.map(|e| format!("{} {}", of(&e.value, "kind"), of(&e.value, "name")));
    let is_other = |name: &String| name.contains("shapes.Square") || name.contains("shapes.Level");
    entries.filter(|name| !is_other(name)).collect()
}

#[test]
fn the_domain() {
    let Vocabulary {
        constructs,
        scope_directive,
        roles,
        aliases,
        ..
    } = Lua.vocabulary();
    let names: Vec<_> = constructs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "module", "class", "function", "method", "field", "variable", "alias", "enum"
        ]
    );
    assert_eq!(scope_directive.as_deref(), Some("current-module"));
    let roles: Vec<_> = roles.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        roles,
        [
            "func", "meth", "class", "field", "data", "alias", "enum", "type", "mod", "obj"
        ]
    );
    assert!(aliases.is_empty());
}

#[tokio::test]
async fn a_module_is_placed_with_all_in_it() {
    let out = build("# Shapes\n\n:::{lua:auto-module} shapes\n:with-summary:\n:::\n").await;
    assert_eq!(wrong(&out), [""; 0]);
    assert_eq!(
        targets(&out),
        [
            "module shapes",
            "class Square",
            "field Square.side",
            "method Square.scale",
            "alias Mode",
            "enum Level",
            "field Level.LOW",
            "function shapes.area",
            "variable shapes.PI",
        ]
    );
    let text = text(&out);
    for part in [
        "Shapes.",
        "Its length.",
        "Scales it.",
        "By how much.",
        "The new one.",
        "Operators",
        "Square + Square: Square",
        "Use s.side.",
        "Read.",
    ] {
        assert!(text.contains(part), "no {part} in {text}");
    }
    let page = whole(&out);
    for part in [
        "shapes.area(s: Square, mode: string | \"r\"): (number, string?)",
        "class Square: Shape",
        "LOW = 1",
        "shapes.PI = 3.14",
    ] {
        assert!(page.contains(part), "no {part} in {page}");
    }
    for part in ["@", "lua://", "group"] {
        assert!(!text.contains(part), "{part} in {text}");
    }
    let links = links(&out);
    for link in [
        "scaling -> #lua.Square.scale",
        "Square.side -> #lua.Square.side",
    ] {
        assert!(links.iter().any(|l| l == link), "no {link} in {links:?}");
    }
}

#[tokio::test]
async fn roles_find_what_they_say() {
    let page = "{lua:func}`shapes.area` {lua:func}`Square:scale` {lua:func}`Square` \
                {lua:meth}`Square:scale` {lua:meth}`Square.scale` {lua:class}`Square` \
                {lua:field}`Square.side` {lua:field}`Level.LOW` {lua:data}`shapes.PI` \
                {lua:alias}`Mode` {lua:enum}`Level` {lua:type}`Square` {lua:type}`Mode` \
                {lua:type}`Level` {lua:mod}`shapes` {lua:obj}`Square:scale` {lua:obj}`area`\n\n\
                :::{lua:auto-module} shapes\n:::\n";
    let page = format!("```{{lua:current-module}} shapes\n```\n\n{page}");
    let out = build(&page).await;
    assert_eq!(wrong(&out), [""; 0]);
    let to: Vec<String> = links(&out)
        .iter()
        .take(17)
        .map(|l| l.split_once(" -> #lua.").unwrap().1.to_owned())
        .collect();
    assert_eq!(
        to,
        [
            "shapes.area",
            "Square.scale",
            "Square",
            "Square.scale",
            "Square.scale",
            "Square",
            "Square.side",
            "Level.LOW",
            "shapes.PI",
            "Mode",
            "Level",
            "Square",
            "Mode",
            "Level",
            "shapes",
            "Square.scale",
            "shapes.area",
        ]
    );
}

#[tokio::test]
async fn each_is_placed_by_its_directive() {
    let page = "```{lua:auto-class} Square\n:no-members:\n```\n\n\
                ```{lua:auto-method} Square:scale\n```\n\n```{lua:auto-field} Square.side\n```\n\n\
                ```{lua:auto-function} shapes.area\n```\n\n```{lua:auto-variable} shapes.PI\n```\n\n\
                ```{lua:auto-alias} Mode\n```\n\n```{lua:auto-enum} Level\n:no-members:\n```\n\n\
                ```{lua:auto-field} Level.LOW\n```\n";
    let out = build(page).await;
    assert_eq!(wrong(&out), [""; 0]);
    assert_eq!(targets(&out).len(), 8, "{:?}", targets(&out));
    let out = build("```{lua:auto-group} sizes\n```\n").await;
    assert_eq!(wrong(&out), [""; 0]);
    assert_eq!(targets(&out), ["method Square.scale"]);
}

/// `shapes.Square` is what a user of the module writes.
#[tokio::test]
async fn a_class_a_module_holds_has_two_names() {
    let page = "{lua:class}`shapes.Square` {lua:func}`shapes.Square:scale`\n\n\
                :::{lua:auto-module} shapes\n:::\n";
    let out = build(page).await;
    assert_eq!(wrong(&out), [""; 0]);
    let to = links(&out)[..2].to_vec();
    assert!(to[0].ends_with(" -> #lua.Square"), "{to:?}");
    assert!(to[1].ends_with(" -> #lua.Square.scale"), "{to:?}");
    // It is shown once, and the other name says of what it is one.
    assert_eq!(text(&out).matches("four equal sides").count(), 1);
    assert!(whole(&out).contains("shapes.Square = Square"));
    // So it is through another file.
    let files = [
        (
            "src/a/init.lua",
            "local M = {}\nM.B = require(\"a.b\")\nM.c = require \"a.c\"\nreturn M\n",
        ),
        (
            "src/a/b.lua",
            "---@class B\nlocal B = {}\nfunction B.f() end\nreturn B\n",
        ),
        ("src/a/c.lua", "return {}\n"),
    ];
    let page = "{lua:class}`a.B` {lua:func}`a.B.f`\n\n:::{lua:auto-module} a\n:::\n\n\
                :::{lua:auto-module} a.b\n:::\n";
    let out = build_with(&files, json!({"paths": ["src"]}), page).await;
    assert_eq!(wrong(&out), [""; 0]);
    let to = links(&out)[..2].to_vec();
    assert!(to[0].ends_with(" -> #lua.B"), "{to:?}");
    assert!(to[1].ends_with(" -> #lua.B.f"), "{to:?}");
}

#[test]
fn signatures_written_by_hand() {
    let constructs = Lua.vocabulary().constructs;
    let of = |construct: &str, text: &str| {
        let construct = constructs.iter().find(|c| c.name == construct).unwrap();
        let item = Lua.describe(construct, text, &[]).unwrap();
        (signature(&item), item.path.join(" "))
    };
    for (construct, text, path) in [
        (
            "function",
            "shapes.area(s: Square, scale?: number): number",
            "shapes area",
        ),
        (
            "function",
            "async f<T: table>(g: fun(x: T): (string, T), ...: any)",
            "f",
        ),
        ("function", "f(): (number, string?)", "f"),
        ("method", "Square:scale(by: number): Square", "Square scale"),
        ("class", "class Square<T>: Shape, Other<T, U>", "Square"),
        ("alias", "alias Mode = \"r\" | \"w\"", "Mode"),
        ("alias", "alias F<T> = fun(x: T): { a: string }", "F"),
        ("enum", "enum Level", "Level"),
        ("field", "Square.side?: number = 1", "Square side"),
        ("field", "Square[string]: integer", "Square [string]"),
        ("variable", "shapes.PI = 3.14", "shapes PI"),
    ] {
        assert_eq!(of(construct, text), (text.to_owned(), path.to_owned()));
    }
    assert_eq!(
        of("method", "async Square:scale(by)").0,
        "async Square:scale(by)"
    );
    assert_eq!(of("field", "side:number").0, "side: number");
    // The word for what it is may be left out.
    assert_eq!(of("class", "Square: Shape").0, "class Square: Shape");
    assert_eq!(of("alias", "Mode = string").0, "alias Mode = string");
    assert_eq!(of("enum", "Level").0, "enum Level");
}

#[tokio::test]
async fn items_described_by_hand() {
    let page = "```{lua:class} Circle: Shape\nRound.\n```\n\n\
                ```{lua:method} Circle:grow(by: number): Circle\nGrows it.\n```\n\n\
                {lua:meth}`Circle:grow` {lua:class}`Circle`\n";
    let out = build(page).await;
    assert_eq!(wrong(&out), [""; 0]);
    let text = whole(&out);
    assert!(text.contains("Circle:grow(by: number): Circle"), "{text}");
    let links = links(&out);
    assert!(
        links.iter().any(|l| l.ends_with(" -> #lua.Circle.grow")),
        "{links:?}"
    );
}

#[tokio::test]
async fn generates_pages() {
    let files = [
        ("src/shapes.lua", SHAPES),
        ("src/shapes/util.lua", "return {}\n"),
    ];
    for (split, markup, expected) in [
        ("module", "md", vec![]),
        ("class", "rst", vec!["Square"]),
        ("item", "md", vec!["Square", "Mode", "Level", "area", "PI"]),
    ] {
        let settings = json!({
            "paths": ["src"],
            "pages": {"root": "api", "split": split, "markup": markup},
        });
        let out = build_with(&files, settings, "{lua:obj}`Square:scale`\n").await;
        assert_eq!(wrong(&out), [""; 0], "{split}");
        let sources: Vec<_> = out
            .documents
            .iter()
            .map(|(d, _)| d.source.as_str())
            .collect();
        for page in &expected {
            let end = format!("/{page}.{markup}");
            assert!(
                sources.iter().any(|s| s.ends_with(&end)),
                "no {end} in {sources:?}"
            );
        }
        assert!(
            links(&out)[0].ends_with("#lua.Square.scale"),
            "{:?}",
            links(&out)
        );
        let mut targets = targets(&out);
        let all = targets.len();
        targets.sort();
        targets.dedup();
        assert_eq!(targets.len(), all, "{split}: {targets:?}");
    }
}

#[tokio::test]
async fn findings_are_at_the_comment() {
    let source = "local M = {}\n--- One.\n---@param x number See:\n--- ```{lua:auto-class} Nope\n--- ```\n\
                  function M.f(x) end\nreturn M\n";
    let page = "```{lua:auto-module} m\n```\n";
    let out = build_with(&[("src/m.lua", source)], json!({"paths": ["src"]}), page).await;
    let all: Vec<_> = out.documents[0]
        .1
        .iter()
        .chain(&out.project_diagnostics)
        .collect();
    assert_eq!(all.len(), 1, "{all:?}");
    let shown = format!("{:?}", all[0]);
    assert!(shown.contains("Nope") && shown.contains("m.lua"), "{shown}");
}

#[tokio::test]
async fn names_taken_from_other_modules_are_found() {
    let files = [
        (
            "src/geo/init.lua",
            "local impl, round = require(\"geo._impl\"), require(\"geo.round\")\n\
             return { area = impl.area, carea = round.carea }\n",
        ),
        (
            "src/geo/_impl.lua",
            "local M = {}\n--- The area.\nfunction M.area(x) end\nreturn M\n",
        ),
        (
            "src/geo/round.lua",
            "local M = {}\n--- Of a circle.\nfunction M.carea(r) end\nreturn M\n",
        ),
    ];
    let page = "{lua:func}`geo.area` {lua:func}`geo.carea`\n\n:::{lua:auto-module} geo\n:::\n\n\
                :::{lua:auto-module} geo.round\n:::\n";
    let out = build_with(&files, json!({"paths": ["src"]}), page).await;
    assert_eq!(wrong(&out), [""; 0]);
    let to = links(&out)[..2].to_vec();
    assert!(to[0].ends_with(" -> #lua.geo.area"), "{to:?}");
    assert!(to[1].ends_with(" -> #lua.geo.round.carea"), "{to:?}");
}

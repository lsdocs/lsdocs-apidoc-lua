//! Ways to write Lua in which documentation was once lost.

use super::*;

fn docs(items: &[Item], path: &str) -> String {
    find(items, path).docs.clone().unwrap_or_default()
}

#[test]
fn a_type_over_other_code() {
    let items = module(
        "---@alias Mode \"r\"|\"w\"\nlocal M = {}\n--- F.\nfunction M.f() end\n\
         ---@alias Cb fun()\nfunction M.on() end\n---@class Loc\n---@field a number\nreturn M\n",
    );
    assert_eq!(
        signatures(&items),
        [
            "alias Mode = \"r\"|\"w\"",
            "m.f()",
            "alias Cb = fun()",
            "m.on()",
            "class Loc",
            "Loc.a: number",
        ]
    );
    // That of a table written there is its own.
    let items = module("---@class A\nreturn { x = 1 }\n");
    assert_eq!(signatures(&items), ["class A", "A.x = 1"]);
}

#[test]
fn a_type_and_a_function_in_one_comment() {
    let items = module(
        "local M = {}\n--- Options.\n---@class Opts\n---@field x number The x.\n\
         ---@param opts Opts The options.\n---@return boolean\nfunction M.setup(opts) end\n\
         ---@alias Cb fun()\n--- Registers.\n---@param cb Cb\nfunction M.on(cb) end\nreturn M\n",
    );
    assert_eq!(
        signatures(&items),
        [
            "class Opts",
            "Opts.x: number",
            "m.setup(opts: Opts): boolean",
            "alias Cb = fun()",
            "m.on(cb: Cb)",
        ]
    );
    assert_eq!(docs(&items, "Opts"), "Options.");
    assert_eq!(docs(&items, "m.setup"), "@param opts The options.");
    assert_eq!(docs(&items, "Cb"), "");
    assert_eq!(docs(&items, "m.on"), "Registers.");
}

#[test]
fn a_type_named_as_its_module() {
    let items = module("--- Levels.\n---@enum m\nlocal L = { A = 1 }\nreturn L\n");
    assert_eq!(signatures(&items), ["enum m", "A = 1"]);
    let items = module("---@alias m string\nreturn {}\n");
    assert_eq!(signatures(&items), ["alias m = string"]);
}

#[test]
fn code_that_is_not_closed() {
    let start = "local M = {}\n--- One.\nfunction M.one() end\n";
    let end = "--- Two.\nfunction M.two() end\nreturn M\n";
    for broken in ["function M.bad()\n  if x then\nend\n", "function M.bad()\n"] {
        let (items, problems) = extract(&[("src/m.lua", &format!("{start}{broken}{end}"))]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(names(&items), ["m", "m.one", "m.bad", "m.two"], "{broken}");
    }
    // What is after these is not code to the parser.
    for broken in ["M.t = {\n", "M.s = \"abc\n", "M.\n", "x = [[\n"] {
        let (items, problems) = extract(&[("src/m.lua", &format!("{start}{broken}{end}"))]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(docs(&items, "m.one"), "One.", "{broken}");
    }
    // Without a mistake, a file that returns nothing has nothing.
    assert_eq!(names(&module(start)), ["m"]);
}

#[test]
fn a_class_in_two_files() {
    let of = |a: &str, b: &str| {
        let head = "---@class C\nlocal C = {}\n";
        let (a, b) = (format!("{head}{a}"), format!("{head}{b}"));
        extract(&[("src/a.lua", &a), ("src/b.lua", &b)]).0
    };
    let items = of(
        "---@private\nfunction C.hid() end\n",
        "--- Hid.\nfunction C.hid() end\n",
    );
    assert_eq!(find(&items, "C.hid").visibility, Visibility::Private);
    assert_eq!(docs(&items, "C.hid"), "Hid.");
    let field = "---@class C\n---@field x number\n---@field private y string\n\
                 ---@field f fun(a: string): number\n";
    let items = of(
        field,
        "--- The x.\nC.x = 1\n--- Y.\nC.y = \"a\"\nfunction C.f(a) end\n",
    );
    assert_eq!(signature(find(&items, "C.x")), "C.x: number = 1");
    assert_eq!(docs(&items, "C.x"), "The x.");
    assert_eq!(find(&items, "C.y").visibility, Visibility::Private);
    assert_eq!(signature(find(&items, "C.f")), "C.f(a: string): number");
    // One with overloads has its text in them.
    let full = "--- Full.\n---@overload fun(a: string)\nfunction C.f(a) end\n";
    for items in [
        of(full, "--- Other.\nfunction C.f(b) end\n"),
        of("function C.f(b) end\n", full),
    ] {
        let f = find(&items, "C.f");
        assert_eq!(f.overloads.len(), 2);
        assert_eq!(f.overloads[0].docs.as_deref(), Some("Full."));
    }
    let (items, _) = extract(&[
        ("src/a.lua", "--- A.\n---@class C\n---@operator add(C): C\n"),
        (
            "src/b.lua",
            "--- B.\n---@group g\n---@class C\n---@operator unm: C\n",
        ),
    ]);
    let class = find(&items, "C");
    assert_eq!(
        class.sections,
        [(
            "Operators".to_owned(),
            "- ``C + C: C``\n- ``-C: C``".to_owned()
        )]
    );
    assert_eq!(class.merged_docs, ["B.\n\n@group g"]);
}

#[test]
fn types_in_parentheses() {
    let items = module(
        "local M = {}\n---@param l (string|number)[] L.\n---@param g (fun(): string)|nil\n\
         ---@param q (\"a)\"|\"b\")?\n---@param t table<string, (A|B)[]>\n---@param s (string) S.\n\
         ---@return (string|number) Text.\n---@return (A|B)[]? rest\n\
         function M.f(l, g, q, t, s) end\nreturn M\n",
    );
    let f = find(&items, "m.f");
    let types = f.signature.as_ref().unwrap().params.iter();
    let types: Vec<_> = types.map(|p| p.ty.as_deref().unwrap()).collect();
    assert_eq!(types[0], "(string|number)[]");
    assert_eq!(types[1], "(fun(): string)|nil");
    assert_eq!(types[2], "(\"a)\"|\"b\")?");
    assert_eq!(types[3], "table<string, (A|B)[]>");
    assert_eq!(types[4], "string");
    let returns = f.signature.as_ref().unwrap().returns.clone().unwrap();
    assert!(returns.ends_with(", (A|B)[]?)"), "{returns}");
    assert_eq!(
        docs(&items, "m.f"),
        "@param l L.\n@param s S.\n@returns\n- Text.\n- ``rest``"
    );
}

#[test]
fn the_type_of_a_function() {
    let items = module(
        "local M = {}\n---@type fun(a: number, b?: string): string\nM.f = function(a, b) end\n\
         return M\n",
    );
    assert_eq!(signatures(&items), ["m.f(a: number, b?: string): string"]);
}

#[test]
fn what_is_said_where_a_class_is_held() {
    let items = module(
        "local M = {}\n---@class A\nlocal A = {}\n--- Held.\nM.A = A\n---@private\nM.B = A\n\
         return M\n",
    );
    assert_eq!(docs(&items, "m.A"), "Held.");
    assert_eq!(find(&items, "m.B").visibility, Visibility::Private);
}

#[test]
fn a_function_named_as_a_module() {
    let files = [
        (
            "src/m/init.lua",
            "local M = {}\n--- Rounds.\nfunction M.round(x) end\n--- The UI.\n\
             M.ui = require(\"m.ui\")\nreturn M\n",
        ),
        ("src/m/round.lua", "return {}\n"),
        ("src/m/ui.lua", "return {}\n"),
    ];
    let (items, _) = extract(&files);
    assert_eq!(names(&items), ["m", "m.round", "m.round", "m.ui"]);
    assert_eq!(docs(&items, "m.round"), "Rounds.");
    // The module says nothing itself.
    assert_eq!(docs(&items, "m.ui"), "The UI.");
    // Nor is a field of a class that is a module one more.
    let (items, _) = extract(&[
        (
            "src/u/init.lua",
            "---@class u\n---@field ui u.ui\nlocal U = {}\nreturn U\n",
        ),
        ("src/u/ui.lua", "return {}\n"),
    ]);
    assert_eq!(names(&items), ["u", "u.ui"]);
}

#[test]
fn a_field_named_as_its_class() {
    let items = module(
        "local M = {}\n---@class m.config\n---@field a number\n\n---@type m.config\n\
         M.config = { b = 1, f = function() end }\nreturn M\n",
    );
    assert_eq!(names(&items), ["m", "m.config", "m.config.a", "m.config.f"]);
    assert_eq!(find(&items, "m.config").kind, ItemKind::Class);
}

#[test]
fn a_version_is_code() {
    let items = module("local M = {}\n---@version >5.2\nfunction M.f() end\nreturn M\n");
    let version = ("Lua version".to_owned(), "``>5.2``".to_owned());
    assert_eq!(find(&items, "m.f").sections, [version]);
}

#[test]
fn blank_lines_in_code() {
    let items = module(
        "local M = {}\n---@param x number Example:\n--- ```lua\n--- a = 1\n---\n--- b = 2\n\
         --- ```\n---\n--- Body.\n---@return string Text.\nfunction M.f(x) end\nreturn M\n",
    );
    assert_eq!(
        docs(&items, "m.f"),
        "Body.\n\n@param x Example:\n```lua\na = 1\n\nb = 2\n```\n@returns Text."
    );
}

#[test]
fn values_after_a_text() {
    let items = module(
        "local M = {}\n---@param mode string The mode.\n---| \"r\" # Read.\n---| \"w\"\n\
         ---@return number n Text.\n---| 1\n---@param t string A table:\n--- | a | b |\n\
         function M.f(mode, t) end\nreturn M\n",
    );
    assert_eq!(
        signatures(&items),
        ["m.f(mode: string | \"r\" | \"w\", t: string): number | 1"]
    );
    assert_eq!(
        docs(&items, "m.f"),
        "@param mode The mode.\n\n- ``\"r\"``: Read.\n- ``\"w\"``\n@returns ``n``: Text.\n\
         @param t A table:\n| a | b |"
    );
}

#[test]
fn text_over_a_field_is_not_the_one_before() {
    let items = module(
        "--- C.\n---@class A\n---@field a number\n--- About b.\n---@field b number The b.\n",
    );
    assert_eq!(docs(&items, "A.a"), "");
    assert_eq!(docs(&items, "A.b"), "About b.\n\nThe b.");
}

#[test]
fn tables_only_used() {
    let items = module("local M = {}\nM.first = 1\nM.static.make = function() end\nreturn M\n");
    assert_eq!(names(&items), ["m", "m.first", "m.static", "m.static.make"]);
    let line = |path: &str| find(&items, path).location.as_ref().unwrap().line;
    assert_eq!(line("m.static"), Some(3));
}

#[test]
fn private_modules() {
    let (items, _) = extract(&[
        ("src/_int.lua", "return {}\n"),
        ("src/_meta.lua", "---@meta\n---@class A\n"),
    ]);
    assert_eq!(find(&items, "_int").visibility, Visibility::Private);
    // Written to be read, whatever the file is called.
    assert_eq!(find(&items, "_meta").visibility, Visibility::Public);
}

#[test]
fn tables_shared_by_tables() {
    let mut source = "local t0 = { f = function() end }\n".to_owned();
    for i in 1..60 {
        let last = i - 1;
        source += &format!("local t{i} = {{ a = t{last}, b = t{last} }}\n");
    }
    source += "return t59\n";
    assert_eq!(module(&source).len(), 1);
}

#[test]
fn deep_nesting() {
    let tables = format!("return {}{}\n", "{ a = ".repeat(2000), "}".repeat(2000));
    let joined = format!("return {{ a = 1{} }}\n", " .. 1".repeat(5000));
    for source in [tables, joined] {
        let (items, _) = extract(&[("src/m.lua", &source)]);
        assert_eq!(items.len(), 1);
    }
}

#[test]
fn small_ones() {
    let items = module(
        "local M = {}\n---@vararg string The rest.\nfunction M.f(...) end\n\
         ---@enum E\nM.E = { A = 1, name = function(x) end }\nreturn M\n",
    );
    assert_eq!(signature(find(&items, "m.f")), "m.f(...: string)");
    assert_eq!(docs(&items, "m.f"), "@param ... The rest.");
    assert_eq!(find(&items, "E.name").kind, ItemKind::Function);
    assert_eq!(signature(find(&items, "E.name")), "E.name(x)");
}

#[test]
fn a_class_that_is_a_module_held_by_another() {
    let ui = "---@class m.ui\n---@field a number The a.\nlocal U = {}\n--- Opens.\n\
              function U.open() end\nreturn U\n";
    let documented = format!("--- The UI.\n{ui}");
    for (parent, ui) in [
        ("local M = {}\nM.ui = require(\"m.ui\")\nreturn M\n", ui),
        ("return { ui = require(\"m.ui\") }\n", ui),
        ("local M = {}\nM.ui = {}\nreturn M\n", ui),
        (
            "---@class m\n---@field ui m.ui\nlocal M = {}\nreturn M\n",
            ui,
        ),
        (
            "local M = {}\nM.ui = require(\"m.ui\")\nreturn M\n",
            documented.as_str(),
        ),
    ] {
        let (items, _) = extract(&[("src/m/init.lua", parent), ("src/m/ui.lua", ui)]);
        let mut all = names(&items);
        all.sort();
        assert_eq!(all, ["m", "m.ui", "m.ui.a", "m.ui.open"], "{parent}");
        assert_eq!(find(&items, "m.ui").kind, ItemKind::Module);
        assert_eq!(docs(&items, "m.ui.open"), "Opens.");
    }
    // A function of its name does not take them.
    let parent = "local M = {}\nfunction M.ui() end\nreturn M\n";
    let (items, _) = extract(&[("src/m/init.lua", parent), ("src/m/ui.lua", ui)]);
    let function = items[0]
        .members
        .iter()
        .find(|m| m.kind == ItemKind::Function);
    assert!(function.unwrap().members.is_empty());
    // Nor does a variable of the type.
    let (items, _) = extract(&[
        (
            "src/a.lua",
            "local M = {}\n---@type a.cfg\nM.cfg = {}\nreturn M\n",
        ),
        ("src/b.lua", "---@class a.cfg\n---@field b number\n"),
        ("src/c.lua", "---@class a.cfg\n---@field c number\n"),
    ]);
    let all: Vec<_> = items.iter().flat_map(Item::walk).collect();
    let class = all.iter().find(|i| i.kind == ItemKind::Class).unwrap();
    assert_eq!(class.members.len(), 2);
}

#[test]
fn what_a_broken_file_returns() {
    let start = "local priv = { password = 1 }\nlocal M = {}\n--- One.\nfunction M.one() end\n";
    for broken in ["M.s = [[\n", "M.t = {\nfunction M.two() end\n"] {
        let (items, _) = extract(&[("src/m.lua", &format!("{start}{broken}return M\n"))]);
        assert_eq!(docs(&items, "m.one"), "One.", "{broken}");
        assert!(!names(&items).contains(&"m.password".to_owned()));
    }
    // Something else is returned.
    let source = "local H = {}\n--- Secret.\nfunction H.secret() end\nlocal = 1\n\
                  local function run() end\nreturn run\n";
    let (items, _) = extract(&[("src/m.lua", source)]);
    assert_eq!(names(&items), ["m"]);
    // Not written yet.
    let (items, _) = extract(&[("src/m.lua", &format!("{start}M.\n"))]);
    assert_eq!(names(&items), ["m", "m.one"]);
}

#[test]
fn files_in_private_directories() {
    let (items, _) = extract(&[
        ("src/_in/foo.lua", "return {}\n"),
        ("src/a/_p/b.lua", "return {}\n"),
    ]);
    let public = |i: &&Item| i.visibility == Visibility::Public;
    assert_eq!(items.iter().filter(public).count(), 0);
}

#[test]
fn tags_after_a_type_are_the_functions() {
    let of = |comment: &str| {
        let source = format!("local M = {{}}\n{comment}function M.f(cb, ...) end\nreturn M\n");
        module(&source)
    };
    let items = of("---@alias Cb fun()\n---@private\n---@param cb Cb\n");
    assert_eq!(find(&items, "Cb").visibility, Visibility::Public);
    assert_eq!(find(&items, "m.f").visibility, Visibility::Private);
    let items = of("---@alias Cb fun()\n--- Registers.\n---@overload fun(a: Cb)\n");
    assert_eq!(docs(&items, "Cb"), "");
    let f = find(&items, "m.f");
    assert_eq!(f.overloads.len(), 2);
    assert_eq!(f.overloads[0].docs.as_deref(), Some("Registers."));
    let items = of("---@alias Cb fun()\n--- Text.\n---@deprecated Use on.\n---@param cb Cb\n");
    assert_eq!(docs(&items, "Cb"), "");
    assert_eq!(docs(&items, "m.f"), "Text.\n\n@deprecated Use on.");
    let items = of(
        "---@class P\n---@field x number The x,\n--- in metres.\n---\n--- Sets up.\n\
         ---@overload fun(a: P)\n---@param cb P\n",
    );
    assert_eq!(find(&items, "P").sections, []);
    assert_eq!(docs(&items, "P.x"), "The x,\nin metres.");
    let f = find(&items, "m.f");
    assert_eq!(f.overloads[0].docs.as_deref(), Some("Sets up."));
    let items = of("---@class P\n---@vararg P\n");
    assert_eq!(signature(find(&items, "m.f")), "m.f(cb, ...: P)");
    // Of a class alone they are its own.
    let items = module("---@class P\n---@overload fun(): P\n---@deprecated No.\n");
    assert_eq!(find(&items, "P").sections.len(), 1);
    assert_eq!(docs(&items, "P"), "@deprecated No.");
}

#[test]
fn a_field_declared_again() {
    let items = module(
        "---@class Ev\n---@field on fun(self: Ev, n: \"a\", cb: fun()) On a.\n\
         ---@field on fun(self: Ev, n: \"b\", cb: fun(x: number)) On b.\n\
         ---@field n number One.\n---@field n string Two.\nlocal Ev = {}\n\
         function Ev:on(n, cb) end\n",
    );
    let on = find(&items, "Ev.on");
    assert_eq!(on.kind, ItemKind::Method);
    let shown: Vec<_> = on
        .overloads
        .iter()
        .map(|o| (signature(o), o.docs.as_deref().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Ev:on(n: \"a\", cb: fun())".to_owned(), "On a."),
            ("Ev:on(n: \"b\", cb: fun(x: number))".to_owned(), "On b."),
        ]
    );
    let n = find(&items, "Ev.n");
    assert_eq!(docs(&items, "Ev.n"), "One.");
    assert_eq!(n.merged_docs, ["Two."]);
}

#[test]
fn a_comment_before_a_key() {
    let items = module(
        "local M = {}\nM[ --[[key]] 1] = 2\nM[ -- c\n \"b\"] = M[ --[[x]] 2]\n\
         local t = { [ --[[y]] 3] = 1 }\n--- F.\nfunction M.f() end\nreturn M\n",
    );
    assert_eq!(docs(&items, "m.f"), "F.");
}

#[test]
fn a_private_field_that_is_a_module() {
    let (items, _) = extract(&[
        (
            "src/m/init.lua",
            "local M = {}\n--- Secret.\n---@private\nM.ui = require(\"m.ui\")\nreturn M\n",
        ),
        ("src/m/ui.lua", "return {}\n"),
    ]);
    assert_eq!(names(&items), ["m", "m.ui"]);
    assert_eq!(docs(&items, "m.ui"), "");
}

#[test]
fn values_after_more() {
    let items = module(
        "local M = {}\n---@param a string How,\n--- in short.\n---| \"r\" # Read.\n---| \"w\"\n\
         function M.f(a) end\n---@type string\n---| \"x\" # An x.\nM.v = nil\nreturn M\n",
    );
    assert_eq!(
        signatures(&items),
        ["m.f(a: string | \"r\" | \"w\")", "m.v: string | \"x\""]
    );
    assert_eq!(
        docs(&items, "m.f"),
        "@param a How,\nin short.\n\n- ``\"r\"``: Read.\n- ``\"w\"``"
    );
    assert_eq!(docs(&items, "m.v"), "- ``\"x\"``: An x.");
}

#[test]
fn what_is_no_fence() {
    let of = |text: &str| {
        let source =
            format!("local M = {{}}\n---@param x number A:\n{text}function M.f(x) end\nreturn M\n");
        docs(&module(&source), "m.f")
    };
    assert_eq!(
        of("--- ```code``` more\n---\n--- Body.\n"),
        "Body.\n\n@param x A:\n```code``` more"
    );
    assert_eq!(
        of("--- ````\n--- ```\n---\n--- in\n--- ````\n---\n--- Body.\n"),
        "Body.\n\n@param x A:\n````\n```\n\nin\n````"
    );
}

/// An overload of a method names `self`, which the colon says already.
#[test]
fn self_in_an_overload() {
    let items = module(
        "---@class A\nlocal A = {}\n---@param x string\n---@overload fun(self: A, n: integer)\n\
         ---@overload fun(n: boolean)\nfunction A:f(x) end\n\
         ---@overload fun(self: A, n: integer)\nfunction A.g(self) end\nreturn A\n",
    );
    let shown = |path: &str| {
        let of = |i: &Item| i.signature.iter().map(|s| s.params.len()).sum::<usize>();
        let item = find(&items, path);
        item.overloads.iter().map(of).collect::<Vec<_>>()
    };
    assert_eq!(shown("A.f"), [1, 1, 1]);
    assert_eq!(shown("A.g"), [1, 2]);
}

/// Files made by tools may be large.
#[test]
fn large_files() {
    use std::fmt::Write;
    let mut source = String::from("---@alias Ev\n");
    for i in 0..3000 {
        writeln!(source, "---| T{i} # t").unwrap();
    }
    let names: Vec<String> = (0..800).map(|i| format!("T{i}")).collect();
    writeln!(source, "\n---@alias U {}\n", names.join("|")).unwrap();
    for i in 0..3000 {
        writeln!(source, "---@class C{i}\n").unwrap();
    }
    let start = std::time::Instant::now();
    assert_eq!(module(&source)[0].members.len(), 3002);
    // Far less, but for busy machines.
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

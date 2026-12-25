//! What a module returns.

use super::*;

#[test]
fn what_is_assigned_to_the_returned_table() {
    let items = module(
        r#"--- Shapes.
local M = {}

--- The area.
---@param s Square The square.
---@param scale? number
---@return number
function M.area(s, scale) end

--- Grows it.
M.grow = function(s, ...) end

---@type number
M.PI = 3.14

M.name = "a b"
M.low = -1

function M:reset() end

local function helper() end
function global() end

return M
"#,
    );
    assert_eq!(items[0].docs.as_deref(), Some("Shapes."));
    assert_eq!(
        signatures(&items),
        [
            "m.area(s: Square, scale?: number): number",
            "m.grow(s, ...)",
            "m.PI: number = 3.14",
            "m.name = \"a b\"",
            "m.low = -1",
            "m:reset()",
        ]
    );
    let area = find(&items, "m.area");
    assert_eq!(area.kind, ItemKind::Function);
    assert_eq!(
        area.docs.as_deref(),
        Some("The area.\n\n@param s The square.")
    );
    assert_eq!(area.location.as_ref().unwrap().line, Some(8));
    assert_eq!(find(&items, "m.PI").kind, ItemKind::Variable);
    assert_eq!(find(&items, "m.reset").kind, ItemKind::Method);
}

#[test]
fn what_a_returned_constructor_holds() {
    let source = r#"
--- The area.
local function area(s) end

--- Not this one.
local hidden = 1

local later
--- Later.
later = function() end

return {
    area = area,
    later = later,
    --- Its own.
    other = area,
    --- Grows.
    grow = function(by) end,
    size = 1, --- How big.
    ["key"] = 2,
    3,
}
"#;
    let items = module(source);
    let read: Vec<_> = items[0]
        .members
        .iter()
        .map(|i| (signature(i), i.docs.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        read,
        [
            ("m.area(s)".to_owned(), "The area."),
            ("m.later()".to_owned(), "Later."),
            ("m.other(s)".to_owned(), "Its own."),
            ("m.grow(by)".to_owned(), "Grows."),
            ("m.size = 1".to_owned(), "How big."),
            ("m.key = 2".to_owned(), ""),
        ]
    );
}

#[test]
fn a_name_is_one_item() {
    let items = module(
        r#"local M = {}
if jit then
    --- With LuaJIT.
    function M.fast(a) end
else
    function M.fast(a, b) end
end
function M.twice(a) end
--- Documented.
function M.twice(a, b) end
--- Too late.
function M.twice() end
do
    --- In a block.
    local function inner() end
    M.inner = inner
end
return M
"#,
    );
    assert_eq!(
        signatures(&items),
        ["m.fast(a)", "m.twice(a, b)", "m.inner()"]
    );
    assert_eq!(find(&items, "m.twice").docs.as_deref(), Some("Documented."));
}

#[test]
fn tables_made_in_other_ways() {
    let meta = "local M = setmetatable({ a = 1 }, { __index = f })\nM.b = 2\nreturn M\n";
    assert_eq!(signatures(&module(meta)), ["m.a = 1", "m.b = 2"]);
    let meta = "local M = {}\nM.a = 1\nreturn setmetatable(M, {})\n";
    assert_eq!(signatures(&module(meta)), ["m.a = 1"]);
    let or = "M = M or {}\nM.a = 1\nreturn M\n";
    assert_eq!(signatures(&module(or)), ["m.a = 1"]);
    let alias = "local M = {}\nlocal N = M\nN.a = 1\nM.self = M\nreturn N\n";
    assert_eq!(signatures(&module(alias)), ["m.a = 1", "m.self"]);
    for source in [
        "return require(\"x\")\n",
        "return f(1)\n",
        "return function() end\n",
        "return 1, 2\n",
        "return\n",
        "local a = a\nreturn a\n",
        "local M = {}\nM.M = M\nM = M.M\nreturn M\n",
        "",
    ] {
        let (items, problems) = extract(&[("src/m.lua", source)]);
        assert_eq!(problems, [""; 0], "{source}");
        assert_eq!(items[0].kind, ItemKind::Module, "{source}");
    }
}

#[test]
fn tables_in_tables() {
    let items = module(
        r#"local M = {}
--- Helpers.
M.util = {}
--- Trims.
function M.util.trim(s) end
M.util.deep = { f = function() end, n = 1 }
M.defaults = {
    width = 1,
    --- How high.
    height = 2,
}
return M
"#,
    );
    // Not the undocumented data in one.
    assert_eq!(
        signatures(&items),
        [
            "m.util",
            "m.util.trim(s)",
            "m.util.deep",
            "m.util.deep.f()",
            "m.defaults",
            "m.defaults.height = 2",
        ]
    );
}

#[test]
fn a_module_in_a_module_is_not_its_field_too() {
    let (items, _) = extract(&[
        (
            "src/m/init.lua",
            "local M = {}\nM.a = require(\"m.a\")\nM.b = require(\"m.b\")\nreturn M\n",
        ),
        ("src/m/a.lua", "return {}\n"),
    ]);
    assert_eq!(names(&items), ["m", "m.b", "m.a"]);
}

#[test]
fn private_ones() {
    let items = module(
        r#"local M = {}
function M._hidden() end
---@private
function M.a() end
---@package
function M.b() end
---@protected
function M.c() end
---@public
function M._d() end
return M
"#,
    );
    let read: Vec<_> = items[0].members.iter().map(|i| i.visibility).collect();
    assert_eq!(
        read,
        [
            Visibility::Private,
            Visibility::Private,
            Visibility::Internal,
            Visibility::Protected,
            Visibility::Public,
        ]
    );
}

#[test]
fn globals_of_a_meta_file() {
    let (items, problems) = extract(&[(
        "src/m.lua",
        r#"---@meta
--- What it is for.

--- Prints.
---@param ... any
function print(...) end

---@type string
_VERSION = "Lua 5.4"

--- Strings.
str = {}
function str.trim(s) end

function undeclared.f() end

local function no() end
"#,
    )]);
    assert_eq!(problems, [""; 0]);
    assert_eq!(items[0].docs.as_deref(), Some("What it is for."));
    assert_eq!(
        signatures(&items),
        [
            "print(...: any)",
            "_VERSION: string = \"Lua 5.4\"",
            "str",
            "str.trim(s)",
            "undeclared.f()"
        ]
    );
    // One of the module's own name is the module.
    let (items, _) = extract(&[(
        "src/a.lua",
        "---@meta vim.api\n\n--- The API.\nvim.api = {}\nfunction vim.api.nvim_x() end\n\
         function vim.y() end\n",
    )]);
    assert_eq!(names(&items), ["vim.api", "vim.api.nvim_x", "vim.y"]);
    assert_eq!(items[0].docs.as_deref(), Some("The API."));
}

#[test]
fn signatures_say_more() {
    let items = module(
        r#"local M = {}
---@async
---@generic T: table, U
---@param a T
---@param b fun(x: U): boolean
---@return T
---@return string? err
function M.f(a, b) end

--- Made by a call.
---@param a string
---@return string
M.g = wrap(function(a) end)

--- Either.
---@param a string
---@overload fun(a: number): number
---@return string
function M.h(a) end

---@version 5.2
---@nodiscard
function M.i() end
return M
"#,
    );
    assert_eq!(
        signature(find(&items, "m.f")),
        "async m.f<T: table, U>(a: T, b: fun(x: U): boolean): (T, string?)"
    );
    assert_eq!(signature(find(&items, "m.g")), "m.g(a: string): string");
    let h = find(&items, "m.h");
    let overloads: Vec<_> = h
        .overloads
        .iter()
        .map(|o| (signature(o), o.docs.as_deref()))
        .collect();
    assert_eq!(
        overloads,
        [
            ("m.h(a: string): string".to_owned(), Some("Either.")),
            ("m.h(a: number): number".to_owned(), None),
        ]
    );
    let i = find(&items, "m.i");
    assert_eq!(
        i.sections,
        [("Lua version".to_owned(), "``5.2``".to_owned())]
    );
    assert!(i.extra.contains_key("nodiscard"));
}

#[test]
fn a_parameter_that_is_not_there_is_a_problem() {
    let source = "local M = {}\n---@param a string\n---@param c string\n---@param self M\n\
                  function M.f(a, b) end\n---@param ... any\nfunction M.g() end\n\
                  ---@param self M\nfunction M:h() end\nreturn M\n";
    let (items, problems) = extract(&[("src/m.lua", source)]);
    assert_eq!(
        problems,
        [
            "src/m.lua:3: `M.f` has no parameter `c`",
            "src/m.lua:4: `M.f` has no parameter `self`",
            "src/m.lua:6: `M.g` has no parameter `...`",
        ]
    );
    assert_eq!(signature(find(&items, "m.f")), "m.f(a: string, b)");
}

#[test]
fn annotations_with_mistakes() {
    let source = "local M = {}\n--- Kept.\n---@param\n---@return string|\nfunction M.f() end\n\
                  ---@type\nM.x = 1\nreturn M\n";
    let (items, problems) = extract(&[("src/m.lua", source)]);
    assert_eq!(names(&items), ["m", "m.f", "m.x"]);
    assert_eq!(find(&items, "m.f").docs.as_deref(), Some("Kept."));
    assert_eq!(problems.len(), 3, "{problems:?}");
    for problem in &problems {
        assert!(
            problem.contains("this annotation is not understood"),
            "{problem}"
        );
    }
    assert!(problems[0].starts_with("src/m.lua:3: "), "{problems:?}");
}

#[test]
fn a_byte_order_mark_and_carriage_returns() {
    let source = "\u{feff}local M = {}\r\n--- Caf\u{e9}.\r\n---@return string # Yes.\r\n\
                  function M.f() end\r\nreturn M\r\n";
    let (items, problems) = extract(&[("src/m.lua", source)]);
    assert_eq!(problems, [""; 0]);
    let f = find(&items, "m.f");
    assert_eq!(f.docs.as_deref(), Some("Caf\u{e9}.\n\n@returns Yes."));
    assert_eq!(f.location.as_ref().unwrap().line, Some(4));
    for span in &f.docs_map {
        let [from, to] = span.text.map(|n| n as usize);
        let [start, end] = span.source.map(|n| n as usize);
        assert_eq!(&f.docs.as_deref().unwrap()[from..to], &source[start..end]);
    }
}

#[test]
fn what_documents_a_module() {
    let docs = |source: &str| module(source)[0].docs.clone();
    let some = |text: &str| Some(text.to_owned());
    // Its first comment, over no code; else that of the table returned.
    assert_eq!(
        docs("-- License.\n\n--- One.\n\n--- Two.\nlocal M = {}\nreturn M\n"),
        some("One.")
    );
    assert_eq!(
        docs("--- One.\nlocal x = 1\n--- Two.\nlocal M = {}\nreturn M\n"),
        some("Two.")
    );
    assert_eq!(
        docs("---@class A\n\n--- Two.\nlocal M = {}\nreturn M\n"),
        some("Two.")
    );
    assert_eq!(
        docs("--- One.\nlocal function f() end\nreturn { f = f }\n"),
        None
    );
    assert_eq!(docs("--- One.\n---@meta\n"), some("One."));
}

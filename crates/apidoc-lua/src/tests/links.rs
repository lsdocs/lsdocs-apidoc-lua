//! The links of the types that signatures name.

use super::pages::{build_with, whole, wrong};
use super::*;

/// The links of `item`: names in its signature as shown, with what they
/// are looked up as.
fn links_of(item: &Item) -> Vec<String> {
    let text = signature(item);
    let links = item.signature.iter().flat_map(|s| &s.links);
    let shown = links.map(|link| {
        let name = &text[link.at[0] as usize..link.at[1] as usize];
        format!("{name}: {} {}", link.role, link.target.join(" "))
    });
    shown.collect()
}

/// That no text of `items` holds the marks of names.
fn assert_plain(items: &[Item]) {
    let all = serde_json::to_string(items).unwrap();
    assert!(!all.contains(['\u{fdd0}', '\u{fdd1}', '\u{fdd2}']), "{all}");
}

const SHAPES: &str = r#"
---@alias Mode "r" | "w"
---@alias Pair<T> [T, Square]
---@alias One
---| Square # Four.
---| Mode

---@class Shape

---@class Square<K>: Shape, Base<K, Mode>
---@field mode Mode
---@field keyed table<K, Square>
---@field [Mode] Shape
---@field on fun(self: Square, m: Mode): Shape
---@operator add(Square): Shape
---@overload fun(m: Mode): Square
local Square = {}

function Square:on(m) end

---@param k K
---@return Square
function Square:keep(k) end

local M = {}

---@generic T: Shape, U
---@param s Square<T>|Mode[] S.
---@param f? (fun<V>(a: V, b: { mode: Mode, [string]: U }): (Shape, nil)) | 'Mode'
---@param ... Unknown.Type
---@return Pair<T>?
---@return string|table|Mode é
function M.area(s, f, ...) end

---@param a Mode
---@overload fun(a: Square): Shape
function M.over(a) end

---@type Mode, Square
M.data = nil
---@type fun(a: Mode): Square
M.typed = function(a) end
---@vararg Mode
function M.rest(...) end

return M
"#;

#[test]
fn names_of_types_are_links() {
    let items = module(SHAPES);
    let links = |path: &str| links_of(find(&items, path));
    let mode = "Mode: type Mode";
    let square = "Square: type Square";
    let shape = "Shape: type Shape";
    assert_eq!(links("Mode"), [""; 0]);
    assert_eq!(links("Pair"), [square]);
    assert_eq!(links("One"), [square, mode]);
    assert_eq!(links("Square"), [shape, "Base: type Base", mode]);
    assert_eq!(links("Square.mode"), [mode]);
    assert_eq!(links("Square.keyed"), [square]);
    assert_eq!(links("Square.[Mode]"), [shape]);
    assert_eq!(links("Square.on"), [mode, shape]);
    assert_eq!(links("Square.keep"), [square]);
    assert_eq!(
        links("m.area"),
        [
            shape,
            square,
            mode,
            mode,
            shape,
            "Unknown.Type: type Unknown.Type",
            "Pair: type Pair",
            mode
        ]
    );
    assert_eq!(links("m.over"), [""; 0]);
    let over = &find(&items, "m.over").overloads;
    let over: Vec<_> = over.iter().map(links_of).collect();
    assert_eq!(over, [vec![mode], vec![square, shape]]);
    assert_eq!(links("m.data"), [mode, square]);
    assert_eq!(links("m.typed"), [mode, square]);
    assert_eq!(links("m.rest"), [mode]);
    assert_plain(&items);
    let square = find(&items, "Square");
    assert_eq!(
        square.sections[0].1,
        "- ``Square + Square: Shape``\n- ``Square(m: Mode): Square``"
    );
}

/// A type parameter is one also where a type has its name.
#[test]
fn type_parameters_are_no_types() {
    let items = module(
        "---@class K\n\n---@class T\n\n---@class U\n\n---@class Box<K>\n---@field k K\n\
         local Box = {}\n---@generic T: U\n---@param a T\n---@param k K\n\
         ---@overload fun(a: T, k: K): U\nfunction Box:put(a, k) end\nreturn Box\n",
    );
    assert_eq!(links_of(find(&items, "Box.k")), [""; 0]);
    let put = &find(&items, "Box.put").overloads;
    let u = "U: type U";
    let put: Vec<_> = put.iter().map(links_of).collect();
    assert_eq!(put, [[u], [u]]);
}

/// Those of one place do not hide types elsewhere.
#[test]
fn where_type_parameters_end() {
    let items = module(
        "---@class T\n\n---@class S\n\n---@class m<T, const S>\n---@field s S\n\
         \n---@class U\n---@field t T\n\
         ---@field f fun<T>(a: T)|T\n---@field o { a: fun<S>(x: S), b: S }\n\
         ---@field [string] { [K in S]: K }\n\nlocal M = {}\n---@vararg U[]|S|Q.R\n\
         function M.f(...) end\nreturn M\n",
    );
    let links = |path: &str| links_of(find(&items, path));
    let (s, t) = ("S: type S", "T: type T");
    assert_eq!(links("m.s"), [""; 0]);
    assert_eq!(links("m.f"), ["U: type U", "Q.R: type Q.R"]);
    assert_eq!(links("U.t"), [t]);
    assert_eq!(links("U.f"), [t]);
    assert_eq!(links("U.o"), [s]);
    assert_eq!(links("U.[string]"), [s]);
}

#[test]
fn names_lead_to_where_types_are() {
    let files = [
        (
            "src/m.lua",
            "---@class m\n---@field a a.B\n---@field o vim.Opt\n---@field l log\n---@field s string\n\
             ---@field i integer\nlocal M = {}\nreturn M\n",
        ),
        (
            "src/a.lua",
            "---@class a.B\n---@class a.B.C\n---@field up a.B.C\n---@field m m\n",
        ),
        ("src/v.lua", "---@class vim.Opt\n---@class string\n"),
        (
            "src/log.lua",
            "---@enum log\nlocal L = { A = 1 }\nreturn L\n",
        ),
    ];
    let (items, problems) = extract(&files);
    assert_eq!(problems, [""; 0]);
    let links = |path: &str| links_of(find(&items, path));
    assert_eq!(links("m.a"), ["a.B: type a B"]);
    assert_eq!(links("m.o"), ["vim.Opt: type vim.Opt"]);
    assert_eq!(links("m.l"), ["log: type log"]);
    // One of the language that is documented.
    assert_eq!(links("m.s"), ["string: type string"]);
    assert_eq!(links("m.i"), [""; 0]);
    assert_eq!(links("a.B.C.up"), ["a.B.C: type a B C"]);
    // A class that is a module.
    assert_eq!(links("a.B.C.m"), ["m: obj m"]);
    assert_plain(&items);
}

#[test]
fn marks_are_nowhere_else() {
    let items = module(super::pages::SHAPES);
    assert_plain(&items);
    // In mistakes, in values with texts, in the types of values returned.
    let (items, problems) = extract(&[(
        "src/m.lua",
        "---@alias A\n---| B # One.\n---| (C)[] # Two.\nlocal M = {}\n---@return A\n---@return B b\n\
         ---@param x A\n---@param no B\nfunction M.f(x) end\n---@enum (key) E\nM.E = { a = 1 }\n\
         M.r = require(\"x\")\nreturn M\n",
    )]);
    assert_plain(&items);
    assert_eq!(problems, ["src/m.lua:8: `M.f` has no parameter `no`"]);
    assert_eq!(
        find(&items, "A").docs.as_deref(),
        Some("- ``B``: One.\n- ``(C)[]``: Two.")
    );
}

#[tokio::test]
async fn links_on_a_page() {
    let files = [
        ("src/m.lua", SHAPES),
        (
            "src/c.lua",
            "---@class c\n---@field s Square\n---@field n Nope\nreturn {}\n",
        ),
        ("src/d.lua", "---@class D\n---@field c c\n"),
    ];
    let page = "```{lua:auto-module} m\n```\n\n```{lua:auto-module} c\n```\n\n```{lua:auto-module} d\n```\n";
    let out = build_with(&files, json!({"paths": ["src"]}), page).await;
    // One that is not documented is no problem.
    assert_eq!(wrong(&out), [""; 0]);
    let page = whole(&out);
    for id in ["lua.Square", "lua.Mode", "lua.Shape", "lua.Pair", "lua.c"] {
        assert!(
            page.contains(&format!("\"url\": \"#{id}\"")),
            "no {id} in {page}"
        );
    }
    assert!(!page.contains("#lua.Nope"));
}

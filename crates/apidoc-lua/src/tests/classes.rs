//! The types annotations declare.

use super::*;

const SQUARE: &str = r#"--- Shapes.

--- A shape with four equal sides.
---@class (exact) Square<T>: Shape, Other
---@field side number Its length.
---@field private secret? string
---@field [string] integer
---@field protected on fun(x: number)
---@field grow fun(self: Square, by: number)
---@operator add(Square): Square
---@overload fun(side: number): Square
local Square = { count = 0 }
Square.__index = Square

--- Makes one.
---@param side number
---@return Square
function Square.new(side)
    local self = setmetatable({}, Square)
    self.side = side
    return self
end

--- Scales it.
---@param by number
---@return Square
function Square:scale(by) end

--- Grows it.
function Square:grow(by) end

--- How long.
Square.side = 1

local M = { Square = Square }

function M.area(s) end

return M
"#;

#[test]
fn a_class_and_its_members() {
    let items = module(SQUARE);
    assert_eq!(
        signatures(&items),
        [
            "class Square<T>: Shape, Other",
            "Square.side: number = 1",
            "Square.secret?: string",
            "Square[string]: integer",
            "Square.on: fun(x: number)",
            "Square:grow(by: number)",
            "Square.count = 0",
            "Square.new(side: number): Square",
            "Square:scale(by: number): Square",
            "m.Square = Square",
            "m.area(s)",
        ]
    );
    let square = find(&items, "Square");
    assert_eq!(square.kind, ItemKind::Class);
    assert_eq!(
        square.docs.as_deref(),
        Some("A shape with four equal sides.")
    );
    assert_eq!(square.location.as_ref().unwrap().line, Some(4));
    assert_eq!(
        square.sections,
        [(
            "Operators".to_owned(),
            "- ``Square + Square: Square``\n- ``Square(side: number): Square``".to_owned()
        )]
    );
    let name = find(&items, "m.Square");
    assert_eq!(name.reexport_of, Some(vec!["Square".to_owned()]));
    // It is in the module that declares it.
    assert_eq!(items[0].members[0].path, ["Square"]);
    let kinds: Vec<_> = square
        .members
        .iter()
        .map(|m| (m.name(), m.kind.clone(), m.visibility))
        .collect();
    use {ItemKind::*, Visibility::*};
    assert_eq!(
        kinds,
        [
            ("side", Field, Public),
            ("secret", Field, Private),
            ("[string]", Field, Public),
            ("on", Field, Protected),
            ("grow", Method, Public),
            ("count", Field, Public),
            ("new", Function, Public),
            ("scale", Method, Public),
        ]
    );
    // The assignment's comment comes first.
    let docs = |path: &str| find(&items, path).docs.as_deref();
    assert_eq!(docs("Square.side"), Some("How long."));
    assert_eq!(docs("Square.grow"), Some("Grows it."));
}

#[test]
fn a_field_documents_what_is_assigned() {
    let items = module(
        "---@class A\n---@field run fun(self: A, x: string): boolean Runs it.\n\
         ---@field n integer How many.\nlocal A = {}\nfunction A:run(x) end\nA.n = 1\nreturn A\n",
    );
    assert_eq!(
        signatures(&items),
        ["class A", "A:run(x: string): boolean", "A.n: integer = 1"]
    );
    assert_eq!(find(&items, "A.run").docs.as_deref(), Some("Runs it."));
    assert_eq!(find(&items, "A.n").docs.as_deref(), Some("How many."));
}

#[test]
fn classes_of_tables_elsewhere() {
    // A field, one without a table, one in a function, a global.
    let items = module(
        r#"local M = {}
---@class A
M.A = {}
function M.A:f() end

---@class B
---@field x number

function M.g()
    ---@class C
    local c = {}
end

---@class D
D = {}
D.y = 1

---@class E
local E = Base:extend()
function E.make() end
return M
"#,
    );
    assert_eq!(
        signatures(&items),
        [
            "class A",
            "A:f()",
            "m.A = A",
            "class B",
            "B.x: number",
            "m.g()",
            "class C",
            "class D",
            "D.y = 1",
            "class E",
            "E.make()",
        ]
    );
}

#[test]
fn a_module_that_is_a_class() {
    // It holds the class, whose functions are not the module's too.
    let source = "---@class Square\nlocal Square = {}\nfunction Square.new() end\nreturn Square\n";
    assert_eq!(names(&module(source)), ["m", "Square", "Square.new"]);
    // One of the module's name is the module.
    let source = "--- Does it all.\n---@class m\n---@field x number\nlocal M = {}\n\
                  function M.f() end\nreturn M\n";
    let items = module(source);
    assert_eq!(names(&items), ["m", "m.x", "m.f"]);
    assert_eq!(items[0].kind, ItemKind::Module);
    assert_eq!(items[0].docs.as_deref(), Some("Does it all."));
}

#[test]
fn names_with_dots() {
    let items = module(
        "---@class vim.Opt\n---@field x number\n\n---@class a\n\n---@class a.B\n---@field y number\n\
         \n---@class m.C\n\n---@alias m.C.D string\n",
    );
    let paths: Vec<_> = items[0]
        .walk()
        .iter()
        .skip(1)
        .map(|i| i.path.clone())
        .collect();
    assert_eq!(
        paths,
        [
            vec!["vim.Opt"],
            vec!["vim.Opt", "x"],
            vec!["a"],
            vec!["a", "B"],
            vec!["a", "B", "y"],
            vec!["m", "C"],
            vec!["m", "C", "D"],
        ]
    );
}

#[test]
fn a_class_declared_twice() {
    let (items, problems) = extract(&[
        (
            "src/a.lua",
            "---@class A\n---@field x number This.\nlocal A = {}\nfunction A.f() end\nreturn A\n",
        ),
        (
            "src/b.lua",
            "--- Really.\n---@class A: B\n---@field x string Not this.\n---@field y number\n\n\
             ---@class A\n---@field z number\n",
        ),
    ]);
    assert_eq!(problems, [""; 0]);
    assert_eq!(names(&items), ["a", "A", "A.x", "A.f", "A.y", "A.z", "b"]);
    let class = find(&items, "A");
    assert_eq!(signature(class), "class A: B");
    assert_eq!(class.docs.as_deref(), Some("Really."));
    // Where its text is.
    assert_eq!(class.location.as_ref().unwrap().file, "src/b.lua");
    assert_eq!(find(&items, "A.x").ty.as_deref(), Some("number"));
}

#[test]
fn aliases_and_enums() {
    let items = module(
        r#"--- How.
---@alias Mode
---| "r" # Read.
---| "w" # Write.

---@alias Pair<T> [T, T]

--- Levels.
---@enum Level
local Level = {
    --- Lowest.
    LOW = 1,
    HIGH = 1 + 1, --- Highest.
}

---@enum (key) Name
local Name = { a = "x" }
return { Level = Level }
"#,
    );
    assert_eq!(
        signatures(&items),
        [
            "alias Mode = \"r\" | \"w\"",
            "alias Pair<T> = [T, T]",
            "enum Level",
            "LOW = 1",
            "HIGH",
            "enum (key) Name",
            "a = \"x\"",
            "m.Level = Level",
        ]
    );
    let docs = |path: &str| find(&items, path).docs.clone().unwrap_or_default();
    assert_eq!(
        docs("Mode"),
        "How.\n\n- ``\"r\"``: Read.\n- ``\"w\"``: Write."
    );
    assert_eq!(docs("Level"), "Levels.");
    assert_eq!(docs("Level.LOW"), "Lowest.");
    assert_eq!(docs("Level.HIGH"), "Highest.");
    assert_eq!(find(&items, "Mode").kind, ItemKind::TypeAlias);
    assert_eq!(find(&items, "Level").kind, ItemKind::Enum);
    assert_eq!(find(&items, "Level.LOW").kind, ItemKind::Variant);
}

#[test]
fn private_types() {
    let items = module("---@private\n---@class A\n\n---@class _B\n\n---@class x._C\n");
    let read: Vec<_> = items[0].members.iter().map(|i| i.visibility).collect();
    assert_eq!(read, [Visibility::Private; 3]);
}

#[test]
fn types_of_a_meta_file() {
    let (items, _) = extract(&[(
        "src/m.lua",
        "---@meta\n---@class uv\nuv = {}\n\n--- Now.\n---@return integer\nfunction uv.now() end\n",
    )]);
    assert_eq!(names(&items), ["m", "uv", "uv.now"]);
    assert_eq!(items[0].members.len(), 1);
}

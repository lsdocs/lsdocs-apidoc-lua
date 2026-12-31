//! An item's own name in its signature.

use super::*;

/// Each item with its signature, the name marked in it as `[name]`.
fn marked(items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    all.map(|item| {
        let mut text = Lua.signature(item);
        for [start, end] in Lua.signature_names(item).into_iter().rev() {
            text.insert(end as usize, ']');
            text.insert(start as usize, '[');
        }
        text
    })
    .collect()
}

#[test]
fn the_own_name_is_marked() {
    let items = module(
        r#"
--- A module.
local M = {}
--- A.
function M.open(open) end
--- B.
---@class Shape
---@field size integer The size.
---@field ["a key"] string
local Shape = {}
M.Shape = Shape
--- C.
---@param Shape Shape
---@return Shape
function Shape:clone(Shape) end
--- G.
function Shape:Shape() end
--- H.
function M.m(x) end
--- D.
M.limit = 3
--- E.
---@alias Mode "a" | "b"
--- F.
---@enum Color
M.Color = { Red = 1 }
return M
"#,
    );
    assert_eq!(
        marked(&items),
        [
            "module [m]",
            "m.[open](open)",
            "class [Shape]",
            "Shape.[size]: integer",
            "Shape[[\"a key\"]]: string",
            "Shape:[clone](Shape: Shape): Shape",
            "Shape:[Shape]()",
            "m.[Shape] = Shape",
            "m.[m](x)",
            "m.[limit] = 3",
            "alias [Mode] = \"a\" | \"b\"",
            "enum [Color]",
            "[Red] = 1",
            "m.[Color] = Color",
        ]
    );
}

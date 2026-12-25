//! What a module takes from the table of another one.

use super::*;

/// The re-export at `path`, and what it leads to.
fn leads_to(items: &[Item], path: &str) -> Option<String> {
    find(items, path)
        .reexport_of
        .as_ref()
        .map(|of| of.join("."))
}

/// The names of what is shown: public, in nothing that is not.
fn shown(items: &[Item]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items.iter().filter(|i| i.visibility == Visibility::Public) {
        out.push(match &item.reexport_of {
            Some(of) => format!("{} -> {}", item.qualified("."), of.join(".")),
            None => item.qualified("."),
        });
        out.extend(shown(&item.members));
    }
    out
}

const ROUND: (&str, &str) = (
    "src/geo/round.lua",
    "local M = {}\n--- Of a circle.\n---@param r number\nfunction M.area(r) end\n\
     M.deep = { f = function() end }\n---@class Ball\n---@field r number\nM.Ball = {}\n\
     function M.Ball.new() end\nreturn M\n",
);

const IMPL: (&str, &str) = (
    "src/geo/_impl.lua",
    "local M = {}\n--- The area.\n---@param x number\n---@return Hid\nfunction M.area(x) end\n\
     --- How many.\nM.n = 1\n--- Hidden.\n---@class Hid\n---@field x number\nM.Hid = {}\n\
     function M.Hid:go() end\nfunction M.other() end\nreturn M\n",
);

#[test]
fn an_item_of_a_public_module_is_a_link() {
    for init in [
        "local round = require(\"geo.round\")\nreturn { a = round.area, d = round.deep.f, B = round.Ball, new = round.Ball.new }\n",
        "local M = {}\nlocal round = require \"geo.round\"\nlocal a = round.area\nM.a = a\n\
         M.d = round.deep.f\nM.B = (round).Ball\nM.new = round.Ball.new\nreturn M\n",
        "return { a = require(\"geo.round\").area, d = require(\"geo.round\").deep.f, \
         B = require(\"geo.round\").Ball, new = require(\"geo/round\")[\"Ball\"].new }\n",
    ] {
        let (items, problems) = extract(&[("src/geo/init.lua", init), ROUND]);
        assert_eq!(problems, [""; 0]);
        for (name, of) in [
            ("geo.a", "geo.round.area"),
            ("geo.d", "geo.round.deep.f"),
            ("geo.B", "Ball"),
            ("geo.new", "Ball.new"),
        ] {
            assert_eq!(leads_to(&items, name).as_deref(), Some(of), "{init}");
        }
        assert_eq!(signature(find(&items, "geo.a")), "geo.a = geo.round.area");
        assert_eq!(find(&items, "geo.round.area").reexport_of, None);
    }
}

#[test]
fn an_item_of_a_private_module_is_documented_where_it_is_exported() {
    let (items, problems) = extract(&[
        (
            "src/geo/init.lua",
            "local impl = require(\"geo._impl\")\nreturn { surface = impl.area, Hid = impl.Hid, n = impl.n }\n",
        ),
        IMPL,
    ]);
    assert_eq!(problems, [""; 0]);
    assert_eq!(
        shown(&items),
        [
            "geo",
            "geo.surface",
            "Hid",
            "Hid.x",
            "Hid.go",
            "geo.Hid -> Hid",
            "geo.n"
        ]
    );
    let area = find(&items, "geo.surface");
    assert_eq!(area.kind, ItemKind::Function);
    assert_eq!(signature(area), "geo.surface(x: number): Hid");
    assert_eq!(area.docs.as_deref(), Some("The area."));
    let at = area.location.as_ref().unwrap();
    assert_eq!((at.file.as_str(), at.line), ("src/geo/_impl.lua", Some(5)));
    // Its old name leads there, and the rest stays.
    assert_eq!(
        leads_to(&items, "geo._impl.area").as_deref(),
        Some("geo.surface")
    );
    assert_eq!(find(&items, "geo._impl.other").reexport_of, None);
    assert_eq!(find(&items, "geo._impl").visibility, Visibility::Private);
}

#[test]
fn a_class_a_private_module_returns() {
    for (class, name) in [
        ("Hid", "Hid"),
        ("geo.Hid", "geo.Hid"),
        ("geo._hid.Hid", "geo.Hid"),
    ] {
        let hid = format!(
            "--- Hidden.\n---@class {class}\n---@field next {class}\nlocal H = {{}}\nfunction H:go() end\nreturn H\n"
        );
        let (items, _) = extract(&[
            (
                "src/geo/init.lua",
                "return { Hid = require(\"geo._hid\") }\n",
            ),
            ("src/geo/_hid.lua", &hid),
        ]);
        let (field, go) = (format!("{name}.next"), format!("{name}.go"));
        let mut expected = vec!["geo", name, &field, &go];
        let link = format!("geo.Hid -> {name}");
        if name != "geo.Hid" {
            expected.push(&link);
        }
        assert_eq!(shown(&items), expected, "{class}");
        let next = find(&items, &field).signature.as_ref().unwrap();
        assert_eq!(next.links[0].target.join("."), name, "{class}");
    }
}

#[test]
fn a_private_module_held_whole_is_one_by_its_new_name() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "return {\n  --- Inner.\n  impl = require(\"geo._impl\"),\n}\n",
        ),
        (
            "src/geo/_impl/init.lua",
            "local M = {}\nfunction M.f() end\nfunction M._g() end\n---@class T\nM.T = {}\n\
             M.x = require(\"geo._impl.x\").x\nreturn M\n",
        ),
        ("src/geo/_impl/x.lua", "return { x = function(a) end }\n"),
    ]);
    assert_eq!(
        shown(&items),
        [
            "geo",
            "geo.impl",
            "geo.impl.f",
            "T",
            "geo.impl.T -> T",
            "geo.impl.x"
        ]
    );
    let module = find(&items, "geo.impl");
    assert_eq!(module.kind, ItemKind::Module);
    assert_eq!(module.docs.as_deref(), Some("Inner."));
    assert_eq!(leads_to(&items, "geo._impl").as_deref(), Some("geo.impl"));
}

#[test]
fn an_item_exported_twice_is_where_the_path_is_shortest() {
    let take = "return { area = require(\"geo._impl\").area }\n";
    let (items, _) = extract(&[
        ("src/geo/a/init.lua", take),
        (
            "src/geo/init.lua",
            "return { one = require(\"geo._impl\").area, two = require(\"geo._impl\").area }\n",
        ),
        ("src/geo/zz.lua", "return { area = require(\"geo\").one }\n"),
        IMPL,
    ]);
    assert_eq!(
        shown(&items),
        [
            "geo",
            "geo.one",
            "geo.two -> geo.one",
            "geo.a",
            "geo.a.area -> geo.one",
            "geo.zz",
            "geo.zz.area -> geo.one"
        ]
    );
    // Not by a name that is hidden.
    assert_eq!(signature(find(&items, "geo.two")), "geo.two = geo.one");
}

#[test]
fn what_is_marked_private_stays_so() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local i = require(\"geo._i\")\nlocal M = { a = i.a, b = i._b, _c = i.c }\nreturn M\n",
        ),
        (
            "src/geo/_i.lua",
            "local M = {}\n---@private\nfunction M.a() end\nfunction M._b() end\nfunction M.c() end\nreturn M\n",
        ),
    ]);
    assert_eq!(shown(&items), ["geo", "geo.a -> geo._i.a", "geo.b"]);
}

#[test]
fn a_text_of_its_own_comes_first() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local i = require(\"geo._impl\")\nlocal M = {}\n--- Mine.\nM.area = i.area\n\
             --- Typed.\n---@param y string\nM.other = i.other\nreturn M\n",
        ),
        IMPL,
    ]);
    let area = find(&items, "geo.area");
    assert_eq!(area.docs.as_deref(), Some("Mine."));
    assert_eq!(signature(area), "geo.area(x: number): Hid");
    assert_eq!(signature(find(&items, "geo.other")), "geo.other(y: string)");
}

/// Only the name is known.
#[test]
fn what_is_not_found() {
    let (items, problems) = extract(&[
        (
            "src/geo/init.lua",
            "local s, r = require(\"socket\"), require(\"geo.round\")\nlocal M = {}\nM.bind = s.bind\n\
             M.no = r.no\nM.deep = r.area.no\nM.me = require(\"geo\").me\nM.a = require(\"geo\").b\n\
             M.b = require(\"geo\").a\nM.i = require(\"geo._i\").i\nr.extra = 1\nM.extra = r.extra\n\
             r.late.x = 1\nM.late = r.late\nreturn M\n",
        ),
        ("src/geo/_i.lua", "return { i = require(\"socket\").i }\n"),
        ROUND,
    ]);
    assert_eq!(problems, [""; 0]);
    for name in ["bind", "no", "deep", "me", "a", "b", "i", "late"] {
        let item = find(&items, &format!("geo.{name}"));
        assert_eq!(item.kind, ItemKind::Variable, "{name}");
        assert_eq!(
            (&item.reexport_of, &item.signature),
            (&None, &None),
            "{name}"
        );
    }
    assert_eq!(signature(find(&items, "geo.extra")), "geo.extra = 1");
}

/// Names that lead to each other by ever longer paths.
#[test]
fn names_that_lead_nowhere_end() {
    let round = "---@class geo.round.Round\nlocal M = {}\nfunction M.a() end\nreturn M\n";
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "return { x = require(\"geo.round\").missing, a = require(\"geo.round\").a }\n",
        ),
        ("src/geo/round.lua", round),
        ("src/a.lua", "return { x = require(\"b\").x.y }\n"),
        ("src/b.lua", "return { x = require(\"a\").x }\n"),
        (
            "src/m.lua",
            "local M = {}\nM.x = require(\"m\").x.y\nreturn M\n",
        ),
    ]);
    for name in ["geo.x", "a.x", "m.x"] {
        assert_eq!(find(&items, name).kind, ItemKind::Variable, "{name}");
    }
    assert_eq!(
        leads_to(&items, "geo.a").as_deref(),
        Some("geo.round.Round.a")
    );
}

#[test]
fn a_text_over_a_local_is_its_own() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "--- My text.\n---@param x number\n---@return number\n\
             local far = require(\"ext\").area\n--- Mine.\nlocal area = require(\"geo._impl\").area\n\
             return { far = far, area = area }\n",
        ),
        IMPL,
    ]);
    let far = find(&items, "geo.far");
    assert_eq!(signature(far), "geo.far(x: number): number");
    assert_eq!(far.docs.as_deref(), Some("My text."));
    let area = find(&items, "geo.area");
    assert_eq!(signature(area), "geo.area(x: number): Hid");
    assert_eq!(area.docs.as_deref(), Some("Mine."));
}

#[test]
fn what_is_added_to_a_taken_table_stays() {
    let table = "local M = {}\nM.util = {}\nfunction M.util.own() end\n---@class Hid\nM.Hid = {}\nreturn M\n";
    let init = |module: &str| {
        format!(
            "local o = require(\"{module}\")\nlocal M = {{}}\nM.util = o.util\n--- Extra.\n\
             function M.util.extra(a) end\nM.Hid = o.Hid\nfunction M.Hid.more() end\nreturn M\n"
        )
    };
    let (items, _) = extract(&[
        ("src/geo/init.lua", &init("geo._impl")),
        ("src/geo/_impl.lua", table),
    ]);
    assert_eq!(
        shown(&items),
        [
            "geo",
            "geo.util",
            "geo.util.own",
            "geo.util.extra",
            "Hid",
            "Hid.more",
            "geo.Hid -> Hid"
        ]
    );
    let public = [
        ("src/geo/init.lua", &*init("geo.other")),
        ("src/geo/other.lua", table),
    ];
    for files in [&public[..], &public[..1]] {
        let (items, _) = extract(files);
        let extra = find(&items, "geo.util.extra");
        assert_eq!(extra.docs.as_deref(), Some("Extra."));
        assert_eq!(find(&items, "geo.util").reexport_of, None);
        find(&items, "geo.Hid.more");
    }
}

#[test]
fn members_of_a_private_module_that_is_a_class() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local i = require(\"geo._impl\")\n\
             return { area = i.area, run = i.run, V = i.V, f = i.f, LOW = i.Level.LOW }\n",
        ),
        (
            "src/geo/_impl.lua",
            "---@class Impl\n---@field f string How.\nlocal M = {}\nfunction M.area(x) end\n\
             --- Runs.\nfunction M:run() end\nM.V = \"1\"\n---@enum Level\nM.Level = { LOW = 1 }\nreturn M\n",
        ),
    ]);
    assert_eq!(
        shown(&items),
        ["geo", "geo.area", "geo.run", "geo.V", "geo.f", "geo.LOW"]
    );
    assert_eq!(find(&items, "geo.run").docs.as_deref(), Some("Runs."));
    for name in ["geo.V", "geo.f", "geo.LOW"] {
        assert_eq!(find(&items, name).kind, ItemKind::Variable, "{name}");
    }
}

#[test]
fn a_private_item_of_a_module_held_whole() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local i = require(\"geo._impl\")\nreturn { impl = i, g = i._g }\n",
        ),
        (
            "src/geo/_impl.lua",
            "local M = {}\n--- Goes.\nfunction M._g() end\nM.a = require(\"geo.round\").area\n\
             ---@class T\nM.T = {}\nreturn M\n",
        ),
        ROUND,
    ]);
    assert_eq!(find(&items, "geo.g").docs.as_deref(), Some("Goes."));
    // By their new names.
    for (path, text) in [
        ("geo.impl.a", "geo.impl.a = geo.round.area"),
        ("geo.impl.T", "geo.impl.T = T"),
        ("geo.impl._g", "geo.impl._g = geo.g"),
    ] {
        assert_eq!(signature(find(&items, path)), text);
    }
}

#[test]
fn a_type_named_in_its_private_module() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "return { A = require(\"geo._i\").T, T = require(\"geo._j\").T }\n---@class geo.T\n",
        ),
        (
            "src/geo/_i.lua",
            "local M = {}\n---@class geo._i.T\nM.T = {}\nreturn M\n",
        ),
        (
            "src/geo/_j.lua",
            "local M = {}\n---@class geo._j.T\nM.T = {}\nreturn M\n",
        ),
    ]);
    let class = find(&items, "geo.A");
    assert_eq!(class.kind, ItemKind::Class);
    assert_eq!(class.location.as_ref().unwrap().file, "src/geo/_i.lua");
    let old: Vec<_> = items
        .iter()
        .flat_map(Item::walk)
        .filter(|i| i.qualified(".") == "geo._i.T")
        .map(|i| i.reexport_of.as_ref().unwrap().join("."))
        .collect();
    assert_eq!(old, ["geo.A"]);
    // One path is for one.
    let all = names(&items);
    assert_eq!(all.iter().filter(|name| *name == "geo.T").count(), 1);
}

#[test]
fn tags_over_a_name_are_kept() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local M = {}\n---@nodiscard\n---@version 5.4\nM.area = require(\"geo._impl\").area\nreturn M\n",
        ),
        IMPL,
    ]);
    let area = find(&items, "geo.area");
    assert_eq!(area.docs.as_deref(), Some("The area."));
    assert!(
        !area.extra.is_empty() && area.sections.len() == 1,
        "{area:?}"
    );
}

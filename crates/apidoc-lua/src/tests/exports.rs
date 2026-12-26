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

/// Names in a class, which may be its module.
#[test]
fn what_a_class_takes_is_followed() {
    let body = "local M = {}\nM.a = require(\"geo.round\").area\n\
         --- Mine.\nM.area = require(\"geo._impl\").area\nM.n = require(\"geo._impl\").n\n\
         M.Hid = require(\"geo._impl\").Hid\nM.no = require(\"ext\").no\nreturn M\n";
    for class in ["geo", "Plain"] {
        let init = format!("---@class {class}\n{body}");
        let (items, problems) = extract(&[("src/geo/init.lua", &init), ROUND, IMPL]);
        assert_eq!(problems, [""; 0]);
        let at = |name: &str| format!("{class}.{name}");
        assert_eq!(
            leads_to(&items, &at("a")).as_deref(),
            Some("geo.round.area")
        );
        let area = find(&items, &at("area"));
        assert_eq!(signature(area), format!("{class}.area(x: number): Hid"));
        assert_eq!(area.docs.as_deref(), Some("Mine."));
        let kind = if class == "geo" {
            ItemKind::Variable
        } else {
            ItemKind::Field
        };
        let n = find(&items, &at("n"));
        assert_eq!((&n.kind, n.docs.as_deref()), (&kind, Some("How many.")));
        assert_eq!(leads_to(&items, &at("Hid")).as_deref(), Some("Hid"));
        assert_eq!(find(&items, &at("no")).kind, kind);
        // The class is one of the module, not of the class.
        let geo = find(&items, "geo");
        assert!(geo.members.iter().any(|m| m.qualified(".") == "Hid"));
        assert_eq!(find(&items, "Hid").docs.as_deref(), Some("Hidden."));
    }
}

#[test]
fn a_class_that_is_a_module_holds_types_and_modules() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "---@class geo\nlocal M = {}\n---@class Own\nlocal Own = {}\nOwn.__index = Own\n\
             Own.me = Own\nM.Own = Own\nM.impl = require(\"geo._impl\")\nreturn M\n",
        ),
        IMPL,
    ]);
    assert_eq!(leads_to(&items, "geo.Own").as_deref(), Some("Own"));
    assert_eq!(find(&items, "geo.impl").kind, ItemKind::Module);
    assert_eq!(
        find(&items, "geo.impl.area").docs.as_deref(),
        Some("The area.")
    );
    let all = names(&items);
    assert!(
        !all.iter().any(|n| n == "Own.me" || n == "Own.__index"),
        "{all:?}"
    );
}

#[test]
fn a_field_with_a_type_of_its_own_is_documented_there() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "---@class geo\n---@field area fun(x: string) Its own.\n---@field n string\n\
             local M = {}\nM.area = require(\"geo._impl\").area\nM.n = require(\"geo._impl\").n\nreturn M\n",
        ),
        IMPL,
    ]);
    for name in ["geo.area", "geo.n"] {
        let item = find(&items, name);
        assert_eq!(item.reexport_of, None);
        assert!(!signature(item).contains('='), "{}", signature(item));
    }
    assert_eq!(find(&items, "geo.area").docs.as_deref(), Some("Its own."));
    assert_eq!(find(&items, "geo.n").ty.as_deref(), Some("string"));
}

#[test]
fn what_a_table_in_a_module_takes_is_followed() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local M = {}\nlocal i = require(\"geo._impl\")\n\
             M.t = { a = require(\"geo.round\").area, area = i.area, Hid = i.Hid, no = require(\"ext\").no,\n\
             \x20 --- Said.\n  yes = require(\"ext\").yes, in_it = { n = i.n } }\nreturn M\n",
        ),
        ROUND,
        IMPL,
    ]);
    assert_eq!(
        leads_to(&items, "geo.t.a").as_deref(),
        Some("geo.round.area")
    );
    assert_eq!(
        find(&items, "geo.t.area").docs.as_deref(),
        Some("The area.")
    );
    assert_eq!(leads_to(&items, "geo.t.Hid").as_deref(), Some("Hid"));
    assert_eq!(
        find(&items, "geo.t.in_it.n").docs.as_deref(),
        Some("How many.")
    );
    assert_eq!(find(&items, "geo.t.yes").docs.as_deref(), Some("Said."));
    // Of undocumented data nothing is shown.
    assert!(!names(&items).contains(&"geo.t.no".to_owned()));
    let geo = find(&items, "geo");
    assert!(geo.members.iter().any(|m| m.qualified(".") == "Hid"));
}

/// A class out of a private file, which takes from another one.
#[test]
fn what_is_taken_by_what_is_taken() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "return { K = require(\"geo._k\").K, L = require(\"geo._k\").L, t = require(\"geo._k\").t }\n",
        ),
        (
            "src/geo/_k.lua",
            "local M = {}\n---@class K\nM.K = {}\nM.K.area = require(\"geo._impl\").area\n\
             M.K._no = require(\"geo._impl\").other\nM.K.B = require(\"geo.round\").Ball\n\
             ---@class geo._k.L\nM.L = {}\nM.L.n = require(\"geo._impl\").n\n\
             M.t = { other = require(\"geo._impl\").other }\nreturn M\n",
        ),
        ROUND,
        IMPL,
    ]);
    assert_eq!(find(&items, "K.area").docs.as_deref(), Some("The area."));
    assert_eq!(leads_to(&items, "K.B").as_deref(), Some("Ball"));
    let l = find(&items, "geo.L");
    let inner: Vec<_> = l.members.iter().map(|m| m.qualified(".")).collect();
    assert_eq!(inner, ["geo.L.n"]);
    assert_eq!(l.members[0].docs.as_deref(), Some("How many."));
    assert_eq!(find(&items, "geo.t.other").kind, ItemKind::Function);
}

#[test]
fn a_name_in_a_module_comes_before_those_in_classes_and_tables() {
    let (items, _) = extract(&[
        (
            "src/geo/init.lua",
            "local i = require(\"geo._impl\")\n---@class geo\nlocal M = {}\n---@class Z\nlocal Z = {}\n\
             Z.area = i.area\nZ.n = i.n\nM.t = { area = i.area, n = i.n, other = i.other }\n\
             M.area = i.area\nreturn M\n",
        ),
        IMPL,
        (
            "src/longer/name.lua",
            "return { n = require(\"geo._impl\").n }\n",
        ),
    ]);
    assert_eq!(find(&items, "geo.area").docs.as_deref(), Some("The area."));
    assert_eq!(
        find(&items, "longer.name.n").docs.as_deref(),
        Some("How many.")
    );
    for (name, of) in [
        ("Z.area", "geo.area"),
        ("geo.t.area", "geo.area"),
        ("Z.n", "longer.name.n"),
    ] {
        assert_eq!(leads_to(&items, name).as_deref(), Some(of), "{name}");
    }
    assert_eq!(find(&items, "geo.t.other").kind, ItemKind::Function);
}

/// Tables of modules, by the names these have: `ui.button` of `geo.ui.button`.
#[test]
fn no_name_leads_to_itself() {
    let button = (
        "src/geo/ui/button.lua",
        "local M = {}\nfunction M.press() end\nreturn M\n",
    );
    let sub = (
        "src/sub.lua",
        "--- The sub.\n---@class K.Sub\nlocal Sub = {}\nfunction Sub.run() end\nreturn Sub\n",
    );
    let opts = (
        "src/_opts.lua",
        "local M = {}\n--- The opts.\n---@class K.Opts\nM.Opts = {}\n---@class _opts.L\nM.L = {}\nreturn M\n",
    );
    let (items, _) = extract(&[
        (
            "src/geo.lua",
            "local M = {}\nM.ui = {\n  --- Buttons.\n  button = require(\"geo.ui.button\") }\nreturn M\n",
        ),
        button,
        (
            "src/k.lua",
            "---@class K\nlocal K = {}\nK.Sub = require(\"sub\")\nK.Opts = require(\"_opts\").Opts\n\
             K.L = require(\"_opts\").L\nreturn K\n",
        ),
        sub,
        opts,
    ]);
    for item in items.iter().flat_map(Item::walk) {
        assert_ne!(item.reexport_of.as_ref(), Some(&item.path));
    }
    assert_eq!(find(&items, "geo.ui.button").kind, ItemKind::Module);
    assert_eq!(
        find(&items, "geo.ui.button").docs.as_deref(),
        Some("Buttons.")
    );
    for (name, docs) in [
        ("K.Sub", Some("The sub.")),
        ("K.Opts", Some("The opts.")),
        ("K.L", None),
    ] {
        let all = items.iter().flat_map(Item::walk);
        let all: Vec<_> = all.filter(|i| i.qualified(".") == name).collect();
        assert_eq!(all.len(), 1, "{name}");
        assert_eq!(
            (&all[0].kind, all[0].docs.as_deref()),
            (&ItemKind::Class, docs)
        );
    }
}

#[test]
fn what_is_written_anew_is_there_once() {
    let (items, _) = extract(&[
        (
            "src/geo.lua",
            "local M = {}\nM.t = require(\"geo._impl\").t\n--- Anew.\nfunction M.t.f(x) end\n\
             function M.t.g() end\nM.t.h = require(\"geo.round\").area\nreturn M\n",
        ),
        ROUND,
        (
            "src/geo/_impl.lua",
            "local M = {}\nM.t = {}\nM.t.f = require(\"geo._c\").f\n--- G.\nfunction M.t.g(y) end\n--- Five.\nM.t.h = 5\nreturn M\n",
        ),
        (
            "src/geo/_c.lua",
            "local M = {}\n--- Old.\nfunction M.f() end\nreturn M\n",
        ),
    ]);
    let t = find(&items, "geo.t");
    let inner: Vec<_> = t
        .members
        .iter()
        .map(|m| (signature(m), m.docs.as_deref()))
        .collect();
    assert_eq!(
        inner,
        [
            ("geo.t.f(x)".to_owned(), Some("Anew.")),
            ("geo.t.g(y)".to_owned(), Some("G.")),
            ("geo.t.h = geo.round.area".to_owned(), None)
        ]
    );
}

#[test]
fn a_type_over_a_name_in_a_class_is_its_own() {
    let (items, _) = extract(&[
        (
            "src/geo.lua",
            "---@class Base\nlocal Base = {}\nfunction Base.go() end\n---@class Dog\nlocal Dog = {}\n\
             ---@type Base[]\nDog.all = Base\n---@type table<string, any>\nDog.impl = require(\"geo.round\")\n\
             Dog.super = Base\nreturn Dog\n",
        ),
        ROUND,
    ]);
    for (name, ty) in [("Dog.all", "Base[]"), ("Dog.impl", "table<string, any>")] {
        let item = find(&items, name);
        assert_eq!(
            (&item.kind, item.ty.as_deref()),
            (&ItemKind::Field, Some(ty))
        );
        assert!(item.members.is_empty(), "{item:?}");
    }
    assert_eq!(leads_to(&items, "Dog.super").as_deref(), Some("Base"));
}

/// Of what is hidden or not known, tables show nothing.
#[test]
fn tables_of_nothing_to_show() {
    let (items, _) = extract(&[
        (
            "src/geo.lua",
            "local M = {}\nM.deps = { a = { b = require(\"ext\").b }, hid = require(\"_i\").hid }\nreturn M\n",
        ),
        (
            "src/_i.lua",
            "local M = {}\n---@private\nfunction M.hid() end\nreturn M\n",
        ),
    ]);
    assert_eq!(shown(&items), ["geo", "geo.deps"]);
}

/// Private tables that hold one another.
#[test]
fn tables_in_tables_end() {
    let mut files = vec![(
        "src/geo.lua".to_owned(),
        "return { t = require(\"_n0\").t }\n".to_owned(),
    )];
    for n in 0..400 {
        let next = n + 1;
        files.push((
            format!("src/_n{n}.lua"),
            format!("return {{ t = {{ v = function() end, next = require(\"_n{next}\").t }} }}\n"),
        ));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let (items, _) = extract(&files);
    let deepest = names(&items)
        .iter()
        .map(|n| n.matches(".next").count())
        .max();
    assert!((4..20).contains(&deepest.unwrap()), "{deepest:?}");
}

/// What is left of a name once the names added to it lead nowhere.
#[test]
fn names_added_to_a_name_that_lead_nowhere() {
    let (items, _) = extract(&[
        (
            "src/geo.lua",
            "local M = {}\nM.t = {}\nM.t.q = require(\"_p\").q\nM.t.q.y = require(\"ext\").y\n\
             M.t.area = require(\"geo.round\").area\nM.t.area.y = require(\"ext\").y\n\
             M.u = {\n  ---@type table<string, any>\n  typed = { b = require(\"ext\").b },\n\
             \x20 v = { a = require(\"_p\") } }\nreturn M\n",
        ),
        ROUND,
        (
            "src/_p.lua",
            "local M = {}\n--- Q.\nfunction M.q() end\nreturn M\n",
        ),
    ]);
    assert_eq!(find(&items, "geo.t.q").docs.as_deref(), Some("Q."));
    assert_eq!(
        leads_to(&items, "geo.t.area").as_deref(),
        Some("geo.round.area")
    );
    let typed = find(&items, "geo.u.typed");
    assert_eq!(typed.ty.as_deref(), Some("table<string, any>"));
    assert!(!shown(&items).contains(&"geo.u.v".to_owned()));
}

/// Also where what holds them is documented elsewhere.
#[test]
fn no_name_in_what_moves_leads_to_itself() {
    for holder in ["M.t = {}\n", "---@class T\nM.t = {}\n"] {
        let a = format!(
            "local M = {{}}\n{holder}M.t.K = require(\"_b\").K\nM.t.h = require(\"_b\").h\nreturn M\n"
        );
        let (items, _) = extract(&[
            (
                "src/geo.lua",
                "local M = {}\nM.a = require(\"_a\").t\nM.a.h = require(\"_b\").h\nreturn M\n",
            ),
            ("src/_a.lua", &a),
            (
                "src/_b.lua",
                "local M = {}\n---@class _b.K\nM.K = {}\n--- H.\nfunction M.h() end\nreturn M\n",
            ),
        ]);
        let mut all = shown(&items);
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count, "{all:?}");
        for item in items.iter().flat_map(Item::walk) {
            assert_ne!(item.reexport_of.as_ref(), Some(&item.path), "{all:?}");
        }
        let docs: Vec<_> = items
            .iter()
            .flat_map(Item::walk)
            .filter_map(|i| i.docs.as_deref())
            .collect();
        assert_eq!(docs, ["H."]);
    }
}

#[test]
fn a_text_over_the_name_of_a_type_goes_to_it() {
    for own in ["", "--- Own.\n"] {
        let sub = format!("{own}---@class K.Sub\nlocal Sub = {{}}\nreturn Sub\n");
        let (items, _) = extract(&[
            (
                "src/k.lua",
                "---@class K\nlocal K = {}\n--- About it.\nK.Sub = require(\"sub\")\nreturn K\n",
            ),
            ("src/sub.lua", &sub),
        ]);
        let expected = if own.is_empty() { "About it." } else { "Own." };
        assert_eq!(find(&items, "K.Sub").docs.as_deref(), Some(expected));
    }
}

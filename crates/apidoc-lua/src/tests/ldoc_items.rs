//! What LDoc's comments make of a file: modules by name, sections, types,
//! tables, and items without code.

use super::*;

fn extract_ldoc(files: &[(&str, &str)]) -> (Extracted, Vec<String>) {
    let settings = json!({"paths": ["src"], "annotations": "ldoc"});
    let found = extract_with(files, &settings).unwrap();
    let problems = messages(&found);
    (found, problems)
}

/// What the module `m` with the source `source` gives, without a problem.
fn read(source: &str) -> Extracted {
    let (found, problems) = extract_ldoc(&[("src/m.lua", source)]);
    assert_eq!(problems, [""; 0], "{source}");
    found
}

/// Each item but modules: its kind, signature and text.
fn shown(items: &[Item]) -> Vec<String> {
    let all = items.iter().flat_map(Item::walk);
    let all = all.filter(|i| i.kind != ItemKind::Module);
    all.map(|i| {
        let docs = i.docs.as_deref().unwrap_or_default().replace('\n', "/");
        format!("{} {} | {docs}", i.kind.label(), signature(i))
    })
    .collect()
}

#[test]
fn a_module_has_the_name_of_its_tag() {
    for tag in ["module", "script", "submodule"] {
        let source =
            format!("--- Text.\n-- @{tag} a.b\nlocal M = {{}}\nfunction M.f() end\nreturn M");
        assert_eq!(names(&read(&source).items), ["a.b", "a.b.f"], "{tag}");
        let source = format!("--- Text.\n-- @{tag}\nlocal M = {{}}\nreturn M");
        assert_eq!(names(&read(&source).items), ["m"], "{tag}");
    }
}

#[test]
fn a_submodule_is_more_of_the_module() {
    let (found, problems) = extract_ldoc(&[
        (
            "src/a.lua",
            "--- More.\n-- @submodule b\nlocal M = {}\n--- G.\nfunction M.g() end\nreturn M",
        ),
        (
            "src/b.lua",
            "--- B.\n-- @module b\nlocal M = {}\n--- F.\nfunction M.f() end\nreturn M",
        ),
    ]);
    assert_eq!(problems, [""; 0]);
    let mut found_names = names(&found.items);
    found_names.sort();
    assert_eq!(found_names, ["b", "b.f", "b.g"]);
    assert_eq!(find(&found.items, "b").docs.as_deref(), Some("B."));
}

#[test]
fn a_class_module() {
    let source = "--- A stack.\n-- @classmod Stack\nlocal Stack = {}\n--- Adds.\n\
                  function Stack:push(v) end\nreturn Stack";
    let (found, _) = extract_ldoc(&[("src/stack.lua", source)]);
    assert_eq!(
        shown(&found.items),
        [
            "class class Stack | A stack.",
            "method Stack:push(v) | Adds."
        ]
    );
    // One that is the module.
    let (found, _) = extract_ldoc(&[("src/Stack.lua", source)]);
    assert_eq!(names(&found.items), ["Stack", "Stack.push"]);
    assert_eq!(
        find(&found.items, "Stack").docs.as_deref(),
        Some("A stack.")
    );
    let unnamed = source.replace("@classmod Stack", "@classmod");
    let (found, _) = extract_ldoc(&[("src/Stack.lua", &unnamed)]);
    assert_eq!(names(&found.items), ["Stack", "Stack.push"]);
}

/// A section's name is its group's, its first sentence the title.
#[test]
fn sections_are_groups() {
    let source = "--- M.\n-- @module m\nlocal M = {}\n\n\
        --- Files.\n-- @section files\n\n--- Reads.\nfunction M.read() end\nfunction M.plain() end\n\n\
        --- For the net.\n-- All of it. See @{read}.\n-- @section net more words\n\n\
        --- Sends.\nfunction M.send() end\n\n\
        --- Closes.\n-- @within files\nfunction M.close() end\n\
        --- Opens.\n-- @within For the net\nfunction M.open() end\n\n\
        --- @section end\n\n--- Alone.\nfunction M.alone() end\nreturn M";
    let found = read(source);
    let groups: Vec<(String, String)> = found.items[0]
        .members
        .iter()
        .map(|i| (i.name().to_owned(), i.groups.join(",")))
        .collect();
    let expected = [
        ("read", "files"),
        ("plain", "files"),
        ("send", "net"),
        ("close", "files"),
        ("open", "net"),
        ("alone", ""),
    ];
    assert_eq!(groups, expected.map(|(a, b)| (a.to_owned(), b.to_owned())));
    let [files, net] = &found.groups[..] else {
        panic!("{:?}", found.groups)
    };
    assert_eq!(
        (files.name.as_str(), files.title.as_deref()),
        ("files", Some("Files"))
    );
    assert_eq!(files.docs, None);
    assert_eq!(
        (net.name.as_str(), net.title.as_deref()),
        ("net", Some("For the net"))
    );
    assert!(net.docs.as_deref().unwrap().starts_with("All of it. See "));
    assert_eq!(net.docs_nodes.len(), 1);
    assert_eq!(net.scope, ["m"]);
    let location = net.location.as_ref().unwrap();
    assert_eq!(
        (location.file.as_str(), location.line),
        ("src/m.lua", Some(12))
    );
    for span in &net.docs_map {
        let docs = &net.docs.as_deref().unwrap()[span.text[0] as usize..span.text[1] as usize];
        let from = &source[span.source[0] as usize..span.source[1] as usize];
        assert!(docs == from || from == "@{read}", "{docs:?} {from:?}");
    }
}

#[test]
fn titles_of_sections() {
    for (text, title, docs) in [
        ("One. Two.", "One", "Two."),
        ("One? Two.", "One?", "Two."),
        ("One\n-- goes on.\n-- Two.", "One goes on", "Two."),
        ("One\n--\n-- Two", "One", "Two"),
        ("One 1.5 two", "One 1.5 two", ""),
        ("See @{f} and @{f|this}. Two.", "See f and this", "Two."),
    ] {
        let found = read(&format!(
            "local M = {{}}\nM.a = 1\n--- {text}\n-- @section s\nreturn M"
        ));
        let group = &found.groups[0];
        assert_eq!(group.title.as_deref(), Some(title), "{text}");
        assert_eq!(group.docs.as_deref().unwrap_or_default(), docs, "{text}");
    }
    // No title is none.
    let found = read("local M = {}\nM.a = 1\n--- @section s\nreturn M");
    assert_eq!(found.groups.len(), 0);
}

#[test]
fn a_type_is_a_class_of_the_module() {
    let source = "--- M.\n-- @module m\nlocal M = {}\n\n--- Holds values.\n-- @type Stack\n\
        -- @field size how many\nlocal Stack = {}\nStack.__index = Stack\n\n\
        --- Makes one.\n-- @treturn Stack\nfunction M.new() end\n\n\
        --- Adds.\nfunction Stack:push(v) end\n\n\
        --- @type end\n\n--- Joins.\n-- @tparam Stack a\n-- @tparam m.Stack b\nfunction M.join(a, b) end\nreturn M";
    let found = read(source);
    assert_eq!(
        shown(&found.items),
        [
            "class class m.Stack | Holds values.",
            "field m.Stack.size | how many",
            "function m.Stack.new(): Stack | Makes one.",
            "method m.Stack:push(v) | Adds.",
            "function m.join(a: Stack, b: m.Stack) | Joins."
        ]
    );
    for path in ["m.join", "m.Stack.new"] {
        let links = &find(&found.items, path).signature.as_ref().unwrap().links;
        assert!(!links.is_empty(), "{path}");
        assert!(
            links.iter().all(|l| l.target == ["m", "Stack"]),
            "{links:?}"
        );
    }
}

/// The type may be over another table, and its table in the module.
#[test]
fn where_the_methods_of_a_type_are() {
    for source in [
        "local M = {}\n--- S.\n-- @type S\n\nlocal mt = {}\n--- Adds.\nfunction mt:push() end\nreturn M",
        "local M = {}\n--- S.\n-- @type S\n\nlocal mt = {__index = {\n--- Adds.\npush = function() end}}\nreturn M",
        "local M = {}\nlocal S = {}\n--- S.\n-- @type S\n\n--- Adds.\nfunction S:push() end\nreturn M",
        "local M = {}\nM.S = {}\n--- S.\n-- @type S\n\n--- Adds.\nfunction M.S:push() end\nreturn M",
        "local M = {}\n--- S.\n-- @type S\nlocal S = {}\n--- Adds.\nfunction S:push() end\nM.S = S\nreturn M",
    ] {
        let found = read(source);
        assert_eq!(names(&found.items), ["m", "m.S", "m.S.push"], "{source}");
        assert_eq!(find(&found.items, "m.S").kind, ItemKind::Class);
    }
    // Not what is said to be elsewhere, nor a function of the file alone.
    let source = "local M = {}\n--- S.\n-- @type S\n\n--- A.\n-- @within Other\nfunction M.a() end\n\
                  --- B.\nlocal function b() end\nreturn M";
    let found = read(source);
    assert_eq!(names(&found.items), ["m", "m.S", "m.a"]);
    assert_eq!(find(&found.items, "m.a").groups, ["Other"]);
}

#[test]
fn types_of_two_modules() {
    let source = "local M = {}\n--- T.\n-- @type Options\nlocal T = {}\n--- F.\n-- @tparam Options o\n\
                  -- @within x\nfunction M.f(o) end\nreturn M";
    let (found, _) = extract_ldoc(&[("src/a.lua", source), ("src/b.lua", source)]);
    let all = names(&found.items);
    for module in ["a", "b"] {
        assert!(all.contains(&format!("{module}.Options")), "{all:?}");
        let item = find(&found.items, &format!("{module}.f"));
        let links = &item.signature.as_ref().unwrap().links;
        assert_eq!(links[0].target, [module, "Options"]);
    }
}

#[test]
fn functions_without_code() {
    let source = "--- M.\n-- @module m\n\n--- Adds.\n-- @function add\n-- @int a\n-- @number[opt] b\n-- @treturn int\n\n\
        --- Adds more.\n-- @function M.more\n-- @param ...\n\n\
        --- Hidden.\n-- @lfunction hide\n\n\
        --- S.\n-- @type S\n\n--- Pushes.\n-- @function push\n\n--- Makes.\n-- @function new\n-- @constructor\n\n\
        --- Pops.\n-- @function S:pop\n";
    let found = read(source);
    assert_eq!(
        shown(&found.items),
        [
            "function m.add(a: integer, b?: number): int | Adds.",
            "function m.more(...) | Adds more.",
            "function m.hide() | Hidden.",
            "class class m.S | S.",
            "method m.S:push() | Pushes.",
            "function m.S.new() | Makes.",
            "method m.S:pop() | Pops."
        ]
    );
    assert_eq!(find(&found.items, "m.hide").visibility, Visibility::Private);
    let location = find(&found.items, "m.add").location.as_ref().unwrap();
    assert_eq!(location.line, Some(4));
}

/// A comment with a name is of that, wherever it is.
#[test]
fn a_name_is_not_of_other_code() {
    let source = "local M = {}\n--- Adds.\n-- @function add\nfor i = 1, 2 do M[i] = i end\n\n\
        --- Subtracts.\n-- @function sub\n-- @param a\nM.sub = wrap(M.add)\n\n\
        --- Named.\n-- @function M.named\nfunction M.named(x) end\n\n\
        --- Old.\n-- @class function\n-- @name old\n-- @param y\nM.other = 1\nreturn M";
    assert_eq!(
        shown(&read(source).items),
        [
            "function m.add() | Adds.",
            "function m.sub(a) | Subtracts.",
            "function m.named(x) | Named.",
            "function m.old(y) | Old.",
            "variable m.other = 1 | "
        ]
    );
}

#[test]
fn tables_and_their_fields() {
    let source = "local M = {}\n--- Options.\n-- @table options\n-- @field[opt=1] size how big\n-- @tfield string name what for\n\
        -- @param kind which\n\n\
        --- Defaults.\n-- @table defaults\nM.defaults = {\n  size = 1, -- number: how big\n  name = 'a', -- what for: me\n              -- and why\n  other = {} -- last\n}\n\n\
        --- Named.\n-- @field a the first\nM.named = {\n  a = 1, -- not this\n  b = 2,\n}\n\n\
        M.silent = {\n  a = 1, -- not this\n}\nreturn M";
    assert_eq!(
        shown(&read(source).items),
        [
            "variable m.options | Options.",
            "variable m.options.size = 1 | how big",
            "variable m.options.name: string | what for",
            "variable m.options.kind | which",
            "variable m.defaults | Defaults.",
            "variable m.defaults.size: number = 1 | how big",
            "variable m.defaults.name = 'a' | what for: me/and why",
            "variable m.defaults.other | last",
            "variable m.named | Named.",
            "variable m.named.a = 1 | the first",
            "variable m.silent | "
        ]
    );
}

#[test]
fn comments_after_parameters() {
    let source = "local M = {}\n--- F.\nfunction M.f(\n  a, -- number: the first\n  b, -- the\n     -- second\n  c -- ?string: last\n) end\n\
        --- G.\n-- @param a A.\nfunction M.g(a, -- not this\n  b) end\n\
        function M.h(a -- number: nor this\n) end\nreturn M";
    assert_eq!(
        shown(&read(source).items),
        [
            "function m.f(a: number, b, c: string?) | F.//@param a the first/@param b the/second/@param c last",
            "function m.g(a, b) | G.//@param a A.",
            "function m.h(a) | "
        ]
    );
}

/// What a file that returns nothing documents: its globals.
#[test]
fn a_file_that_returns_nothing() {
    let source = "--- M.\nmodule('m', package.seeall)\n\n--- F.\nfunction f(a) end\n\nfunction silent() end\n\n--- L.\nlocal function l() end\n\n--- V.\nV = 1";
    let found = read(source);
    assert_eq!(names(&found.items), ["m", "m.f", "m.V"]);
    // The table the module is in.
    let source = "--- M.\n-- @module m\n-- @alias T\n\nT = {}\n--- F.\nfunction T.f() end";
    assert_eq!(names(&read(source).items), ["m", "m.f"]);
}

/// What a local function documents is of the place it is written at, not of
/// where it is exported.
#[test]
fn locals_given_at_the_end() {
    let source = "--- M.\n-- @module m\n\n--- Text.\n-- @section text\n\n--- Pads.\nlocal function pad(s) end\n\n\
        --- Numbers.\n-- @section num\n\n--- Rounds.\nlocal function round(n) end\n\n\
        --- S.\n-- @type S\n\n--- Pushes.\nlocal function push() end\n\n--- @section end\n";
    for end in [
        "return {pad = pad, round = round, push = push}",
        "local M = {}\nM.pad = pad\nM.round = round\nM.push = push\nreturn M",
    ] {
        let found = read(&format!("{source}{end}"));
        assert_eq!(find(&found.items, "m.pad").groups, ["text"], "{end}");
        assert_eq!(find(&found.items, "m.round").groups, ["num"], "{end}");
        assert_eq!(find(&found.items, "m.S.push").name(), "push", "{end}");
    }
}

#[test]
fn named_over_a_local_of_that_name() {
    let source = "--- M.\n-- @module m\nlocal M = {}\n\n--- Adds.\n-- @function add\nlocal function add(a, -- int: one\n  b) end\n\n\
        --- Constants.\n-- @table constants\nlocal constants = {\n  A = 1, -- first\n  B = 2\n}\n\n\
        --- Settings.\n-- @table settings\nM._cfg = {\n  a = 1, -- the a\n}\n\n\
        --- Given.\n-- @function given\nlocal function given() end\nM.given = given\nreturn M";
    let mut all = shown(&read(source).items);
    all.retain(|item| !item.contains("_cfg"));
    assert_eq!(
        all,
        [
            "function m.add(a: int, b) | Adds.//@param a one",
            "variable m.constants | Constants.",
            "variable m.constants.A = 1 | first",
            "variable m.settings | Settings.",
            "variable m.settings.a = 1 | the a",
            "function m.given() | Given."
        ]
    );
}

/// The parser takes some of LDoc's tags for its own.
#[test]
fn a_tag_on_the_first_line() {
    for item in [
        "--- Adds.\n-- @function add",
        "--- Adds.\nfunction add(x) end",
    ] {
        let found = read(&format!("--- @module b\n\n{item}\n"));
        assert_eq!(names(&found.items), ["b", "b.add"]);
    }
}

#[test]
fn named_functions_of_a_class_module() {
    let source = "--- E.\n-- @classmod E\nlocal E = {}\n\n--- A.\n-- @function run\n\n--- B.\n-- @function E:go\n\n\
        --- C.\n-- @function E.of\n\n--- D.\n-- @function new\n-- @constructor\nreturn E";
    assert_eq!(
        shown(&read(source).items),
        [
            "class class E | E.",
            "method E:run() | A.",
            "method E:go() | B.",
            "function E.of() | C.",
            "function E.new() | D."
        ]
    );
    let source = "--- M.\n-- @module m\n\n--- A.\n-- @function M:go\n";
    assert_eq!(shown(&read(source).items), ["method m:go() | A."]);
}

#[test]
fn types_of_other_files() {
    let (found, problems) = extract_ldoc(&[
        (
            "src/a.lua",
            "--- S.\n-- @module s\nlocal M = {}\n--- T.\n-- @type T\nlocal T = {}\nreturn M",
        ),
        (
            "src/b.lua",
            "--- More.\n-- @submodule s\nlocal M = {}\n--- F.\n-- @tparam T t\nfunction M.f(t) end\nreturn M",
        ),
        (
            "src/list.lua",
            "--- L.\n-- @classmod pl.List\nlocal List = {}\n\n--- About. See @{append}.\n-- @section edit\n\n\
             --- Appends.\n-- @tparam List o\nfunction List:append(o) end\nreturn List",
        ),
    ]);
    assert_eq!(problems, [""; 0]);
    let target = |path: &str| {
        let item = find(&found.items, path);
        item.signature.as_ref().unwrap().links[0].target.clone()
    };
    assert_eq!(target("s.f"), ["s", "T"]);
    assert_eq!(target("pl.List.append"), ["pl.List"]);
    assert_eq!(found.groups[0].scope, ["pl.List"]);
}

#[test]
fn a_type_is_not_of_a_table_inside_another() {
    let source = "local M = {}\nM.internal = {Stack = {x = 1}}\nlocal cfg = {Stack = {y = 1}}\n\n\
        --- S.\n-- @type Stack\n\n--- Pushes.\nfunction M.push() end\nreturn M";
    let found = read(source);
    let all = names(&found.items);
    assert_eq!(all, ["m", "m.internal", "m.Stack", "m.Stack.push"]);
}

/// Nothing is left where what is in a type was.
#[test]
fn a_table_whose_names_are_in_a_type() {
    let source =
        "--- M.\n-- @module m\n\n--- O.\n-- @type Obj\n\n--- Trims.\nfunction string.trim(s) end";
    assert_eq!(names(&read(source).items), ["m", "m.Obj", "m.Obj.trim"]);
}

/// `---@field` over a table is of a class, and there is none.
#[test]
fn annotations_of_a_table_are_as_before() {
    let source =
        "local M = {}\n---Opts.\n---@field size integer how big\nM.opts = {size = 1}\nreturn M";
    let found = extract_with(&[("src/m.lua", source)], &json!({"paths": ["src"]})).unwrap();
    assert_eq!(names(&found.items), ["m", "m.opts"]);
}

#[test]
fn many_types() {
    let mut source = "local M = {}\n".to_owned();
    for i in 0..3000 {
        source += &format!(
            "--- T.\n-- @type T{i}\n\n--- F.\n-- @tparam T{i} a\nfunction M.f{i}(a) end\n"
        );
    }
    source += "return M";
    let found = read(&source);
    assert_eq!(found.items[0].members.len(), 3000);
}

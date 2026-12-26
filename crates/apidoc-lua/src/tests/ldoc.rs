//! What LDoc's comments say, with `annotations = "ldoc"`.

use super::*;

/// The items of the module `m` with the source `source`, and the problems.
fn read(source: &str) -> (Vec<Item>, Vec<String>) {
    let settings = json!({"paths": ["src"], "annotations": "ldoc"});
    let found = extract_with(&[("src/m.lua", source)], &settings).unwrap();
    let problems = messages(&found);
    (found.items, problems)
}

/// The function `f` with the parameters `params` under `comment`, and all
/// signatures of it.
fn function(comment: &str, params: &str) -> (Item, Vec<String>) {
    let source = format!("local M = {{}}\n\n{comment}\nfunction M.f({params}) end\n\nreturn M\n");
    let (items, problems) = read(&source);
    assert_eq!(problems, [""; 0], "{comment}");
    let item = find(&items, "m.f").clone();
    let shown = if item.overloads.is_empty() {
        vec![signature(&item)]
    } else {
        item.overloads.iter().map(signature).collect()
    };
    (item, shown)
}

fn docs(comment: &str, params: &str) -> String {
    function(comment, params).0.docs.unwrap_or_default()
}

fn signature_with(comment: &str, params: &str) -> String {
    let (_, shown) = function(comment, params);
    assert_eq!(shown.len(), 1, "{shown:?}");
    shown.into_iter().next().unwrap()
}

#[test]
fn a_comment_is_all_its_lines() {
    for comment in [
        "--- One.\n-- Two.\n--\n--   Three.",
        "---\n-- One.\n-- Two.\n--\n--   Three.",
        "-----------\n-- One.\n-- Two.\n--\n--   Three.\n-----------",
        "--[[-- One.\nTwo.\n\n  Three.\n]]",
        "--[==[---\nOne.\nTwo.\n\n  Three.\n]==]",
        "-- Not this.\n--- One.\n-- Two.\n--\n--   Three.",
    ] {
        assert_eq!(docs(comment, ""), "One.\nTwo.\n\n  Three.", "{comment}");
    }
    for comment in ["-- One.", "--[[ One. ]]", "--- One. ---"] {
        assert_eq!(docs(comment, ""), "", "{comment}");
    }
}

#[test]
fn text_knows_its_place() {
    let source =
        "local M = {}\n--- One.\n-- Two.\n-- @param a Three.\nfunction M.f(a) end\nreturn M";
    let (items, _) = read(source);
    let item = find(&items, "m.f");
    let docs = item.docs.as_deref().unwrap();
    for word in ["One.", "Two.", "Three."] {
        let at = u32::try_from(docs.find(word).unwrap()).unwrap();
        let span = item.docs_map.iter();
        let mut span = span.filter(|s| s.text[0] <= at && at < s.text[1]);
        let span = span.next().unwrap();
        let start = usize::try_from(span.source[0] + at - span.text[0]).unwrap();
        assert!(source[start..].starts_with(word), "{word}");
    }
}

#[test]
fn parameters() {
    let comment = "--- F.\n-- @tparam Square s the shape,\n--   a square\n-- @number by\n\
                   -- @param c any\n-- @tparam {string,...} ... more";
    assert_eq!(
        signature_with(comment, "s, by, c, ..."),
        "m.f(s: Square, by: number, c, ...: {string,...})"
    );
    assert_eq!(
        docs(comment, "s, by, c, ..."),
        "F.\n\n@param s the shape,\na square\n@param c any\n@param ... more"
    );
}

#[test]
fn types() {
    for (tag, ty) in [
        ("@string a", "string"),
        ("@number a", "number"),
        ("@int a", "integer"),
        ("@bool a", "boolean"),
        ("@func a", "function"),
        ("@tab a", "table"),
        ("@thread a", "thread"),
        ("@param[type=Square] a", "Square"),
        ("@tparam ?string a", "string?"),
        ("@tparam ?string|number a", "string|number"),
        ("@tparam ?|nil|string a", "nil|string"),
        ("@tparam !string a", "string"),
        (
            "@tparam {name=string, size=int} a",
            "{name=string, size=int}",
        ),
    ] {
        let shown = signature_with(&format!("--- F.\n-- {tag} text"), "a");
        assert_eq!(shown, format!("m.f(a: {ty})"), "{tag}");
    }
}

#[test]
fn types_are_links() {
    let source = "local M = {}\n---\n-- @tparam {Square,...} a\n-- @tparam {Square=Round} b\n\
                  -- @treturn ?Round\nfunction M.f(a, b) end\nreturn M";
    let (items, _) = read(source);
    let item = find(&items, "m.f");
    let links = &item.signature.as_ref().unwrap().links;
    let shown = signature(item);
    let names: Vec<&str> = links
        .iter()
        .map(|l| &shown[l.at[0] as usize..l.at[1] as usize])
        .collect();
    // The name of a field is no type.
    assert_eq!(names, ["Square", "Round", "Round"]);
}

#[test]
fn optional_parameters() {
    for (tags, expected) in [
        ("@param a\n-- @param[opt] b", "m.f(a, b?)"),
        ("@param[opt] a\n-- @param[optchain] b", "m.f(a?, b?)"),
        (
            "@string a\n-- @number[opt=2] b",
            "m.f(a: string, b: number = 2)",
        ),
        (
            "@param[opt=''] a\n-- @tparam[opt] ?int b",
            "m.f(a = '', b?: int?)",
        ),
    ] {
        let comment = format!("--- F.\n-- {tags}");
        assert_eq!(signature_with(&comment, "a, b"), expected, "{tags}");
    }
}

#[test]
fn fields_of_a_parameter() {
    let comment = "--- F.\n-- @tab opts how\n-- @string opts.name the name\n\
                   -- @int[opt=2] opts.size the size\n-- @param[opt] opts.other";
    assert_eq!(signature_with(comment, "opts"), "m.f(opts: table)");
    assert_eq!(
        docs(comment, "opts"),
        "F.\n\n@param opts how\n@param {string} opts.name the name\n\
         @param {integer} [opts.size=2] the size\n@param [opts.other]"
    );
}

#[test]
fn returned_values() {
    let one = "--- F.\n-- @treturn Square the new one";
    assert_eq!(signature_with(one, ""), "m.f(): Square");
    assert_eq!(docs(one, ""), "F.\n\n@returns the new one");
    // The signature says it all.
    assert_eq!(docs("--- F.\n-- @treturn Square", ""), "F.");
    let several = "--- F.\n-- @treturn int the width\n-- @return the height";
    assert_eq!(signature_with(several, ""), "m.f(): (int, any)");
    assert_eq!(
        docs(several, ""),
        "F.\n\n@returns\n- the width\n- the height"
    );
    assert_eq!(signature_with("--- F.\n-- @return a thing", ""), "m.f()");
}

#[test]
fn groups_of_returned_values() {
    let comment = "--- F.\n-- @param a\n-- @treturn[1] Square the new one\n\
                   -- @return[2] nil\n-- @treturn[2] string why not";
    let (item, shown) = function(comment, "a");
    assert_eq!(shown, ["m.f(a): Square", "m.f(a): (nil, string)"]);
    assert_eq!(
        item.overloads[0].docs.clone().unwrap(),
        "F.\n\n@returns\n- the new one\n- or:\n  - ``nil``\n  - why not"
    );
    let error = "--- F.\n-- @treturn Square the new one\n-- @error why not";
    let (item, shown) = function(error, "");
    assert_eq!(shown, ["m.f(): Square", "m.f(): (nil, string)"]);
    assert_eq!(
        item.overloads[0].docs.clone().unwrap(),
        "F.\n\n@returns\n- the new one\n- or:\n  - ``nil``\n  - why not"
    );
}

#[test]
fn a_method_with_groups_has_no_self() {
    let source = "local M = {}\n--- F.\n-- @treturn[1] int\n-- @treturn[2] nil\n\
                  function M:f() end\nreturn M";
    let (items, problems) = read(source);
    assert_eq!(problems, [""; 0]);
    let shown: Vec<String> = find(&items, "m.f")
        .overloads
        .iter()
        .map(signature)
        .collect();
    assert_eq!(shown, ["m:f(): int", "m:f(): nil"]);
}

#[test]
fn other_tags() {
    let comment = "--- F.\n-- @usage local a = f()\n--   a()\n-- @raise if it is wrong\n\
                   -- @see g, Square:side\n-- @release 2\n-- @author Me\n-- @todo more\n\
                   -- @fixme this\n-- @export\n-- @set no_summary=true";
    assert_eq!(
        docs(comment, ""),
        "F.\n\n@throws if it is wrong\n@see g, Square:side\n@Release 2\n@author Me\n\
         @todo more\n@Fixme this\n@example\n```lua\nlocal a = f()\na()\n```"
    );
    let fenced = "--- F.\n-- @usage\n-- Like so:\n--\n-- ```lua\n-- f()\n-- ```";
    assert_eq!(
        docs(fenced, ""),
        "F.\n\n@example Like so:\n\n```lua\nf()\n```"
    );
    // The text of a comment may be after a tag of this name.
    assert_eq!(
        docs("---\n-- @summary F.\n-- @description G.", ""),
        "F.\n\nG."
    );
}

#[test]
fn tags_in_code_are_text() {
    let comment = "--- F.\n--\n-- ```lua\n-- @tparam int a\n-- ```\n-- @param a A.";
    assert_eq!(
        docs(comment, "a"),
        "F.\n\n```lua\n@tparam int a\n```\n\n@param a A."
    );
    assert_eq!(docs("--- F.\n-- me@tparam.org", ""), "F.\nme@tparam.org");
}

#[test]
fn references() {
    let comment = "--- See @{g}, @{Square:side|its side} and @{\\g}.\n-- @param a like @{g}";
    let (item, _) = function(comment, "a");
    let nodes: Vec<_> = item.docs_nodes.iter().collect();
    let shown: Vec<(String, Option<String>, &str)> = nodes
        .iter()
        .map(|n| match &n.node {
            lsdocs_apidoc::DocNode::Role { target, title, .. } => {
                (target.clone(), title.clone(), n.original.as_str())
            }
            other => panic!("{other:?}"),
        })
        .collect();
    let title = |t: &str| Some(t.to_owned());
    assert_eq!(
        shown,
        [
            ("g".into(), None, "@{g}"),
            (
                "Square:side".into(),
                title("its side"),
                "@{Square:side|its side}"
            ),
            ("g".into(), None, "@{g}"),
        ]
    );
    assert!(item.docs.unwrap().contains(" and @{g}."));
}

#[test]
fn local_is_private() {
    for tag in ["@local", "@private"] {
        let (item, _) = function(&format!("--- F.\n-- {tag}"), "");
        assert_eq!(item.visibility, Visibility::Private);
    }
}

#[test]
fn the_text_of_a_module() {
    let (items, problems) = read("--- Shapes.\n-- More.\n-- @module m\n\nlocal M = {}\nreturn M");
    assert_eq!(problems, [""; 0]);
    assert_eq!(items[0].docs.as_deref(), Some("Shapes.\nMore."));
}

#[test]
fn a_parameter_it_does_not_have() {
    let (_, problems) = read("local M = {}\n--- F.\n-- @string b\nfunction M.f(a) end\nreturn M");
    assert_eq!(problems, ["src/m.lua:3: `M.f` has no parameter `b`"]);
}

#[test]
fn the_setting_is_of_a_path() {
    let ldoc = "local M = {}\n--- F.\n-- @string a\nfunction M.f(a) end\nreturn M";
    let cats = "local M = {}\n--- F.\n---@param a string\nfunction M.f(a) end\nreturn M";
    let files = [
        ("src/new.lua", cats),
        ("src/old/a.lua", ldoc),
        ("src/old/new/b.lua", cats),
        ("src/older.lua", cats),
    ];
    let settings = json!({"paths": [
        "src",
        {"path": "./src/old/", "annotations": "ldoc"},
        {"path": "src/old/new", "annotations": "luacats"},
    ]});
    let found = extract_with(&files, &settings).unwrap();
    assert_eq!(messages(&found), [""; 0]);
    assert_eq!(
        signatures(&found.items),
        [
            "new.f(a: string)",
            "old.a.f(a: string)",
            "old.new.b.f(a: string)",
        ]
        .into_iter()
        .chain(["older.f(a: string)"])
        .collect::<Vec<_>>()
    );
    for (settings, message) in [
        (
            json!({"paths": ["src"], "annotations": "x"}),
            "`annotations` must be `luacats` or `ldoc`, not `x`",
        ),
        (
            json!({"paths": [{"path": "src", "annotations": 1}]}),
            "`annotations` must be a string",
        ),
    ] {
        assert_eq!(extract_with(&files, &settings).unwrap_err(), message);
    }
}

#[test]
fn tags_of_ldoc_without_the_setting() {
    let ldoc = "local M = {}\n--- F.\n-- @tparam string a\nfunction M.f(a) end\nreturn M";
    let block = "--[[--\nM.\n@classmod b\n]]\nreturn {}";
    let (_, problems) = extract(&[("src/a.lua", ldoc), ("src/b.lua", block)]);
    assert_eq!(
        problems,
        [
            "src/a.lua:3: `@tparam` is a tag of LDoc, whose comments are read with the setting \
          `annotations = \"ldoc\"`"
        ]
    );
    let (_, problems) = extract(&[("src/b.lua", block)]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    // Not in code or text.
    let text = "--- Like `@tparam`, and\n--- ```\n--- @tparam x\n--- ```\nlocal M = {}\nreturn M";
    assert_eq!(extract(&[("src/a.lua", text)]).1, [""; 0]);
}

#[test]
fn a_fence_on_the_line_of_a_tag() {
    let comment = "--- F.\n-- @usage ```lua\n-- @f()\n-- ```\n-- @tparam int a A.\n-- @treturn int";
    assert_eq!(signature_with(comment, "a"), "m.f(a: int): int");
    assert_eq!(
        docs(comment, "a"),
        "F.\n\n@param a A.\n@example\n```lua\n@f()\n```"
    );
}

#[test]
fn a_block_closed_after_dashes() {
    for comment in [
        "--[[--\nF text.\n--]]",
        "--[[-- F text. --]]",
        "--[[--\nF text.\n----]]",
    ] {
        assert_eq!(docs(comment, ""), "F text.", "{comment}");
    }
    assert_eq!(
        docs("--[[--\nF.\n@tparam int a the a\n--]]", "a"),
        "F.\n\n@param a the a"
    );
}

#[test]
fn mistakes_in_code_are_reported() {
    for source in [
        "local M = {}\n--[[-- F.\nfunction M.f() end\nreturn M",
        "local x = -- foo",
        "local t = { 1, 2 -- two",
    ] {
        let problems = read(source).1;
        assert_eq!(problems.len(), 1, "{source}");
        assert!(!problems[0].contains("annotation"), "{problems:?}");
    }
    assert_eq!(
        read("--- F.\n-- @param\n-- @type\nlocal M = {}\nreturn M").1,
        [""; 0]
    );
}

#[test]
fn an_entry_that_says_nothing_is_read_as_the_one_around_it() {
    let ldoc = "local M = {}\n--- F.\n-- @string a\nfunction M.f(a) end\nreturn M";
    for paths in [
        json!([{"path": "./", "annotations": "ldoc"}, "src/old"]),
        json!([{"path": "src", "annotations": "ldoc"}, {"path": "src/old", "doc_format": "rst"}]),
        json!(["src", {"path": "src", "annotations": "ldoc"}]),
    ] {
        let found = extract_with(&[("src/old/a.lua", ldoc)], &json!({"paths": paths})).unwrap();
        let shown = signatures(&found.items);
        assert!(shown[0].ends_with("a.f(a: string)"), "{paths}: {shown:?}");
    }
}

#[test]
fn no_hint_if_the_setting_is_there() {
    let source = "---@section F\nlocal M = {}\nreturn M";
    for settings in [
        json!({"paths": ["src"], "annotations": "luacats"}),
        json!({"paths": [{"path": "src", "annotations": "luacats"}]}),
    ] {
        let found = extract_with(&[("src/a.lua", source)], &settings).unwrap();
        assert_eq!(messages(&found), [""; 0]);
    }
}

#[test]
fn the_text_of_a_module_over_code() {
    let source = "--- Shapes.\n-- @module m\nlocal util = require 'util'\n\n\
                  local M = {}\nM.util = util\nreturn M";
    let (items, _) = read(source);
    assert_eq!(items[0].docs.as_deref(), Some("Shapes."));
    assert_eq!(find(&items, "m.util").docs, None);
}

#[test]
fn a_blank_line_before_the_code() {
    let source = "--- M.\n\nlocal M = {}\n--- F.\n\nfunction M.f() end\n\
                  --- Not here.\n-- @function g\n\nfunction M.h() end\nreturn M";
    let (items, _) = read(source);
    assert_eq!(items[0].docs.as_deref(), Some("M."));
    assert_eq!(find(&items, "m.f").docs.as_deref(), Some("F."));
    assert_eq!(find(&items, "m.h").docs, None);
}

#[test]
fn text_that_looks_like_something_else() {
    assert_eq!(docs("--- F @{} y @{ } z.", ""), "F @{} y @{ } z.");
    // Not the type of it.
    assert_eq!(
        docs("--- F.\n-- @return {x, y} it", ""),
        "F.\n\n@returns \\{x, y} it"
    );
    assert_eq!(
        docs("--- F.\n-- @raise {code} bad", ""),
        "F.\n\n@throws \\{code} bad"
    );
    let comment = "--- F.\n-- @treturn[18446744073709551615] int\n-- @error why";
    assert_eq!(function(comment, "").1.len(), 1);
}

#[test]
fn many_references_know_their_place() {
    let head: String = (0..11).map(|i| format!("-- \u{e9} @{{h{i}}}\n")).collect();
    let source = format!(
        "local M = {{}}\n---\n{head}-- @param a \u{e9} @{{first}} then @{{second}} end\n\
         function M.f(a) end\nreturn M"
    );
    let (items, _) = read(&source);
    let item = find(&items, "m.f");
    let docs = item.docs.as_deref().unwrap();
    assert_eq!(item.docs_nodes.len(), 13);
    for (i, node) in item.docs_nodes.iter().enumerate() {
        let token = lsdocs_apidoc::placeholder(i);
        let at = docs.find(&token).unwrap() as u32;
        let end = at + token.len() as u32;
        let span = item.docs_map.iter().find(|s| s.text == [at, end]).unwrap();
        let [from, to] = span.source.map(|b| b as usize);
        assert_eq!(source[from..to], node.original);
    }
    let end = docs.find(" end").unwrap() as u32;
    let span = item.docs_map.iter().find(|s| s.text[0] == end).unwrap();
    assert!(source[span.source[0] as usize..].starts_with(" end"));
}

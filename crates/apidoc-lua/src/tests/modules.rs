//! The files of `paths`, and the modules they are.

use super::*;

const EMPTY: &str = "return {}\n";

#[test]
fn modules_are_named_by_their_path() {
    let (items, problems) = extract(&[
        ("src/shapes/init.lua", EMPTY),
        ("src/shapes/round.lua", EMPTY),
        ("src/shapes/deep/er.lua", EMPTY),
        ("src/alone.lua", EMPTY),
        ("src/readme.txt", ""),
        ("src/.hidden/x.lua", EMPTY),
    ]);
    assert_eq!(problems, [""; 0]);
    assert_eq!(
        names(&items),
        ["alone", "shapes", "shapes.deep.er", "shapes.round"]
    );
    // Those in a module are its members.
    let tops: Vec<_> = items.iter().map(|i| i.qualified(".")).collect();
    assert_eq!(tops, ["alone", "shapes"]);
}

#[test]
fn entries_are_directories_and_files() {
    let files = [
        ("lib/shapes/init.lua", EMPTY),
        ("lib/shapes/round.lua", EMPTY),
        ("one.lua", EMPTY),
        ("pkg/init.lua", EMPTY),
    ];
    let of = |paths: Value| {
        let found = extract_with(&files, &json!({"paths": paths})).unwrap();
        (names(&found.items), messages(&found))
    };
    let none: Vec<String> = Vec::new();
    // A file is named for itself, or its directory.
    assert_eq!(
        of(json!(["one.lua", "pkg/init.lua"])),
        (vec!["one".to_owned(), "pkg".to_owned()], none.clone())
    );
    // An entry's own `init.lua` is named for the entry.
    assert_eq!(of(json!(["pkg"])), (vec!["pkg".to_owned()], none.clone()));
    // One inside another documents nothing new.
    let nested = json!([{"path": "lib/"}, {"path": "./lib/shapes", "doc_style": "plain"}, "lib"]);
    assert_eq!(
        of(nested),
        (vec!["shapes".to_owned(), "shapes.round".to_owned()], none)
    );
    assert_eq!(of(json!(["nope"])).1, ["no such file or directory: nope"]);
}

#[test]
fn meta_names_the_module() {
    let (items, _) = extract(&[
        ("src/a.lua", "---@meta vim.api\n"),
        ("src/b.lua", "---@meta\n"),
        ("src/c.lua", "---@meta _\n"),
    ]);
    assert_eq!(names(&items), ["b", "c", "vim.api"]);
    // Files may be of one module.
    let (items, _) = extract(&[
        ("src/a.lua", "---@meta x\n---@class A\n"),
        ("src/b.lua", "---@meta x\n--- More.\n\n---@class B\n"),
    ]);
    assert_eq!(names(&items), ["x", "A", "B"]);
    assert_eq!(items[0].docs.as_deref(), Some("More."));
}

#[test]
fn settings_are_checked() {
    let of = |settings: Value| extract_with(&[("a.lua", EMPTY)], &settings).unwrap_err();
    assert_eq!(of(json!({})), "the `paths` option is missing");
    assert!(of(json!({"paths": "a"})).starts_with("`paths` must be a list"));
    assert!(of(json!({"paths": [{"doc_style": "plain"}]})).contains("an entry has no `path`"));
    assert_eq!(
        of(json!({"paths": ["a.lua"], "version": "9"})),
        "`version` must be one of `5.1`, `5.2`, `5.3`, `5.4`, `5.5`, `jit`, not `9`"
    );
    for version in ["5.1", "5.2", "5.3", "5.4", "5.5", "jit"] {
        let settings = json!({"paths": ["a.lua"], "version": version});
        let found = extract_with(&[("a.lua", EMPTY)], &settings).unwrap();
        assert_eq!(messages(&found), [""; 0], "{version}");
    }
}

#[test]
fn the_version_says_what_parses() {
    let files = [("a.lua", "local x <const> = 7 // 2\nreturn {}\n")];
    let of = |version: &str| {
        let settings = json!({"paths": ["a.lua"], "version": version});
        messages(&extract_with(&files, &settings).unwrap())
    };
    assert_eq!(of("5.4"), [""; 0]);
    assert_eq!(of("5.1").len(), 1);
}

#[test]
fn files_and_directories_are_watched() {
    let files = [("src/a/b.lua", EMPTY)];
    let mut found = extract_with(&files, &json!({"paths": ["src", "late.lua"]})).unwrap();
    found.files.sort();
    assert_eq!(found.files, ["late.lua", "src", "src/a", "src/a/b.lua"]);
}

#[test]
fn a_syntax_error_is_one_warning() {
    let source = "--- First.\nlocal M = {}\n--- One.\nfunction M.one() end\nlocal = = 1 +\n\
                  --- Two.\nfunction M.two() end\nreturn M\n";
    let (items, problems) = extract(&[("src/m.lua", source)]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("src/m.lua:5: "), "{problems:?}");
    assert_eq!(names(&items), ["m", "m.one", "m.two"]);
}

#[test]
fn a_file_that_is_not_text_is_a_problem() {
    let dir = project("bytes", &[("src/ok.lua", EMPTY)]);
    std::fs::write(dir.join("src/bad.lua"), b"-- \xff\nreturn {}\n").unwrap();
    let found = Lua
        .extract(&json!({"paths": ["src"]}), &dir, &Run::detached())
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names(&found.items), ["ok"]);
    let problems = messages(&found);
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("cannot read src/bad.lua: "),
        "{problems:?}"
    );
}

/// Files are often read while they are being written.
#[test]
fn a_file_cut_off_anywhere_is_read() {
    for source in [
        super::pages::SHAPES.to_owned(),
        super::pages::SHAPES.replace('\n', "\r\n"),
        "\u{feff}--- \u{e9}\n---@param \u{e9} fun(a: \"\u{e9}\"): \u{e9} # \u{e9}\n\
         function f(\u{e9}) end --- \u{e9}\nreturn { [\"\u{e9}\"] = f, --- \u{e9}\n}\n"
            .to_owned(),
    ] {
        let ends = source.char_indices().map(|(at, _)| at);
        let names: Vec<String> = ends.clone().map(|end| format!("src/m{end}.lua")).collect();
        let files: Vec<_> = names
            .iter()
            .map(String::as_str)
            .zip(ends.map(|end| &source[..end]))
            .collect();
        let (items, _) = extract(&files);
        assert_eq!(items.len(), files.len());
    }
}

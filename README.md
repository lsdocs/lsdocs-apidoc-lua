# lsdocs-apidoc-lua

Part of [lsdocs](https://github.com/lsdocs), a documentation processor
built on an LSP-style protocol, whose parsers, transformers and renderers
are plugins.

`crates/apidoc-lua` (`lsdocs-apidoc-lua`, builtin `apidoc-lua`): documents Lua
modules from their source, in the `lua` domain. It reads Lua 5.1 to 5.5 and
LuaJIT with the emmylua parser, and the annotations of the Lua language
servers (LuaCATS: `---@param`, `---@class`, ...), or [LDoc](#ldoc)'s. It runs no code and needs no
Lua installed.

## Settings

```toml
[plugins.settings]
paths = ["src", "types/api.lua"]  # required: directories and files
version = "5.4"                   # or "5.1", "5.2", "5.3", "5.5", "jit"
annotations = "luacats"           # or "ldoc"
```

The settings all apidoc plugins share (`pages`, `groups`, `private`, ...) work
here too.

## What is documented

```lua
--- Shapes.

--- A shape with four equal sides.
---@class Square: Shape
---@field side number Its length.
local Square = {}

--- Scales it.
---@param by number By how much.
---@return Square scaled The new one.
function Square:scale(by) end

local M = { Square = Square }

--- The area.
---@param s Square
---@return number
function M.area(s) end

return M
```

- **Modules** are named by their path: `src/shapes/init.lua` of `src` is
  `shapes`, `src/shapes/round.lua` is `shapes.round`. `---@meta name` names
  the module instead. Its text is the first doc comment of the file, if a
  blank line follows it, or else that over the table it returns.
- **Members** of a module are what the table it returns holds, called by the
  module's name: `shapes.area`. Of a `---@meta` file they are its globals too,
  by their own names.
- **What a module takes from another one** (`area = require("shapes.impl").area`,
  or a whole module) is a link to it. If that is private by its name, or its
  file is, it is documented by the name it is taken as: a function of
  `shapes/_impl.lua` is `shapes.area`. Of several such names, that of the module
  with the shortest path is taken, and the others are links. If the other module
  is not documented, only the name is known. The same goes for what a class or
  a table in a module takes, but for private modules: these get a name only in a
  module, or in the class that is one.
- **Classes, aliases and enums** go by the name in their annotation: `Square`,
  `vim.Opt`. They are in the module of the file that declares them, returned
  or not, or, if that is private, in the one that takes them. If the module
  holds the class, `shapes.Square` is another name for it, in links too.
- **Members of a class** are its `---@field`s and what is assigned to the
  variable under the annotation.
- **Private** is what is marked `---@private` or `---@package` and names
  starting with `_`, as are the files in a directory of such a name (but
  not a `---@meta` file); `---@protected` is protected. Neither is shown
  unless asked for.

A name assigned more than once is documented where it first has a comment. A
class declared in several files has the members of all, and the text of the
first that has one. A `---@field` declared again with another `fun(...)` is
one more signature of it.

## Comments

Doc comments are lines starting with `---`, right over what they document, or
after it on the same line. Their text is Markdown.

| Annotation | Shown as |
| --- | --- |
| `@param`, `@return`, `@generic`, `@type`, `@async` | the signature, and their text |
| `@overload fun(...)` | another signature; of a class, under "Operators" |
| `@class A: B`, `@field` | the class with its bases, and a field |
| `@alias A`, `@enum A` | the type, or the values of the table |
| `---\| "x" # text` | a value of the type, in a list if one has a text |
| `@operator add(B): C` | `A + B: C` under "Operators" |
| `@deprecated`, `@see` | as such |
| `@version` | under "Lua version" |
| `@diagnostic`, `@cast`, `@as`, `@module`, `@source`, `@nodiscard` | nothing |
| any other, such as `@usage` or `@group` | as the `jsdoc` style reads it |

- `[text](lua://Name)` links to the documentation of `Name`.
- Lines over a `---@field` without a text of its own are its text.
- Text goes on over the lines after a tag, up to a blank one (`---`). What is
  after that belongs to the whole comment.
- A comment may declare a type and go on with a function: what follows the
  type and its fields is the function's, if one of its tags (`@param`,
  `@return`, ...) is there.
- The first word after a `@return` type is the name of the value, unless it
  starts a sentence (`The`, `a`, `whether`, ...). `#` before the text says there
  is no name.

## LDoc

LDoc has tags with the names of LuaCATS annotations that mean something else
(`@type`, `@alias`, `@param`), so a setting says which ones the comments have,
for all paths or for one:

```toml
annotations = "ldoc"
```

```toml
paths = ["src", { path = "src/old", annotations = "ldoc" }]
```

A path in another with no `annotations` of its own is read as the one around
it. Where no setting says, a file whose comments have a tag only LDoc has
(`@tparam`, `@treturn`, `@section`, ...) is reported.

```lua
--- Scales a shape. See @{area|its area}.
-- @tparam Square s the shape
-- @number[opt=2] by how much
-- @treturn[1] Square the new one
-- @treturn[2] nil
-- @treturn[2] string what is wrong
-- @usage local big = shapes.scale(s, 3)
function M.scale(s, by) end
```

is `shapes.scale(s: Square, by: number = 2): Square`, and another signature that
returns `(nil, string)`.

A comment is `---` and all the lines after it, or `--[[-- ... ]]`, and there may
be blank lines between it and its code. The first one of a file is of the module
if a blank line follows it, and so is one with `@module`. The text is Markdown.

| Tag | Shown as |
| --- | --- |
| `@param`, `@tparam ty`, `@string`, `@number`, `@int`, `@bool`, `@func`, `@tab`, `@thread` | the signature, and their text |
| `[opt]`, `[optchain]`, `[opt=2]`, `[type=ty]` after a tag | an optional parameter, its default, its type |
| `@param opts.name` | a parameter in the text, not in the signature |
| `@return`, `@treturn ty` | the signature, and their text |
| `@return[1]`, `@return[2]`, `@error` | a signature for each number; `@error` returns `nil` and a string |
| `@usage` | an example |
| `@raise`, `@see` | as such |
| `@release`, `@fixme`, `@warning` | under these names |
| `@local`, `@private` | the item is private |
| `@{name}`, `@{name\|text}` | a link to the documentation of `name` |
| `@module name`, `@script name` | the module of the file, under that name |
| `@submodule name` | more of the module `name` of another file |
| `@classmod Name` | a class, which is what the file returns |
| `@section name` | a [group](#ldocs-sections) |
| `@type Name` | a class of the module, `shapes.Name` |
| `@within name` | the group the item is in, whatever section or type it is in |
| `@table name`, `@field name`, `@tfield ty name` | a variable, and what is in it |
| `@function name`, `@lfunction name` | a function, private with `@lfunction` |
| `@static`, `@constructor` | a function in a `@type` that is no method |
| `@alias name` | the table the module is in, if the file does not return it |
| `@export`, `@pragma`, `@set`, `@classmethod`, `@annotation`, `@charset`, `@include`, `@comment` | nothing |
| any other, such as `@author` or `@group` | as the `jsdoc` style reads it |

- `?string` is shown as `string?`, and `?string|number` as `string|number`. Other
  types are shown as they are written.
- What is documented after a `@type`, up to the next `@section` or `@type` or a
  `@type end`, is in the class, and so is what the code puts in the table of
  that name.
- A comment that names its item (`@function area`, `@table options`) is of that
  name even if no code there has it. `M.` before the name is left out.
- With no tag for them, a comment beside a parameter or a field of a documented
  function or table is its text, and what is before a colon its type:

  ```lua
  --- Scales a shape.
  function M.scale(
    s, -- Square: the shape
    by -- number: how much
  ) end
  ```

  Any one word before a colon is a type, as in LDoc.
- `@function` over a local function of that name, and `@table` over a table, have
  the parameters and the fields of that.
- A local function that the file exports at its end is in the section it is
  written in.
- A file that returns nothing is a module of its documented globals. The name in
  `module("shapes")` is the module's.
- Comments with `@factory`, `@topic`, `@example` or `@file` are not read.
- `config.ld` is not read, so there are no tags of a project's own, nor the
  colon style (`string: name`). A name in backticks is no link.

### LDoc's sections

A `@section` puts all items up to the next one, or up to `@section end`, in a
group:

```lua
--- Converting shapes.
-- These make a new shape.
-- @section convert
```

The first word after the tag is the name of the group, as in
`lua:auto-group`. The first sentence is its title, and the rest its text;
both are shown with the group. `@within` takes the name of a section, or its
title. Another name is a group too, without a title.

## The `lua` domain

Directives: `lua:module`, `lua:class`, `lua:function`, `lua:method`,
`lua:field`, `lua:variable`, `lua:alias` and `lua:enum`, each also with `auto-`
(`lua:auto-class`), `lua:auto-group` and `lua:current-module`.

Roles: `lua:func`, `lua:meth`, `lua:class`, `lua:field`, `lua:data`,
`lua:alias`, `lua:enum`, `lua:type` (a class, alias or enum), `lua:mod` and
`lua:obj` (anything).

`Square:scale` and `Square.scale` name the same method.

## Groups

`---@group helpers` in a doc comment puts the item in a group, and
`lua:auto-group` places the items of a group on a page. The setting `groups`
gives items without a tag their groups, by pattern:

```toml
groups = { helpers = ["shapes.to*"] }
```

## Options of the auto directives

```markdown
:::{lua:auto-class} Square
:with-summary:
:dialect-preset: doxygen
:::
```

- `:with-summary:` puts tables of the members, or of a group's items, before
  them: each name with a link and the first paragraph of its doc comment.
  With `:no-members:`, only the tables are shown.
- `:dialect-preset:` says how the doc comments shown are read, whatever the
  settings say: `plain`, `google`, `numpy`, `sphinx`, `doxygen` or `jsdoc`.
  `sphinx` is written in reStructuredText, `doxygen` and `jsdoc` in
  Markdown, and the others in the markup set. Signatures, fields and
  operators come from the annotations whatever the preset, but only `jsdoc`,
  the default, and `doxygen` read the text in them: with the others, the lines
  of `@param` and the like are shown as text too.

The setting `auto_directive_defaults` gives them another default:

```toml
[auto_directive_defaults]
with-summary = true
dialect-preset = "doxygen"
```

`:no-summary:` and `:with-members:` deviate from it on one directive.

## Generated pages

With the setting `pages`, the plugin makes the pages of the API:

```toml
paths = ["src"]

[pages]
root = "api"             # required: the directory of the pages
split = "class"          # a page per module (default), class or item
markup = "md"            # of the built-in templates, or "rst"
# templates = "templates"  # a directory of your own Jinja templates
exclude = ["internal.**"]
```

The module `io.read` is on `api/io/read/index`, and with `split = "class"`
its class `Reader` on `api/io/read/Reader`.

A template places items with the auto directives, `{{ auto(item) }}`; yours
are files named for what a page is about, such as `module.md.jinja`,
`class.md.jinja` or `item.md.jinja`. A pattern in `exclude` that fits a
module leaves out the pages below it too. `*` stands for any characters
within one part of a name, `**` across parts: `internal.**` fits
`internal.x.y` also if there is no module `internal.x`.

A page you write at the path of a generated one takes its place, and links
to an item go to the written page that places it.

## The executable

lsdocs has the plugin built in. The `lsdocs-apidoc-lua` executable is
the same plugin on its own, for a version other than the one built into
lsdocs: install it with `cargo binstall lsdocs-apidoc-lua`,
`pip install lsdocs-apidoc-lua` or
`npm install -g @lsdocs/apidoc-lua`, then use it in place of the
built-in with

```toml
[[plugins]]
name = "apidoc-lua"
command = ["lsdocs-apidoc-lua", "run-plugin"]
```

It has no commands; `--version` prints the plugin's version and protocol
version. It needs nothing besides itself at run time.

## Types in signatures

The types a signature names are links to where they are documented. A type
that is not documented stays text, unless an inventory ext-ref reads has it.
Type parameters are not links, nor are Lua's own types, such as `string`,
unless a file of the project declares them. Types under "Operators" and in a
field's key (`[Mode]`) stay text.

## Known limitations

- Types are what the annotations say: none are inferred from the code.
- What a function adds to a table when it runs (`self.side = side` in a
  constructor) is not seen: a `---@field` documents it.
- A module that returns a function, or what a call makes, has only its own
  text: the first doc comment of the file, or else that over the `return`.
- A module that returns another one (`return require("shapes.impl")`) does not
  have its members.
- An alias of a private file is documented only if its module is taken whole.
- What is assigned in a loop or in a function is not seen.
- Of a file with a mistake in its code, what the parser cannot make out is
  left out, with a warning. For a missing `end`, that is at the end of the
  file.
- Of LDoc's tags, some are not read: see [LDoc](#ldoc).

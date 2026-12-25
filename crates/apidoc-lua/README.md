# lsdocs-apidoc-lua

First-party plugin documenting Lua APIs from their source code. A plugin of [lsdocs](https://lsdocs.github.io), the documentation processor: what it does and its settings are in [Built-in plugins](https://lsdocs.github.io/plugins/#apidoc-lua).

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

Source: https://github.com/lsdocs/lsdocs-apidoc-lua. License: Apache-2.0 OR MIT.

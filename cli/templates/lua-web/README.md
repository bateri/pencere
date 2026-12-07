# {{name}}

An app for [pencere](https://github.com/bateri/pencere): a program that shows a view in the pane of
the terminal it runs in. The program is Lua; the view is a web page.

- `src/program/` is the program (`app.luau` and the modules it requires), `src/view/` the web page it
  shows (`index.html` is its entry), `src/assets/` the pictures the program names as `assets/…`.
- `pencere dev` runs it in this pane, and again when a file under `src/` changes.
- `pencere build` makes one executable of it, `dist/{{name}}`.
- `.pencere/types/program.luau` is the reference of the library, for an editor that runs
  [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp): `src/program/.luaurc` names it `@pencere`,
  which `app.luau` requires. `pencere dev` and `pencere types` write it again; it is not kept in git.
  An editor without it shows no hints, and the program runs the same.

What each does, in full: [the command's README](https://pencere.dev/kit/command).

`src/view/pencere-page.js` is the bridge between the page and the program (`@pencere/sdk/page` of the
TypeScript SDK, one file with no dependencies); the page imports it by the name its import map gives.
It is a copy: `pencere new` writes the one of the version of `pencere` that made this project.
The program runs with the rights of whoever starts it, as any program does; the page is sandboxed
and reaches nothing but its program unless `serve` is given an `access` for it.

There is no `test/` here: `pencere test` opens pages of the kit (Lua) under a host with no screen,
and a web page needs a browser. `pencere new --page lua` makes a project whose page can be tested.

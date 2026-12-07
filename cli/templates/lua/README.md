# {{name}}

An app for [pencere](https://github.com/bateri/pencere): a program that shows a view in the pane of
the terminal it runs in.

- `src/program/` is the program (`app.luau` and the modules it requires), `src/view/` the page it
  shows (`page.lua`, and `lib/kept.lua`, with which it leaves its state with the program for when the
  terminal starts the page again), `src/assets/` the pictures the page and the program name as
  `assets/…`.
- `pencere dev` runs it in this pane, and again when a file under `src/` changes.
- `pencere build` makes one executable of it, `dist/{{name}}`.
- `pencere test` runs the tests in `test/` against the page, under a host with no screen.
- `.pencere/types/pencere.luau` is the reference of the library, for an editor that runs
  [luau-lsp](https://github.com/JohnnyMorganz/luau-lsp): `src/program/.luaurc` names it `@pencere`,
  which `app.luau` requires. `pencere dev` and `pencere types` write it again; it is not kept in git.
  An editor without it shows no hints, and the program runs the same.

What each does, in full: [the command's README](https://pencere.dev/kit/command).

The program runs with the rights of whoever starts it, as any program does. Nothing in an app is
sandboxed; the view is.

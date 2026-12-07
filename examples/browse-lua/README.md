# browse-lua

A small file browser whose program is written with the library of `require("pencere")` and nothing
else: it lists a folder (with each name's date, mode and owner, and is told when the folder changes),
renames, copies and moves with progress that the person can give up, puts a name in the trash and takes
it back, shows the first of a file, searches by name below a folder (a new query ends the walk of the
one before) and adds a folder up. The page is the least a page can be. Run by `pencere`:

```sh
pencere dev                      # run it in this pane, and again when a file changes
pencere build                    # one executable: dist/browse-lua
dist/browse-lua --root ~/Pictures    # the folders the page may reach are Pictures' (by default, home)
pencere test                     # the program's calls on trees of their own, and the page with the program
```

The program is in `src/program/browse.lua` (the calls, made on a root) and `src/program/app.lua`
(the arguments and `serve`); the tests call what the page calls, as the page does. It starts no
other program, and it never reads the words of a failure: what goes wrong on the machine is a table with a
`code`, and the page is given it as it is.

# pencere

A program running in a terminal shows its own view in its pane. On your machine, or on a server
over plain ssh with no GPU, the program takes its pane the way a full-screen program like vim
takes the screen, and gives it back when it ends — but what it puts there is a real interface, not
a grid of characters.

## Install

The `pencere` command makes, runs and packs an app. It installs with one line, on a Mac with Apple
silicon and on Linux ([how, and more](cli/README.md#install)).

A program in TypeScript or Rust takes the library instead:

```sh
npm install @pencere/sdk
cargo add pencere
```

To see a view you need a terminal that hosts pencere: [bateri](https://bateri.dev), a terminal for macOS, is the first.

## Pens

Programs made with pencere. Each is one file, and shows a real interface in the pane it runs in, on your machine or on a server over plain `ssh`, in the font and the theme of your terminal.

<table>
  <tr>
    <td width="50%" valign="top"><a href="https://github.com/bateri/textpen"><img src="https://raw.githubusercontent.com/bateri/textpen/main/docs/editor.png" width="100%" alt="textpen"></a><br><b><a href="https://github.com/bateri/textpen">textpen</a></b><br>A code editor: the project's files as a tree, tabs, search across them, and what git says of them.</td>
    <td width="50%" valign="top"><a href="https://github.com/bateri/toppen"><img src="https://raw.githubusercontent.com/bateri/toppen/main/docs/overview.png" width="100%" alt="toppen"></a><br><b><a href="https://github.com/bateri/toppen">toppen</a></b><br>A system monitor in the way of <code>top</code> and <code>btop</code>: CPU, memory, network, disks, GPU and a process table you can sort and act on.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="https://github.com/bateri/dockerpen"><img src="https://raw.githubusercontent.com/bateri/dockerpen/main/docs/containers.png" width="100%" alt="dockerpen"></a><br><b><a href="https://github.com/bateri/dockerpen">dockerpen</a></b><br>Docker in the pane: containers, their logs and resource use, images, volumes, networks and disk.</td>
    <td width="50%" valign="top"><a href="https://github.com/bateri/sqlpen"><img src="https://raw.githubusercontent.com/bateri/sqlpen/main/docs/grid.png" width="100%" alt="sqlpen"></a><br><b><a href="https://github.com/bateri/sqlpen">sqlpen</a></b><br>A SQL client for PostgreSQL and SQLite: the tables of the database, an editor that knows SQL, and the rows in a grid.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="https://github.com/bateri/pickpen"><img src="https://raw.githubusercontent.com/bateri/pickpen/main/docs/confirm.png" width="100%" alt="pickpen"></a><br><b><a href="https://github.com/bateri/pickpen">pickpen</a></b><br>Choose rows in the middle of a pipeline: filter, sort and mark them, and the rows you chose go out on stdout.</td>
    <td width="50%" valign="top"><a href="https://github.com/bateri/linearpen"><img src="https://raw.githubusercontent.com/bateri/linearpen/main/docs/list.png" width="100%" alt="linearpen"></a><br><b><a href="https://github.com/bateri/linearpen">linearpen</a></b><br>Your Linear issues in a pane, an issue open beside them, and Claude, Codex or Cursor started on it in the pane next to it.</td>
  </tr>
  <tr>
    <td width="50%" valign="top"><b><a href="https://github.com/bateri/lspen">lspen</a></b><br>A file browser for the terminal pane: a list, columns, a tree or icons, with git's word on every name and a preview of the file the cursor is on.</td>
    <td width="50%" valign="top"><b>Your own</b><br><code>pencere new</code> starts one, in Lua, TypeScript or Rust: <a href="#a-first-app-in-three-languages">a first app</a>.</td>
  </tr>
</table>

Each installs with its one line:

```sh
curl -fsSL https://raw.githubusercontent.com/bateri/textpen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/toppen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/dockerpen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/sqlpen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/pickpen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/linearpen/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/bateri/lspen/main/install.sh | sh
```

## A first app, in three languages

The same program: a view, one call it answers, and one topic it feeds. Whichever you write it in,
it is one file to hand to someone, and `pencere new <name> --lang lua|ts|rust` starts it for you.

**Lua**, run by the `pencere` command (`pencere build` makes one executable of it). The program is
`src/program/app.luau`, the view `src/view/page.lua` and the pictures `src/assets/`:

```lua
local pencere = require("@pencere")

pencere.serve { -- shows src/view/: page.lua, a script of the kit's page API, drawn by the terminal
  calls = { hello = function(params) return { message = "Hello, " .. params.name .. "!" } end },
  topics = {
    clock = function(_, sub)
      local timer = pencere.time.every(1, function() sub:push({ now = pencere.time.now() }) end)
      sub:on_end(function() timer:cancel() end)
    end,
  },
  fallback = function() print("This terminal shows no views.") end,
}
```

In a terminal that hosts no views but speaks the Kitty graphics protocol, an app made with `pencere build`
draws that page itself, as pictures in the terminal, and `fallback` runs only where it cannot (a smaller
file that always runs it is made with `pencere build --no-terminal`; [`cli`](cli/README.md)).

The view of a Lua app can be a web page instead (`src/view/index.html`, started by
`pencere new app --page web`: HTML and JavaScript, no npm and no build step; a page a tool builds is
packed with `pencere build --web dist/view`), or both, the terminal taking the first it can show
([`cli`](cli/README.md)).

**TypeScript**, on Node, Deno or Bun (`deno compile` makes one executable of it):

```ts
import { bundleFromDirectory, serve } from "@pencere/sdk";

await serve({
  views: [{ kind: "web", bundle: await bundleFromDirectory(new URL("./view/", import.meta.url)) }],
  calls: { hello: (params) => ({ message: `Hello, ${(params as { name: string }).name}!` }) },
  topics: {
    clock: (_params, subscription) => {
      const timer = setInterval(() => subscription.push({ now: Date.now() / 1000 }), 1000);
      return () => clearInterval(timer);
    },
  },
  fallback: () => console.log("This terminal shows no views."),
});
```

**Rust**, with the `pencere` crate:

```rust
let outcome = pencere::serve(
    Options::new()
        .view(View::web(Bundle::from_dir("view", "index.html")?))
        .call("hello", |params, _call| Ok(json!({ "message": format!("Hello, {}!", params["name"]) })))
        .topic("clock", |_params, subscription| {
            let feed = subscription.clone();
            std::thread::spawn(move || {
                while feed.push(json!({ "now": now() })) && !feed.sleep(Duration::from_secs(1)) {}
            });
            Ok(())
        })
        .fallback(|_| println!("This terminal shows no views.")),
)?;
```

## How it works

The program does not draw the view. It hands the terminal the files of the view, and the terminal runs
them. While the view is up, the program and the view talk in six small messages. The view sends `call`,
`subscribe` and `cancel`; the program sends `response`, `push` and `progress`. That is the whole
protocol, and it is the same for every kind of view.

There are two families of views:

- **views the terminal draws itself**, with the pencere kit, in its own font and theme: a Lua
  script (`lua`), which may `require` the other scripts of its bundle;
- **a web page** (`web`): HTML and JavaScript, built with whatever builds to the web, in the
  terminal's web view. It takes the terminal's colours and font from a message the terminal sends
  it.

The messages ride in the terminal's own stream: no port, no extra connection, nothing to set up on
the server. The view opens in the program's own pane and closes when the program ends. It leaves
the terminal's own shortcuts alone, loads its files once and keeps them by content, and a program
in a terminal that does not support pencere is told so, and can fall back to text or, for the `lua`
view, draw it as pictures where the terminal speaks the Kitty graphics protocol (the `pencere` command's
apps do).

The view runs on the machine of the person looking at it, so it is kept in a sandbox. A script
gets nothing it was not handed; a web page reaches nothing but its own program unless
the program names a domain and the person allows it.

## Status

Early: everything is `0.x`, and a minor release may still break. The repository holds

- the specification and its fixtures, the one truth both libraries are tested from
  ([`spec/draft`](spec/draft/pencere.md));
- a TypeScript SDK for programs that show a view ([`@pencere/sdk`](sdk/typescript)), and the same
  for Rust (crate `pencere`, [`program`](program));
- the `pencere` command ([`cli`](cli)): `new`, `dev` and `build` for apps written in Lua, which it
  runs and packs into one executable per target, and the runner a built app is;
- a Rust library for terminals that host views, doing no I/O (crate `pencere-host`,
  [`host/rust`](host/rust)), and the part of the wire it shares with programs (crate
  `pencere-wire`, [`wire`](wire));
- the kit a terminal draws native views with: the page engine, the sandbox that runs a Lua script,
  the drive that does to a page what every host does, and the interpreter and the page API a page
  is written with ([`kit`](kit));
- a stand-in terminal that plays the host, for trying a program and for tests
  ([`host/fake`](host/fake));
- an example program with a web view to try it all with ([`examples/containers`](examples/containers)),
  and the same list as a native view of the terminal, as a Lua script
  ([`examples/containers-rust`](examples/containers-rust), written with the program library), and
  the same as a Lua app of one script and a page ([`examples/containers-lua`](examples/containers-lua)).

[bateri](https://github.com/bateri/bateri) is the first host. The SDK is on npm, the crates on
crates.io and the command on the GitHub releases; how they are released is in
[RELEASING.md](RELEASING.md).

## Documentation

- **Make an app**: [the `pencere` command](cli/README.md) installs, runs, tests and packs it.
- **Write the page of an app**: [the kit's page API](kit/SPEC.md), a topic at a time, and
  [`examples/`](examples) to read and run.
- **Show a view from a program**: [`@pencere/sdk`](sdk/typescript/README.md) for TypeScript,
  [`pencere`](program/README.md) for Rust.
- **Host views in a terminal**: [`pencere-host`](host/rust/README.md), and what a host does for a view
  of the kit, in [the kit's host topic](kit/spec/host.md).
- **The protocol**: [`spec/draft/pencere.md`](spec/draft/pencere.md), and [`spec/draft/apps.md`](spec/draft/apps.md)
  for packed apps.

## License

Apache-2.0 — see [LICENSE](LICENSE). The specification, the libraries and the tools are
all under it, so any terminal or program, open or closed, can implement the protocol or embed
this code. Copyright belongs to the pencere Authors ([NOTICE](NOTICE), [AUTHORS](AUTHORS)):
everyone who contributes keeps the copyright of their contribution.

//! The `pencere` command as a library: what its binary runs ([`main`]), and the Lua runtime an app
//! runs in with the files of an app, for `pencere-test`, which runs an app's tests in that runtime.
//!
//! **This is the command's insides, not an interface:** the crate is not published, `pencere-test`
//! is the one crate that depends on it (`make audit`), and the two are released together, of one
//! version. What `pencere-test` needs is all that is public here; the rest of the command is not.
//!
//! The command is a library, and its binary three lines that call it, so that the runtime is
//! compiled in one crate with the rest: a crate of its own between them makes the runner, which is
//! copied into every app, larger by the generic code both crates would each compile.

mod app;
mod build_cmd;
mod dev;
mod dev_cargo;
mod dist;
mod files;
mod host_cmd;
mod key;
mod leaving;
mod macho;
mod new;
mod payload;
mod runtime;
mod sounds_cmd;
mod test_cmd;
mod types_cmd;
mod upgrade;

use std::process::ExitCode;

pub use dev_cargo::{build as build_package, is_project as is_package};
pub use files::{Files, Project};
/// The Lua library the runtime is made with, so that a module made for it is made with this version.
pub use mlua;
pub use runtime::{
    Clock, Config, Env, Exit, Handed, Module, Programs, Remote, Runner, Serve, Served, Sink, Stood,
    from_json, to_json,
};

/// What `pencere --help` says.
const HELP: &str = "\
pencere: apps that show a view in the terminal pane they run in

usage:
  pencere new <name> [--lang lua|ts|rust] [--page lua|web]
                                             make a project to start from (--page: the view of a
                                             Lua or TypeScript project is a page of the kit, or a
                                             web page; a Lua project's is a page of the kit unless
                                             told, a TypeScript project's is a web page)
  pencere dev [dir] [--web DIR] [--name NAME] [--log FILE]
                                             run the app in dir (default .) in this pane, and run
                                             it again when its files change; a Cargo package (a
                                             program in Rust) is built with Cargo, and its view is
                                             shown again without ending it
  pencere build [dir] [--web DIR] [--name NAME] [--target T] [--runner FILE]
                [--terminal | --no-terminal] [-o FILE]
                                             make one executable of the app in dir; it draws the
                                             app's page in the terminal it is started in where none
                                             hosts the view, or with --no-terminal is a smaller one
                                             that does not (the app's fallback runs); this command
                                             makes its own kind unless told; a Cargo package is
                                             built by Cargo (--release, --target passed on) and its
                                             program copied to dist/
  pencere host                               say which terminal this is: the name and version its
                                             pencere host gives of itself, as `<name> <version>`,
                                             or, where there is no pencere host in the terminal,
                                             so on the standard error and the status 1 (2 where the
                                             question itself failed); nothing is shown in the pane
  pencere key [--key FILE]                   make the key an app's releases are signed with, once
                                             (the secret half in ~/.config/pencere/signing.key,
                                             never overwritten), and print the public half; when
                                             there is a key, only print it
  pencere sounds DIR                         write the kit's own sounds, the ones a page asks for by
                                             name, into DIR as NAME.wav (48 kHz, 16 bits, stereo), to
                                             be listened to; DIR is made if it is not there, and a
                                             file of a sound's name in it is replaced
  pencere dist VERSION [dir] [--name NAME] [--files DIR] [--key FILE] [--base URL] [--tag TAG]
               [--previous URL|FILE|none] [--describe-args ARGS] [--describe-with FILE]
               [--opens file,folder]
                                             the release step of an app: write SHA256SUMS and a
                                             signed app.json (what the app needs is asked of the
                                             program itself) beside the files of every target,
                                             in dist/ or in DIR (--files: the files
                                             <name>-<version>-<target> already there, and
                                             <name>-no-terminal-<version>-<target>, the program
                                             without a terminal in it, which app.json names where
                                             there is one; a Rust program is built on each
                                             target's own machine);
                                             --opens says that the program takes a path of a
                                             file, of a folder or of both as its last argument;
                                             nothing is uploaded
  pencere types [DIR]                        write the file that tells an editor what
                                             require(\"@pencere\") gives, .pencere/types/pencere.luau
                                             (`dev` keeps it in step with this command)
  pencere test [FILE[:LINE] | DIR]... [--grep TEXT] [--jobs N] [--timeout SECONDS]
               [--reporter pretty|tap] [--junit FILE] [--artifacts DIR]
                                             run the tests of the app (test/*_test.lua, Lua) with its
                                             page under a host with no screen, as a person would use
                                             it; the runner of tests is a program of its own,
                                             pencere-test, the one beside this command or this
                                             version's release (PENCERE_TEST names another)
  pencere upgrade [--check] [--version X.Y.Z]
                                             replace this command with the newest release of it
                                             (or X.Y.Z), checked against the release's SHA256SUMS;
                                             --check only says whether there is a newer one
  pencere --version

An app is a directory with the program in src/program/ (app.lua or app.luau, and its modules), the page in
src/view/ (page.lua, or index.html for a web page) and the pictures in src/assets/. Builds go to
dist/. --web packs the page from the directory a tool built it into (dist/view) instead of
src/view/; --name names the executable and the app in the messages it prints (the directory's name
unless told). A directory with an app.lua (or app.luau) in it is an app too, the simple form: its files are packed
as they lie.

An app built by `pencere build` runs by itself:
  app [--log FILE] [--] [arguments...]       --log sends `print` and errors to FILE, because the
                                             terminal is under the view while it is up

targets: aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl
";

/// The version of the command, which the runner of tests that is released with it says too.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The arguments of the command, as text: one that is not text has the characters it has (the others
/// are U+FFFD), as a command line is not a reason for the process to fall before it has begun. An
/// app is given its arguments as they are.
fn arguments() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

/// What the binary does: run the app inside it, or, with none, be the command.
pub fn main() -> ExitCode {
    if let Some(payload) = payload::own() {
        return app::run_built(payload, std::env::args_os().skip(1).collect());
    }
    command(arguments())
}

fn command(args: Vec<String>) -> ExitCode {
    let mut args = args.into_iter();
    let Some(name) = args.next() else {
        print!("{HELP}");
        return ExitCode::from(64);
    };
    let rest: Vec<String> = args.collect();
    match name.as_str() {
        "new" => new::command(&rest),
        "dev" => dev::command(&rest),
        "build" => build_cmd::command(&rest),
        "host" => host_cmd::command(&rest),
        "key" => key::command(&rest),
        "sounds" => sounds_cmd::command(&rest),
        "dist" => dist::command(&rest),
        "test" => test_cmd::command(&rest),
        "types" => types_cmd::command(&rest),
        "upgrade" => upgrade::command(&rest),
        "--version" | "-V" | "version" => {
            println!("pencere {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("pencere: {other:?} is not a command\n\n{HELP}");
            ExitCode::from(64)
        }
    }
}

/// A command line problem: what is wrong, then the status for it.
pub fn usage(why: impl std::fmt::Display) -> ExitCode {
    eprintln!("pencere: {why}\n\n{HELP}");
    ExitCode::from(64)
}

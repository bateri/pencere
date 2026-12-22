//! The keys an options table may have.
//!
//! A key a function does not know is a mistake the person made (`serve{ titel = "x" }`), and it is
//! told with the key in it; it is not left unread. The keys of each function are listed here, in one
//! place, and the functions that read an options table ask `check` first.

use mlua::{Table, Value};

/// `serve`'s keys (`fallback` is read by the module, the rest by the runner).
const SERVE: &[&str] = &[
    "access", "assets", "calls", "fallback", "filter", "icon", "icons", "on_host", "page",
    "program", "takes", "title", "topics", "tui", "views", "web",
];
/// What `process.spawn` reads.
const SPAWN: &[&str] = &[
    "argv",
    "clear_env",
    "cwd",
    "env",
    "input",
    "max_output",
    "on_exit",
    "on_stderr",
    "on_stdout",
    "overflow",
    "raw",
    "session",
    "stderr",
    "stdin",
    "stdout",
    "timeout",
    "unset",
];
/// What `process.run` reads: `spawn`'s and its own.
const RUN: &[&str] = &[
    "argv",
    "clear_env",
    "cwd",
    "env",
    "input",
    "max_output",
    "on_exit",
    "on_stderr",
    "on_stdout",
    "overflow",
    "raw",
    "session",
    "stderr",
    "stdin",
    "stdout",
    "timeout",
    "unset",
];
const HANDOFF: &[&str] = &["argv", "cwd", "env"];
const STATUS: &[&str] = &["id", "percent", "state", "text"];
const WATCH: &[&str] = &["recursive"];
const REGEX: &[&str] = &["dot_all", "ignore_case", "multi_line", "whole_word"];
const DECODE: &[&str] = &["comments", "null", "ordered"];
const REMOVE: &[&str] = &["progress", "recursive"];
const REPLACE: &[&str] = &["replace"];
const RECEIVE: &[&str] = &["path", "progress", "replace", "size"];
const SEND: &[&str] = &["progress"];
const RECEIVE_FOLDER: &[&str] = &["path", "progress"];

/// The functions that take an options table, and the keys of each.
pub const FUNCTIONS: &[(&str, &[&str])] = &[
    ("task.all", &["limit"]),
    ("task.settle", &["limit"]),
    ("task.cancel", &["wait"]),
    ("task.queue", &["concurrency"]),
    ("task.backoff", &["first", "longest", "factor"]),
    ("serve", SERVE),
    ("serve.call", &["cancel", "lane", "params", "run"]),
    ("serve.topic", &["params", "run"]),
    ("subscription.push", &["latest"]),
    ("process.spawn", SPAWN),
    ("process.run", RUN),
    ("handoff", HANDOFF),
    ("status", STATUS),
    ("fs.watch", WATCH),
    ("fs.remove", REMOVE),
    ("fs.read", &["length", "offset"]),
    ("fs.write", &["atomic", "follow", "mode", "sync"]),
    ("fs.create", &["mode"]),
    ("fs.list", &["follow", "hidden", "stat"]),
    ("fs.mkdir", &["exclusive", "mode", "parents"]),
    ("fs.rename", REPLACE),
    ("fs.symlink", REPLACE),
    ("fs.link", REPLACE),
    ("fs.touch", &["accessed", "modified"]),
    ("process.signal", &["started"]),
    ("fs.copy", &["progress", "replace"]),
    ("fs.move", &["progress", "replace"]),
    (
        "fs.walk",
        &["depth", "follow", "hidden", "ignore", "on_entries", "stat"],
    ),
    ("fs.open", &["exclusive", "mode"]),
    ("regex.new", REGEX),
    ("regex.matches", &["limit"]),
    ("regex.lines", &["limit"]),
    ("regex.replace", &["limit"]),
    ("json.decode", DECODE),
    ("json.lines", DECODE),
    ("json.encode", &["indent", "sort"]),
    ("time.iso", &["fractions", "utc"]),
    ("base64.encode", &["pad", "url"]),
    ("base64.decode", &["url"]),
    ("url.encode", &["keep"]),
    ("gzip.decode", &["max"]),
    ("image.thumbnail", &["height", "page", "width"]),
    ("doc.text", &["max_glyphs", "seconds"]),
    ("sqlite.open", &["busy", "create", "read_only"]),
    ("db.run", &["kinds", "max_rows"]),
    (
        "http.request",
        &[
            "body",
            "body_file",
            "ca_file",
            "headers",
            "into",
            "max_body",
            "method",
            "on_chunk",
            "redirects",
            "timeout",
            "unix",
            "url",
        ],
    ),
    ("net.reachable", &["timeout"]),
    (
        "ws.connect",
        &["ca_file", "headers", "protocols", "timeout"],
    ),
    ("worker.start", &["count"]),
    ("worker.call", &["progress"]),
    ("sys.processes", &["argv"]),
    ("sys.process", &["detail"]),
    ("sys.listening", &["protocol", "uid"]),
    ("io.read_line", &["secret"]),
    ("app.dir", &["make"]),
    ("files.receive", RECEIVE),
    ("files.send", SEND),
    ("files.send_folder", SEND),
    ("files.receive_folder", RECEIVE_FOLDER),
];

/// Fails, naming the key, when `table` has one that `what` does not read. A function whose table
/// may be the argument list itself (`process.run{ "ls", "-l" }`) is given the places in it.
pub fn check(what: &str, table: &Table) -> mlua::Result<()> {
    let Some((_, keys)) = FUNCTIONS.iter().find(|(name, _)| *name == what) else {
        return Err(super::fault(format!("{what}: has no list of options")));
    };
    let a_list_too = matches!(what, "process.run" | "handoff");
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        match key {
            Value::String(name) => {
                let name = name.to_string_lossy();
                if !keys.contains(&&*name) {
                    return Err(super::fault(format!(
                        "{what}: `{name}` is not an option of it (they are {})",
                        keys.join(", ")
                    )));
                }
            }
            Value::Integer(_) if a_list_too => {}
            _ => {
                return Err(super::fault(format!(
                    "{what}: the options are named by text"
                )));
            }
        }
    }
    Ok(())
}

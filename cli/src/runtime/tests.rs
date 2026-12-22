//! The runtime, run on scripts: what the loop does with timers, processes and tasks, and what the
//! module gives. The view itself is the end-to-end tests' (a stand-in terminal on a pty).

// A test fails by panicking, and the helpers here are the test's.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::{Config, Exit, Runner};
use crate::files::Files;

/// Runs `source` as `app.lua` (with the other files); what it printed, and how it ended.
fn run_files(files: &[(&str, &str)]) -> (Exit, String) {
    run_with(files, |config| config)
}

/// As `run_files`, with the config as `shape` leaves it.
fn run_with(files: &[(&str, &str)], shape: impl FnOnce(Config) -> Config) -> (Exit, String) {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let log = std::env::temp_dir().join(format!(
        "pencere-runtime-test-{}-{}.log",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let _ = std::fs::remove_file(&log);
    let packed: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
        .collect();
    let runner = Runner::new(shape(Config::process(
        Files::packed(packed),
        "test".into(),
        vec!["one".to_owned(), "two".to_owned()],
        Some(log.clone()),
    )))
    .expect("a runner");
    let exit = runner.run();
    let printed = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    (exit, printed)
}

fn run(source: &str) -> (Exit, String) {
    run_files(&[("app.lua", source)])
}

#[test]
fn an_app_prints_and_ends_with_the_status_it_says() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        print("hello", 1, true, nil)
        pencere.exit(3)
        print("never")
    "#);
    assert_eq!(exit, Exit::Done(3));
    assert_eq!(printed, "hello\t1\ttrue\tnil\n");
}

#[test]
fn an_app_that_returns_is_done_and_one_that_raises_has_failed() {
    assert_eq!(run("local x = 1").0, Exit::Done(0));
    let (exit, printed) = run("local x = nil; print(x.y)");
    let Exit::Failed(why) = exit else {
        panic!("failed: {exit:?}");
    };
    assert!(why.contains("app.lua:1"), "{why}");
    assert!(
        printed.contains("app.lua:1"),
        "the log has the traceback: {printed}"
    );
    // A script that does not compile fails the same way.
    let Exit::Failed(why) = run("local = ").0 else {
        panic!("failed");
    };
    assert!(why.contains("app.lua"), "{why}");
}

#[test]
fn the_arguments_and_the_name_are_the_apps() {
    let (_, printed) = run(r#"
        local pencere = require("pencere")
        print(#pencere.args, pencere.args[1], pencere.args[2], pencere.name)
    "#);
    assert_eq!(printed, "2\tone\ttwo\ttest\n");
}

#[test]
fn timers_run_in_order_and_a_sleeping_task_does_not_hold_the_others() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local time = pencere.time
        local ticks = 0
        local every
        every = time.every(0.02, function()
            ticks += 1
            if ticks == 3 then every:cancel() end
        end)
        time.after(0.05, function() print("after") end)
        print("before")
        time.sleep(0.15)
        print("slept", ticks)
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "before\nafter\nslept\t3\n");
}

#[test]
fn a_process_gives_its_lines_and_its_status() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process = pencere.process
        local lines = {}
        process.spawn {
            argv = { "sh", "-c", "echo one; echo two >&2; printf 'three'; exit 4" },
            on_stdout = function(line) lines[#lines + 1] = "out:" .. line end,
            on_stderr = function(line) lines[#lines + 1] = "err:" .. line end,
            on_exit = function(code, signal) print(table.concat(lines, ","), code, signal) end,
        }
        pencere.time.sleep(0.5)
    "#);
    assert_eq!(exit, Exit::Done(0));
    // The two streams are separate; each keeps its own order.
    assert!(printed.starts_with("out:one,"), "{printed}");
    assert!(printed.contains("out:three"), "{printed}");
    assert!(printed.contains("err:two"), "{printed}");
    assert!(printed.trim_end().ends_with("4\tnil"), "{printed}");
}

#[test]
fn a_process_in_a_session_of_its_own_leads_it_and_is_ended_whole_with_what_it_started() {
    // The program leads a session and its group; what it starts is in both, so a kill of the
    // group reaches it (the shell's `sleep`) as it does for a group without a session.
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local out = {}
        local child = pencere.process.spawn {
            argv = { "sh", "-c", "ps -o pid=,pgid= -p $$; sleep 30 & wait" },
            session = true,
            on_stdout = function(line) out[#out + 1] = line end,
            on_exit = function(code, signal) print("ended", code, signal) end,
        }
        pencere.time.sleep(0.4)
        local pid, group = string.match(out[1] or "", "(%d+)%s+(%d+)")
        print("leader", pid ~= nil and pid == group)
        child:kill("TERM")
        pencere.time.sleep(0.4)
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert!(printed.contains("leader\ttrue"), "{printed}");
    assert!(printed.contains("ended\tnil\t15"), "{printed}");
}

#[test]
fn run_waits_for_a_process_and_hands_back_what_it_said() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local result = pencere.process.run { "sh", "-c", "echo hi; echo oops >&2; exit 2" }
        print(result.code, result.ok, result.stdout, result.stderr)
        local missing = pcall(pencere.process.run, { "no-such-program-here" })
        print(missing)
        local piped = pencere.process.run { argv = { "cat" }, input = "from the app" }
        print(piped.stdout)
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "2\tfalse\thi\toops\nfalse\nfrom the app\n");
}

#[test]
fn a_process_that_is_killed_says_which_signal_and_one_still_running_at_the_end_is_ended() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local child = pencere.process.spawn {
            argv = { "sleep", "30" },
            on_exit = function(code, signal) print("exit", code, signal) end,
        }
        print(child:alive(), child.pid > 0)
        pencere.time.after(0.05, function() child:kill("TERM") end)
        pencere.time.sleep(0.4)
        print(child:alive())
        -- Left running when the app ends.
        pencere.process.spawn { argv = { "sleep", "30" } }
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "true\ttrue\nexit\tnil\t15\nfalse\n");
}

#[test]
fn json_files_and_paths_do_what_they_say() {
    let dir = std::env::temp_dir().join(format!("pencere-modules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let source = format!(
        r#"
        local pencere = require("pencere")
        local json, fs, path = pencere.json, pencere.fs, pencere.path
        local dir = {dir:?}
        fs.mkdir(path.join(dir, "a", "b"))
        local file = path.join(dir, "a", "data.json")
        fs.write(file, json.encode({{ name = "x", list = {{ 1, 2, 3 }}, none = json.object(), empty = {{}} }}))
        print(fs.read(file))
        local back = json.decode(fs.read(file))
        print(back.name, #back.list, next(back.none))
        fs.append(file, "\n")
        print(fs.stat(file).kind, fs.stat(file).size, fs.stat(path.join(dir, "nope")))
        local names = {{}}
        for _, entry in ipairs(fs.list(path.join(dir, "a"))) do names[#names + 1] = entry.name .. ":" .. entry.kind end
        print(table.concat(names, " "))
        print(path.basename(file), path.dirname(file) == path.join(dir, "a"), path.extension(file), path.join("a", "/b"))
        print(pcall(fs.read, path.join(dir, "missing")))
        print(pcall(fs.remove, path.join(dir, "a")))
        fs.remove(path.join(dir, "a"), {{ recursive = true }})
        print(fs.exists(path.join(dir, "a")))
        print(pcall(json.decode, "{{nope"))
        print(pencere.env.get("PENCERE_SURELY_UNSET"), type(pencere.env.all()))
    "#
    );
    let (exit, printed) = run(&source);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines[0],
        r#"{"empty":[],"list":[1,2,3],"name":"x","none":{}}"#
    );
    assert_eq!(lines[1], "x\t3\tnil");
    assert!(lines[2].starts_with("file\t"), "{}", lines[2]);
    assert_eq!(lines[3], "b:dir data.json:file");
    assert_eq!(lines[4], "data.json\ttrue\tjson\ta/b".replace("a/b", "/b"));
    assert!(lines[5].starts_with("false\tfs.read: "), "{}", lines[5]);
    assert!(lines[6].starts_with("false\tfs.remove: "), "{}", lines[6]);
    assert_eq!(lines[7], "false");
    assert!(lines[8].starts_with("false\tjson.decode: "), "{}", lines[8]);
    assert_eq!(lines[9], "nil\ttable");
}

#[test]
fn a_module_of_the_app_is_required_by_its_name_once() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local a = require("lib.util")
            local b = require("lib/util")
            local c = require("things")
            print(a.twice(4), a == b, c, pcall(require, "nothing"))
            "#,
        ),
        (
            "lib/util.lua",
            "print('loading', ...) return { twice = function(n) return n * 2 end }",
        ),
        ("things/init.lua", "return 'init'"),
    ]);
    assert_eq!(exit, Exit::Done(0));
    assert!(printed.starts_with("loading\tlib.util\n8\t"), "{printed}");
    assert!(printed.contains("\tinit\tfalse\t"), "{printed}");
    assert!(printed.contains("no module nothing"), "{printed}");
}

#[test]
fn an_error_in_a_callback_is_logged_and_the_app_goes_on() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        pencere.time.after(0.01, function() error("in a timer") end)
        pencere.time.sleep(0.1)
        print("still here")
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert!(printed.contains("in a timer"), "{printed}");
    assert!(printed.ends_with("still here\n"), "{printed}");
}

#[test]
fn serve_without_a_terminal_is_the_fallback_not_an_error() {
    // The tests' standard input is not a terminal: there is nowhere to ask for a view.
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
            local pencere = require("pencere")
            local outcome = pencere.serve {
                page = "page.lua",
                calls = { hello = function() return { ok = true } end },
                fallback = function(why) print("fallback", why.reason) end,
            }
            print(outcome.shown, outcome.reason, outcome.status)
            "#,
        ),
        (
            "page.lua",
            "return { render = function() return pencere.div() end }",
        ),
    ]);
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "fallback\tno-tty\nfalse\tno-tty\t0\n");
}

#[test]
fn serve_with_a_page_that_is_not_there_raises() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        print(pcall(pencere.serve, { page = "missing.lua" }))
        print(pcall(pencere.serve, 3))
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert!(printed.contains("missing.lua"), "{printed}");
}

#[test]
fn serve_refuses_a_call_or_a_topic_named_in_the_protocols_namespace() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
        local pencere = require("pencere")
        local ok, why = pcall(pencere.serve, { page = "page.lua", calls = { ["pencere.log"] = function() end } })
        print(ok, why)
        local ok, why = pcall(pencere.serve, { page = "page.lua", topics = { ["pencere.stats"] = function() end } })
        print(ok, why)
    "#,
        ),
        (
            "page.lua",
            "return { render = function() return pencere.div() end }",
        ),
    ]);
    assert_eq!(exit, Exit::Done(0));
    assert!(
        printed.contains("calls[\"pencere.log\"]") && printed.contains("topics[\"pencere.stats\"]"),
        "{printed}"
    );
    assert!(printed.contains("the protocol's"), "{printed}");
    assert!(!printed.contains("true"), "{printed}");
}

#[test]
fn serve_takes_the_kinds_of_thing_an_app_takes_while_it_runs_and_refuses_another() {
    let (exit, printed) = run_files(&[
        (
            "app.lua",
            r#"
        local pencere = require("pencere")
        local outcome = pencere.serve({ page = "page.lua", takes = { "url", "file", "folder" }, fallback = function() print("fell back") end })
        local ok, why = pcall(pencere.serve, { page = "page.lua", takes = { "link" } })
        print(ok, why)
    "#,
        ),
        (
            "page.lua",
            "return { render = function() return pencere.div() end }",
        ),
    ]);
    assert_eq!(exit, Exit::Done(0));
    assert!(printed.contains("fell back"), "{printed}");
    assert!(
        printed.contains("takes: \"link\" is not one of"),
        "{printed}"
    );
    assert!(!printed.contains("true"), "{printed}");
}

#[test]
fn the_check_of_a_build_finds_a_script_that_does_not_compile() {
    let mut files = BTreeMap::new();
    files.insert("app.lua".to_owned(), b"print('fine')".to_vec());
    assert!(super::check(&files).is_ok());
    files.insert("lib/broken.lua".to_owned(), b"local = 3".to_vec());
    let why = super::check(&files).expect_err("a script that does not compile");
    assert!(why.contains("lib/broken.lua"), "{why}");
    let mut files = BTreeMap::new();
    files.insert("app.lua".to_owned(), b"".to_vec());
    files.insert("page.lua".to_owned(), vec![b'x'; 9 * 1024 * 1024]);
    let why = super::check(&files).expect_err("a page over the limit");
    assert!(why.contains("page.lua"), "{why}");
    // The page of an app with the layout is checked where it is, and so is a web page.
    let mut files = BTreeMap::new();
    files.insert("app.lua".to_owned(), b"".to_vec());
    files.insert("view/page.lua".to_owned(), vec![b'x'; 9 * 1024 * 1024]);
    let why = super::check(&files).expect_err("a page over the limit");
    assert!(why.contains("view/page.lua"), "{why}");
    let mut files = BTreeMap::new();
    files.insert("app.lua".to_owned(), b"".to_vec());
    files.insert("view/index.html".to_owned(), b"<p>".to_vec());
    files.insert("view/app.js".to_owned(), vec![b'x'; 9 * 1024 * 1024]);
    let why = super::check(&files).expect_err("a web page over the limit");
    assert!(why.contains("view/"), "{why}");
}

#[test]
fn a_loop_with_nothing_to_wait_for_ends_instead_of_hanging() {
    // `suspend` with no one to resume: nothing can wake the app.
    let started = std::time::Instant::now();
    let (exit, _) = run(r#"
        local pencere = require("pencere")
        pencere.process.run { "true" }
        print("ran")
        pencere.exit()
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// An app of the files listed (each of one byte), as the packed app has them.
fn app_with(paths: &[&str]) -> Files {
    Files::packed(
        paths
            .iter()
            .map(|path| ((*path).to_owned(), b"-".to_vec()))
            .collect(),
    )
}

fn specs_in(files: &Files, source: &str) -> mlua::Result<Vec<super::core::ViewSpec>> {
    let lua = mlua::Lua::new();
    let options: mlua::Table = lua.load(source).eval().expect("a table");
    super::serve::specs_of(&options, files)
}

/// The simple form: the page beside `app.lua`.
fn specs_from(source: &str) -> mlua::Result<Vec<super::core::ViewSpec>> {
    specs_in(&app_with(&["app.lua", "page.lua"]), source)
}

#[test]
fn serve_told_no_view_shows_the_ones_the_app_has() {
    use super::core::ViewSpec;
    let lua = |page: &str| ViewSpec::Lua {
        page: page.into(),
        assets: "assets".into(),
    };
    let web = |dir: &str| ViewSpec::Web {
        dir: dir.into(),
        access: None,
    };
    let laid_page = app_with(&["app.lua", "view/page.lua", "assets/a.svg"]);
    assert_eq!(
        specs_in(&laid_page, "return {}").expect("specs"),
        [lua("view/page.lua")]
    );
    let laid_web = app_with(&["app.lua", "view/index.html", "view/app.js"]);
    assert_eq!(
        specs_in(&laid_web, "return {}").expect("specs"),
        [web("view")]
    );
    // Both: the terminal's own kind first.
    let both = app_with(&["app.lua", "view/page.lua", "view/index.html"]);
    assert_eq!(
        specs_in(&both, "return {}").expect("specs"),
        [lua("view/page.lua"), web("view")]
    );
    // A view named without its place is where the app has it.
    assert_eq!(
        specs_in(
            &both,
            r#"return { views = { { kind = "web" }, { kind = "lua" } } }"#
        )
        .expect("specs"),
        [web("view"), lua("view/page.lua")]
    );
    // The simple form's `web/` is found the same way.
    let simple = app_with(&["app.lua", "web/index.html"]);
    assert_eq!(specs_in(&simple, "return {}").expect("specs"), [web("web")]);
    // `access` is the web page's, however it came to be offered.
    let specs = specs_in(
        &laid_web,
        r#"return { access = { connect = { "https://api.example.com" } } }"#,
    )
    .expect("specs");
    let [ViewSpec::Web { access, .. }] = specs.as_slice() else {
        panic!("a web view: {specs:?}");
    };
    assert!(access.is_some());
    // An app with no view says where one goes, and does not guess.
    let why = specs_in(&app_with(&["app.lua"]), "return {}")
        .expect_err("no view")
        .to_string();
    assert!(
        why.contains("view/page.lua") && why.contains("view/index.html"),
        "{why}"
    );
}

#[test]
fn serve_names_its_views_in_the_order_the_app_prefers_them() {
    use super::core::ViewSpec;
    let lua = |page: &str| ViewSpec::Lua {
        page: page.into(),
        assets: "assets".into(),
    };
    let web = |dir: &str| ViewSpec::Web {
        dir: dir.into(),
        access: None,
    };
    // Nothing named: the page the app has.
    assert_eq!(specs_from("return {}").expect("specs"), [lua("page.lua")]);
    assert_eq!(
        specs_from(r#"return { page = "ui.lua" }"#).expect("specs"),
        [lua("ui.lua")]
    );
    assert_eq!(
        specs_from(r#"return { web = "site" }"#).expect("specs"),
        [web("site")]
    );
    // Both: the terminal's own kind of view first, the web page for the terminals that have none.
    assert_eq!(
        specs_from(r#"return { page = "page.lua", web = "web" }"#).expect("specs"),
        [lua("page.lua"), web("web")]
    );
    assert_eq!(
        specs_from(r#"return { views = { { kind = "web", dir = "web" }, { kind = "lua" } } }"#)
            .expect("specs"),
        [web("web"), lua("page.lua")]
    );
    for (source, wanted) in [
        (r#"return { views = {} }"#, "empty"),
        (r#"return { views = { { kind = "gopher" } } }"#, "lua"),
        (
            r#"return { views = { { kind = "web" } }, web = "web" }"#,
            "goes in its entries",
        ),
        (
            r#"return { web = "web", access = { permissions = { "nose" } } }"#,
            "nose",
        ),
    ] {
        let why = specs_from(source).expect_err(source).to_string();
        assert!(why.contains(wanted), "{source}: {why}");
    }
}

#[test]
fn a_web_views_access_is_what_the_page_may_reach() {
    use super::core::ViewSpec;
    let specs = specs_from(
        r#"return { web = "web", access = { connect = { "https://api.example.com" }, permissions = { "camera", "clipboardWrite" } } }"#,
    )
    .expect("specs");
    let [
        ViewSpec::Web {
            access: Some(access),
            ..
        },
    ] = specs.as_slice()
    else {
        panic!("a web view with an access: {specs:?}");
    };
    assert_eq!(access.connect, ["https://api.example.com"]);
    assert_eq!(
        access.permissions,
        [
            pencere::Permission::Camera,
            pencere::Permission::ClipboardWrite
        ]
    );
}

#[test]
fn a_web_view_is_the_files_of_its_directory_with_index_html_as_its_entry() {
    use super::core::ViewSpec;
    let files = Files::packed(
        [
            ("app.lua", &b"-"[..]),
            ("web/index.html", b"<p>hi</p>"),
            ("web/app.js", b"let a"),
            ("web/css/site.css", b"p{}"),
            ("elsewhere/other.txt", b"no"),
        ]
        .into_iter()
        .map(|(path, bytes)| (path.to_owned(), bytes.to_vec()))
        .collect(),
    );
    let spec = |dir: &str| ViewSpec::Web {
        dir: dir.into(),
        access: None,
    };
    let views = super::serve::views_of(&files, &[spec("web")]).expect("a view");
    assert_eq!(views.len(), 1);
    let why = super::serve::views_of(&files, &[spec("elsewhere")]).expect_err("no entry");
    assert!(why.contains("index.html"), "{why}");
    let why = super::serve::views_of(&files, &[spec("nothing")]).expect_err("no files");
    assert!(why.contains("no files"), "{why}");
}

#[test]
fn a_hash_a_system_and_the_terminals_text_are_in_the_module() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        print(pencere.hash.sha256("abc"))
        print(pencere.hash.sha256(""))
        print(pencere.os.platform == "macos" or pencere.os.platform == "linux", type(pencere.os.arch))
        print(type(pencere.os.home()), pencere.os.tmpdir() ~= "")
        print(type(pencere.io.read_line), type(pencere.io.write), type(pencere.io.ewrite))
    "#);
    assert_eq!(exit, Exit::Done(0));
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines[0],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        lines[1],
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(lines[2], "true\tstring");
    assert_eq!(lines[3], "string\ttrue");
    // (Reading a line waits for the person; the end-to-end tests do not type.)
    assert_eq!(lines[4], "function\tfunction\tfunction");
}

#[test]
fn a_process_that_takes_too_long_is_ended_when_run_is_given_a_timeout() {
    let started = std::time::Instant::now();
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local result = pencere.process.run { argv = { "sleep", "30" }, timeout = 0.2 }
        print(result.timed_out, result.ok, result.signal)
        local quick = pencere.process.run { argv = { "true" }, timeout = 5 }
        print(quick.timed_out, quick.ok)
    "#);
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "true\tfalse\t9\nfalse\ttrue\n");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn files_that_change_under_a_directory_are_told_to_the_app_and_nothing_is_told_while_none_do() {
    let dir = std::env::temp_dir().join(format!("pencere-fswatch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let source = format!(
        r#"
        local pencere = require("pencere")
        local fs, time, path = pencere.fs, pencere.time, pencere.path
        local dir = {dir:?}
        local told = 0
        local seen = {{}}
        local watch = fs.watch(dir, function(changes)
            told += 1
            for _, change in ipairs(changes) do
                seen[#seen + 1] = path.basename(change.path) .. ":" .. change.kind
            end
        end)
        -- Nothing changes: nothing is told.
        time.sleep(0.4)
        print("quiet", told)
        fs.write(path.join(dir, "a.txt"), "one")
        time.sleep(0.6)
        print("told", told > 0, table.concat(seen, ","):find("a.txt", 1, true) ~= nil)
        print(watch:stop(), watch:stop())
        local before = told
        fs.write(path.join(dir, "b.txt"), "two")
        time.sleep(0.4)
        print("stopped", told == before)
        print(pcall(fs.watch, path.join(dir, "nope"), function() end))
    "#
    );
    let (exit, printed) = run(&source);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines[0], "quiet\t0", "{printed}");
    assert_eq!(lines[1], "told\ttrue\ttrue", "{printed}");
    assert_eq!(lines[2], "true\tfalse");
    assert_eq!(lines[3], "stopped\ttrue");
    assert!(lines[4].starts_with("false\tfs.watch: "), "{printed}");
}

#[test]
fn a_program_given_the_terminal_runs_and_the_app_goes_on_when_it_ends() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local result = pencere.handoff { "sh", "-c", "exit 7" }
        print(result.code, result.signal)
        local killed = pencere.handoff { argv = { "sh", "-c", "kill -9 $$" } }
        print(killed.code, killed.signal)
        print(pcall(pencere.handoff, { "no-such-program-here" }))
        print(pcall(pencere.handoff, {}))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines[0], "7\tnil");
    assert_eq!(lines[1], "nil\t9");
    assert!(
        lines[2].starts_with("false\thandoff: no-such-program-here"),
        "{printed}"
    );
    assert!(lines[3].starts_with("false\thandoff needs"), "{printed}");
}

// ---- what a program that edits files needs ------------------------------------------------------

#[test]
fn a_file_is_created_only_where_nothing_is_and_a_link_is_never_followed() {
    let dir = std::env::temp_dir().join(format!("pencere-create-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let target = dir.join("target-of-a-dangling-link");
    std::os::unix::fs::symlink(&target, dir.join("dangling")).expect("a link");
    std::fs::write(dir.join("kept"), "keep me").expect("a file");
    let source = format!(
        r#"
        local pencere = require("pencere")
        local fs, path = pencere.fs, pencere.path
        local dir = {dir:?}
        fs.create(path.join(dir, "new"))
        print(fs.stat(path.join(dir, "new")).size)
        print((pcall(fs.create, path.join(dir, "kept"))))
        print((pcall(fs.create, path.join(dir, "dangling"))))
        print(fs.exists(path.join(dir, "target-of-a-dangling-link")))
        print(fs.read(path.join(dir, "kept")))
        fs.rename(path.join(dir, "new"), path.join(dir, "renamed"))
        print(fs.exists(path.join(dir, "new")), fs.exists(path.join(dir, "renamed")))
        print(fs.writable(path.join(dir, "kept")), fs.writable(path.join(dir, "nowhere")))
        local links = {{}}
        for _, entry in ipairs(fs.list(dir)) do links[#links + 1] = entry.name .. ":" .. entry.kind .. ":" .. tostring(entry.kind_at) end
        print(table.concat(links, " "))
    "#
    );
    let (exit, printed) = run(&source);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "0\nfalse\nfalse\nfalse\nkeep me\nfalse\ttrue\ntrue\tfalse\ndangling:link:nil kept:file:nil renamed:file:nil\n"
    );
}

#[test]
fn output_that_is_not_text_comes_as_it_was_written_and_too_much_of_it_ends_the_program() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local result = pencere.process.run { argv = { "printf", "a\\0b\\nc\\r\\n\\0" }, raw = true }
        print(#result.stdout, (string.gsub(result.stdout, "%z", "0")))
        local lines = pencere.process.run { argv = { "printf", "a\\nb\\r\\n" } }
        print(lines.stdout == "a\nb")
        -- Past a megabyte the lines of the program are cut; raw is not.
        local big = pencere.process.run { argv = { "sh", "-c", "head -c 3000000 /dev/zero | tr '\\0' 'x'" }, raw = true }
        print(#big.stdout, big.overflowed)
        local capped = pencere.process.run { argv = { "sh", "-c", "yes" }, raw = true, max_output = 100000 }
        print(capped.overflowed, capped.ok, #capped.stdout < 1000000)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "8\ta0b\nc\r\n0\ntrue\n3000000\tfalse\ntrue\tfalse\ttrue\n"
    );
}

#[test]
fn what_a_program_may_say_is_counted_as_it_is_read_line_ends_and_empty_lines_included() {
    let started = std::time::Instant::now();
    // Lines with nothing in them are no bytes of text and a million of them are a million bytes
    // of lines; the program is a pipeline, and is ended whole.
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local capped = pencere.process.run {
            argv = { "sh", "-c", "cat /dev/zero | tr '\\0' '\\n'" },
            max_output = 1000000,
        }
        print(capped.overflowed, capped.ok, #capped.stdout, capped.code, capped.signal)
        local exact = pencere.process.run { argv = { "printf", "abcd" }, max_output = 4 }
        print(exact.overflowed, exact.ok, exact.stdout)
        local over = pencere.process.run { argv = { "printf", "abcde" }, max_output = 4 }
        print(over.overflowed, over.ok, over.stdout)
        local errors = pencere.process.run { argv = { "sh", "-c", "yes >&2" }, max_output = 10 }
        print(errors.overflowed, #errors.stderr)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "true\tfalse\t999999\tnil\t9\nfalse\ttrue\tabcd\ntrue\tfalse\tabcd\ntrue\t9\n"
    );
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_program_that_is_a_pipeline_is_ended_whole_by_a_timeout_and_by_the_end_of_the_app() {
    let dir = std::env::temp_dir().join(format!("pencere-group-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let pids = dir.join("pids");
    let started = std::time::Instant::now();
    let source = format!(
        r#"
        local pencere = require("pencere")
        -- Both parts of the pipeline hold the pipe the app reads; the shell's end alone frees nothing.
        local result = pencere.process.run {{ argv = {{ "sh", "-c", "sleep 30 | sleep 30" }}, timeout = 0.3 }}
        print(result.timed_out, result.ok, result.signal)
        -- Left running when the app ends: a program in the background of a shell, which is the group's.
        pencere.process.spawn {{
            argv = {{ "sh", "-c", "sleep 30 & echo $! > {pids}; wait" }},
        }}
        pencere.time.sleep(0.5)
    "#,
        pids = pids.display()
    );
    let (exit, printed) = run(&source);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "true\tfalse\t9\n");
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid: libc::pid_t = std::fs::read_to_string(&pids)
        .expect("a pid")
        .trim()
        .parse()
        .expect("a number");
    let _ = std::fs::remove_dir_all(&dir);
    // The sleep was not the shell, and it is gone with it (once the system has seen it go).
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let gone = loop {
        // SAFETY: asks whether a process exists; no signal is sent.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        if !alive || std::time::Instant::now() > until {
            break !alive;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(gone, "the program the shell started is still running");
}

#[test]
fn null_is_sent_as_null_and_the_machine_has_a_name_and_a_user() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local json = pencere.json
        print(json.encode({ git = json.null, list = {}, none = json.object() }))
        print(json.decode("null"), json.decode('{"a":null}').a)
        print(#pencere.os.hostname() > 0, #pencere.os.username() > 0)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "{\"git\":null,\"list\":[],\"none\":{}}\nnil\tnil\ntrue\ttrue\n"
    );
}

#[test]
fn text_is_counted_in_utf16_units_and_names_are_ordered_as_people_read_them() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local text = pencere.text
        local s = "aş😀z"
        print(text.units(s), text.units(s, 1, 1), text.units(s, 2, 3), text.units(s, 4, 7))
        print(text.index(s, 0), text.index(s, 1), text.index(s, 2), text.index(s, 3), text.index(s, 4), text.index(s, 5), text.index(s, 6))
        print(text.index(s, 1, 2), text.index(s, 2, 2), #s + 1)
        print(text.valid("abc"), text.valid("a\255b"), text.lossy("a\255b") == "a\239\191\189b")
        print(text.wire_size('a"b\n'), text.wire_size("ş"), text.wire_size("😀"), text.wire_size("\1"))
        print(text.wire_fit("abcdef", 1, 3), text.wire_fit("abcdef", 3, 100), text.wire_fit("ş😀ş", 1, 12), text.wire_fit("ş😀ş", 1, 5))
        local names = { "file10", "b.txt", "A.txt", "file9", "zdir" }
        table.sort(names, function(a, b) return text.compare(a, b, true) < 0 end)
        print(table.concat(names, " "), text.compare("a", "A"), text.compare("a", "A", true))
        -- A byte that is not text is one character, and the places are the real bytes'.
        print(text.index("a\255ş", 2), text.wire_size("a\255"), text.wire_fit("a\255b", 1, 4))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines[0], "5\t1\t1\t2");
    assert_eq!(lines[1], "1\t2\t4\tnil\t8\t9\tnil");
    assert_eq!(lines[2], "4\tnil\t9");
    assert_eq!(lines[3], "true\tfalse\ttrue");
    assert_eq!(lines[4], "4\t2\t4\t1");
    assert_eq!(lines[5], "3\t6\t8\t2\t1");
    assert_eq!(lines[6], "A.txt b.txt file9 file10 zdir\t0\t1");
    assert_eq!(lines[7], "3\t4\t2\t2");
}

#[test]
fn a_pattern_found_by_a_person_is_a_regex_with_words_for_what_is_wrong() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local regex = pencere.regex
        local re = regex.new("orders?\\b")
        print(re:find("no order here", 1))
        print(re:find("no order here", 8))
        print(re:find("x orders", 1))
        local word = regex.new("order", { whole_word = true, ignore_case = true })
        print(word:find("reorder ORDER", 1))
        print(word:find("orders", 1))
        print(regex.new("é+", {}):find("aééb", 1))
        print(regex.new("\\p{L}+É", { ignore_case = true }):find("1 abcé", 1))
        print(regex.new("^"):find("abc", 1))
        print(select(2, pcall(regex.new, "(a)\\1")))
        print(select(2, pcall(regex.new, "(?<=a)b")))
        print(regex.escape("a.b*c"), regex.new(regex.escape("a.b")):find("a.b", 1))
        local ok, why = pcall(regex.new, "(")
        print(ok, why)
        print(re:find("é order", 2))
        -- A negative start counts from the end, as `string.find` does.
        print(re:find("order and orders", -7), re:find("order", -100), re:find("order", 0), re:find("order", 7))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "4\t8\nnil\tnil\n3\t8\n9\t13\nnil\tnil\n2\t5\n3\t7\n1\t0\n\
         regex.new: this pattern uses a back-reference, which search does not support\n\
         regex.new: this pattern uses look-ahead or look-behind, which search does not support\n\
         a\\.b\\*c\t1\t3\nfalse\tregex.new: unclosed group\n4\t8\n\
         11\t1\t1\tnil\tnil\n"
    );
}

#[test]
fn an_app_has_an_icon_for_each_background_and_the_size_a_png_says_it_is() {
    // The start of a PNG: its signature and the header with a width and a height.
    let png = |side: u32| {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes
    };
    let files = Files::packed(BTreeMap::from([
        ("assets/dark-32.png".to_owned(), png(32)),
        ("assets/light-64.png".to_owned(), png(64)),
    ]));
    let lua = mlua::Lua::new();
    let list: mlua::Table = lua
        .load(
            r#"return {
                { file = "assets/dark-32.png", theme = "dark" },
                { file = "assets/light-64.png", theme = "light" },
                { file = "assets/dark-32.png" },
            }"#,
        )
        .eval()
        .expect("a table");
    let icons = super::serve::icons_of(&files, &list).expect("icons");
    assert_eq!(icons.len(), 3);
    assert_eq!(icons[0].sizes, ["32x32"]);
    assert_eq!(icons[0].theme, Some(pencere::IconTheme::Dark));
    assert_eq!(icons[1].sizes, ["64x64"]);
    assert_eq!(icons[1].theme, Some(pencere::IconTheme::Light));
    assert_eq!(icons[2].theme, None);
    assert!(icons[0].src.starts_with("data:image/png;base64,"));
    let bad: mlua::Table = lua
        .load(r#"return { { file = "assets/dark-32.png", theme = "blue" } }"#)
        .eval()
        .expect("a table");
    assert!(super::serve::icons_of(&files, &bad).is_err());
    // A file that is not a PNG, or whose first chunk is not the header, says no size: whatever bytes
    // are where the size would be are not one.
    let mut not_png = png(48);
    not_png[1] = b'X';
    let mut no_header = png(48);
    no_header[12..16].copy_from_slice(b"IDAT");
    let files = Files::packed(BTreeMap::from([
        ("assets/not.png".to_owned(), not_png),
        ("assets/headless.png".to_owned(), no_header),
    ]));
    let sizes = |file: &str| {
        let list: mlua::Table = lua
            .load(format!(r#"return {{ {{ file = "{file}" }} }}"#))
            .eval()
            .expect("a table");
        super::serve::icons_of(&files, &list).expect("icons")[0]
            .sizes
            .clone()
    };
    assert!(sizes("assets/not.png").is_empty());
    assert!(sizes("assets/headless.png").is_empty());
}

// ---- an app that is not the process --------------------------------------------------------

fn directory(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pencere-world-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir.canonicalize().expect("a path")
}

#[test]
fn an_environment_of_its_own_is_what_the_app_and_the_programs_it_runs_find() {
    let dir = directory("env");
    std::fs::write(dir.join("note.txt"), "in the app's directory").expect("a file");
    let (exit, printed) = run_with(
        &[(
            "app.lua",
            r#"
        local pencere = require("pencere")
        print(pencere.env.get("LAYERED"), pencere.env.get("HOME_OF_PROCESS"), pencere.os.home())
        print(pencere.fs.cwd() == pencere.env.get("WHERE"))
        print(pencere.path.absolute("x") == pencere.env.get("WHERE") .. "/x")
        print(pencere.fs.read("note.txt"), pencere.fs.exists("note.txt"))
        pencere.fs.write("made.txt", "made")
        print(pencere.fs.read(pencere.env.get("WHERE") .. "/made.txt"))
        local ran = pencere.process.run { "sh", "-c", "echo $LAYERED; pwd; echo \"${HOME_OF_PROCESS:-unset}\"" }
        print(ran.stdout)
        print(pencere.io.is_terminal("stdin"), pencere.io.read_line())
        local ended = false
        pencere.io.read_stdin(function() end, function() ended = true end)
        pencere.time.sleep(0.05)
        print(ended)
    "#,
        )],
        |mut config| {
            let mut vars = std::collections::BTreeMap::new();
            vars.insert("LAYERED".to_owned(), "layer".to_owned());
            vars.insert("HOME".to_owned(), "/the/layer/home".to_owned());
            vars.insert("PATH".to_owned(), std::env::var("PATH").unwrap_or_default());
            vars.insert("WHERE".to_owned(), dir.display().to_string());
            config.env = Some(super::Env {
                vars,
                cwd: dir.clone(),
                ..super::Env::default()
            });
            config
        },
    );
    assert_eq!(exit, Exit::Done(0));
    let shown = dir.display().to_string();
    assert_eq!(
        printed,
        format!(
            "layer\tnil\t/the/layer/home\ntrue\ntrue\nin the app's directory\ttrue\nmade\nlayer\n{shown}\nunset\nfalse\tnil\ntrue\n"
        )
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("made.txt")).expect("the file"),
        "made"
    );
    // The process itself was not touched.
    assert!(std::env::var("LAYERED").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reserved_module_is_found_before_a_file_of_the_app_with_its_name() {
    let (exit, printed) = run_with(
        &[
            (
                "app.lua",
                r#"
        local reserved = require("pencere.test")
        print(reserved.answer, require("other").answer)
        print(pcall(require, "pencere.nothing"))
    "#,
            ),
            ("pencere/test.lua", "return { answer = 'the file' }"),
            ("other.lua", "return { answer = 'other file' }"),
        ],
        |mut config| {
            config.modules.push(super::Module {
                name: "pencere.test".into(),
                load: Box::new(|lua| {
                    let table = lua.create_table()?;
                    table.set("answer", "reserved")?;
                    Ok(mlua::Value::Table(table))
                }),
            });
            config
        },
    );
    assert_eq!(exit, Exit::Done(0));
    assert!(
        printed.starts_with("reserved\tother file\nfalse\t"),
        "{printed}"
    );
}

#[test]
fn a_view_handed_over_is_served_by_the_one_who_holds_it_and_ends_when_it_says() {
    let (hand, handed) = std::sync::mpsc::channel::<super::Handed>();
    let holder = std::thread::spawn(move || {
        let taken = handed
            .recv_timeout(Duration::from_secs(10))
            .expect("the view");
        let mut conversation = pencere::Conversation::new(taken.options);
        assert!(conversation.send(r#"{"call":{"id":1,"method":"add","params":{"a":2,"b":3}}}"#));
        let said = conversation.receive(Duration::from_secs(10));
        assert!(
            matches!(&said, Some(pencere::Said::Message(text)) if text.contains("\"result\":5")),
            "{said:?}"
        );
        drop(conversation);
        taken.served.end(pencere::Outcome::Closed(pencere::Closed {
            by: pencere::EndedBy::Program,
            view: pencere::Shown {
                kind: pencere::Kind::Lua,
                version: "0.1".into(),
            },
            code: None,
            message: None,
        }));
    });
    let (exit, printed) = run_with(
        &[
            (
                "app.lua",
                r#"
        local pencere = require("pencere")
        local outcome = pencere.serve {
            page = "page.lua",
            calls = { add = function(params) return params.a + params.b end },
        }
        print("served", outcome.ended, outcome.status)
    "#,
            ),
            ("page.lua", "-- a page"),
        ],
        |mut config| {
            config.serve = super::Serve::Hand(hand);
            config
        },
    );
    holder.join().expect("the holder");
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "served\tprogram\t0\n");
}

#[test]
fn the_terminal_that_names_itself_is_told_to_the_app_and_read_by_it_while_the_view_is_served() {
    use pencere::{Conversation, Host, Said};

    let host = |version: &str| {
        Some(Host {
            name: "bateri".to_owned(),
            version: version.to_owned(),
        })
    };
    let (hand, handed) = std::sync::mpsc::channel::<super::Handed>();
    let holder = std::thread::spawn(move || {
        let taken = handed
            .recv_timeout(Duration::from_secs(10))
            .expect("the view");
        let mut conversation = Conversation::new(taken.options);
        // What the app says to the call `who`, as the view hears it.
        let who = |conversation: &mut Conversation, id: u32| {
            assert!(conversation.send(&format!(r#"{{"call":{{"id":{id},"method":"who"}}}}"#)));
            match conversation.receive(Duration::from_secs(10)) {
                Some(Said::Message(text)) => text,
                said => panic!("an answer, not {said:?}"),
            }
        };
        conversation.welcome(host("0.9.1"));
        assert!(who(&mut conversation, 1).contains("bateri 0.9.1"));
        // The same terminal again says nothing; another is told, and is the one the app reads.
        conversation.welcome(host("0.9.1"));
        conversation.welcome(host("0.9.2"));
        assert!(who(&mut conversation, 2).contains("bateri 0.9.2"));
        // A restart that names none leaves it unknown.
        conversation.welcome(None);
        assert!(who(&mut conversation, 3).contains("none"));
        drop(conversation);
        taken.served.end(pencere::Outcome::Closed(pencere::Closed {
            by: pencere::EndedBy::Program,
            view: pencere::Shown {
                kind: pencere::Kind::Lua,
                version: "0.1".into(),
            },
            code: None,
            message: None,
        }));
    });
    let (exit, printed) = run_with(
        &[
            (
                "app.lua",
                r#"
        local pencere = require("pencere")
        print("before", pencere.host())
        local outcome = pencere.serve {
            page = "page.lua",
            on_host = function(host) print("told", host.name, host.version) end,
            calls = {
                who = function()
                    local host = pencere.host()
                    return host and (host.name .. " " .. host.version) or "none"
                end,
            },
        }
        print("after", pencere.host())
    "#,
            ),
            ("page.lua", "-- a page"),
        ],
        |mut config| {
            config.serve = super::Serve::Hand(hand);
            config
        },
    );
    holder.join().expect("the holder");
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(
        printed,
        "before\tnil\ntold\tbateri\t0.9.1\ntold\tbateri\t0.9.2\nafter\tnil\n"
    );
}

#[test]
fn a_view_handed_over_and_let_go_of_is_over_as_when_the_program_closes_it() {
    let (hand, handed) = std::sync::mpsc::channel::<super::Handed>();
    let holder = std::thread::spawn(move || {
        let taken = handed
            .recv_timeout(Duration::from_secs(10))
            .expect("the view");
        drop(taken);
    });
    let (exit, printed) = run_with(
        &[
            (
                "app.lua",
                r#"
        local pencere = require("pencere")
        local outcome = pencere.serve { page = "page.lua" }
        print("over", outcome.ended)
    "#,
            ),
            ("page.lua", "-- a page"),
        ],
        |mut config| {
            config.serve = super::Serve::Hand(hand);
            config
        },
    );
    holder.join().expect("the holder");
    assert_eq!(exit, Exit::Done(0));
    assert_eq!(printed, "over\tprogram\n");
}

/// The calls and the subscriptions of the view reach the loop in the order the view made them:
/// the library hands them over on the thread that reads the view, and none waits for another's
/// answer to be handed over.
#[test]
fn the_requests_of_the_view_reach_the_loop_in_the_order_the_view_made_them() {
    use std::rc::Rc;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use mlua::{Lua, Table};
    use pencere::{Conversation, ViewControl};

    use super::core::{Core, Log};
    use super::events::{Event, channel_pair};

    let (events, inbox) = channel_pair().expect("a pipe");
    let (_, unused) = channel_pair().expect("a pipe");
    let core = Rc::new_cyclic(|me| {
        Core::new(
            Lua::new(),
            events,
            unused,
            Files::packed(BTreeMap::from([(
                "view/page.lua".to_owned(),
                b"return { render = function() return pencere.div() end }".to_vec(),
            )])),
            Vec::new(),
            "test".into(),
            Log::new(None).expect("a log"),
            ViewControl::new(),
            Arc::new(Mutex::new(None)),
            Arc::new(AtomicBool::new(false)),
            me.clone(),
            Rc::new(super::world::World::new(None)),
            None,
        )
    });
    let options: Table = core
        .lua()
        .load("return { calls = { edit = function() end }, topics = { changes = function() end } }")
        .eval()
        .expect("the options");
    let (serving, _, _, _) = super::serve::prepare(&core, &options).expect("prepared");
    let mut conversation = Conversation::new(serving);
    // As many as may be out at once and no more (64 calls): none is answered here.
    for n in 1..=60 {
        let message = if n % 10 == 0 {
            format!(r#"{{"subscribe":{{"id":{n},"topic":"changes","params":{{"n":{n}}}}}}}"#)
        } else {
            format!(r#"{{"call":{{"id":{n},"method":"edit","params":{{"n":{n}}}}}}}"#)
        };
        assert!(conversation.send(&message));
    }
    let order: Vec<u64> = inbox
        .take()
        .into_iter()
        .filter_map(|event| match event {
            Event::Call(call) => call.params["n"].as_u64(),
            Event::Subscribe(subscribe) => subscribe.params["n"].as_u64().map(|n| n + 1000),
            _ => None,
        })
        .collect();
    let expected: Vec<u64> = (1..=60)
        .map(|n| if n % 10 == 0 { n + 1000 } else { n })
        .collect();
    assert_eq!(order, expected);
}

// ---- the reference says what the runner gives --------------------------------------------------

/// The reference of the library, as the tests read it.
const REFERENCE: &str = include_str!("../../types/program.luau");

/// The handles the runner makes as tables, each with the code that makes one.
const TABLE_HANDLES: &[(&str, &str)] = &[
    ("Task", "pencere.task.spawn(function() end)"),
    ("Event", "pencere.task.event()"),
    ("Queue", "pencere.task.queue()"),
    ("Backoff", "pencere.task.backoff()"),
    ("Pattern", r#"pencere.regex.new("a")"#),
    ("Hasher", r#"pencere.hash.new("sha256")"#),
    ("Db", r#"pencere.sqlite.open(":memory:")"#),
    // `{ws}` is the port of a server that is there to be connected to.
    ("Socket", r#"pencere.ws.connect("ws://127.0.0.1:{ws}/")"#),
    ("Worker", r#"pencere.worker.start("echo")"#),
    (
        "Doc",
        r#"pencere.pdf.open({ data = "%PDF-1.0\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/MediaBox[0 0 3 3]/Parent 2 0 R>>endobj\ntrailer<</Root 1 0 R>>" })"#,
    ),
    ("Timer", "pencere.time.after(60, function() end)"),
    (
        "Watch",
        "pencere.fs.watch(pencere.os.tmpdir(), function() end)",
    ),
    ("Child", r#"pencere.process.spawn({ argv = { "true" } })"#),
    (
        "SignalHook",
        r#"pencere.process.on_signal("usr1", function() end)"#,
    ),
    ("File", r#"pencere.fs.open("/dev/null")"#),
    ("Lock", "pencere.fs.lock(pencere.os.tmpdir())"),
    ("Reading", "pencere.io.read_stdin(function() end)"),
];

/// What a handle of a table gives by `__index`, which cannot be listed from Lua: the tests of the handle read it.
const INDEXED: &[(&str, &[&str])] = &[("Socket", &["closed", "protocol"])];

/// The handles that are the interpreter's own (they cannot be listed from Lua), with the type that
/// registers their methods and the source it is in.
const NATIVE_HANDLES: &[(&str, &str, &str)] = &[
    ("Call", "CallHandle", include_str!("serve.rs")),
    (
        "Subscription",
        "SubscriptionHandle",
        include_str!("serve.rs"),
    ),
];

/// The names of the module and of each table in it, each with what it is, and the names of what
/// each handle has: run on the module of the runner and on the reference, which is a module too.
fn walk_script(handles: &str) -> String {
    format!(
        r#"
        local pencere = require("pencere")
        local reference = require("reference")
        local function kind(value)
            local what = type(value)
            return (what == "function" or what == "table") and what or "value"
        end
        local function walk(label, module)
            local lines = {{}}
            for name, value in pairs(module) do
                lines[#lines + 1] = name .. " " .. kind(value)
                if type(value) == "table" and name ~= "args" then
                    for member, inner in pairs(value) do
                        lines[#lines + 1] = name .. "." .. member .. " " .. kind(inner)
                    end
                end
            end
            table.sort(lines)
            for _, line in ipairs(lines) do print(label .. ":" .. line) end
        end
        walk("given", pencere)
        walk("said", reference)
        local handles = {{ {handles} }}
        local names = {{}}
        for name in pairs(handles) do names[#names + 1] = name end
        table.sort(names)
        for _, name in ipairs(names) do
            local object = handles[name]()
            local keys = {{}}
            for key in pairs(object) do keys[#keys + 1] = key end
            table.sort(keys)
            print("handle:" .. name .. " " .. table.concat(keys, " "))
            if object.stop then object:stop() end
        end
    "#
    )
}

/// The types the reference exports with the names that begin a line of their braces (a field or a
/// method, one to a line), and whether the line is a method of the handle.
fn types_of(reference: &str) -> BTreeMap<String, Vec<(String, bool)>> {
    let braces = |line: &str| line.matches('{').count() as i64 - line.matches('}').count() as i64;
    let mut types = BTreeMap::new();
    let mut open: Option<(String, i64)> = None;
    for line in reference.lines() {
        let line = line.trim();
        if line.starts_with("--") {
            continue;
        }
        match &mut open {
            None => {
                let Some((name, body)) = line
                    .strip_prefix("export type ")
                    .and_then(|rest| rest.split_once(" = "))
                else {
                    continue;
                };
                if braces(body) > 0 {
                    types.insert(name.to_owned(), Vec::new());
                    open = Some((name.to_owned(), braces(body)));
                }
            }
            Some((name, depth)) => {
                if *depth == 1
                    && let Some((key, _)) = line.split_once(':')
                    && !key.is_empty()
                    && key.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
                    && let Some(fields) = types.get_mut(name)
                {
                    fields.push((key.to_owned(), line.contains("(self: ")));
                }
                *depth += braces(line);
                if *depth <= 0 {
                    open = None;
                }
            }
        }
    }
    types
}

/// The strings of the union `export type Code = | "a" | "b"`.
fn codes_of(reference: &str) -> Vec<String> {
    reference
        .lines()
        .skip_while(|line| line.trim() != "export type Code =")
        .skip(1)
        .take_while(|line| line.trim_start().starts_with('|'))
        .filter_map(|line| line.split('"').nth(1))
        .map(str::to_owned)
        .collect()
}

/// The names a type of the interpreter's gives its handles: the fields and methods it registers.
fn registered(source: &str, owner: &str) -> Vec<String> {
    let start = source
        .find(&format!("impl UserData for {owner} {{"))
        .expect("the handle registers its names");
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
    let mut names: Vec<String> = ["add_field_method_get(", "add_method(", "add_method_mut("]
        .iter()
        .flat_map(|call| body.split(call).skip(1))
        .filter_map(|rest| rest.trim_start().strip_prefix('"')?.split('"').next())
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// `process.run` is `ProcessRunOptions` in the reference, and `io.read_line` is `IoReadLineOptions`.
fn options_type(function: &str) -> String {
    let mut name = String::new();
    for part in function.split(['.', '_']) {
        name.extend(part.chars().take(1).flat_map(char::to_uppercase));
        name.extend(part.chars().skip(1));
    }
    name + "Options"
}

/// What the reference and the runner say differently, each as a line that starts with the name.
fn drift(reference: &str) -> Vec<String> {
    let port = ws::quiet_server().to_string();
    let handles: String = TABLE_HANDLES
        .iter()
        .map(|(name, make)| {
            format!(
                "{name} = function() return {} end,",
                make.replace("{ws}", &port)
            )
        })
        .collect();
    let script = walk_script(&handles);
    let (exit, printed) = run_files(&[
        ("app.lua", &script),
        ("reference.lua", reference),
        ("echo.lua", "return {}"),
    ]);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let side = |label: &str| -> Vec<&str> {
        printed
            .lines()
            .filter_map(|line| line.strip_prefix(label)?.strip_prefix(':'))
            .collect()
    };
    let mut drift = Vec::new();
    let (given, said) = (side("given"), side("said"));
    let describe = |line: &str| {
        let (name, kind) = line.split_once(' ').unwrap_or((line, ""));
        format!("{name} ({kind})")
    };
    for line in &given {
        if !said.contains(line) {
            drift.push(format!(
                "{}: the runner gives it and the reference does not",
                describe(line)
            ));
        }
    }
    for line in &said {
        if !given.contains(line) {
            drift.push(format!(
                "{}: the reference has it and the runner does not give it",
                describe(line)
            ));
        }
    }

    let types = types_of(reference);
    let said_of = |name: &str| -> Option<Vec<String>> {
        let mut names: Vec<String> = types
            .get(name)?
            .iter()
            .map(|(key, _)| key.clone())
            .collect();
        names.sort();
        Some(names)
    };
    let mut compare = |name: &str, given: Vec<String>, what: &str| {
        let Some(said) = said_of(name) else {
            drift.push(format!("{name}: the reference has no type of that name"));
            return;
        };
        for key in given.iter().filter(|key| !said.contains(key)) {
            drift.push(format!(
                "{name}.{key}: the runner {what} it and the reference does not say it"
            ));
        }
        for key in said.iter().filter(|key| !given.contains(key)) {
            drift.push(format!(
                "{name}.{key}: the reference says it and the runner does not {what} it"
            ));
        }
    };
    for (function, keys) in super::options::FUNCTIONS {
        let given = keys.iter().map(|key| (*key).to_owned()).collect();
        compare(&options_type(function), given, "reads");
    }
    for line in printed
        .lines()
        .filter_map(|line| line.strip_prefix("handle:"))
    {
        let mut names = line.split(' ');
        let name = names.next().unwrap_or_default();
        let mut given: Vec<String> = names.map(str::to_owned).collect();
        given.extend(
            INDEXED
                .iter()
                .filter(|(handle, _)| *handle == name)
                .flat_map(|(_, keys)| keys.iter().map(|key| (*key).to_owned())),
        );
        compare(name, given, "gives");
    }
    for (name, owner, source) in NATIVE_HANDLES {
        compare(name, registered(source, owner), "gives");
    }

    let made: Vec<&str> = TABLE_HANDLES
        .iter()
        .map(|(name, _)| *name)
        .chain(NATIVE_HANDLES.iter().map(|(name, _, _)| *name))
        .collect();
    for (name, fields) in &types {
        if fields.iter().any(|(_, method)| *method) && !made.contains(&name.as_str()) {
            drift.push(format!(
                "{name}: a handle the reference says that the tests do not make"
            ));
        }
    }
    let codes = codes_of(reference);
    for code in super::failure::CODES
        .iter()
        .filter(|code| !codes.iter().any(|c| c == *code))
    {
        drift.push(format!(
            "{code}: a code of the runner the reference does not list"
        ));
    }
    for code in codes
        .iter()
        .filter(|code| !super::failure::CODES.contains(&code.as_str()))
    {
        drift.push(format!(
            "{code}: a code the reference lists and the runner does not have"
        ));
    }
    drift
}

#[test]
fn the_reference_says_what_the_runner_gives() {
    let drift = drift(REFERENCE);
    assert!(
        drift.is_empty(),
        "the reference and the runner differ:\n{}",
        drift.join("\n")
    );
}

#[test]
fn a_name_the_reference_or_the_runner_has_alone_fails_by_the_name() {
    let changed = REFERENCE
        // A function the runner has and the reference has not, and one the other way round.
        .replace("function fs.read(", "function fs.read_removed(")
        .replace(
            "\nreturn pencere\n",
            "\nfunction fs.invented() end\nreturn pencere\n",
        )
        // A key of an options table, each way.
        .replacen(
            "export type FsRemoveOptions = {",
            "export type FsRemoveOptions = {\n\tinvented: boolean?,",
            1,
        )
        .replacen("\trecursive: boolean?,", "\trecurse: boolean?,", 1)
        // A method of a handle.
        .replacen("\tactive: (self: Timer)", "\tactiv: (self: Timer)", 1);
    assert_ne!(changed, REFERENCE);
    let drift = drift(&changed);
    for name in [
        "fs.read (function): the runner gives it",
        "fs.read_removed (function): the reference has it",
        "fs.invented (function): the reference has it",
        "FsRemoveOptions.invented: the reference says it",
        "FsRemoveOptions.recurse: the reference says it",
        "FsRemoveOptions.recursive: the runner reads it",
        "Timer.activ: the reference says it",
        "Timer.active: the runner gives it",
    ] {
        assert!(
            drift.iter().any(|line| line.starts_with(name)),
            "{name} is not in {drift:#?}"
        );
    }
    assert_eq!(drift.len(), 8, "{drift:#?}");
}

// ---- what is wrong in the runner's own corners ---------------------------------------------

#[test]
fn a_time_further_off_than_the_clock_can_say_is_a_failure_and_not_a_panic() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        print(select(2, pcall(pencere.time.after, 1e19, function() end)))
        print(select(2, pcall(pencere.time.every, 1e19, function() end)))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(
        printed
            .matches("seconds is further off than the clock can say")
            .count()
            == 2,
        "{printed}"
    );
}

#[test]
fn a_variable_that_is_not_text_is_left_out_of_the_environment() {
    use std::os::unix::ffi::OsStringExt;
    let kept = super::world::text_vars(
        [
            (b"TEXT".to_vec(), b"yes".to_vec()),
            (b"BYTES".to_vec(), b"\xff\xfe".to_vec()),
            (b"\xffNAME".to_vec(), b"x".to_vec()),
        ]
        .into_iter()
        .map(|(name, value)| {
            (
                std::ffi::OsString::from_vec(name),
                std::ffi::OsString::from_vec(value),
            )
        }),
    );
    assert_eq!(kept, vec![("TEXT".to_owned(), "yes".to_owned())]);
}

#[test]
fn an_app_whose_only_wait_is_a_file_for_the_view_goes_on_when_it_is_answered() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local ok = pcall(pencere.files.attach, "/there/is/no/such/file")
        print("after", ok)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "after\tfalse\n");
}

#[test]
fn a_pattern_may_name_a_script_in_either_kind_of_runner() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        print(pencere.regex.new("\\p{Greek}+"):find("abc αβγ", 1))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "5\t10\n");
}

#[test]
fn a_task_nobody_waits_for_that_fails_with_an_answer_is_told_in_the_log() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        pencere.time.after(0.01, function()
            error({ code = "gone-wrong", message = "words" })
        end)
        pencere.time.sleep(0.1)
        print("went on")
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.contains("gone-wrong: words"), "{printed}");
}

#[test]
fn a_test_stands_in_for_the_clock_and_the_names_of_the_machine() {
    let (exit, printed) = run_with(
        &[(
            "app.lua",
            r#"
            local pencere = require("pencere")
            print(pencere.time.now(), pencere.time.monotonic() >= 0, pencere.os.hostname(), pencere.os.username())
        "#,
        )],
        |mut config| {
            config.env = Some(super::Env {
                clock: Some(super::Clock::new(|| 1_000.0)),
                hostname: Some("the-host".to_owned()),
                username: Some("the-user".to_owned()),
                ..super::Env::default()
            });
            config
        },
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "1000\ttrue\tthe-host\tthe-user\n");
}

#[test]
fn a_program_run_to_its_end_for_a_test_has_its_own_output_and_input_a_clock_that_goes_to_its_timers_and_programs_that_are_functions()
 {
    let out: super::Sink = std::sync::Arc::default();
    let err: super::Sink = std::sync::Arc::default();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let moved = std::sync::Arc::new(std::sync::Mutex::new(1_000.0_f64));
    let (read, set) = (moved.clone(), moved.clone());
    let (collect, answers) = (out.clone(), err.clone());
    let heard = seen.clone();
    let (exit, printed) = run_with(
        &[(
            "app.lua",
            r#"
            local pencere = require("pencere")
            local line = pencere.io.read_line()
            pencere.io.write("said " .. line .. "\n")
            pencere.io.ewrite("warned\n")
            local began = pencere.time.now()
            pencere.time.sleep(60)
            print("slept", math.floor(pencere.time.now() - began + 0.5))
            local ran = pencere.process.run { "docker", "ps", "-a" }
            print("docker", ran.stdout, ran.stderr, ran.code)
        "#,
        )],
        move |mut config| {
            config.env = Some(super::Env {
                clock: Some(super::Clock::jumping(
                    move || *read.lock().expect("a clock"),
                    move |to| *set.lock().expect("a clock") = to,
                )),
                cwd: std::env::temp_dir(),
                stdout: Some(collect),
                stderr: Some(answers),
                stdin: Some(b"hello\nrest\n".to_vec()),
                programs: Some(super::Programs {
                    names: vec!["docker".to_owned()],
                    run: std::sync::Arc::new(move |argv, input| {
                        heard.lock().expect("a list").push(format!(
                            "{} {}",
                            argv.join(" "),
                            input.len()
                        ));
                        super::Stood {
                            stdout: b"two".to_vec(),
                            stderr: b"warn".to_vec(),
                            code: 4,
                        }
                    }),
                }),
                ..super::Env::default()
            });
            config
        },
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        String::from_utf8_lossy(&out.lock().expect("a sink")),
        "said hello\n"
    );
    assert!(String::from_utf8_lossy(&err.lock().expect("a sink")).contains("warned\n"));
    assert!(printed.contains("slept\t60"), "{printed}");
    assert!(printed.contains("docker\ttwo\twarn\t4"), "{printed}");
    assert_eq!(
        *seen.lock().expect("a list"),
        vec!["docker ps -a 0".to_owned()]
    );
}

// ---- what a failure is, and what is a mistake of the one who calls ---------------------------

#[test]
fn what_goes_wrong_on_the_machine_is_a_failure_with_a_code_and_what_it_is_about() {
    let dir = std::env::temp_dir().join(format!("pencere-failures-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("full")).expect("a directory");
    std::fs::write(dir.join("full/file"), "x").expect("a file");
    std::fs::write(dir.join("plain"), "x").expect("a file");
    let source = format!(
        r#"
        local pencere = require("pencere")
        local fs, dir = pencere.fs, "{dir}"
        local function code(fn, ...)
            local ok, err = pcall(fn, ...)
            print(type(err) == "table" and err.code or tostring(err), type(err) == "table" and err.path or "")
            return err
        end
        local gone = code(fs.read, dir .. "/yok")
        print(gone.path == dir .. "/yok", tostring(gone) == gone.message, gone.message:find("fs.read", 1, true) == 1)
        code(fs.create, dir .. "/plain")
        code(fs.remove, dir .. "/full")
        code(fs.list, dir .. "/plain")
        code(fs.read, dir .. "/full")
        code(pencere.process.spawn, {{ argv = {{ "/yok/yok" }} }})
        local bad = code(pencere.json.decode, "[1, 2,")
        print(bad.at)
        local worse = code(pencere.regex.new, "ab(")
        print(worse.at)
        code(pencere.exit, 300)
        local own = pencere.failure("mine", "my words", {{ extra = 7 }})
        print(own.code, tostring(own), own.extra)
    "#,
        dir = dir.display()
    );
    let (exit, printed) = run(&source);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let d = dir.display();
    assert_eq!(
        printed,
        format!(
            "not-found\t{d}/yok\ntrue\ttrue\ttrue\nexists\t{d}/plain\nnot-empty\t{d}/full\n\
             not-a-directory\t{d}/plain\nis-a-directory\t{d}/full\nnot-found\t/yok/yok\n\
             invalid\t\n6\ninvalid\t\n3\ninvalid\t\nmine\tmy words\t7\n"
        )
    );
}

#[test]
fn a_mistake_of_the_one_who_calls_is_words_that_name_the_function_and_the_line() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local function why(fn)
            local ok, err = pcall(fn)
            print(type(err), (string.gsub(tostring(err), "\n.*", "")))
        end
        why(function() pencere.serve({ titel = "x" }) end)
        why(function() pencere.fs.read("a", {}, "b") end)
        why(function() pencere.fs.read({}) end)
        why(function() pencere.fs.remove("/yok", { recurse = true }) end)
        why(function() pencere.process.run({ argv = { "true" }, timout = 1 }) end)
        local timer = pencere.time.after(60, function() end)
        why(function() timer:cancel(1, 2) end)
        why(function() pencere.fs.read = nil end)
        print(timer:active(), timer:stop(), timer:active())
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    for (line, words) in lines.iter().zip([
        "string\tapp.lua:7: serve: `titel` is not an option of it",
        "string\tapp.lua:8: fs.read: takes at most 2 arguments",
        "string\tapp.lua:9: fs.read: bad argument",
        "string\tapp.lua:10: fs.remove: `recurse` is not an option of it",
        "string\tapp.lua:11: process.run: `timout` is not an option of it",
    ]) {
        assert!(line.starts_with(words), "{line} should start with {words}");
    }
    assert!(lines[5].contains("takes at most 0 arguments"), "{printed}");
    assert!(lines[6].contains("readonly"), "{printed}");
    assert_eq!(lines[7], "true\ttrue\tfalse");
}

#[test]
fn a_name_that_is_not_text_is_listed_read_and_written_as_it_is() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = std::env::temp_dir().join(format!("pencere-bytes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
    // Some systems do not take a name that is not text (macOS's own file system does not).
    if std::fs::write(dir.join(name), "inside").is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let source = format!(
        r#"
        local pencere = require("pencere")
        local dir = "{dir}"
        local entries = pencere.fs.list(dir)
        local name = entries[1].name
        print(#entries, name == "caf\xe9.txt", pencere.fs.read(pencere.path.join(dir, name)))
        pencere.fs.write(pencere.path.join(dir, "caf\xe9.copy"), "again")
        print(pencere.path.basename(pencere.path.join(dir, name)) == name, pencere.path.extension(name))
        local wire = pencere.text.to_wire(name)
        print(pencere.text.valid(wire), pencere.text.from_wire(wire) == name)
        print(pencere.text.from_wire(pencere.text.to_wire("a\u{{F781}}\xff\u{{F700}}b")) == "a\u{{F781}}\xff\u{{F700}}b")
        print(pcall(pencere.json.encode, {{ name }}))
    "#,
        dir = dir.display()
    );
    let (exit, printed) = run(&source);
    let again = std::fs::read(dir.join(std::ffi::OsStr::from_bytes(b"caf\xe9.copy")));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(again.expect("the copy"), b"again");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines[0], "1\ttrue\tinside", "{printed}");
    assert_eq!(lines[1], "true\ttxt");
    assert_eq!(lines[2], "true\ttrue");
    assert_eq!(lines[3], "true");
    assert!(lines[4].starts_with("false\tjson.encode:"), "{printed}");
}

#[test]
fn what_a_handler_raises_of_the_library_is_the_answer_the_view_gets_with_its_code() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local ok, err = pcall(pencere.fs.read, "/yok/yok")
        return err
    "#);
    // The value the script gives back is not read here: the handler's raising is, as `serve` reads it.
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lua = mlua::Lua::new();
    let raised: mlua::Value = lua
        .load("return { code = 'not-found', message = 'fs.read: /yok: gone' }")
        .eval()
        .expect("a table");
    let answer = super::serve::view_error(&raised);
    assert_eq!(answer.code(), "not-found");
    assert_eq!(answer.message(), Some("fs.read: /yok: gone"));
}

// ---- tasks: waiting, ending, and what an end must not cut -----------------------------------------

#[test]
fn a_cancel_a_task_tolerated_is_raised_again_at_the_next_wait() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local task, time = pencere.task, pencere.time
        local t = task.spawn(function()
            local ok, err = pcall(time.sleep, 60)
            print("first", ok, type(err) == "table" and err.code)
            local again, why = pcall(time.sleep, 0)
            print("second", again, type(why) == "table" and why.code, task.cancelled())
            time.sleep(0)
            print("never")
        end)
        t:cancel({ wait = true })
        print("done", t.done, pcall(t.wait, t))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(
        printed.starts_with(
            "first\tfalse\tcancelled\nsecond\tfalse\tcancelled\ttrue\ndone\ttrue\tfalse\t"
        ),
        "{printed}"
    );
    assert!(!printed.contains("never"), "{printed}");
}

#[test]
fn what_is_shielded_is_finished_and_the_cancel_is_raised_when_it_returns() {
    let dir = std::env::temp_dir().join(format!("pencere-shield-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        local t = task.spawn(function()
            time.sleep(60)
        end)
        local saver = task.spawn(function()
            local ok, err = pcall(task.shield, function()
                time.sleep(0.05)
                fs.write("{dir}/saved", "whole")
                print("shield sees", task.cancelled())
            end)
            print("after", ok, type(err) == "table" and err.code)
        end)
        saver:cancel({{ wait = true }})
        print(fs.read("{dir}/saved"))
        t:cancel({{ wait = true }})
    "#,
        dir = dir.display()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "shield sees\ttrue\nafter\tfalse\tcancelled\nwhole\n"
    );
}

#[test]
fn a_program_that_a_task_runs_ends_with_the_task_that_times_out_or_is_cancelled() {
    let dir = std::env::temp_dir().join(format!("pencere-ends-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local task, process, fs = pencere.task, pencere.process, pencere.fs
        local function alive(file)
            local pid = fs.read(file):gsub("%s+", "")
            return process.run({{ "kill", "-0", pid }}).ok
        end
        local started = pencere.time.monotonic()
        local ok, err = pcall(task.timeout, 0.2, function()
            process.run({{ "sh", "-c", "echo $$ > {dir}/a; exec sleep 30" }})
        end)
        print("timeout", ok, type(err) == "table" and err.code, alive("{dir}/a"))
        -- A program that ignores the first signal is ended by the second.
        local t = task.spawn(function()
            process.run({{ "sh", "-c", "trap '' TERM; echo $$ > {dir}/b; while true; do sleep 1; done" }})
        end)
        pencere.time.sleep(0.2)
        t:cancel({{ wait = true }})
        print("cancel", t.done, alive("{dir}/b"), pencere.time.monotonic() - started < 5)
    "#,
        dir = dir.display()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "timeout\tfalse\ttimeout\tfalse\ncancel\ttrue\tfalse\ttrue\n"
    );
}

#[test]
fn the_first_failure_of_a_group_cancels_the_rest_and_a_waiter_that_is_cancelled_leaves_the_task_it_waited_for()
 {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local task, time = pencere.task, pencere.time
        local ended = {}
        local function slow(name)
            return function()
                local ok = pcall(time.sleep, 60)
                ended[#ended + 1] = name
                time.sleep(0)
            end
        end
        local ok, err = pcall(task.all, {
            slow("one"),
            function() time.sleep(0.05) error({ code = "boom", message = "it broke" }) end,
            slow("two"),
        })
        print("all", ok, err.code, table.concat(ended, ","))
        local results = task.settle({ function() return 1, 2 end, function() error({ code = "no" }) end })
        print("settle", results[1][1], results[1][2], results[1][3], results[2][1], results[2][2].code)
        print("race", task.race({ function() time.sleep(60) end, function() time.sleep(0.01) return "quick" end }))
        -- A task that waits for another and is cancelled does not cancel the one it waited for.
        local worker = task.spawn(function() time.sleep(0.2) return "worked" end)
        local waiter = task.spawn(function() return worker:wait() end)
        time.sleep(0.02)
        waiter:cancel({ wait = true })
        print("waiter", waiter.done, worker.done, worker:wait())
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "all\tfalse\tboom\tone,two\nsettle\ttrue\t1\t2\tfalse\tno\nrace\t2\tquick\nwaiter\ttrue\tfalse\tworked\n"
    );
}

#[test]
fn what_is_pending_when_the_script_ends_is_cancelled_and_cleaned_up_before_the_app_ends() {
    let dir = std::env::temp_dir().join(format!("pencere-end-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        task.spawn(function()
            fs.write("{dir}/part", "half")
            local ok = pcall(time.sleep, 60)
            task.shield(function()
                fs.remove("{dir}/part")
                time.sleep(0.05)
                print("cleaned up", ok)
            end)
        end)
        local child = task.spawn(function()
            pencere.process.run({{ "sh", "-c", "echo $$ > {dir}/pid; exec sleep 30" }})
        end)
        time.sleep(0.2)
        print("script ends")
    "#,
        dir = dir.display()
    ));
    let part = dir.join("part").exists();
    let pid = std::fs::read_to_string(dir.join("pid")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "script ends\ncleaned up\tfalse\n");
    assert!(!part, "the part file was left");
    let gone = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .status()
        .map(|status| !status.success())
        .unwrap_or(false);
    assert!(gone, "the program the task ran was left");
}

#[test]
fn an_event_a_queue_and_a_backoff_wake_wait_and_space_what_waits_on_them() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local task, time = pencere.task, pencere.time
        local event = task.event()
        local woken = {}
        local a = task.spawn(function() woken[#woken + 1] = tostring((event:wait())) end)
        local b = task.spawn(function() local fired, x, y = event:wait() woken[#woken + 1] = tostring(fired) .. x .. y end)
        event:fire("x", "y")
        print("event", table.concat(woken, ","), event:wait(0.01))
        local queue = task.queue()
        local order = {}
        local function job(name)
            return task.spawn(function()
                queue:run(function() order[#order + 1] = name .. "+" time.sleep(0.02) order[#order + 1] = name .. "-" end)
            end)
        end
        local one, two, three = job("1"), job("2"), job("3")
        print("size", queue:size())
        two:cancel({ wait = true })
        one:wait()
        three:wait()
        print("queue", table.concat(order, " "), queue:size())
        local backoff = task.backoff({ first = 0.01, longest = 0.02, factor = 2 })
        local began = time.monotonic()
        backoff:wait()
        backoff:wait()
        backoff:wait()
        local took = time.monotonic() - began
        backoff:reset()
        print("backoff", took > 0.045 and took < 0.5)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "event\ttrue,truexy\tfalse\nsize\t2\t1\nqueue\t1+ 1- 3+ 3-\t0\t0\nbackoff\ttrue\n"
    );
}

// ---- calls and topics: a view played by the test --------------------------------------------------

mod net;
mod worker;
mod ws;

mod talk {
    use std::os::unix::process::ExitStatusExt as _;
    use std::time::Duration;

    use pencere::{Conversation, Said};
    use serde_json::{Value, json};

    use super::{Exit, run_with};
    use crate::runtime::Serve;

    /// An app that serves a view the test plays: what the view says is `say`, what the app says back is
    /// read with `response`, `next` and `said`.
    pub struct Talk {
        pub conversation: Conversation,
        app: Option<std::thread::JoinHandle<(Exit, String)>>,
        served: Option<crate::runtime::Served>,
    }

    /// The page the apps of these tests name; it is never drawn.
    const PAGE: &str = "return { render = function() return pencere.div() end }";

    impl Talk {
        /// Starts the app whose script is `source`, with a view up.
        pub fn start(source: &str) -> Self {
            let (sender, handed) = std::sync::mpsc::channel();
            let source = source.to_owned();
            let app = std::thread::spawn(move || {
                run_with(&[("app.lua", &source), ("page.lua", PAGE)], |mut config| {
                    config.serve = Serve::Hand(sender);
                    config
                })
            });
            let handed = handed
                .recv_timeout(Duration::from_secs(10))
                .expect("the app serves");
            let mut conversation = Conversation::new(handed.options);
            conversation.welcome(None);
            Self {
                conversation,
                app: Some(app),
                served: Some(handed.served),
            }
        }

        /// The view says `message`.
        pub fn say(&mut self, message: &Value) {
            assert!(self.conversation.send(&message.to_string()), "{message}");
        }

        /// The next thing the app says, a few seconds at most.
        pub fn said(&mut self) -> Option<Said> {
            self.conversation.receive(Duration::from_secs(5))
        }

        /// The next message the app says, if it says one before it is quiet for `within`.
        pub fn next_within(&mut self, within: Duration) -> Option<Value> {
            match self.conversation.receive(within)? {
                Said::Message(text) => serde_json::from_str(&text).ok(),
                _ => None,
            }
        }

        /// The response to the request `id`, with the messages before it left aside.
        pub fn response(&mut self, id: u64) -> Value {
            loop {
                let said = self.said();
                let Some(Said::Message(text)) = said else {
                    let (_, printed) = self.end();
                    panic!("no response to {id}: {said:?}\n{printed}");
                };
                let message: Value = serde_json::from_str(&text).expect("JSON");
                if message["response"]["id"] == json!(id) {
                    return message["response"].clone();
                }
            }
        }

        /// The responses to `count` requests, in the order the app answered them.
        pub fn responses(&mut self, count: usize) -> Vec<Value> {
            let mut got = Vec::new();
            while got.len() < count {
                let said = self.said();
                let Some(Said::Message(text)) = said else {
                    let (_, printed) = self.end();
                    panic!("{} of {count} responses: {said:?}\n{printed}", got.len());
                };
                let message: Value = serde_json::from_str(&text).expect("JSON");
                if message.get("response").is_some() {
                    got.push(message["response"].clone());
                }
            }
            got
        }

        /// The view is over and so is the app: what it printed.
        pub fn finish(mut self) -> (Exit, String) {
            self.end()
        }

        fn end(&mut self) -> (Exit, String) {
            self.conversation = Conversation::new(pencere::Options::default());
            drop(self.served.take());
            self.app
                .take()
                .expect("the app")
                .join()
                .expect("the app ended")
        }
    }

    pub fn exit_status(code: i32) -> std::process::ExitStatus {
        std::process::ExitStatus::from_raw(code << 8)
    }
}

use talk::Talk;

#[test]
fn what_the_app_says_of_itself_is_held_for_the_view_and_a_mistake_is_the_apps() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.title("job")
        pencere.status { state = "working", percent = 41.6, text = "Copying" }
        for _, wrong in ipairs {
            { state = "busy" },
            { state = "working", percent = "4" },
            { state = "working", text = 1 },
            { state = "working", note = "x" },
        } do
            print((pcall(pencere.status, wrong)))
        end
        print((pcall(pencere.title, 1)))
        pencere.serve {
            page = "page.lua",
            program = "app",
            calls = {
                done = function()
                    pencere.status { state = "done", id = "copy" }
                    pencere.title(nil)
                    return {}
                end,
            },
        }
        "#,
    );
    assert_eq!(app.conversation.title().as_deref(), Some("app · job"));
    let status = app.conversation.status("").expect("what the app said");
    assert_eq!(status.percent, Some(42));
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "done" } }));
    app.response(1);
    assert_eq!(app.conversation.title().as_deref(), Some("app"));
    assert!(app.conversation.status("copy").is_some());
    let (_, printed) = app.finish();
    assert_eq!(printed.matches("false").count(), 5, "{printed}");
}

#[test]
fn a_call_the_view_gives_up_runs_to_its_end_unless_it_is_cancel_and_then_stops_at_its_next_wait() {
    // Nothing here is timed against the machine: each handler waits for what the test is about. One
    // call answers when both handlers have begun (a call given up before the loop took it is not run
    // at all), and another when both have seen the view give them up.
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        local time = pencere.time
        local began = 0
        local kept, stopped, heard = false, false, false
        pencere.serve {
            page = "page.lua",
            calls = {
                keeps = function(params, call)
                    began += 1
                    -- Told that the view gave it up, and not stopped: it goes on to its end.
                    while not call.cancelled do
                        time.sleep(0.01)
                    end
                    time.sleep(0.01)
                    print("keeps finished", call.cancelled)
                    kept = true
                    return {}
                end,
                stops = { cancel = true, run = function(params, call)
                    call:on_cancel(function()
                        heard = true
                        print("stops heard")
                    end)
                    began += 1
                    local ok, why = pcall(time.sleep, 30)
                    print("stops", ok, type(why) == "table" and why.code)
                    stopped = true
                    error(why, 0)
                end },
                begun = function()
                    while began < 2 do
                        time.sleep(0.01)
                    end
                    return {}
                end,
                both = function()
                    while not (kept and stopped and heard) do
                        time.sleep(0.01)
                    end
                    return {}
                end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "keeps" } }));
    app.say(&serde_json::json!({ "call": { "id": 2, "method": "stops" } }));
    app.say(&serde_json::json!({ "call": { "id": 3, "method": "begun" } }));
    let begun = app.response(3);
    assert!(begun.get("error").is_none(), "{begun}");
    app.say(&serde_json::json!({ "cancel": { "id": 1 } }));
    app.say(&serde_json::json!({ "cancel": { "id": 2 } }));
    app.say(&serde_json::json!({ "call": { "id": 4, "method": "both" } }));
    let both = app.response(4);
    assert!(both.get("error").is_none(), "{both}");
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.contains("keeps finished\ttrue"), "{printed}");
    assert!(printed.contains("stops heard"), "{printed}");
    assert!(printed.contains("stops\tfalse\tcancelled"), "{printed}");
    // The hook the handler left runs after the one that stops it, which ends the handler first.
    assert!(
        printed.find("stops\tfalse").expect("stopped")
            < printed.find("stops heard").expect("heard"),
        "{printed}"
    );
}

#[test]
fn the_calls_of_one_lane_end_in_the_order_the_view_made_them_and_the_others_do_not_wait_for_them() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        local time = pencere.time
        pencere.serve {
            page = "page.lua",
            calls = {
                first = { lane = "disk", run = function()
                    print("first start")
                    time.sleep(0.15)
                    print("first end")
                    return {}
                end },
                second = { lane = "disk", run = function()
                    print("second start")
                    return {}
                end },
                free = function()
                    print("free")
                    return {}
                end,
            },
        }
        "#,
    );
    for (id, method) in [(1, "first"), (2, "second"), (3, "free")] {
        app.say(&serde_json::json!({ "call": { "id": id, "method": method } }));
    }
    // A call that waits in a lane is answered as the one before it ends, and may be told first.
    assert_eq!(app.responses(3).len(), 3);
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let at = |what: &str| printed.find(what).expect(what);
    assert!(at("free") < at("first end"), "{printed}");
    assert!(at("first end") < at("second start"), "{printed}");
}

#[test]
fn a_call_whose_params_are_not_what_the_schema_says_is_answered_bad_params_with_where_and_never_what_was_there()
 {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        local schema = pencere.schema
        pencere.serve {
            page = "page.lua",
            calls = {
                find = {
                    params = schema.object({
                        ids = schema.array(schema.integer { min = 0 }),
                        pin = schema.nullable(schema.string),
                        note = schema.optional(schema.string { max = 10 }),
                    }),
                    run = function(params)
                        return { n = #params.ids, pinned = params.pin ~= pencere.json.null }
                    end,
                },
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "find",
        "params": { "ids": [1, 2], "pin": null } } }));
    assert_eq!(
        app.response(1),
        serde_json::json!({ "id": 1, "result": { "n": 2, "pinned": false } })
    );
    app.say(&serde_json::json!({ "call": { "id": 2, "method": "find",
        "params": { "ids": [1, "secret-word"], "pin": null } } }));
    let wrong = app.response(2);
    assert_eq!(wrong["error"]["code"], "bad-params");
    let message = wrong["error"]["message"].as_str().expect("words");
    assert!(message.contains("ids.1"), "{message}");
    assert!(!message.contains("secret-word"), "{message}");
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_schema_gives_what_fits_and_raises_bad_params_for_what_does_not() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local schema = pencere.schema
        local shape = schema.object({
            name = schema.string { min = 1, pattern = "^[a-z]+$" },
            kind = schema.enum { "a", "b" },
            tags = schema.map(schema.boolean, { max = 2 }),
            size = schema.one_of { schema.integer, schema.enum { "big" } },
            odd = schema.where(schema.integer, function(n) return n % 2 == 1, "must be odd" end),
            any = schema.optional(schema.any),
            n = schema.number { max = 2.5 },
        })
        local good = { name = "abc", kind = "a", tags = { x = true }, size = "big", odd = 3, n = 1.5 }
        print(schema.check(shape, good).name)
        for _, change in ipairs({
            { name = "ABC" }, { kind = "c" }, { tags = { a = true, b = true, c = true } },
            { size = 1.5 }, { odd = 2 }, { n = 3 }, { extra = 1 },
        }) do
            local value = {}
            for k, v in pairs(good) do value[k] = v end
            for k, v in pairs(change) do value[k] = v end
            local ok, err = pcall(schema.check, shape, value)
            print(ok, err.code, err.where)
        end
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.first(), Some(&"abc"), "{printed}");
    assert_eq!(lines.len(), 8, "{printed}");
    assert!(
        lines
            .iter()
            .skip(1)
            .all(|line| line.starts_with("false\tbad-params\t")),
        "{printed}"
    );
    assert!(lines.contains(&"false\tbad-params\todd"), "{printed}");
}

#[test]
fn a_push_to_a_terminal_that_is_behind_waits_and_the_app_goes_on_meanwhile() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        local time = pencere.time
        time.every(0.02, function() print("tick") end)
        pencere.serve {
            page = "page.lua",
            topics = {
                flood = function(params, sub)
                    for n = 1, 400 do sub:push({ n = n }) end
                    print("pushed all")
                    sub:push({ n = 401 })
                end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "subscribe": { "id": 1, "topic": "flood" } }));
    // The terminal reads nothing for a while: the room of the pushes fills and they wait.
    std::thread::sleep(Duration::from_millis(400));
    // It then reads until the last push has come, however long that takes the app on a busy machine.
    // The app says "pushed all" before that one: what it does after a push that has come is a race
    // with the end of the conversation.
    let mut last = 0;
    let until = Instant::now() + Duration::from_secs(30);
    while last < 401 && Instant::now() < until {
        match app.conversation.receive(Duration::from_secs(5)) {
            Some(pencere::Said::Message(text)) => {
                let message: serde_json::Value = serde_json::from_str(&text).expect("JSON");
                if let Some(n) = message["push"]["value"]["n"].as_u64() {
                    assert_eq!(n, last + 1, "in order");
                    last = n;
                }
            }
            Some(other) => panic!("the app said {other:?} before the last push, at {last}"),
            None => {}
        }
    }
    assert_eq!(last, 401);
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let at = |what: &str| printed.find(what).expect(what);
    assert!(at("tick") < at("pushed all"), "{printed}");
}

#[test]
fn a_latest_push_does_not_wait_and_replaces_the_value_that_waits() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            topics = {
                position = function(params, sub)
                    for n = 1, 1000 do sub:push({ n = n }, { latest = true }) end
                end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "subscribe": { "id": 1, "topic": "position" } }));
    // It reads until the last value has come, however long that takes the app on a busy machine.
    let mut seen = Vec::new();
    let until = Instant::now() + Duration::from_secs(30);
    while seen.last() != Some(&1000) && Instant::now() < until {
        match app.conversation.receive(Duration::from_secs(5)) {
            Some(pencere::Said::Message(text)) => {
                let message: serde_json::Value = serde_json::from_str(&text).expect("JSON");
                if let Some(n) = message["push"]["value"]["n"].as_u64() {
                    seen.push(n);
                }
            }
            Some(other) => panic!("the app said {other:?} before the last value, at {seen:?}"),
            None => {}
        }
    }
    // Nothing after the last one: a slow app that has not said it yet is not looked for for long.
    while let Some(message) = app.next_within(Duration::from_millis(300)) {
        if let Some(n) = message["push"]["value"]["n"].as_u64() {
            seen.push(n);
        }
    }
    assert_eq!(seen.last(), Some(&1000), "{seen:?}");
    assert!(seen.len() < 10, "{seen:?}");
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_latest_push_that_fails_when_its_turn_comes_does_not_stop_the_pushes_after_it() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            topics = {
                position = function(params, sub)
                    sub:push({ n = 1 }, { latest = true })
                    -- What waits behind the first is too large for a message: it fails where its turn comes,
                    -- when the first has gone (the ordinary push after them answers when both have).
                    sub:push(string.rep("x", 2 * 1024 * 1024), { latest = true })
                    sub:push({ n = 2 })
                    sub:push({ n = 3 }, { latest = true })
                end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "subscribe": { "id": 1, "topic": "position" } }));
    // It reads until the last value has come (or nothing comes for a few seconds, which is the failure).
    let mut seen = Vec::new();
    while seen.last() != Some(&3) {
        match app.conversation.receive(Duration::from_secs(5)) {
            Some(pencere::Said::Message(text)) => {
                let message: serde_json::Value = serde_json::from_str(&text).expect("JSON");
                if let Some(n) = message["push"]["value"]["n"].as_u64() {
                    seen.push(n);
                }
            }
            Some(other) => panic!("the app said {other:?} before the last value, at {seen:?}"),
            None => break,
        }
    }
    assert_eq!(seen, [1, 2, 3]);
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_topic_ends_its_subscription_and_a_value_too_large_for_a_message_is_refused() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            topics = {
                big = function(params, sub)
                    local ok, err = pcall(sub.push, sub, string.rep("x", 2 * 1024 * 1024))
                    print("big", ok, err.code)
                    sub:close({ code = "gone", message = "that is all" })
                end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "subscribe": { "id": 1, "topic": "big" } }));
    let ended = app.response(1);
    assert_eq!(
        ended["error"],
        serde_json::json!({ "code": "gone", "message": "that is all" })
    );
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.contains("big\tfalse\ttoo-large"), "{printed}");
}

#[test]
fn the_view_is_closed_after_the_answer_of_the_call_that_closes_it_has_gone() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            calls = { bye = function() print("closing", pencere.close_view()) return { ok = true } end },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "bye" } }));
    assert_eq!(
        app.response(1),
        serde_json::json!({ "id": 1, "result": { "ok": true } })
    );
    assert!(matches!(app.said(), Some(pencere::Said::Closed)));
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.contains("closing\ttrue"), "{printed}");
}

#[test]
fn a_handoff_waits_without_holding_the_loop_and_says_how_the_program_ended() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.time.every(0.02, function() print("tick") end)
        pencere.serve {
            page = "page.lua",
            calls = { edit = function()
                local result = pencere.handoff({ "true" })
                print("edited", result.code, result.view)
                return {}
            end },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "edit" } }));
    let Some(pencere::Said::HandedOff(lent)) = app.said() else {
        panic!("the terminal was lent");
    };
    std::thread::sleep(Duration::from_millis(200));
    // The view the call was made on is closed for the program: its answer goes with it.
    lent.returned(talk::exit_status(0));
    // The conversation settles the hand-off when it is next looked at.
    assert!(app.next_within(Duration::from_millis(300)).is_none());
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.contains("edited\t0\ttrue"), "{printed}");
    assert!(
        printed.find("tick").expect("a tick") < printed.find("edited").expect("edited"),
        "{printed}"
    );
}

#[test]
fn a_folder_is_sent_entry_by_entry_to_the_place_of_a_folder_and_what_is_left_out_is_told() {
    let from = directory("send-folder");
    std::fs::write(from.join("a.txt"), "hi").expect("a file");
    std::fs::create_dir(from.join("empty")).expect("a folder");
    std::os::unix::fs::symlink("a.txt", from.join("link")).expect("a link");
    // A name the terminal does not take (a backslash is no part of a path), left out whoever runs this.
    std::fs::write(from.join("bad\\name"), "no").expect("a file");
    let mut app = Talk::start(&format!(
        r#"
        local pencere = require("pencere")
        pencere.serve {{
            page = "page.lua",
            calls = {{ send = function()
                return pencere.files.send_folder("f1", {path:?})
            end }},
        }}
        "#,
        path = from.to_str().expect("text")
    ));
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "send" } }));
    let mut said = Vec::new();
    loop {
        match app.said() {
            Some(pencere::Said::Make(making)) => {
                said.push(format!("make {:?} {}", making.kind(), making.path()));
                if making.kind() == pencere::EntryKind::File {
                    making.made_file("f2");
                } else {
                    making.made();
                }
            }
            Some(pencere::Said::Write(piece)) => {
                said.push(format!(
                    "write {} {:?} {}",
                    piece.handle(),
                    String::from_utf8_lossy(piece.bytes()),
                    piece.end()
                ));
                piece.written();
            }
            Some(pencere::Said::Finish(finishing)) => {
                said.push(format!(
                    "finish {} {}",
                    finishing.handle(),
                    finishing.cancel()
                ));
                finishing.done();
                break;
            }
            other => panic!("something else: {other:?}"),
        }
    }
    assert_eq!(
        said,
        [
            "make File a.txt",
            "write f2 \"hi\" true",
            "make Folder empty",
            "make Link link",
            "finish f1 false",
        ]
    );
    assert_eq!(
        app.response(1),
        serde_json::json!({ "id": 1, "result": {
            "bytes": 2, "files": 1, "folders": 1, "links": 1,
            "left_out": [{ "path": "bad\\name", "reason": "name" }],
        } })
    );
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    // What is not a folder is no folder to send, and a place that cannot be asked for fails at once.
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ok, err = pcall(pencere.files.send_folder, "f1", {file:?})
        print(ok, err.code)
        local fine, why = pcall(pencere.files.send_folder, "f1", {file:?}, {{ nothing = 1 }})
        print(fine, why.code ~= nil)
        "#,
        file = from.join("a.txt").to_str().expect("text")
    ));
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.starts_with("false\t"), "{printed}");
}

#[test]
fn a_folder_the_person_gave_is_received_by_listing_it_and_is_named_when_it_is_whole() {
    let to_dir = directory("receive-folder");
    let to = to_dir.join("project");
    let mut app = Talk::start(&format!(
        r#"
        local pencere = require("pencere")
        pencere.serve {{
            page = "page.lua",
            calls = {{ receive = function()
                local told = nil
                local got = pencere.files.receive_folder("d1", {to:?}, {{
                    progress = function(far) told = far end,
                }})
                got.last = told
                pencere.files.forget("d1")
                return got
            end }},
        }}
        "#,
        to = to.to_str().expect("text")
    ));
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "receive" } }));
    let mut said = Vec::new();
    loop {
        match app.said() {
            Some(pencere::Said::List(listing)) => {
                said.push("list".to_owned());
                listing.page(
                    &[
                        ("src", pencere::EntryKind::Folder, None, None),
                        ("src/a.txt", pencere::EntryKind::File, Some(2), None),
                        ("link", pencere::EntryKind::Link, None, Some("src/a.txt")),
                    ],
                    true,
                    &[("secret", "unreadable")],
                );
            }
            Some(pencere::Said::OpenFile(opening)) => {
                said.push(format!("open {}", opening.path()));
                opening.opened("f2", Some(2));
            }
            Some(pencere::Said::Read(reading)) => {
                let wanted = usize::try_from(reading.length()).expect("a length");
                let mut bytes = b"hi".to_vec();
                bytes.truncate(wanted);
                reading.bytes(bytes);
            }
            Some(pencere::Said::Forgot(handle)) => {
                said.push(format!("forget {handle}"));
                if handle == "d1" {
                    break;
                }
            }
            other => panic!("something else: {other:?}"),
        }
    }
    assert_eq!(said, ["list", "open src/a.txt", "forget f2", "forget d1"]);
    assert_eq!(
        std::fs::read_to_string(to.join("src/a.txt")).expect("a file"),
        "hi"
    );
    assert_eq!(
        std::fs::read_link(to.join("link")).expect("a link"),
        std::path::Path::new("src/a.txt")
    );
    let answered = app.response(1);
    assert_eq!(answered["result"]["files"], 1, "{answered}");
    assert_eq!(
        answered["result"]["left_out"][0]["path"], "secret",
        "{answered}"
    );
    assert_eq!(answered["result"]["last"]["listed_all"], true, "{answered}");
    // A name that is taken is no place to receive into: `exists`, and nothing is asked of the terminal.
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ok, err = pcall(pencere.files.receive_folder, "d1", {to:?})
        print(ok, err.code)
        "#,
        to = to.to_str().expect("text")
    ));
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(printed.starts_with("false\texists"), "{printed}");
}

#[test]
fn bytes_are_saved_where_the_person_chose_and_a_file_is_not_received_over_one_that_is_there() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            calls = { save = function()
                return { size = pencere.files.send_data("h1", "hello") }
            end },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "save" } }));
    let Some(pencere::Said::Write(piece)) = app.said() else {
        panic!("a piece was written");
    };
    assert_eq!(
        (piece.handle(), piece.bytes(), piece.end()),
        ("h1", &b"hello"[..], true)
    );
    piece.written();
    assert_eq!(
        app.response(1),
        serde_json::json!({ "id": 1, "result": { "size": 5 } })
    );
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");

    let dir = directory("receive-exists");
    let target = dir.join("there.txt");
    std::fs::write(&target, "mine").expect("a file");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local files = pencere.files
        local ok, err = pcall(files.receive, "h", {path:?})
        print(ok, err.code)
        local replaced, why = pcall(files.receive, "h", {path:?}, {{ replace = true }})
        print(replaced, why.code ~= "exists")
        "#,
        path = target.to_str().expect("text")
    ));
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\texists\nfalse\ttrue\n");
    assert_eq!(std::fs::read_to_string(&target).expect("kept"), "mine");
}

#[test]
fn a_path_is_lent_only_by_a_program_whose_pipe_this_one_reads_and_the_words_are_checked() {
    let dir = directory("lent");
    let file = dir.join("lent.txt");
    std::fs::write(&file, "x").expect("a file");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local files = pencere.files
        -- No program of this machine reads a pipe of this token: not lent, whatever the mark.
        print(files.is_lent({path:?}, "1:2:f", string.rep("0", 32)))
        print(files.is_lent("/nowhere/at/all", "1:2:f", string.rep("1", 32)))
        print(files.is_lent({path:?}, "1:2:f", "not-a-token"))
        local ok, err = pcall(files.is_lent, {path:?}, "m")
        print(ok)
        -- Nothing is at the path: the words are read before anything is sent.
        local lent, why = pcall(files.lend, "h", "relative/path")
        print(lent, why.code)
        "#,
        path = file.to_str().expect("text")
    ));
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed, "false\nfalse\nfalse\nfalse\nfalse\tio\n",
        "{printed}"
    );
}

#[test]
fn what_a_program_says_is_given_to_its_handler_one_line_at_a_time_and_is_not_read_ahead() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local time = pencere.time
        local count = 0
        local over = pencere.task.event()
        local child = pencere.process.spawn {
            argv = { "sh", "-c", "i=0; while [ $i -lt 20000 ]; do echo line $i; i=$((i+1)); done" },
            on_stdout = function(line)
                count = count + 1
                if line ~= "line " .. (count - 1) then print("out of order", line, count) end
                if count == 1 then time.sleep(0.4) end
            end,
            on_exit = function(code)
                print("exit", code, count)
                over:fire()
            end,
        }
        -- While the first line is being handled the program has said more than a pipe holds, and
        -- the rest waits in it.
        time.after(0.2, function() print("mid", count, child:alive()) end)
        over:wait()
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "mid\t1\ttrue\nexit\t0\t20000\n");
}

#[test]
fn a_failure_the_library_raises_in_a_handler_is_the_answer_the_view_gets_with_its_code() {
    let mut app = Talk::start(
        r#"
        local pencere = require("pencere")
        pencere.serve {
            page = "page.lua",
            calls = {
                read = function() return pencere.fs.read("/yok/yok") end,
                broken = function() local nothing = nil; return nothing.field end,
            },
        }
        "#,
    );
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "read" } }));
    app.say(&serde_json::json!({ "call": { "id": 2, "method": "broken" } }));
    let answers = app.responses(2);
    let code_of = |id: u64| {
        answers
            .iter()
            .find(|answer| answer["id"] == serde_json::json!(id))
            .map(|answer| answer["error"]["code"].clone())
    };
    assert_eq!(code_of(1), Some(serde_json::json!("not-found")));
    assert_eq!(code_of(2), Some(serde_json::json!("internal")));
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_file_the_view_gives_up_receiving_leaves_no_part_behind() {
    let dir = directory("receive-given-up");
    let target = dir.join("kept.bin");
    let mut app = Talk::start(&format!(
        r#"
        local pencere = require("pencere")
        pencere.serve {{
            page = "page.lua",
            calls = {{ take = {{ cancel = true, run = function()
                return {{ size = pencere.files.receive("h1", {target:?}) }}
            end }} }},
        }}
        "#,
        target = target.to_str().expect("text")
    ));
    app.say(&serde_json::json!({ "call": { "id": 1, "method": "take" } }));
    let mut reads = Vec::new();
    while reads.len() < 2 {
        let Some(pencere::Said::Read(reading)) = app.said() else {
            panic!("a read was asked");
        };
        reads.push(reading);
    }
    // The page gives the call up while two pieces are on their way.
    app.say(&serde_json::json!({ "cancel": { "id": 1 } }));
    std::thread::sleep(Duration::from_millis(200));
    for reading in reads {
        reading.bytes(vec![0; pencere::MAX_PIECE]);
    }
    std::thread::sleep(Duration::from_millis(300));
    let (exit, printed) = app.finish();
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let left: Vec<_> = std::fs::read_dir(&dir)
        .expect("the directory")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

// ---- fs: it waits, it keeps what it must, and it says what a file is ------------------------------------

/// Runs `source` with `@DIR@` the path of a directory of its own, which is emptied before and removed after.
fn run_in(name: &str, source: &str) -> (Exit, String) {
    let dir = directory(name);
    let (exit, printed) = run(&source.replace("@DIR@", dir.to_str().expect("text")));
    let _ = std::fs::remove_dir_all(&dir);
    (exit, printed)
}

#[test]
fn a_path_that_does_not_answer_holds_the_task_that_asked_and_is_left_when_the_wait_times_out() {
    let dir = directory("fs-fifo");
    let fifo = dir.join("pipe");
    let c_path = std::ffi::CString::new(fifo.to_str().expect("text")).expect("a path");
    // SAFETY: a path of ours; the call makes a named pipe there.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        local ticks = 0
        local timer = time.every(0.02, function() ticks = ticks + 1 end)
        -- Opening a pipe nobody writes to waits: it holds this task and not the others.
        local ok, err = pcall(task.timeout, 0.3, fs.read, {fifo:?})
        print(ok, err.code, ticks > 5)
        timer:stop()
    "#,
        fifo = fifo.to_str().expect("text")
    ));
    // The thread that was left is let go: a writer opens the other end.
    use std::os::unix::fs::OpenOptionsExt as _;
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&fifo);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\ttimeout\ttrue\n");
}

#[test]
fn a_rename_onto_a_name_that_is_taken_is_exists_and_leaves_both_files_where_they_were() {
    let (exit, printed) = run_in(
        "fs-rename",
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local a, b = "@DIR@/a", "@DIR@/b"
        fs.mkdir("@DIR@")
        fs.write(a, "A")
        fs.write(b, "B")
        local ok, err = pcall(fs.rename, a, b)
        print(ok, err.code, err.path, fs.read(a), fs.read(b))
        fs.rename(a, b, { replace = true })
        print(fs.exists(a), fs.read(b))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let mut lines = printed.lines();
    let first = lines.next().expect("a line");
    assert!(first.starts_with("false\texists\t"), "{printed}");
    assert!(first.ends_with("/b\tA\tB"), "{printed}");
    assert_eq!(lines.next(), Some("false\tA"));
}

#[test]
fn a_write_that_is_cancelled_before_it_is_whole_leaves_the_old_file_and_no_part() {
    let (exit, printed) = run_in(
        "fs-cancelled-write",
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        fs.mkdir("@DIR@")
        fs.write("@DIR@/target", "old")
        local big = string.rep("x", 128 * 1024 * 1024)
        local ok, err = pcall(task.timeout, 0.005, fs.write, "@DIR@/target", big, { sync = true })
        print(ok, err.code, fs.read("@DIR@/target"))
        -- The thread that was left sees that it is not wanted and removes its part.
        time.sleep(1)
        local names = {}
        for _, entry in ipairs(fs.list("@DIR@")) do
            names[#names + 1] = entry.name .. (fs.is_part(entry.name) and "!" or "")
        end
        print(table.concat(names, " "))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\ttimeout\told\ntarget\n");
}

#[test]
fn a_write_in_place_keeps_the_inode_and_one_that_is_not_follows_or_replaces_a_link() {
    let (exit, printed) = run_in(
        "fs-write",
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        fs.mkdir("@DIR@")
        local f, l = "@DIR@/f", "@DIR@/l"
        fs.write(f, "one", { mode = tonumber("640", 8) })
        local inode = fs.stat(f).inode
        fs.write(f, "two", { atomic = false })
        print(fs.stat(f).inode == inode, fs.read(f))
        fs.write(f, "three")
        print(fs.stat(f).inode == inode, fs.read(f), fs.stat(f).mode == tonumber("640", 8))
        fs.symlink(f, l)
        fs.write(l, "through")
        print(fs.lstat(l).kind, fs.read(f))
        fs.write(l, "replaced", { follow = false })
        print(fs.lstat(l).kind, fs.read(l), fs.read(f))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "true\ttwo\nfalse\tthree\ttrue\nlink\tthrough\nfile\treplaced\tthrough\n"
    );
}

#[test]
fn a_listing_gives_the_times_the_mode_and_the_owner_of_each_name_and_a_short_one_does_not() {
    let (exit, printed) = run_in(
        "fs-list",
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        fs.mkdir("@DIR@")
        fs.write("@DIR@/file", "abc", { mode = tonumber("640", 8) })
        fs.write("@DIR@/.dot", "")
        fs.symlink("file", "@DIR@/link")
        local seen = {}
        for _, entry in ipairs(fs.list("@DIR@")) do seen[entry.name] = entry end
        local e = seen.file
        print(e.kind, e.size, e.mode == tonumber("640", 8), type(e.modified), type(e.accessed), e.links, e.owner == pencere.os.username())
        print(seen.link.kind, seen.link.target, seen.link.kind_at)
        local plain = fs.list("@DIR@", { stat = false })[1]
        print(plain.name, plain.kind, plain.size, plain.mode)
        local followed = {}
        for _, entry in ipairs(fs.list("@DIR@", { follow = true, hidden = false })) do
            followed[#followed + 1] = entry.name .. ":" .. entry.kind
        end
        print(table.concat(followed, " "))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "file\t3\ttrue\tnumber\tnumber\t1\ttrue\nlink\tfile\tfile\n.dot\tfile\tnil\tnil\nfile:file link:file\n"
    );
}

#[test]
fn a_remove_takes_a_link_and_not_what_it_points_at_and_one_that_is_told_to_stop_stops() {
    let dir = directory("fs-remove");
    let tree = dir.join("tree");
    for branch in 0..30 {
        let branch = tree.join(format!("branch-{branch}"));
        std::fs::create_dir_all(&branch).expect("a directory");
        for leaf in 0..100 {
            std::fs::write(branch.join(format!("leaf-{leaf}")), "").expect("a file");
        }
    }
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local tree, link = {tree:?}, {link:?}
        fs.symlink(tree, link)
        local ok, err = pcall(fs.remove, tree)
        print(ok, err.code)
        fs.remove(link)
        print(fs.exists(link), fs.exists(tree))
        local told = 0
        local ok, err = pcall(fs.remove, tree, {{ recursive = true, progress = function(p)
            told = told + 1
            return false
        end }})
        print(ok, err.code, told >= 1, fs.exists(tree))
        fs.remove(tree, {{ recursive = true }})
        print(fs.exists(tree))
    "#,
        tree = tree.to_str().expect("text"),
        link = dir.join("link").to_str().expect("text"),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "false\tnot-empty\nfalse\ttrue\nfalse\tstopped\ttrue\ttrue\nfalse\n"
    );
}

#[test]
fn the_rest_of_fs_makes_reads_and_changes_what_it_says() {
    let (exit, printed) = run_in(
        "fs-rest",
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local dir = "@DIR@"
        fs.mkdir(dir .. "/a/b", { mode = tonumber("700", 8) })
        local ok, err = pcall(fs.mkdir, dir .. "/a/b", { exclusive = true })
        print(ok, err.code, fs.stat(dir .. "/a/b").mode == tonumber("700", 8))
        fs.write(dir .. "/f", "0123456789")
        print(fs.read(dir .. "/f", { offset = 3, length = 4 }))
        fs.append(dir .. "/f", "!")
        fs.create(dir .. "/c", { mode = tonumber("600", 8) })
        print(fs.stat(dir .. "/c").mode == tonumber("600", 8), fs.read(dir .. "/f", { offset = 8 }))
        fs.symlink("f", dir .. "/l")
        print(fs.readlink(dir .. "/l"), fs.realpath(dir .. "/l") == fs.realpath(dir .. "/f"), fs.same(dir .. "/l", dir .. "/f"))
        fs.link(dir .. "/f", dir .. "/h")
        print(fs.stat(dir .. "/f").links, fs.same(dir .. "/h", dir .. "/c"))
        fs.chmod(dir .. "/f", tonumber("600", 8))
        print(fs.stat(dir .. "/f").mode == tonumber("600", 8), fs.access(dir .. "/f", "rw"), fs.access(dir .. "/f", "x"), fs.access(dir .. "/none"))
        fs.touch(dir .. "/t", { modified = 1000, accessed = 2000 })
        local t = fs.stat(dir .. "/t")
        print(t.modified, t.accessed, fs.touch ~= nil)
        local temp = fs.temp_dir("probe-")
        local file = fs.temp_file()
        print(fs.stat(temp).kind, fs.stat(file).kind, fs.stat(file).mode == tonumber("600", 8), string.find(temp, "probe-", 1, true) ~= nil)
        fs.remove(temp)
        fs.remove(file)
        local room = fs.space(dir)
        print(room.total >= room.free, room.free >= room.available, fs.is_part(".x.pencere-part"), fs.is_part("x"))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "false\texists\ttrue\n3456\ntrue\t89!\n\
         f\ttrue\ttrue\n2\tfalse\ntrue\ttrue\tfalse\tfalse\n1000\t2000\ttrue\n\
         dir\tfile\ttrue\ttrue\ntrue\ttrue\ttrue\tfalse\n"
    );
}

// ---- fs: trees, open files, locks, the trash ----------------------------------------------------

/// A second file system for a test, or why there is none: the test says SKIPPED and ends.
struct Volume {
    dir: std::path::PathBuf,
    #[cfg(target_os = "macos")]
    image: std::path::PathBuf,
    #[cfg(target_os = "macos")]
    mount: std::path::PathBuf,
}

impl Volume {
    #[cfg(target_os = "linux")]
    fn new(name: &str) -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt as _;
        let root = std::path::Path::new("/dev/shm");
        let here = std::fs::metadata(std::env::temp_dir()).map_err(|why| why.to_string())?;
        let there = std::fs::metadata(root).map_err(|why| format!("no /dev/shm: {why}"))?;
        if here.dev() == there.dev() {
            return Err("/dev/shm is on the file system of the temporary directory".into());
        }
        let dir = root.join(format!("pencere-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|why| why.to_string())?;
        Ok(Self { dir })
    }

    #[cfg(target_os = "macos")]
    fn new(name: &str) -> Result<Self, String> {
        use std::os::unix::fs::MetadataExt as _;
        use std::process::Command;
        let base =
            std::env::temp_dir().join(format!("pencere-volume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).map_err(|why| why.to_string())?;
        let image = base.join("disk.dmg");
        let mount = base.join("mount");
        std::fs::create_dir_all(&mount).map_err(|why| why.to_string())?;
        let made = Command::new("hdiutil")
            .args([
                "create",
                "-size",
                "64m",
                "-fs",
                "HFS+",
                "-volname",
                "pencere-test",
                "-ov",
            ])
            .arg(&image)
            .output()
            .map_err(|why| format!("hdiutil: {why}"))?;
        if !made.status.success() {
            let _ = std::fs::remove_dir_all(&base);
            return Err(format!(
                "hdiutil create: {}",
                String::from_utf8_lossy(&made.stderr)
            ));
        }
        let image = base.join("disk.dmg");
        let attached = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-mountpoint"])
            .arg(&mount)
            .arg(&image)
            .output()
            .map_err(|why| format!("hdiutil: {why}"))?;
        if !attached.status.success() {
            let _ = std::fs::remove_dir_all(&base);
            return Err(format!(
                "hdiutil attach: {}",
                String::from_utf8_lossy(&attached.stderr)
            ));
        }
        let volume = Self {
            dir: mount.join("work"),
            image,
            mount,
        };
        let here = std::fs::metadata(std::env::temp_dir()).map_err(|why| why.to_string())?;
        let there = std::fs::metadata(&volume.mount).map_err(|why| why.to_string())?;
        if here.dev() == there.dev() {
            return Err("the disk image is on the file system of the temporary directory".into());
        }
        std::fs::create_dir_all(&volume.dir).map_err(|why| why.to_string())?;
        Ok(volume)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn new(_: &str) -> Result<Self, String> {
        Err("no second file system is made on this system".into())
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        let _ = std::fs::remove_dir_all(&self.dir);
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(&self.mount)
                .output();
            if let Some(base) = self.image.parent() {
                let _ = std::fs::remove_dir_all(base);
            }
        }
    }
}

#[test]
fn a_copy_keeps_what_a_file_has_leaves_no_part_when_it_is_cancelled_and_never_goes_into_itself() {
    let (exit, printed) = run_in(
        "fs-copy",
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        local dir = "@DIR@"
        fs.mkdir(dir .. "/src/sub")
        fs.write(dir .. "/src/a.txt", "alpha", { mode = tonumber("640", 8) })
        fs.write(dir .. "/src/sub/b.txt", "beta")
        fs.symlink("a.txt", dir .. "/src/link")
        fs.touch(dir .. "/src/a.txt", { modified = 1000, accessed = 2000 })
        local told, last = 0, nil
        local done = fs.copy(dir .. "/src", dir .. "/dst", { progress = function(p) told = told + 1; last = p end })
        print(done.files, done.bytes, #done.skipped, told >= 1, last.total)
        print(fs.read(dir .. "/dst/sub/b.txt"), fs.readlink(dir .. "/dst/link"), fs.lstat(dir .. "/dst/link").kind)
        local a = fs.stat(dir .. "/dst/a.txt")
        print(a.mode == tonumber("640", 8), a.modified)
        print((select(2, pcall(fs.copy, dir .. "/src", dir .. "/dst"))).code)
        local ok, err = pcall(fs.copy, dir .. "/src", dir .. "/src/sub/inner")
        print(ok, err.code, fs.exists(dir .. "/src/sub/inner"))
        local moved = fs.move(dir .. "/dst", dir .. "/moved")
        print(moved.files, fs.exists(dir .. "/dst"), fs.read(dir .. "/moved/a.txt"))
        local big = dir .. "/big"
        fs.write(big, string.rep("x", 64 * 1024 * 1024))
        -- Given up the moment it has begun, and not after some time: how long a copy takes is the
        -- machine's. One that copied the whole file before it saw so has made the copy, which is no
        -- failure; either way nothing is left that is a part.
        local copying = task.spawn(fs.copy, big, dir .. "/big2")
        copying:cancel()
        local ok2, err2 = pcall(function() return copying:wait() end)
        print(ok2 and "copied" or err2.code)
        -- The thread that was left sees that it is not wanted and removes its part.
        time.sleep(0.5)
        local parts
        for _ = 1, 1000 do
            parts = 0
            for _, entry in ipairs(fs.list(dir, { stat = false })) do
                if fs.is_part(entry.name) then parts += 1 end
            end
            if parts == 0 then break end
            time.sleep(0.01)
        end
        local names = {}
        for _, entry in ipairs(fs.list(dir, { stat = false })) do
            if entry.name ~= "big2" then names[#names + 1] = entry.name end
        end
        print(parts, table.concat(names, " "))
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    // The copy that was made whole before it was given up is the other answer a machine may give.
    let printed = printed.replace("\ncopied\n", "\ncancelled\n");
    assert_eq!(
        printed,
        "3\t9\t0\ttrue\t9\nbeta\ta.txt\tlink\ntrue\t1000\nexists\nfalse\tinside\tfalse\n0\tfalse\talpha\ncancelled\n0\tbig moved src\n"
    );
}

#[test]
fn a_move_between_two_file_systems_that_is_stopped_leaves_the_source_whole_and_nothing_of_the_copy()
{
    let volume = match Volume::new("move") {
        Ok(volume) => volume,
        Err(why) => {
            eprintln!("SKIPPED: a_move_between_two_file_systems: {why}");
            return;
        }
    };
    let source = directory("fs-move-source");
    std::fs::create_dir_all(source.join("tree")).expect("a directory");
    // The big file is first by name: the move is in it when the app says stop.
    std::fs::write(source.join("tree/a-big"), vec![7u8; 16 * 1024 * 1024]).expect("a file");
    for n in 0..5 {
        std::fs::write(source.join(format!("tree/f{n}")), "small").expect("a file");
    }
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local from, to = {from:?}, {to:?}
        local ok, err = pcall(fs.move, from, to, {{ progress = function() return false end }})
        print(ok, err.code, fs.exists(to), fs.stat(from .. "/a-big").size, #fs.list(from))
        local names = {{}}
        for _, entry in ipairs(fs.list({parent:?}, {{ stat = false }})) do names[#names + 1] = entry.name end
        print(table.concat(names, " "))
        local moved = fs.move(from, to)
        print(moved.files, moved.bytes, fs.exists(from), fs.stat(to .. "/a-big").size, #fs.list(to))
    "#,
        from = source.join("tree").to_str().expect("text"),
        to = volume.dir.join("tree").to_str().expect("text"),
        parent = volume.dir.to_str().expect("text"),
    ));
    let _ = std::fs::remove_dir_all(&source);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "false\tstopped\tfalse\t16777216\t6\n\n6\t16777241\tfalse\t16777216\t6\n"
    );
}

#[test]
fn a_walk_goes_on_past_a_folder_it_cannot_read_and_ends_where_the_app_says_so() {
    // SAFETY: asks for the number of the user, nothing else.
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("SKIPPED: a_walk_goes_on_past_a_folder: root can read any folder");
        return;
    }
    use std::os::unix::fs::PermissionsExt as _;
    let dir = directory("fs-walk");
    let tree = dir.join("tree");
    for path in ["sub/deep", "skipme", "locked"] {
        std::fs::create_dir_all(tree.join(path)).expect("a directory");
    }
    std::fs::write(tree.join("a.txt"), "abc").expect("a file");
    std::fs::write(tree.join(".hidden"), "").expect("a file");
    std::fs::write(tree.join("sub/b.txt"), "12").expect("a file");
    std::fs::write(tree.join("sub/deep/c.txt"), "1").expect("a file");
    std::fs::write(tree.join("skipme/y"), "").expect("a file");
    std::fs::write(tree.join("locked/x"), "").expect("a file");
    std::fs::set_permissions(tree.join("locked"), std::fs::Permissions::from_mode(0o000))
        .expect("a mode");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local tree = {tree:?}
        local function relative(list)
            local names = {{}}
            for _, entry in ipairs(list) do names[#names + 1] = entry.path:sub(#tree + 2) end
            return table.concat(names, " ")
        end
        local all = fs.walk(tree)
        print(relative(all.entries))
        print(all.files, all.dirs, all.bytes, #all.skipped, all.skipped[1].code, all.skipped[1].path == tree .. "/locked")
        local shallow = fs.walk(tree, {{ depth = 1, hidden = false, ignore = {{ "skipme", "*.log" }}, stat = false }})
        print(relative(shallow.entries), shallow.entries[1].size, shallow.entries[1].kind)
        local seen = 0
        local ok, err = pcall(fs.walk, tree, {{ on_entries = function(batch) seen = seen + #batch; return false end }})
        print(ok, err.code, seen > 0)
        local count = 0
        local streamed = fs.walk(tree, {{ on_entries = function(batch) count = count + #batch end }})
        print(streamed.entries, count == all.files + all.dirs)
        local missing, why = pcall(fs.walk, tree .. "/a.txt")
        print(missing, why.code)
    "#,
        tree = tree.to_str().expect("text"),
    ));
    let _ = std::fs::set_permissions(tree.join("locked"), std::fs::Permissions::from_mode(0o755));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        ".hidden a.txt locked skipme skipme/y sub sub/b.txt sub/deep sub/deep/c.txt\n\
         5\t4\t6\t1\tdenied\ttrue\n\
         a.txt locked sub\tnil\tfile\n\
         false\tstopped\ttrue\n\
         nil\ttrue\n\
         false\tnot-a-directory\n"
    );
}

#[test]
fn a_file_that_is_trashed_is_where_the_trash_keeps_it_and_untrash_puts_it_back() {
    let dir = directory("fs-trash");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).expect("a directory");
    let source = format!(
        r#"
        local pencere = require("pencere")
        local fs = pencere.fs
        local file = {file:?}
        fs.write(file, "first")
        local one = fs.trash(file)
        print(fs.exists(file), fs.exists(one.path), one.from == file, fs.read(one.path))
        fs.write(file, "second")
        local two = fs.trash(file)
        print(one.path ~= two.path, fs.read(two.path))
        fs.untrash(one)
        print(fs.read(file), fs.exists(one.path))
        local ok, err = pcall(fs.untrash, two)
        print(ok, err.code, fs.exists(two.path))
        print(one.path)
    "#,
        file = dir.join("note.txt").to_str().expect("text"),
    );
    let (exit, printed) = run_with(&[("app.lua", &source)], |mut config| {
        let mut vars = std::collections::BTreeMap::new();
        vars.insert("HOME".to_owned(), home.display().to_string());
        vars.insert("PATH".to_owned(), std::env::var("PATH").unwrap_or_default());
        config.env = Some(super::Env {
            vars,
            cwd: dir.clone(),
            ..super::Env::default()
        });
        config
    });
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..4),
        Some(
            &[
                "false\ttrue\ttrue\tfirst",
                "true\tsecond",
                "first\tfalse",
                "false\texists\ttrue"
            ][..]
        ),
        "{printed}"
    );
    let trashed = lines.get(4).copied().unwrap_or_default();
    assert!(
        trashed.starts_with(&home.display().to_string()),
        "{trashed}"
    );
    // On Linux the trash keeps a note of where each file was; untrash takes it away with the file.
    #[cfg(target_os = "linux")]
    {
        let info = home.join(".local/share/Trash/info");
        let notes: Vec<_> = std::fs::read_dir(&info)
            .expect("the notes")
            .flatten()
            .collect();
        assert_eq!(notes.len(), 1, "one file is still in the trash");
        let text = std::fs::read_to_string(notes[0].path()).expect("a note");
        assert!(
            text.starts_with("[Trash Info]\nPath=") && text.contains("note.txt"),
            "{text}"
        );
    }
    // A file on another volume goes to the trash of that volume, which is where a rename does not leave it.
    match Volume::new("trash") {
        Ok(volume) => {
            let source = format!(
                r#"
                local fs = require("pencere").fs
                local file = {file:?}
                fs.write(file, "elsewhere")
                local entry = fs.trash(file)
                print(entry.path, fs.exists(file), fs.read(entry.path))
                fs.untrash(entry)
                print(fs.read(file))
            "#,
                file = volume.dir.join("away.txt").to_str().expect("text"),
            );
            let (exit, printed) = run_with(&[("app.lua", &source)], |mut config| {
                let mut vars = std::collections::BTreeMap::new();
                vars.insert("HOME".to_owned(), home.display().to_string());
                vars.insert("PATH".to_owned(), std::env::var("PATH").unwrap_or_default());
                config.env = Some(super::Env {
                    vars,
                    cwd: dir.clone(),
                    ..super::Env::default()
                });
                config
            });
            assert_eq!(exit, Exit::Done(0), "{printed}");
            let lines: Vec<&str> = printed.lines().collect();
            let first = lines.first().copied().unwrap_or_default();
            assert!(
                first.contains(".Trashes/") || first.contains(".Trash-"),
                "{printed}"
            );
            assert!(first.ends_with("\tfalse\telsewhere"), "{printed}");
            assert_eq!(lines.get(1), Some(&"elsewhere"), "{printed}");
        }
        Err(why) => eprintln!("SKIPPED: a_file_that_is_trashed (other volume): {why}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_open_file_reads_lines_writes_and_seeks_and_a_lock_is_held_until_it_is_let_go() {
    let (exit, printed) = run_in(
        "fs-open",
        r#"
        local pencere = require("pencere")
        local task, time, fs = pencere.task, pencere.time, pencere.fs
        local dir = "@DIR@"
        local path = dir .. "/f"
        local file = fs.open(path, "w")
        file:write("one\ntwo\r\nthree")
        file:sync()
        print(file:seek(0, "cur"), file:stat().size)
        file:close()
        print((select(2, pcall(file.read, file))).code)
        print((select(2, pcall(fs.open, path, "w", { exclusive = true }))).code)
        local reading = fs.open(path)
        print(reading:read_line(), reading:read_line(), reading:read(2), reading:read(10), reading:read(1))
        print(reading:seek(4), reading:read(3))
        reading:close()
        local both = fs.open(path, "r+")
        both:seek(0, "end")
        both:write("!")
        both:truncate(5)
        both:close()
        print((fs.read(path):gsub("\n", "|")))

        local lock = fs.lock(dir .. "/lockfile")
        local order = {}
        local waiter = task.spawn(function()
            local second = fs.lock(dir .. "/lockfile")
            order[#order + 1] = "second"
            second:release()
        end)
        time.sleep(0.1)
        order[#order + 1] = "first"
        print(lock:release(), lock:release())
        waiter:wait()
        print(table.concat(order, " "))
        local held = fs.lock(dir .. "/lockfile")
        local ok, err = pcall(task.timeout, 0.1, fs.lock, dir .. "/lockfile")
        print(ok, err.code)
        held:release()
    "#,
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "14\t14\ninvalid\nexists\none\ttwo\tth\tree\tnil\n4\ttwo\none|t\ntrue\tfalse\nfirst second\nfalse\ttimeout\n"
    );
}

// ---- process: what it says whole, what it takes, what it is signalled by -----------------------------

#[test]
fn run_gives_what_the_program_said_whole_and_returns_when_the_program_ends_not_what_it_left_running()
 {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, time = pencere.process, pencere.time
        -- One line of 3 MiB, with no line end: it comes whole.
        local big = process.run { "sh", "-c", "head -c 3145728 /dev/zero | tr '\\0' x" }
        print(#big.stdout, big.ok, big.stdout:sub(1, 3))
        -- One final line end is taken off, and only one; what is not text is made text, and `raw` is as written.
        local lines = process.run { "sh", "-c", "printf 'a\\n\\nb\\n\\n'; printf '\\377' 1>&2" }
        print((lines.stdout:gsub("\n", "|")), lines.stderr == "\239\191\189")
        local raw = process.run { "sh", "-c", "printf 'a\\n\\n'", raw = true }
        print((raw.stdout:gsub("\n", "|")))
        -- It does not wait for what the program started and left running.
        local began = time.monotonic()
        local left = process.run { "sh", "-c", "sleep 2 & echo started" }
        print(left.stdout, left.code, time.monotonic() - began < 1.5)
        -- A program that is not there, and a folder that is not there.
        local missing = select(2, pcall(process.run, { "pencere-no-such-program" }))
        print(missing.code)
        local nowhere = select(2, pcall(process.run, { "true", cwd = "/pencere/no/such/folder" }))
        print(nowhere.code, nowhere.message:find("/pencere/no/such/folder", 1, true) ~= nil)
        -- A wrong option is told before anything starts.
        print((select(2, pcall(process.run, { "true", stdout = "everywhere" }))):find("stdout", 1, true) ~= nil)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "3145728\ttrue\txxx\na||b|\ttrue\na||\nstarted\t0\ttrue\nnot-found\nnot-found\ttrue\ntrue\n"
    );
}

#[test]
fn a_program_that_is_fed_by_write_and_read_by_read_and_one_that_says_too_much_that_is_cut() {
    let (exit, printed) = run(&r#"
        local pencere = require("pencere")
        local process = pencere.process
        local child = process.spawn { argv = { "cat" }, stdin = "pipe", stdout = "pipe" }
        child:write("hello\n")
        print((child:read():gsub("\n", "|")))
        child:write("more")
        child:close()
        print(child:read(2), child:read(), child:read())
        local ended = child:wait()
        print(ended.code, ended.signal)
        print((select(2, pcall(child.write, child, "late"))).code)
        -- Both streams to one place, from an environment of its own.
        local merged = process.run { "sh", "-c", "echo out; echo err 1>&2; echo ${KEPT:-none} ${GONE:-none}", stderr = "stdout",
            clear_env = true, env = { KEPT = "yes", GONE = "no", PATH = os_path }, unset = { "GONE" } }
        print((merged.stdout:gsub("\n", "|")))
        -- `cut` leaves the program running and drops what is over; the default ends it.
        local cut = process.run { "sh", "-c", "head -c 100000 /dev/zero | tr '\\0' x; echo after > /dev/null", max_output = 10, overflow = "cut" }
        print(#cut.stdout, cut.overflowed, cut.ok, cut.code, cut.signal)
        local ended_for_it = process.run { "sh", "-c", "head -c 100000 /dev/zero | tr '\\0' x; sleep 5", max_output = 10 }
        print(#ended_for_it.stdout, ended_for_it.overflowed, ended_for_it.signal)
        local late = process.run { "sleep", "5", timeout = 0.1 }
        print(late.timed_out, late.signal)
    "#.replace("os_path", &format!("{:?}", std::env::var("PATH").unwrap_or_default())));
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "hello|\nmo\tre\tnil\n0\tnil\ninvalid\nout|err|yes none\n10\ttrue\tfalse\t0\tnil\n10\ttrue\t9\ntrue\t9\n"
    );
}

// The tests that follow are about when a program that has ended is told of. What decides them is what
// happens (the program ends, its pipe is let go of); the seconds in them are only how long a failure is
// waited for.

#[test]
fn a_program_read_by_read_is_waited_for_without_being_read() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, task = pencere.process, pencere.task
        local ok, said, after = pcall(task.timeout, 30, function()
            local child = process.spawn { argv = { "sh", "-c", "echo said" }, stdout = "pipe" }
            local ended = child:wait()
            -- It has ended and is told of, and what it said is there to be read.
            return ended.code .. " " .. tostring(child:read()):gsub("\n", "|"), child:read()
        end)
        print(ok, said, after)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "true\t0 said|\tnil\n");
}

#[test]
fn a_program_that_is_ended_while_what_it_said_waits_for_read_is_waited_for() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, task = pencere.process, pencere.task
        local ok, ended = pcall(task.timeout, 30, function()
            local child = process.spawn { argv = { "sh", "-c", "while :; do echo said; done" }, stdout = "pipe" }
            -- It is saying: what it says next is waiting for the reader (which is here, and does not read it).
            child:read()
            child:kill("KILL")
            return child:wait()
        end)
        print(ok, ok and ended.code, ok and ended.signal)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "true\tnil\t9\n");
}

#[test]
fn a_program_whose_pipe_is_held_by_what_it_started_and_written_to_does_not_hold_process_run() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, task = pencere.process, pencere.task
        local seen = 0
        local ok, ran = pcall(task.timeout, 30, function()
            -- What it started says a line every few milliseconds, as long as someone reads (or the pipe is let go of).
            return process.run {
                "sh", "-c", "(while :; do echo x; sleep 0.01; done) & echo ok",
                on_stdout = function(line)
                    seen = seen + 1
                end,
            }
        end)
        print(ok, ok and ran.code, ok and ran.stdout:find("ok", 1, true) ~= nil, seen > 0)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "true\t0\ttrue\ttrue\n");
}

#[test]
fn a_task_that_is_asked_to_end_between_making_a_wait_and_waiting_is_ended_there_and_lets_go_of_it()
{
    let file = std::env::temp_dir().join(format!("pencere-asked-to-end-{}", std::process::id()));
    std::fs::write(&file, "data").expect("a file");
    let (exit, printed) = run(&r#"
        local pencere = require("pencere")
        local fs, task = pencere.fs, pencere.task
        local me, go = nil, task.event()
        -- The options are read as the read is started, in what makes the wait: the task is asked to end there,
        -- after the read is made and before the task has waited for it.
        local options = setmetatable({}, {
            __index = function(_, key)
                if key == "offset" then
                    me:cancel()
                end
            end,
        })
        me = task.spawn(function()
            go:wait()
            local ok, result = pcall(fs.read, FILE, options)
            return ok, ok and result or result.code
        end)
        go:fire()
        print(me:wait())
    "#.replace("FILE", &format!("{:?}", file.display().to_string())));
    let _ = std::fs::remove_file(&file);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\tcancelled\n");
}

#[test]
fn a_handler_that_waits_for_the_end_of_its_own_program_is_not_waited_for_by_that_end() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, task = pencere.process, pencere.task
        local ok, said, code = pcall(task.timeout, 30, function()
            local over, child = task.event(), nil
            child = process.spawn {
                argv = { "sh", "-c", "echo said" },
                on_stdout = function(line)
                    -- The program has ended and is told of while this has not: it is not what the end waits for.
                    local ended = child:wait()
                    over:fire(line, ended.code)
                end,
            }
            local _, line, status = over:wait()
            return line, status
        end)
        print(ok, said, code)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "true\tsaid\t0\n");
}

#[test]
fn an_app_is_told_of_the_signal_it_asked_for_and_the_rest_of_process_says_what_it_finds() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local process, time = pencere.process, pencere.time
        local got = {}
        local hook = process.on_signal("hup", function(name) got[#got + 1] = name end)
        print(process.signal(process.pid, "hup"))
        time.sleep(0.2)
        print(#got, got[1], hook:active())
        print(hook:stop(), hook:active())
        -- Only a process that began when it was said to have is signalled.
        print(process.signal(process.pid, "hup", { started = 1 }))
        print(process.signal(2 ^ 30, "term"))
        print(process.which("sh") ~= nil, process.which("pencere-no-such-program"))
        print(process.quote({ "a b", "it's", "plain", "" }))
        print(type(process.priority(process.pid)), process.exe ~= "", process.pid > 1)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "true\n1\thup\ttrue\ntrue\tfalse\nfalse\nfalse\ntrue\tnil\n'a b' 'it'\\''s' plain ''\nnumber\ttrue\ttrue\n"
    );
}

#[test]
fn a_date_is_read_as_a_time_and_written_back_as_one_in_either_zone() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local time = pencere.time
        -- What `docker ps` and `docker inspect` write of the same moment, and the forms around them.
        print(time.parse("2026-10-25 13:57:05 +0300 +03"), time.parse("2026-10-25T10:57:05Z"))
        print(time.parse("2026-10-24T19:46:22+03:00"), time.parse("20261024T164622Z"), time.parse("2026-10-24"))
        print(time.parse("2026-10-24T16:46:22.5Z"), time.parse("2026-10-24 16:46"))
        print(time.iso(1792860382), time.iso(1792860382.25, { utc = true, fractions = 3 }))
        local local_text = time.iso(1792860382, { utc = false })
        print(string.match(local_text, "^%d%d%d%d%-%d%d%-%d%dT%d%d:%d%d:%d%d[%+%-]%d%d:%d%d$") ~= nil)
        print(time.parse(local_text), time.offset(1792860382) == time.offset(1792860382.5))
        for _, bad in ipairs({ "tomorrow", "2026-02-30", "2026-10-24T25:00:00Z", "2026-10-24 13:57:05 MSK" }) do
            local ok, failure = pcall(time.parse, bad)
            print(ok, failure.code, failure.at ~= nil)
        end
        print(pcall(time.iso, 1e12))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let wrong_year = printed.lines().last().unwrap_or_default();
    assert!(
        wrong_year.starts_with("false\ttime.iso: the time is not in the years 0000 to 9999"),
        "{printed}"
    );
    assert_eq!(
        printed.lines().take(10).collect::<Vec<_>>().join("\n"),
        "1792925825\t1792925825\n1792860382\t1792860382\t1792800000\n1792860382.5\t1792860360\n\
         2026-10-24T16:46:22Z\t2026-10-24T16:46:22.250Z\ntrue\n1792860382\ttrue\n\
         false\tinvalid\ttrue\nfalse\tinvalid\ttrue\nfalse\tinvalid\ttrue\nfalse\tinvalid\ttrue"
    );
}

#[test]
fn a_timer_that_is_reset_waits_its_time_again_and_one_that_has_gone_off_is_not_started() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local time = pencere.time
        local at
        local timer = time.after(0.4, function() at = time.monotonic() end)
        time.sleep(0.25)
        local reset = time.monotonic()
        print(timer:reset())
        while not at do time.sleep(0.05) end
        -- Not after the 0.15 s that were left of the first wait: after all of a new one.
        print(at - reset >= 0.39, timer:active(), timer:reset())
        local often = time.every(5, function() end)
        print(often:reset(1), often:active(), pcall(often.reset, often, 0))
        print(often:stop(), often:reset())
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert!(
        printed.starts_with("true\ntrue\tfalse\tfalse\ntrue\ttrue\tfalse\t"),
        "{printed}"
    );
    assert!(
        printed.contains("the time between two runs is more than 0 seconds")
            && printed.ends_with("true\tfalse\n"),
        "{printed}"
    );
}

#[test]
fn json_keeps_a_null_in_a_list_and_the_order_it_was_asked_to_and_says_where_a_text_is_wrong() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local json = pencere.json
        print(json.encode(json.decode("[1,null,3]")))
        local ordered = json.decode('{"b":1,"a":{"z":null,"y":[]},"b":2}', { ordered = true })
        print(json.encode(ordered), table.concat(json.keys(ordered), ","))
        ordered.c = true
        print(json.encode(ordered), json.encode({ b = 1, a = 2 }))
        print(json.encode({ a = { 1, 2 }, b = json.object(), c = "é" }, { indent = true }))
        print(json.encode({ 1, { x = 1 } }, { indent = 1 }))
        local kept = json.decode('{"a":null,"b":1}', { null = true })
        print(kept.a == json.null, json.decode('{"a":null,"b":1}').a, json.encode(json.decode('{"a":null}')))
        print(json.decode('{ // one\n "a": 1 /* two */ }', { comments = true }).a)
        local values = json.lines('{"a":1}\n\n[2]\nnull')
        print(#values, values[1].a, values[2][1], values[3] == json.null)
        print(json.encode(json.decode("3.5e2")), json.encode(0.1))
        for _, bad in ipairs({ '{"a":1} // x', '{"a" tru}', '{"a":1' }) do
            local ok, failure = pcall(json.decode, bad)
            print(ok, failure.code, failure.at ~= nil)
        end
        local ok, failure = pcall(json.lines, '1\n{\n')
        print(ok, failure.code, failure.at >= 3)
        print(pcall(json.decode, "1", { nul = true }))
        print(pcall(json.encode, 1, true))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let (head, errors) = printed.split_at(printed.find("false\tinvalid").unwrap_or(0));
    assert_eq!(
        head,
        "[1,null,3]\n{\"b\":2,\"a\":{\"y\":[]}}\tb,a\n{\"b\":2,\"a\":{\"y\":[]},\"c\":true}\t{\"a\":2,\"b\":1}\n\
         {\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {},\n  \"c\": \"é\"\n}\n[\n 1,\n {\n  \"x\": 1\n }\n]\n\
         true\tnil\t{}\n1\n3\t1\t2\ttrue\n350\t0.1\n"
    );
    assert!(
        errors.starts_with(
            "false\tinvalid\ttrue\nfalse\tinvalid\ttrue\nfalse\tinvalid\ttrue\nfalse\tinvalid\ttrue\n"
        ) && errors.contains("json.decode: `nul` is not an option of it")
            && errors.contains("json.encode"),
        "{printed}"
    );
}

#[test]
fn text_is_lowered_trimmed_cut_into_lines_measured_and_given_a_key_that_sorts_as_compare_does() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local text = pencere.text
        print(text.lower("İ") == "i\u{307}", text.upper("Straße"), text.lower("ΑΣ"), text.lower("a\xffB") == "a\xffb")
        print(text.valid("ab\xffcd"))
        print(text.valid("é"))
        print("[" .. text.trim("  \t é \n") .. "]", #text.trim("\u{a0}x\xff \n"), #text.trim(" \n "))
        print(table.concat(text.lines("a\r\nb\rc\n\nd"), "|"), #text.lines(""), #text.lines("x\n"))
        print(text.width("abc"), text.width("日本"), text.width("e\u{301}"), text.width("a\xffb"))
        local names = { "file10", "b.txt", "A.txt", "file9", "_x", "file09b", "Zeta", "alpha", "10", "9", "é", "File9" }
        local by_compare, by_key = table.clone(names), table.clone(names)
        table.sort(by_compare, function(a, b) return text.compare(a, b, true) < 0 end)
        table.sort(by_key, function(a, b) return text.sort_key(a) < text.sort_key(b) end)
        print(table.concat(by_key, " "))
        print(table.concat(by_key, " ") == table.concat(by_compare, " "))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "true\tSTRASSE\tας\ttrue\nfalse\t2\ntrue\t2\n[é]\t2\t0\na|b|c||d\t0\t1\n3\t4\t1\t3\n\
         _x 9 10 A.txt alpha b.txt File9 file9 file09b file10 Zeta é\ntrue\n"
    );
}

#[test]
fn a_pattern_gives_its_groups_its_matches_its_lines_and_replaces_and_splits_by_them() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local regex = pencere.regex
        local date = regex.new("(?P<y>\\d{4})-(\\d\\d)(-(\\d\\d))?")
        local m = date:match("on 2026-10-25.")
        print(m.first, m.last, m[1], m[2], m[3], m[4], m.names.y)
        local n = date:match("2026-10")
        print(n[3], n[4], date:match("nothing"), date:match("x2026-10", 2)[1])
        local text = "1999-01 2026-10-25 x 2000-02"
        print(#date:matches(text, { limit = 2 }), #date:matches(text), date:matches(text)[2].first)
        print(regex.new("a*"):replace("baaac", "-"))
        print(regex.new("(\\w+)@(\\w+)"):replace("me@home you@work", "$2:$1"))
        print(regex.new("\\d+"):replace("a1 b22 c333", function(found) return "<" .. found.first .. ">" end, { limit = 2 }))
        print(regex.new("x"):replace("axb", function() return nil end))
        print(table.concat(regex.new(",\\s*"):split("a, b,c,,d"), "|"), table.concat(regex.new(","):split("a,b,c", 2), "|"))
        local found = {}
        for _, line in ipairs(regex.new("^b+$"):lines("a\nbb\r\nb\rzz\nbbb")) do
            found[#found + 1] = line.line .. ":" .. line.first .. "-" .. line.last
        end
        print(table.concat(found, " "), #regex.new("b"):lines("b\nb\nb", { limit = 2 }))
        print(regex.new("^b", { multi_line = true }):find("a\nb"), regex.new("^b"):find("a\nb"))
        print(regex.new("a.b", { dot_all = true }):find("a\nb"), regex.new("a.b"):find("a\nb"))
        print(regex.new("(c)at", { whole_word = true }):match("concat cat").first)
        print(pcall(function() return regex.new("a"):matches("\xff") end))
        print(pcall(function() return regex.new("a"):matches("a", { limt = 1 }) end))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let mut lines = printed.lines();
    let expected = [
        "4\t13\t2026\t10\t-25\t25\t2026",
        "false\tfalse\tnil\t2026",
        "2\t3\t9",
        "-b-c-\t3",
        "home:me work:you\t2",
        "a<2> b<5> c333\t2",
        "axb\t1",
        "a|b|c||d\ta|b,c",
        "2:1-2 3:1-1 5:1-3\t2",
        "3\tnil\tnil",
        "1\tnil\tnil",
        "8",
    ];
    for line in expected {
        assert_eq!(lines.next(), Some(line), "{printed}");
    }
    assert!(
        lines.next().is_some_and(|line| line.contains("not UTF-8"))
            && lines
                .next()
                .is_some_and(|line| line.contains("regex.matches")),
        "{printed}"
    );
}

#[test]
fn a_picture_is_told_and_thumbnailed_and_a_document_gives_its_pages_and_text_while_the_app_goes_on()
{
    let dir = directory("pictures");
    let fixtures = [
        (
            "wide.jpg",
            &include_bytes!("../../../kit/images/src/fixtures/wide-4200x1000.jpg")[..],
        ),
        (
            "pages.pdf",
            &include_bytes!("../../../kit/images/src/fixtures/pages.pdf")[..],
        ),
        (
            "text.pdf",
            &include_bytes!("../../../kit/images/src/fixtures/text.pdf")[..],
        ),
        ("note.txt", b"not a picture"),
    ];
    for (name, bytes) in fixtures {
        std::fs::write(dir.join(name), bytes).expect("a fixture");
    }
    // A file more than a program reads, made without writing it.
    std::fs::File::create(dir.join("huge.png"))
        .and_then(|file| file.set_len(65 << 20))
        .expect("a file");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local image, pdf, time = pencere.image, pencere.pdf, pencere.time
        local dir = "{dir}"
        local info = image.info(dir .. "/wide.jpg")
        print(info.format, info.width, info.height, info.pages)
        local ticks = 0
        local timer = time.every(0.001, function() ticks = ticks + 1 end)
        local png = image.thumbnail(dir .. "/wide.jpg", {{ width = 200, height = 200 }})
        timer:stop()
        local small = image.info({{ data = png }})
        print(small.format, small.width, small.height, ticks > 0)
        local page = image.info({{ data = image.thumbnail(dir .. "/pages.pdf", {{ width = 50, height = 50, page = 2 }}) }})
        print(page.width, page.height, image.info(dir .. "/pages.pdf").pages)
        local doc = pdf.open(dir .. "/text.pdf")
        print(#doc.pages, doc.pages[1].width, doc.pages[1].height)
        local text = doc:text(1)
        print(#text.lines, text.lines[1].text, #text.lines[1].xs, text.whole)
        print(doc:text(1, {{ max_glyphs = 5 }}).whole)
        doc:close()
        local function code(...)
            local ok, err = pcall(...)
            return type(err) == "table" and err.code or tostring(err)
        end
        print(code(doc.text, doc, 1))
        print(code(image.info, dir .. "/note.txt"))
        print(code(image.info, dir .. "/huge.png"))
        print(code(image.info, dir .. "/missing.png"))
        print(code(image.thumbnail, dir .. "/pages.pdf", {{ width = 50, height = 50, page = 4 }}))
        print(code(pdf.open, dir .. "/wide.jpg"))
        print(code(image.thumbnail, dir .. "/wide.jpg", {{ width = 5000, height = 50 }}))
        print(code(image.thumbnail, dir .. "/wide.jpg", {{ width = 50, height = 50, depth = 1 }}))
        "#,
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..7),
        Some(
            &[
                "jpeg\t4200\t1000\t1",
                "png\t200\t48\ttrue",
                "25\t50\t3",
                "1\t612\t792",
                "3\tHello world\t11\ttrue",
                "false",
                "invalid",
            ][..]
        ),
        "{printed}"
    );
    for (line, wanted) in lines.iter().skip(7).zip([
        "unsupported",
        "too-large",
        "not-found",
        "invalid",
        "unsupported",
    ]) {
        assert_eq!(*line, wanted, "{printed}");
    }
    assert!(
        lines
            .get(12)
            .is_some_and(|line| line.contains("width is a whole number of pixels from 1 to 4096")),
        "{printed}"
    );
    assert!(
        lines
            .get(13)
            .is_some_and(|line| line.contains("`depth` is not an option")),
        "{printed}"
    );
}

#[test]
fn what_is_written_to_a_database_is_read_back_whole_null_and_blob_and_a_number_past_what_lua_holds()
{
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local sqlite = pencere.sqlite
        local db = sqlite.open(":memory:")
        db:exec("create table t (id integer primary key, name text, big integer, price real, data blob, note text)")
        local made = db:run("insert into t (name, big, price, data, note) values (?, ?, ?, ?, ?)",
            { "ann", "9007199254740993", 2.5, sqlite.blob("\0\1\255"), sqlite.null })
        print(made.changes, made.last_id)
        db:run("insert into t (name, big, price, data, note) values (:name, @big, $price, :data, :note)",
            { name = "bob", big = 7, price = 3, data = sqlite.blob(""), note = "x" })
        local result = db:run("select * from t order by id", nil, { kinds = true })
        print(#result.columns, result.columns[1].name, result.columns[1].type, result.columns[3].type)
        local row = result.rows[1]
        print(row[2], row[3], type(row[3]), row[4], #row[5], row[5] == "\0\1\255", row[6] == sqlite.null)
        print(result.kinds[1][1], result.kinds[1][3], result.kinds[1][4], result.kinds[1][5], result.kinds[1][6])
        print(result.rows[2][3], type(result.rows[2][3]), result.cut)
        local cut = db:run("select * from t", nil, { max_rows = 1 })
        print(#cut.rows, cut.cut)
        local calc = db:run("select 1 + 1 as two, 'x'")
        print(calc.columns[1].type, calc.rows[1][1], calc.changes)
        print(sqlite.version:match("^%d+%.%d+%.%d+") ~= nil)
        print(pencere.json.encode(db:run("select null as n").rows))
        db:close()
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..9),
        Some(
            &[
                "1\t1",
                "6\tid\tINTEGER\tINTEGER",
                "ann\t9007199254740993\tstring\t2.5\t3\ttrue\ttrue",
                "integer\tinteger\treal\tblob\tnull",
                "7\tnumber\tfalse",
                "1\ttrue",
                "nil\t2\t0",
                "true",
                "[[null]]",
            ][..]
        ),
        "{printed}"
    );
}

#[test]
fn a_database_that_fails_says_where_and_how_and_a_file_is_opened_as_asked() {
    let dir = directory("sqlite");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local sqlite = pencere.sqlite
        local dir = "{dir}"
        local function failed(fn, ...)
            local ok, err = pcall(fn, ...)
            return err
        end
        local db = sqlite.open(":memory:")
        db:exec("create table u (id integer primary key, name text unique)")
        local syntax = failed(db.run, db, "selec 1")
        print(syntax.code, syntax.kind, syntax.at)
        db:run("insert into u (name) values (?)", {{ "a" }})
        local again = failed(db.run, db, "insert into u (name) values (?)", {{ "a" }})
        print(again.code, again.kind)
        print(failed(db.run, db, "select ?", {{ 1, 2 }}).kind, failed(db.run, db, "select :a", {{ b = 1 }}).kind)
        print(failed(db.run, db, "select 1; select 2").kind)
        db:exec("insert into u (name) values ('c'); insert into u (name) values ('d')")
        print(#db:run("select * from u").rows)
        print(failed(db.run, db, "select ?", {{ "\255" }}).code)
        print(failed(db.run, db, "select ?", {{ true }}))
        print(failed(db.run, db, "select 1", nil, {{ rows = 1 }}))
        db:close()
        print(failed(db.run, db, "select 1").code)

        local file = sqlite.open(dir .. "/data.db")
        file:exec("create table k (v)")
        file:run("insert into k values (1)")
        file:close()
        local readonly = sqlite.open(dir .. "/data.db", {{ read_only = true }})
        print(#readonly:run("select * from k").rows, failed(readonly.run, readonly, "insert into k values (2)").kind)
        readonly:close()
        print(failed(sqlite.open, dir .. "/none.db", {{ create = false }}).code)
        print(failed(sqlite.open, dir).kind)
        print(failed(sqlite.open, dir .. "/data.db", {{ busy = -1 }}))
        "#,
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..7),
        Some(
            &[
                "database\tsyntax\t1",
                "database\tconstraint",
                "bind\tbind",
                "multiple",
                "3",
                "invalid",
                "db:run: a parameter is a number, a text, `sqlite.blob(bytes)` or `sqlite.null`",
            ][..]
        ),
        "{printed}"
    );
    assert!(
        lines
            .get(7)
            .is_some_and(|line| line.contains("`rows` is not an option")),
        "{printed}"
    );
    assert_eq!(
        lines.get(8..13),
        Some(
            &[
                "invalid",
                "1\treadonly",
                "not-found",
                "cantopen",
                "sqlite.open: busy is seconds, from 0 to 3600",
            ][..]
        ),
        "{printed}"
    );
}

#[test]
fn what_is_asked_of_one_database_runs_in_order_and_a_statement_is_ended_where_its_task_is_given_up()
{
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local sqlite, task, time = pencere.sqlite, pencere.task, pencere.time
        local db = sqlite.open(":memory:")
        db:exec("create table log (n integer)")
        local jobs = {}
        for n = 1, 20 do
            jobs[n] = function() db:run("insert into log values (?)", { n }) end
        end
        task.all(jobs)
        local rows = db:run("select n from log").rows
        local ordered = #rows == 20
        for n = 1, 20 do ordered = ordered and rows[n][1] == n end
        print(ordered)

        local forever = "with recursive c(x) as (select 1 union all select x + 1 from c where x < 1000000000000) select count(*) from c"
        local ticks = 0
        local timer = time.every(0.005, function() ticks = ticks + 1 end)
        local ok, err = pcall(task.timeout, 0.2, db.run, db, forever)
        timer:stop()
        print(ok, err.code, ticks > 0)
        print(db:run("select 41 + 1").rows[1][1], #db:run("select n from log").rows)

        local kind
        task.all({
            function()
                local ok, err = pcall(db.run, db, forever)
                kind = err.kind
            end,
            function()
                time.sleep(0.05)
                db:interrupt()
            end,
        })
        print(kind, db:run("select 1").rows[1][1])
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        ["true", "false\ttimeout\ttrue", "42\t20", "interrupted\t1"],
        "{printed}"
    );
}

#[test]
fn what_is_asked_of_the_machine_wrongly_is_the_mistake_of_the_one_who_asks() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local sys = pencere.sys
        local function failed(fn, ...)
            local ok, err = pcall(fn, ...)
            return tostring(err)
        end
        print(failed(sys.cpu, 1))
        print(failed(sys.process, 0))
        print(failed(sys.process, 1, { detail = 1 }))
        print(failed(sys.process, 1, { argv = true }))
        print(failed(sys.processes, { argv = "yes" }))
        print(failed(sys.listening, { protocol = "icmp" }))
        print(failed(sys.listening, { uid = -1 }))
        local ok, gone = pcall(sys.process, 2147483647)
        print(tostring(gone))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 8, "{printed}");
    assert!(
        lines[0].contains("sys.cpu: takes at most 0 arguments"),
        "{printed}"
    );
    assert!(
        lines[1].contains("sys.process: the first argument is the number of a process"),
        "{printed}"
    );
    assert!(
        lines[2].contains("sys.process: detail is true or false"),
        "{printed}"
    );
    assert!(lines[3].contains("`argv` is not an option"), "{printed}");
    assert!(
        lines[4].contains("sys.processes: argv is true or false"),
        "{printed}"
    );
    assert!(
        lines[5].contains("protocol is \"tcp\" or \"udp\""),
        "{printed}"
    );
    assert!(
        lines[6].contains("uid is a whole number from 0"),
        "{printed}"
    );
    // On a system that does not give the reading, this is a failure; where it does, there is no such process.
    assert!(
        lines[7] == "nil" || lines[7].contains("not given on this system"),
        "{printed}"
    );
}

#[test]
fn the_machine_is_read_as_snapshots_that_add_up_and_the_lists_wait_while_the_app_goes_on() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = listener.local_addr().expect("an address").port();
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local sys, time, os = pencere.sys, pencere.time, pencere.os
        local own = {pid}
        local info = sys.info()
        print(info.logical >= 1, info.physical >= 1, info.os_name ~= "", info.memory > 0, info.boot_time > 0)

        local function sum(cpu)
            local t = cpu.total
            return t.user + t.system + t.idle + t.other
        end
        local before = sys.cpu()
        time.sleep(0.05)
        local after = sys.cpu()
        print(#before.cores == info.logical, after.at > before.at, sum(after) > sum(before))

        local memory = sys.memory()
        local parts = memory.app + memory.cached + memory.free + (memory.wired or 0) + (memory.compressed or 0)
        print(memory.total > 0, parts == memory.total, (memory.wired == nil) == (os.platform == "linux"))
        print(sys.load().one >= 0, #sys.network() >= 1, type(sys.disks()), #sys.volumes() >= 1)

        local ticks = 0
        local timer = time.every(0.001, function() ticks = ticks + 1 end)
        local list = sys.processes({{ argv = true }})
        timer:stop()
        local mine
        for _, process in list do
            if process.pid == own then mine = process end
        end
        print(mine ~= nil, mine.memory > 0, #mine.argv >= 1, mine.uid == os.uid())
        local short = sys.process(own)
        print(short.pid == own, short.start == mine.start, short.name == mine.name, short.argv == nil)
        local detail = sys.process(own, {{ detail = true }})
        print(#detail.argv >= 1, detail.open_files > 0, #detail.env >= 1, detail.exe ~= nil)
        -- What names a process for as long as the machine is up (its number and when it started) is what a
        -- signal is checked against: the same process, and not one that took the number after it.
        local signal = pencere.process.signal
        print(signal(own, "cont", {{ started = short.start }}), signal(own, "cont", {{ started = short.start + 100 }}))
        print(type(pencere.process.priority(own)))

        local found
        for _, socket in sys.listening({{ protocol = "tcp", uid = os.uid() }}) do
            if socket.port == {port} then found = socket end
        end
        print(found ~= nil, found.pid == own, found.address, found.family)
        print(sys.process(2147483647))
        "#,
        pid = std::process::id(),
        port = port,
    ));
    drop(listener);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "true\ttrue\ttrue\ttrue\ttrue",
            "true\ttrue\ttrue",
            "true\ttrue\ttrue",
            "true\ttrue\ttable\ttrue",
            "true\ttrue\ttrue\ttrue",
            "true\ttrue\ttrue\ttrue",
            "true\ttrue\ttrue\ttrue",
            "true\tfalse",
            "number",
            "true\ttrue\t127.0.0.1\t4",
            "nil",
        ],
        "{printed}"
    );
}

#[test]
fn a_digest_is_what_the_known_vectors_say_and_a_file_is_hashed_while_the_app_goes_on() {
    let dir = directory("hash");
    // 48 MiB of zeros, made without writing them.
    let big = dir.join("big");
    std::fs::File::create(&big)
        .and_then(|file| file.set_len(48 << 20))
        .expect("a file");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local hash, time = pencere.hash, pencere.time
        print(hash.sha256("abc"))
        print(hash.sha512("abc"))
        print(hash.hmac("sha256", "Jefe", "what do ya want for nothing?"))
        print(hash.hmac("sha512", "Jefe", "what do ya want for nothing?"))
        local pieces = hash.new("sha256")
        pieces:update("a")
        pieces:update("bc")
        print(pieces:hex() == hash.sha256("abc"), pieces:hex() == hash.sha256("abc"))
        local ticks = 0
        local timer = time.every(0.005, function() ticks = ticks + 1 end)
        local digest = hash.file("{big}")
        timer:stop()
        print(digest, ticks > 0)
        print(hash.file("{big}", "sha512") == hash.sha512(string.rep("\0", 1048576):rep(48)))
        print(pcall(hash.file, "{dir}"))
        print(pcall(hash.new, "md5"))
        "#,
        big = big.display(),
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..7),
        Some(
            &[
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
                "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
                "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
                "true\ttrue",
                "152ba99dbaf6c7dde5955a8484835194ed4fc0f20a0ea774667f148a25cb03c4\ttrue",
                "true",
            ][..]
        ),
        "{printed}"
    );
    assert!(
        lines.get(7).is_some_and(
            |line| line.starts_with("false\thash.file: ") && line.ends_with("is a directory")
        ),
        "{printed}"
    );
    assert!(
        lines
            .get(8)
            .is_some_and(|line| line.contains("sha256") && line.contains("md5")),
        "{printed}"
    );
}

#[test]
fn bytes_go_to_base64_hex_and_gzip_and_back_and_a_text_that_is_none_of_them_is_told_where() {
    let dir = directory("data");
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local base64, hex, random, gzip, fs = pencere.base64, pencere.hex, pencere.random, pencere.gzip, pencere.fs
        print(base64.encode("foobar"), base64.encode("fo"), base64.encode("\xfb\xff"), base64.encode("\xfb\xff", {{ url = true }}))
        print(base64.encode("fo", {{ pad = false }}), base64.encode("\xfb\xff", {{ url = true, pad = true }}))
        print(base64.decode("Zm9vYmFy"), base64.decode("Zm8"), base64.decode("-_8", {{ url = true }}) == "\xfb\xff")
        for _, bad in ipairs({{ "Zm9v!", "Zm9vY" }}) do
            local ok, failure = pcall(base64.decode, bad)
            print(ok, failure.code, failure.at)
        end
        print(hex.encode("\0\xff Ab"), hex.decode("00FF204162") == "\0\xff Ab")
        local ok, failure = pcall(hex.decode, "0g")
        print(ok, failure.code, failure.at, pcall(hex.decode, "abc") == false)
        print(#random.bytes(16), #random.hex(4), string.match(random.uuid(), "^%x%x%x%x%x%x%x%x%-%x%x%x%x%-4%x%x%x%-[89ab]%x%x%x%-%x+$") ~= nil)
        print(random.bytes(8) ~= random.bytes(8), #random.bytes(0), pcall(random.bytes, -1) == false)
        local text = string.rep("a line of text that repeats\n", 100000)
        local packed = gzip.encode(text)
        print(#packed < #text // 10, gzip.decode(packed) == text, string.sub(packed, 1, 2) == "\x1f\x8b")
        fs.write("{path}", packed)
        print(gzip.decode({{ path = "{path}" }}) == text, gzip.decode(packed .. gzip.encode("!")) == text .. "!")
        local too_large = select(2, pcall(gzip.decode, packed, {{ max = 1000 }}))
        print(too_large.code, select(2, pcall(gzip.decode, "not gzip")).code)
        "#,
        path = dir.join("text.gz").display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(
        printed,
        "Zm9vYmFy\tZm8=\t+/8=\t-_8\nZm8\t-_8=\nfoobar\tfo\ttrue\nfalse\tinvalid\t5\nfalse\tinvalid\tnil\n\
         00ff204162\ttrue\nfalse\tinvalid\t2\ttrue\n16\t8\ttrue\ntrue\t0\ttrue\n\
         true\ttrue\ttrue\ntrue\ttrue\ntoo-large\tinvalid\n"
    );
}

#[test]
fn a_url_is_taken_apart_and_a_path_is_made_and_matched_by_its_text() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local url, path = pencere.url, pencere.path
        local parts = url.parse("HTTPS://user:pw@Example.com:8080/a/b?x=1&y=a+b#frag")
        print(parts.scheme, parts.userinfo, parts.host, parts.port, parts.path, parts.query, parts.fragment)
        local bare = url.parse("mailto:me@example.com")
        print(bare.scheme, bare.host, bare.path, bare.query)
        print(url.parse("http://[::1]:80/").host, url.parse("http://h").path == "")
        for _, bad in ipairs({ "/relative", "http://h:99999/", "http://[::1/" }) do
            local ok, failure = pcall(url.parse, bad)
            print(ok, failure.code, failure.at)
        end
        print(url.encode("a b/c?é"), url.encode("/a b/c", { keep = "/" }), url.decode("a%20b%2Fc+d") == "a b/c+d")
        print(pcall(url.decode, "100%"))
        local query = url.query("?a=1&b=x%20y&c&a=2&d=p+q")
        print(query.a, query.b, query.c == "", query.d)
        print(path.stem("a/b.tar.gz"), path.stem(".bashrc"), path.stem("dir/"), path.is_absolute("/x"), path.is_absolute("x"))
        print(path.normalize("/a/./b//c/../../d/"), path.normalize("a/../../b"), path.normalize("/../.."), path.normalize(""))
        print(path.relative("/a/b/c", "/a/d"), path.relative("/a/b", "/a/b"), path.relative("/a", "/a/b/c"))
        print(path.expand("~/x"), path.expand("~"), path.expand("a/~"), path.expand("~other/x"))
        print(path.match("*.lua", "a.lua"), path.match("*.lua", "dir/a.lua"), path.match("**.lua", "dir/a.lua"), path.match("a?c", "abc"))
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..4),
        Some(
            &[
                "https\tuser:pw\texample.com\t8080\t/a/b\tx=1&y=a+b\tfrag",
                "mailto\tnil\tme@example.com\tnil",
                "[::1]\ttrue",
                "false\tinvalid\t1"
            ][..]
        ),
        "{printed}"
    );
    assert!(
        lines
            .get(4)
            .is_some_and(|line| line.starts_with("false\tinvalid\t")),
        "{printed}"
    );
    assert!(
        lines
            .get(5)
            .is_some_and(|line| line.starts_with("false\tinvalid\t")),
        "{printed}"
    );
    assert_eq!(
        lines.get(6..8),
        Some(
            &[
                "a%20b%2Fc%3F%C3%A9\t/a%20b/c\ttrue",
                "false\turl.decode: `%` is followed by two hexadecimal digits"
            ][..]
        )
        .map(|_| &lines[6..8]),
        "{printed}"
    );
}

#[test]
fn the_app_keeps_what_it_keeps_in_the_folder_the_system_names_and_makes_it_only_when_told() {
    let dir = directory("app-dir");
    let home = dir.join("home");
    let data = dir.join("data");
    let (exit, printed) = run_with(
        &[(
            "app.lua",
            r#"
            local pencere = require("pencere")
            local app, fs = pencere.app, pencere.fs
            local config = app.dir("config")
            print(config, fs.exists(config))
            print(app.dir("config", { make = true }) == config, fs.exists(config), bit32.band(fs.stat(config).mode, 511) == 448)
            print(app.dir("data"), app.dir("cache"), app.dir("state"))
            print(pcall(app.dir, "logs") == false, app.version, type(app.command()[1]))
            print(pencere.os.uid() == pencere.os.uid(), pencere.os.cores() >= 1, pencere.os.page_size() >= 4096, pencere.os.clock_ticks() > 0)
            print(pencere.os.user(pencere.os.uid()) ~= nil, pencere.os.user(4000000) == nil)
            "#,
        )],
        |mut config| {
            let mut vars = std::collections::BTreeMap::new();
            vars.insert("HOME".to_owned(), home.display().to_string());
            vars.insert("XDG_DATA_HOME".to_owned(), data.display().to_string());
            // A folder that is not a path from the root is not one the system names.
            vars.insert("XDG_CACHE_HOME".to_owned(), "relative".to_owned());
            config.env = Some(super::Env {
                vars,
                cwd: dir.clone(),
                ..super::Env::default()
            });
            config
        },
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    let (home, data) = (home.display(), data.display());
    let expected = format!(
        "{home}/.config/test\tfalse\ntrue\ttrue\ttrue\n{data}/test\t{home}/.cache/test\t{home}/.local/state/test\n\
         true\tnil\tstring\ntrue\ttrue\ttrue\ttrue\n"
    );
    assert!(printed.starts_with(&expected), "{printed}");
}

#[test]
fn a_timeout_that_cannot_be_waited_for_is_refused_before_the_task_it_was_to_watch_begins() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local task = pencere.task
        local ran = false
        local ok, err = pcall(task.timeout, -1, function()
            ran = true
            pencere.time.sleep(60)
        end)
        print(ok, ran, tostring(err):find("is not a number of seconds", 1, true) ~= nil)
    "#);
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\tfalse\ttrue\n");
}

#[test]
fn standard_input_is_not_given_to_a_reading_while_a_task_waits_for_a_line_of_it() {
    let (exit, printed) = run_with(
        &[(
            "app.lua",
            r#"
            local pencere = require("pencere")
            local line = nil
            local waiter = pencere.task.spawn(function()
                line = pencere.io.read_line()
            end)
            local ok, reading = pcall(pencere.io.read_stdin, function() end)
            print(ok, ok or tostring(reading):find("io.read_stdin", 1, true) ~= nil)
            -- (A reading that was allowed would keep the wait from its line: it is stopped to go on.)
            if ok then
                reading:stop()
            end
            waiter:wait()
            print(line)
            "#,
        )],
        |mut config| {
            config.env = Some(super::Env {
                cwd: std::env::temp_dir(),
                stdin: Some(b"the line\nthe rest\n".to_vec()),
                ..super::Env::default()
            });
            config
        },
    );
    assert_eq!(exit, Exit::Done(0), "{printed}");
    assert_eq!(printed, "false\ttrue\nthe line\n");
}

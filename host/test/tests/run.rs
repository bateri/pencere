//! The runner, run as a person runs it: `pencere-test` on a directory of an app and its tests.
//!
//! The ones that open a page compile the kit's interpreter and are heavy; the rest run tests that
//! look at values and cost a process or two.

// A test fails by panicking.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RUNNER: &str = env!("CARGO_BIN_EXE_pencere-test");

/// The page the templates of `pencere new` have: a button, a greeting, a clock.
const PAGE: &str = include_str!("../../../cli/templates/lua/src/view/page.lua");
const KEPT: &str = include_str!("../../../cli/templates/lua/src/view/lib/kept.lua");
const ICON: &str = include_str!("../../../cli/templates/lua/src/assets/icon.svg");
const PROGRAM: &str = include_str!("../../../cli/templates/lua/src/program/app.luau");
const TEMPLATE_TEST: &str = include_str!("../../../cli/templates/lua/test/page_test.lua");

struct App {
    dir: PathBuf,
}

impl App {
    /// An app of its own in a directory of its own: the program and the files given.
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pencere-test-it-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let app = Self { dir };
        app.write("src/program/app.lua", "-- the program\n");
        for (path, text) in files {
            app.write(path, text);
        }
        app
    }

    /// The app the templates make, and the test of it they come with.
    fn template(name: &str) -> Self {
        let app = Self::new(name, &[]);
        // The template's program is `app.luau`, and the stand-in `new` made is not the entry beside it.
        std::fs::remove_file(app.dir.join("src/program/app.lua")).expect("the stand-in program");
        app.write("src/program/app.luau", &PROGRAM.replace("{{name}}", "demo"));
        app.write("src/view/page.lua", &PAGE.replace("{{name}}", "demo"));
        app.write("src/view/lib/kept.lua", KEPT);
        app.write("src/assets/icon.svg", ICON);
        app.write(
            "test/page_test.lua",
            &TEMPLATE_TEST.replace("{{name}}", "demo"),
        );
        app
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.dir.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).expect("a directory");
        }
        std::fs::write(file, text).expect("a file");
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        self.run_with(args, &[])
    }

    fn run_with(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String) {
        let mut command = Command::new(RUNNER);
        command
            .args(args)
            .current_dir(&self.dir)
            .env_remove("CI")
            .env_remove("GITHUB_ACTIONS")
            .stdin(Stdio::null());
        for (name, value) in env {
            command.env(name, value);
        }
        let output = command.output().expect("the runner");
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        (output.status.code().unwrap_or(-1), text)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn tap(app: &App, args: &[&str]) -> (i32, String) {
    let mut all = vec!["--reporter", "tap"];
    all.extend_from_slice(args);
    app.run(&all)
}

#[test]
fn what_cannot_be_run_is_said_and_given_the_status_that_tells_a_script_why() {
    let nowhere = std::env::temp_dir().join(format!("pencere-test-nowhere-{}", std::process::id()));
    std::fs::create_dir_all(&nowhere).expect("a directory");
    let output = Command::new(RUNNER)
        .current_dir(&nowhere)
        .stdin(Stdio::null())
        .output()
        .expect("the runner");
    let _ = std::fs::remove_dir_all(&nowhere);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no app here"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let app = App::new("usage", &[]);
    let (code, text) = app.run(&["--nope"]);
    assert_eq!(code, 64, "{text}");
    assert!(text.contains("there is no flag --nope"), "{text}");
    let (code, text) = app.run(&["--jobs", "0"]);
    assert_eq!(code, 64, "{text}");
    // An app with no test is not a pass.
    let (code, text) = app.run(&[]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("no test files"), "{text}");
    let (code, text) = app.run(&["test/none_test.lua"]);
    assert_eq!(code, 64, "{text}");
}

#[test]
fn the_tap_of_a_run_names_every_test_gives_a_failure_its_place_and_counts_the_skipped() {
    let app = App::new(
        "tap",
        &[(
            "test/values_test.lua",
            r#"local test = require("pencere.test")
local expect = test.expect

test("adds", function()
	expect(1 + 1):to_be(2)
end)

test.describe("a group", function()
	test("compares tables", function()
		expect({ a = 1, b = { 2, 3 } }):to_equal({ a = 1, b = { 2, 4 } })
	end)
	test.skip("is not run", function()
		error("never")
	end)
end)
"#,
        )],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 1, "{text}");
    assert_eq!(
        text,
        "TAP version 13
# test/values_test.lua
ok 1 - test/values_test.lua: adds
not ok 2 - test/values_test.lua: a group › compares tables
  ---
  at: values_test.lua:10
  message: |
    values_test.lua:10: expected values to be equal
    difference: value[\"b\"][2] is 3, expected 4
    received { a = 1, b = { 2, 3 } }
    expected { a = 1, b = { 2, 4 } }
  ...
ok 3 - test/values_test.lua: a group › is not run # SKIP
1..3
# 1 passed, 1 failed, 1 skipped
"
    );
}

#[test]
fn the_values_matchers_say_what_they_found_and_a_never_turns_them_around() {
    let app = App::new(
        "matchers",
        &[(
            "test/matchers_test.lua",
            r#"local test = require("pencere.test")
local expect = test.expect

local function fails(fn, words)
	local ok, err = pcall(fn)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain(words)
end

test("matchers", function()
	expect("alpha beta"):to_contain("beta")
	expect({ "alpha beta", "gamma" }):to_contain("beta")
	expect({ 1, 2 }):to_contain(2)
	expect("abc"):to_match("^a.c$")
	expect({ 1, 2, 3 }):to_have_length(3)
	expect(0.1 + 0.2):to_be_close_to(0.3)
	expect(nil):to_be_nil()
	expect(false).never:to_be_truthy()
	expect(function() error("boom") end):to_throw("boom")
	expect(function() end).never:to_throw()
	expect({ 1 }).never:to_equal({ 2 })
	fails(function() expect(1):to_be(2) end, "expected 1 to be 2")
	fails(function() expect(1).never:to_be(1) end, "expected not")
	fails(function() expect({ 1 }):to_contain(2) end, "to contain 2")
	fails(function() expect({ 1, 2 }):to_have_length(3) end, "length of 3, received 2")
end)

test("hooks run around every test of their group, innermost last", function()
	local order = {}
	test.describe("inner", function()
		test.before_each(function() table.insert(order, "inner before") end)
		test.after_each(function() table.insert(order, "inner after") end)
	end)
	expect(#order):to_be(0)
end)
"#,
        )],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("ok 1 - test/matchers_test.lua: matchers"),
        "{text}"
    );
    assert!(text.contains("1..2"), "{text}");
}

#[test]
fn an_expectation_said_with_a_dot_fails_and_says_to_use_a_colon() {
    let app = App::new(
        "dotted",
        &[(
            "test/dotted_test.lua",
            r#"local test = require("pencere.test")
local expect = test.expect

-- Every method of an expectation, found where a test can find them, so that one added later is held to it.
local methods = getmetatable(expect(0)).__index

local function says_a_colon(name, fn, ...)
	local ok, err = pcall(fn, ...)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain(name .. " is called with a dot")
	expect(tostring(err)):to_contain("expect(x):" .. name .. "(y)")
end

test("the dot of any expectation is refused, given nothing or a value of any kind", function()
	local count = 0
	for name, method in pairs(methods) do
		if type(method) == "function" then
			count += 1
			says_a_colon(name, method)
			says_a_colon(name, method, "b")
			says_a_colon(name, method, 2)
			says_a_colon(name, method, { 1 })
			says_a_colon(name, method, nil, "b")
		end
	end
	expect(count > 15):to_be(true)
end)

test("the lines that went through with a dot are the ones that fail", function()
	local ok, err = pcall(function() expect("a").to_equal("b") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("to_equal is called with a dot")
	local ok, err = pcall(function() expect(1).to_equal(2) end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("to_equal is called with a dot")
	local ok = pcall(function() expect(1).never.to_equal(1) end)
	expect(ok):to_be(false)
	-- With the colon it is as it was.
	expect("a"):to_equal("a")
	expect({ 1 }).never:to_equal({ 2 })
end)
"#,
        )],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
fn a_test_is_found_by_its_words_or_by_its_line_and_only_is_not_let_through_a_gate() {
    let app = App::new(
        "filters",
        &[(
            "test/filters_test.lua",
            "local test = require(\"pencere.test\")\n\
test(\"first one\", function() end)\n\
test(\"second one\", function() end)\n\
test(\"third\", function() end)\n",
        )],
    );
    let (code, text) = tap(&app, &["--grep", "one"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("first one") && text.contains("second one"),
        "{text}"
    );
    assert!(!text.contains("third"), "{text}");
    let (code, text) = tap(&app, &["test/filters_test.lua:4"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("third") && !text.contains("first one"),
        "{text}"
    );
    // Nothing that was asked for is a failure: a gate that looks at nothing proves nothing.
    let (code, text) = tap(&app, &["--grep", "no such test"]);
    assert_eq!(code, 1, "{text}");

    app.write(
        "test/only_test.lua",
        "local test = require(\"pencere.test\")\n\
test.only(\"alone\", function() end)\n\
test(\"left out\", function() end)\n",
    );
    let (code, text) = tap(&app, &["test/only_test.lua"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("alone") && !text.contains("left out"),
        "{text}"
    );
    let (code, text) = app.run_with(
        &["--reporter", "tap", "test/only_test.lua"],
        &[("CI", "true")],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("test.only is not allowed when CI is set"),
        "{text}"
    );
}

#[test]
fn a_file_that_does_not_load_is_an_error_of_the_file_and_the_others_still_run() {
    let app = App::new(
        "broken",
        &[
            (
                "test/a_broken_test.lua",
                "local test = require(\"pencere.test\")\nthis is not lua\n",
            ),
            (
                "test/b_good_test.lua",
                "local test = require(\"pencere.test\")\ntest(\"fine\", function() end)\n",
            ),
        ],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("not ok 1 - test/a_broken_test.lua: the file did not run"),
        "{text}"
    );
    assert!(text.contains("ok 2 - test/b_good_test.lua: fine"), "{text}");
}

#[test]
fn a_test_that_never_ends_is_cut_short_and_a_worker_that_dies_costs_its_file_alone() {
    let app = App::new(
        "stuck",
        &[
            (
                "test/a_loop_test.lua",
                "local test = require(\"pencere.test\")\n\
test(\"loops\", { timeout = 1 }, function() while true do end end)\n\
test(\"after\", function() end)\n",
            ),
            (
                "test/b_crash_test.lua",
                "local test = require(\"pencere.test\")\n\
local pencere = require(\"pencere\")\n\
test(\"first\", function() end)\n\
test(\"dies\", function()\n\
	pencere.process.run { \"sh\", \"-c\", \"kill -9 $PPID\" }\n\
	pencere.time.sleep(5)\n\
end)\n\
test(\"never reached\", function() end)\n",
            ),
            (
                "test/c_good_test.lua",
                "local test = require(\"pencere.test\")\ntest(\"fine\", function() end)\n",
            ),
        ],
    );
    let (code, text) = tap(&app, &["--jobs", "1"]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("not ok 1 - test/a_loop_test.lua: loops"),
        "{text}"
    );
    assert!(text.contains("timed_out: true"), "{text}");
    assert!(
        text.contains("ok 2 - test/a_loop_test.lua: after"),
        "{text}"
    );
    assert!(
        text.contains("ok 3 - test/b_crash_test.lua: first"),
        "{text}"
    );
    assert!(
        text.contains("not ok 4 - test/b_crash_test.lua: dies"),
        "{text}"
    );
    assert!(text.contains("it crashed"), "{text}");
    assert!(
        text.contains("not ok 5 - test/b_crash_test.lua: never reached"),
        "{text}"
    );
    assert!(text.contains("ok 6 - test/c_good_test.lua: fine"), "{text}");
}

#[test]
fn a_file_that_never_finishes_loading_is_ended_with_its_process_and_the_run_goes_on() {
    let app = App::new(
        "loading",
        &[
            ("test/a_loop_test.lua", "while true do end\n"),
            (
                "test/b_good_test.lua",
                "local test = require(\"pencere.test\")\ntest(\"fine\", function() end)\n",
            ),
        ],
    );
    let (code, text) = tap(&app, &["--timeout", "0.5", "--jobs", "1"]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("not ok 1 - test/a_loop_test.lua: the file did not run")
            && text.contains("did not finish loading in time"),
        "{text}"
    );
    assert!(text.contains("ok 2 - test/b_good_test.lua: fine"), "{text}");
}

#[test]
fn the_programs_a_stuck_test_started_are_ended_with_its_process() {
    let app = App::new(
        "children",
        &[(
            "test/children_test.lua",
            r#"local test = require("pencere.test")
local pencere = require("pencere")

test("waits for a program for longer than it has", function()
	pencere.process.spawn { argv = { "sleep", "31.77" } }
	pencere.process.run { "sleep", "31.78" }
end)
"#,
        )],
    );
    let (code, text) = tap(&app, &["--timeout", "0.5"]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("timed_out: true"), "{text}");
    for duration in ["31.77", "31.78"] {
        let left = Command::new("pgrep")
            .args(["-f", &format!("sleep {duration}")])
            .output()
            .expect("pgrep runs");
        assert!(
            String::from_utf8_lossy(&left.stdout).trim().is_empty(),
            "sleep {duration} is still running: {}",
            String::from_utf8_lossy(&left.stdout)
        );
    }
}

#[test]
fn the_tests_of_an_app_see_its_program_and_its_own_helpers_before_them_and_never_a_file_that_takes_the_modules_name()
 {
    let app = App::new(
        "modules",
        &[
            ("src/program/data.lua", "return { who = 'program' }\n"),
            (
                "src/program/only_program.lua",
                "return { name = 'only-program' }\n",
            ),
            ("test/data.lua", "return { who = 'test' }\n"),
            // A file of the app with the name of the module cannot stand in for it.
            ("src/program/pencere/test.lua", "return { fake = true }\n"),
            (
                "test/modules_test.lua",
                r#"local test = require("pencere.test")
local expect = test.expect

test("modules", function()
	expect(require("data").who):to_be("test")
	expect(require("only_program").name):to_be("only-program")
	expect(require("pencere.test").fake):to_be_nil()
	local dir = test.temp_dir()
	expect(require("pencere").fs.exists(dir)):to_be(true)
	_G.kept = dir
end)

test("the folder of the test before is gone", function()
	expect(require("pencere").fs.exists(_G.kept)):to_be(false)
end)
"#,
            ),
        ],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_template_tests_pass_on_the_app_the_template_makes() {
    let app = App::template("template");
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("ok 1 - test/page_test.lua: the button shows what the program answers"),
        "{text}"
    );
    assert!(
        text.contains("ok 2 - test/page_test.lua: the clock shows what the program pushes"),
        "{text}"
    );
    assert!(
        text.contains("ok 3 - test/page_test.lua: the app's own program answers the page"),
        "{text}"
    );
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_says_how_the_host_draws_its_terminals_cursor_and_the_page_reads_it_and_is_told_it_changed()
 {
    let app = App::new(
        "terminal-look",
        &[
            (
                "src/view/page.lua",
                r#"local told = 0
return {
	render = function()
		local look = pencere.terminal_look()
		local glow = look.caret and look.caret.glow or "none"
		local shape = look.caret and look.caret.shape or "none"
		return pencere.text("glow " .. tostring(glow) .. " shape " .. shape .. " told " .. told .. " shadow " .. tostring(pencere.draws().shadow) .. " cells " .. tostring(pencere.draws().cells) .. " coarse " .. tostring(pencere.draws().coarse_images))
	end,
	handle = function(event)
		if event.type == "terminal_look" then
			told = told + 1
			return true
		end
	end,
}
"#,
            ),
            (
                "test/look_test.lua",
                r#"local test = require("pencere.test")
local expect = test.expect

test("a host that says nothing", function()
	local page = test.open({ calls = {} })
	expect(page):to_say("glow none shape none told 0 shadow true cells nil coarse nil")
end)

test("a host that says how its terminal draws, and no shadow", function()
	local page = test.open({ calls = {}, terminal_look = { caret = { glow = 1.5, shape = "block" } }, draws = {} })
	expect(page):to_say("glow 1.5 shape block told 0 shadow nil cells nil coarse nil")
	page:set_terminal_look({ caret = { glow = 2, shape = "block" } })
	expect(page):to_say("glow 2 shape block told 1 shadow nil cells nil coarse nil")
	page:set_terminal_look({ caret = { glow = 2, shape = "block" } })
	expect(page):to_say("glow 2 shape block told 1 shadow nil cells nil coarse nil")
end)

test("a host that draws in the cells of a terminal says so, and whether its pictures are coarse", function()
	local page = test.open({ calls = {}, draws = { "cells" } })
	expect(page):to_say("glow none shape none told 0 shadow nil cells true coarse nil")
	local coarse = test.open({ calls = {}, draws = { "cells", "coarse_images" } })
	expect(coarse):to_say("glow none shape none told 0 shadow nil cells true coarse true")
end)

test("a word for what the host draws that the kit does not have is the test's mistake", function()
	local ok, why = pcall(test.open, { calls = {}, draws = { "sparkles" } })
	expect(ok):to_be(false)
	expect(why):to_match("coarse_images")
end)

test("a look the host cannot say is the test's mistake", function()
	local ok, why = pcall(test.open, { calls = {}, terminal_look = { caret = { shape = "round" } } })
	expect(ok):to_be(false)
	expect(why):to_match("shape")
end)

test("a component is not a page any more, and the test that gives one is told", function()
	local ok, why = pcall(test.open, { calls = {}, component = "view.wasm" })
	expect(ok):to_be(false)
	expect(why):to_match("component")
end)
"#,
            ),
        ],
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..6"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_failed_test_keeps_what_the_page_was_when_it_failed_and_says_what_it_showed() {
    let app = App::template("artifacts");
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("fails", function()
	local page = test.open({ calls = {} })
	print("a word from the test")
	expect(page):to_say("this is not on the page")
end)

test("a click on what is not there says what is", function()
	local page = test.open({ calls = {} })
	page:get_by_role("button", { name = "Nope" }):click()
end)

test("a shot in a test that passes is kept too", function()
	local page = test.open({ calls = {} })
	local path = page:shot("start")
	expect(require("pencere").fs.exists(path)):to_be(true)
end)
"#,
    );
    let (code, text) = app.run(&["--artifacts", "kept"]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("expected the page to say \"this is not on the page\""),
        "{text}"
    );
    assert!(
        text.contains("the page says: \"Press the button.\""),
        "{text}"
    );
    assert!(text.contains("a word from the test"), "{text}");
    assert!(
        text.contains("nothing on the page matches role button named \"Nope\"")
            && text.contains("button \"Greet\""),
        "{text}"
    );
    let kept = app.dir.join("kept/test-page_test-lua/fails");
    for file in ["page-1.png", "page-1.words.txt", "page-1.messages.jsonl"] {
        let path = kept.join(file);
        assert!(
            path.is_file() && path.metadata().map_or(0, |m| m.len()) > 0,
            "{}",
            path.display()
        );
    }
    let png = std::fs::read(kept.join("page-1.png")).expect("a picture");
    assert_eq!(
        png.get(..8),
        Some(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..])
    );
    let words = std::fs::read_to_string(kept.join("page-1.words.txt")).expect("the words");
    assert!(words.contains("Press the button."), "{words}");
    assert!(
        app.dir
            .join("kept/test-page_test-lua/a-shot-in-a-test-that-passes-is-kept-too/start.png")
            .is_file()
    );
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_is_told_what_stands_past_the_box_it_is_in() {
    let app = App::template("spills");
    // A card with ten points of padding and, in it, a box written wider than what the padding leaves.
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():size_full():child(
			pencere.div():w(200):h(80):p(10):no_shrink():child(
				pencere.div():w(196):h(20):no_shrink():child(pencere.text("too wide"))
			)
		)
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the box that is too wide is said", function()
	local page = test.open({ calls = {} })
	local spills = page:spills()
	expect(#spills):to_be(1)
	expect(spills[1].words):to_be("too wide")
	expect(spills[1].right):to_be(16)
	expect(spills[1].left):to_be(0)
	expect(spills[1].inside.w):to_be(180)
end)
"#,
    );
    let (code, text) = app.run(&[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_reads_the_page_element_by_element_the_ones_with_no_name_too() {
    let app = App::template("inspect");
    // A card with a margin and a padding, a box in it, and a button.
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():col():p(10)
			:child(pencere.div():h(30):mt(4):p(2):child(pencere.div():w(10):h(10)))
			:child(pencere.div():press("save"):h(20):px(8):child(pencere.text("Save")))
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("an element with no name has its place, its box and the style that put it there", function()
	local page = test.open({ calls = {}, size = { 300, 200 } })
	local looked = page:inspect()
	expect(looked.elements):to_be(5)
	local card = looked.items[2]
	expect(card.path):to_equal({ 1 })
	expect(card.name):to_be_nil()
	expect(card.rect.x):to_be(10)
	expect(card.rect.y):to_be(14)
	expect(card.rect.w):to_be(280)
	expect(card.padding.top):to_be(2)
	expect(card.placing.margin.top):to_be(4)
	expect(card.placing.height):to_be(30)
	-- A point finds what is under it, with no name or with one.
	expect(page:inspect_at(15, 20).path):to_equal({ 1, 1 })
	expect(page:inspect_at(100, 20).path):to_equal({ 1 })
	expect(page:inspect_at(100, 100).path):to_equal({})
	expect(page:inspect_at(-5, 20)):to_be_nil()
	local lines = {}
	for line in page:inspect_text():gmatch("[^\n]+") do
		lines[#lines + 1] = line
	end
	expect(lines[1]):to_be("page 300x200 · 5 elements")
	expect(lines[2]):to_be("box 0,0 300x200 padding 10")
	expect(lines[3]):to_be("  box 10,14 280x30 padding 2 · h 30 · margin 4,0,0,0")
	expect(lines[4]):to_be("    box 12,16 10x10 · w 10 · h 10")
end)

test("what the page cost is told from the moment it is asked to be measured", function()
	local page = test.open({ calls = {}, size = { 300, 200 } })
	page:measure(true)
	-- A page for another size: the script is asked for it and the page is laid out again.
	page:resize(200, 120)
	local looked = page:inspect()
	expect(looked.size.w):to_be(200)
	local kinds, layouts = {}, 0
	for _, frame in ipairs(looked.frames) do
		layouts = layouts + frame.layouts
		for _, call in ipairs(frame.script) do
			kinds[call.kind] = true
		end
	end
	expect(kinds.render):to_be(true)
	expect(layouts > 0):to_be(true)
	-- Measured no more, nothing of it is kept.
	page:measure(false)
	expect(page:inspect().frames):to_equal({})
end)
"#,
    );
    let (code, text) = app.run(&[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn what_the_page_prints_is_logged_for_the_test_and_in_the_log_of_the_program_it_has() {
    let app = App::template("page-prints");
    app.write(
        "src/view/page.lua",
        r#"print("started", 1, nil)
warn("careful \27[31m")
pencere.call("hello", { name = "x" }, function() end)
return { render = function() return pencere.div() end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a stand-in program is told what the page printed, and it is not one of the calls", function()
	local page = test.open({ calls = { hello = function() return {} end } })
	expect(page:logged()):to_equal({
		{ level = "info", text = "started\t1\tnil" },
		{ level = "warn", text = "careful \27[31m" },
	})
	expect(#page:calls()):to_equal(1)
	expect(page:calls()[1].method):to_equal("hello")
end)

test("the program of the app writes it to its log behind view:, controls written out", function()
	local page = test.open()
	page:wait_for(function() return string.find(page:log(), "view: started\t1\tnil", 1, true) ~= nil end)
	expect(page:log()):to_contain("view: warning: careful \\x1b[31m")
	expect(#page:logged()):to_equal(2)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn what_the_program_and_its_page_say_for_the_terminal_is_read_by_the_test() {
    let app = App::template("page-titles");
    app.write(
        "src/program/app.luau",
        r#"local pencere = require("pencere")
pencere.title("job")
pencere.status { state = "working", percent = 40, text = "Copying" }
pencere.serve {
	program = "demo",
	calls = {
		finish = function()
			pencere.status { state = "done", id = "copy" }
			return {}
		end,
	},
}
"#,
    );
    app.write(
        "src/view/page.lua",
        r#"pencere.title("notes.txt")
pencere.status({ state = "blocked", id = "ask", text = "Overwrite?" })
local done = pencere.has("title") and pencere.has("status") and "has" or "has not"
pencere.call("finish", nil, function() done = done .. ", finished" return true end)
return { render = function() return pencere.text(done) end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the program of the app is heard as the terminal hears it", function()
	local page = test.open()
	expect(page):to_say("has, finished")
	page:wait_for(function() return page:status("copy") ~= nil and page:status("ask") ~= nil end)
	expect(page:title()):to_equal("demo · notes.txt")
	expect(page:status()):to_equal({ state = "working", percent = 40, text = "Copying" })
	expect(page:status("ask")):to_equal({ state = "blocked", text = "Overwrite?" })
	expect(page:status("copy")):to_equal({ state = "done" })
	expect(#page:calls()):to_equal(1)
end)

test("stand-in calls keep what the page said", function()
	local page = test.open({ calls = { finish = function() return {} end } })
	expect(page:title()):to_equal("notes.txt")
	expect(page:status("ask")):to_equal({ state = "blocked", id = "ask", text = "Overwrite?" })
	expect(page:status()):to_equal(nil)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

/// A terminal that opens no files is played by a test, and the page that asks has its program open them.
#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_plays_a_terminal_that_opens_no_files() {
    let app = App::template("opens-files");
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.text(if pencere.has("open.file") then "the terminal" else "the program")
	end,
	handle = function(event)
		if event.type == "key" then
			if pencere.has("open.file") then
				pencere.open({ file = "/work/a.txt" })
			else
				pencere.call("edit", { path = "/work/a.txt" })
			end
		end
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

local function open(opens_files)
	return test.open({ calls = { edit = function() return {} end }, opens_files = opens_files })
end

test("a terminal opens the file", function()
	local page = open(nil)
	expect(page):to_say("the terminal")
	page:press("enter")
	expect(page):to_have_opened({ file = "/work/a.txt" })
	expect(#page:calls()):to_equal(0)
end)

test("the program opens it where the terminal does not", function()
	local page = open(false)
	expect(page):to_say("the program")
	page:press("enter")
	expect(#page:opened()):to_equal(0)
	expect(page:calls()[1].method):to_equal("edit")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn what_a_page_leaves_its_program_is_given_back_by_the_library_and_not_asked_of_the_app() {
    let app = App::template("page-leaves");
    app.write(
        "src/view/page.lua",
        r#"local text = "waiting"
pencere.call("pencere.keep", { value = 1 }, function(_, early)
	pencere.call("pencere.kept", nil, function(first)
		pencere.call("pencere.keep", { value = { n = 2 } }, function()
			pencere.call("pencere.kept", nil, function(second)
				text = string.format("early=%s first=%s second=%d", early.code, tostring(first.value), second.value.n)
				return true
			end)
			return true
		end)
		return true
	end)
	return true
end)
return { render = function() return pencere.text(text) end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the program of the app answers the pair itself, with no call of the app's for it", function()
	local page = test.open()
	expect(page):to_say("early=not-read first=nil second=2")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_page_the_templates_make_leaves_its_state_with_the_program_once_and_only_when_it_changes() {
    let app = App::template("page-keeps");
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

local function keeps(page)
	local list = {}
	for _, call in ipairs(page:calls("pencere.keep")) do
		list[#list + 1] = call.params.value
	end
	return list
end

test("it asks for what was left when it opens, and leaves nothing before it has the answer", function()
	local page = test.open()
	expect(page):to_say("Press the button.")
	expect(#page:calls("pencere.kept")):to_equal(1)
	expect(keeps(page)):to_equal({})
	-- What the page leaves with its program's library is not one of the app's calls.
	expect(#page:calls()):to_equal(0)
end)

test("the greeting is left once, as it changes", function()
	local page = test.open()
	local greet = page:get_by_role("button", { name = "Greet" })
	greet:click()
	expect(page):to_say("Hello, pencere!")
	greet:click()
	expect(page):to_say("Hello, pencere!")
	expect(keeps(page)):to_equal({ { greeting = "Hello, pencere!" } })
end)

test("a stand-in program holds what the page leaves, and it is not one of the calls", function()
	local page = test.open({ calls = { hello = function() return { message = "Hi" } end } })
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hi")
	expect(keeps(page)):to_equal({ { greeting = "Hi" } })
	expect(#page:calls()):to_equal(1)
	expect(page:last_call().method):to_equal("hello")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_helper_of_the_templates_leaves_nothing_as_null_and_a_value_that_changes_once_it_stood_still()
{
    let app = App::template("page-keeps-quiet");
    app.write(
        "src/view/page.lua",
        r#"local kept = require("./lib/kept")
local shown = "waiting"
kept.read(function(was, failed)
	shown = "read " .. tostring(was) .. " " .. tostring(failed)
	kept.keep({ n = 0 })
	kept.keep(nil)
	-- What the program holds now, asked for as the page asks: the null replaced the table.
	pencere.call("pencere.kept", nil, function(result)
		shown = shown .. " then " .. tostring(result.value and result.value.n)
		return true
	end)
	kept.keep({ n = 1 }, 0.5)
	kept.keep({ n = 2 }, 0.5)
	kept.keep({ n = 3 }, 0.5)
	return true
end)
return { render = function() return pencere.text(shown) end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("nil is left as null at once, and the value that stands still for the time is left once", function()
	local page = test.open()
	expect(page):to_say("read nil false then nil")
	local first = page:calls("pencere.keep")
	expect(#first):to_equal(2)
	expect(first[1].params.value):to_equal({ n = 0 })
	page:advance(0.4)
	expect(#page:calls("pencere.keep")):to_equal(2)
	page:advance(0.2)
	local keeps = page:calls("pencere.keep")
	expect(#keeps):to_equal(3)
	expect(keeps[3].params.value):to_equal({ n = 3 })
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

/// A page that leaves values by key, to look at what the helper of the templates sends: `a` changes
/// its state and leaves it, `b` leaves it as it is, `q` changes it and leaves it once it has stood
/// still for two seconds, `m` does that and changes the table in place right after, `g` leaves a value
/// whose text is one byte over a million, `l` one of a million bytes and `h` one of a million and a
/// hundred thousand, which the kit's limit on a call would end the page for. It leaves a value as it
/// opens too, before it has been answered what it was left. What it shows is what it read, and how
/// long the value is when that is a long text.
const KEYS_PAGE: &str = r#"local kept = require("./lib/kept")
local keys, state, shown = {}, { n = 0 }, "waiting"
kept.read(function(was, failed)
	if was == nil then
		shown = "nothing"
	elseif type(was) == "table" and was.s then
		shown = "text of " .. #was.s
	else
		shown = pencere.json.encode(was)
	end
	shown = shown .. " failed=" .. tostring(failed)
	if type(was) == "table" and was.n then
		state = was
	end
	return true
end)
kept.keep({ n = 99 })
keys.a = function()
	state = { n = state.n + 1 }
	kept.keep(state)
end
keys.b = function()
	kept.keep(state)
end
keys.q = function()
	state = { n = state.n + 1 }
	kept.keep(state, 2)
end
keys.m = function()
	state = { n = state.n + 1 }
	kept.keep(state, 2)
	state.n = 100
end
keys.g = function()
	kept.keep({ s = string.rep("x", 999993) })
end
keys.l = function()
	kept.keep({ s = string.rep("x", 999992) })
end
keys.h = function()
	kept.keep({ s = string.rep("x", 1100000) })
end
return {
	render = function()
		return pencere.text("read " .. shown .. " n=" .. state.n)
	end,
	handle = function(event)
		if event.type == "key" and keys[event.key] ~= nil then
			keys[event.key]()
			return true
		end
	end,
}
"#;

/// The part of a test file that says what the program heard the page leave: the `n` of each value, or
/// `s` for a long text.
const KEYS_LEFT: &str = r#"local test = require("pencere.test")
local expect = test.expect

local function left(page)
	local list = {}
	for _, call in ipairs(page:calls("pencere.keep")) do
		list[#list + 1] = call.params.value.n or "text"
	end
	return list
end
"#;

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_helper_of_the_templates_leaves_nothing_before_it_was_answered_and_a_value_once() {
    let app = App::template("page-keeps-once");
    app.write("src/view/page.lua", KEYS_PAGE);
    app.write(
        "test/page_test.lua",
        &format!(
            r#"{KEYS_LEFT}
test("nothing is left before the answer to the read, and the same value is left once", function()
	local page = test.open()
	-- The page left a value as it opened: the program was not asked, and nothing was sent.
	expect(page):to_say("read nothing failed=false n=0")
	expect(left(page)):to_equal({{}})
	page:press("b")
	page:press("b")
	expect(left(page)):to_equal({{ 0 }})
	page:press("a")
	page:press("b")
	page:press("b")
	expect(left(page)):to_equal({{ 0, 1 }})
end)

test("what the page was given back is not left again until it changes", function()
	local page = test.open()
	page:press("a")
	page:press("a")
	page:restart()
	expect(page):to_say('read {{"n":2}} failed=false n=2')
	page:press("b")
	expect(left(page)):to_equal({{}})
	page:press("a")
	expect(left(page)):to_equal({{ 3 }})
end)
"#
        ),
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_helper_of_the_templates_leaves_a_value_that_changes_with_every_key_once_it_stood_still_and_as_it_was_given()
 {
    let app = App::template("page-keeps-still");
    app.write("src/view/page.lua", KEYS_PAGE);
    app.write(
        "test/page_test.lua",
        &format!(
            r#"{KEYS_LEFT}
test("a value that comes while another waits takes its place, and the time starts again", function()
	local page = test.open()
	page:press("q")
	page:advance(1.5)
	expect(left(page)):to_equal({{}})
	page:press("q")
	page:advance(1.5)
	expect(left(page)):to_equal({{}})
	page:advance(1.0)
	expect(left(page)):to_equal({{ 2 }})
	page:advance(10)
	expect(left(page)):to_equal({{ 2 }})
	page:restart()
	expect(page):to_say('read {{"n":2}} failed=false n=2')
end)

test("what is left is the value as it was given, and not the table the page changes after", function()
	local page = test.open()
	page:press("m")
	page:advance(3)
	expect(left(page)):to_equal({{ 1 }})
	page:restart()
	expect(page):to_say('read {{"n":1}} failed=false n=1')
end)
"#
        ),
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_helper_of_the_templates_does_not_send_a_value_over_a_million_bytes_and_the_page_goes_on() {
    let app = App::template("page-keeps-long");
    app.write("src/view/page.lua", KEYS_PAGE);
    // Each long value is made and sent in a step of its own: a call into the page is given a quarter
    // of a second, and a machine with much else to do must have all of it for the one value.
    app.write(
        "test/page_test.lua",
        &format!(
            r#"{KEYS_LEFT}
test("a value over the limit is not sent, it is not asked again, and the page lives", function()
	local page = test.open()
	-- One byte over: the call would be within what a page may say, and the program would take it, but
	-- the helper holds a value to a million bytes.
	page:press("g")
	page:advance(5)
	expect(#page:calls("pencere.keep")):to_equal(0)
	page:press("g")
	expect(#page:calls("pencere.keep")):to_equal(0)
	expect(page):to_say("read nothing failed=false n=0")
	-- Another value is sent, and the program holds it.
	page:press("a")
	expect(left(page)):to_equal({{ 1 }})
end)

test("a value that would end the page if it were sent is not sent, and the program keeps the one it has", function()
	local page = test.open()
	page:press("a")
	expect(left(page)):to_equal({{ 1 }})
	-- A call of this length is more than a page may say at once (1 MiB): sent, it ends the page.
	page:press("h")
	expect(#page:calls("pencere.keep")):to_equal(1)
	expect(page):to_say("read nothing failed=false n=1")
	page:restart()
	expect(page):to_say('read {{"n":1}} failed=false n=1')
end)

test("a value of a million bytes is within the limit, and the program holds it", function()
	local page = test.open()
	page:press("l")
	expect(#page:calls("pencere.keep")):to_equal(1)
	page:restart()
	expect(page):to_say("read text of 999992 failed=false")
end)
"#
        ),
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..3"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_helper_of_the_templates_fails_a_page_that_reads_twice_at_the_line_of_the_second_read() {
    let app = App::template("page-reads-twice");
    app.write(
        "src/view/page.lua",
        r#"local kept = require("./lib/kept")
kept.read(function() return true end)
kept.read(function() return true end)
return { render = function() return pencere.text("never") end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the page that asks twice what it was left ends at the second ask", function()
	local ok, why = pcall(test.open)
	expect(ok):to_be(false)
	expect(why):to_contain("page.lua:3:")
	expect(why):to_contain("kept.read asks once")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_starts_the_page_again_on_the_program_that_runs_on_and_the_page_is_given_back_what_it_left()
 {
    let app = App::template("page-restarts");
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the page the terminal starts again is as the person left it", function()
	local page = test.open()
	expect(page):to_say("Press the button.")
	page:restart()
	expect(page):to_say("Press the button.")
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hello, pencere!")
	page:restart()
	expect(page):to_say("Hello, pencere!")
	page:restart_after_failure()
	expect(page):to_say("Hello, pencere!")
	-- The page is a new one: it asked for what was left, and the program was asked by it.
	expect(#page:calls("pencere.kept")):to_equal(1)
end)

test("a stand-in program holds what the page left, as the library of a program does", function()
	local page = test.open({ calls = { hello = function() return { message = "Hi" } end } })
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hi")
	page:restart()
	expect(page):to_say("Hi")
	expect(#page:calls()):to_equal(0)
	page:restart_after_failure()
	expect(page):to_say("Hi")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_page_shown_again_after_a_failure_is_told_so_by_the_program_and_the_next_page_is_not() {
    let app = App::template("page-restarts-failed");
    app.write(
        "src/view/page.lua",
        r#"local kept = require("./lib/kept")
local shown = "waiting"
kept.read(function(was, failed)
	shown = "failed=" .. tostring(failed)
	return true
end)
return { render = function() return pencere.text(shown) end }
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the program tells the page it is shown again after a failure, once", function()
	local page = test.open()
	expect(page):to_say("failed=false")
	page:restart()
	expect(page):to_say("failed=false")
	page:restart_after_failure()
	expect(page):to_say("failed=true")
	page:restart()
	expect(page):to_say("failed=false")
end)

test("a stand-in program says it too", function()
	local page = test.open({ calls = {} })
	expect(page):to_say("failed=false")
	page:restart_after_failure()
	expect(page):to_say("failed=true")
	page:restart()
	expect(page):to_say("failed=false")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_drives_the_fingers_of_a_trackpad_and_the_side_buttons_of_a_mouse() {
    let app = App::template("trackpad");
    app.write(
        "src/view/page.lua",
        r#"local said = {}
local function mods(m)
	return (m.command and "M" or "") .. (m.shift and "S" or "")
end
return {
	render = function()
		return pencere.div():size_full():child(pencere.div():id("target"):w(100):h(100)):child(pencere.text(table.concat(said, "|")))
	end,
	handle = function(e)
		local t = e.type
		if t == "magnify" then
			said[#said + 1] = string.format("magnify %g %s %s", e.by, e.phase, mods(e.mods))
		elseif t == "smart_magnify" then
			said[#said + 1] = "smart"
		elseif t == "rotate" then
			said[#said + 1] = string.format("rotate %g %s", e.degrees, e.phase)
		elseif t == "swipe" then
			said[#said + 1] = string.format("swipe %d %d", e.dx, e.dy)
		elseif t == "pressure" then
			said[#said + 1] = string.format("pressure %d %g", e.stage, e.pressure)
		elseif t == "extra_press" or t == "extra_release" then
			said[#said + 1] = string.format("%s %d %s", t, e.button, mods(e.mods))
		elseif t == "wheel" then
			said[#said + 1] = string.format("wheel %g %s %s", e.dy, e.phase, tostring(e.precise))
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the fingers and the side buttons are the page's, with the modifiers held", function()
	local page = test.open()
	local target = page:get_by_id("target")
	page:hold("cmd")
	target:pinch(0.5)
	page:release()
	target:smart_magnify()
	target:rotate(15)
	page:swipe(-3, 0)
	target:force(2, 0.5)
	page:hold("cmd")
	target:click_extra(4)
	page:release()
	page:trackpad_at(50, 50, 0, 30, "move")
	local said = table.concat(page:words(), " ")
	expect(said):to_contain("magnify 0 begin M|magnify 0.5 move M|magnify 0 end M|smart|rotate 0 begin|rotate 15 move|rotate 0 end|swipe -1 0|pressure 2 0.5|extra_press 4 M|extra_release 4 M|wheel 30 move true")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_pinches_a_box_that_zooms_and_asks_how_far_it_went() {
    let app = App::template("trackpad");
    app.write(
        "src/view/page.lua",
        r#"local said = {}
return {
	render = function()
		local pane = pencere.div():id("pane"):size(200, 100):scroll():zoom({ max = 3 })
		for n = 1, 20 do pane:child(pencere.div():h(20):no_shrink():child(pencere.text("row " .. n))) end
		return pencere.div():size_full():child(pane):child(pencere.div():id("plain"):size(200, 100):scroll():child(pencere.div():h(400):no_shrink())):child(pencere.text(table.concat(said, "|")))
	end,
	handle = function(e)
		if e.type == "magnify" then
			said[#said + 1] = "magnify"
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a box that zooms is zoomed by the fingers, the double tap and the wheel with the command key", function()
	local page = test.open()
	local pane = page:get_by_id("pane")
	expect(pane:zoom_of()):to_equal(1)
	pane:pinch(0.5)
	expect(pane:zoom_of()):to_be_close_to(1.5, 3)
	-- The range the page gave is the end of it.
	pane:pinch(5)
	expect(pane:zoom_of()):to_be_close_to(3, 3)
	-- The double tap goes over a moment, which the clock is moved through.
	pane:smart_magnify()
	page:idle()
	expect(pane:zoom_of()):to_be_close_to(1, 3)
	page:hold("cmd")
	pane:wheel(0, -50)
	page:release()
	expect(pane:zoom_of()):to_be_close_to(math.exp(0.4), 3)
	-- What no box zooms is the page's.
	local plain = page:get_by_id("plain")
	expect(plain:zoom_of()):to_equal(1)
	plain:pinch(0.5)
	expect(plain:zoom_of()):to_equal(1)
	expect(table.concat(page:words(), " ")):to_contain("magnify")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_page_that_spins_is_idle_when_what_ends_has_ended() {
    let app = App::template("trackpad");
    app.write(
        "src/view/page.lua",
        r#"local on = false
return {
	render = function()
		return pencere.div():size_full()
			:child(pencere.canvas({ pencere.path():move_to(10, 0):line_to(10, 5):stroke(1, "accent") })
				:size(20, 20):motion({ spin = 1 }))
			:child(pencere.div():id("chip"):size(100, 40):w(on and 160 or 100):motion({ seconds = 0.5, size = true }))
	end,
	handle = function(e)
		if e.type == "key" then on = not on end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a spin does not keep the page from being idle, and a change that ends is waited for", function()
	local page = test.open()
	local chip = page:get_by_id("chip")
	-- What never stops is not waited for.
	page:idle()
	page:press("a")
	page:idle()
	expect(chip:bounds().w):to_equal(160)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_drops_an_address_on_an_element_and_the_page_is_told_where_it_fell() {
    let app = App::template("links");
    app.write(
        "src/view/page.lua",
        r#"local heard = "nothing"
return {
	render = function()
		return pencere.div():size_full():row()
			:child(pencere.div():id("target"):size(100, 50))
			:child(pencere.text(heard))
	end,
	handle = function(e)
		if e.type == "link_dropped" then
			heard = "link " .. e.url
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("an address dropped on an element is the page's link_dropped", function()
	local page = test.open()
	page:get_by_id("target"):drop_link("https://example.com/a?b=c")
	expect(table.concat(page:words(), " ")):to_contain("link https://example.com/a?b=c")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_reads_what_the_page_asked_the_trackpad_to_do() {
    let app = App::template("haptics");
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():size_full():child(pencere.text("press a key"))
	end,
	handle = function(e)
		if e.type == "key" and e.key == "a" then
			pencere.haptic("snap")
			return false
		elseif e.type == "key" and e.key == "b" then
			pencere.haptic({ events = { { at = 0.1, seconds = 0.2, intensity = 0.3, intensity_end = 0.9 } } })
			return false
		elseif e.type == "key" and e.key == "c" then
			pencere.haptic(false)
			return false
		elseif e.type == "key" and e.key == "d" then
			pencere.haptic({ name = "thud", intensity = 0.5 })
			return false
		end
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a test reads the vibrations the page asked for, in order", function()
	local page = test.open()
	expect(#page:haptics()):to_equal(0)
	page:press("a")
	page:press("b")
	page:press("c")
	local asked = page:haptics()
	expect(#asked):to_equal(3)
	-- A ready pattern is the pattern the kit gives it, one event of a tap's kind, as strong as it
	-- was made.
	expect(asked[1][1].seconds):to_equal(0)
	expect(asked[1][1].intensity):to_be_close_to(0.3, 3)
	expect(asked[1][1].sharpness):to_equal(1)
	-- A pattern of the page's own, with what it did not say as the default.
	expect(#asked[2]):to_equal(1)
	expect(asked[2][1].at):to_be_close_to(0.1, 3)
	expect(asked[2][1].intensity_end):to_be_close_to(0.9, 3)
	expect(asked[2][1].sharpness_end):to_equal(0.5)
	-- The end of what was playing.
	expect(asked[3]):to_equal(false)
	-- A ready pattern with its strongest moment said: that moment is where it was said and the rest
	-- is in proportion.
	page:press("d")
	local thud = page:haptics()[4]
	expect(thud[1].intensity):to_be_close_to(0.5, 3)
	expect(thud[2].intensity):to_be_close_to(0.35, 3)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_reads_what_the_page_asked_of_its_sounds() {
    let app = App::template("sounds");
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():size_full():child(pencere.text("press a key"))
	end,
	handle = function(e)
		if e.type == "key" and e.key == "a" then
			pencere.sound("success")
			return false
		elseif e.type == "key" and e.key == "b" then
			pencere.sound({ { name = "tap", volume = 0.5, pitch = 2 }, false, "snap" })
			return false
		elseif e.type == "key" and e.key == "c" then
			pencere.sound("nope")
			return true
		end
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a test reads the sounds the page asked for, in order", function()
	local page = test.open()
	expect(#page:sounds()):to_equal(0)
	page:press("a")
	page:press("b")
	local asked = page:sounds()
	expect(#asked):to_equal(4)
	-- One of the kit's own, as the host was given it: by its name, with its samples.
	expect(asked[1].name):to_equal("success")
	expect(asked[1].volume):to_equal(1)
	expect(asked[1].pitch):to_equal(1)
	expect(asked[1].seconds > 0.5 and asked[1].seconds < 1):to_be(true)
	expect(asked[1].channels >= 1):to_be(true)
	expect(asked[1].peak > 0.1 and asked[1].peak < 1):to_be(true)
	-- What the page said of how loud and how fast, and the samples at that pitch.
	expect(asked[2].name):to_equal("tap")
	expect(asked[2].volume):to_equal(0.5)
	expect(asked[2].pitch):to_equal(2)
	expect(asked[2].seconds < 0.1):to_be(true)
	-- The end of every sound, where it was said.
	expect(asked[3]):to_equal(false)
	expect(asked[4].name):to_equal("snap")
	-- A name the kit has no sound for is told to the page's author, and asks nothing.
	page:press("c")
	expect(#page:sounds()):to_equal(4)
	expect(#page:diagnostics()):to_equal(1)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_drags_an_element_that_carries_out_of_the_view_and_ends_the_systems_drag() {
    let app = App::template("trackpad");
    app.write(
        "src/view/page.lua",
        r#"local heard = "nothing"
local releases = 0
return {
	render = function()
		return pencere.div():size_full():row()
			:child(pencere.div():id("card"):size(100, 50):carry({ path = "/tmp/a b.txt", url = "https://example.com/a" }))
			:child(pencere.div():id("plain"):size(100, 50))
			:child(pencere.text(heard))
	end,
	handle = function(e)
		if e.type == "carried" then
			heard = "carried " .. tostring(e.done)
		elseif e.type == "release" then
			releases = releases + 1
			heard = "released " .. releases
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("an element that carries is handed to the system by a drag out of the view", function()
	local page = test.open()
	page:get_by_id("plain"):drag_out(300, 200)
	expect(#page:carries()):to_equal(0)
	expect(table.concat(page:words(), " ")):to_contain("released 1")
	page:get_by_id("card"):drag_out(300, 200)
	local carries = page:carries()
	expect(#carries):to_equal(1)
	expect(carries[1].path):to_equal("/tmp/a b.txt")
	expect(carries[1].text):to_be_nil()
	expect(carries[1].url):to_equal("https://example.com/a")
	expect(carries[1].rect.w):to_equal(100)
	-- The page hears nothing of the pointer while the system carries: no release of this drag.
	expect(table.concat(page:words(), " ")):to_contain("released 1")
	page:finish_carry(true)
	expect(table.concat(page:words(), " ")):to_contain("carried true")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_lets_a_drag_out_of_the_view_go_on_an_application_that_takes_files_and_the_program_writes_them()
 {
    let app = App::template("deliver");
    app.write(
        "src/program/app.luau",
        r#"local pencere = require("pencere")
pencere.serve({
	calls = {
		-- The file of the name the page gave, from the folder the program runs in.
		deliver = function(params)
			return { size = pencere.files.send(params.handle, params.name) }
		end,
	},
})
"#,
    );
    app.write(
        "src/view/page.lua",
        r#"local heard = {}
-- What the page was told it may write, by the number of the file, and kept on after it was given up.
local held = {}
local function say(words)
	table.insert(heard, words)
end
return {
	render = function()
		local page = pencere.div():size_full():col()
			:child(pencere.div():id("card"):size(100, 50):carry({
				path = "/tmp/a.txt",
				files = {
					{ name = "a.txt", size = 5, type = "text/plain" },
					{ name = "b.bin", size = 3 },
				},
			}))
			:child(pencere.div():id("again"):size(100, 20))
		for _, words in ipairs(heard) do
			page:child(pencere.text(words))
		end
		return page
	end,
	handle = function(e)
		if e.type == "carried" then
			say("carried " .. tostring(e.done))
		elseif e.type == "delivering" then
			if e.handle then
				held[e.index] = { handle = e.handle, name = e.name }
				say("delivering " .. e.index .. " " .. e.name)
				pencere.call("deliver", { handle = e.handle, name = e.name }, function(result, err)
					say(err and ("failed " .. e.index .. " " .. tostring(err.code)) or ("sent " .. e.index .. " " .. result.size))
					return true
				end)
			else
				say("given up " .. e.index)
			end
		elseif e.type == "press" and held[1] then
			-- Sends once more by the first file's handle, whatever became of it.
			pencere.call("deliver", held[1], function(result, err)
				say(err and ("failed again " .. tostring(err.code)) or ("sent again " .. result.size))
				return true
			end)
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect
local pencere = require("pencere")

-- A program that runs in a folder with the files of the names the page says.
local function open()
	local from = test.temp_dir()
	pencere.fs.write(pencere.path.join(from, "a.txt"), "hello")
	pencere.fs.write(pencere.path.join(from, "b.bin"), "\0\1\2")
	return test.open({ cwd = from }), from
end

local function names(dir)
	local found = {}
	for _, entry in ipairs(pencere.fs.list(dir)) do
		table.insert(found, entry.name)
	end
	table.sort(found)
	return found
end

test("the application asks for the files, which the program writes where the host made places", function()
	local page, from = open()
	local into = test.temp_dir()
	page:get_by_id("card"):drag_out(300, 200)
	local carries = page:carries()
	expect(carries[1].path):to_equal("/tmp/a.txt")
	expect(carries[1].files):to_equal({
		{ name = "a.txt", size = 5, type = "text/plain" },
		{ name = "b.bin", size = 3 },
	})
	page:finish_carry(true)
	expect(page):to_say("carried true")
	-- Each file is asked for on its own, the second first.
	local second = page:deliver(2, into)
	local first = page:deliver(1, into)
	expect(first.name):to_equal("a.txt")
	expect(first.path):to_equal(pencere.path.join(into, "a.txt"))
	expect(second.path):to_equal(pencere.path.join(into, "b.bin"))
	expect(first.handle ~= second.handle):to_be(true)
	expect(page):to_say("sent 1 5")
	expect(page):to_say("sent 2 3")
	expect(pencere.fs.read(first.path)):to_equal("hello")
	expect(pencere.fs.read(second.path)):to_equal("\0\1\2")
	-- Nothing but the files, and the files that were dragged are where they were.
	expect(names(into)):to_equal({ "a.txt", "b.bin" })
	expect(pencere.fs.read(pencere.path.join(from, "a.txt"))):to_equal("hello")
	expect(names(from)):to_equal({ "a.txt", "b.bin" })
end)

test("a file given up is told the page without a handle, and what the program sends by a spent handle is refused", function()
	local page = open()
	local into = test.temp_dir()
	page:get_by_id("card"):drag_out(300, 200)
	page:finish_carry(true)
	local first = page:deliver(1, into)
	expect(page):to_say("sent 1 5")
	-- Given up before the program sent the second: no handle, and nothing of it is written.
	page:give_up_delivery(2)
	expect(page):to_say("given up 2")
	expect(names(into)):to_equal({ "a.txt" })
	-- What the person gave up before it was whole leaves no part: the program sends again by the handle
	-- it was given for the first, which is spent with its file.
	page:get_by_id("again"):click()
	expect(page):to_say("failed again")
	expect(pencere.fs.read(first.path)):to_equal("hello")
	expect(names(into)):to_equal({ "a.txt" })
end)

test("a file or a drag that is not there is the test's mistake", function()
	local page = open()
	local into = test.temp_dir()
	page:get_by_id("card"):drag_out(300, 200)
	local ok, why = pcall(function() page:deliver(3, into) end)
	expect(ok):to_be(false)
	expect(why):to_contain("no drag out of the view")
	local ok2, why2 = pcall(function() page:deliver(0, into) end)
	expect(ok2):to_be(false)
	expect(why2):to_contain("counted from 1")
	-- A number that is not one is not a place in a count: the test's mistake, not a panic.
	local nan = 0 / 0
	for _, ask in ipairs({
		function() page:deliver(nan, into) end,
		function() page:deliver(1, into, nan) end,
		function() page:give_up_delivery(nan) end,
		function() page:give_up_delivery(1, nan) end,
	}) do
		local ok3, why3 = pcall(ask)
		expect(ok3):to_be(false)
		expect(tostring(why3)):to_contain("counted from 1")
	end
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_plays_a_pane_that_asks_where_a_carried_file_is_and_one_that_is_given_what_another_lent() {
    let app = App::template("deliver");
    app.write(
        "src/view/page.lua",
        r#"local heard = {}
local function say(words)
	table.insert(heard, words)
end
return {
	render = function()
		local page = pencere.div():size_full():col()
			:child(pencere.div():id("card"):size(100, 50):carry({
				text = "a.txt",
				lends = true,
				files = { { name = "a.txt", size = 5, type = "text/plain" } },
			}))
			:child(pencere.div():id("here"):drop_target("here"):size(100, 50))
		for _, words in ipairs(heard) do
			page:child(pencere.text(words))
		end
		return page
	end,
	handle = function(e)
		if e.type == "lending" then
			say("lending " .. e.index .. " " .. e.handle .. " " .. tostring(e.entry and e.entry.name))
		elseif e.type == "files" then
			local file = e.files[1]
			say("files " .. e.source .. " " .. tostring(e.move) .. " " .. file.name .. " " .. tostring(file.path) .. " " .. tostring(file.mark))
		elseif e.type == "key" and e.mods.command and e.key == "v" then
			pencere.paste_files({ move = true })
			return false
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a pane asks where a file is, and another is given what was lent", function()
	local page = test.open()
	page:get_by_id("card"):drag_out(300, 200)
	expect(page:carries()[1].lends):to_be(true)
	page:finish_carry(true)
	local handle = page:lend(1)
	expect(#handle):to_equal(32)
	expect(page):to_say("lending 1 " .. handle .. " a.txt")
	page:get_by_id("here"):give_pane_files({ { name = "a.txt", path = "/tmp/a.txt", mark = "1:2:f", token = string.rep("a", 32) } }, { move = true })
	expect(page):to_say("files pane true a.txt /tmp/a.txt 1:2:f")
	page:get_by_id("here"):give_pane_files({ { name = "a.txt" } })
	expect(page):to_say("files pane false a.txt nil nil")
	page:press("cmd+v")
	expect(page:panel()):to_equal({ kind = "paste", move = true })
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_lists_the_files_a_page_copied_and_plays_a_pane_that_asks_where_one_is() {
    let app = App::template("deliver");
    app.write(
        "src/view/page.lua",
        r#"local heard = {}
local function say(words)
	table.insert(heard, words)
end
return {
	render = function()
		local page = pencere.div():size_full():col()
		for _, words in ipairs(heard) do
			page:child(pencere.text(words))
		end
		return page
	end,
	handle = function(e)
		if e.type == "lending" then
			say("lending " .. e.carry .. " " .. e.index .. " " .. e.handle .. " " .. tostring(e.entry and e.entry.name))
		elseif e.type == "key" and e.mods.command and (e.key == "c" or e.key == "x") then
			pencere.copy({ files = { { name = "a.txt", size = 5, type = "text/plain" }, { name = "d", size = 0, folder = true } }, id = "clip", cut = e.key == "x" })
			return false
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("what the page copied is listed and a pane asks where its files are", function()
	local page = test.open()
	expect(#page:copies()):to_equal(0)
	page:press("cmd+c")
	page:press("cmd+x")
	local copies = page:copies()
	expect(#copies):to_equal(2)
	expect(copies[1].cut):to_be(false)
	expect(copies[2].cut):to_be(true)
	expect(copies[1].files):to_equal({ { name = "a.txt", size = 5, type = "text/plain" }, { name = "d", size = 0, folder = true } })
	local handle = page:lend_copy(1, 1)
	expect(#handle):to_equal(32)
	expect(page):to_say("lending clip 1 " .. handle .. " a.txt")
	local other = page:lend_copy(2)
	expect(#other):to_equal(32)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_lets_a_folder_the_page_carries_be_written_by_the_program_as_a_tree_in_the_place_the_host_made()
 {
    let app = App::template("deliver");
    app.write(
        "src/program/app.luau",
        r#"local pencere = require("pencere")
pencere.serve({
	calls = {
		-- The folder of the name the page gave, from the folder the program runs in.
		deliver_folder = function(params)
			return pencere.files.send_folder(params.handle, params.name)
		end,
	},
})
"#,
    );
    app.write(
        "src/view/page.lua",
        r#"local heard = {}
-- The last folder the program was told to write, and the one it is kept from writing till a press.
local sent, held
local function say(words)
	table.insert(heard, words)
end
return {
	render = function()
		local page = pencere.div():size_full():col()
			:child(pencere.div():id("card"):size(100, 50):carry({
				text = "photos",
				files = { { name = "photos", folder = true }, { name = "later", folder = true } },
			}))
			:child(pencere.div():id("again"):size(100, 20))
		for _, words in ipairs(heard) do
			page:child(pencere.text(words))
		end
		return page
	end,
	handle = function(e)
		if e.type == "delivering" then
			if e.handle then
				local asked = { handle = e.handle, name = e.entry.name }
				say("delivering " .. e.name .. " " .. tostring(e.entry.folder))
				if e.entry.name == "later" then
					held = asked
					return true
				end
				sent = asked
				pencere.call("deliver_folder", asked, function(result, err)
					if err then
						say("failed " .. tostring(err.code))
					else
						say("sent " .. result.files .. " files " .. result.folders .. " folders " .. result.links .. " links " .. result.bytes .. " bytes " .. #result.left_out .. " left out")
					end
					return true
				end)
			else
				say("given up")
			end
		elseif e.type == "press" and (held or sent) then
			-- Sends by the handle, whatever became of the folder.
			pencere.call("deliver_folder", held or sent, function(result, err)
				say(err and ("failed again " .. tostring(err.code)) or "sent again")
				return true
			end)
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect
local pencere = require("pencere")

local function names(dir)
	local found = {}
	for _, entry in ipairs(pencere.fs.list(dir, { hidden = true })) do
		table.insert(found, entry.name)
	end
	table.sort(found)
	return found
end

-- A program that runs in a folder with the tree the page says it carries.
local function open()
	local from = test.temp_dir()
	local photos = pencere.path.join(from, "photos")
	pencere.fs.mkdir(pencere.path.join(from, "later", "sub"))
	pencere.fs.write(pencere.path.join(from, "later", "sub", "c.txt"), "later")
	pencere.fs.mkdir(pencere.path.join(photos, "sub"))
	pencere.fs.mkdir(pencere.path.join(photos, "empty"))
	pencere.fs.write(pencere.path.join(photos, "a.txt"), "hello")
	pencere.fs.write(pencere.path.join(photos, "sub", "b.bin"), "\0\1\2")
	pencere.fs.symlink("a.txt", pencere.path.join(photos, "link"))
	return test.open({ cwd = from }), from
end

test("the page says a folder and the program writes its tree where the host made the place of a folder", function()
	local page, from = open()
	local into = test.temp_dir()
	page:get_by_id("card"):drag_out(300, 200)
	expect(page:carries()[1].files):to_equal({
		{ name = "photos", size = 0, folder = true },
		{ name = "later", size = 0, folder = true },
	})
	page:finish_carry(true)
	local made = page:deliver(1, into)
	expect(made.folder):to_be(true)
	expect(made.name):to_equal("photos")
	expect(made.path):to_equal(pencere.path.join(into, "photos"))
	expect(page):to_say("delivering photos true")
	expect(page):to_say("sent 2 files 2 folders 1 links 8 bytes 0 left out")
	-- The tree, with no part left beside it, and the folder it came from where it was.
	expect(names(into)):to_equal({ "photos" })
	expect(names(made.path)):to_equal({ "a.txt", "empty", "link", "sub" })
	expect(pencere.fs.read(pencere.path.join(made.path, "a.txt"))):to_equal("hello")
	expect(pencere.fs.read(pencere.path.join(made.path, "sub", "b.bin"))):to_equal("\0\1\2")
	expect(pencere.fs.stat(pencere.path.join(made.path, "empty")).kind):to_equal("dir")
	expect(pencere.fs.readlink(pencere.path.join(made.path, "link"))):to_equal("a.txt")
	expect(names(pencere.path.join(from, "photos"))):to_equal({ "a.txt", "empty", "link", "sub" })
	-- The host replaces no folder: a second one has another name, and the first is as it was.
	local second = page:deliver(1, into)
	expect(second.name):to_equal("photos 2")
	expect(names(into)):to_equal({ "photos", "photos 2" })
	-- What the program sends by a spent handle is refused.
	page:get_by_id("again"):click()
	expect(page):to_say("failed again handle")
end)

test("a folder given up is told the page without a handle, leaves nothing, and what the program sends after is refused", function()
	local page = open()
	local into = test.temp_dir()
	page:get_by_id("card"):drag_out(300, 200)
	page:finish_carry(true)
	page:deliver(2, into)
	expect(page):to_say("delivering later true")
	page:give_up_delivery(2)
	expect(page):to_say("given up")
	page:get_by_id("again"):click()
	expect(page):to_say("failed again handle")
	-- Neither the folder nor what was built beside it is there.
	expect(names(into)):to_equal({})
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_lets_the_person_give_a_real_folder_that_the_program_receives_by_listing_it_and_reading_its_files()
 {
    let app = App::template("deliver");
    app.write(
        "src/program/app.luau",
        r#"local pencere = require("pencere")
pencere.serve({
	calls = {
		-- The folder the person gave, built under its name in the folder the program runs in.
		take_folder = function(params)
			local got = pencere.files.receive_folder(params.handle, params.name)
			pencere.files.forget(params.handle)
			return got
		end,
	},
})
"#,
    );
    app.write(
        "src/view/page.lua",
        r#"local heard = {}
local function say(words)
	table.insert(heard, words)
end
return {
	render = function()
		local page = pencere.div():size_full():col()
			:child(pencere.div():id("zone"):size(100, 50))
		for _, words in ipairs(heard) do
			page:child(pencere.text(words))
		end
		return page
	end,
	handle = function(e)
		if e.type == "files" then
			for _, file in ipairs(e.files) do
				say("given " .. file.kind .. " " .. file.name .. " " .. tostring(file.handle ~= nil))
				if file.kind == "folder" and file.handle then
					pencere.call("take_folder", { handle = file.handle, name = file.name }, function(result, err)
						if err then
							say("failed " .. tostring(err.code))
						else
							say("received " .. result.files .. " files " .. result.folders .. " folders " .. result.links .. " links " .. result.bytes .. " bytes " .. #result.left_out .. " left out")
						end
						return true
					end)
				end
			end
		end
		return true
	end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect
local pencere = require("pencere")

local function names(dir)
	local found = {}
	for _, entry in ipairs(pencere.fs.list(dir, { hidden = true })) do
		table.insert(found, entry.name)
	end
	table.sort(found)
	return found
end

test("the person gives a folder of the disk, and the program builds the tree under its name as it is", function()
	local from = test.temp_dir()
	local photos = pencere.path.join(from, "photos")
	pencere.fs.mkdir(pencere.path.join(photos, "sub"))
	pencere.fs.mkdir(pencere.path.join(photos, "empty"))
	pencere.fs.mkdir(pencere.path.join(photos, ".git"))
	pencere.fs.write(pencere.path.join(photos, "a.txt"), "hello")
	pencere.fs.write(pencere.path.join(photos, "sub", "b.bin"), "\0\1\2")
	pencere.fs.write(pencere.path.join(photos, ".git", "config"), "[core]")
	pencere.fs.symlink("a.txt", pencere.path.join(photos, "link"))
	pencere.fs.symlink("/nowhere/at/all", pencere.path.join(photos, "broken"))
	local into = test.temp_dir()
	local page = test.open({ cwd = into })
	local handle = page:get_by_id("zone"):give_folder(photos)
	expect(#handle):to_be(32)
	expect(page):to_say("given folder photos true")
	expect(page):to_say("received 3 files 3 folders 2 links 14 bytes 0 left out")
	local got = pencere.path.join(into, "photos")
	expect(names(into)):to_equal({ "photos" })
	expect(names(got)):to_equal({ ".git", "a.txt", "broken", "empty", "link", "sub" })
	expect(pencere.fs.read(pencere.path.join(got, "sub", "b.bin"))):to_equal("\0\1\2")
	expect(pencere.fs.read(pencere.path.join(got, ".git", "config"))):to_equal("[core]")
	expect(pencere.fs.stat(pencere.path.join(got, "empty")).kind):to_equal("dir")
	expect(pencere.fs.readlink(pencere.path.join(got, "link"))):to_equal("a.txt")
	expect(pencere.fs.readlink(pencere.path.join(got, "broken"))):to_equal("/nowhere/at/all")
	-- The source is as it was, and a name that is taken is no place to receive into: nothing is written.
	expect(names(photos)):to_equal({ ".git", "a.txt", "broken", "empty", "link", "sub" })
	page:get_by_id("zone"):give_folder(photos)
	expect(page):to_say("failed exists")
	expect(names(into)):to_equal({ "photos" })
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_app_runs_in_its_own_environment_and_the_process_of_the_test_is_never_touched() {
    let app = App::template("world");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    app.write(
        "src/program/app.lua",
        &format!(
            "local pencere = require(\"pencere\")\n\
print(pencere.env.get(\"FROM_TEST\"), pencere.os.home(), pencere.fs.cwd(), table.concat(pencere.args, \",\"), pencere.io.is_terminal(\"stdin\"))\n{}",
            PROGRAM.replace("{{name}}", "demo").replace("local pencere = require(\"pencere\")\n", "")
        ),
    );
    app.write(
        "test/world_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect
local pencere = require("pencere")

test("the program finds what the test gave it, and the test's own process is as it was", function()
	local dir = test.temp_dir()
	local page = test.open({ env = { FROM_TEST = "layered", HOME = dir }, args = { "--flag", "x" }, cwd = dir })
	expect(page:log()):to_contain("layered\t" .. dir .. "\t" .. dir .. "\t--flag,x\tfalse")
	expect(pencere.env.get("FROM_TEST")):to_be_nil()
	expect(pencere.fs.cwd() ~= dir):to_be(true)
end)

test("two apps in one process do not see one another", function()
	local first = test.open({ env = { FROM_TEST = "one" } })
	local second = test.open({ env = { FROM_TEST = "two" } })
	expect(first:log()):to_contain("one\t")
	expect(first:log()).never:to_contain("two\t")
	expect(second:log()):to_contain("two\t")
	first:get_by_role("button", { name = "Greet" }):click()
	expect(first):to_say("Hello, pencere!")
	expect(second).never:to_say("Hello, pencere!")
end)

test("the program ends with its page: no program of an earlier test is left to answer", function()
	local page = test.open()
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hello, pencere!")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..3"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_program_of_the_app_is_told_the_terminal_the_test_plays_and_a_test_may_play_another() {
    let app = App::template("host-is-told");
    app.write(
        "src/program/app.lua",
        r#"local pencere = require("pencere")
pencere.serve {
	on_host = function(host) print("host", host.name, host.version) end,
}
"#,
    );
    app.write(
        "test/page_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the program is told a name that no terminal has, so that one that looks at the name sees it", function()
	local page = test.open()
	page:wait_for(function() return string.find(page:log(), "host\tpencere-test\t", 1, true) ~= nil end)
	expect(page:log()).never:to_contain("bateri")
end)

test("a test plays another terminal, name and version", function()
	local page = test.open({ host = { name = "bateri", version = "9.9" } })
	page:wait_for(function() return string.find(page:log(), "host\tbateri\t9.9", 1, true) ~= nil end)
end)

test("a host is a name and a version", function()
	local ok, why = pcall(test.open, { host = { name = "bateri" } })
	expect(ok):to_equal(false)
	expect(why):to_contain("host is { name =")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_program_that_lends_the_terminal_is_given_it_back_by_the_test_and_shows_its_page_again() {
    let app = App::template("lending");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    app.write(
        "src/view/page.lua",
        &PAGE
            .replace("{{name}}", "demo")
            .replace("\"hello\"", "\"edit\"")
            .replace("b.text(\"Greet\")", "b.text(\"Edit\")"),
    );
    app.write(
        "src/program/app.lua",
        r#"local pencere = require("pencere")
pencere.serve {
	calls = {
		edit = function()
			local ended = pencere.handoff { "vim", "notes.txt" }
			print("the editor ended", ended.code)
			return { message = "edited" }
		end,
	},
	topics = { clock = function() end },
}
"#,
    );
    app.write(
        "test/lending_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the terminal is lent to the editor and given back", function()
	local page = test.open()
	local ok, err = pcall(function()
		page:get_by_role("button", { name = "Edit" }):click()
	end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("lent the terminal to `vim`")
	expect(page:lent()):to_equal({ program = "vim", args = { "notes.txt" } })
	page:give_back(3)
	page:reopen()
	page:wait_for(function()
		return string.find(page:log(), "the editor ended\t3", 1, true) ~= nil
	end)
	expect(page:lent()):to_be_nil()
	expect(page):to_say("Press the button.")
end)

test("a page opened with a program on a pty is not reopened for it", function()
	local page = test.open({ calls = {} })
	page:reopen()
	expect(page):to_say("Press the button.")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_program_that_closes_its_view_goes_on_after_its_serve_as_it_does_under_a_terminal() {
    let app = App::template("closing");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    app.write(
        "src/view/page.lua",
        &PAGE
            .replace("{{name}}", "demo")
            .replace("\"hello\"", "\"leave\"")
            .replace("b.text(\"Greet\")", "b.text(\"Leave\")"),
    );
    app.write(
        "src/program/app.lua",
        r#"local pencere = require("pencere")
local outcome = pencere.serve {
	calls = {
		leave = function()
			pencere.close_view()
			return { message = "bye" }
		end,
	},
	topics = { clock = function() end },
}
-- What a program does after its view is closed takes the time it takes: the test is not to depend on
-- it being quicker than the test's next step.
pencere.time.sleep(0.4)
print("serve ended", outcome.ended)
"#,
    );
    app.write(
        "test/closing_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the program closes its view and goes on", function()
	local page = test.open()
	pcall(function() page:get_by_role("button", { name = "Leave" }):click() end)
	page:wait_for(function() return string.find(page:log(), "serve ended\tprogram", 1, true) ~= nil end)
	expect(page:closed() or true):to_be(true)
end)

test("a wait for what never comes says the view is over", function()
	local page = test.open({ within = 0.3 })
	pcall(function() page:get_by_role("button", { name = "Leave" }):click() end)
	local ok, err = pcall(function() page:wait_for(function() return false end) end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("its view is over: the program closed its view")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

/// The Rust example, built by Cargo into a directory of its own (so that this test run and the
/// build the stand-in terminal's tests do take no lock from one another).
fn containers_rust() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let target = root.join("target/pencere-test-examples");
            let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
                .args([
                    "build",
                    "--quiet",
                    "--offline",
                    "-p",
                    "containers-rust",
                    "--target-dir",
                ])
                .arg(&target)
                .current_dir(&root)
                .status()
                .expect("cargo runs");
            assert!(status.success(), "containers-rust builds");
            target.join("debug/containers-rust")
        })
        .clone()
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter, and builds the Rust example"]
fn a_program_in_rust_on_a_pty_is_driven_as_the_one_in_lua_is() {
    let binary = containers_rust();
    let app = App::new(
        "pty",
        &[(
            "test/rust_test.lua",
            r#"local test = require("pencere.test")
local expect = test.expect
local pencere = require("pencere")

test("the Rust example's page, with its program on a pty", function()
	local page = test.open({
		command = { pencere.env.get("CONTAINERS_RUST") },
		size = { 900, 500 },
	})
	expect(page):to_say("Containers")
	expect(page):to_say("shop")
	page:press("down")
	page:get_by_text("Pull"):click()
	expect(page:get_by_text("Pull")):to_exist()
	expect(page):to_say("Containers")
end)

test("a program on a pty is not played the files an application takes of a drag out of the view", function()
	local page = test.open({
		command = { pencere.env.get("CONTAINERS_RUST") },
		size = { 900, 500 },
	})
	local ok, err = pcall(page.deliver, page, 1, test.temp_dir())
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("a program on a pty")
end)

test("a page with its program on a pty is not started again for it", function()
	local page = test.open({
		command = { pencere.env.get("CONTAINERS_RUST") },
		size = { 900, 500 },
	})
	for _, restart in ipairs({ page.restart, page.restart_after_failure }) do
		local ok, err = pcall(restart, page)
		expect(ok):to_be(false)
		expect(tostring(err)):to_contain("a program on a pty")
	end
	expect(page):to_say("Containers")
end)

test("a program that is not there is said", function()
	local ok, err = pcall(test.open, { command = { "/no/such/program" } })
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("/no/such/program")
end)
"#,
        )],
    );
    let binary = binary.display().to_string();
    let (code, text) = app.run_with(&["--reporter", "tap"], &[("CONTAINERS_RUST", &binary)]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..4"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter, and builds a Cargo package"]
fn the_page_of_a_cargo_package_is_tested_with_the_program_it_builds_on_a_pty() {
    // The package `pencere new --lang rust` makes, with the library taken from this checkout.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the checkout");
    let app = App::new("package", &[]);
    let _ = std::fs::remove_file(app.dir.join("src/program/app.lua"));
    // The library, at whatever version the template asks for, is this checkout's.
    let library = format!("pencere = {{ path = {:?} }}", root.join("program"));
    let manifest: Vec<String> = include_str!("../../../cli/templates/rust/Cargo.toml.tmpl")
        .replace("{{name}}", "package-app")
        .lines()
        .map(|line| {
            if line.starts_with("pencere = \"") {
                library.clone()
            } else {
                line.to_owned()
            }
        })
        .collect();
    app.write("Cargo.toml", &(manifest.join("\n") + "\n"));
    app.write(
        "build.rs",
        include_str!("../../../cli/templates/rust/build.rs"),
    );
    app.write(
        "src/program/main.rs",
        &include_str!("../../../cli/templates/rust/src/program/main.rs")
            .replace("{{name}}", "package-app"),
    );
    app.write(
        "src/view/page.lua",
        &PAGE.replace("{{name}}", "package-app"),
    );
    app.write("src/view/lib/kept.lua", KEPT);
    app.write("src/assets/icon.svg", ICON);
    app.write(
        "test/page_test.lua",
        &TEMPLATE_TEST.replace("{{name}}", "package-app"),
    );
    let target = root.join("target/pencere-test-package");
    let (code, text) = app.run_with(
        &["--reporter", "tap"],
        &[
            ("CARGO_TARGET_DIR", &target.display().to_string()),
            ("CARGO_NET_OFFLINE", "true"),
        ],
    );
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("ok 3 - test/page_test.lua: the app's own program answers the page"),
        "{text}"
    );
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_page_of_a_typescript_project_is_tested_with_stand_ins_and_its_program_is_named_not_guessed()
{
    // The project `pencere new --lang ts --page lua` makes: the pictures are in the view's directory.
    let app = App::new("typescript", &[]);
    let _ = std::fs::remove_file(app.dir.join("src/program/app.lua"));
    app.write("src/program/main.ts", "// the program\n");
    app.write("src/view/page.lua", &PAGE.replace("{{name}}", "ts-app"));
    app.write("src/view/lib/kept.lua", KEPT);
    app.write("src/view/assets/icon.svg", ICON);
    app.write(
        "test/page_test.lua",
        &include_str!("../../../cli/templates/ts-lua/test/page_test.lua")
            .replace("{{name}}", "ts-app"),
    );
    app.write(
        "test/program_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a program in another language is named, and the test is told when it is not", function()
	local ok, err = pcall(test.open)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("is not in Lua or a Cargo package")
	expect(tostring(err)):to_contain("command")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..3"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_example_app_is_tested_with_its_own_program_a_stand_in_and_the_editor() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for example in [
        "browse-lua",
        "browser-lua",
        "containers-lua",
        "editor-lua",
        "files-lua",
        "library-motion-lua",
        "motion-lua",
    ] {
        let output = Command::new(RUNNER)
            .args(["--reporter", "tap"])
            .current_dir(examples.join(example))
            .env_remove("CI")
            .stdin(Stdio::null())
            .output()
            .expect("the runner");
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{example}: {text}");
        assert!(
            text.contains("# ") && !text.contains("not ok"),
            "{example}: {text}"
        );
        let _ = std::fs::remove_dir_all(examples.join(example).join(".pencere"));
    }
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_field_found_by_its_label_or_its_role_is_filled_and_has_the_value_it_was_filled_with() {
    let app = App::new("fill", &[]);
    // Three fields, two of them with the one label, and a button that is no field.
    app.write(
        "src/view/page.lua",
        r#"local typed = {}
return {
	render = function()
		return pencere.div():col():gap(6):p(8)
			:child(pencere.div():text_field("new_item"):label("New item"):w(200):h(24):child(pencere.text("What needs doing?")))
			:child(pencere.div():text_field("note_a"):label("Note"):w(200):h(24))
			:child(pencere.div():text_field("note_b"):label("Note"):w(200):h(24))
			:child(pencere.div():text_field("pin", "secret"):label("PIN"):w(200):h(24))
			:child(pencere.div():press("add"):role("button"):label("Add"):w(60):h(24):child(pencere.text("Add")))
			:child(pencere.div():id("loading"):role("progress"):label("Loading"):value("40%"):w(100):h(8))
			:child(pencere.text("typed " .. (typed.new_item or "")))
	end,
	handle = function(event)
		if event.type == "text" then
			typed[event.field] = event.text
			return true
		end
	end,
}
"#,
    );
    app.write(
        "test/fill_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a field is filled however it is found, and the page is told what was typed", function()
	local page = test.open({ calls = {} })
	page:get_by_label("New item"):fill("a")
	expect(page:says("typed a")):to_be_truthy()
	page:get_by_field("New item"):fill("b")
	expect(page:says("typed b")):to_be_truthy()
	page:get_by_field("What needs doing?"):fill("c")
	expect(page:says("typed c")):to_be_truthy()
	page:get_by_role("textbox", { name = "New item" }):fill("d")
	expect(page:says("typed d")):to_be_truthy()
	page:get_by_role("field", { name = "New item" }):fill("e")
	expect(page:says("typed e")):to_be_truthy()
	page:get_by_id("new_item"):fill("x")
	expect(page:says("typed x")):to_be_truthy()
end)

test("of two fields that say the same it is the one picked that is filled", function()
	local page = test.open({ calls = {} })
	page:get_by_label("Note"):nth(2):fill("second")
	expect(page:field("note_b")):to_be("second")
	expect(page:field("note_a")):to_be_nil()
	page:get_by_role("textbox", { name = "Note" }):first():fill("first")
	expect(page:field("note_a")):to_be("first")
	expect(page:field("note_b")):to_be("second")
	-- Said so, it is not for the test to pick one.
	local ok, err = pcall(function() page:get_by_label("Note"):fill("both") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("2 things on the page match")
end)

test("a thing that is no field is not filled", function()
	local page = test.open({ calls = {} })
	local ok, err = pcall(function() page:get_by_role("button", { name = "Add" }):fill("x") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("is not a field")
end)

test("a field has the value it was filled with, however it is found", function()
	local page = test.open({ calls = {} })
	-- Not written in, it holds nothing.
	expect(page:get_by_field("New item")):to_have_value("")
	expect(page:get_by_id("new_item")):to_have_value("")
	page:get_by_label("New item"):fill("x")
	expect(page:get_by_field("New item")):to_have_value("x")
	expect(page:get_by_label("New item")):to_have_value("x")
	expect(page:get_by_role("textbox", { name = "New item" })):to_have_value("x")
	expect(page:get_by_id("new_item")):to_have_value("x")
	expect(page:get_by_field("New item")).never:to_have_value("y")
	expect(page:get_by_label("Note"):first()).never:to_have_value("x")
	local ok, err = pcall(function() expect(page:get_by_field("New item")):to_have_value("y") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain('to have the value "y"')
	expect(tostring(err)):to_contain('its value is "x"')
	page:get_by_field("New item"):fill("")
	expect(page:get_by_field("New item")):to_have_value("")
	-- A value that has a percent sign in it is no format.
	page:get_by_label("New item"):fill("10%")
	expect(page:get_by_label("New item")):to_have_value("10%")
	local ok, err = pcall(function() expect(page:get_by_label("New item")):to_have_value("5%") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain('to have the value "5%"')
	expect(tostring(err)):to_contain('its value is "10%"')
end)

test("what a thing shows is its value, found by its role or by its id", function()
	local page = test.open({ calls = {} })
	expect(page:get_by_role("progress", { name = "Loading" })):to_have_value("40%")
	expect(page:get_by_id("loading")):to_have_value("40%")
	expect(page:get_by_id("loading")).never:to_have_value("50%")
end)

test("a locator that finds nothing, or two, is no thing that holds another value", function()
	local page = test.open({ calls = {} })
	local ok, err = pcall(function() expect(page:get_by_label("Not a label")).never:to_have_value("x") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("nothing on the page matches")
	local ok, err = pcall(function() expect(page:get_by_label("Note")).never:to_have_value("x") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("2 things match")
end)

test("a secret field has what it was filled with for the test, and the reading of the page keeps it", function()
	local page = test.open({ calls = {} })
	page:get_by_label("PIN"):fill("1234")
	expect(page:get_by_label("PIN")):to_have_value("1234")
	expect(page:reading():find("1234", 1, true)):to_be_nil()
	-- What a failure says of it is no more than the reading says.
	local ok, err = pcall(function() expect(page:get_by_label("PIN")):to_have_value("0000") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("to have the value")
	expect(tostring(err):find("1234", 1, true)):to_be_nil()
	local ok, err = pcall(function() expect(page:get_by_id("pin")):to_have_value("0000") end)
	expect(ok):to_be(false)
	expect(tostring(err):find("1234", 1, true)):to_be_nil()
end)

test("what is asked of a page or a locator with a dot is refused, as of an expectation", function()
	local page = test.open({ calls = {} })
	local locator = page:get_by_field("New item")
	local count = 0
	for _, pair in ipairs({ { page, "page:" }, { locator, "locator:" } }) do
		for name, method in pairs(getmetatable(pair[1]).__index) do
			if type(method) == "function" then
				count += 1
				for _, argument in ipairs({ "b", 2, { 1 } }) do
					local ok, err = pcall(method, argument)
					expect(ok):to_be(false)
					expect(tostring(err)):to_contain(name .. " is called with a dot")
					expect(tostring(err)):to_contain(pair[2] .. name)
				end
				local ok, err = pcall(method)
				expect(ok):to_be(false)
				expect(tostring(err)):to_contain(name .. " is called with a dot")
			end
		end
	end
	expect(count > 50):to_be(true)
end)

test("what holds no value has none to have, under never as well", function()
	local page = test.open({ calls = {} })
	local ok, err = pcall(function() expect(page:get_by_role("button", { name = "Add" })):to_have_value("x") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("it has no value")
	local ok, err = pcall(function() expect(page:get_by_role("button", { name = "Add" })).never:to_have_value("x") end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("has no value")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_keys_of_a_menu_entry_are_written_as_the_page_presses_them() {
    let app = App::new("menu-keys", &[]);
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():id("area"):size(200, 100)
	end,
	handle = function(e)
		if e.type == "press" then
			pencere.menu({ at = { x = 10, y = 10 }, entries = {
				{ title = "Close", keys = "ctrl+w" },
				{ title = "Rename", keys = "f2" },
				{ title = "Find", keys = "ctrl+shift+k" },
				{ title = "Open", keys = "cmd+shift+o" },
				{ title = "Plain" },
				"-",
			} })
			return false
		end
	end,
}
"#,
    );
    app.write(
        "test/menu_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("an entry's keys are words, as page:press takes them, not what Rust prints", function()
	local page = test.open({ calls = {} })
	page:get_by_id("area"):click()
	local menu = page:menu()
	expect(menu).never:to_be_nil()
	expect(menu.entries[1].keys):to_equal("ctrl+w")
	expect(menu.entries[2].keys):to_equal("f2")
	expect(menu.entries[3].keys):to_equal("ctrl+shift+k")
	-- Written as the kit writes keys: control, alt, shift, then command.
	expect(menu.entries[4].keys):to_equal("shift+cmd+o")
	expect(menu.entries[5].keys):to_be_nil()
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_locator_that_is_picked_is_the_one_all_gives_and_one_that_is_not_gives_every_match() {
    let app = App::new("all", &[]);
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():col()
			:child(pencere.text("item 1"))
			:child(pencere.text("item 2"))
			:child(pencere.text("item 3"))
	end,
	handle = function() end,
}
"#,
    );
    app.write(
        "test/all_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("what is picked is one, whichever is picked", function()
	local page = test.open({ calls = {} })
	local items = page:get_by_text("item")
	expect(#items:all()):to_equal(3)
	expect(items:all()[3]:words()):to_equal("item 3")
	local last = items:last():all()
	expect(#last):to_equal(1)
	expect(last[1]:words()):to_equal("item 3")
	local first = items:first():all()
	expect(#first):to_equal(1)
	expect(first[1]:words()):to_equal("item 1")
	local second = items:nth(2):all()
	expect(#second):to_equal(1)
	expect(second[1]:words()):to_equal("item 2")
	-- A pick of what is not there names nothing, and so there is none of it to list.
	expect(#items:nth(4):all()):to_equal(0)
	expect(#page:get_by_text("nothing"):last():all()):to_equal(0)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_words_found_as_text_stand_in_points_at_a_scale_of_two_where_a_press_reaches_them() {
    let app = App::new("runs-scale", &[]);
    // A box of its own holds the words: the line is as tall as the box that holds it, and the box
    // stands 100 points in, so that a place worked out in pixels is outside it.
    app.write(
        "src/view/page.lua",
        r#"local ui = pencere.Ui.new()
local clicks = 0
return {
	render = function()
		return pencere.div():col():pt(30):pl(100)
			:child(pencere.div():press("go"):w(60)
				:child(pencere.text("Hello")))
			:child(pencere.text("clicks " .. clicks))
	end,
	handle = function(event)
		if event.type == "move" then
			return ui:point(pencere.layout, event)
		elseif event.type == "press" then
			ui:press(pencere.layout, event)
		elseif event.type == "release" then
			if ui:release(pencere.layout, event) == "go" then
				clicks = clicks + 1
				return true
			end
		end
	end,
}
"#,
    );
    app.write(
        "test/runs_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the words are where the box that holds them is, in the host's points", function()
	local page = test.open({ calls = {}, scale = 2 })
	local holder = page:get_by_id("go"):bounds()
	local words = page:get_by_text("Hello"):bounds()
	expect(holder.x):to_equal(100)
	expect(words.x):to_equal(holder.x)
	expect(words.y):to_equal(holder.y)
	expect(words.h):to_equal(holder.h)
end)

test("a press on the words reaches the box that holds them", function()
	local page = test.open({ calls = {}, scale = 2 })
	page:get_by_text("Hello"):click()
	expect(page:says("clicks 1")):to_be_truthy()
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_drag_from_or_to_an_element_a_press_does_not_reach_fails_whatever_the_other_end_is_found_by() {
    let app = App::new("drag-reach", &[]);
    // `near` and `far` are in the open; `under` is covered by a box that lies over it, `lost` is
    // covered likewise, and `away` stands past the box that cuts it.
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():row():gap(20):p(10)
			:child(pencere.div():id("near"):size(60, 30):child(pencere.text("Near")))
			:child(pencere.div():id("far"):size(60, 30))
			:child(pencere.div():size(60, 30)
				:child(pencere.div():id("under"):size(60, 30))
				:child(pencere.div():id("cover"):absolute():inset(0, 0, 0, 0)))
			:child(pencere.div():size(60, 30)
				:child(pencere.div():id("lost"):size(60, 30))
				:child(pencere.div():id("lid"):absolute():inset(0, 0, 0, 0)))
			:child(pencere.div():size(60, 30):clip():col()
				:child(pencere.div():size(60, 30):no_shrink())
				:child(pencere.div():id("away"):size(60, 30):no_shrink()))
	end,
	handle = function() end,
}
"#,
    );
    app.write(
        "test/drag_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

local function reaches_not(from, to)
	local ok, err = pcall(function() from:drag_to(to) end)
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("does not reach it")
end

test("a drag between two things that are reached goes, found by id or by words", function()
	local page = test.open({ calls = {} })
	page:get_by_id("near"):drag_to(page:get_by_id("far"))
	page:get_by_text("Near"):drag_to(page:get_by_id("far"))
	page:get_by_id("far"):drag_to(page:get_by_text("Near"))
	page:get_by_text("Near"):drag_to(page:get_by_text("Near"))
end)

test("a thing found by id that is covered is no end of a drag", function()
	local page = test.open({ calls = {} })
	reaches_not(page:get_by_id("near"), page:get_by_id("under"))
	reaches_not(page:get_by_id("under"), page:get_by_id("near"))
	reaches_not(page:get_by_id("under"), page:get_by_id("under"))
	-- Nor is one that stands past the box that cuts what is in it.
	reaches_not(page:get_by_id("near"), page:get_by_id("away"))
	reaches_not(page:get_by_id("away"), page:get_by_id("near"))
end)

test("what is covered is no end of a drag whether the other end is found by words or by id", function()
	local page = test.open({ calls = {} })
	reaches_not(page:get_by_text("Near"), page:get_by_id("under"))
	reaches_not(page:get_by_id("under"), page:get_by_text("Near"))
	reaches_not(page:get_by_id("lost"), page:get_by_id("far"))
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_drag_the_test_holds_is_seen_as_a_person_sees_it_and_is_put_down_or_given_up() {
    let app = App::new("drag-held", &[]);
    app.write(
        "src/view/page.lua",
        r#"local ui = require("@pencere/ui")
local u = ui.new()
local items = {
	{ key = "dir", title = "Folder", folder = true },
	{ key = "a", title = "Alpha" },
	{ key = "b", title = "Beta" },
}
local state = { cursor = nil, marks = {} }
local said = "nothing moved"
return {
	render = function(size, now, reduce_motion)
		u:begin(size, now, reduce_motion)
		local root = pencere.div():size_full():col():gap(4)
			:child(u:list("files", { items = items, state = state, height = 24, multi = true, drag = true,
				drop = function(item) return item.folder == true end }))
			:child(pencere.text(said))
		return u:finish(root)
	end,
	settle = function()
		return u:settle()
	end,
	handle = function(event)
		local reply, actions = u:handle(event)
		for _, act in actions do
			if act.kind == "move" then
				said = "moved " .. table.concat(act.keys, ",") .. " to " .. act.target .. (act.copy and " copy" or " plain")
				reply = true
			end
		end
		return reply
	end,
}
"#,
    );
    app.write(
        "test/drag_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a drag that is held shows the card, the faint row and the pointer, and is put down where it is let go", function()
	local page = test.open({ calls = {} })
	local alpha, folder = page:get_by_id("files/row/a"), page:get_by_id("files/row/dir")
	expect(page:get_by_id("drag-card"):exists()):to_be(false)
	expect(alpha:opacity()):to_equal(1)
	alpha:hold_drag_to(folder)
	expect(page:get_by_id("drag-card"):exists()):to_be(true)
	expect(page:get_by_id("drag-card"):get_by_text("Alpha"):exists()):to_be(true)
	expect(alpha:opacity() < 0.5):to_be(true)
	expect(folder:opacity()):to_equal(1)
	expect(page:cursor()):to_be("grabbing")
	page:hold("alt")
	expect(page:get_by_id("drag-card/copy"):exists()):to_be(true)
	page:let_go()
	expect(page:says("moved a to dir copy")):to_be_truthy()
	expect(page:get_by_id("drag-card"):exists()):to_be(false)
	expect(alpha:opacity()):to_equal(1)
end)

test("a drag that is held where nothing takes it is not allowed, and the escape key gives it up", function()
	local page = test.open({ calls = {} })
	page:get_by_id("files/row/a"):hold_drag_to(page:get_by_id("files/row/b"))
	expect(page:cursor()):to_be("notallowed")
	page:press("escape")
	expect(page:get_by_id("drag-card"):exists()):to_be(false)
	expect(page:get_by_id("files/row/a"):opacity()):to_equal(1)
	page:let_go()
	expect(page:says("nothing moved")):to_be_truthy()
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(text.matches("\nok ").count(), 2, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_reads_the_colours_the_images_in_a_thing_are_drawn_in() {
    let app = App::new("tints", &[]);
    app.write("src/assets/icon.svg", ICON);
    app.write(
        "src/view/page.lua",
        r##"return {
	render = function()
		local function box(id, image)
			return pencere.div():id(id):size(24, 24):child(image)
		end
		return pencere.div():row():gap(8)
			:child(box("warm", pencere.image("assets/icon.svg"):size(16, 16):tint("warning")))
			:child(box("own", pencere.image("assets/icon.svg"):size(16, 16):tint("#d9a441")))
			:child(box("none", pencere.image("assets/icon.svg"):size(16, 16)))
			:child(pencere.div():id("lit"):bg(pencere.alpha("accent", 0.18)):child(pencere.text("lit")))
			:child(pencere.div():id("dim"):bg("warning"):child(pencere.text("dim")))
			:child(pencere.div():id("bare"):child(pencere.text("bare")))
	end,
}
"##,
    );
    app.write(
        "test/tint_test.lua",
        r##"local test = require("pencere.test")
local expect = test.expect

test("the colour an image is a shape in is a role's name or the value the page gave", function()
	local page = test.open({ calls = {} })
	expect(page:get_by_id("warm"):tints()):to_equal({ "warning" })
	expect(page:get_by_id("own"):tints()):to_equal({ "#d9a441" })
	expect(page:get_by_id("none"):tints()):to_equal({ "none" })
end)

test("the fill the words stand on is a role's name, a share of one, or nothing", function()
	local page = test.open({ calls = {} })
	expect(page:get_by_id("lit"):grounds()):to_equal({ "accent@0.18" })
	expect(page:get_by_id("dim"):grounds()):to_equal({ "warning" })
	expect(page:get_by_id("bare"):grounds()):to_equal({})
end)
"##,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(text.matches("\nok ").count(), 2, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_reads_how_far_a_cut_text_is_whole_before_it_thins_out() {
    let app = App::new("fade", &[]);
    app.write(
        "src/view/page.lua",
        r##"return {
	render = function()
		local function room(id, words)
			return pencere.div():id(id):w(60):child(words)
		end
		return pencere.div():gap(8)
			:child(room("wide", pencere.text("abcdefghijklmnopqrstuvwxyz"):truncate("fade", 22)))
			:child(room("narrow", pencere.text("abcdefghijklmnopqrstuvwxyz"):truncate("fade", 9)))
			:child(room("own", pencere.text("abcdefghijklmnopqrstuvwxyz"):truncate("fade")))
			:child(room("ends", pencere.text("abcdefghijklmnopqrstuvwxyz"):truncate()))
			:child(room("whole", pencere.text("abc")))
	end,
}
"##,
    );
    app.write(
        "test/fade_test.lua",
        r##"local test = require("pencere.test")
local expect = test.expect

test("a name that thins out is whole as far in from its end as the page said", function()
	local page = test.open({ calls = {} })
	expect(page:get_by_id("wide"):fade()):to_equal(22)
	expect(page:get_by_id("narrow"):fade()):to_equal(9)
end)

test("a name that says no distance is whole two of its letters in, and words that do not thin out say 0", function()
	local page = test.open({ calls = {} })
	local own = page:get_by_id("own"):fade()
	expect(own > 0 and own ~= 22):to_equal(true)
	expect(page:get_by_id("ends"):fade()):to_equal(0)
	expect(page:get_by_id("whole"):fade()):to_equal(0)
	expect(page:get_by_id("wide").fade ~= nil):to_equal(true)
end)
"##,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(text.matches("\nok ").count(), 2, "{text}");
}

const SUBCOMMANDS: &str = r#"local pencere = require("@pencere")
local time = pencere.time
local what = pencere.args[1]
if what == "--help" then
	pencere.io.write("usage: demo [--help]\n")
	pencere.exit(0)
elseif what == "echo" then
	local line = pencere.io.read_line()
	pencere.io.write(string.upper(line) .. "\n")
	pencere.io.ewrite("seen " .. tostring(pencere.env.get("SECRET_KEY")) .. "/" .. tostring(pencere.env.get("FROM_TEST")) .. "\n")
	pencere.exit(3)
elseif what == "sleep" then
	local began = time.now()
	time.sleep(60)
	pencere.io.write(string.format("%d\n", math.floor(time.now() - began + 0.5)))
elseif what == "docker" then
	local ran = pencere.process.run { "docker", "ps", "-a" }
	pencere.io.write(string.format("%s|%d\n", ran.stdout, ran.code))
else
	pencere.serve { fallback = function() pencere.io.write("no view here\n") end }
end
"#;

#[test]
fn a_program_is_run_to_its_end_with_its_input_and_its_environment_alone_and_what_it_left_is_given()
{
    let app = App::new(
        "subcommands",
        &[
            ("src/program/app.lua", SUBCOMMANDS),
            ("src/view/page.lua", "-- a page\n"),
            (
                "test/run_test.lua",
                r#"local test = require("pencere.test")
local expect = test.expect

test("the program says its help and ends well", function()
	local ran = test.run({ args = { "--help" } })
	expect(ran.code):to_be(0)
	expect(ran.stdout):to_be("usage: demo [--help]\n")
end)

test("it reads the input it was given and finds the environment the test gave it, and no other", function()
	local ran = test.run({ args = { "echo" }, stdin = "hello\nrest\n", env = { FROM_TEST = "yes" } })
	expect(ran.code):to_be(3)
	expect(ran.stdout):to_be("HELLO\n")
	expect(ran.stderr):to_be("seen nil/yes\n")
end)

test("a program with no view says its text", function()
	expect(test.run({}).stdout):to_be("no view here\n")
end)

test("a program that sleeps returns when the clock of the test goes on, and not a minute later", function()
	local ran = test.run({ args = { "sleep" }, now = 1000 })
	expect(ran.stdout):to_be("60\n")
end)

test("a program it starts is a function of the test", function()
	local seen
	local ran = test.run({
		args = { "docker" },
		programs = {
			docker = function(argv, input)
				seen = table.concat(argv, " ")
				return { stdout = "two containers", code = 4 }
			end,
		},
	})
	expect(seen):to_be("docker ps -a")
	expect(ran.stdout):to_be("two containers|4\n")
end)
"#,
            ),
        ],
    );
    // A variable of the process that runs the test is not the program's.
    let (code, text) = app.run_with(&["--reporter", "tap"], &[("SECRET_KEY", "leaked")]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..5"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_clock_and_the_programs_of_the_app_are_the_tests_while_its_page_is_open() {
    let app = App::template("page-time");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    app.write(
        "src/program/app.lua",
        r#"local pencere = require("@pencere")
pencere.time.after(60, function() print("late") end)
print("docker said " .. pencere.process.run({ "docker", "ps" }).stdout)
pencere.serve {
	calls = {
		hello = function(params)
			return { message = "Hello " .. pencere.process.run({ "docker", "ps" }).stdout }
		end,
	},
}
"#,
    );
    app.write(
        "test/time_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

local function open()
	return test.open({ programs = { docker = function() return "fake-docker" end } })
end

test("a program the app starts when it starts and one it starts later are the test's", function()
	local page = open()
	expect(page:log()):to_contain("docker said fake-docker")
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hello fake-docker")
end)

test("what the program set for later falls due when the page's time has gone on", function()
	local page = open()
	expect(page:log()).never:to_contain("late")
	page:advance(59)
	expect(page:log()).never:to_contain("late")
	page:advance(1)
	page:wait_for(function()
		return page:log():find("late", 1, true) ~= nil
	end)
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_clock_of_the_program_goes_on_for_an_answer_that_waits_for_nothing_but_timers() {
    let app = App::template("page-answering");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    let _ = std::fs::remove_file(app.dir.join("src/program/app.luau"));
    // A file that is read when someone writes it: the handler that reads it waits on a thread, in real
    // time, for as long as it takes.
    let slow = app.dir.join("slow.pipe");
    assert!(
        Command::new("mkfifo")
            .arg(&slow)
            .status()
            .expect("mkfifo")
            .success()
    );
    // The wait starts when the reader opens the file (the writer's open waits for it), not when the test does.
    let writing = slow.clone();
    std::thread::spawn(move || {
        use std::io::Write as _;
        let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(writing) else {
            return;
        };
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let _ = pipe.write_all(b"hi");
    });
    app.write("quiet/keep", "");
    app.write(
        "src/program/sleeper.lua",
        r#"local pencere = require("@pencere")
local sleeper = {}
function sleeper.nap(params)
	pencere.time.sleep(params.seconds)
	return "worked"
end
return sleeper
"#,
    );
    app.write(
        "src/program/app.lua",
        &r#"local pencere = require("@pencere")
local ticks = 0
pencere.time.every(1, function()
	ticks = ticks + 1
	print("tick " .. ticks)
end)
pencere.time.after(60, function() print("late") end)
local sleeper = pencere.worker.start("sleeper")
pencere.serve {
	calls = {
		worker = function()
			return { message = sleeper:call("nap", { seconds = 0.05 }) }
		end,
		watch = function()
			local began, ticked = os.time(), ticks
			local event = pencere.task.event()
			-- Nothing is ever put in this directory: nothing tells the watch.
			pencere.fs.watch("quiet", function() event:fire() end)
			event:wait(603)
			print("watched " .. (ticks - ticked) .. " ticks in " .. (os.time() - began) .. " s")
			return { message = "watched" }
		end,
		nap = function()
			local began = pencere.time.now()
			pencere.time.sleep(30)
			return { message = "napped " .. math.floor(pencere.time.now() - began + 0.5) }
		end,
		read = function()
			local text = pencere.fs.read("src/program/app.lua")
			print("answered at tick " .. ticks)
			return { message = "read " .. #text .. " bytes" }
		end,
		slow = function()
			return { message = "slow " .. pencere.fs.read("{{slow}}") }
		end,
	},
	topics = {
		clock = function(_, sub)
			sub:push({ now = 0 })
		end,
	},
}
"#
        .replace("{{slow}}", &slow.display().to_string()),
    );
    app.write(
        "src/view/page.lua",
        r#"local b = pencere
local ui = b.Ui.new()
local shown = "Nothing yet"

local function ask(method)
	b.call(method, nil, function(result)
		shown = result.message
		return true
	end)
end

local function button(id, label)
	return b.div():press(id):px(10):py(6):child(b.text(label))
end

return {
	render = function()
		return b.div():size_full():gap(8)
			:child(b.text(shown))
			:child(button("nap", "Nap"))
			:child(button("read", "Read"))
			:child(button("slow", "Slow"))
			:child(button("worker", "Worker"))
			:child(button("watch", "Watch"))
	end,
	handle = function(event)
		if event.type == "press" then
			ui:press(b.layout, event)
		elseif event.type == "release" then
			local id = ui:release(b.layout, event)
			if id then
				ask(id)
				return true
			end
		end
	end,
}
"#,
    );
    app.write(
        "test/answering_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("a handler that sleeps is answered in the test's time", function()
	local page = test.open()
	page:get_by_text("Nap"):click()
	expect(page):to_say("napped 30")
end)

test("a handler that waits for a file does not bring the timers the answer does not wait for", function()
	local page = test.open()
	page:get_by_text("Slow"):click()
	expect(page):to_say("slow hi")
	expect(page:log()).never:to_contain("late")
	expect(page:log()).never:to_contain("tick")
	page:advance(60)
	page:wait_for(function()
		return page:log():find("late", 1, true) ~= nil
	end)
end)

test("a handler that waits for a worker that sleeps is answered in the machine's time", function()
	local page = test.open()
	page:get_by_text("Worker"):click()
	expect(page):to_say("worked")
end)

test("a wait that nothing ends takes the clock on only so far", function()
	local page = test.open()
	page:get_by_text("Watch"):click()
	expect(page):to_say("watched")
	local ticks, real = page:log():match("watched (%d+) ticks in (%d+) s")
	-- Ten minutes of the program's time by jumps, which take no time, and the three seconds left with
	-- the machine's, which take three: not the 603 of them at once.
	expect(tonumber(ticks) >= 600 and tonumber(ticks) <= 650):to_be(true)
	expect(tonumber(real) >= 2):to_be(true)
end)

test("the ticks around a call that reads a file are the same each time", function()
	local page = test.open()
	page:get_by_text("Read"):click()
	expect(page):to_say("read")
	expect(page:log()):to_contain("answered at tick 0")
	page:advance(1)
	page:wait_for(function()
		return page:log():find("tick 1", 1, true) ~= nil
	end)
	-- What was going to happen has: the program's loop and the page are given a moment more.
	for _ = 1, 20 do
		page:advance(0)
	end
	expect(page:log()).never:to_contain("tick 2")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..5"), "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn the_calls_of_a_page_are_served_by_the_lane_and_the_cancel_rules_the_terminal_applies() {
    let app = App::template("lane-cancel");
    let _ = std::fs::remove_file(app.dir.join("test/page_test.lua"));
    app.write(
        "src/program/app.lua",
        r#"local pencere = require("@pencere")
pencere.serve {
	calls = {
		first = { lane = "disk", run = function()
			print("first start")
			pencere.time.sleep(2)
			print("first end")
			return { text = "first" }
		end },
		second = { lane = "disk", run = function()
			print("second start")
			return { text = "second" }
		end },
		free = function()
			print("free")
			return { text = "free" }
		end,
		dropped = { lane = "disk", cancel = true, run = function(_, call)
			print("dropped start")
			return { text = "dropped" }
		end },
	},
}
"#,
    );
    app.write(
        "src/view/page.lua",
        r#"local b = pencere
local ui = b.Ui.new()
local shown = "Nothing yet"
local started = {}
local calls = {}

local function ask(method)
	calls[method] = b.call(method, nil, function(result)
		shown = shown .. " " .. result.text
		return true
	end)
end

local actions = {
	both = function() ask("first") ask("second") ask("free") end,
	dropped = function()
		ask("first")
		ask("dropped")
		b.cancel(calls.dropped)
	end,
}

local function button(id, label)
	return b.div():press(id):px(10):py(6):child(b.text(label))
end

return {
	render = function()
		return b.div():size_full():gap(8)
			:child(b.text(shown))
			:child(button("both", "Both"))
			:child(button("dropped", "Dropped"))
	end,
	handle = function(event)
		if event.type == "press" then
			ui:press(b.layout, event)
		elseif event.type == "release" then
			local id = ui:release(b.layout, event)
			if id and actions[id] then
				actions[id]()
				return true
			end
		end
	end,
}
"#,
    );
    app.write(
        "test/lane_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("the calls of one lane end in the order they were made and the others do not wait for them", function()
	local page = test.open()
	page:get_by_text("Both"):click()
	page:advance(3)
	page:wait_for(function() return page:log():find("second start", 1, true) ~= nil end)
	local log = page:log()
	local at = function(what) return log:find(what, 1, true) end
	expect(at("free") < at("first end")):to_be(true)
	expect(at("first end") < at("second start")):to_be(true)
	expect(page):to_say("free")
	expect(page):to_say("second")
end)

test("a call the page gives up while it waits in a lane is not run when its turn comes", function()
	local page = test.open()
	page:get_by_text("Dropped"):click()
	page:advance(3)
	expect(page:log()):to_contain("first end")
	expect(page:log()).never:to_contain("dropped start")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("1..2"), "{text}");
}

/// A page with three commands: the key of `?` with ⌘, a bare `[`, and (on request) `cmd+[`.
const LAYOUT_KEYS_PAGE: &str = r#"local count = 0
return {
	render = function()
		local root = pencere.div():id("area"):size(300, 100):child(pencere.text("count " .. count))
			:command("help", "Help", "cmd+?")
			:command("open", "Open", "[")
			:command("close", "Close", "alt+9")
		return root
	end,
	handle = function(e)
		if e.type == "command" then
			count = count + (e.id == "help" and 1 or e.id == "open" and 10 or 100)
			return true
		end
	end,
}
"#;

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_test_presses_keys_on_the_layout_it_names_and_the_page_is_told_the_keys_of_that_layout() {
    let app = App::new("layouts", &[]);
    app.write("src/view/page.lua", LAYOUT_KEYS_PAGE);
    app.write(
        "test/layout_test.lua",
        r#"local test = require("pencere.test")
local expect = test.expect

test("cmd+? is the key right of 0 on a Turkish keyboard and the key of / on a US one", function()
	local page = test.open({ calls = {} })
	page:press("cmd+?", { layout = "turkish-q" })
	expect(page):to_say("count 1")
	page:press("cmd+?", { layout = "us" })
	expect(page):to_say("count 2")
	page:press("cmd+?")
	expect(page):to_say("count 3")
end)

test("a bare [ is option and 8 on a Turkish keyboard, and its own key on a US one", function()
	local page = test.open({ calls = {} })
	page:press("[", { layout = "turkish-q" })
	expect(page):to_say("count 10")
	page:press("[", { layout = "us" })
	expect(page):to_say("count 20")
end)

test("alt+9 is the key of 9 with option whatever option types", function()
	local page = test.open({ calls = {} })
	page:press("alt+9", { layout = "turkish-q" })
	page:press("alt+9", { layout = "us" })
	expect(page):to_say("count 200")
end)

test("keys no key of the layout makes, and a layout that is none, say so", function()
	local page = test.open({ calls = {} })
	local ok, err = pcall(page.press, page, "cmd+[", { layout = "turkish-q" })
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("Turkish-QWERTY-PC")
	local ok, err = pcall(page.press, page, "a", { layout = "dvorak" })
	expect(ok):to_be(false)
	expect(tostring(err)):to_contain("turkish-q")
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 0, "{text}");
}

#[test]
#[ignore = "heavy: opens pages, which compiles the interpreter"]
fn a_page_that_binds_keys_that_are_not_keys_on_every_keyboard_fails_the_test_that_opened_it() {
    let app = App::new("key-check", &[]);
    app.write(
        "src/view/page.lua",
        r#"return {
	render = function()
		return pencere.div():id("area"):size(300, 100)
			:command("outdent", "Outdent", "cmd+[")
			:command("split", "Split", "mod+shift+d")
			:command("bracket", "Bracket", "[")
			:command("again", "Again", "alt+8")
			:command("fine", "Fine", "cmd+?")
	end,
}
"#,
    );
    app.write(
        "test/key_test.lua",
        r#"local test = require("pencere.test")

test("a page that does nothing wrong in the test", function()
	test.open({ calls = {} })
end)
"#,
    );
    let (code, text) = tap(&app, &[]);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.contains("`cmd+[` cannot be pressed on Turkish-QWERTY-PC")
            && text.contains("⌥8")
            && text.contains(r#"bound by the command "Outdent""#),
        "{text}"
    );
    assert!(
        text.contains("`cmd+shift+d` is a key bateri keeps from a page"),
        "{text}"
    );
    assert!(
        text.contains("`[` and `alt+8` are the same press on Turkish-QWERTY-PC (⌥8)"),
        "{text}"
    );
    assert!(!text.contains("`cmd+?`"), "{text}");
}

//! What a program tells its terminal of how to bring it back (`OSC 7577`).
//!
//! The command and the token are the process's own, so the program is run as a process of its own:
//! the test starts itself again as the program (`resume_child`), with a pty for its controlling
//! terminal, and plays the terminal on the other end of it. ⌃Z and ⌃C are in `suspend.rs`, which
//! has the job control they need.

// A test fails by panicking, and the helpers here are the test's.
#![allow(clippy::expect_used, clippy::panic)]

use std::io::Write as _;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use pencere::{Options, Outcome, Terminal, View, ViewControl};
use pencere_wire::base64;
use pencere_wire::bundle::Digest;
use serde_json::json;

mod common;

use common::{Pane, TOKEN, WITHIN, page, wait_for, web_views};

const MARKER: &str = "PENCERE_RESUME_CHILD";
const SECRET: &str = "dummy-token-replace-me";

/// The program: only when the test started itself as one.
#[test]
fn resume_child() {
    let Ok(mode) = std::env::var(MARKER) else {
        return;
    };
    let control = ViewControl::new();
    match mode.as_str() {
        "named" => control.resume_with(["tool", "the place"]),
        "never" => control.do_not_resume(),
        _ => {}
    }
    let mut options = Options::new()
        .view(View::web(page()))
        .program("resume")
        .control(control);
    // Its input is a pipe: the view is on the controlling terminal, as a filter's is.
    if mode == "piped" {
        options = options.terminal(Terminal::controlling().expect("a controlling terminal"));
    }
    let outcome = pencere::serve(options).expect("served");
    assert!(matches!(outcome, Outcome::Closed(_)), "{outcome:?}");
    // Nothing the program starts from here on has the token.
    assert_eq!(std::env::var_os("OSC7577_TOKEN"), None);
    let told = Command::new("sh")
        .args(["-c", "printf %s \"${OSC7577_TOKEN-none}\""])
        .output()
        .expect("sh runs");
    if mode != "without" {
        assert_eq!(String::from_utf8_lossy(&told.stdout), "none");
    }
}

/// The program, killed if the test fails before it has ended.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the program as `mode` on the pane, takes its view and lets it be shown.
fn shown(pane: &mut Pane, mode: &str) -> Program {
    let slave = pane.slave;
    let mut command = Command::new(std::env::current_exe().expect("this test's own file"));
    command
        .args(["--exact", "resume_child", "--nocapture", "--test-threads=1"])
        .env(MARKER, mode)
        .env_remove("OSC7577_TOKEN");
    if mode != "without" {
        command.env("OSC7577_TOKEN", SECRET);
    }
    let piped = mode == "piped";
    command.stdin(if piped {
        Stdio::piped()
    } else {
        Stdio::inherit()
    });
    // SAFETY: runs in the child between fork and exec, with calls that are safe there: the pty
    // becomes its controlling terminal and its standard streams.
    unsafe {
        command.pre_exec(move || {
            libc::setsid();
            libc::ioctl(slave, libc::TIOCSCTTY as _, 0);
            for fd in i32::from(piped)..3 {
                libc::dup2(slave, fd);
            }
            if slave > 2 {
                libc::close(slave);
            }
            Ok(())
        });
    }
    let mut program = Program(command.spawn().expect("the program starts"));
    if let Some(mut input) = program.0.stdin.take() {
        input.write_all(b"from a pipe\n").expect("the pipe");
    }
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN, &web_views());
    let open = pane.expect("open");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    program
}

/// The bodies of the reports the program has written, each checked against its `mac`.
fn reports(pane: &Pane) -> Vec<String> {
    let text = pane.text();
    text.split("\x1b]7577;")
        .skip(1)
        .map(|rest| {
            let body = rest.split("\x1b\\").next().expect("an end");
            let (signed, mac) = body.rsplit_once(":mac=").expect("a mac");
            let expected = Digest::of(format!("{signed}:{SECRET}").as_bytes()).to_string();
            assert_eq!(mac, expected, "{body}");
            signed.to_owned()
        })
        .collect()
}

/// The value of `key` in the report `body`.
fn value<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.split(':')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

/// The arguments of the report `body`.
fn argv(body: &str) -> Vec<String> {
    let argv = value(body, "argv").unwrap_or_else(|| panic!("no argv in {body}"));
    argv.split(',')
        .map(|word| {
            let bytes = base64::decode(word.as_bytes()).expect("base64");
            String::from_utf8(bytes).expect("text")
        })
        .collect()
}

/// Waits for the program to end well, reading what it writes and answering its `bye`.
fn ended(pane: &mut Pane, mut program: Program) {
    let until = Instant::now() + WITHIN;
    loop {
        while let Some(frame) = pane.next_within(Duration::from_millis(20)) {
            if frame.kind == "bye" {
                pane.send("closed", Some(frame.id), &json!({ "reason": "program" }));
            }
        }
        if let Some(status) = program.0.try_wait().expect("the program") {
            while pane.read_some(Duration::from_millis(20)) {}
            assert!(status.success(), "{status}: {:?}", pane.text());
            return;
        }
        assert!(Instant::now() < until, "the program does not end");
    }
}

/// Waits for the first report.
fn told(pane: &mut Pane) {
    wait_for("a report", || {
        pane.read_some(Duration::from_millis(20));
        pane.text().contains(":mac=") && pane.text().ends_with("\x1b\\")
    });
}

/// The view is closed by the person at the terminal.
fn close(pane: &mut Pane) {
    pane.send("closed", None, &json!({ "reason": "user" }));
}

#[test]
fn the_command_is_told_while_the_view_is_up_and_taken_back_when_the_person_closes_it() {
    let mut pane = Pane::new();
    let program = shown(&mut pane, "own");
    told(&mut pane);
    let first = reports(&pane).remove(0);
    assert_eq!(
        value(&first, "pid"),
        Some(program.0.id().to_string().as_str())
    );
    let words = argv(&first);
    assert_eq!(
        words.first().map(String::as_str),
        std::env::current_exe().expect("a path").to_str()
    );
    assert_eq!(
        words.get(1..3),
        Some(&["--exact".to_owned(), "resume_child".to_owned()][..])
    );
    let here = std::env::current_dir().expect("a directory");
    assert_eq!(
        value(&first, "cwd"),
        Some(base64::encode(here.to_str().expect("text").as_bytes()).as_str())
    );
    close(&mut pane);
    ended(&mut pane, program);
    let all = reports(&pane);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(value(all.last().expect("two"), "clear"), Some("1"));
    // The token itself is never written.
    assert!(!pane.text().contains(SECRET), "{:?}", pane.text());
}

#[test]
fn a_hangup_and_a_sigterm_leave_the_command_with_the_terminal() {
    for signal in [libc::SIGHUP, libc::SIGTERM] {
        let mut pane = Pane::new();
        let program = shown(&mut pane, "own");
        told(&mut pane);
        let pid = libc::pid_t::try_from(program.0.id()).expect("a pid");
        // SAFETY: signals the program this test started.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
        ended(&mut pane, program);
        let all = reports(&pane);
        assert_eq!(all.len(), 1, "signal {signal}: {all:?}");
        assert!(value(&all[0], "argv").is_some(), "{all:?}");
    }
}

#[test]
fn a_program_names_its_own_command_or_asks_not_to_be_brought_back() {
    let mut pane = Pane::new();
    let program = shown(&mut pane, "named");
    told(&mut pane);
    close(&mut pane);
    ended(&mut pane, program);
    let all = reports(&pane);
    assert_eq!(argv(&all[0]), ["tool", "the place"]);
    assert_eq!(all.len(), 2, "{all:?}");

    let mut pane = Pane::new();
    let program = shown(&mut pane, "never");
    told(&mut pane);
    close(&mut pane);
    ended(&mut pane, program);
    let all = reports(&pane);
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(value(&all[0], "clear"), Some("1"));
}

#[test]
fn nothing_is_written_without_a_token_or_with_input_from_a_pipe() {
    for mode in ["without", "piped"] {
        let mut pane = Pane::new();
        let program = shown(&mut pane, mode);
        // What the program writes once its view is taken has gone by the time it answers this.
        close(&mut pane);
        ended(&mut pane, program);
        assert!(!pane.text().contains("7577"), "{mode}: {:?}", pane.text());
    }
}

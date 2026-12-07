//! `pencere.handoff`: the app gives the terminal to a program, and takes it back.
//!
//! The library does it ([`pencere::ViewControl::hand_off`]): the view is closed and the terminal
//! given back, the program runs with the terminal as its own and in the foreground, as a shell runs a
//! command, and when it ends the same `serve` shows its view again. An editor that opens the person's
//! shell in its pane works this way: `exit` brings the editor back. With no view up the program runs
//! all the same, with the terminal the app is not using.
//!
//! The app waits while the program runs, in the task that asked, and the loop goes on: timers run, and
//! the processes the app started are read.

use std::collections::HashMap;
use std::os::unix::process::ExitStatusExt as _;
use std::process::Stdio;
use std::rc::Rc;

use mlua::{Function, MultiValue, Table, Value};
use pencere::HandOffResult;

use super::core::Core;
use super::failure::{Failure, machine_failure};

/// `handoff{ argv = {...}, cwd =, env = }` (or the argv itself): runs the program in the
/// terminal, on a thread of its own, and calls `done` with how it ended: `{ code =, signal =, view =,
/// reason = }` (`view`: whether the view is shown again; `reason`: why not).
pub fn handoff(core: &Rc<Core>, spec: Table, done: Function) -> mlua::Result<()> {
    super::options::check("handoff", &spec)?;
    let argv: Vec<String> = match spec.get::<Option<Vec<String>>>("argv")? {
        Some(argv) => argv,
        None => spec
            .sequence_values::<String>()
            .collect::<mlua::Result<_>>()?,
    };
    let Some((program, rest)) = argv.split_first() else {
        return Err(super::fault(
            "handoff needs `argv`, a list: the program and then its arguments",
        ));
    };
    let mut command = core.world.command(program);
    command
        .args(rest)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if let Some(cwd) = spec.get::<Option<String>>("cwd")? {
        command.current_dir(core.world.path(&cwd));
    }
    if let Some(env) = spec.get::<Option<HashMap<String, String>>>("env")? {
        command.envs(env);
    }
    let control = core.control.clone();
    let program = program.clone();
    super::work::start(core, done, None, move |_| {
        let refuse = |code: &'static str, message: &str| Failure::new(code, message);
        let (ended, view, reason) = match control.hand_off(command).wait() {
            HandOffResult::Returned(ended) => (ended, true, None),
            HandOffResult::NoView {
                status: Some(ended),
                no_view,
            } => (
                ended,
                false,
                Some(super::serve::reason_name(no_view.reason)),
            ),
            HandOffResult::NoView { status: None, .. } => {
                return Err(refuse(
                    "busy",
                    "handoff: the terminal did not close the view, so the program was not run",
                ));
            }
            HandOffResult::Unsupported => {
                return Err(refuse(
                    "unsupported",
                    "handoff: this terminal cannot close the view for the program (it does not list dismiss), so it cannot be given the terminal",
                ));
            }
            HandOffResult::Busy => {
                return Err(refuse(
                    "busy",
                    "handoff: the terminal is given to another program already",
                ));
            }
            _ => {
                return Err(refuse(
                    "busy",
                    "handoff: the view cannot be closed now (the terminal has not opened it yet, or it is already being closed)",
                ));
            }
        };
        let status = ended.map_err(|why| machine_failure("handoff", &program, &why))?;
        let (code, signal) = (status.code(), status.signal());
        Ok(Box::new(move |lua| {
            let table = lua.create_table()?;
            table.set("code", code)?;
            table.set("signal", signal)?;
            table.set("view", view)?;
            table.set("reason", reason)?;
            Ok(MultiValue::from_iter([Value::Table(table)]))
        }))
    });
    Ok(())
}

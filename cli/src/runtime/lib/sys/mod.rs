//! `sys`: what the machine is doing, as numbers that only add up.
//!
//! Every function is a snapshot. A reading that is a rate (the share of a core that was busy, the bytes
//! a second) is the difference of two snapshots over the time between them, and the caller takes it: so
//! any number of callers can read at any interval, and none of them shortens the interval of another. A
//! field the system does not give to this user is left out (it is `nil`). The lists that read many files
//! or ask the system for each mount wait (they run off the loop); the others are a handful of reads.
//!
//! The numbers come from the system's own files and calls, no library between: `/proc` and `/sys` on
//! Linux (read below by `linux`, which is built on every system so that its tests run on each, against a
//! tree of files made for them), and the kernel's calls on macOS.

mod linux;
#[cfg(target_os = "macos")]
mod macos;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;

use mlua::{Function, Lua, MultiValue, Table, Value};

use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{self, Reply};

/// A value a reading is made of: what the app gets as a number, a text (the bytes as they are), a list
/// or a table.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Val {
    Num(f64),
    Text(Vec<u8>),
    List(Vec<Val>),
    Rec(Vec<(&'static str, Val)>),
}

impl From<f64> for Val {
    fn from(number: f64) -> Self {
        Self::Num(number)
    }
}

impl From<u64> for Val {
    fn from(number: u64) -> Self {
        Self::Num(number as f64)
    }
}

impl From<u32> for Val {
    fn from(number: u32) -> Self {
        Self::Num(f64::from(number))
    }
}

impl From<i64> for Val {
    fn from(number: i64) -> Self {
        Self::Num(number as f64)
    }
}

impl From<i32> for Val {
    fn from(number: i32) -> Self {
        Self::Num(f64::from(number))
    }
}

impl From<usize> for Val {
    fn from(number: usize) -> Self {
        Self::Num(number as f64)
    }
}

impl From<&str> for Val {
    fn from(text: &str) -> Self {
        Self::Text(text.as_bytes().to_vec())
    }
}

impl From<String> for Val {
    fn from(text: String) -> Self {
        Self::Text(text.into_bytes())
    }
}

impl From<Vec<u8>> for Val {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Text(bytes)
    }
}

impl From<Vec<Val>> for Val {
    fn from(list: Vec<Val>) -> Self {
        Self::List(list)
    }
}

impl Val {
    /// A member of a table, if this is one and has it.
    #[cfg(test)]
    pub(super) fn get(&self, key: &str) -> Option<&Val> {
        match self {
            Self::Rec(members) => members
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn num(&self) -> Option<f64> {
        match self {
            Self::Num(number) => Some(*number),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> Option<String> {
        match self {
            Self::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn list(&self) -> &[Val] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }

    fn lua(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Num(number) => Value::Number(number),
            Self::Text(bytes) => Value::String(lua.create_string(&bytes)?),
            Self::List(items) => {
                let list = lua.create_table_with_capacity(items.len(), 0)?;
                for item in items {
                    list.push(item.lua(lua)?)?;
                }
                Value::Table(list)
            }
            Self::Rec(members) => {
                let table = lua.create_table_with_capacity(0, members.len())?;
                for (name, value) in members {
                    table.set(name, value.lua(lua)?)?;
                }
                Value::Table(table)
            }
        })
    }
}

/// A table being made: a field the system did not give is not put in it.
#[derive(Default)]
pub(super) struct Rec(Vec<(&'static str, Val)>);

impl Rec {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn put(mut self, key: &'static str, value: impl Into<Val>) -> Self {
        self.0.push((key, value.into()));
        self
    }

    pub(super) fn maybe<T: Into<Val>>(self, key: &'static str, value: Option<T>) -> Self {
        match value {
            Some(value) => self.put(key, value),
            None => self,
        }
    }

    pub(super) fn done(self) -> Val {
        Val::Rec(self.0)
    }
}

/// What a reading could not do.
#[derive(Debug)]
pub(super) enum Fault {
    /// A file or a call of the machine failed.
    Io(PathBuf, std::io::Error),
    /// The system does not have what the reading is made of.
    Unsupported(String),
}

impl Fault {
    fn failure(self, what: &str) -> Failure {
        match self {
            Self::Io(path, why) => machine_failure(what, &path, &why),
            Self::Unsupported(words) => Failure::new("unsupported", format!("{what}: {words}")),
        }
    }
}

/// What the machine is asked: the same ten questions on each system.
pub(super) trait Machine: Sync {
    fn info(&self) -> Result<Val, Fault>;
    /// The processors' times since boot (without when they were read).
    fn cpu(&self) -> Result<Val, Fault>;
    fn memory(&self) -> Result<Val, Fault>;
    fn load(&self) -> Result<Val, Fault>;
    fn network(&self) -> Result<Val, Fault>;
    fn disks(&self) -> Result<Val, Fault>;
    fn volumes(&self) -> Result<Val, Fault>;
    fn processes(&self, argv: bool) -> Result<Val, Fault>;
    /// Who a process is: none where there is no such process.
    fn process(&self, pid: i32) -> Result<Option<Val>, Fault>;
    /// Who a process is, and what it runs with.
    fn detail(&self, pid: i32) -> Result<Option<Val>, Fault>;
    fn listening(&self, protocol: Option<Protocol>, uid: Option<u32>) -> Result<Val, Fault>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Protocol {
    Tcp,
    Udp,
}

#[cfg(target_os = "linux")]
fn machine() -> &'static dyn Machine {
    static ROOT: OnceLock<linux::Root> = OnceLock::new();
    ROOT.get_or_init(linux::Root::real)
}

#[cfg(target_os = "macos")]
fn machine() -> &'static dyn Machine {
    &macos::Mac
}

/// What is not read on a system that has no reader.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
struct Unread;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl Unread {
    fn fault<T>() -> Result<T, Fault> {
        Err(Fault::Unsupported(
            "the machine's readings are not given on this system".to_owned(),
        ))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl Machine for Unread {
    fn info(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn cpu(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn memory(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn load(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn network(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn disks(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn volumes(&self) -> Result<Val, Fault> {
        Self::fault()
    }
    fn processes(&self, _: bool) -> Result<Val, Fault> {
        Self::fault()
    }
    fn process(&self, _: i32) -> Result<Option<Val>, Fault> {
        Self::fault()
    }
    fn detail(&self, _: i32) -> Result<Option<Val>, Fault> {
        Self::fault()
    }
    fn listening(&self, _: Option<Protocol>, _: Option<u32>) -> Result<Val, Fault> {
        Self::fault()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn machine() -> &'static dyn Machine {
    &Unread
}

fn reply(value: Val) -> Reply {
    Box::new(move |lua| Ok(MultiValue::from_iter([value.lua(lua)?])))
}

/// A process number: a whole number from 1.
fn pid_of(what: &str, number: f64) -> mlua::Result<i32> {
    if number.fract() == 0.0 && (1.0..=f64::from(i32::MAX)).contains(&number) {
        Ok(number as i32)
    } else {
        Err(crate::runtime::fault(format!(
            "{what}: the first argument is the number of a process (a whole number from 1)"
        )))
    }
}

/// An option that is true or false (or not given).
fn flag(options: &Option<Table>, what: &str, key: &str) -> mlua::Result<bool> {
    let Some(options) = options else {
        return Ok(false);
    };
    match options.get::<Value>(key)? {
        Value::Nil => Ok(false),
        Value::Boolean(on) => Ok(on),
        _ => Err(crate::runtime::fault(format!(
            "{what}: {key} is true or false"
        ))),
    }
}

/// A reading that is quick: made on the loop.
fn at_once(
    lua: &Lua,
    name: &'static str,
    read: impl Fn() -> Result<Val, Fault> + 'static,
) -> mlua::Result<Function> {
    lua.create_function(move |lua, ()| match read() {
        Ok(value) => value.lua(lua),
        Err(fault) => Err(fault.failure(name).raise()),
    })
}

/// A reading that waits: made on a thread of its own, and given up on where the task is.
fn waits(
    lua: &Lua,
    core: &Rc<Core>,
    name: &'static str,
    read: impl Fn() -> Result<Val, Fault> + Send + Clone + 'static,
) -> mlua::Result<Function> {
    let at = Rc::clone(core);
    lua.create_function(move |_, done: Function| {
        let read = read.clone();
        Ok(work::start(&at, done, None, move |_| {
            read().map(reply).map_err(|fault| fault.failure(name))
        }))
    })
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // sys.info(): what the machine is; read once.
    static INFO: OnceLock<Val> = OnceLock::new();
    table.set(
        "info",
        at_once(lua, "sys.info", || {
            if let Some(known) = INFO.get() {
                return Ok(known.clone());
            }
            let read = machine().info()?;
            Ok(INFO.get_or_init(|| read).clone())
        })?,
    )?;
    // sys.cpu(): { at, total = {..}, cores = { {..} } }, when it was read on the app's own clock.
    let at = Rc::clone(core);
    table.set(
        "cpu",
        lua.create_function(move |lua, ()| {
            let moment = at.world.monotonic();
            match machine().cpu() {
                Ok(Val::Rec(mut members)) => {
                    members.insert(0, ("at", Val::Num(moment)));
                    Val::Rec(members).lua(lua)
                }
                Ok(other) => other.lua(lua),
                Err(fault) => Err(fault.failure("sys.cpu").raise()),
            }
        })?,
    )?;
    table.set("memory", at_once(lua, "sys.memory", || machine().memory())?)?;
    table.set("load", at_once(lua, "sys.load", || machine().load())?)?;
    table.set(
        "network",
        at_once(lua, "sys.network", || machine().network())?,
    )?;
    table.set(
        "disks",
        waits(lua, core, "sys.disks", || machine().disks())?,
    )?;
    table.set(
        "volumes",
        waits(lua, core, "sys.volumes", || machine().volumes())?,
    )?;
    // sys.processes({ argv }): waits
    let at = Rc::clone(core);
    table.set(
        "processes",
        lua.create_function(move |_, (done, options): (Function, Option<Table>)| {
            let what = "sys.processes";
            if let Some(options) = &options {
                crate::runtime::options::check(what, options)?;
            }
            let argv = flag(&options, what, "argv")?;
            Ok(work::start(&at, done, None, move |_| {
                machine()
                    .processes(argv)
                    .map(reply)
                    .map_err(|fault| fault.failure(what))
            }))
        })?,
    )?;
    // sys.process(pid): who it is, at once; none where there is no such process
    table.set(
        "process",
        lua.create_function(|lua, (pid, options): (f64, Option<Table>)| {
            let what = "sys.process";
            if let Some(options) = &options {
                crate::runtime::options::check(what, options)?;
            }
            flag(&options, what, "detail")?;
            let pid = pid_of(what, pid)?;
            match machine().process(pid) {
                Ok(Some(value)) => value.lua(lua),
                Ok(None) => Ok(Value::Nil),
                Err(fault) => Err(fault.failure(what).raise()),
            }
        })?,
    )?;
    // sys.process(pid, { detail = true }): waits
    let at = Rc::clone(core);
    table.set(
        "process_detail",
        lua.create_function(
            move |_, (done, pid, options): (Function, f64, Option<Table>)| {
                let what = "sys.process";
                if let Some(options) = &options {
                    crate::runtime::options::check(what, options)?;
                }
                let pid = pid_of(what, pid)?;
                Ok(work::start(&at, done, None, move |_| {
                    match machine().detail(pid) {
                        Ok(Some(value)) => Ok(reply(value)),
                        Ok(None) => {
                            let nothing: Reply =
                                Box::new(|_| Ok(MultiValue::from_iter([Value::Nil])));
                            Ok(nothing)
                        }
                        Err(fault) => Err(fault.failure(what)),
                    }
                }))
            },
        )?,
    )?;
    // sys.listening({ protocol, uid }): waits
    let at = Rc::clone(core);
    table.set(
        "listening",
        lua.create_function(move |_, (done, options): (Function, Option<Table>)| {
            let what = "sys.listening";
            let mut protocol = None;
            let mut uid = None;
            if let Some(options) = &options {
                crate::runtime::options::check(what, options)?;
                protocol = match options.get::<Option<mlua::String>>("protocol")? {
                    None => None,
                    Some(name) => match &*name.as_bytes() {
                        b"tcp" => Some(Protocol::Tcp),
                        b"udp" => Some(Protocol::Udp),
                        _ => {
                            return Err(crate::runtime::fault(format!(
                                "{what}: protocol is \"tcp\" or \"udp\""
                            )));
                        }
                    },
                };
                uid = match options.get::<Option<f64>>("uid")? {
                    None => None,
                    Some(n) if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n) => {
                        Some(n as u32)
                    }
                    Some(_) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: uid is a whole number from 0"
                        )));
                    }
                };
            }
            Ok(work::start(&at, done, None, move |_| {
                machine()
                    .listening(protocol, uid)
                    .map(reply)
                    .map_err(|fault| fault.failure(what))
            }))
        })?,
    )?;
    Ok(table)
}

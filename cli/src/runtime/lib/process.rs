//! What the app does with the programs of the machine that it did not start itself: finds one, signals
//! one, asks for the signals sent to the app, and the priority of one.

use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::rc::Rc;

use mlua::{Function, Lua, Table, Value};

use crate::runtime::core::Core;
use crate::runtime::signals::{self, Hook};

/// The first of `PATH` (as the app has it) that holds an executable file of that name, or the file named,
/// where the name has a slash in it.
fn which(core: &Core, name: &[u8]) -> Option<PathBuf> {
    let executable = |path: &PathBuf| {
        std::fs::metadata(path).is_ok_and(|meta| {
            use std::os::unix::fs::PermissionsExt as _;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        })
    };
    if name.is_empty() {
        return None;
    }
    if name.contains(&b'/') {
        let path = core.world.path(name);
        return executable(&path).then_some(path);
    }
    let paths = core.world.var("PATH")?;
    paths
        .split(|byte| *byte == b':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| core.world.path(dir).join(std::ffi::OsStr::from_bytes(name)))
        .find(executable)
}

/// When the process began, as seconds since 1970, or nothing where the system does not say.
fn started_at(pid: libc::pid_t) -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name of the program is in parentheses and may hold spaces: what follows the last one is fields.
        let after = stat.get(stat.rfind(')')? + 2..)?;
        let ticks: f64 = after.split(' ').nth(19)?.parse().ok()?;
        let boot: f64 = std::fs::read_to_string("/proc/stat")
            .ok()?
            .lines()
            .find_map(|line| line.strip_prefix("btime "))?
            .trim()
            .parse()
            .ok()?;
        // SAFETY: asks the system a number, nothing else.
        let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
        (per_second > 0.0).then(|| boot + ticks / per_second)
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: fills a struct of ours that the system sizes.
        unsafe {
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
            let got =
                libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
            (got == size).then(|| info.pbi_start_tvsec as f64 + info.pbi_start_tvusec as f64 / 1e6)
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

fn signal_number(value: &Value) -> mlua::Result<libc::c_int> {
    match value {
        Value::Integer(n) => Ok(*n as libc::c_int),
        Value::Number(n) => Ok(*n as libc::c_int),
        Value::String(name) => {
            let name = name.to_string_lossy().to_lowercase();
            let name = name.trim_start_matches("sig");
            match name {
                "kill" => Ok(libc::SIGKILL),
                "stop" => Ok(libc::SIGSTOP),
                "cont" => Ok(libc::SIGCONT),
                other => signals::number_of(other).ok_or_else(|| {
                    crate::runtime::fault(format!(
                        "process.signal: {other:?} is not a signal this knows (term, kill, int, hup, quit, usr1, usr2, stop, cont)"
                    ))
                }),
            }
        }
        _ => Err(crate::runtime::fault(
            "process.signal takes a signal's name or number",
        )),
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let at = Rc::clone(core);
    table.set(
        "which",
        lua.create_function(
            move |lua, name: mlua::String| match which(&at, &name.as_bytes()) {
                Some(path) => Ok(Value::String(
                    lua.create_string(path.as_os_str().as_bytes())?,
                )),
                None => Ok(Value::Nil),
            },
        )?,
    )?;
    table.set(
        "signal",
        lua.create_function(|_, (pid, signal, started): (f64, Value, Option<f64>)| {
            // A group or "every process" is not a pid: only one process is signalled.
            if !(pid.is_finite() && pid >= 2.0 && pid.fract() == 0.0 && pid <= f64::from(i32::MAX))
            {
                return Err(crate::runtime::fault(
                    "process.signal: the first argument is the number of one process (2 or more)",
                ));
            }
            let pid = pid as libc::pid_t;
            let signal = signal_number(&signal)?;
            if let Some(started) = started {
                // A number that was taken again by another program is not the one that was meant.
                match started_at(pid) {
                    Some(actual) if (actual - started).abs() <= 2.0 => {}
                    _ => return Ok(false),
                }
            }
            // SAFETY: a signal to one process.
            if unsafe { libc::kill(pid, signal) } == 0 {
                return Ok(true);
            }
            let why = io::Error::last_os_error();
            match why.raw_os_error() {
                Some(libc::ESRCH) => Ok(false),
                _ => Err(crate::runtime::failure::machine(
                    "process.signal",
                    pid.to_string(),
                    &why,
                )),
            }
        })?,
    )?;
    table.set(
        "priority",
        lua.create_function(|_, (pid, nice): (f64, Option<f64>)| {
            if !(pid.is_finite() && pid >= 1.0 && pid.fract() == 0.0 && pid <= f64::from(i32::MAX))
            {
                return Err(crate::runtime::fault(
                    "process.priority: the first argument is the number of one process",
                ));
            }
            let pid = pid as libc::id_t;
            let fail = |why: io::Error| {
                crate::runtime::failure::machine("process.priority", pid.to_string(), &why)
            };
            match nice {
                Some(nice) => {
                    // SAFETY: sets a number of one process.
                    let done = unsafe {
                        libc::setpriority(
                            libc::PRIO_PROCESS,
                            pid,
                            nice.clamp(-20.0, 19.0) as libc::c_int,
                        )
                    };
                    if done != 0 {
                        return Err(fail(io::Error::last_os_error()));
                    }
                    Ok(nice.clamp(-20.0, 19.0).trunc())
                }
                None => {
                    // -1 is a nice value as well as the failure: the error number tells which.
                    // SAFETY: reads the error number that the call sets.
                    unsafe {
                        *errno_location() = 0;
                    }
                    // SAFETY: asks a number of one process.
                    let got = unsafe { libc::getpriority(libc::PRIO_PROCESS, pid) };
                    // SAFETY: reads the error number the call set.
                    let error = unsafe { *errno_location() };
                    if got == -1 && error != 0 {
                        return Err(fail(io::Error::from_raw_os_error(error)));
                    }
                    Ok(f64::from(got))
                }
            }
        })?,
    )?;
    let at = Rc::clone(core);
    table.set(
        "on_signal",
        lua.create_function(move |_, (name, func): (mlua::String, Function)| {
            let name = name.to_string_lossy();
            let signal = match name.as_str() {
                "term" | "hup" | "int" | "usr1" | "usr2" => signals::number_of(&name),
                _ => None,
            };
            let Some(signal) = signal else {
                return Err(crate::runtime::fault(format!(
                    "process.on_signal: the first argument is \"term\", \"hup\", \"int\", \"usr1\" or \"usr2\", not {name:?}"
                )));
            };
            let id = at.id();
            signals::install(signal);
            at.signals.borrow_mut().push(Hook { id, signal, func });
            Ok(id)
        })?,
    )?;
    let at = Rc::clone(core);
    table.set(
        "signal_off",
        lua.create_function(move |_, id: u64| {
            let mut hooks = at.signals.borrow_mut();
            let Some(index) = hooks.iter().position(|hook| hook.id == id) else {
                return Ok(false);
            };
            let hook = hooks.remove(index);
            if !hooks.iter().any(|other| other.signal == hook.signal) {
                signals::restore(hook.signal);
            }
            Ok(true)
        })?,
    )?;
    let at = Rc::clone(core);
    table.set(
        "signal_on",
        lua.create_function(move |_, id: u64| {
            Ok(at.signals.borrow().iter().any(|hook| hook.id == id))
        })?,
    )?;
    table.set("pid", std::process::id())?;
    table.set(
        "exe",
        std::env::current_exe()
            .ok()
            .map(|path| lua.create_string(path.as_os_str().as_bytes()))
            .transpose()?,
    )?;
    Ok(table)
}

#[cfg(target_os = "linux")]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: the address of this thread's error number.
    unsafe { libc::__errno_location() }
}

#[cfg(target_os = "macos")]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: the address of this thread's error number.
    unsafe { libc::__error() }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn errno_location() -> *mut libc::c_int {
    std::ptr::NonNull::dangling().as_ptr()
}

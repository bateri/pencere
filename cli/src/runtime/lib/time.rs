//! `time`: the clock, and the timers that wake the loop.

use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mlua::{Function, Lua, Table, UserData, UserDataMethods};

use crate::runtime::core::Core;

fn seconds(value: f64, what: &str) -> mlua::Result<Duration> {
    Duration::try_from_secs_f64(value)
        .map_err(|_| crate::runtime::fault(format!("{what}: {value} is not a number of seconds")))
}

/// `time.now`, `time.monotonic`, `time.after`, `time.every`: functions of the table the prelude is
/// given (the timers they return are the loop's).
pub(super) fn natives(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    native.set(
        "now",
        lua.create_function(|_, ()| {
            Ok(SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |since| since.as_secs_f64()))
        })?,
    )?;
    let started = Instant::now();
    native.set(
        "monotonic",
        lua.create_function(move |_, ()| Ok(started.elapsed().as_secs_f64()))?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "after",
        lua.create_function(move |_, (after, func): (f64, Function)| {
            let after = seconds(after, "time.after")?;
            let id = hold.add_timer(after, None, func);
            Ok(TimerHandle {
                id,
                core: hold.weak(),
            })
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "every",
        lua.create_function(move |_, (every, func): (f64, Function)| {
            let every = seconds(every, "time.every")?;
            if every.is_zero() {
                return Err(crate::runtime::fault(
                    "time.every: the time between two runs is more than 0 seconds",
                ));
            }
            let id = hold.add_timer(every, Some(every), func);
            Ok(TimerHandle {
                id,
                core: hold.weak(),
            })
        })?,
    )?;
    Ok(())
}

/// A timer the app started.
struct TimerHandle {
    id: u64,
    core: std::rc::Weak<Core>,
}

impl UserData for TimerHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // timer:cancel(): whether it was still waiting.
        methods.add_method("cancel", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.cancel_timer(this.id)))
        });
        methods.add_method("active", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.has_timer(this.id)))
        });
    }
}

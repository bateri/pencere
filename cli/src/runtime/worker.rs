//! `worker`: the app's module in an interpreter of its own, on a thread of its own.
//!
//! A worker is a loop like the app's: its own `Core` and `Lua`, the library without what only the app has
//! (`serve`, `files`, `handoff`, `close_view`, `host` and the reading of standard input), its own thread. It
//! loads the app's module once; each call the app makes is handed to it as an event, and runs there as a
//! task, so that while one waits the others run. What crosses is a copy (`Plain`): the app and the worker
//! share nothing else.
//!
//! The app's end of a call is a job of `work` that someone else does: the worker tells how it ended with the
//! same event a job off the loop does, and how far it has got with the same flag. A call that is given up on
//! reaches the worker twice: as an event (the call's task is cancelled where it waits) and, for a call that
//! computes and so takes no event, through the interpreter's interrupt hook, which raises `cancelled` in the
//! coroutine of the call.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt as _;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value, VmState};
use pencere::ViewControl;

use super::core::{Core, Exit, Log};
use super::events::{Event, Events, Inbox, channel_pair};
use super::failure::{CODES, Failure};
use super::work::{self, Cancel, Ended, Hooks};
use super::world::{Env, World};
use crate::files::Files;

/// The most interpreters one `worker.start` makes.
const MOST: usize = 64;

/// How long a worker's loop waits for anything when nothing is due.
const LONGEST_WAIT: Duration = Duration::from_secs(3600);

/// How deep a value that crosses may be nested.
const DEEP: usize = 100;

// ---- the copy -----------------------------------------------------------------------------------

/// A value as it crosses between the app and a worker: a copy that holds nothing of Lua.
enum Plain {
    Nil,
    Bool(bool),
    Integer(i64),
    Number(f64),
    Bytes(Vec<u8>),
    Table(Vec<(Plain, Plain)>),
}

impl Plain {
    /// Copies `value`; the words of the failure say where in it the value that cannot cross is.
    fn of(value: &Value) -> Result<Self, String> {
        let mut path = String::new();
        let mut above = HashSet::new();
        Self::copy(value, &mut path, &mut above, 0)
    }

    fn copy(
        value: &Value,
        path: &mut String,
        above: &mut HashSet<*const c_void>,
        depth: usize,
    ) -> Result<Self, String> {
        let refused = |what: &str, path: &str| {
            Err(format!(
                "{what} cannot cross to or from a worker{}",
                if path.is_empty() {
                    String::new()
                } else {
                    format!(" (at {path})")
                }
            ))
        };
        Ok(match value {
            Value::Nil => Self::Nil,
            Value::Boolean(flag) => Self::Bool(*flag),
            Value::Integer(number) => Self::Integer(*number),
            Value::Number(number) => Self::Number(*number),
            Value::String(text) => Self::Bytes(text.as_bytes().to_vec()),
            Value::Table(table) => {
                if depth >= DEEP {
                    return refused("a value nested more than 100 deep", path);
                }
                let pointer = value.to_pointer();
                if !above.insert(pointer) {
                    return refused("a table that holds itself", path);
                }
                let mut pairs = Vec::new();
                for pair in table.pairs::<Value, Value>() {
                    let (key, item) = pair.map_err(|why| why.to_string())?;
                    let before = path.len();
                    match &key {
                        Value::String(name) => {
                            path.push('.');
                            path.push_str(&String::from_utf8_lossy(&name.as_bytes()));
                        }
                        Value::Integer(number) => path.push_str(&format!("[{number}]")),
                        Value::Number(number) => path.push_str(&format!("[{number}]")),
                        _ => {}
                    }
                    let key_copy = Self::copy(&key, path, above, depth + 1)?;
                    let item_copy = Self::copy(&item, path, above, depth + 1)?;
                    path.truncate(before);
                    pairs.push((key_copy, item_copy));
                }
                above.remove(&pointer);
                Self::Table(pairs)
            }
            Value::Function(_) => return refused("a function", path),
            Value::UserData(_) | Value::LightUserData(_) => return refused("a handle", path),
            Value::Thread(_) => return refused("a coroutine", path),
            other => return refused(other.type_name(), path),
        })
    }

    /// The value, made in the interpreter that is to hold it.
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Nil => Value::Nil,
            Self::Bool(flag) => Value::Boolean(flag),
            Self::Integer(number) => Value::Integer(number),
            Self::Number(number) => Value::Number(number),
            Self::Bytes(bytes) => Value::String(lua.create_string(&bytes)?),
            Self::Table(pairs) => {
                let table = lua.create_table_with_capacity(0, pairs.len())?;
                for (key, item) in pairs {
                    table.raw_set(key.into_lua(lua)?, item.into_lua(lua)?)?;
                }
                Value::Table(table)
            }
        })
    }
}

// ---- the interrupt ------------------------------------------------------------------------------

/// How long after it has raised `cancelled` in a call the hook leaves the call alone, so that what the
/// call does on the way out (its own cleanup, the worker's telling how it ended) is not cut as well. A call that
/// is still computing after it (it caught the error and went on) is raised in at every call and turn of a loop
/// from then, until the error comes out of where it was caught.
const QUIET: Duration = Duration::from_millis(100);

/// What the app tells the interpreter of a worker from its own thread: which calls are asked to end, and
/// that the worker is being stopped.
#[derive(Default)]
pub struct Cancels {
    /// Whether any request is waiting: the hook looks at this and nothing else when none is.
    any: AtomicBool,
    requests: Mutex<Requests>,
    /// The worker is being stopped: every call that computes is ended.
    stopping: AtomicBool,
    /// The thread of the worker has ended, or has stopped taking what it is handed: a call handed to it from
    /// now is not taken, and is answered by whoever handed it.
    gone: AtomicBool,
}

#[derive(Default)]
struct Requests {
    /// The calls asked to end, each with the moment the hook first raised in it (none until it has).
    asked: HashMap<u64, Option<Instant>>,
    /// The calls whose function has read `job.cancelled` as true: it ends itself, and is not interrupted.
    acknowledged: HashSet<u64>,
}

impl Cancels {
    fn requests(&self) -> MutexGuard<'_, Requests> {
        self.requests.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refresh(&self, requests: &Requests) {
        self.any.store(
            !requests.asked.is_empty() || self.stopping.load(Ordering::Acquire),
            Ordering::Release,
        );
    }

    /// Asks for the call to be ended where it runs, if it is running.
    pub fn ask(&self, call: u64) {
        let mut requests = self.requests();
        if requests.acknowledged.contains(&call) {
            return;
        }
        requests.asked.entry(call).or_insert(None);
        self.refresh(&requests);
    }

    /// The function of the call has seen that it is given up: what it does next is its own, and the hook leaves it.
    fn acknowledge(&self, call: u64) {
        let mut requests = self.requests();
        requests.acknowledged.insert(call);
        requests.asked.remove(&call);
        self.refresh(&requests);
    }

    /// Lets go of what is known of the call (it has ended).
    pub fn forget(&self, call: u64) {
        let mut requests = self.requests();
        requests.acknowledged.remove(&call);
        requests.asked.remove(&call);
        self.refresh(&requests);
    }

    /// Whether the hook is to raise in the call now: it was asked to end, and either it has not been raised in
    /// yet or it has been for longer than `QUIET` and is going on.
    fn due(&self, call: u64) -> bool {
        let mut requests = self.requests();
        match requests.asked.get_mut(&call) {
            Some(raised @ None) => {
                *raised = Some(Instant::now());
                true
            }
            Some(Some(at)) => at.elapsed() >= QUIET,
            None => false,
        }
    }

    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.any.store(true, Ordering::Release);
    }

    fn mark_gone(&self) {
        self.gone.store(true, Ordering::SeqCst);
    }

    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }
}

/// The name of the table, in the registry of the worker's interpreter, that says which call each of its
/// coroutines runs (weak: a coroutine that is gone is not held).
const CALLS: &str = "pencere.worker.calls";

/// The name of the table, in the same registry, that holds the state of the task of each of those coroutines:
/// its `shield` says whether what it does now is not to be cut.
const STATES: &str = "pencere.worker.states";

/// Whether the task of the coroutine is shielded: it is finishing what must not be cut (a `task.shield`, the
/// release of a wait that was cancelled, the worker's own end of a call).
fn shielded(lua: &Lua, thread: &mlua::Thread) -> mlua::Result<bool> {
    let states: Table = lua.named_registry_value(STATES)?;
    let state: Option<Table> = states.raw_get(thread.clone())?;
    Ok(match state {
        Some(state) => state.raw_get::<Option<i64>>("shield")?.unwrap_or(0) > 0,
        None => false,
    })
}

/// Makes the table of calls and sets the hook: a coroutine whose call was asked to end raises `cancelled`
/// at the next call or turn of a loop it makes. (The coroutine of the loop itself is none of the calls: it
/// is never ended this way.)
fn interruptible(lua: &Lua, cancels: &Arc<Cancels>) -> mlua::Result<Table> {
    let calls = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    calls.set_metatable(Some(weak))?;
    lua.set_named_registry_value(CALLS, calls.clone())?;
    let states = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.set("__mode", "k")?;
    states.set_metatable(Some(weak))?;
    lua.set_named_registry_value(STATES, states)?;
    let cancels = Arc::clone(cancels);
    lua.set_interrupt(move |lua| {
        if !cancels.any.load(Ordering::Acquire) {
            return Ok(VmState::Continue);
        }
        let calls: Table = lua.named_registry_value(CALLS)?;
        let thread = lua.current_thread();
        let call: Option<u64> = calls.raw_get(thread.clone())?;
        if let Some(call) = call
            && (cancels.stopping.load(Ordering::Acquire)
                // A call that is shielded is raised in where the shield ends, if it was asked to end by then:
                // what it is finishing (a write, the release of a wait) is not cut by the hook.
                || (!shielded(lua, &thread)? && cancels.due(call)))
        {
            return Err(Failure::new("cancelled", "cancelled").raise());
        }
        Ok(VmState::Continue)
    });
    Ok(calls)
}

// ---- the worker's side --------------------------------------------------------------------------

/// A call the worker has begun and not ended: who is waiting for it.
struct Pending {
    app: Events,
    cancel: Cancel,
    inflight: Arc<Mutex<HashSet<u64>>>,
}

/// What the Lua of a worker gave the loop of it, and what the loop has begun.
struct State {
    call: RefCell<Option<Function>>,
    cancel: RefCell<Option<Function>>,
    main: RefCell<Option<Function>>,
    pending: RefCell<HashMap<u64, Pending>>,
    cancels: Arc<Cancels>,
    ready: Sender<Result<(), Failure>>,
    said_ready: Cell<bool>,
    module: String,
}

thread_local! {
    /// The state of the worker whose thread this is.
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn state() -> Option<Rc<State>> {
    STATE.with(|state| state.borrow().clone())
}

/// What the app hands the worker to begin a call.
struct Request {
    job: u64,
    name: String,
    params: Plain,
    app: Events,
    cancel: Cancel,
    inflight: Arc<Mutex<HashSet<u64>>>,
}

/// A call that was handed to a worker and is not begun: if what holds it is dropped (the worker ended with
/// the call still in its queue, or in what it had taken from it), the app is told the worker is gone, and
/// does not wait for an answer that cannot come.
struct Owed(Option<Request>);

impl Owed {
    fn take(&mut self) -> Option<Request> {
        self.0.take()
    }
}

impl Drop for Owed {
    fn drop(&mut self) {
        let Some(request) = self.0.take() else { return };
        // Whoever stopped the pool has told the app already, and taken the call from what is in flight.
        let owed = request
            .inflight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&request.job);
        if owed {
            request.app.send(Event::Work {
                id: request.job,
                ended: Err(closed()),
            });
        }
    }
}

/// The failure a call that has not got its answer ends with, where the worker is gone.
fn closed() -> Failure {
    Failure::new("closed", "worker: the worker has stopped")
}

/// A failure as the worker's Lua made it of an error: `{ code, message, path?, errno?, at?, kind? }`.
fn failure_of(value: &Value) -> Failure {
    let Value::Table(table) = value else {
        return Failure::new("internal", "worker: the call failed");
    };
    let code: String = table.get("code").unwrap_or_else(|_| "internal".to_owned());
    let message: String = table.get("message").unwrap_or_default();
    let mut failure = match CODES.iter().find(|known| **known == code) {
        Some(known) => Failure::new(known, message),
        None => Failure::carried(code, message),
    };
    if let Ok(Some(path)) = table.get::<Option<mlua::String>>("path") {
        failure = failure.path(std::ffi::OsStr::from_bytes(&path.as_bytes()));
    }
    if let Ok(errno) = table.get::<Option<i32>>("errno") {
        failure = failure.errno(errno);
    }
    if let Ok(Some(at)) = table.get::<Option<usize>>("at") {
        failure = failure.at(at);
    }
    if let Ok(Some(kind)) = table.get::<Option<String>>("kind") {
        failure = failure.kind(kind);
    }
    failure
}

/// What a worker's own functions are to its Lua (`native.in_worker`).
fn in_worker(lua: &Lua, state: &Rc<State>, calls: Table) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let held = Rc::clone(state);
    table.set(
        "install",
        lua.create_function(move |_, lib: Table| {
            *held.main.borrow_mut() = Some(lib.get("main")?);
            *held.call.borrow_mut() = Some(lib.get("call")?);
            *held.cancel.borrow_mut() = Some(lib.get("cancel")?);
            Ok(())
        })?,
    )?;
    let held = Rc::clone(state);
    table.set(
        "module",
        lua.create_function(move |_, ()| Ok(held.module.clone()))?,
    )?;
    let held = Rc::clone(state);
    table.set(
        "ready",
        lua.create_function(move |_, (ok, why): (bool, Option<Value>)| {
            if held.said_ready.replace(true) {
                return Ok(());
            }
            let told = if ok {
                Ok(())
            } else {
                Err(why.as_ref().map_or_else(
                    || Failure::new("internal", "worker: it could not be made"),
                    failure_of,
                ))
            };
            let _ = held.ready.send(told);
            Ok(())
        })?,
    )?;
    let table_of_calls = calls.clone();
    table.set(
        "enter",
        lua.create_function(move |lua, (id, task): (u64, Table)| {
            table_of_calls.raw_set(lua.current_thread(), id)?;
            let states: Table = lua.named_registry_value(STATES)?;
            states.raw_set(lua.current_thread(), task)
        })?,
    )?;
    let held = Rc::clone(state);
    table.set(
        "leave",
        lua.create_function(move |lua, id: u64| {
            calls.raw_set(lua.current_thread(), Value::Nil)?;
            let states: Table = lua.named_registry_value(STATES)?;
            states.raw_set(lua.current_thread(), Value::Nil)?;
            held.cancels.forget(id);
            Ok(())
        })?,
    )?;
    let held = Rc::clone(state);
    table.set(
        "finish",
        lua.create_function(move |_, (id, ok, value): (u64, bool, Value)| {
            let Some(pending) = held.pending.borrow_mut().remove(&id) else {
                return Ok(());
            };
            let ended: Ended = if ok {
                match Plain::of(&value) {
                    Ok(plain) => Ok(Box::new(move |lua: &Lua| {
                        Ok(MultiValue::from_iter([plain.into_lua(lua)?]))
                    })),
                    Err(why) => Err(Failure::new(
                        "invalid",
                        format!("worker: the result: {why}"),
                    )),
                }
            } else if pending.cancel.why() == Some("stopped") {
                // The app's `progress` answered `false`: the call ends as stopped, whatever it ended with.
                Err(Failure::new("stopped", "stopped"))
            } else {
                Err(failure_of(&value))
            };
            pending
                .inflight
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            pending.app.send(Event::Work { id, ended });
            Ok(())
        })?,
    )?;
    Ok(table)
}

/// The `job` a function of the worker is given: `job:progress(value)` tells the app how far it has got (the
/// latest of what is told is heard, none is waited for) and `job.cancelled` says whether the app has given the
/// call up (a function that has read it as true ends itself, and is not interrupted).
fn job_of(lua: &Lua, cancel: &Cancel, cancels: &Arc<Cancels>, call: u64) -> mlua::Result<Table> {
    let job = lua.create_table()?;
    let told = cancel.clone();
    job.set(
        "progress",
        lua.create_function(move |_, (_job, value): (Table, Value)| {
            let plain =
                Plain::of(&value).map_err(|why| super::fault(format!("job:progress: {why}")))?;
            told.report(Box::new(move |lua| plain.into_lua(lua)));
            Ok(())
        })?,
    )?;
    let watched = cancel.clone();
    let cancels = Arc::clone(cancels);
    let meta = lua.create_table()?;
    meta.set(
        "__index",
        lua.create_function(move |_, (_job, key): (Table, mlua::String)| {
            Ok(if &*key.as_bytes() == b"cancelled" {
                let given_up = watched.why().is_some();
                if given_up {
                    cancels.acknowledge(call);
                }
                Value::Boolean(given_up)
            } else {
                Value::Nil
            })
        })?,
    )?;
    job.set_metatable(Some(meta))?;
    Ok(job)
}

/// Begins a call, on the worker's thread: its function runs as a task of its own.
fn begin(core: &Core, mut owed: Owed) {
    let Some(request) = owed.take() else { return };
    let Some(state) = state() else {
        drop(Owed(Some(request)));
        return;
    };
    let Request {
        job,
        name,
        params,
        app,
        cancel,
        inflight,
    } = request;
    let Some(call) = state.call.borrow().clone() else {
        app.send(Event::Work {
            id: job,
            ended: Err(Failure::new("internal", "worker: the module is not loaded")),
        });
        return;
    };
    let lua = core.lua();
    let made = (|| {
        let table = job_of(lua, &cancel, &state.cancels, job)?;
        let name = lua.create_string(&name)?;
        Ok::<_, mlua::Error>(vec![
            Value::Number(job as f64),
            Value::String(name),
            params.into_lua(lua)?,
            Value::Table(table),
        ])
    })();
    match made {
        Ok(args) => {
            state.pending.borrow_mut().insert(
                job,
                Pending {
                    app,
                    cancel,
                    inflight,
                },
            );
            core.callback(call, args);
        }
        Err(why) => {
            inflight
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&job);
            app.send(Event::Work {
                id: job,
                ended: Err(Failure::new("invalid", format!("worker: {why}"))),
            });
        }
    }
}

/// A call is given up on: its task is cancelled where it waits (where it computes, the hook of the
/// interpreter has been asked already).
fn cancel_call(core: &Core, job: u64) {
    let Some(state) = state() else { return };
    let cancel = state.cancel.borrow().clone();
    if let Some(cancel) = cancel
        && let Err(why) = cancel.call::<()>(Value::Number(job as f64))
    {
        core.log.error(&format!("pencere: {why}"));
    }
    if !state.pending.borrow().contains_key(&job) {
        state.cancels.forget(job);
    }
}

/// What a thread of a worker is made of.
struct Spec {
    files: Files,
    args: Vec<std::ffi::OsString>,
    name: String,
    env: Option<Env>,
    module: String,
    app: Events,
    to: Events,
    inbox: Inbox,
    cancels: Arc<Cancels>,
    ready: Sender<Result<(), Failure>>,
    /// Dropped when the thread ends: the app waits on the other end for the programs of the worker to be ended.
    ended: Sender<()>,
}

/// The thread of a worker, until it is stopped.
fn run(spec: Spec) {
    let Spec {
        files,
        args,
        name,
        env,
        module,
        app,
        to,
        inbox,
        cancels,
        ready,
        ended,
    } = spec;
    let core = Rc::new_cyclic(|me| {
        Core::new(
            Lua::new(),
            to,
            inbox,
            files,
            args,
            name,
            Log::forwarding(app.clone()),
            ViewControl::new(),
            Arc::new(Mutex::new(None)),
            Arc::new(AtomicBool::new(false)),
            me.clone(),
            Rc::new(World::new(env)),
            None,
        )
    });
    let state = Rc::new(State {
        call: RefCell::new(None),
        cancel: RefCell::new(None),
        main: RefCell::new(None),
        pending: RefCell::new(HashMap::new()),
        cancels: Arc::clone(&cancels),
        ready: ready.clone(),
        said_ready: Cell::new(false),
        module,
    });
    STATE.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&state)));
    // A panic in the interpreter or the loop is the end of the worker, and what follows (the calls told it is
    // gone) is done all the same: the app must not wait for the answers of a thread that is no more.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let started = (|| -> mlua::Result<()> {
            let lua = core.lua();
            let calls = interruptible(lua, &cancels)?;
            let native = super::lib::natives(lua, &core)?;
            native.set("in_worker", in_worker(lua, &state, calls)?)?;
            let begin = super::prepare(&core, native, Vec::new())?;
            let main =
                state.main.borrow().clone().ok_or_else(|| {
                    mlua::Error::runtime("the worker's library was not installed")
                })?;
            begin.call::<()>(main)
        })();
        match started {
            Err(why) => {
                if !state.said_ready.replace(true) {
                    let _ = ready.send(Err(Failure::new("internal", format!("worker: {why}"))));
                }
            }
            Ok(()) => {
                while core.exit().is_none() {
                    core.turn(LONGEST_WAIT);
                }
            }
        }
    }));
    // What is handed to the thread from here is not taken (whoever hands it sees that), and what was handed and
    // not taken is let go of, which tells the app (`Owed`): the thread ends with nothing left that it owes.
    cancels.mark_gone();
    core.discard_events();
    // Whatever was asked and not answered is told the worker is gone.
    let pending: Vec<(u64, Pending)> = state.pending.borrow_mut().drain().collect();
    for (id, pending) in pending {
        pending
            .inflight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        pending.app.send(Event::Work {
            id,
            ended: Err(closed()),
        });
    }
    if !state.said_ready.replace(true) {
        let _ = ready.send(Err(closed()));
    }
    core.stop_children();
    core.clear();
    STATE.with(|slot| *slot.borrow_mut() = None);
    drop(ended);
}

// ---- the app's side -----------------------------------------------------------------------------

/// A thread of a worker, as the app holds it.
struct Slot {
    to: Events,
    cancels: Arc<Cancels>,
    /// The calls handed to it and not answered, by the number of the job.
    inflight: Arc<Mutex<HashSet<u64>>>,
}

pub struct Pool {
    slots: Vec<Slot>,
    stopped: Cell<bool>,
    /// Each thread's end: the other side of what it drops when it ends.
    ends: RefCell<Vec<Receiver<()>>>,
}

impl Pool {
    /// The thread with the fewest calls on it (the first, where they are as many).
    fn pick(&self) -> Option<&Slot> {
        self.slots
            .iter()
            .filter(|slot| !slot.cancels.is_gone())
            .min_by_key(|slot| {
                slot.inflight
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .len()
            })
    }

    /// Ends the threads: what they were asked and have not answered is told they are gone.
    fn stop(&self, app: &Events) {
        if self.stopped.replace(true) {
            return;
        }
        for slot in &self.slots {
            slot.cancels.stop();
            slot.to
                .send(Event::Run(Box::new(|core| core.end(Exit::Done(0)))));
            let left: Vec<u64> = slot
                .inflight
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain()
                .collect();
            for id in left {
                app.send(Event::Work {
                    id,
                    ended: Err(closed()),
                });
            }
        }
    }

    /// The app is over: the threads are stopped and, for a moment at most, waited for, so that the programs they
    /// started are ended with them (what computes without end is not waited for).
    pub fn end_with_app(&self, app: &Events, within: Duration) {
        self.stop(app);
        let until = Instant::now() + within;
        for end in self.ends.borrow().iter() {
            let left = until.saturating_duration_since(Instant::now());
            if matches!(
                end.recv_timeout(left),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                return;
            }
        }
    }
}

/// A worker the app holds: `start` makes it, `opening` waits until the module is loaded in each thread of it.
struct Worker {
    core: Weak<Core>,
    events: Events,
    pool: Rc<Pool>,
    ready: RefCell<Vec<Receiver<Result<(), Failure>>>>,
}

impl Worker {
    fn core(&self) -> mlua::Result<Rc<Core>> {
        self.core
            .upgrade()
            .ok_or_else(|| super::fault("worker: the app has ended"))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.pool.stop(&self.events);
    }
}

impl UserData for Worker {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // worker:opening(done): waits until the module is loaded in every thread
        methods.add_method("opening", |_, this, done: Function| {
            let readies = std::mem::take(&mut *this.ready.borrow_mut());
            let core = this.core()?;
            Ok(work::start_for_worker(&core, done, move |cancel| {
                for ready in readies {
                    loop {
                        if let Some(why) = cancel.why() {
                            return Err(Failure::new(why, "worker.start: it was given up"));
                        }
                        match ready.recv_timeout(Duration::from_millis(20)) {
                            Ok(Ok(())) => break,
                            Ok(Err(failure)) => return Err(failure),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                                return Err(closed());
                            }
                        }
                    }
                }
                let reply: work::Reply = Box::new(|_| Ok(MultiValue::new()));
                Ok(reply)
            }))
        });
        // worker:calling(done, name, params, progress)
        methods.add_method(
            "calling",
            |_, this, (done, name, params, progress): (Function, mlua::String, Value, Option<Function>)| {
                let what = "worker:call";
                let name = name
                    .to_str()
                    .map_err(|_| super::fault(format!("{what}: the name is text")))?
                    .to_owned();
                let plain = Plain::of(&params)
                    .map_err(|why| super::fault(format!("{what}: the params: {why}")))?;
                if this.pool.stopped.get() {
                    return Err(closed().raise());
                }
                let core = this.core()?;
                let Some(slot) = this.pool.pick() else {
                    return Err(closed().raise());
                };
                let (job, cancel) = work::external(
                    &core,
                    done,
                    Hooks {
                        progress,
                        pieces: None,
                    },
                );
                slot.inflight
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(job);
                // A call that is given up on is told to the thread it is on.
                let (cancels, to) = (Arc::clone(&slot.cancels), slot.to.clone());
                cancel.on_unwanted(move || {
                    cancels.ask(job);
                    to.send(Event::Run(Box::new(move |core| cancel_call(core, job))));
                });
                let owed = Owed(Some(Request {
                    job,
                    name,
                    params: plain,
                    app: this.events.clone(),
                    cancel,
                    inflight: Arc::clone(&slot.inflight),
                }));
                // Where the worker is gone, the event is dropped here and the call is told so by `Owed`.
                slot.to
                    .send(Event::Run(Box::new(move |core| begin(core, owed))));
                // A thread that has ended may still take what is sent to it (nothing has dropped it yet): the
                // call is answered here, unless what dropped it did.
                if slot.cancels.is_gone() {
                    let owed = slot
                        .inflight
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&job);
                    if owed {
                        this.events.send(Event::Work {
                            id: job,
                            ended: Err(closed()),
                        });
                    }
                }
                Ok(job)
            },
        );
        // worker:stop()
        methods.add_method("stop", |_, this, ()| {
            this.pool.stop(&this.events);
            Ok(())
        });
    }
}

pub fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // worker.start(module[, { count }]) -> a worker whose module is not loaded yet (`opening` waits for that)
    let at = Rc::clone(core);
    table.set(
        "start",
        lua.create_function(move |_, (module, options): (mlua::String, Option<Table>)| {
            let what = "worker.start";
            let module = module
                .to_str()
                .map_err(|_| super::fault(format!("{what}: the module is a name (text)")))?
                .to_owned();
            let mut count = 1usize;
            if let Some(options) = &options {
                super::options::check(what, options)?;
                if let Some(wanted) = options.get::<Option<f64>>("count")? {
                    if !(wanted.fract() == 0.0 && (1.0..=MOST as f64).contains(&wanted)) {
                        return Err(super::fault(format!(
                            "{what}: count is a whole number from 1 to {MOST}"
                        )));
                    }
                    count = wanted as usize;
                }
            }
            let mut slots = Vec::new();
            let mut readies = Vec::new();
            let mut ends = Vec::new();
            for _ in 0..count {
                let (to, inbox) = channel_pair()
                    .map_err(|why| Failure::new("io", format!("{what}: {why}")).raise())?;
                let cancels = Arc::new(Cancels::default());
                let (ready, heard) = channel();
                let (ended, end) = channel();
                let spec = Spec {
                    files: at.files.share(),
                    args: at.args.clone(),
                    name: at.name.clone(),
                    env: at.world.env_for_worker(),
                    module: module.clone(),
                    app: at.events.clone(),
                    to: to.clone(),
                    inbox,
                    cancels: Arc::clone(&cancels),
                    ready,
                    ended,
                };
                std::thread::Builder::new()
                    .name("pencere-worker".into())
                    .stack_size(8 << 20)
                    .spawn(move || run(spec))
                    .map_err(|why| {
                        Failure::new("io", format!("{what}: a thread could not be made: {why}"))
                            .raise()
                    })?;
                slots.push(Slot {
                    to,
                    cancels,
                    inflight: Arc::default(),
                });
                readies.push(heard);
                ends.push(end);
            }
            let pool = Rc::new(Pool {
                slots,
                stopped: Cell::new(false),
                ends: RefCell::new(ends),
            });
            // The app's end stops the workers that are still held by then (one kept in a global is).
            let mut known = at.workers.borrow_mut();
            known.retain(|pool| pool.strong_count() > 0);
            known.push(Rc::downgrade(&pool));
            Ok(Worker {
                core: Rc::downgrade(&at),
                events: at.events.clone(),
                pool,
                ready: RefCell::new(readies),
            })
        })?,
    )?;
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_call_that_computes_is_ended_where_it_runs_and_the_interpreter_goes_on() {
        let lua = Lua::new();
        let cancels = Arc::new(Cancels::default());
        let calls = interruptible(&lua, &cancels).expect("a hook");
        let spin = lua
            .create_thread(
                lua.load("local n = 0 while true do n = n + 1 end")
                    .into_function()
                    .expect("a function"),
            )
            .expect("a thread");
        let other = lua
            .create_thread(
                lua.load("local n = 0 for i = 1, 100000 do n = n + i end return n")
                    .into_function()
                    .expect("a function"),
            )
            .expect("a thread");
        calls.raw_set(spin.clone(), 1_u64).expect("set");
        calls.raw_set(other.clone(), 2_u64).expect("set");
        let asker = {
            let cancels = Arc::clone(&cancels);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                cancels.ask(1);
            })
        };
        let began = Instant::now();
        let ended = spin.resume::<()>(());
        asker.join().expect("the asker ended");
        let why = ended.expect_err("the call was ended").to_string();
        assert!(why.contains("cancelled"), "{why}");
        assert!(began.elapsed() < Duration::from_secs(5));
        // The call that was not asked about runs to its end, and the interpreter is whole.
        assert_eq!(other.resume::<u64>(()).expect("it runs"), 5_000_050_000);
        assert_eq!(lua.load("return 1 + 1").eval::<i64>().expect("it runs"), 2);
    }
}

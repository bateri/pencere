//! Work that runs off the loop.
//!
//! What may take long, or never end (a disk that does not answer, a terminal that is behind, a
//! program that is waited for), is done on a thread of its own so that the one thread that runs Lua
//! goes on with the others. The app asks for it with a function to be called when it is over; the
//! thread tells the loop how it ended, and the loop calls that function as a callback, which is what
//! wakes the task that waits.
//!
//! A job is cancelled by raising its flag, which the thread looks at when it can: what a system call
//! holds cannot be ended, only left, and the app is not held for it. A job that is given up on is
//! forgotten by the loop at once (the app does not wait for it to end), and what it says after is
//! dropped.
//!
//! A job says how far it has got with [`Cancel::report`]: the loop tells the app's `progress` the
//! latest of what was said, never waits for it, and a `progress` that answers `false` stops the job
//! (it raises `stopped` where the job looks, as cancelling the task raises `cancelled`).
//!
//! A job that gives pieces of what it found as it goes (a walk of a tree) hands them over with
//! [`Cancel::deliver`]: each is given to the app's function in the order it was made, the job waits
//! where the loop is behind, and a function that answers `false` stops it.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use mlua::{Function, Lua, MultiValue, Value};

use super::core::Core;
use super::events::{Event, Events};
use super::failure::Failure;

/// What a job gives back, made on the loop's thread (where Lua is) from what the thread knew.
pub type Reply = Box<dyn FnOnce(&Lua) -> mlua::Result<MultiValue> + Send>;

/// How a job ended: what it gives back, or the failure.
pub type Ended = Result<Reply, Failure>;

/// How far a job has got, made on the loop's thread for the app's `progress`.
pub type Progress = Box<dyn FnOnce(&Lua) -> mlua::Result<Value> + Send>;

const WANTED: u8 = 0;
const CANCELLED: u8 = 1;
const STOPPED: u8 = 2;

/// What a job looks at to know that it is not wanted any more, and tells how far it has got by.
#[derive(Clone)]
pub struct Cancel {
    state: Arc<AtomicU8>,
    latest: Arc<Mutex<Option<Progress>>>,
    told: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<Progress>>>,
    loop_of: Option<(Events, u64)>,
    /// What is to be done when the job is not wanted any more (a thing that is in a call that does not
    /// look at the flag, and is ended from outside).
    hooks: Arc<Mutex<Vec<Hook>>>,
}

type Hook = Box<dyn FnOnce() + Send>;

/// How many pieces a job may have handed over that the loop has not taken yet.
const AHEAD: usize = 8;

impl Cancel {
    fn new(events: Events, id: u64) -> Self {
        Self {
            state: Arc::new(AtomicU8::new(WANTED)),
            latest: Arc::default(),
            told: Arc::default(),
            queue: Arc::default(),
            loop_of: Some((events, id)),
            hooks: Arc::default(),
        }
    }

    /// Runs `hook` once, as the job stops being wanted (at once if it is not wanted already): the
    /// way to end what is held in a call that does not look at the flag, as a database's statement
    /// that is interrupted. It runs on the thread that gives the job up; it is not run if the job
    /// ends first and the one who set it has no more use for it (it must check).
    pub fn on_unwanted(&self, hook: impl FnOnce() + Send + 'static) {
        if self.why().is_some() {
            hook();
            return;
        }
        self.hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Box::new(hook));
        if self.why().is_some() {
            self.fire();
        }
    }

    fn fire(&self) {
        let hooks = std::mem::take(&mut *self.hooks.lock().unwrap_or_else(PoisonError::into_inner));
        for hook in hooks {
            hook();
        }
    }

    /// The code of the failure that ends a job that is not wanted: `cancelled` where the task gave it
    /// up, `stopped` where its `progress` answered `false`; nothing while it is wanted.
    pub fn why(&self) -> Option<&'static str> {
        match self.state.load(Ordering::SeqCst) {
            CANCELLED => Some("cancelled"),
            STOPPED => Some("stopped"),
            _ => None,
        }
    }

    fn raise(&self) {
        let raised = self
            .state
            .compare_exchange(WANTED, CANCELLED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if raised {
            self.fire();
        }
    }

    fn stop(&self) {
        let stopped = self
            .state
            .compare_exchange(WANTED, STOPPED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if stopped {
            self.fire();
        }
    }

    /// Says how far the job has got: the app's `progress` is told the latest of what was said.
    pub fn report(&self, progress: Progress) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(progress);
        if !self.told.swap(true, Ordering::SeqCst)
            && let Some((events, id)) = &self.loop_of
        {
            events.send(Event::WorkProgress { id: *id });
        }
    }

    /// Hands over a piece of what the job found, to be given to the app's `on_entries` in order; waits
    /// while the loop is behind. Gives `false` where the job is not wanted any more.
    pub fn deliver(&self, piece: Progress) -> bool {
        loop {
            if self.why().is_some() {
                return false;
            }
            let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
            if queue.len() < AHEAD {
                queue.push_back(piece);
                break;
            }
            drop(queue);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if let Some((events, id)) = &self.loop_of {
            events.send(Event::WorkProgress { id: *id });
        }
        true
    }

    fn next_piece(&self) -> Option<Progress> {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }

    fn take(&self) -> Option<Progress> {
        self.told.store(false, Ordering::SeqCst);
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// A job the loop waits for: the function it calls when the job is over, its flag, and the app's
/// `progress`.
pub struct Job {
    /// A call a worker does, which has a loop and a clock of its own to wait on (see [`workers_only`]).
    worker: bool,
    done: Function,
    cancel: Cancel,
    progress: Option<Function>,
    pieces: Option<Function>,
}

/// The functions of the app a job tells as it goes.
#[derive(Default)]
pub struct Hooks {
    /// Told how far it has got (the latest, never waited for).
    pub progress: Option<Function>,
    /// Given what the job found, piece by piece.
    pub pieces: Option<Function>,
}

pub type Jobs = HashMap<u64, Job>;

/// Whether the jobs there are, and there are some, are all calls a worker does: what a test's clock is let
/// flow for, as a worker's own time is waited on.
pub fn workers_only(jobs: &Jobs) -> bool {
    !jobs.is_empty() && jobs.values().all(|job| job.worker)
}

/// A reply of one value.
pub fn value<T: mlua::IntoLua + Send + 'static>(value: T) -> Reply {
    Box::new(move |lua| Ok(MultiValue::from_iter([value.into_lua(lua)?])))
}

/// Runs `job` on a thread of its own; `done` is called, on the loop, with what it gave back, or
/// with nothing and the failure as the text `guarded` reads. Gives the number of the job.
pub fn start(
    core: &Core,
    done: Function,
    progress: Option<Function>,
    job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
) -> u64 {
    start_with(
        core,
        done,
        Hooks {
            progress,
            pieces: None,
        },
        job,
    )
}

/// As `start`, with the functions of the app the job tells as it goes.
pub fn start_with(
    core: &Core,
    done: Function,
    hooks: Hooks,
    job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
) -> u64 {
    spawn(core, done, hooks, false, job)
}

/// As `start`, for a job that waits for a worker (`worker:opening`): what a test's clock is let flow for.
pub fn start_for_worker(
    core: &Core,
    done: Function,
    job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
) -> u64 {
    spawn(core, done, Hooks::default(), true, job)
}

fn spawn(
    core: &Core,
    done: Function,
    hooks: Hooks,
    worker: bool,
    job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
) -> u64 {
    let (id, cancel) = register(core, done, hooks, worker);
    let events = core.events.clone();
    let flag = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name("pencere-work".into())
        .spawn(move || {
            // A job that panics ends as a failure: the task that waits for it must not wait for ever.
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&flag)))
                .unwrap_or_else(|_| Err(Failure::new("internal", "the work failed unexpectedly")));
            events.send(Event::Work { id, ended });
        });
    if spawned.is_err() {
        core.events.send(Event::Work {
            id,
            ended: Err(Failure::new(
                "io",
                "a thread to do the work could not be made",
            )),
        });
    }
    id
}

/// A job that is done by someone else, who tells how it ended (`Event::Work` with the number) and how far
/// it has got (the flag): a worker's call. Gives the number and the flag.
pub fn external(core: &Core, done: Function, hooks: Hooks) -> (u64, Cancel) {
    register(core, done, hooks, true)
}

fn register(core: &Core, done: Function, hooks: Hooks, worker: bool) -> (u64, Cancel) {
    let id = core.id();
    let cancel = Cancel::new(core.events.clone(), id);
    core.jobs.borrow_mut().insert(
        id,
        Job {
            worker,
            done,
            cancel: cancel.clone(),
            progress: hooks.progress,
            pieces: hooks.pieces,
        },
    );
    (id, cancel)
}

/// Gives a job up: its flag is raised, and the loop forgets it (what it says after is dropped).
pub fn cancel(core: &Core, id: u64) -> bool {
    match core.jobs.borrow_mut().remove(&id) {
        Some(job) => {
            job.cancel.raise();
            true
        }
        None => false,
    }
}

type Task = Box<dyn FnOnce() + Send>;

/// A thread that does jobs one after another, in the order they were given: what must keep its
/// order (what is pushed to one subscription) goes through one.
pub struct Lane {
    sender: Sender<Task>,
}

impl Lane {
    pub fn new() -> std::io::Result<Self> {
        let (sender, receiver) = channel::<Task>();
        std::thread::Builder::new()
            .name("pencere-lane".into())
            .spawn(move || {
                // Ends when the lane is dropped and what it was given is done. A job that goes wrong does not
                // end it: the jobs after it are still done, and each tells the loop how it ended.
                while let Ok(task) = receiver.recv() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                }
            })?;
        Ok(Self { sender })
    }

    /// As `start`, after the jobs that were given before.
    pub fn start(
        &self,
        core: &Core,
        done: Function,
        job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
    ) -> u64 {
        let (id, cancel) = register(core, done, Hooks::default(), false);
        let events = core.events.clone();
        let sent = self.sender.send(Box::new(move || {
            let ended = match cancel.why() {
                Some(code) => Err(Failure::new(code, code)),
                None => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&cancel)))
                    .unwrap_or_else(|_| {
                        Err(Failure::new("internal", "the work failed unexpectedly"))
                    }),
            };
            events.send(Event::Work { id, ended });
        }));
        if sent.is_err() {
            // The thread of the lane is gone: the task that waits must not wait for ever.
            core.events.send(Event::Work {
                id,
                ended: Err(Failure::new("internal", "the work failed unexpectedly")),
            });
        }
        id
    }
}

/// A job is over: its function is told, as a callback.
pub fn on_done(core: &Core, lua: &Lua, id: u64, ended: Ended) {
    let Some(job) = core.jobs.borrow_mut().remove(&id) else {
        return;
    };
    // What the app's functions said while the job ran has been heard before this (the loop takes the events in
    // the order they were sent): a job that was told to stop ends as stopped, even if it was over by then.
    let ended = match ended {
        Ok(_) if job.cancel.why() == Some("stopped") => Err(Failure::new("stopped", "stopped")),
        other => other,
    };
    let args = match ended {
        Ok(reply) => reply(lua).map(|values| values.into_iter().collect::<Vec<Value>>()),
        Err(failure) => lua
            .create_string(failure.marked())
            .map(|text| vec![Value::Nil, Value::String(text)]),
    };
    match args {
        Ok(args) => core.callback(job.done, args),
        Err(why) => core.log.error(&format!("pencere: {why}")),
    }
}

/// A job said how far it has got: the app's `progress` is told the latest of it; one that answers
/// `false` stops the job.
pub fn on_progress(core: &Core, lua: &Lua, id: u64) {
    let (progress, pieces, cancel) = match core.jobs.borrow().get(&id) {
        Some(job) => (job.progress.clone(), job.pieces.clone(), job.cancel.clone()),
        None => return,
    };
    while let Some(piece) = cancel.next_piece() {
        // Pieces are taken whether or not the app listens, so that the job is not held for them.
        let Some(pieces) = &pieces else {
            continue;
        };
        if cancel.why().is_some() {
            continue;
        }
        match piece(lua).and_then(|value| pieces.call::<Value>(value)) {
            Ok(Value::Boolean(false)) => cancel.stop(),
            Ok(_) => {}
            Err(why) => {
                core.log.error(&format!("pencere: {why}"));
                cancel.stop();
            }
        }
    }
    let Some(told) = cancel.take() else {
        return;
    };
    let Some(progress) = progress else {
        return;
    };
    let answer = told(lua).and_then(|value| progress.call::<Value>(value));
    match answer {
        Ok(Value::Boolean(false)) => cancel.stop(),
        Ok(_) => {}
        Err(why) => {
            core.log.error(&format!("pencere: {why}"));
            cancel.stop();
        }
    }
}

/// The functions the prelude wraps.
pub fn natives(lua: &Lua, core: &Rc<Core>, native: &mlua::Table) -> mlua::Result<()> {
    let hold = Rc::clone(core);
    native.set(
        "work_cancel",
        lua.create_function(move |_, id: u64| Ok(cancel(&hold, id)))?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use super::*;

    /// The loop is told how each job of a lane ended: the one that panicked as a failure, and the next as it was
    /// done, on the same lane.
    #[test]
    fn a_job_of_a_lane_that_panics_ends_as_a_failure_and_the_lane_goes_on() {
        let core = super::super::core::bare();
        let lua = core.lua();
        // What each job's function was called with.
        let told: Rc<RefCell<Vec<String>>> = Rc::default();
        lua.globals()
            .set(
                "told",
                lua.create_function({
                    let told = Rc::clone(&told);
                    move |_, (first, second): (Value, Value)| {
                        let text = |value: &Value| match value {
                            Value::String(text) => text.to_string_lossy().to_string(),
                            Value::Integer(number) => number.to_string(),
                            _ => "nothing".to_owned(),
                        };
                        told.borrow_mut()
                            .push(format!("{} {}", text(&first), text(&second)));
                        Ok(())
                    }
                })
                .expect("a function"),
            )
            .expect("a global");
        core.set_task(
            lua.load("return function(fn, _, ...) fn(...) end")
                .eval()
                .expect("a runner of tasks"),
        );
        let done: Function = lua.globals().get("told").expect("a function");
        let lane = Lane::new().expect("a lane");
        lane.start(&core, done.clone(), |_| panic!("a job that goes wrong"));
        lane.start(&core, done, |_| Ok(value(7_i64)));
        // Each job tells the loop how it ended; the turns are bounded for the case that one never does.
        for _ in 0..100 {
            if told.borrow().len() == 2 {
                break;
            }
            core.turn(Duration::from_millis(100));
        }
        let told = told.borrow();
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].starts_with("nothing "), "{told:?}");
        assert_eq!(told[1], "7 nothing", "{told:?}");
    }
}

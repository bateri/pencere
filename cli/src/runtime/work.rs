//! Work that runs off the loop.
//!
//! What may take long, or never end (a disk that does not answer, a terminal that is behind, a
//! program that is waited for), is done on a thread of its own so that the one thread that runs Lua
//! goes on with the others. The app asks for it with a function to be called when it is over; the
//! thread tells the loop how it ended, and the loop calls that function as a callback, which is what
//! wakes the task that waits.
//!
//! A job is cancelled by raising its flag, which the thread looks at when it can: what a system call
//! holds cannot be ended, only left, and the app is not held for it.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};

use mlua::{Function, Lua, MultiValue, Value};

use super::core::Core;
use super::events::Event;
use super::failure::Failure;

/// What a job gives back, made on the loop's thread (where Lua is) from what the thread knew.
pub type Reply = Box<dyn FnOnce(&Lua) -> mlua::Result<MultiValue> + Send>;

/// How a job ended: what it gives back, or the failure.
pub type Ended = Result<Reply, Failure>;

/// The flag a job looks at to know that it is not wanted any more.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn raise(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A job the loop waits for: the function it calls when the job is over, and its flag.
pub struct Job {
    done: Function,
    cancel: Cancel,
}

pub type Jobs = HashMap<u64, Job>;

/// A reply of one value.
pub fn value<T: mlua::IntoLua + Send + 'static>(value: T) -> Reply {
    Box::new(move |lua| Ok(MultiValue::from_iter([value.into_lua(lua)?])))
}

/// Runs `job` on a thread of its own; `done` is called, on the loop, with what it gave back, or
/// with nothing and the failure as the text `guarded` reads.
pub fn start(
    core: &Core,
    done: Function,
    job: impl FnOnce(&Cancel) -> Ended + Send + 'static,
) -> u64 {
    let (id, cancel) = register(core, done);
    let events = core.events.clone();
    let flag = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name("pencere-work".into())
        .spawn(move || {
            let ended = job(&flag);
            events.send(Event::Work { id, ended });
        });
    if spawned.is_err() {
        core.jobs.borrow_mut().remove(&id);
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

fn register(core: &Core, done: Function) -> (u64, Cancel) {
    let id = core.id();
    let cancel = Cancel::default();
    core.jobs.borrow_mut().insert(
        id,
        Job {
            done,
            cancel: cancel.clone(),
        },
    );
    (id, cancel)
}

/// Gives a job up: its flag is raised (what it already made is dropped when it ends).
pub fn cancel(core: &Core, id: u64) -> bool {
    match core.jobs.borrow().get(&id) {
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
                // Ends when the lane is dropped and what it was given is done.
                while let Ok(task) = receiver.recv() {
                    task();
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
        let (id, cancel) = register(core, done);
        let events = core.events.clone();
        let sent = self.sender.send(Box::new(move || {
            let ended = if cancel.is_cancelled() {
                Err(Failure::new("cancelled", "cancelled"))
            } else {
                job(&cancel)
            };
            events.send(Event::Work { id, ended });
        }));
        if sent.is_err() {
            core.jobs.borrow_mut().remove(&id);
        }
        id
    }
}

/// A job is over: its function is told, as a callback.
pub fn on_done(core: &Core, lua: &Lua, id: u64, ended: Ended) {
    let Some(job) = core.jobs.borrow_mut().remove(&id) else {
        return;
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

/// The functions the prelude wraps.
pub fn natives(lua: &Lua, core: &Rc<Core>, native: &mlua::Table) -> mlua::Result<()> {
    let hold = Rc::clone(core);
    native.set(
        "work_cancel",
        lua.create_function(move |_, id: u64| Ok(cancel(&hold, id)))?,
    )?;
    Ok(())
}

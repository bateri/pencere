//! The files beside the view's bundle, for an app (specification §8.8 to §8.10): what it attaches to
//! its view for the view to draw, a file the person gave the view, received by its handle, and a
//! file written to the place the person chose in the Save panel. The library's helpers wait for the
//! terminal, so each runs on a thread of its own and tells the loop how far it has got and how it
//! ended; the loop never waits on one.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{SyncSender, sync_channel};

use mlua::{Function, Lua, Table, Value};
use pencere::{FileError, ViewControl, safe_name};

use super::core::Core;
use super::events::{Event, Events};
use super::failure::Failure;

/// A helper that runs: what to tell how far it got, and what to tell how it ended.
pub struct Transfer {
    progress: Option<Function>,
    done: Function,
}

/// The transfers that run, by number.
pub type Transfers = HashMap<u64, Transfer>;

/// How a helper ended, for the loop: what it came to, or the code and the words of its failure.
pub type Ended = Result<serde_json::Value, (String, String)>;

fn ended(result: Result<serde_json::Value, FileError>) -> Ended {
    result.map_err(|why| {
        let code = match &why {
            FileError::Unsupported => "unsupported".to_owned(),
            FileError::Refused(code) => code.clone(),
            FileError::Ended => "ended".to_owned(),
            _ => "io".to_owned(),
        };
        (code, why.to_string())
    })
}

/// Starts `work` on a thread of its own as transfer `id`, telling the loop how it ends.
fn start(
    core: &Core,
    progress: Option<Function>,
    done: Function,
    work: impl FnOnce(&ViewControl, &dyn Fn(u64) -> bool) -> Result<serde_json::Value, FileError>
    + Send
    + 'static,
) -> mlua::Result<()> {
    let id = core.id();
    let told = progress.is_some();
    core.transfers
        .borrow_mut()
        .insert(id, Transfer { progress, done });
    let control = core.control.clone();
    let events: Events = core.events.clone();
    let started = std::thread::Builder::new()
        .name("pencere-file".into())
        .spawn(move || {
            let loop_events = events.clone();
            // The app's `progress` answers before the next piece: `false` stops at this one. A
            // loop that is gone (the app is ending) stops it too.
            let progress = move |bytes: u64| {
                if !told {
                    return true;
                }
                let (answer, answered) = sync_channel(1);
                loop_events.send(Event::FileProgress {
                    id,
                    bytes,
                    detail: None,
                    answer,
                });
                answered.recv().unwrap_or(false)
            };
            let result = ended(work(&control, &progress));
            events.send(Event::FileDone { id, result });
        });
    if let Err(why) = started {
        core.transfers.borrow_mut().remove(&id);
        return Err(super::fault(format!("a file cannot be moved: {why}")));
    }
    Ok(())
}

/// Starts the receiving of a folder as transfer `id`: as [`start`], with a progress that tells how far
/// the folder has come, in files and in bytes, and not the bytes alone.
fn start_folder(
    core: &Core,
    progress: Option<Function>,
    done: Function,
    work: impl FnOnce(
        &ViewControl,
        &dyn Fn(&pencere::FolderProgress) -> bool,
    ) -> Result<serde_json::Value, FileError>
    + Send
    + 'static,
) -> mlua::Result<()> {
    let id = core.id();
    let told = progress.is_some();
    core.transfers
        .borrow_mut()
        .insert(id, Transfer { progress, done });
    let control = core.control.clone();
    let events: Events = core.events.clone();
    let started = std::thread::Builder::new()
        .name("pencere-file".into())
        .spawn(move || {
            let loop_events = events.clone();
            let progress = move |far: &pencere::FolderProgress| {
                if !told {
                    return true;
                }
                let (answer, answered) = sync_channel(1);
                loop_events.send(Event::FileProgress {
                    id,
                    bytes: far.bytes,
                    detail: Some(serde_json::json!({
                        "files": far.files,
                        "bytes": far.bytes,
                        "listed_files": far.listed_files,
                        "listed_bytes": far.listed_bytes,
                        "listed_all": far.listed_all,
                    })),
                    answer,
                });
                answered.recv().unwrap_or(false)
            };
            let result = ended(work(&control, &progress));
            events.send(Event::FileDone { id, result });
        });
    if let Err(why) = started {
        core.transfers.borrow_mut().remove(&id);
        return Err(super::fault(format!("a file cannot be moved: {why}")));
    }
    Ok(())
}

/// What a folder came to, as the app is told: `{ bytes =, files =, folders =, links =, left_out =
/// { { path =, reason = }, ... } }`.
fn folder_sent(sent: &pencere::FolderSent) -> serde_json::Value {
    serde_json::json!({
        "bytes": sent.bytes,
        "files": sent.files,
        "folders": sent.folders,
        "links": sent.links,
        "left_out": sent
            .left_out
            .iter()
            .map(|left| serde_json::json!({ "path": left.path, "reason": left.reason.code() }))
            .collect::<Vec<_>>(),
    })
}

/// What a folder received came to, as the app is told: as [`folder_sent`].
fn folder_received(got: &pencere::FolderReceived) -> serde_json::Value {
    serde_json::json!({
        "bytes": got.bytes,
        "files": got.files,
        "folders": got.folders,
        "links": got.links,
        "left_out": got
            .left_out
            .iter()
            .map(|left| serde_json::json!({ "path": left.path, "reason": left.reason.code() }))
            .collect::<Vec<_>>(),
    })
}

/// What `file_receive_folder` is given: the handle, where to, `progress`, `path` and `done`.
type ReceivingFolder = (String, String, Option<Function>, Option<String>, Function);

/// What `file_receive` is given: the handle, where to, `progress`, `path`, `size`, `replace` and `done`.
type Receiving = (
    String,
    String,
    Option<Function>,
    Option<String>,
    Option<u64>,
    Option<bool>,
    Function,
);

/// The functions of `files` that the prelude wraps (it waits for them without holding the loop).
pub fn natives(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    let hold = Rc::clone(core);
    native.set(
        "file_attach",
        lua.create_function(
            move |_, (what, value, done): (String, mlua::String, Function)| {
                let bytes = value.as_bytes().to_vec();
                let path = hold.world.path(&bytes);
                start(&hold, None, done, move |control, _| {
                    let name = if what == "path" {
                        control.attach_file(&path)?
                    } else {
                        control.attach(bytes)?
                    };
                    Ok(serde_json::Value::String(name))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_detach",
        lua.create_function(move |_, name: String| {
            hold.control.detach(&name);
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_receive",
        lua.create_function(
            move |_, (handle, to, progress, path, size, replace, done): Receiving| {
                let to = hold.world.path(&to);
                // What is there is not replaced unless the app says so (the file is given its name at
                // the end, by a rename, which replaces).
                if replace != Some(true) && std::fs::symlink_metadata(&to).is_ok() {
                    return Err(Failure::new(
                        "exists",
                        format!("files.receive: {}: already exists", to.display()),
                    )
                    .path(&to)
                    .raise());
                }
                start(&hold, progress, done, move |control, progress| {
                    // The path the terminal handed the page, which the page passed on: the file is
                    // the person's, not one of the app's, so it is never joined to the app's directory.
                    let bytes = match path.zip(size) {
                        Some((path, size)) => {
                            control.receive_from(&handle, Path::new(&path), size, &to, progress)?
                        }
                        None => control.receive(&handle, &to, progress)?,
                    };
                    Ok(serde_json::Value::from(bytes))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_receive_folder",
        lua.create_function(
            move |_, (handle, to, progress, path, done): ReceivingFolder| {
                let to = hold.world.path(&to);
                // What is there is never replaced: a folder is given its name by one step that fails
                // where a name is taken.
                if std::fs::symlink_metadata(&to).is_ok() {
                    return Err(Failure::new(
                        "exists",
                        format!("files.receive_folder: {}: already exists", to.display()),
                    )
                    .path(&to)
                    .raise());
                }
                start_folder(&hold, progress, done, move |control, progress| {
                    let got = control.receive_folder(
                        &handle,
                        &to,
                        path.as_deref().map(Path::new),
                        |far| progress(far),
                    )?;
                    Ok(folder_received(&got))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_forget",
        lua.create_function(move |_, handle: String| {
            hold.control.forget(&handle);
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_send",
        lua.create_function(
            move |_, (handle, from, progress, done): (String, String, Option<Function>, Function)| {
                let from = hold.world.path(&from);
                // A save cannot be stopped (the protocol has no word for it): `progress` is told.
                start(&hold, progress, done, move |control, progress| {
                    let bytes = control.send(&handle, &from, |sent| {
                        progress(sent);
                    })?;
                    Ok(serde_json::Value::from(bytes))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_send_folder",
        lua.create_function(
            move |_, (handle, from, progress, done): (String, String, Option<Function>, Function)| {
                let from = hold.world.path(&from);
                // A folder is given up where `progress` says `false`, as a receiving is: what was built
                // is thrown away.
                start(&hold, progress, done, move |control, progress| {
                    let sent = control.send_folder(&handle, &from, progress)?;
                    Ok(folder_sent(&sent))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_send_data",
        lua.create_function(
            move |_, (handle, value, done): (String, mlua::String, Function)| {
                let bytes = value.as_bytes().to_vec();
                start(&hold, None, done, move |control, _| {
                    let total = bytes.len() as u64;
                    let mut offset: u64 = 0;
                    // At least one write: an empty file is its end.
                    let mut pieces: Vec<&[u8]> = bytes.chunks(pencere::MAX_PIECE).collect();
                    if pieces.is_empty() {
                        pieces.push(&[]);
                    }
                    let last = pieces.len() - 1;
                    for (index, piece) in pieces.into_iter().enumerate() {
                        control.write(&handle, offset, piece.to_vec(), index == last)?;
                        offset += piece.len() as u64;
                    }
                    Ok(serde_json::Value::from(total))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_lend",
        lua.create_function(
            move |_, (handle, path, done): (String, mlua::String, Function)| {
                let path = hold.world.path(path.as_bytes());
                start(&hold, None, done, move |control, _| {
                    control.lend_file(&handle, &path)?;
                    Ok(serde_json::Value::Bool(true))
                })
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "file_is_lent",
        lua.create_function(
            move |_, (path, mark, token): (mlua::String, String, String)| {
                let path = hold.world.path(path.as_bytes());
                Ok(pencere::is_lent(&path, &mark, &token))
            },
        )?,
    )?;
    native.set(
        "file_safe_name",
        lua.create_function(|_, name: String| Ok(safe_name(&name)))?,
    )?;
    Ok(())
}

/// A transfer got `bytes` far: its `progress` is told, and the helper waits for its answer: `false`
/// (or an error in it) gives a receiving up.
pub fn on_progress(
    core: &Core,
    lua: &Lua,
    id: u64,
    bytes: u64,
    detail: Option<&serde_json::Value>,
    answer: &SyncSender<bool>,
) {
    let progress = core
        .transfers
        .borrow()
        .get(&id)
        .and_then(|transfer| transfer.progress.clone());
    // A folder is told how far it is as a table; a file, as the bytes.
    let told = match detail.map(|detail| super::convert::from_json(lua, detail)) {
        Some(Ok(table)) => progress.map(|progress| progress.call::<Value>(table)),
        Some(Err(why)) => {
            core.log.error(&format!("pencere: {why}"));
            None
        }
        None => progress.map(|progress| progress.call::<Value>(bytes)),
    };
    let go_on = match told {
        None => false,
        Some(Ok(Value::Boolean(false))) => false,
        Some(Ok(_)) => true,
        Some(Err(why)) => {
            core.log.error(&format!("pencere: {why}"));
            false
        }
    };
    let _ = answer.send(go_on);
}

/// A transfer ended: what waits for it is told what it came to, or `nil` and `{ code =, message = }`.
pub fn on_done(core: &Core, lua: &Lua, id: u64, result: Ended) {
    let Some(transfer) = core.transfers.borrow_mut().remove(&id) else {
        return;
    };
    let args = match result {
        Ok(value) => super::convert::from_json(lua, &value).map(|value| vec![value]),
        Err((code, message)) => (|| {
            let failure = lua.create_table()?;
            failure.set("code", code)?;
            failure.set("message", message)?;
            Ok(vec![Value::Nil, Value::Table(failure)])
        })(),
    };
    match args {
        Ok(args) => core.callback(transfer.done, args),
        Err(why) => core.log.error(&format!("pencere: {why}")),
    }
}

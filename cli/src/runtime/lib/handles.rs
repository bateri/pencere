//! `fs.open` and `fs.lock`: a file the app keeps open, and a lock it holds.
//!
//! Each call on an open file is a job of the file's own lane, so that what is asked of one file is done
//! in the order it was asked and never two at once; a call that blocks (a read of a pipe nobody writes
//! to) holds the calls behind it and nothing else, and the task that asked can leave it.

use std::fs;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value};

use super::fs::{Names, PIECE, Stat, checked, flag, path_of, wanted};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{self, Cancel, Lane, Reply};

type Job = Result<Reply, Failure>;

fn nothing() -> Job {
    Ok(Box::new(|_| Ok(MultiValue::new())))
}

fn one(make: impl FnOnce(&Lua) -> mlua::Result<Value> + Send + 'static) -> Job {
    Ok(Box::new(move |lua| Ok(MultiValue::from_iter([make(lua)?]))))
}

/// An open file and what was read of it ahead of what the app asked for (for lines).
struct Open {
    file: fs::File,
    path: PathBuf,
    ahead: Vec<u8>,
}

type Shared = Arc<Mutex<Option<Open>>>;

/// The file, or the failure that it is closed.
fn with_open<T>(
    shared: &Shared,
    what: &str,
    act: impl FnOnce(&mut Open) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let mut held = shared.lock().unwrap_or_else(PoisonError::into_inner);
    match held.as_mut() {
        Some(open) => act(open),
        None => Err(Failure::new(
            "invalid",
            format!("{what}: the file is closed"),
        )),
    }
}

impl Open {
    /// What was read ahead is given back to the file before it is written to or moved in.
    fn rewind_ahead(&mut self) -> io::Result<()> {
        if !self.ahead.is_empty() {
            let back = i64::try_from(self.ahead.len()).unwrap_or(i64::MAX);
            self.file.seek(SeekFrom::Current(-back))?;
            self.ahead.clear();
        }
        Ok(())
    }
}

/// How the file is to be opened, kept by the handle until the first of its jobs does it.
#[derive(Clone)]
struct Plan {
    path: PathBuf,
    how: Vec<u8>,
    mode: Option<u32>,
    exclusive: bool,
}

/// A file the app has open: its calls wait, one after the other.
struct FileHandle {
    core: Weak<Core>,
    shared: Shared,
    lane: Lane,
    plan: Plan,
}

impl FileHandle {
    /// Starts a job of the file's lane; gives the number of the job.
    fn job(
        &self,
        done: Function,
        job: impl FnOnce(&Shared, &Cancel) -> Job + Send + 'static,
    ) -> mlua::Result<u64> {
        let Some(core) = self.core.upgrade() else {
            return Err(crate::runtime::fault("the app has ended"));
        };
        let shared = Arc::clone(&self.shared);
        Ok(self
            .lane
            .start(&core, done, move |cancel| job(&shared, cancel)))
    }
}

impl UserData for FileHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // file:opening(): the first job: the file is opened (which may wait: a pipe is opened by a writer).
        methods.add_method("opening", |_, this, done: Function| {
            let plan = this.plan.clone();
            this.job(done, move |shared, cancel| {
                wanted(cancel, "fs.open")?;
                let open = open_file(&plan)?;
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(open);
                nothing()
            })
        });
        // file:read(n): up to `n` bytes, at least one, nil at the end.
        methods.add_method("read", |_, this, (done, most): (Function, Option<u64>)| {
            let most = usize::try_from(most.unwrap_or(PIECE as u64)).unwrap_or(PIECE);
            this.job(done, move |shared, cancel| {
                let what = "file:read";
                wanted(cancel, what)?;
                let bytes = with_open(shared, what, |open| {
                    if !open.ahead.is_empty() {
                        let take = most.min(open.ahead.len());
                        return Ok(Some(open.ahead.drain(..take).collect::<Vec<u8>>()));
                    }
                    let mut chunk = vec![0u8; most.clamp(1, PIECE)];
                    loop {
                        match open.file.read(&mut chunk) {
                            Ok(0) => return Ok(None),
                            Ok(got) => {
                                chunk.truncate(got);
                                return Ok(Some(chunk));
                            }
                            Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
                            Err(why) => return Err(machine_failure(what, &open.path, &why)),
                        }
                    }
                })?;
                one(move |lua| match bytes {
                    Some(bytes) => Ok(Value::String(lua.create_string(&bytes)?)),
                    None => Ok(Value::Nil),
                })
            })
        });
        // file:read_line(): the next line without its end, nil at the end.
        methods.add_method("read_line", |_, this, done: Function| {
            this.job(done, |shared, cancel| {
                let what = "file:read_line";
                let line = with_open(shared, what, |open| {
                    let mut chunk = vec![0u8; PIECE];
                    loop {
                        if let Some(end) = open.ahead.iter().position(|byte| *byte == b'\n') {
                            let mut line: Vec<u8> = open.ahead.drain(..=end).collect();
                            line.pop();
                            if line.last() == Some(&b'\r') {
                                line.pop();
                            }
                            return Ok(Some(line));
                        }
                        wanted(cancel, what)?;
                        match open.file.read(&mut chunk) {
                            Ok(0) => {
                                // The end of the file: what is left is the last line, if there is any.
                                if open.ahead.is_empty() {
                                    return Ok(None);
                                }
                                return Ok(Some(std::mem::take(&mut open.ahead)));
                            }
                            Ok(got) => open
                                .ahead
                                .extend_from_slice(chunk.get(..got).unwrap_or_default()),
                            Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
                            Err(why) => return Err(machine_failure(what, &open.path, &why)),
                        }
                    }
                })?;
                one(move |lua| match line {
                    Some(line) => Ok(Value::String(lua.create_string(&line)?)),
                    None => Ok(Value::Nil),
                })
            })
        });
        // file:write(data)
        methods.add_method(
            "write",
            |_, this, (done, data): (Function, mlua::String)| {
                let data = data.as_bytes().to_vec();
                this.job(done, move |shared, cancel| {
                    let what = "file:write";
                    wanted(cancel, what)?;
                    with_open(shared, what, |open| {
                        open.rewind_ahead()
                            .and_then(|()| open.file.write_all(&data))
                            .map_err(|why| machine_failure(what, &open.path, &why))
                    })?;
                    nothing()
                })
            },
        );
        // file:seek(offset, whence): where the file is now.
        methods.add_method(
            "seek",
            |_, this, (done, offset, whence): (Function, Option<i64>, Option<mlua::String>)| {
                let offset = offset.unwrap_or(0);
                let whence = match whence.as_ref().map(|text| text.as_bytes().to_vec()) {
                    None => b"set".to_vec(),
                    Some(text) if matches!(text.as_slice(), b"set" | b"cur" | b"end") => text,
                    Some(_) => {
                        return Err(crate::runtime::fault(
                            "file:seek: the third argument is `\"set\"`, `\"cur\"` or `\"end\"`",
                        ));
                    }
                };
                this.job(done, move |shared, _| {
                    let what = "file:seek";
                    let at = with_open(shared, what, |open| {
                        // What was read ahead is not where the app is: it is given back first.
                        open.rewind_ahead()
                            .map_err(|why| machine_failure(what, &open.path, &why))?;
                        let from = match whence.as_slice() {
                            b"cur" => SeekFrom::Current(offset),
                            b"end" => SeekFrom::End(offset),
                            _ => SeekFrom::Start(u64::try_from(offset).map_err(|_| {
                                Failure::new("invalid", format!("{what}: a place before the start"))
                            })?),
                        };
                        open.file
                            .seek(from)
                            .map_err(|why| machine_failure(what, &open.path, &why))
                    })?;
                    one(move |_| Ok(Value::Number(at as f64)))
                })
            },
        );
        // file:truncate(size): to `size`, or to where the file is.
        methods.add_method(
            "truncate",
            |_, this, (done, size): (Function, Option<u64>)| {
                this.job(done, move |shared, _| {
                    let what = "file:truncate";
                    with_open(shared, what, |open| {
                        open.rewind_ahead()
                            .map_err(|why| machine_failure(what, &open.path, &why))?;
                        let size = match size {
                            Some(size) => size,
                            None => open
                                .file
                                .stream_position()
                                .map_err(|why| machine_failure(what, &open.path, &why))?,
                        };
                        open.file
                            .set_len(size)
                            .map_err(|why| machine_failure(what, &open.path, &why))
                    })?;
                    nothing()
                })
            },
        );
        // file:sync(): the system has stored it.
        methods.add_method("sync", |_, this, done: Function| {
            this.job(done, |shared, _| {
                let what = "file:sync";
                with_open(shared, what, |open| {
                    open.file
                        .sync_all()
                        .map_err(|why| machine_failure(what, &open.path, &why))
                })?;
                nothing()
            })
        });
        // file:stat(): what the system says of the file it has open.
        methods.add_method("stat", |_, this, done: Function| {
            this.job(done, |shared, _| {
                let what = "file:stat";
                let stat = with_open(shared, what, |open| {
                    let meta = open
                        .file
                        .metadata()
                        .map_err(|why| machine_failure(what, &open.path, &why))?;
                    Ok(Stat::of(&meta, &mut Names::default()))
                })?;
                one(move |lua| {
                    let table = lua.create_table()?;
                    stat.fill(lua, &table)?;
                    Ok(Value::Table(table))
                })
            })
        });
        // file:close(): the file is let go; the calls after raise `invalid`.
        methods.add_method("close", |_, this, done: Function| {
            this.job(done, |shared, _| {
                shared.lock().unwrap_or_else(PoisonError::into_inner).take();
                nothing()
            })
        });
    }
}

/// How a file is opened: `r`, `w`, `a`, `r+`.
fn options_of(how: &[u8]) -> Option<fs::OpenOptions> {
    let mut options = fs::OpenOptions::new();
    match how {
        b"r" => options.read(true),
        b"w" => options.write(true).create(true).truncate(true),
        b"a" => options.append(true).create(true),
        b"r+" => options.read(true).write(true),
        _ => return None,
    };
    Some(options)
}

fn open_file(plan: &Plan) -> Result<Open, Failure> {
    let what = "fs.open";
    let mut options = options_of(&plan.how).ok_or_else(|| {
        Failure::new(
            "invalid",
            format!("{what}: how is `\"r\"`, `\"w\"`, `\"a\"` or `\"r+\"`"),
        )
    })?;
    if plan.exclusive {
        options.create_new(true);
    }
    options
        .mode(plan.mode.unwrap_or(0o666))
        .custom_flags(libc::O_CLOEXEC);
    let file = options
        .open(&plan.path)
        .map_err(|why| machine_failure(what, &plan.path, &why))?;
    Ok(Open {
        file,
        path: plan.path.clone(),
        ahead: Vec::new(),
    })
}

// ---- lock ----------------------------------------------------------------------------------------

/// A lock the app holds on a file: it is let go by `release` or when the handle is dropped.
struct LockHandle {
    file: Mutex<Option<fs::File>>,
}

impl UserData for LockHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // lock:release(): whether it was held.
        methods.add_method("release", |_, this, ()| {
            let held = this
                .file
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            Ok(held.is_some())
        });
    }
}

fn lock_file(path: &Path, cancel: &Cancel) -> Job {
    let what = "fs.lock";
    // A lock file is made where it is not; a directory is locked as it is.
    let file = match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o666)
        .custom_flags(libc::O_CLOEXEC)
        .open(path)
    {
        Ok(file) => file,
        Err(why) if why.raw_os_error() == Some(libc::EISDIR) => {
            fs::File::open(path).map_err(|why| machine_failure(what, path, &why))?
        }
        Err(why) => return Err(machine_failure(what, path, &why)),
    };
    loop {
        wanted(cancel, what)?;
        // SAFETY: a descriptor of ours, for the call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            break;
        }
        let why = io::Error::last_os_error();
        match why.raw_os_error() {
            Some(libc::EWOULDBLOCK | libc::EINTR) => {
                // Held by another: it is asked again, so that giving the wait up is heard.
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => return Err(machine_failure(what, path, &why)),
        }
    }
    one(move |lua| {
        let handle = LockHandle {
            file: Mutex::new(Some(file)),
        };
        Ok(Value::UserData(lua.create_userdata(handle)?))
    })
}

// ---- the functions -------------------------------------------------------------------------------

pub(super) fn natives(lua: &Lua, core: &Rc<Core>, table: &Table) -> mlua::Result<()> {
    // `open` makes the handle, which opens the file as its first job: the call is the prelude's.
    let at = Rc::clone(core);
    table.set(
        "open",
        lua.create_function(
            move |lua, (path, how, options): (mlua::String, Option<mlua::String>, Option<Table>)| {
                checked("fs.open", &options)?;
                let how = how.map_or_else(|| b"r".to_vec(), |how| how.as_bytes().to_vec());
                if options_of(&how).is_none() {
                    return Err(crate::runtime::fault(
                        "fs.open: the second argument is `\"r\"`, `\"w\"`, `\"a\"` or `\"r+\"`",
                    ));
                }
                let plan = Plan {
                    path: path_of(&at, &path),
                    how,
                    mode: match &options {
                        Some(options) => options.get::<Option<u32>>("mode")?,
                        None => None,
                    },
                    exclusive: flag(&options, "exclusive", false)?,
                };
                let lane = Lane::new().map_err(mlua::Error::external)?;
                lua.create_userdata(FileHandle {
                    core: Rc::downgrade(&at),
                    shared: Arc::default(),
                    lane,
                    plan,
                })
            },
        )?,
    )?;
    let at = Rc::clone(core);
    table.set(
        "lock",
        lua.create_function(move |_, (done, path): (Function, mlua::String)| {
            let path = path_of(&at, &path);
            Ok(work::start(&at, done, None, move |cancel| {
                lock_file(&path, cancel)
            }))
        })?,
    )?;
    Ok(())
}

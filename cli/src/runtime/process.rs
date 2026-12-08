//! `process.spawn`: a program the app starts, whose output comes to it line by line.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt as _;
use std::process::Stdio;
use std::rc::Weak;
use std::time::Instant;

use mlua::{Function, Table, UserData, UserDataFields, UserDataMethods};

use super::core::{Child, Core, Stream};

fn nonblocking(fd: &OwnedFd) {
    use std::os::fd::AsRawFd as _;
    // SAFETY: flags of a descriptor of ours.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

/// How a stream of the program is given to the app.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Line by line, to the handler.
    Lines,
    /// In pieces as they are read, to the handler.
    Raw,
    /// In pieces as they are read, to what the prelude keeps for `child:read`.
    Pipe,
    /// Read and thrown away.
    Discard,
    /// The program's own, the app's.
    Inherit,
}

impl Mode {
    fn gives_pieces(self) -> bool {
        matches!(self, Mode::Raw | Mode::Pipe)
    }

    fn has_handler(self) -> bool {
        matches!(self, Mode::Lines | Mode::Raw | Mode::Pipe)
    }
}

fn mode_of(options: &Table, key: &str, default: Mode, merge: bool) -> mlua::Result<(Mode, bool)> {
    let Some(text) = options.get::<Option<String>>(key)? else {
        return Ok((default, false));
    };
    let mode = match text.as_str() {
        "lines" => Mode::Lines,
        "raw" => Mode::Raw,
        "pipe" => Mode::Pipe,
        "discard" => Mode::Discard,
        "inherit" => Mode::Inherit,
        "stdout" if merge => return Ok((default, true)),
        other => {
            return Err(super::fault(format!(
                "process.spawn: `{key}` is \"lines\", \"raw\", \"pipe\", \"discard\" or \"inherit\"{}, not {other:?}",
                if merge { " (or \"stdout\")" } else { "" }
            )));
        }
    };
    Ok((mode, false))
}

/// A stream with nothing to read: the program's own is the app's, or there is none.
fn closed_stream() -> mlua::Result<Stream> {
    let null = std::fs::File::open("/dev/null")
        .map_err(|why| super::failure::machine("process.spawn", "/dev/null", &why))?;
    Ok(Stream {
        queue: std::collections::VecDeque::new(),
        busy: false,
        driving: false,
        fd: null.into(),
        buffer: Vec::new(),
        handler: None,
        open: false,
        raw: false,
    })
}

/// `spawn{ argv = {"docker", "ps"}, cwd =, env =, input =, on_stdout =, on_stderr =, on_exit = }`.
///
/// `argv` is a list: no shell reads it, so nothing in it is a command to be taken apart. The
/// environment is the app's, with `env` added to it (`clear_env` starts from nothing, `unset` takes
/// names out first). The standard input is empty, or is `input` (a string) and then the end; with
/// `stdin = "pipe"` it is `child:write` and `child:close`, with `"inherit"` the app's. The output is
/// given to `on_stdout` and `on_stderr` line by line (`"lines"`), or with `"raw"` as it is read, in
/// pieces of whatever size, with no line ends taken out or put in (a list of names ended by NUL is
/// one); `"pipe"` is read by `child:read`, `"discard"` is thrown away, `"inherit"` is the app's, and
/// `stderr = "stdout"` says both to one place.
///
/// The process runs in a group of its own (with `session = true`, in a session of its own, without a
/// controlling terminal), and what is sent to it (`kill`, the end of the app, the
/// limits below) goes to the whole group: a program that is a pipeline, or that starts others, is
/// ended whole, and its pipes close. `max_output` (bytes, the two streams together, line ends
/// included) ends a program that says more (`overflow = "cut"` leaves it running and drops what is
/// over): what it said up to then is given, nothing after, and `on_exit` is told as a third value that
/// it said too much.
pub fn spawn(core: &Core, options: Table) -> mlua::Result<ChildHandle> {
    super::options::check("process.spawn", &options)?;
    let argv: Vec<String> = options
        .get::<Option<Vec<String>>>("argv")?
        .unwrap_or_default();
    let Some((program, rest)) = argv.split_first() else {
        return Err(super::fault(
            "process.spawn needs `argv`, a list: the program and then its arguments",
        ));
    };
    // Everything is read, and told if it is wrong, before the process is started.
    let default = if options.get::<Option<bool>>("raw")?.unwrap_or(false) {
        Mode::Raw
    } else {
        Mode::Lines
    };
    let (out_mode, _) = mode_of(&options, "stdout", default, false)?;
    let (err_mode, merged) = mode_of(&options, "stderr", default, true)?;
    if err_mode == Mode::Pipe {
        return Err(super::fault(
            "process.spawn: `stderr` cannot be a pipe of its own: say `stderr = \"stdout\"` and read both with `child:read`",
        ));
    }
    let stdin_mode = options.get::<Option<String>>("stdin")?;
    let stdin_pipe = match stdin_mode.as_deref() {
        None | Some("null") => false,
        Some("pipe") => true,
        Some("inherit") => false,
        Some(other) => {
            return Err(super::fault(format!(
                "process.spawn: `stdin` is \"null\", \"pipe\" or \"inherit\", not {other:?}"
            )));
        }
    };
    let input: Option<mlua::String> = options.get("input")?;
    if input.is_some() && stdin_mode.as_deref().is_some_and(|mode| mode != "null") {
        return Err(super::fault(
            "process.spawn: `input` is what a program with `stdin = \"null\"` is given: it cannot be said with another `stdin`",
        ));
    }
    let on_stdout: Option<Function> = options.get("on_stdout")?;
    let on_stderr: Option<Function> = options.get("on_stderr")?;
    let on_exit: Option<Function> = options.get("on_exit")?;
    for (handler, mode, key) in [
        (&on_stdout, out_mode, "on_stdout"),
        (&on_stderr, err_mode, "on_stderr"),
    ] {
        if handler.is_some() && !mode.has_handler() {
            return Err(super::fault(format!(
                "process.spawn: `{key}` is given the output, which `{}` does not give",
                if key == "on_stdout" {
                    "stdout"
                } else {
                    "stderr"
                }
            )));
        }
    }
    let limit = match options.get::<Option<f64>>("max_output")? {
        None => None,
        Some(bytes) if bytes.is_finite() && bytes >= 0.0 => Some(bytes as usize),
        Some(_) => {
            return Err(super::fault(
                "process.spawn: `max_output` is a number of bytes, not less than 0",
            ));
        }
    };
    let cut = match options.get::<Option<String>>("overflow")?.as_deref() {
        None | Some("end") => false,
        Some("cut") => true,
        Some(other) => {
            return Err(super::fault(format!(
                "process.spawn: `overflow` is \"end\" or \"cut\", not {other:?}"
            )));
        }
    };
    let clear_env = options.get::<Option<bool>>("clear_env")?.unwrap_or(false);
    let unset: Vec<String> = options
        .get::<Option<Vec<String>>>("unset")?
        .unwrap_or_default();
    let env = options.get::<Option<HashMap<String, String>>>("env")?;
    let cwd = options
        .get::<Option<String>>("cwd")?
        .map(|cwd| core.world.path(&cwd));
    if let Some(cwd) = &cwd
        && !cwd.is_dir()
    {
        let why = std::io::Error::from(if cwd.exists() {
            std::io::ErrorKind::NotADirectory
        } else {
            std::io::ErrorKind::NotFound
        });
        return Err(super::failure::machine("process.spawn", cwd, &why));
    }
    let input: Vec<u8> = input
        .map(|text| text.as_bytes().to_vec())
        .unwrap_or_default();

    // A program the test answers for is a shell that says its answer.
    let mut command = match core.world.stand_in(&argv, &input) {
        Some(command) => command,
        None => {
            let mut command = core.world.command(program);
            command.args(rest);
            command
        }
    };
    if clear_env {
        command.env_clear();
    }
    if let Some(env) = env {
        command.envs(env);
    }
    // What is to be taken out is taken out last: it is not there whatever else says it is.
    for name in &unset {
        command.env_remove(name);
    }
    if let Some(cwd) = &cwd {
        command.current_dir(cwd);
    }
    // A session of its own has no controlling terminal: the program cannot open `/dev/tty`, which
    // is where the terminal's answers to the app arrive. Its group is still its own, led by it, so
    // everything below holds either way.
    if options.get::<Option<bool>>("session")?.unwrap_or(false) {
        // SAFETY: `setsid` only changes the session of the child, between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    } else {
        command.process_group(0);
    }
    command.stdin(if stdin_mode.as_deref() == Some("inherit") {
        Stdio::inherit()
    } else {
        Stdio::piped()
    });
    // Where the output goes: a pipe the app reads, the app's own, or one pipe for both.
    let mut joined: Option<std::io::PipeReader> = None;
    if merged && out_mode != Mode::Inherit {
        let (reader, writer) = std::io::pipe()
            .map_err(|why| super::failure::machine("process.spawn", program, &why))?;
        let again = writer
            .try_clone()
            .map_err(|why| super::failure::machine("process.spawn", program, &why))?;
        command
            .stdout(Stdio::from(again))
            .stderr(Stdio::from(writer));
        joined = Some(reader);
    } else {
        command.stdout(if out_mode == Mode::Inherit {
            Stdio::inherit()
        } else {
            Stdio::piped()
        });
        command.stderr(
            if err_mode == Mode::Inherit || (merged && out_mode == Mode::Inherit) {
                Stdio::inherit()
            } else {
                Stdio::piped()
            },
        );
    }
    let mut process = command
        .spawn()
        .map_err(|why| super::failure::machine("process.spawn", program, &why))?;
    let mut stdin_pipe_handle = None;
    if let Some(mut stdin) = process.stdin.take() {
        if stdin_pipe {
            let lane = match super::work::Lane::new() {
                Ok(lane) => lane,
                Err(why) => {
                    // The program is not the app's to hold, and is not left running with no one to end it: it
                    // is ended whole, with what it has started, as everywhere else.
                    super::core::signal_group(process.id(), libc::SIGKILL);
                    let _ = process.wait();
                    return Err(super::failure::machine("process.spawn", program, &why));
                }
            };
            stdin_pipe_handle = Some(StdinPipe {
                pipe: std::sync::Arc::new(std::sync::Mutex::new(Some(stdin))),
                lane,
            });
        } else if input.is_empty() {
            drop(stdin);
        } else {
            // Written on a thread of its own: a process that does not read must not hold the loop.
            std::thread::spawn(move || {
                use std::io::Write as _;
                let _ = stdin.write_all(&input);
            });
        }
    }
    let make =
        |fd: Option<OwnedFd>, mode: Mode, handler: Option<Function>| -> mlua::Result<Stream> {
            match fd {
                Some(fd) if mode != Mode::Inherit => {
                    nonblocking(&fd);
                    Ok(Stream {
                        queue: std::collections::VecDeque::new(),
                        busy: false,
                        driving: false,
                        fd,
                        buffer: Vec::new(),
                        handler: if mode.has_handler() { handler } else { None },
                        open: true,
                        raw: mode.gives_pieces(),
                    })
                }
                _ => closed_stream(),
            }
        };
    let out_fd: Option<OwnedFd> = match joined {
        Some(reader) => Some(reader.into()),
        None => process.stdout.take().map(Into::into),
    };
    let err_fd: Option<OwnedFd> = process.stderr.take().map(Into::into);
    let streams = (|| -> mlua::Result<(Stream, Stream)> {
        Ok((
            make(out_fd, out_mode, on_stdout)?,
            make(err_fd, err_mode, on_stderr)?,
        ))
    })();
    let (stdout, stderr) = match streams {
        Ok(streams) => streams,
        Err(why) => {
            super::core::signal_group(process.id(), libc::SIGKILL);
            let _ = process.wait();
            return Err(why);
        }
    };
    let id = core.id();
    let pid = process.id();
    super::ending::add(pid);
    core.children.borrow_mut().push(Child {
        id,
        process,
        stdout,
        stderr,
        on_exit,
        limit,
        produced: 0,
        overflowed: false,
        killed_at: None,
        cut,
        exited_at: None,
    });
    Ok(ChildHandle {
        pid,
        id,
        core: Weak::clone(&core.weak()),
        stdin: stdin_pipe_handle,
    })
}

/// The standard input of a program when the app writes it: written by a thread, in the order of the calls.
struct StdinPipe {
    pipe: std::sync::Arc<std::sync::Mutex<Option<std::process::ChildStdin>>>,
    lane: super::work::Lane,
}

/// A process the app started.
pub struct ChildHandle {
    pid: u32,
    id: u64,
    core: Weak<Core>,
    stdin: Option<StdinPipe>,
}

/// The signal a name or a number stands for.
fn signal_of(value: &mlua::Value) -> mlua::Result<libc::c_int> {
    match value {
        mlua::Value::Nil => Ok(libc::SIGTERM),
        mlua::Value::Integer(n) => Ok(*n as libc::c_int),
        mlua::Value::Number(n) => Ok(*n as libc::c_int),
        mlua::Value::String(name) => match name.to_string_lossy().trim_start_matches("SIG") {
            "TERM" => Ok(libc::SIGTERM),
            "KILL" => Ok(libc::SIGKILL),
            "INT" => Ok(libc::SIGINT),
            "HUP" => Ok(libc::SIGHUP),
            "QUIT" => Ok(libc::SIGQUIT),
            "USR1" => Ok(libc::SIGUSR1),
            "USR2" => Ok(libc::SIGUSR2),
            other => Err(super::fault(format!(
                "kill: {other:?} is not a signal this knows (TERM, KILL, INT, HUP, QUIT, USR1, USR2)"
            ))),
        },
        _ => Err(super::fault("kill takes a signal's name or number")),
    }
}

impl UserData for ChildHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("pid", |_, this| Ok(this.pid));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // child:kill([signal]): asks the process to end (TERM) or makes it ("KILL"). The signal goes
        // to the whole group the process runs in, so a pipeline is ended and not only its first part.
        methods.add_method("kill", |_, this, signal: mlua::Value| {
            let signal = signal_of(&signal)?;
            // The process may be gone already: a signal to a pid that was reaped could reach
            // another process, so it is sent only to one the loop still holds.
            let Some(core) = this.core.upgrade() else {
                return Ok(false);
            };
            let mut children = core.children.borrow_mut();
            let Some(child) = children.iter_mut().find(|child| child.id == this.id) else {
                return Ok(false);
            };
            child.signal(signal);
            if signal == libc::SIGKILL {
                child.killed_at.get_or_insert_with(Instant::now);
            }
            Ok(true)
        });
        // child:write(data), child:close(): to the standard input of a program started with `stdin = "pipe"`;
        // they wait for the program to take it. (The prelude calls them as it does the other calls that wait.)
        methods.add_method(
            "write",
            |_, this, (done, data): (Function, mlua::String)| {
                let Some(stdin) = &this.stdin else {
                    return Err(super::fault(
                        "child:write: the program was not started with `stdin = \"pipe\"`",
                    ));
                };
                let Some(core) = this.core.upgrade() else {
                    return Err(super::fault("the app has ended"));
                };
                let data = data.as_bytes().to_vec();
                let pipe = std::sync::Arc::clone(&stdin.pipe);
                Ok(stdin.lane.start(&core, done, move |cancel| {
                    use std::io::Write as _;
                    if let Some(code) = cancel.why() {
                        return Err(super::failure::Failure::new(code, code));
                    }
                    let mut held = pipe
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    match held.as_mut() {
                        Some(stdin) => stdin.write_all(&data).map_err(|why| {
                            super::failure::Failure::new(
                                super::failure::code_of(&why),
                                format!("child:write: {}", super::why(&why)),
                            )
                        })?,
                        None => {
                            return Err(super::failure::Failure::new(
                                "invalid",
                                "child:write: the input was closed",
                            ));
                        }
                    }
                    Ok(Box::new(|_| Ok(mlua::MultiValue::new())))
                }))
            },
        );
        methods.add_method("close", |_, this, done: Function| {
            let Some(stdin) = &this.stdin else {
                return Err(super::fault(
                    "child:close: the program was not started with `stdin = \"pipe\"`",
                ));
            };
            let Some(core) = this.core.upgrade() else {
                return Err(super::fault("the app has ended"));
            };
            let pipe = std::sync::Arc::clone(&stdin.pipe);
            Ok(stdin.lane.start(&core, done, move |_| {
                pipe.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                Ok(Box::new(|_| Ok(mlua::MultiValue::new())))
            }))
        });
        // child:alive(): whether the process has not ended and been reported yet.
        methods.add_method("alive", |_, this, ()| {
            Ok(this.core.upgrade().is_some_and(|core| {
                core.children
                    .borrow()
                    .iter()
                    .any(|child| child.id == this.id)
            }))
        });
    }
}

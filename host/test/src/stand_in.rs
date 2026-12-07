//! Programs a test answers for: what `programs = { name = function(argv, input) … end }` says in a
//! test. The program under test starts them from its own thread, the functions are the test's and
//! run on the test's, so a start is a question sent across and answered where the test looks at its
//! program (while it runs a program to its end, or waits for a page).

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pencere_cli::mlua::{self, Function, Table, Value};
use pencere_cli::{Programs, Stood};

/// How long a start waits to be answered before it is a failure of the program that started it.
const PATIENCE: Duration = Duration::from_secs(20);

struct Ask {
    argv: Vec<String>,
    input: Vec<u8>,
    reply: Sender<Stood>,
}

/// The test's side: the functions, and the questions that come to them.
pub struct Answers {
    asks: Receiver<Ask>,
    functions: BTreeMap<String, Function>,
}

/// The program's side (the names it answers for, and the way to ask), and the test's side.
pub fn programs_of(table: Option<Table>) -> mlua::Result<Option<(Programs, Answers)>> {
    let Some(table) = table else {
        return Ok(None);
    };
    let mut functions = BTreeMap::new();
    for pair in table.pairs::<String, Function>() {
        let (name, function) = pair.map_err(|_| {
            mlua::Error::runtime("programs: each is a name and a function(argv, input)")
        })?;
        functions.insert(name, function);
    }
    if functions.is_empty() {
        return Ok(None);
    }
    let (send, asks) = channel::<Ask>();
    let send = Mutex::new(send);
    let names = functions.keys().cloned().collect();
    let run = Arc::new(move |argv: &[String], input: &[u8]| {
        let (reply, answer) = channel::<Stood>();
        let sent = send
            .lock()
            .map(|send| {
                send.send(Ask {
                    argv: argv.to_vec(),
                    input: input.to_vec(),
                    reply,
                })
            })
            .is_ok();
        let said = if sent {
            answer.recv_timeout(PATIENCE).ok()
        } else {
            None
        };
        said.unwrap_or_else(|| Stood {
            stdout: Vec::new(),
            stderr: b"pencere-test: the test did not answer for this program\n".to_vec(),
            code: 127,
        })
    });
    Ok(Some((Programs { names, run }, Answers { asks, functions })))
}

impl Answers {
    /// Answers the questions that came, with the test's functions.
    pub fn pump(&self) {
        while let Ok(ask) = self.asks.try_recv() {
            let program = ask.argv.first().cloned().unwrap_or_default();
            let base = program.rsplit('/').next().unwrap_or(&program).to_owned();
            let function = self
                .functions
                .get(&program)
                .or_else(|| self.functions.get(&base));
            let stood = match function {
                Some(function) => {
                    let input = String::from_utf8_lossy(&ask.input).into_owned();
                    match function.call::<Value>((ask.argv, input)) {
                        Ok(value) => stood_of(&value),
                        Err(error) => Stood {
                            stdout: Vec::new(),
                            stderr: format!(
                                "pencere-test: the stand-in for `{program}` failed: {error}\n"
                            )
                            .into_bytes(),
                            code: 127,
                        },
                    }
                }
                None => Stood::default(),
            };
            let _ = ask.reply.send(stood);
        }
    }
}

/// What an answer says: nothing (an empty success), a text (what it said), or a table of `stdout`,
/// `stderr` and `code`.
fn stood_of(value: &Value) -> Stood {
    let bytes = |value: Value| match value {
        Value::String(text) => text.as_bytes().to_vec(),
        _ => Vec::new(),
    };
    match value {
        Value::String(_) => Stood {
            stdout: bytes(value.clone()),
            ..Stood::default()
        },
        Value::Table(table) => Stood {
            stdout: bytes(table.get("stdout").unwrap_or(Value::Nil)),
            stderr: bytes(table.get("stderr").unwrap_or(Value::Nil)),
            code: table.get::<Option<i32>>("code").ok().flatten().unwrap_or(0),
        },
        _ => Stood::default(),
    }
}

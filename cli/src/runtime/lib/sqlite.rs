//! `sqlite`: databases in files or in memory.
//!
//! SQLite is compiled in (`rusqlite`, `bundled`): the same version on every machine and no library to
//! be found. A database is opened by one thread of its own (a lane): what two tasks ask of one database
//! runs one after the other, in the order it was asked, and the loop is never held. A statement is
//! ended from outside where the task that waits for it is given up (`sqlite3_interrupt`): the
//! statement fails, and the database stays as it was and can be used.
//!
//! A value is what SQLite stores: `NULL` is `sqlite.null` (a list cannot hold a nil), an integer or a
//! real is a number (an integer a number cannot hold exactly is its digits, as text), text and a blob
//! are strings, and a blob is given with `sqlite.blob(bytes)`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value};
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, Error, ErrorCode, InterruptHandle, OpenFlags, Statement};

use super::fs::path_of;
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{Cancel, Lane, Reply};

/// The most rows `db:run` gives unless it is told another number.
const MAX_ROWS: usize = 100_000;

/// The longest a database may be waited for when another holds it, seconds.
const MOST_BUSY: f64 = 3600.0;

/// The largest whole number a Lua number holds exactly.
const EXACT: i64 = 1 << 53;

/// A blob that is to be bound as one: `sqlite.blob(bytes)`.
struct Blob(Vec<u8>);

impl UserData for Blob {}

/// What a statement is given for its parameters.
enum Params {
    None,
    List(Vec<Sql>),
    Named(Vec<(String, Sql)>),
}

/// What a column holds in a row.
enum Cell {
    Null,
    Integer(i64),
    Real(f64),
    Text(Vec<u8>),
    Blob(Vec<u8>),
}

impl Cell {
    fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Integer(_) => "integer",
            Self::Real(_) => "real",
            Self::Text(_) => "text",
            Self::Blob(_) => "blob",
        }
    }

    fn value(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Null => Value::NULL,
            Self::Integer(number) if (-EXACT..=EXACT).contains(&number) => {
                Value::Number(number as f64)
            }
            // A whole number a Lua number cannot hold is its digits.
            Self::Integer(number) => Value::String(lua.create_string(number.to_string())?),
            Self::Real(number) => Value::Number(number),
            Self::Text(bytes) | Self::Blob(bytes) => Value::String(lua.create_string(&bytes)?),
        })
    }
}

/// What a statement gave.
struct Output {
    columns: Vec<(String, Option<String>)>,
    rows: Vec<Vec<Cell>>,
    kinds: bool,
    cut: bool,
    changes: u64,
    last_id: i64,
}

impl Output {
    fn reply(self) -> Reply {
        Box::new(move |lua| {
            let result = lua.create_table()?;
            let columns = lua.create_table()?;
            for (name, declared) in self.columns {
                let column = lua.create_table()?;
                column.set("name", lua.create_string(name.as_bytes())?)?;
                if let Some(declared) = declared {
                    column.set("type", lua.create_string(declared.as_bytes())?)?;
                }
                columns.push(column)?;
            }
            result.set("columns", columns)?;
            let rows = lua.create_table()?;
            let kinds = self.kinds.then(|| lua.create_table()).transpose()?;
            for row in self.rows {
                if let Some(kinds) = &kinds {
                    kinds.push(lua.create_sequence_from(row.iter().map(Cell::kind))?)?;
                }
                let values = lua.create_table()?;
                for cell in row {
                    values.push(cell.value(lua)?)?;
                }
                rows.push(values)?;
            }
            result.set("rows", rows)?;
            if let Some(kinds) = kinds {
                result.set("kinds", kinds)?;
            }
            result.set("changes", self.changes as f64)?;
            result.set("last_id", self.last_id as f64)?;
            result.set("cut", self.cut)?;
            Ok(MultiValue::from_iter([Value::Table(result)]))
        })
    }
}

/// The words of what kind of failure an error code is.
fn kind_of(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::ConstraintViolation => "constraint",
        ErrorCode::DatabaseBusy => "busy",
        ErrorCode::DatabaseLocked => "locked",
        ErrorCode::ReadOnly => "readonly",
        ErrorCode::OperationInterrupted => "interrupted",
        ErrorCode::CannotOpen => "cantopen",
        ErrorCode::DatabaseCorrupt => "corrupt",
        ErrorCode::NotADatabase => "notadb",
        ErrorCode::DiskFull => "full",
        ErrorCode::TooBig => "toobig",
        ErrorCode::TypeMismatch => "mismatch",
        ErrorCode::SchemaChanged => "schema",
        ErrorCode::ParameterOutOfRange => "bind",
        ErrorCode::PermissionDenied | ErrorCode::AuthorizationForStatementDenied => "denied",
        ErrorCode::SystemIoFailure => "io",
        ErrorCode::OutOfMemory => "memory",
        _ => "error",
    }
}

/// What SQLite said, as a failure of the library: the code `database`, a kind and, where it says
/// where in the statement, the byte (from 1).
fn database(what: &str, error: &Error) -> Failure {
    let (kind, at, message): (&str, Option<usize>, String) = match error {
        Error::SqlInputError {
            error, msg, offset, ..
        } => {
            let syntax = msg.contains("syntax error")
                || msg.contains("incomplete input")
                || msg.starts_with("unrecognized token");
            (
                if syntax {
                    "syntax"
                } else {
                    kind_of(error.code)
                },
                usize::try_from(*offset).ok().map(|offset| offset + 1),
                msg.clone(),
            )
        }
        Error::SqliteFailure(failure, text) => (
            kind_of(failure.code),
            None,
            text.clone().unwrap_or_else(|| failure.to_string()),
        ),
        Error::MultipleStatement => (
            "multiple",
            None,
            "more than one statement (db:exec runs several)".to_owned(),
        ),
        Error::InvalidParameterCount(given, expected) => (
            "bind",
            None,
            format!("{given} values were given for {expected} parameters"),
        ),
        Error::InvalidParameterName(name) => (
            "bind",
            None,
            format!("the statement has no parameter {name}"),
        ),
        Error::Empty => ("empty", None, "there is no statement in it".to_owned()),
        other => ("error", None, other.to_string()),
    };
    let failure = Failure::new("database", format!("{what}: {message}")).kind(kind);
    match at {
        Some(at) => failure.at(at),
        None => failure,
    }
}

fn closed(what: &str) -> Failure {
    Failure::new("invalid", format!("{what}: the database is closed"))
}

fn utf8<'a>(
    text: &'a mlua::String,
    what: &str,
    name: &str,
) -> mlua::Result<std::borrow::Cow<'a, str>> {
    match text.to_str() {
        Ok(text) => Ok(std::borrow::Cow::Owned(text.to_owned())),
        Err(_) => Err(Failure::new(
            "invalid",
            format!("{what}: {name} is not UTF-8 (a blob is `sqlite.blob(bytes)`)"),
        )
        .raise()),
    }
}

/// A Lua value as what is bound.
fn param(value: &Value, what: &str) -> mlua::Result<Sql> {
    match value {
        Value::LightUserData(pointer) if pointer.0.is_null() => Ok(Sql::Null),
        Value::Integer(number) => Ok(Sql::Integer(*number)),
        Value::Number(number) => Ok(
            if number.fract() == 0.0 && number.abs() < 9.223_372_036_854_775e18 {
                Sql::Integer(*number as i64)
            } else {
                Sql::Real(*number)
            },
        ),
        Value::String(text) => Ok(Sql::Text(
            utf8(text, what, "a text parameter")?.into_owned(),
        )),
        Value::UserData(data) => match data.borrow::<Blob>() {
            Ok(blob) => Ok(Sql::Blob(blob.0.clone())),
            Err(_) => Err(mistake(what)),
        },
        _ => Err(mistake(what)),
    }
}

fn mistake(what: &str) -> mlua::Error {
    crate::runtime::fault(format!(
        "{what}: a parameter is a number, a text, `sqlite.blob(bytes)` or `sqlite.null`"
    ))
}

/// The table of parameters: a list, or a map of the names the statement has.
fn params_of(table: Option<Table>, what: &str) -> mlua::Result<Params> {
    let Some(table) = table else {
        return Ok(Params::None);
    };
    let length = table.raw_len();
    let mut count = 0;
    let mut named = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        count += 1;
        match key {
            Value::String(name) if length == 0 => {
                let name = utf8(&name, what, "a parameter's name")?.into_owned();
                named.push((name, param(&value, what)?));
            }
            Value::Integer(_) | Value::Number(_) if named.is_empty() => {}
            _ => {
                return Err(crate::runtime::fault(format!(
                    "{what}: the parameters are a list, or a table of names"
                )));
            }
        }
    }
    if length > 0 {
        if count != length {
            return Err(crate::runtime::fault(format!(
                "{what}: the parameters are a list, or a table of names"
            )));
        }
        let mut values = Vec::with_capacity(length);
        for index in 1..=length {
            values.push(param(&table.raw_get::<Value>(index)?, what)?);
        }
        return Ok(Params::List(values));
    }
    if named.is_empty() {
        Ok(Params::List(Vec::new()))
    } else {
        Ok(Params::Named(named))
    }
}

/// The parameters of `statement` given their values.
fn bind(statement: &mut Statement<'_>, params: &Params) -> Result<(), Error> {
    match params {
        Params::None | Params::List(_) => {
            let values: &[Sql] = match params {
                Params::List(values) => values,
                _ => &[],
            };
            let expected = statement.parameter_count();
            if values.len() != expected {
                return Err(Error::InvalidParameterCount(values.len(), expected));
            }
            for (index, value) in values.iter().enumerate() {
                statement.raw_bind_parameter(index + 1, value)?;
            }
        }
        Params::Named(pairs) => {
            for (name, value) in pairs {
                let mut found = statement.parameter_index(name)?;
                if found.is_none() && !name.starts_with([':', '@', '$']) {
                    for prefix in [':', '@', '$'] {
                        found = statement.parameter_index(&format!("{prefix}{name}"))?;
                        if found.is_some() {
                            break;
                        }
                    }
                }
                let index = found.ok_or_else(|| Error::InvalidParameterName(name.clone()))?;
                statement.raw_bind_parameter(index, value)?;
            }
        }
    }
    Ok(())
}

fn cell(value: ValueRef<'_>) -> Cell {
    match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(number) => Cell::Integer(number),
        ValueRef::Real(number) => Cell::Real(number),
        ValueRef::Text(bytes) => Cell::Text(bytes.to_vec()),
        ValueRef::Blob(bytes) => Cell::Blob(bytes.to_vec()),
    }
}

/// Runs one statement and gathers what it gives, up to `max_rows` rows.
fn run(
    connection: &Connection,
    sql: &str,
    params: &Params,
    max_rows: usize,
    kinds: bool,
) -> Result<Output, Error> {
    let mut statement = connection.prepare(sql)?;
    bind(&mut statement, params)?;
    let columns: Vec<(String, Option<String>)> = statement
        .columns()
        .map(|column| {
            (
                column.name().to_owned(),
                column.decl_type().map(str::to_owned),
            )
        })
        .collect();
    let writes = !statement.readonly();
    let mut rows = Vec::new();
    let mut cut = false;
    {
        let mut results = statement.raw_query();
        while let Some(row) = results.next()? {
            if rows.len() >= max_rows {
                cut = true;
                break;
            }
            let mut values = Vec::with_capacity(columns.len());
            for index in 0..columns.len() {
                values.push(cell(row.get_ref(index)?));
            }
            rows.push(values);
        }
    }
    drop(statement);
    Ok(Output {
        columns,
        rows,
        kinds,
        cut,
        changes: if writes { connection.changes() } else { 0 },
        last_id: connection.last_insert_rowid(),
    })
}

/// A database: opened (and later closed) by its lane, which holds it.
struct Db {
    core: Rc<Core>,
    lane: Lane,
    open: RefCell<Option<Opening>>,
    connection: Arc<Mutex<Option<Connection>>>,
    interrupt: Arc<Mutex<Option<Arc<InterruptHandle>>>>,
}

/// What `sqlite.open` was asked, until the lane opens it.
struct Opening {
    path: Option<PathBuf>,
    read_only: bool,
    create: bool,
    busy: Duration,
}

fn open_connection(opening: &Opening) -> Result<Connection, Failure> {
    let what = "sqlite.open";
    let flags = OpenFlags::SQLITE_OPEN_NO_MUTEX
        | if opening.read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        } else if opening.create {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        };
    let connection = match &opening.path {
        None => Connection::open_in_memory_with_flags(
            OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE,
        ),
        Some(path) => {
            // A file that is not there and is not to be made is what the system says of it.
            if opening.read_only || !opening.create {
                std::fs::metadata(path).map_err(|why| machine_failure(what, path, &why))?;
            }
            Connection::open_with_flags(path, flags)
        }
    }
    .map_err(|error| {
        let failure = database(what, &error);
        match &opening.path {
            Some(path) => failure.path(path),
            None => failure,
        }
    })?;
    connection
        .busy_timeout(opening.busy)
        .map_err(|error| database(what, &error))?;
    Ok(connection)
}

/// Ends the statement a job is in where the task that waits for it is given up.
fn end_when_unwanted(cancel: &Cancel, handle: Option<Arc<InterruptHandle>>) -> Arc<Mutex<bool>> {
    let live = Arc::new(Mutex::new(true));
    if let Some(handle) = handle {
        let live = Arc::clone(&live);
        cancel.on_unwanted(move || {
            // Only while the statement is in its call: a database that has gone on to another
            // statement is not interrupted by the one before.
            let running = live.lock().unwrap_or_else(PoisonError::into_inner);
            if *running {
                handle.interrupt();
            }
        });
    }
    live
}

impl UserData for Db {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // db:opening(done): opens it, on the lane.
        methods.add_method("opening", |_, this, done: Function| {
            let Some(opening) = this.open.borrow_mut().take() else {
                return Err(crate::runtime::fault("sqlite.open: it is open already"));
            };
            let connection = Arc::clone(&this.connection);
            let interrupt = Arc::clone(&this.interrupt);
            Ok(this.lane.start(&this.core, done, move |_| {
                let opened = open_connection(&opening)?;
                *interrupt.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Arc::new(opened.get_interrupt_handle()));
                *connection.lock().unwrap_or_else(PoisonError::into_inner) = Some(opened);
                let reply: Reply = Box::new(|_| Ok(MultiValue::new()));
                Ok(reply)
            }))
        });
        // db:run(done, sql[, params[, { max_rows, kinds }]]) -> { columns, rows, changes, last_id, cut }
        methods.add_method(
            "run",
            |_,
             this,
             (done, sql, params, options): (
                Function,
                mlua::String,
                Option<Table>,
                Option<Table>,
            )| {
                let what = "db:run";
                let sql = utf8(&sql, what, "the statement")?.into_owned();
                let params = params_of(params, what)?;
                let mut max_rows = MAX_ROWS;
                let mut kinds = false;
                if let Some(options) = &options {
                    crate::runtime::options::check("db.run", options)?;
                    kinds = options.get::<Option<bool>>("kinds")?.unwrap_or(false);
                    if let Some(most) = options.get::<Option<f64>>("max_rows")? {
                        if most.fract() != 0.0 || !(0.0..=1e9).contains(&most) {
                            return Err(crate::runtime::fault(format!(
                                "{what}: max_rows is a whole number from 0"
                            )));
                        }
                        max_rows = most as usize;
                    }
                }
                let connection = Arc::clone(&this.connection);
                let interrupt = Arc::clone(&this.interrupt);
                Ok(this.lane.start(&this.core, done, move |cancel| {
                    let guard = connection.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(held) = guard.as_ref() else {
                        return Err(closed(what));
                    };
                    let handle = interrupt
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    let live = end_when_unwanted(cancel, handle);
                    let outcome = run(held, &sql, &params, max_rows, kinds);
                    *live.lock().unwrap_or_else(PoisonError::into_inner) = false;
                    match outcome {
                        Ok(output) => Ok(output.reply()),
                        Err(_) if cancel.why().is_some() => Err(Failure::new(
                            cancel.why().unwrap_or("cancelled"),
                            format!("{what}: it was given up"),
                        )),
                        Err(error) => Err(database(what, &error)),
                    }
                }))
            },
        );
        // db:exec(done, sql): several statements.
        methods.add_method("exec", |_, this, (done, sql): (Function, mlua::String)| {
            let what = "db:exec";
            let sql = utf8(&sql, what, "the statements")?.into_owned();
            let connection = Arc::clone(&this.connection);
            let interrupt = Arc::clone(&this.interrupt);
            Ok(this.lane.start(&this.core, done, move |cancel| {
                let guard = connection.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(held) = guard.as_ref() else {
                    return Err(closed(what));
                };
                let handle = interrupt
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                let live = end_when_unwanted(cancel, handle);
                let outcome = held.execute_batch(&sql);
                *live.lock().unwrap_or_else(PoisonError::into_inner) = false;
                match outcome {
                    Ok(()) => {
                        let reply: Reply = Box::new(|_| Ok(MultiValue::new()));
                        Ok(reply)
                    }
                    Err(_) if cancel.why().is_some() => Err(Failure::new(
                        cancel.why().unwrap_or("cancelled"),
                        format!("{what}: it was given up"),
                    )),
                    Err(error) => Err(database(what, &error)),
                }
            }))
        });
        // db:interrupt(): ends the statement that is running, from any task; the database stays.
        methods.add_method("interrupt", |_, this, ()| {
            let handle = this
                .interrupt
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(handle) = handle {
                handle.interrupt();
            }
            Ok(())
        });
        // db:close(done): after what was asked before it.
        methods.add_method("close", |_, this, done: Function| {
            let connection = Arc::clone(&this.connection);
            Ok(this.lane.start(&this.core, done, move |_| {
                connection
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take();
                let reply: Reply = Box::new(|_| Ok(MultiValue::new()));
                Ok(reply)
            }))
        });
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("version", rusqlite::version())?;
    table.set("null", Value::NULL)?;
    // sqlite.blob(bytes) -> a value that is bound as a blob
    table.set(
        "blob",
        lua.create_function(|_, bytes: mlua::String| Ok(Blob(bytes.as_bytes().to_vec())))?,
    )?;
    // sqlite.open(path | ":memory:"[, { read_only, create, busy }]) -> a database to `:opening(done)`
    let at = Rc::clone(core);
    table.set(
        "open",
        lua.create_function(move |_, (path, options): (mlua::String, Option<Table>)| {
            let what = "sqlite.open";
            let mut opening = Opening {
                path: (&*path.as_bytes() != b":memory:").then(|| path_of(&at, &path)),
                read_only: false,
                create: true,
                busy: Duration::from_secs(5),
            };
            if let Some(options) = &options {
                crate::runtime::options::check(what, options)?;
                opening.read_only = options.get::<Option<bool>>("read_only")?.unwrap_or(false);
                opening.create = options.get::<Option<bool>>("create")?.unwrap_or(true);
                if let Some(busy) = options.get::<Option<f64>>("busy")? {
                    if !(0.0..=MOST_BUSY).contains(&busy) {
                        return Err(crate::runtime::fault(format!(
                            "{what}: busy is seconds, from 0 to {MOST_BUSY}"
                        )));
                    }
                    opening.busy = Duration::from_secs_f64(busy);
                }
            }
            let lane = Lane::new().map_err(|why| {
                Failure::new(
                    "io",
                    format!("{what}: a thread to work on it could not be made: {why}"),
                )
                .raise()
            })?;
            Ok(Db {
                core: Rc::clone(&at),
                lane,
                open: RefCell::new(Some(opening)),
                connection: Arc::new(Mutex::new(None)),
                interrupt: Arc::new(Mutex::new(None)),
            })
        })?,
    )?;
    Ok(table)
}

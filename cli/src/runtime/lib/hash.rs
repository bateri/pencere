//! `hash`: digests of text and of files.

use std::io::Read as _;
use std::rc::Rc;

use mlua::{Function, Lua, Table, UserData, UserDataMethods};
use sha2::{Digest as _, Sha256, Sha512};

use super::fs::{path_of, wanted};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work;

/// How much of a file is read for one turn of the digest.
const PIECE: usize = 1 << 20;

pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// A digest that is being made.
#[derive(Clone)]
enum State {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl State {
    fn named(name: &str, what: &str) -> mlua::Result<Self> {
        match name {
            "sha256" => Ok(Self::Sha256(Sha256::new())),
            "sha512" => Ok(Self::Sha512(Sha512::new())),
            other => Err(crate::runtime::fault(format!(
                "{what}: the algorithms are \"sha256\" and \"sha512\", not {other:?}"
            ))),
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Sha256(state) => state.update(data),
            Self::Sha512(state) => state.update(data),
        }
    }

    /// The digest of what was given so far; more may be given after.
    fn hex(&self) -> String {
        match self.clone() {
            Self::Sha256(state) => hex(&state.finalize()),
            Self::Sha512(state) => hex(&state.finalize()),
        }
    }

    /// The bytes of the digest, and how long a block of the algorithm is (what an HMAC needs).
    fn finish(self) -> (Vec<u8>, usize) {
        match self {
            Self::Sha256(state) => (state.finalize().to_vec(), 64),
            Self::Sha512(state) => (state.finalize().to_vec(), 128),
        }
    }
}

/// RFC 2104.
fn hmac(name: &str, key: &[u8], data: &[u8]) -> mlua::Result<String> {
    let (_, block) = State::named(name, "hash.hmac")?.finish();
    let mut key = key.to_vec();
    if key.len() > block {
        let mut state = State::named(name, "hash.hmac")?;
        state.update(&key);
        key = state.finish().0;
    }
    key.resize(block, 0);
    let pad = |with: u8| -> Vec<u8> { key.iter().map(|byte| byte ^ with).collect() };
    let mut inner = State::named(name, "hash.hmac")?;
    inner.update(&pad(0x36));
    inner.update(data);
    let mut outer = State::named(name, "hash.hmac")?;
    outer.update(&pad(0x5c));
    outer.update(&inner.finish().0);
    Ok(outer.hex())
}

/// The digest `hash.new` gives: `:update(data)` and `:hex()`.
struct Hasher {
    state: std::cell::RefCell<State>,
}

impl UserData for Hasher {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("update", |_, this, data: mlua::String| {
            this.state.borrow_mut().update(&data.as_bytes());
            Ok(())
        });
        methods.add_method("hex", |_, this, ()| Ok(this.state.borrow().hex()));
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // hash.sha256(data), hash.sha512(data) -> lowercase hex digits
    for name in ["sha256", "sha512"] {
        table.set(
            name,
            lua.create_function(move |_, data: mlua::String| {
                let mut state = State::named(name, "hash")?;
                state.update(&data.as_bytes());
                Ok(state.hex())
            })?,
        )?;
    }
    // hash.hmac(algorithm, key, data) -> hex
    table.set(
        "hmac",
        lua.create_function(
            |_, (algorithm, key, data): (String, mlua::String, mlua::String)| {
                hmac(&algorithm, &key.as_bytes(), &data.as_bytes())
            },
        )?,
    )?;
    // hash.new(algorithm) -> a digest to `:update` and ask for its `:hex()`
    table.set(
        "new",
        lua.create_function(|_, algorithm: String| {
            Ok(Hasher {
                state: std::cell::RefCell::new(State::named(&algorithm, "hash.new")?),
            })
        })?,
    )?;
    // hash.file(path[, algorithm]) -> hex; the file is read off the loop.
    let at = Rc::clone(core);
    table.set(
        "file",
        lua.create_function(
            move |_, (done, path, algorithm): (Function, mlua::String, Option<String>)| {
                let path = path_of(&at, &path);
                let mut state =
                    State::named(algorithm.as_deref().unwrap_or("sha256"), "hash.file")?;
                Ok(work::start(&at, done, None, move |cancel| {
                    let fail = |why: std::io::Error| machine_failure("hash.file", &path, &why);
                    let mut file = std::fs::File::open(&path).map_err(fail)?;
                    if file.metadata().map_err(fail)?.is_dir() {
                        return Err(Failure::new(
                            "is-a-directory",
                            format!("hash.file: {}: is a directory", path.display()),
                        )
                        .path(&path));
                    }
                    let mut chunk = vec![0u8; PIECE];
                    loop {
                        wanted(cancel, "hash.file")?;
                        let got = file.read(&mut chunk).map_err(fail)?;
                        if got == 0 {
                            break;
                        }
                        state.update(chunk.get(..got).unwrap_or_default());
                    }
                    Ok(work::value(state.hex()))
                }))
            },
        )?,
    )?;
    Ok(table)
}

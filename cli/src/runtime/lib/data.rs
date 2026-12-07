//! `base64`, `hex`, `random`, `gzip` and `url`: small things made of bytes and text.

use std::io::{Read as _, Write as _};
use std::rc::Rc;

use mlua::{Function, Lua, Table, Value};

use super::fs::{path_of, wanted};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work;

fn invalid(message: String, at: Option<usize>) -> mlua::Error {
    let failure = Failure::new("invalid", message);
    match at {
        Some(at) => failure.at(at),
        None => failure,
    }
    .raise()
}

/// The most `random.bytes` gives at once.
const MOST_RANDOM: usize = 1 << 20;

/// What `gzip.decode` gives at most, unless it is told another: a small file may be a large one when it is read.
const MOST_DECODED: u64 = 1 << 30;

pub(super) fn natives(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    native.set("base64", base64(lua)?)?;
    native.set("hex", hex(lua)?)?;
    native.set("random", random(lua)?)?;
    native.set("gzip", gzip(lua, core)?)?;
    native.set("url", url(lua)?)?;
    Ok(())
}

// ---- base64 --------------------------------------------------------------------------------------

fn base64(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // base64.encode(data[, { url =, pad = }]): the standard alphabet and padding; `url` is the URL-safe
    // alphabet, which is not padded unless `pad` says so.
    table.set(
        "encode",
        lua.create_function(|_, (data, options): (mlua::String, Option<Table>)| {
            let (mut url, mut pad) = (false, None);
            if let Some(options) = options {
                crate::runtime::options::check("base64.encode", &options)?;
                url = options.get::<Option<bool>>("url")?.unwrap_or(false);
                pad = options.get::<Option<bool>>("pad")?;
            }
            let pad = pad.unwrap_or(!url);
            let bytes = data.as_bytes();
            let mut text = if url {
                pencere_wire::base64::encode_url(&bytes)
            } else {
                pencere_wire::base64::encode(&bytes)
            };
            if pad && url {
                while text.len() % 4 != 0 {
                    text.push('=');
                }
            } else if !pad && !url {
                text.truncate(text.trim_end_matches('=').len());
            }
            Ok(text)
        })?,
    )?;
    // base64.decode(text[, { url = }]) -> bytes; the padding may be left off.
    table.set(
        "decode",
        lua.create_function(|lua, (text, options): (mlua::String, Option<Table>)| {
            let mut url = false;
            if let Some(options) = options {
                crate::runtime::options::check("base64.decode", &options)?;
                url = options.get::<Option<bool>>("url")?.unwrap_or(false);
            }
            let given = text.as_bytes();
            let mut symbols: Vec<u8> = given.to_vec();
            if url {
                for byte in &mut symbols {
                    *byte = match *byte {
                        b'-' => b'+',
                        b'_' => b'/',
                        other => other,
                    };
                }
            }
            if !symbols.contains(&b'=') {
                while !symbols.len().is_multiple_of(4) && symbols.len() % 4 != 1 {
                    symbols.push(b'=');
                }
            }
            match pencere_wire::base64::decode(&symbols) {
                Some(bytes) => lua.create_string(bytes),
                None => {
                    let alphabet = |byte: u8| {
                        byte.is_ascii_alphanumeric()
                            || byte == b'='
                            || if url {
                                byte == b'-' || byte == b'_'
                            } else {
                                byte == b'+' || byte == b'/'
                            }
                    };
                    let at = given
                        .iter()
                        .position(|byte| !alphabet(*byte))
                        .map(|at| at + 1);
                    Err(invalid(
                        format!(
                            "base64.decode: not {} base64",
                            if url { "URL-safe" } else { "standard" }
                        ),
                        at,
                    ))
                }
            }
        })?,
    )?;
    Ok(table)
}

// ---- hex -----------------------------------------------------------------------------------------

fn hex(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set(
        "encode",
        lua.create_function(|_, data: mlua::String| Ok(super::hash::hex(&data.as_bytes())))?,
    )?;
    // hex.decode(text) -> bytes; capitals and small letters both.
    table.set(
        "decode",
        lua.create_function(|lua, text: mlua::String| {
            let given = text.as_bytes();
            if !given.len().is_multiple_of(2) {
                return Err(invalid(
                    "hex.decode: the digits come in twos, and these are odd in number".to_owned(),
                    Some(given.len()),
                ));
            }
            let mut bytes = Vec::with_capacity(given.len() / 2);
            for (index, pair) in given.chunks(2).enumerate() {
                let digit = |byte: u8, at: usize| -> mlua::Result<u8> {
                    char::from(byte)
                        .to_digit(16)
                        .and_then(|digit| u8::try_from(digit).ok())
                        .ok_or_else(|| {
                            invalid(
                                "hex.decode: not a hexadecimal digit".to_owned(),
                                Some(at + 1),
                            )
                        })
                };
                let high = digit(pair.first().copied().unwrap_or(0), index * 2)?;
                let low = digit(pair.get(1).copied().unwrap_or(0), index * 2 + 1)?;
                bytes.push(high << 4 | low);
            }
            lua.create_string(bytes)
        })?,
    )?;
    Ok(table)
}

// ---- random --------------------------------------------------------------------------------------

/// `count` bytes from the system's source of them.
fn random_bytes(count: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; count];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn count_of(count: f64, what: &str) -> mlua::Result<usize> {
    if count.fract() != 0.0 || !(0.0..=MOST_RANDOM as f64).contains(&count) {
        return Err(crate::runtime::fault(format!(
            "{what}: a number of bytes, from 0 to {MOST_RANDOM}"
        )));
    }
    Ok(count as usize)
}

fn random(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set(
        "bytes",
        lua.create_function(|lua, count: f64| {
            let count = count_of(count, "random.bytes")?;
            lua.create_string(
                random_bytes(count)
                    .map_err(|why| super::fail("random.bytes", "/dev/urandom", &why))?,
            )
        })?,
    )?;
    // random.hex(n) -> 2n hex digits
    table.set(
        "hex",
        lua.create_function(|_, count: f64| {
            let count = count_of(count, "random.hex")?;
            Ok(super::hash::hex(&random_bytes(count).map_err(|why| {
                super::fail("random.hex", "/dev/urandom", &why)
            })?))
        })?,
    )?;
    // random.uuid() -> a version 4 UUID
    table.set(
        "uuid",
        lua.create_function(|_, ()| {
            let mut bytes =
                random_bytes(16).map_err(|why| super::fail("random.uuid", "/dev/urandom", &why))?;
            if let Some(byte) = bytes.get_mut(6) {
                *byte = *byte & 0x0f | 0x40;
            }
            if let Some(byte) = bytes.get_mut(8) {
                *byte = *byte & 0x3f | 0x80;
            }
            let digits = super::hash::hex(&bytes);
            Ok(format!(
                "{}-{}-{}-{}-{}",
                digits.get(0..8).unwrap_or_default(),
                digits.get(8..12).unwrap_or_default(),
                digits.get(12..16).unwrap_or_default(),
                digits.get(16..20).unwrap_or_default(),
                digits.get(20..32).unwrap_or_default()
            ))
        })?,
    )?;
    Ok(table)
}

/// What a job that made bytes tells the app: a string, not a list of numbers.
fn bytes_reply(bytes: Vec<u8>) -> work::Reply {
    Box::new(move |lua| {
        Ok(mlua::MultiValue::from_iter([Value::String(
            lua.create_string(&bytes)?,
        )]))
    })
}

// ---- gzip ----------------------------------------------------------------------------------------

fn gzip(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // gzip.encode(bytes): off the loop.
    let at = Rc::clone(core);
    table.set(
        "encode",
        lua.create_function(move |_, (done, data): (Function, mlua::String)| {
            let data = data.as_bytes().to_vec();
            Ok(work::start(&at, done, None, move |cancel| {
                wanted(cancel, "gzip.encode")?;
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                encoder
                    .write_all(&data)
                    .and_then(|()| encoder.finish())
                    .map(bytes_reply)
                    .map_err(|why| Failure::new("io", format!("gzip.encode: {why}")))
            }))
        })?,
    )?;
    // gzip.decode(bytes | { path = }[, { max = }]): off the loop; more than `max` bytes (a gigabyte by default)
    // is `too-large`.
    let at = Rc::clone(core);
    table.set(
        "decode",
        lua.create_function(
            move |_, (done, source, options): (Function, Value, Option<Table>)| {
                let mut most = MOST_DECODED;
                if let Some(options) = options {
                    crate::runtime::options::check("gzip.decode", &options)?;
                    if let Some(max) = options.get::<Option<f64>>("max")? {
                        if max.fract() != 0.0 || max < 0.0 {
                            return Err(crate::runtime::fault(
                                "gzip.decode: max is a number of bytes",
                            ));
                        }
                        most = max as u64;
                    }
                }
                enum Input {
                    Bytes(Vec<u8>),
                    File(std::path::PathBuf),
                }
                let input = match source {
                    Value::String(bytes) => Input::Bytes(bytes.as_bytes().to_vec()),
                    Value::Table(from) => {
                        for pair in from.pairs::<Value, Value>() {
                            if !matches!(pair?.0, Value::String(key) if &*key.as_bytes() == b"path")
                            {
                                return Err(crate::runtime::fault(
                                    "gzip.decode: the table has a `path` and nothing else",
                                ));
                            }
                        }
                        match from.get::<Option<mlua::String>>("path")? {
                            Some(path) => Input::File(path_of(&at, &path)),
                            None => {
                                return Err(crate::runtime::fault(
                                    "gzip.decode: the table has a `path` (or give the bytes)",
                                ));
                            }
                        }
                    }
                    _ => {
                        return Err(crate::runtime::fault(
                            "gzip.decode: takes bytes, or a table with a `path`",
                        ));
                    }
                };
                Ok(work::start(&at, done, None, move |cancel| {
                    wanted(cancel, "gzip.decode")?;
                    let reader: Box<dyn std::io::Read> = match input {
                        Input::Bytes(bytes) => Box::new(std::io::Cursor::new(bytes)),
                        Input::File(path) => Box::new(
                            std::fs::File::open(&path)
                                .map_err(|why| machine_failure("gzip.decode", &path, &why))?,
                        ),
                    };
                    let mut decoder = flate2::read::MultiGzDecoder::new(reader).take(most + 1);
                    let mut out = Vec::new();
                    let mut chunk = vec![0u8; 1 << 16];
                    loop {
                        wanted(cancel, "gzip.decode")?;
                        let got = decoder.read(&mut chunk).map_err(|why| {
                            Failure::new("invalid", format!("gzip.decode: {why}"))
                        })?;
                        if got == 0 {
                            break;
                        }
                        out.extend_from_slice(chunk.get(..got).unwrap_or_default());
                    }
                    if out.len() as u64 > most {
                        return Err(Failure::new(
                            "too-large",
                            format!("gzip.decode: more than {most} bytes"),
                        ));
                    }
                    Ok(bytes_reply(out))
                }))
            },
        )?,
    )?;
    Ok(table)
}

// ---- url -----------------------------------------------------------------------------------------

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

fn decoded(text: &[u8], what: &str, plus: bool) -> mlua::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(&byte) = text.get(at) {
        if byte == b'%' {
            let pair = text.get(at + 1..at + 3).unwrap_or_default();
            let value = std::str::from_utf8(pair)
                .ok()
                .filter(|pair| pair.len() == 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok());
            match value {
                Some(value) => out.push(value),
                None => {
                    return Err(invalid(
                        format!("{what}: a `%` is followed by two hexadecimal digits"),
                        Some(at + 1),
                    ));
                }
            }
            at += 3;
        } else {
            out.push(if plus && byte == b'+' { b' ' } else { byte });
            at += 1;
        }
    }
    Ok(out)
}

fn url(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // url.encode(text[, { keep = "" }]): every byte but letters, digits and `-._~` as `%XX`, and the bytes of
    // `keep` as they are.
    table.set(
        "encode",
        lua.create_function(|_, (text, options): (mlua::String, Option<Table>)| {
            let mut keep: Vec<u8> = Vec::new();
            if let Some(options) = options {
                crate::runtime::options::check("url.encode", &options)?;
                if let Some(kept) = options.get::<Option<mlua::String>>("keep")? {
                    keep = kept.as_bytes().to_vec();
                }
            }
            let mut out = String::new();
            for byte in text.as_bytes().iter() {
                if unreserved(*byte) || keep.contains(byte) {
                    out.push(char::from(*byte));
                } else {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
            Ok(out)
        })?,
    )?;
    // url.decode(text) -> bytes; `+` is a plus (it is a space only in a query: `url.query`).
    table.set(
        "decode",
        lua.create_function(|lua, text: mlua::String| {
            lua.create_string(decoded(&text.as_bytes(), "url.decode", false)?)
        })?,
    )?;
    // url.query(text) -> { name = value }: `a=1&b=x%20y`, with or without the `?`; `+` is a space; a name that
    // comes again keeps its last value; a name with no `=` is the empty text.
    table.set(
        "query",
        lua.create_function(|lua, text: mlua::String| {
            let given = text.as_bytes();
            let body = given.strip_prefix(b"?").unwrap_or(&given);
            let found = lua.create_table()?;
            for part in body
                .split(|byte| *byte == b'&')
                .filter(|part| !part.is_empty())
            {
                let (name, value) = match part.iter().position(|byte| *byte == b'=') {
                    Some(at) => (
                        part.get(..at).unwrap_or_default(),
                        part.get(at + 1..).unwrap_or_default(),
                    ),
                    None => (part, &b""[..]),
                };
                found.set(
                    lua.create_string(decoded(name, "url.query", true)?)?,
                    lua.create_string(decoded(value, "url.query", true)?)?,
                )?;
            }
            Ok(found)
        })?,
    )?;
    // url.parse(text) -> { scheme, userinfo, host, port, path, query, fragment }
    table.set(
        "parse",
        lua.create_function(|lua, text: mlua::String| {
            let given = text
                .to_str()
                .map_err(|_| invalid("url.parse: the text is not UTF-8".to_owned(), None))?;
            let parts = parse_url(&given)
                .map_err(|(why, at)| invalid(format!("url.parse: {why}"), Some(at)))?;
            let table = lua.create_table()?;
            table.set("scheme", parts.scheme)?;
            table.set("userinfo", parts.userinfo)?;
            table.set("host", parts.host)?;
            table.set("port", parts.port)?;
            table.set("path", parts.path)?;
            table.set("query", parts.query)?;
            table.set("fragment", parts.fragment)?;
            Ok(table)
        })?,
    )?;
    Ok(table)
}

struct Parts {
    scheme: String,
    userinfo: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

/// A URL taken apart as it is written: nothing is decoded, and the scheme and the host are in small letters.
fn parse_url(text: &str) -> Result<Parts, (String, usize)> {
    let colon = text.find(':').filter(|colon| {
        text.get(..*colon).is_some_and(|scheme| {
            scheme
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        })
    });
    let Some(colon) = colon else {
        return Err(("it starts with a scheme (`https:`)".to_owned(), 1));
    };
    let scheme = text.get(..colon).unwrap_or_default().to_ascii_lowercase();
    let mut rest = text.get(colon + 1..).unwrap_or_default();
    let mut at = colon + 1;
    let (mut fragment, mut query) = (None, None);
    if let Some(hash) = rest.find('#') {
        fragment = Some(rest.get(hash + 1..).unwrap_or_default().to_owned());
        rest = rest.get(..hash).unwrap_or_default();
    }
    if let Some(mark) = rest.find('?') {
        query = Some(rest.get(mark + 1..).unwrap_or_default().to_owned());
        rest = rest.get(..mark).unwrap_or_default();
    }
    let (mut userinfo, mut host, mut port) = (None, None, None);
    let mut path = rest;
    if let Some(after) = rest.strip_prefix("//") {
        at += 2;
        let end = after.find('/').unwrap_or(after.len());
        let authority = after.get(..end).unwrap_or_default();
        path = after.get(end..).unwrap_or_default();
        let mut hostport = authority;
        if let Some(sign) = authority.rfind('@') {
            userinfo = Some(authority.get(..sign).unwrap_or_default().to_owned());
            hostport = authority.get(sign + 1..).unwrap_or_default();
            at += sign + 1;
        }
        let (name, digits) = if hostport.starts_with('[') {
            match hostport.find(']') {
                Some(close) => (
                    hostport.get(..=close).unwrap_or_default(),
                    hostport
                        .get(close + 1..)
                        .unwrap_or_default()
                        .strip_prefix(':'),
                ),
                None => return Err(("a `[` is closed by a `]`".to_owned(), at + 1)),
            }
        } else {
            match hostport.rfind(':') {
                Some(colon) => (
                    hostport.get(..colon).unwrap_or_default(),
                    hostport.get(colon + 1..),
                ),
                None => (hostport, None),
            }
        };
        if let Some(digits) = digits.filter(|digits| !digits.is_empty()) {
            port = Some(digits.parse::<u16>().map_err(|_| {
                (
                    "the port is a number from 0 to 65535".to_owned(),
                    at + name.len() + 2,
                )
            })?);
        }
        host = Some(name.to_ascii_lowercase());
    }
    Ok(Parts {
        scheme,
        userinfo,
        host,
        port,
        path: path.to_owned(),
        query,
        fragment,
    })
}

//! `json`: values to text and back.
//!
//! A text is read into Lua values as it goes (so that the order the members of an object came in can be kept),
//! and a value is written by this file's own writer (so that an object that was read in order is written in
//! it). The grammar and the way a number is written are serde_json's.

use std::collections::{HashMap, HashSet};
use std::fmt;

use mlua::{Lua, Table, Value};
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::runtime::convert::{Mark, mark_of, number_text, object_marker, ordered_marker};
use crate::runtime::failure::Failure;

/// How deep a value may be before it is taken for one that contains itself.
const DEPTH: usize = 128;

fn invalid(message: String) -> mlua::Error {
    Failure::new("invalid", message).raise()
}

/// What `json.decode` and `json.lines` are asked for.
#[derive(Clone, Copy)]
struct How {
    /// A member that is `null` is `json.null` (it is left out otherwise).
    nulls: bool,
    /// An object keeps the order its members came in.
    ordered: bool,
    /// `//` and `/* */` are read as white space.
    comments: bool,
}

impl How {
    fn of(what: &str, options: Option<&Table>) -> mlua::Result<Self> {
        let mut how = Self {
            nulls: false,
            ordered: false,
            comments: false,
        };
        if let Some(options) = options {
            crate::runtime::options::check(what, options)?;
            how.nulls = options.get::<Option<bool>>("null")?.unwrap_or(false);
            how.ordered = options.get::<Option<bool>>("ordered")?.unwrap_or(false);
            how.comments = options.get::<Option<bool>>("comments")?.unwrap_or(false);
        }
        Ok(how)
    }
}

/// Where in the text a value is: what a `null` is there.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Top,
    List,
    Member,
}

/// A value being read: the seed of each one, given the place it is in.
#[derive(Clone, Copy)]
struct Reading<'a> {
    lua: &'a Lua,
    how: How,
    place: Place,
}

impl Reading<'_> {
    fn inside(self, place: Place) -> Self {
        Self { place, ..self }
    }
}

fn custom<E: serde::de::Error>(why: mlua::Error) -> E {
    E::custom(why)
}

impl<'de> DeserializeSeed<'de> for Reading<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Reading<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Boolean(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(value))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Value, E> {
        self.lua
            .create_string(value)
            .map(Value::String)
            .map_err(custom)
    }

    // `null`: a hole in a list would move the items after it, so there it is always `json.null`.
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(if self.place == Place::List || self.how.nulls {
            Value::NULL
        } else {
            Value::Nil
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let table = self.lua.create_table().map_err(custom)?;
        let mut index = 1;
        while let Some(item) = seq.next_element_seed(self.inside(Place::List))? {
            table.raw_set(index, item).map_err(custom)?;
            index += 1;
        }
        Ok(Value::Table(table))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let table = self.lua.create_table().map_err(custom)?;
        let mut order: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            let item = map.next_value_seed(self.inside(Place::Member))?;
            // A repeated key keeps its first place and its last value.
            if self.how.ordered && seen.insert(key.clone()) {
                order.push(key.clone());
            }
            table.raw_set(key.as_str(), item).map_err(custom)?;
        }
        if self.how.ordered {
            order.retain(|key| {
                table
                    .raw_get::<Value>(key.as_str())
                    .is_ok_and(|value| !value.is_nil())
            });
            let marker = ordered_marker(self.lua, &order).map_err(custom)?;
            table.set_metatable(Some(marker)).map_err(custom)?;
        } else if table.is_empty() {
            // What has no members is still an object, and comes out as one.
            let marker = object_marker(self.lua).map_err(custom)?;
            table.set_metatable(Some(marker)).map_err(custom)?;
        }
        Ok(Value::Table(table))
    }
}

/// The text with its comments made white space (the places of everything else stay): the byte, counted from
/// 1, of a comment that is never closed when there is one.
fn without_comments(bytes: &[u8]) -> Result<Vec<u8>, usize> {
    let mut out = bytes.to_vec();
    let mut at = 0;
    let mut in_string = false;
    while let Some(&byte) = bytes.get(at) {
        if in_string {
            match byte {
                b'\\' => at += 1,
                b'"' => in_string = false,
                _ => {}
            }
            at += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            at += 1;
        } else if byte == b'/' && bytes.get(at + 1) == Some(&b'/') {
            while bytes.get(at).is_some_and(|byte| *byte != b'\n') {
                if let Some(place) = out.get_mut(at) {
                    *place = b' ';
                }
                at += 1;
            }
        } else if byte == b'/' && bytes.get(at + 1) == Some(&b'*') {
            let start = at;
            at += 2;
            loop {
                match (bytes.get(at), bytes.get(at + 1)) {
                    (Some(b'*'), Some(b'/')) => {
                        at += 2;
                        break;
                    }
                    (Some(_), _) => at += 1,
                    (None, _) => return Err(start + 1),
                }
            }
            for place in out.iter_mut().take(at).skip(start) {
                if *place != b'\n' {
                    *place = b' ';
                }
            }
        } else {
            at += 1;
        }
    }
    Ok(out)
}

/// One value out of `bytes`, which start `base` bytes into the text the places are told in.
fn decode(
    lua: &Lua,
    bytes: &[u8],
    how: How,
    place: Place,
    base: usize,
    what: &str,
) -> mlua::Result<Value> {
    let blanked;
    let source = if how.comments {
        blanked = without_comments(bytes).map_err(|at| {
            Failure::new("invalid", format!("{what}: a comment that is never closed"))
                .at(base + at)
                .raise()
        })?;
        &blanked[..]
    } else {
        bytes
    };
    let mut reader = serde_json::Deserializer::from_slice(source);
    let seed = Reading { lua, how, place };
    seed.deserialize(&mut reader)
        .and_then(|value| reader.end().map(|()| value))
        .map_err(|why| {
            // Where it went wrong: the byte, counted from 1, that the line and the column say.
            let line_starts: usize = source
                .split_inclusive(|byte| *byte == b'\n')
                .take(why.line().saturating_sub(1))
                .map(<[u8]>::len)
                .sum();
            Failure::new("invalid", format!("{what}: {why}"))
                .at(base + line_starts + why.column())
                .raise()
        })
}

// ---- writing ---------------------------------------------------------------------------------------

/// How a value is written.
struct Style {
    /// The spaces of one level; none for the compact form.
    indent: Option<usize>,
    /// The members of an object are in the order of their names.
    sort: bool,
}

fn newline(out: &mut String, style: &Style, level: usize) {
    if let Some(unit) = style.indent {
        out.push('\n');
        out.push_str(&" ".repeat(unit * level));
    }
}

fn write(
    value: &Value,
    marker: &Table,
    style: &Style,
    level: usize,
    out: &mut String,
) -> Result<(), String> {
    if level > DEPTH {
        return Err("the value is too deep, or it contains itself".into());
    }
    match value {
        Value::Nil => out.push_str("null"),
        // `json.null`: the one value that says `null` where a nil would leave the field out.
        Value::LightUserData(pointer) if pointer.0.is_null() => out.push_str("null"),
        Value::Boolean(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Integer(n) => out.push_str(&n.to_string()),
        Value::Number(n) => out.push_str(&number_text(*n)?),
        Value::String(text) => {
            let text = text
                .to_str()
                .map_err(|_| "a string that is not UTF-8 cannot be sent as JSON".to_owned())?;
            out.push_str(&serde_json::to_string(&*text).map_err(|why| why.to_string())?);
        }
        Value::Table(table) => write_table(table, marker, style, level, out)?,
        other => return Err(format!("a {} cannot be sent as JSON", other.type_name())),
    }
    Ok(())
}

fn write_table(
    table: &Table,
    marker: &Table,
    style: &Style,
    level: usize,
    out: &mut String,
) -> Result<(), String> {
    let mark = mark_of(table, marker);
    let length = table.raw_len();
    let mut members: Vec<(String, Value)> = Vec::new();
    let mut entries = 0usize;
    for pair in table.pairs::<Value, Value>() {
        let (key, item) = pair.map_err(|why| why.to_string())?;
        entries += 1;
        if let Value::String(key) = key {
            let key = key
                .to_str()
                .map_err(|_| "a key that is not UTF-8 cannot be sent as JSON".to_owned())?
                .to_owned();
            members.push((key, item));
        }
    }
    if matches!(mark, Mark::Plain) && entries == length {
        if length == 0 {
            out.push_str("[]");
            return Ok(());
        }
        out.push('[');
        for index in 1..=length {
            if index > 1 {
                out.push(',');
            }
            newline(out, style, level + 1);
            let item: Value = table.raw_get(index).map_err(|why| why.to_string())?;
            write(&item, marker, style, level + 1, out)?;
        }
        newline(out, style, level);
        out.push(']');
        return Ok(());
    }
    if members.len() != entries {
        return Err(
            "a table with keys that are not strings, and not a list, cannot be sent as JSON".into(),
        );
    }
    // An object that was read in order is written in it; the members it was not read with follow, by name.
    let place: HashMap<String, usize> = match &mark {
        Mark::Ordered(meta) => meta
            .sequence_values::<String>()
            .filter_map(Result::ok)
            .enumerate()
            .map(|(index, name)| (name, index))
            .collect(),
        _ => HashMap::new(),
    };
    if style.sort || !place.is_empty() {
        members.sort_by(|(a, _), (b, _)| {
            let (first, second) = (
                place.get(a).copied().unwrap_or(usize::MAX),
                place.get(b).copied().unwrap_or(usize::MAX),
            );
            first.cmp(&second).then_with(|| {
                if style.sort || (first == usize::MAX && second == usize::MAX) {
                    a.cmp(b)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
    }
    if members.is_empty() {
        out.push_str("{}");
        return Ok(());
    }
    out.push('{');
    for (index, (key, item)) in members.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        newline(out, style, level + 1);
        out.push_str(&serde_json::to_string(key).map_err(|why| why.to_string())?);
        out.push_str(if style.indent.is_some() { ": " } else { ":" });
        write(item, marker, style, level + 1, out)?;
    }
    newline(out, style, level);
    out.push('}');
    Ok(())
}

/// `json.encode`'s `indent`: `true` for two spaces, or a number of them from 1 to 16.
fn indent_of(value: Value) -> mlua::Result<Option<usize>> {
    Ok(match value {
        Value::Nil | Value::Boolean(false) => None,
        Value::Boolean(true) => Some(2),
        Value::Integer(n) if (1..=16).contains(&n) => usize::try_from(n).ok(),
        Value::Number(n) if n.fract() == 0.0 && (1.0..=16.0).contains(&n) => Some(n as usize),
        _ => {
            return Err(crate::runtime::fault(
                "json.encode: indent is true, false, or a number of spaces from 1 to 16",
            ));
        }
    })
}

pub(super) fn natives(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // json.encode(value[, { indent =, sort = }]) -> text
    table.set(
        "encode",
        lua.create_function(|lua, (value, options): (Value, Option<Table>)| {
            let mut style = Style {
                indent: None,
                sort: true,
            };
            if let Some(options) = options {
                crate::runtime::options::check("json.encode", &options)?;
                style.indent = indent_of(options.get::<Value>("indent")?)?;
                style.sort = options.get::<Option<bool>>("sort")?.unwrap_or(true);
            }
            let marker = object_marker(lua)?;
            let mut out = String::new();
            write(&value, &marker, &style, 0, &mut out)
                .map_err(|why| invalid(format!("json.encode: {why}")))?;
            Ok(out)
        })?,
    )?;
    // json.decode(text[, { null =, ordered =, comments = }]) -> value
    table.set(
        "decode",
        lua.create_function(|lua, (text, options): (mlua::String, Option<Table>)| {
            let how = How::of("json.decode", options.as_ref())?;
            decode(lua, &text.as_bytes(), how, Place::Top, 0, "json.decode")
        })?,
    )?;
    // json.lines(text[, decode's options]) -> the value of each line that has one.
    table.set(
        "lines",
        lua.create_function(|lua, (text, options): (mlua::String, Option<Table>)| {
            let how = How::of("json.lines", options.as_ref())?;
            let bytes = text.as_bytes();
            let list = lua.create_table()?;
            let (mut at, mut count) = (0usize, 0usize);
            for line in bytes.split_inclusive(|byte| *byte == b'\n') {
                let start = at;
                at += line.len();
                if line.trim_ascii().is_empty() {
                    continue;
                }
                let value = decode(lua, line, how, Place::List, start, "json.lines")?;
                count += 1;
                list.raw_set(count, value)?;
            }
            Ok(list)
        })?,
    )?;
    // json.keys(object) -> the names of its members: in the order it was read in, else by name.
    table.set(
        "keys",
        lua.create_function(|lua, object: Table| {
            let marker = object_marker(lua)?;
            let mut names: Vec<String> = Vec::new();
            for pair in object.pairs::<Value, Value>() {
                if let (Value::String(name), _) = pair? {
                    names.push(
                        name.to_str()
                            .map_err(|_| invalid("json.keys: a name that is not UTF-8".to_owned()))?
                            .to_owned(),
                    );
                }
            }
            names.sort();
            if let Mark::Ordered(meta) = mark_of(&object, &marker) {
                let said: Vec<String> = meta
                    .sequence_values::<String>()
                    .filter_map(Result::ok)
                    .collect();
                let rest: Vec<String> = names
                    .iter()
                    .filter(|name| !said.contains(name))
                    .cloned()
                    .collect();
                names = said
                    .into_iter()
                    .filter(|name| names.contains(name))
                    .chain(rest)
                    .collect();
            }
            lua.create_sequence_from(names)
        })?,
    )?;
    // json.null: what is sent as `null` (a field that is nil is not sent at all).
    table.set("null", Value::NULL)?;
    // json.object() -> an empty table that is sent as `{}` and not as `[]`.
    table.set(
        "object",
        lua.create_function(|lua, ()| {
            let object = lua.create_table()?;
            object.set_metatable(Some(object_marker(lua)?))?;
            Ok(object)
        })?,
    )?;
    Ok(table)
}

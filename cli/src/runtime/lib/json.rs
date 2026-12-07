//! `json`: values to text and back.

use mlua::{Lua, Table, Value};

use crate::runtime::convert::{from_json, object_marker, to_json};

pub(super) fn natives(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // json.encode(value[, pretty]) -> text
    table.set(
        "encode",
        lua.create_function(|lua, (value, pretty): (Value, Option<bool>)| {
            let json = to_json(lua, &value)
                .map_err(|why| crate::runtime::fault(format!("json.encode: {why}")))?;
            let text = if pretty.unwrap_or(false) {
                serde_json::to_string_pretty(&json)
            } else {
                serde_json::to_string(&json)
            };
            text.map_err(|why| crate::runtime::fault(format!("json.encode: {why}")))
        })?,
    )?;
    // json.decode(text) -> value; a `null` is nil.
    table.set(
        "decode",
        lua.create_function(|lua, text: mlua::String| {
            let json: serde_json::Value = serde_json::from_slice(&text.as_bytes())
                .map_err(|why| crate::runtime::fault(format!("json.decode: {why}")))?;
            from_json(lua, &json)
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

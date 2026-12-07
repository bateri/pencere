//! `hash`: digests of text.

use mlua::{Lua, Table};

pub(super) fn natives(lua: &Lua) -> mlua::Result<Table> {
    use sha2::{Digest as _, Sha256};
    let table = lua.create_table()?;
    // hash.sha256(data) -> 64 lowercase hex digits
    table.set(
        "sha256",
        lua.create_function(|_, data: mlua::String| {
            Ok(Sha256::digest(&*data.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>())
        })?,
    )?;
    Ok(table)
}

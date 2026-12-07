//! `os`: the machine the app runs on, and the person who runs it.

use std::rc::Rc;

use mlua::{Lua, Table};

use crate::runtime::world::World;

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("platform", std::env::consts::OS)?;
    table.set("arch", std::env::consts::ARCH)?;
    // The person's home directory, or nil where there is none to be found.
    let at = Rc::clone(world);
    table.set(
        "home",
        lua.create_function(move |_, ()| Ok(at.var("HOME").filter(|home| !home.is_empty())))?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "tmpdir",
        lua.create_function(move |_, ()| {
            // The directory for temporary files is the platform's, as `TMPDIR` says where it is.
            Ok(match at.var("TMPDIR").filter(|dir| !dir.is_empty()) {
                Some(dir) if !at.is_process() => dir,
                _ => std::env::temp_dir().display().to_string(),
            })
        })?,
    )?;
    // The machine's name, as it calls itself ("" where it cannot be found).
    table.set(
        "hostname",
        lua.create_function(|_, ()| {
            let mut name = [0u8; 256];
            // SAFETY: fills a buffer of ours, with room for the end of the text.
            let got = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
            if got != 0 {
                return Ok(String::new());
            }
            let end = name
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(name.len());
            Ok(String::from_utf8_lossy(name.get(..end).unwrap_or_default()).into_owned())
        })?,
    )?;
    // The name of the person who runs the app, from the system's records of users ("" where the
    // user has no entry).
    table.set(
        "username",
        lua.create_function(|_, ()| {
            // The record is filled into a buffer of ours, which has to be big enough for it: a
            // user with many names in the record, or a long home, outgrows a small one (ERANGE).
            let mut size = 1024usize;
            let name = loop {
                let mut buffer = vec![0u8; size];
                // SAFETY: the record is filled into buffers of ours, which outlive its use below.
                let (status, name) = unsafe {
                    let mut record: libc::passwd = std::mem::zeroed();
                    let mut found: *mut libc::passwd = std::ptr::null_mut();
                    let status = libc::getpwuid_r(
                        libc::geteuid(),
                        &raw mut record,
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                        &raw mut found,
                    );
                    let name = if status != 0 || found.is_null() || record.pw_name.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr(record.pw_name)
                            .to_string_lossy()
                            .into_owned()
                    };
                    (status, name)
                };
                if status == libc::ERANGE && size < 1 << 20 {
                    size *= 4;
                    continue;
                }
                break name;
            };
            Ok(name)
        })?,
    )?;
    Ok(table)
}

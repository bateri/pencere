//! `os`: the machine the app runs on, and the person who runs it.

use std::os::unix::ffi::OsStringExt as _;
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
        lua.create_function(move |lua, ()| {
            at.var("HOME")
                .filter(|home| !home.is_empty())
                .map(|home| lua.create_string(home))
                .transpose()
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "tmpdir",
        lua.create_function(move |lua, ()| {
            // The directory for temporary files is the platform's, as `TMPDIR` says where it is.
            lua.create_string(match at.var("TMPDIR").filter(|dir| !dir.is_empty()) {
                Some(dir) if !at.is_process() => dir,
                _ => std::env::temp_dir().into_os_string().into_vec(),
            })
        })?,
    )?;
    // The machine's name, as it calls itself (nil where it cannot be found).
    let at = Rc::clone(world);
    table.set(
        "hostname",
        lua.create_function(move |_, ()| Ok(at.hostname()))?,
    )?;
    // The name of the person who runs the app, from the system's records of users (nil where the
    // user has no entry).
    let at = Rc::clone(world);
    table.set(
        "username",
        lua.create_function(move |_, ()| Ok(at.username()))?,
    )?;
    // The numbers of the person (the ones that count for what the app may do: the effective ones).
    // SAFETY (the three that follow): each asks the system for a number and takes nothing.
    table.set(
        "uid",
        lua.create_function(|_, ()| Ok(unsafe { libc::geteuid() }))?,
    )?;
    table.set(
        "gid",
        lua.create_function(|_, ()| Ok(unsafe { libc::getegid() }))?,
    )?;
    // os.user(uid) -> the name the system's records give the number, or nil.
    table.set(
        "user",
        lua.create_function(|lua, uid: u32| {
            name_of(uid).map(|name| lua.create_string(name)).transpose()
        })?,
    )?;
    table.set(
        "cores",
        lua.create_function(|_, ()| {
            Ok(std::thread::available_parallelism().map_or(1, std::num::NonZero::get))
        })?,
    )?;
    table.set(
        "page_size",
        lua.create_function(|_, ()| Ok(sysconf(libc::_SC_PAGESIZE)))?,
    )?;
    table.set(
        "clock_ticks",
        lua.create_function(|_, ()| Ok(sysconf(libc::_SC_CLK_TCK)))?,
    )?;
    Ok(table)
}

pub(super) fn sysconf(name: libc::c_int) -> i64 {
    // SAFETY: asks the system for a constant.
    (unsafe { libc::sysconf(name) }).max(0)
}

/// The name the records of users give `uid`.
pub(super) fn name_of(uid: u32) -> Option<Vec<u8>> {
    let mut size = 1024;
    loop {
        let mut buffer = vec![0 as libc::c_char; size];
        // SAFETY: `getpwuid_r` fills the structure and the buffer, which are ours and live through the call.
        let (code, entry, found) = unsafe {
            let mut entry: libc::passwd = std::mem::zeroed();
            let mut found: *mut libc::passwd = std::ptr::null_mut();
            let code = libc::getpwuid_r(
                uid,
                &raw mut entry,
                buffer.as_mut_ptr(),
                size,
                &raw mut found,
            );
            (code, entry, found)
        };
        if code == libc::ERANGE && size < 1 << 20 {
            size *= 4;
            continue;
        }
        if code != 0 || found.is_null() || entry.pw_name.is_null() {
            return None;
        }
        // SAFETY: the name is a C text in the buffer.
        return Some(
            unsafe { std::ffi::CStr::from_ptr(entry.pw_name) }
                .to_bytes()
                .to_vec(),
        );
    }
}

//! The machine's readings on macOS: the kernel's own calls (`sysctl`, the Mach host, `libproc`, the
//! mount table) and the I/O registry for the disks.
//!
//! What a user may not read of another user's process is left out of its entry, as it is on Linux.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use super::{Fault, Machine, Protocol, Rec, Val};

pub(super) struct Mac;

fn call(what: &str) -> Fault {
    Fault::Io(PathBuf::from(what), std::io::Error::last_os_error())
}

fn sysconf(name: c_int) -> f64 {
    crate::runtime::lib::os::sysconf(name) as f64
}

/// A number the kernel keeps under `name` (a plain structure of the size asked for).
fn sysctl_into<T: Copy>(name: &CStr) -> Option<T> {
    // SAFETY: a zeroed plain-data value of the size handed over, which the call fills at most.
    let mut value: T = unsafe { zeroed() };
    let mut size = size_of::<T>();
    // SAFETY: the name ends in a zero; `value` is as big as `size` says; no new value is set.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &raw mut size,
            null_mut(),
            0,
        )
    };
    (status == 0 && size == size_of::<T>()).then_some(value)
}

/// A text the kernel keeps under `name`.
fn sysctl_text(name: &CStr) -> Option<String> {
    let mut size = 0usize;
    // SAFETY: with no buffer the call only says how big the text is.
    if unsafe { libc::sysctlbyname(name.as_ptr(), null_mut(), &raw mut size, null_mut(), 0) } != 0 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    // SAFETY: `buffer` is as big as `size` says.
    if unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    buffer.truncate(size);
    while buffer.last() == Some(&0) {
        buffer.pop();
    }
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

/// The text of a C array, up to its first zero.
fn c_text(chars: &[c_char]) -> Vec<u8> {
    chars
        .iter()
        .take_while(|char| **char != 0)
        .map(|char| *char as u8)
        .collect()
}

#[allow(deprecated)]
fn host() -> libc::mach_port_t {
    // SAFETY: takes nothing; the port is the process's own.
    unsafe { libc::mach_host_self() }
}

/// What `proc_pidinfo` says of a process, if it says (it does not of one that has ended).
fn pidinfo<T: Copy>(pid: i32, flavor: c_int) -> Option<T> {
    // SAFETY: a zeroed plain-data struct of the size handed to the call, which fills at most that many
    // bytes and says how many it did.
    let mut info: T = unsafe { zeroed() };
    let size = c_int::try_from(size_of::<T>()).ok()?;
    // SAFETY: as above.
    let got = unsafe { libc::proc_pidinfo(pid, flavor, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

/// The time a count of the machine's clock ticks (`mach_absolute_time`) is, in seconds.
#[allow(deprecated)]
fn timebase() -> f64 {
    let mut info = libc::mach_timebase_info_data_t { numer: 0, denom: 0 };
    // SAFETY: fills the structure that is ours.
    if unsafe { libc::mach_timebase_info(&raw mut info) } != 0 || info.denom == 0 {
        return 1e-9;
    }
    f64::from(info.numer) / f64::from(info.denom) / 1e9
}

/// What `KERN_PROCARGS2` gives of a process: the program's path, the arguments and the environment.
struct Args {
    exe: Vec<u8>,
    argv: Vec<Vec<u8>>,
    env: Vec<Vec<u8>>,
}

fn args_of(pid: i32) -> Option<Args> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0usize;
    // SAFETY: with no buffer the call only says how big the data is.
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            null_mut(),
            &raw mut size,
            null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    let mut buffer = vec![0u8; size + 1024];
    size = buffer.len();
    // SAFETY: `buffer` is as big as `size` says.
    if unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            null_mut(),
            0,
        )
    } != 0
    {
        return None;
    }
    buffer.truncate(size);
    let count = i32::from_ne_bytes(buffer.get(..4)?.try_into().ok()?);
    // The path, then zeros that pad it, then each argument, then each variable of the environment.
    let mut words = buffer.get(4..)?.split(|byte| *byte == 0);
    let exe = words.next()?.to_vec();
    let mut argv = Vec::new();
    let mut env = Vec::new();
    let mut started = false;
    for word in words {
        if !started {
            if word.is_empty() {
                continue;
            }
            started = true;
        }
        if argv.len() < usize::try_from(count).unwrap_or(0) {
            argv.push(word.to_vec());
        } else if word.is_empty() {
            break;
        } else {
            env.push(word.to_vec());
        }
    }
    Some(Args { exe, argv, env })
}

/// `PROC_ALL_PIDS` of `<sys/proc_info.h>`: every process.
const ALL_PIDS: u32 = 1;

fn pids() -> Vec<i32> {
    // SAFETY: with no buffer the call only says how many bytes the list of pids would take.
    let bytes = unsafe { libc::proc_listpids(ALL_PIDS, 0, null_mut(), 0) };
    let Ok(bytes) = usize::try_from(bytes) else {
        return Vec::new();
    };
    // Room for the processes that start meanwhile.
    let mut list = vec![0_i32; bytes / size_of::<i32>() + 64];
    let Ok(size) = c_int::try_from(list.len() * size_of::<i32>()) else {
        return Vec::new();
    };
    // SAFETY: `list` is as big as the size handed over, which the call fills at most.
    let got = unsafe { libc::proc_listpids(ALL_PIDS, 0, list.as_mut_ptr().cast(), size) };
    list.truncate(usize::try_from(got).unwrap_or(0) / size_of::<i32>());
    list.retain(|pid| *pid > 0);
    list.sort_unstable();
    list
}

/// One of the seven letters, from the state `pbi_status` says.
fn state(status: u32) -> &'static str {
    match status {
        libc::SIDL => "I",
        libc::SRUN => "R",
        libc::SSTOP => "T",
        libc::SZOMB => "Z",
        _ => "S",
    }
}

fn name_of(uid: u32) -> Option<Vec<u8>> {
    crate::runtime::lib::os::name_of(uid)
}

fn who(pid: i32, info: &libc::proc_bsdinfo) -> Rec {
    let named = c_text(&info.pbi_name);
    let name = if named.is_empty() {
        c_text(&info.pbi_comm)
    } else {
        named
    };
    Rec::new()
        .put("pid", pid)
        .put("ppid", info.pbi_ppid)
        .put("start", info.pbi_start_tvsec)
        .put("name", name)
        .put("uid", info.pbi_ruid)
        .put("euid", info.pbi_uid)
}

// ---- the disks: the I/O registry --------------------------------------------------------------

type Ref = *const c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(
        main_port: u32,
        matching: *mut c_void,
        found: *mut u32,
    ) -> c_int;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> c_int;
    fn IOObjectGetClass(object: u32, name: *mut c_char) -> c_int;
    fn IORegistryEntryGetParentEntry(entry: u32, plane: *const c_char, parent: *mut u32) -> c_int;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: Ref, allocator: Ref, options: u32) -> Ref;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
    fn CFStringGetCString(string: Ref, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
    fn CFNumberGetValue(number: Ref, kind: isize, out: *mut c_void) -> u8;
    fn CFGetTypeID(object: Ref) -> usize;
    fn CFRelease(object: Ref);
}

const UTF8: u32 = 0x0800_0100;
const SINT64: isize = 4;

/// An owned CoreFoundation object, let go of when dropped.
struct Owned(Ref);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: an object this made or was given with a retain, let go of once.
        unsafe { CFRelease(self.0) };
    }
}

fn key(text: &CStr) -> Option<Owned> {
    // SAFETY: a text that ends in a zero.
    let made = unsafe { CFStringCreateWithCString(null(), text.as_ptr(), UTF8) };
    (!made.is_null()).then_some(Owned(made))
}

fn property(entry: u32, name: &CStr) -> Option<Owned> {
    let key = key(name)?;
    // SAFETY: the entry is live and the key is a string; the property comes back retained.
    let found = unsafe { IORegistryEntryCreateCFProperty(entry, key.0, null(), 0) };
    (!found.is_null()).then_some(Owned(found))
}

fn text_of(value: &Owned) -> Option<String> {
    // SAFETY: a type test, then a copy into a buffer that is ours and as big as it is told.
    unsafe {
        if CFGetTypeID(value.0) != CFStringGetTypeID() {
            return None;
        }
        let mut buffer = [0 as c_char; 256];
        (CFStringGetCString(value.0, buffer.as_mut_ptr(), 256, UTF8) != 0)
            .then(|| String::from_utf8_lossy(&c_text(&buffer)).into_owned())
    }
}

fn number_in(dictionary: &Owned, name: &CStr) -> Option<u64> {
    let key = key(name)?;
    // SAFETY: a type test, then a lookup of a key that is a string (the value is not retained and is
    // used while the dictionary lives), and a copy of a number.
    unsafe {
        if CFGetTypeID(dictionary.0) != CFDictionaryGetTypeID() {
            return None;
        }
        let found = CFDictionaryGetValue(dictionary.0, key.0);
        if found.is_null() {
            return None;
        }
        let mut number = 0_i64;
        (CFNumberGetValue(found, SINT64, (&raw mut number).cast()) != 0)
            .then(|| u64::try_from(number).unwrap_or(0))
    }
}

/// The bytes each whole disk has read and written since boot: the media of the registry that sit under a
/// storage driver, which keeps the counters (the partitions and the volumes built on a disk do not, so no
/// byte is counted twice).
fn disk_counters() -> Vec<(String, u64, u64)> {
    let mut found = Vec::new();
    // SAFETY: the matching dictionary is given to the call, which takes it over.
    let mut media = 0_u32;
    let status = unsafe {
        let matching = IOServiceMatching(c"IOMedia".as_ptr());
        IOServiceGetMatchingServices(0, matching, &raw mut media)
    };
    if status != 0 {
        return found;
    }
    loop {
        // SAFETY: an iterator this made; each object it gives is let go of below.
        let entry = unsafe { IOIteratorNext(media) };
        if entry == 0 {
            break;
        }
        let mut parent = 0_u32;
        // SAFETY: a live entry and a plane's name that ends in a zero.
        let up =
            unsafe { IORegistryEntryGetParentEntry(entry, c"IOService".as_ptr(), &raw mut parent) };
        if up == 0 {
            let mut class = [0 as c_char; 128];
            // SAFETY: the buffer is as big as an `io_name_t`.
            let named = unsafe { IOObjectGetClass(parent, class.as_mut_ptr()) } == 0;
            if named && c_text(&class) == b"IOBlockStorageDriver" {
                let name = property(entry, c"BSD Name").and_then(|name| text_of(&name));
                let statistics = property(parent, c"Statistics");
                if let (Some(name), Some(statistics)) = (name, statistics)
                    && let (Some(read), Some(written)) = (
                        number_in(&statistics, c"Bytes (Read)"),
                        number_in(&statistics, c"Bytes (Write)"),
                    )
                {
                    found.push((name, read, written));
                }
            }
            // SAFETY: an entry the call gave.
            unsafe { IOObjectRelease(parent) };
        }
        // SAFETY: an entry the iterator gave.
        unsafe { IOObjectRelease(entry) };
    }
    // SAFETY: the iterator this made.
    unsafe { IOObjectRelease(media) };
    found
}

// ---- the sockets of a process -----------------------------------------------------------------

/// The offsets of what is read of a socket's description (`socket_fdinfo` of `<sys/proc_info.h>`): libc
/// has the call and not the structures, so the bytes are read where the header puts them (the test that
/// opens sockets of its own and finds them says when they are not there).
mod socket {
    /// `proc_fileinfo` comes first.
    const FILE_INFO: usize = 24;
    /// `socket_info`: the `vinfo_stat` (136), then the socket's own address, its protocol block's, the
    /// type, the protocol and the family.
    pub const SOCKET: usize = FILE_INFO + 136;
    pub const PROTOCOL: usize = FILE_INFO + 156;
    pub const FAMILY: usize = FILE_INFO + 160;
    /// `soi_kind`, and the union that follows it.
    pub const KIND: usize = FILE_INFO + 232;
    const PROTO: usize = FILE_INFO + 240;
    pub const FOREIGN_PORT: usize = PROTO;
    pub const LOCAL_PORT: usize = PROTO + 4;
    pub const IP_VERSION: usize = PROTO + 24;
    pub const LOCAL_ADDRESS: usize = PROTO + 48;
    /// In a `tcp_sockinfo`, the state follows the `in_sockinfo` (80 bytes).
    pub const TCP_STATE: usize = PROTO + 80;
    pub const KIND_IN: i32 = 1;
    pub const KIND_TCP: i32 = 2;
    pub const TCP_LISTEN: i32 = 1;
    pub const SIZE: usize = 1024;
}

fn int_at(buffer: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_ne_bytes(buffer.get(at..at + 4)?.try_into().ok()?))
}

struct Socket {
    protocol: &'static str,
    family: u32,
    address: String,
    port: u32,
    pid: i32,
    id: u64,
}

/// The sockets of one process that wait for a connection (tcp) or are bound and not connected (udp).
fn sockets_of(pid: i32, buffer: &mut [u8]) -> Vec<Socket> {
    let each = size_of::<libc::proc_fdinfo>();
    let mut found = Vec::new();
    // SAFETY: with no buffer the call only says how big the list of files is.
    let need = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, null_mut(), 0) };
    let Ok(need) = usize::try_from(need) else {
        return found;
    };
    if need == 0 {
        return found;
    }
    let mut fds: Vec<libc::proc_fdinfo> = Vec::new();
    fds.resize_with(need / each + 8, || libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    });
    let Ok(room) = c_int::try_from(fds.len() * each) else {
        return found;
    };
    // SAFETY: `fds` is as big as `room` says.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), room) };
    let listed = usize::try_from(got).unwrap_or(0) / each;
    for fd in fds.iter().take(listed) {
        if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
            continue;
        }
        buffer.fill(0);
        // SAFETY: `buffer` is as big as the size handed over; 3 is `PROC_PIDFDSOCKETINFO`.
        let got = unsafe {
            libc::proc_pidfdinfo(
                pid,
                fd.proc_fd,
                3,
                buffer.as_mut_ptr().cast(),
                c_int::try_from(socket::SIZE).unwrap_or(0),
            )
        };
        if usize::try_from(got).unwrap_or(0) < socket::TCP_STATE + 4 {
            continue;
        }
        let (Some(kind), Some(protocol), Some(family)) = (
            int_at(buffer, socket::KIND),
            int_at(buffer, socket::PROTOCOL),
            int_at(buffer, socket::FAMILY),
        ) else {
            continue;
        };
        let name = match (kind, protocol) {
            (socket::KIND_TCP, _)
                if int_at(buffer, socket::TCP_STATE) == Some(socket::TCP_LISTEN) =>
            {
                "tcp"
            }
            // Bound: and not connected, which a foreign port says.
            (socket::KIND_IN, 17) if int_at(buffer, socket::FOREIGN_PORT) == Some(0) => "udp",
            _ => continue,
        };
        let Some(port) = int_at(buffer, socket::LOCAL_PORT) else {
            continue;
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let port = u32::from(u16::from_be(port as u16));
        if port == 0 {
            continue;
        }
        let version = buffer.get(socket::IP_VERSION).copied().unwrap_or(0);
        let (address, family) = if version & 2 != 0 && family == libc::AF_INET6 {
            let mut bytes = [0_u8; 16];
            let Some(from) = buffer.get(socket::LOCAL_ADDRESS..socket::LOCAL_ADDRESS + 16) else {
                continue;
            };
            bytes.copy_from_slice(from);
            (std::net::Ipv6Addr::from(bytes).to_string(), 6)
        } else {
            // An IPv4 address sits in the last four bytes of the union.
            let mut bytes = [0_u8; 4];
            let Some(from) = buffer.get(socket::LOCAL_ADDRESS + 12..socket::LOCAL_ADDRESS + 16)
            else {
                continue;
            };
            bytes.copy_from_slice(from);
            (std::net::Ipv4Addr::from(bytes).to_string(), 4)
        };
        let id = buffer
            .get(socket::SOCKET..socket::SOCKET + 8)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u64::from_ne_bytes);
        found.push(Socket {
            protocol: name,
            family,
            address,
            port,
            pid,
            id,
        });
    }
    found
}

// ---- the network: the routing table's list of interfaces ---------------------------------------

#[repr(C)]
struct IfMibData {
    name: [c_char; libc::IFNAMSIZ],
    pcount: u32,
    flags: u32,
    snd_len: u32,
    snd_maxlen: u32,
    snd_drops: u32,
    filler: [u32; 4],
    data: libc::if_data64,
}

impl Machine for Mac {
    fn info(&self) -> Result<Val, Fault> {
        let boot = sysctl_into::<libc::timeval>(c"kern.boottime").map(|time| time.tv_sec);
        Ok(Rec::new()
            .put(
                "os_name",
                sysctl_text(c"kern.osproductversion")
                    .map_or_else(|| "macOS".to_owned(), |version| format!("macOS {version}")),
            )
            .put("kernel", sysctl_text(c"kern.osrelease").unwrap_or_default())
            .put(
                "cpu",
                sysctl_text(c"machdep.cpu.brand_string")
                    .or_else(|| sysctl_text(c"hw.model"))
                    .unwrap_or_else(|| std::env::consts::ARCH.to_owned()),
            )
            .put("logical", sysctl_into::<i32>(c"hw.logicalcpu").unwrap_or(1))
            .put(
                "physical",
                sysctl_into::<i32>(c"hw.physicalcpu").unwrap_or(1),
            )
            .maybe("memory", sysctl_into::<u64>(c"hw.memsize"))
            .put("boot_time", boot.ok_or_else(|| call("kern.boottime"))?)
            .done())
    }

    fn cpu(&self) -> Result<Val, Fault> {
        let mut count: libc::natural_t = 0;
        let mut info: libc::processor_info_array_t = null_mut();
        let mut words: libc::mach_msg_type_number_t = 0;
        // SAFETY: the call gives the count of processors and a block of integers that is released below.
        let status = unsafe {
            libc::host_processor_info(
                host(),
                libc::PROCESSOR_CPU_LOAD_INFO,
                &raw mut count,
                &raw mut info,
                &raw mut words,
            )
        };
        if status != libc::KERN_SUCCESS || info.is_null() {
            return Err(Fault::Unsupported(
                "the kernel does not say what the processors did (host_processor_info)".to_owned(),
            ));
        }
        // SAFETY: the kernel gave `words` integers at `info`.
        let ticks: Vec<u32> = unsafe { std::slice::from_raw_parts(info, words as usize) }
            .iter()
            .map(|tick| *tick as u32)
            .collect();
        // SAFETY: the block the call gave, of the size it said, let go of once.
        #[allow(deprecated)]
        unsafe {
            libc::vm_deallocate(
                libc::mach_task_self(),
                info as libc::vm_address_t,
                words as usize * size_of::<libc::integer_t>(),
            );
        }
        let per_second = sysconf(libc::_SC_CLK_TCK).max(1.0);
        let mut total = [0.0_f64; 4];
        let mut cores = Vec::new();
        for core in ticks.chunks(libc::CPU_STATE_MAX as usize) {
            let at = |state: c_int| {
                core.get(state as usize).copied().map_or(0.0, f64::from) / per_second
            };
            let user = at(libc::CPU_STATE_USER);
            let system = at(libc::CPU_STATE_SYSTEM);
            let idle = at(libc::CPU_STATE_IDLE);
            let nice = at(libc::CPU_STATE_NICE);
            for (sum, value) in total.iter_mut().zip([user, system, idle, nice]) {
                *sum += value;
            }
            // Only an Intel Mac says its frequency.
            let megahertz = sysctl_into::<u64>(c"hw.cpufrequency").map(|hertz| hertz as f64 / 1e6);
            cores.push(
                Rec::new()
                    .put("user", user)
                    .put("system", system)
                    .put("idle", idle)
                    .put("other", nice)
                    .maybe("frequency", megahertz)
                    .done(),
            );
        }
        let [user, system, idle, nice] = total;
        Ok(Rec::new()
            .put(
                "total",
                Rec::new()
                    .put("user", user)
                    .put("system", system)
                    .put("idle", idle)
                    .put("other", nice)
                    .done(),
            )
            .put("cores", Val::List(cores))
            .done())
    }

    fn memory(&self) -> Result<Val, Fault> {
        let total = sysctl_into::<u64>(c"hw.memsize").ok_or_else(|| call("hw.memsize"))?;
        // SAFETY: a zeroed plain-data struct of the size the call is told it has.
        let mut stats: libc::vm_statistics64 = unsafe { zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: `stats` is as big as `count` says, and the call writes no more.
        let status = unsafe {
            libc::host_statistics64(
                host(),
                libc::HOST_VM_INFO64,
                (&raw mut stats).cast(),
                &raw mut count,
            )
        };
        if status != libc::KERN_SUCCESS {
            return Err(Fault::Unsupported(
                "the kernel does not say what memory is made of (host_statistics64)".to_owned(),
            ));
        }
        let page = sysconf(libc::_SC_PAGESIZE) as u64;
        let pages = |count: u32| u64::from(count) * page;
        let purgeable = pages(stats.purgeable_count);
        let wired = pages(stats.wire_count);
        let compressed = pages(stats.compressor_page_count);
        let cached = pages(stats.external_page_count) + purgeable;
        let app = pages(stats.internal_page_count).saturating_sub(purgeable);
        // What is left once the rest is taken out of the total: it makes the parts add up to it.
        let free = total.saturating_sub(app + wired + compressed + cached);
        let swap = sysctl_into::<libc::xsw_usage>(c"vm.swapusage");
        let level = sysctl_into::<c_int>(c"kern.memorystatus_level");
        Ok(Rec::new()
            .put("total", total)
            .put(
                "used",
                pages(
                    stats
                        .internal_page_count
                        .saturating_sub(stats.purgeable_count),
                ) + wired
                    + compressed,
            )
            .put(
                "available",
                pages(
                    stats
                        .active_count
                        .saturating_add(stats.inactive_count)
                        .saturating_add(stats.free_count),
                ),
            )
            .put("app", app)
            .put("cached", cached)
            .put("wired", wired)
            .put("compressed", compressed)
            .put("free", free)
            .put("swap_total", swap.map_or(0, |swap| swap.xsu_total))
            .put("swap_used", swap.map_or(0, |swap| swap.xsu_used))
            .maybe(
                "pressure",
                level
                    .filter(|level| (0..=100).contains(level))
                    .map(|level| f64::from(100 - level)),
            )
            .done())
    }

    fn load(&self) -> Result<Val, Fault> {
        let mut averages = [0.0_f64; 3];
        // SAFETY: room for the three numbers asked for.
        if unsafe { libc::getloadavg(averages.as_mut_ptr(), 3) } < 3 {
            return Err(call("getloadavg"));
        }
        let [one, five, fifteen] = averages;
        Ok(Rec::new()
            .put("one", one)
            .put("five", five)
            .put("fifteen", fifteen)
            .done())
    }

    fn network(&self) -> Result<Val, Fault> {
        let mut mib = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
        let mut size = 0usize;
        // SAFETY: with no buffer the call only says how big the list is.
        if unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                6,
                null_mut(),
                &raw mut size,
                null_mut(),
                0,
            )
        } != 0
        {
            return Err(call("sysctl net.route.iflist2"));
        }
        let mut buffer = vec![0u8; size + 4096];
        size = buffer.len();
        // SAFETY: `buffer` is as big as `size` says.
        if unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                6,
                buffer.as_mut_ptr().cast(),
                &raw mut size,
                null_mut(),
                0,
            )
        } != 0
        {
            return Err(call("sysctl net.route.iflist2"));
        }
        buffer.truncate(size);
        let mut interfaces = Vec::new();
        let mut at = 0usize;
        while at + size_of::<libc::if_msghdr>() <= buffer.len() {
            // SAFETY: the bytes are in the buffer (a record's header is not aligned for its type).
            let head: libc::if_msghdr =
                unsafe { std::ptr::read_unaligned(buffer.as_ptr().add(at).cast()) };
            let length = usize::from(head.ifm_msglen);
            if length == 0 {
                break;
            }
            if i32::from(head.ifm_type) == libc::RTM_IFINFO2
                && at + size_of::<libc::if_msghdr2>() <= buffer.len()
            {
                // SAFETY: as above.
                let two: libc::if_msghdr2 =
                    unsafe { std::ptr::read_unaligned(buffer.as_ptr().add(at).cast()) };
                let mut name = [0 as c_char; libc::IFNAMSIZ + 6];
                // SAFETY: the buffer is as big as the longest name.
                let named =
                    unsafe { libc::if_indextoname(u32::from(two.ifm_index), name.as_mut_ptr()) };
                if !named.is_null() {
                    // The counters of this list stop at 32 bits: the interface's own table has them whole.
                    let mut detail: libc::c_int = 0;
                    let mut table = [
                        libc::CTL_NET,
                        libc::PF_LINK,
                        0,
                        2,
                        c_int::from(two.ifm_index),
                        1,
                    ];
                    // SAFETY: a zeroed plain-data struct of the size handed over.
                    let mut data: IfMibData = unsafe { zeroed() };
                    let mut room = size_of::<IfMibData>();
                    // SAFETY: `data` is as big as `room` says.
                    detail += unsafe {
                        libc::sysctl(
                            table.as_mut_ptr(),
                            6,
                            (&raw mut data).cast(),
                            &raw mut room,
                            null_mut(),
                            0,
                        )
                    };
                    let counters = if detail == 0 { data.data } else { two.ifm_data };
                    interfaces.push(
                        Rec::new()
                            .put("name", c_text(&name))
                            .put("received", counters.ifi_ibytes)
                            .put("sent", counters.ifi_obytes)
                            .done(),
                    );
                }
            }
            at += length;
        }
        Ok(Val::List(interfaces))
    }

    fn disks(&self) -> Result<Val, Fault> {
        let mut disks: Vec<(String, u64, u64)> = disk_counters();
        disks.sort();
        Ok(Val::List(
            disks
                .into_iter()
                .map(|(name, read, written)| {
                    Rec::new()
                        .put("name", name)
                        .put("read", read)
                        .put("written", written)
                        .done()
                })
                .collect(),
        ))
    }

    fn volumes(&self) -> Result<Val, Fault> {
        // SAFETY: with no buffer the call only says how many mounts there are.
        let count = unsafe { libc::getfsstat(null_mut(), 0, libc::MNT_WAIT) };
        let Ok(count) = usize::try_from(count) else {
            return Err(call("getfsstat"));
        };
        let mut mounts: Vec<libc::statfs> = Vec::new();
        // Room for the mounts that appear meanwhile.
        // SAFETY: zeroed plain-data structures.
        mounts.resize_with(count + 8, || unsafe { zeroed() });
        let room = c_int::try_from(mounts.len() * size_of::<libc::statfs>()).unwrap_or(0);
        // SAFETY: `mounts` is as big as `room` says.
        let got = unsafe { libc::getfsstat(mounts.as_mut_ptr(), room, libc::MNT_WAIT) };
        let Ok(got) = usize::try_from(got) else {
            return Err(call("getfsstat"));
        };
        Ok(Val::List(
            mounts
                .iter()
                .take(got)
                .map(|mount| {
                    let unit = u64::from(mount.f_bsize);
                    Rec::new()
                        .put("device", c_text(&mount.f_mntfromname))
                        .put("mount", c_text(&mount.f_mntonname))
                        .put("fs", c_text(&mount.f_fstypename))
                        .put("total", mount.f_blocks * unit)
                        .put("available", mount.f_bavail * unit)
                        .done()
                })
                .collect(),
        ))
    }

    fn processes(&self, argv: bool) -> Result<Val, Fault> {
        let timebase = timebase();
        let mut list = Vec::new();
        for pid in pids() {
            // A process that has ended since the list was made is not in it.
            let Some(info) = pidinfo::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) else {
                continue;
            };
            // Another user's process says nothing of its tasks, its memory or its disk to this one.
            let task = pidinfo::<libc::proc_taskinfo>(pid, libc::PROC_PIDTASKINFO);
            // SAFETY: a zeroed plain-data struct, which the call fills.
            let mut usage: libc::rusage_info_v2 = unsafe { zeroed() };
            // SAFETY: the structure is as big as the flavor asked for says.
            let disk = (unsafe {
                libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut usage).cast())
            } == 0)
                .then_some((usage.ri_diskio_bytesread, usage.ri_diskio_byteswritten));
            let mut entry = who(pid, &info)
                .maybe("user", name_of(info.pbi_ruid))
                .put("state", state(info.pbi_status))
                .put("nice", info.pbi_nice)
                .maybe("threads", task.map(|task| task.pti_threadnum))
                .maybe(
                    "cpu_time",
                    task.map(|task| {
                        (task.pti_total_user.saturating_add(task.pti_total_system)) as f64
                            * timebase
                    }),
                )
                .maybe("memory", task.map(|task| task.pti_resident_size))
                .maybe("virtual", task.map(|task| task.pti_virtual_size))
                .maybe("read", disk.map(|(read, _)| read))
                .maybe("written", disk.map(|(_, written)| written));
            if argv {
                let words = args_of(pid).map(|args| args.argv).unwrap_or_default();
                entry = entry.put(
                    "argv",
                    Val::List(words.into_iter().map(Val::Text).collect()),
                );
            }
            list.push(entry.done());
        }
        Ok(Val::List(list))
    }

    fn process(&self, pid: i32) -> Result<Option<Val>, Fault> {
        Ok(pidinfo::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO)
            .map(|info| who(pid, &info).done()))
    }

    fn detail(&self, pid: i32) -> Result<Option<Val>, Fault> {
        let Some(info) = pidinfo::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) else {
            return Ok(None);
        };
        let args = args_of(pid);
        let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the buffer is as big as the size handed over.
        let got = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        let exe = usize::try_from(got)
            .ok()
            .filter(|len| *len > 0)
            .and_then(|len| path.get(..len).map(<[u8]>::to_vec))
            .or_else(|| args.as_ref().map(|args| args.exe.clone()));
        let cwd = pidinfo::<libc::proc_vnodepathinfo>(pid, libc::PROC_PIDVNODEPATHINFO).and_then(
            |paths| {
                // SAFETY: the path is a C text in the array (the type libc gives it is a square of characters).
                let chars = unsafe {
                    std::slice::from_raw_parts(
                        paths.pvi_cdir.vip_path.as_ptr().cast::<c_char>(),
                        size_of_val(&paths.pvi_cdir.vip_path),
                    )
                };
                let text = c_text(chars);
                (!text.is_empty()).then_some(text)
            },
        );
        // SAFETY: with no buffer the call only says how big the list of files is.
        let listed = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, null_mut(), 0) };
        let open_files = usize::try_from(listed)
            .ok()
            .map(|bytes| bytes / size_of::<libc::proc_fdinfo>());
        let env = args.as_ref().map(|args| {
            Val::List(
                args.env
                    .iter()
                    .filter_map(|entry| {
                        let at = entry.iter().position(|byte| *byte == b'=')?;
                        Some(
                            Rec::new()
                                .put("name", entry.get(..at)?.to_vec())
                                .put("value", entry.get(at + 1..)?.to_vec())
                                .done(),
                        )
                    })
                    .collect(),
            )
        });
        let words = args
            .map(|args| args.argv)
            .unwrap_or_default()
            .into_iter()
            .map(Val::Text)
            .collect();
        Ok(Some(
            who(pid, &info)
                .put("argv", Val::List(words))
                .maybe("exe", exe)
                .maybe("cwd", cwd)
                .maybe("env", env)
                .maybe("open_files", open_files)
                .done(),
        ))
    }

    fn listening(&self, protocol: Option<Protocol>, uid: Option<u32>) -> Result<Val, Fault> {
        let mut buffer = vec![0_u8; socket::SIZE];
        let mut found: Vec<Socket> = Vec::new();
        for pid in pids() {
            if let Some(user) = uid
                && pidinfo::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO)
                    .is_none_or(|info| info.pbi_uid != user)
            {
                continue;
            }
            for socket in sockets_of(pid, &mut buffer) {
                let wanted = match protocol {
                    None => true,
                    Some(Protocol::Tcp) => socket.protocol == "tcp",
                    Some(Protocol::Udp) => socket.protocol == "udp",
                };
                // A socket a process shares with another (it was started with it) is told once.
                let again = socket.id != 0 && found.iter().any(|known| known.id == socket.id);
                if wanted && !again {
                    found.push(socket);
                }
            }
        }
        Ok(Val::List(
            found
                .into_iter()
                .map(|socket| {
                    Rec::new()
                        .put("protocol", socket.protocol)
                        .put("family", socket.family)
                        .put("address", socket.address)
                        .put("port", socket.port)
                        .put("pid", socket.pid)
                        .done()
                })
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(value: &Val, path: &[&str]) -> f64 {
        let mut at = value;
        for key in path {
            at = at.get(key).unwrap_or_else(|| panic!("no {key} in {at:?}"));
        }
        at.num()
            .unwrap_or_else(|| panic!("{path:?} is not a number: {at:?}"))
    }

    #[test]
    fn this_mac_says_what_it_is_and_what_it_has_and_the_parts_of_its_memory_add_up() {
        let info = Mac.info().expect("read");
        assert!(
            info.get("os_name")
                .and_then(Val::text)
                .is_some_and(|name| name.starts_with("macOS "))
        );
        assert!(num(&info, &["logical"]) >= 1.0 && num(&info, &["physical"]) >= 1.0);
        assert!(num(&info, &["memory"]) > 1e9 && num(&info, &["boot_time"]) > 1.6e9);

        let memory = Mac.memory().expect("read");
        let parts = ["app", "cached", "free", "wired", "compressed"]
            .iter()
            .map(|part| num(&memory, &[part]))
            .sum::<f64>();
        assert_eq!(parts, num(&memory, &["total"]));
        assert!(num(&memory, &["wired"]) > 0.0 && num(&memory, &["app"]) > 0.0);
        assert!(num(&memory, &["used"]) > 0.0 && num(&memory, &["available"]) > 0.0);

        let load = Mac.load().expect("read");
        assert!(num(&load, &["one"]) >= 0.0);
        let interfaces = Mac.network().expect("read");
        assert!(
            interfaces
                .list()
                .iter()
                .any(|one| one.get("name").and_then(Val::text).as_deref() == Some("lo0"))
        );
    }

    #[test]
    fn the_processors_have_counted_the_time_that_passed_across_all_of_them() {
        let total = |cpu: &Val| {
            ["user", "system", "idle", "other"]
                .iter()
                .map(|key| num(cpu, &["total", key]))
                .sum::<f64>()
        };
        let before = Mac.cpu().expect("read");
        let began = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let after = Mac.cpu().expect("read");
        let seconds = began.elapsed().as_secs_f64();
        let cores = after.get("cores").expect("cores").list().len() as f64;
        assert_eq!(
            before.get("cores").expect("cores").list().len() as f64,
            cores
        );
        // The counters are in seconds: the time that passed, once for each core.
        let counted = total(&after) - total(&before);
        assert!(
            counted > seconds * cores * 0.5 && counted < seconds * cores * 1.5,
            "{counted} in {seconds}"
        );
    }

    #[test]
    fn a_disk_has_moved_bytes_and_a_mount_has_room_and_this_process_is_in_the_list() {
        let disks = Mac.disks().expect("read");
        assert!(
            disks
                .list()
                .iter()
                .any(|disk| num(disk, &["read"]) + num(disk, &["written"]) > 0.0),
            "{disks:?}"
        );
        let volumes = Mac.volumes().expect("read");
        let root = volumes
            .list()
            .iter()
            .find(|volume| volume.get("mount").and_then(Val::text).as_deref() == Some("/"));
        let root = root.expect("the root is mounted");
        assert!(num(root, &["total"]) > 0.0 && num(root, &["available"]) <= num(root, &["total"]));

        let own = i32::try_from(std::process::id()).expect("a pid");
        let list = Mac.processes(true).expect("read");
        let mine = list
            .list()
            .iter()
            .find(|process| num(process, &["pid"]) == f64::from(own))
            .expect("this process is in it");
        assert!(
            num(mine, &["memory"]) > 0.0
                && num(mine, &["cpu_time"]) >= 0.0
                && num(mine, &["threads"]) >= 1.0
        );
        assert!(!mine.get("argv").expect("argv").list().is_empty());
        let short = Mac.process(own).expect("read").expect("there");
        assert_eq!(num(&short, &["start"]), num(mine, &["start"]));
        // Another user's process is listed, whatever it says of itself: the kernel's own, pid 1.
        // The process that started this one is in the list too, with this one as its child's parent.
        // SAFETY: asks for the parent's number.
        let parent = f64::from(unsafe { libc::getppid() });
        assert_eq!(num(&short, &["ppid"]), parent);
        assert!(
            list.list()
                .iter()
                .any(|process| num(process, &["pid"]) == parent)
        );
        let detail = Mac.detail(own).expect("read").expect("there");
        assert!(
            num(&detail, &["open_files"]) > 0.0
                && !detail.get("env").expect("env").list().is_empty()
        );
        assert!(
            detail.get("cwd").and_then(Val::text).is_some()
                && detail.get("exe").and_then(Val::text).is_some()
        );
        assert!(Mac.process(i32::MAX).expect("read").is_none());
    }

    #[test]
    fn sockets_this_test_opens_are_found_with_their_ports_and_this_process() {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bound");
        let udp = std::net::UdpSocket::bind("0.0.0.0:0").expect("bound");
        let connected = std::net::UdpSocket::bind("127.0.0.1:0").expect("bound");
        connected
            .connect(udp.local_addr().expect("an address"))
            .expect("connected");
        let tcp_port = f64::from(tcp.local_addr().expect("an address").port());
        let udp_port = f64::from(udp.local_addr().expect("an address").port());
        let own = f64::from(std::process::id());
        let found = Mac.listening(None, None).expect("read");
        let at = |protocol: &str, port: f64| {
            found.list().iter().find(|socket| {
                socket.get("protocol").and_then(Val::text).as_deref() == Some(protocol)
                    && num(socket, &["port"]) == port
            })
        };
        let listening = at("tcp", tcp_port).expect("the listener is found");
        assert_eq!(
            listening.get("address").and_then(Val::text).as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            (num(listening, &["pid"]), num(listening, &["family"])),
            (own, 4.0)
        );
        let bound = at("udp", udp_port).expect("the bound socket is found");
        assert_eq!(
            (
                bound.get("address").and_then(Val::text).as_deref(),
                num(bound, &["pid"])
            ),
            (Some("0.0.0.0"), own)
        );
        // A socket that is connected is no bound one.
        assert!(
            at(
                "udp",
                f64::from(connected.local_addr().expect("an address").port())
            )
            .is_none()
        );
        assert_eq!(
            Mac.listening(Some(Protocol::Udp), None)
                .expect("read")
                .list()
                .iter()
                .filter(
                    |socket| socket.get("protocol").and_then(Val::text).as_deref() == Some("tcp")
                )
                .count(),
            0
        );
        // Only the processes of one effective user (this one's), and none of another's.
        // SAFETY: asks for the user's number.
        let uid = unsafe { libc::geteuid() };
        assert!(
            Mac.listening(None, Some(uid))
                .expect("read")
                .list()
                .iter()
                .any(|socket| num(socket, &["port"]) == tcp_port)
        );
        assert!(
            Mac.listening(None, Some(uid.wrapping_add(7919)))
                .expect("read")
                .list()
                .iter()
                .all(|socket| num(socket, &["port"]) != tcp_port)
        );
    }
}

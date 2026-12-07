//! The machine's readings from `/proc` and `/sys`.
//!
//! The files are read under a root, which is `/proc`, `/sys` and `/etc` on a machine and a tree made for
//! the purpose in a test: what is parsed is the files' own text, and the same code is built (and tested)
//! on every system, though it is only asked on Linux.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::{Fault, Machine, Protocol, Rec, Val};

/// Where the machine's files are, and the two numbers the files count in.
pub(super) struct Root {
    pub proc: PathBuf,
    pub sys: PathBuf,
    pub etc: PathBuf,
    /// Ticks a second the CPU times are counted in.
    pub ticks: f64,
    /// Bytes a page of memory is.
    pub page: u64,
    boot: OnceLock<u64>,
}

impl Root {
    pub(super) fn new(proc: PathBuf, sys: PathBuf, etc: PathBuf, ticks: f64, page: u64) -> Self {
        Self {
            proc,
            sys,
            etc,
            ticks,
            page,
            boot: OnceLock::new(),
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn real() -> Self {
        let ticks = crate::runtime::lib::os::sysconf(libc::_SC_CLK_TCK);
        let page = crate::runtime::lib::os::sysconf(libc::_SC_PAGESIZE);
        Self::new(
            PathBuf::from("/proc"),
            PathBuf::from("/sys"),
            PathBuf::from("/etc"),
            if ticks > 0 { ticks as f64 } else { 100.0 },
            if page > 0 { page as u64 } else { 4096 },
        )
    }
}

fn read(path: &Path) -> Result<String, Fault> {
    std::fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|why| Fault::Io(path.to_path_buf(), why))
}

/// A file that may be refused or gone: none then.
fn read_if(path: &Path) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// `key: value` lines (with whatever follows the colon trimmed), in the order they come.
fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim(), value.trim()))
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

/// The numbers a line holds, as far as they go.
fn numbers(text: &str) -> Vec<f64> {
    text.split_whitespace().map_while(number).collect()
}

/// `meminfo`'s lines as bytes (its numbers are in kibibytes).
fn meminfo(text: &str) -> HashMap<&str, u64> {
    pairs(text)
        .filter_map(|(key, value)| {
            let amount = value.split_whitespace().next()?.parse::<u64>().ok()?;
            let unit = if value.ends_with("kB") { 1024 } else { 1 };
            Some((key, amount * unit))
        })
        .collect()
}

impl Root {
    /// Seconds since 1970 the machine started (`btime`); read once.
    fn boot(&self) -> Result<u64, Fault> {
        if let Some(known) = self.boot.get() {
            return Ok(*known);
        }
        let stat = read(&self.proc.join("stat"))?;
        let at = stat
            .lines()
            .find_map(|line| line.strip_prefix("btime "))
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(0);
        Ok(*self.boot.get_or_init(|| at))
    }

    fn os_name(&self) -> String {
        let release = read_if(&self.etc.join("os-release")).unwrap_or_default();
        let value = |wanted: &str| {
            release.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key == wanted).then(|| value.trim().trim_matches(['"', '\'']).to_owned())
            })
        };
        value("PRETTY_NAME")
            .or_else(|| value("NAME"))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Linux".to_owned())
    }
}

/// The blocks of `cpuinfo`: one `key: value` table for each processor.
fn processors(text: &str) -> Vec<BTreeMap<String, String>> {
    let mut blocks = Vec::new();
    let mut open = BTreeMap::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !open.is_empty() {
                blocks.push(std::mem::take(&mut open));
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            open.entry(key.trim().to_owned())
                .or_insert_with(|| value.trim().to_owned());
        }
    }
    if !open.is_empty() {
        blocks.push(open);
    }
    blocks
}

/// The kernel's letter for a state as the one of the seven the reading has.
fn state(letter: char) -> &'static str {
    match letter {
        'R' => "R",
        'D' | 'K' => "D",
        'T' | 't' => "T",
        'Z' => "Z",
        'I' => "I",
        'X' | 'x' => "X",
        _ => "S",
    }
}

/// What `stat` of a process says.
struct Stat {
    name: String,
    state: char,
    ppid: u32,
    utime: f64,
    stime: f64,
    nice: f64,
    threads: f64,
    start: f64,
    virtual_bytes: f64,
    resident_pages: f64,
}

fn stat_of(text: &str) -> Option<Stat> {
    // The name is in parentheses and may hold any character, including a parenthesis: it ends at the
    // last one.
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let name = text.get(open + 1..close)?.to_owned();
    let rest: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    let field = |index: usize| rest.get(index).and_then(|value| value.parse::<f64>().ok());
    Some(Stat {
        name,
        state: rest.first()?.chars().next()?,
        ppid: field(1)? as u32,
        utime: field(11)?,
        stime: field(12)?,
        nice: field(16)?,
        threads: field(17)?,
        start: field(19)?,
        virtual_bytes: field(20)?,
        resident_pages: field(21)?,
    })
}

/// The real and the effective user of a process, from `status`.
fn owners(text: &str) -> Option<(u32, u32)> {
    let line = pairs(text).find(|(key, _)| *key == "Uid")?.1;
    let mut ids = line.split_whitespace().map(|id| id.parse::<u32>());
    let real = ids.next()?.ok()?;
    let effective = ids.next()?.ok()?;
    Some((real, effective))
}

/// What the files of a process say of who it is.
struct Who {
    stat: Stat,
    uid: u32,
    euid: u32,
}

fn name_of(uid: u32) -> Option<Vec<u8>> {
    crate::runtime::lib::os::name_of(uid)
}

fn argv_of(bytes: &[u8]) -> Vec<Val> {
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes
        .split(|byte| *byte == 0)
        .map(|word| Val::Text(word.to_vec()))
        .collect()
}

/// The digits a directory's entries are: the processes.
fn pids(proc: &Path) -> Vec<i32> {
    let mut found: Vec<i32> = std::fs::read_dir(proc)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .collect();
    found.sort_unstable();
    found
}

impl Root {
    fn who(&self, pid: i32) -> Option<Who> {
        let dir = self.proc.join(pid.to_string());
        let stat = stat_of(&read_if(&dir.join("stat"))?)?;
        let (uid, euid) = owners(&read_if(&dir.join("status"))?)?;
        Some(Who { stat, uid, euid })
    }

    fn start_of(&self, stat: &Stat) -> Result<u64, Fault> {
        Ok(self.boot()? + (stat.start / self.ticks).floor() as u64)
    }

    fn short(&self, who: &Who, pid: i32) -> Result<Rec, Fault> {
        Ok(Rec::new()
            .put("pid", pid)
            .put("ppid", who.stat.ppid)
            .put("start", self.start_of(&who.stat)?)
            .put("name", who.stat.name.clone())
            .put("uid", who.uid)
            .put("euid", who.euid))
    }

    fn argv(&self, pid: i32) -> Vec<Val> {
        std::fs::read(self.proc.join(pid.to_string()).join("cmdline"))
            .map(|bytes| argv_of(&bytes))
            .unwrap_or_default()
    }
}

/// An address as the file writes it: the words of the machine's own byte order.
fn address(hex: &str) -> Option<String> {
    let word = |part: &str| u32::from_str_radix(part, 16).ok().map(u32::to_ne_bytes);
    match hex.len() {
        8 => Some(Ipv4Addr::from(word(hex)?).to_string()),
        32 => {
            let mut bytes = [0u8; 16];
            for index in 0..4 {
                let part = word(hex.get(index * 8..index * 8 + 8)?)?;
                bytes
                    .get_mut(index * 4..index * 4 + 4)?
                    .copy_from_slice(&part);
            }
            Some(Ipv6Addr::from(bytes).to_string())
        }
        _ => None,
    }
}

/// A socket of the tables under `net`.
struct Socket {
    protocol: &'static str,
    family: u32,
    address: String,
    port: u32,
    inode: u64,
}

fn sockets(text: &str, protocol: &'static str, family: u32) -> Vec<Socket> {
    let mut found = Vec::new();
    for line in text.lines().skip(1) {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let (Some(local), Some(remote), Some(state), Some(inode)) = (
            columns.get(1),
            columns.get(2),
            columns.get(3),
            columns.get(9),
        ) else {
            continue;
        };
        let Some((host, port)) = local.rsplit_once(':') else {
            continue;
        };
        let wanted = if protocol == "tcp" {
            // Listening.
            *state == "0A"
        } else {
            // Bound, and not connected.
            *state == "07"
                && remote
                    .rsplit_once(':')
                    .is_some_and(|(_, port)| port == "0000")
        };
        if !wanted {
            continue;
        }
        let (Some(address), Ok(port), Ok(inode)) = (
            address(host),
            u32::from_str_radix(port, 16),
            inode.parse::<u64>(),
        ) else {
            continue;
        };
        found.push(Socket {
            protocol,
            family,
            address,
            port,
            inode,
        });
    }
    found
}

/// A mount point's name as `mounts` writes it: a space, a tab, a newline and a backslash are octal.
fn unescaped(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let octal = (byte == b'\\')
            .then(|| bytes.get(at + 1..at + 4))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match octal {
            Some(value) => {
                out.push(value);
                at += 4;
            }
            None => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// The bytes a file system holds and has free for a user who is not the superuser, or none where the
/// system does not say.
// The types of the fields of `statvfs` are the system's own (32 or 64 bits): the conversions are for those that are not.
#[allow(clippy::useless_conversion)]
fn space(mount: &Path) -> Option<(u64, u64)> {
    let path = std::ffi::CString::new(mount.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statvfs` fills the structure that is ours, from a text that ends in a zero.
    let found = unsafe {
        let mut stats: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &raw mut stats) == 0).then_some(stats)
    }?;
    let unit = u64::from(found.f_frsize.max(1));
    Some((
        u64::from(found.f_blocks) * unit,
        u64::from(found.f_bavail) * unit,
    ))
}

impl Machine for Root {
    fn info(&self) -> Result<Val, Fault> {
        let cpuinfo = read_if(&self.proc.join("cpuinfo")).unwrap_or_default();
        let blocks = processors(&cpuinfo);
        let stat = read_if(&self.proc.join("stat")).unwrap_or_default();
        let counted = stat
            .lines()
            .filter(|line| {
                line.strip_prefix("cpu")
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            })
            .count();
        let logical = if blocks.is_empty() {
            counted
        } else {
            blocks.len()
        }
        .max(1);
        let cores: HashSet<(String, String)> = blocks
            .iter()
            .filter_map(|block| {
                Some((
                    block.get("physical id")?.clone(),
                    block.get("core id")?.clone(),
                ))
            })
            .collect();
        let physical = if cores.is_empty() {
            logical
        } else {
            cores.len()
        };
        let brand = blocks
            .iter()
            .find_map(|block| {
                ["model name", "Model Name", "Hardware", "Model", "cpu"]
                    .iter()
                    .find_map(|key| block.get(*key))
                    .cloned()
            })
            .unwrap_or_else(|| std::env::consts::ARCH.to_owned());
        let memory = meminfo(&read(&self.proc.join("meminfo"))?)
            .get("MemTotal")
            .copied();
        Ok(Rec::new()
            .put("os_name", self.os_name())
            .put(
                "kernel",
                read(&self.proc.join("sys/kernel/osrelease"))?
                    .trim()
                    .to_owned(),
            )
            .put("cpu", brand)
            .put("logical", logical)
            .put("physical", physical)
            .maybe("memory", memory)
            .put("boot_time", self.boot()?)
            .done())
    }

    fn cpu(&self) -> Result<Val, Fault> {
        let stat = read(&self.proc.join("stat"))?;
        let cpuinfo = read_if(&self.proc.join("cpuinfo")).unwrap_or_default();
        let blocks = processors(&cpuinfo);
        let times = |fields: &[f64]| {
            let at = |index: usize| fields.get(index).copied().unwrap_or(0.0) / self.ticks;
            Rec::new()
                .put("user", at(0))
                .put("system", at(2))
                .put("idle", at(3))
                .put("other", at(1) + at(4) + at(5) + at(6) + at(7))
        };
        let mut total = None;
        let mut cores = Vec::new();
        for line in stat.lines() {
            let Some(rest) = line.strip_prefix("cpu") else {
                continue;
            };
            let (name, fields) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let fields = numbers(fields);
            if name.is_empty() {
                total = Some(times(&fields).done());
                continue;
            }
            let Ok(index) = name.parse::<usize>() else {
                continue;
            };
            let sysfs = self.sys.join(format!(
                "devices/system/cpu/cpu{index}/cpufreq/scaling_cur_freq"
            ));
            let megahertz = read_if(&sysfs)
                .and_then(|text| number(&text))
                .map(|kilohertz| kilohertz / 1000.0)
                .or_else(|| {
                    blocks
                        .iter()
                        .find(|block| {
                            block.get("processor").and_then(|n| n.parse().ok()) == Some(index)
                        })
                        .and_then(|block| block.get("cpu MHz"))
                        .and_then(|value| number(value))
                });
            cores.push(times(&fields).maybe("frequency", megahertz).done());
        }
        let Some(total) = total else {
            return Err(Fault::Unsupported(
                "/proc/stat has no line for the processors".to_owned(),
            ));
        };
        Ok(Rec::new()
            .put("total", total)
            .put("cores", Val::List(cores))
            .done())
    }

    fn memory(&self) -> Result<Val, Fault> {
        let text = read(&self.proc.join("meminfo"))?;
        let held = meminfo(&text);
        let get = |key: &str| held.get(key).copied();
        let total = get("MemTotal").unwrap_or(0);
        let free = get("MemFree").unwrap_or(0);
        let available = get("MemAvailable")
            .unwrap_or_else(|| free + get("Cached").unwrap_or(0) + get("Buffers").unwrap_or(0));
        let cached = (get("Cached").unwrap_or(0)
            + get("Buffers").unwrap_or(0)
            + get("SReclaimable").unwrap_or(0))
        .saturating_sub(get("Shmem").unwrap_or(0))
        .min(total.saturating_sub(free));
        let app = total.saturating_sub(free).saturating_sub(cached);
        let pressure = read_if(&self.proc.join("pressure/memory")).and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("some "))?
                .split_whitespace()
                .find_map(|word| word.strip_prefix("avg10="))?
                .parse::<f64>()
                .ok()
        });
        Ok(Rec::new()
            .put("total", total)
            .put("used", total.saturating_sub(available))
            .put("available", available)
            .put("app", app)
            .put("cached", cached)
            .put("free", free)
            .put("swap_total", get("SwapTotal").unwrap_or(0))
            .put(
                "swap_used",
                get("SwapTotal")
                    .unwrap_or(0)
                    .saturating_sub(get("SwapFree").unwrap_or(0)),
            )
            .maybe("pressure", pressure)
            .done())
    }

    fn load(&self) -> Result<Val, Fault> {
        let text = read(&self.proc.join("loadavg"))?;
        let averages = numbers(
            &text
                .split_whitespace()
                .take(3)
                .collect::<Vec<_>>()
                .join(" "),
        );
        let at = |index: usize| averages.get(index).copied().unwrap_or(0.0);
        Ok(Rec::new()
            .put("one", at(0))
            .put("five", at(1))
            .put("fifteen", at(2))
            .done())
    }

    fn network(&self) -> Result<Val, Fault> {
        let text = read(&self.proc.join("net/dev"))?;
        let mut interfaces = Vec::new();
        for line in text.lines().skip(2) {
            let Some((name, counters)) = line.split_once(':') else {
                continue;
            };
            let counters = numbers(counters);
            interfaces.push(
                Rec::new()
                    .put("name", name.trim().to_owned())
                    .put("received", counters.first().copied().unwrap_or(0.0))
                    .put("sent", counters.get(8).copied().unwrap_or(0.0))
                    .done(),
            );
        }
        Ok(Val::List(interfaces))
    }

    fn disks(&self) -> Result<Val, Fault> {
        let text = read(&self.proc.join("diskstats"))?;
        let mut disks = Vec::new();
        for line in text.lines() {
            let columns: Vec<&str> = line.split_whitespace().collect();
            let Some(name) = columns.get(2) else {
                continue;
            };
            // A whole disk is in `block`; a partition is under its disk. What is stacked on others
            // (a mapped volume, a RAID set) has them as `slaves`, and a loop or RAM device is no disk.
            let block = self.sys.join("block").join(name);
            let stacked = std::fs::read_dir(block.join("slaves"))
                .is_ok_and(|mut slaves| slaves.next().is_some());
            let virtual_device = ["loop", "ram", "zram", "nbd"]
                .iter()
                .any(|prefix| name.starts_with(prefix));
            if !block.is_dir() || stacked || virtual_device {
                continue;
            }
            let sectors = |index: usize| {
                columns
                    .get(index)
                    .and_then(|value| value.parse::<f64>().ok())
                    .unwrap_or(0.0)
                    * 512.0
            };
            disks.push(
                Rec::new()
                    .put("name", (*name).to_owned())
                    .put("read", sectors(5))
                    .put("written", sectors(9))
                    .done(),
            );
        }
        Ok(Val::List(disks))
    }

    fn volumes(&self) -> Result<Val, Fault> {
        let text = read(&self.proc.join("self/mounts"))?;
        let mut mounts = Vec::new();
        for line in text.lines() {
            let columns: Vec<&str> = line.split_whitespace().collect();
            let (Some(device), Some(mount), Some(kind)) =
                (columns.first(), columns.get(1), columns.get(2))
            else {
                continue;
            };
            let mount = unescaped(mount);
            let sizes = space(Path::new(OsStr::from_bytes(&mount)));
            mounts.push(
                Rec::new()
                    .put("device", unescaped(device))
                    .put("mount", mount)
                    .put("fs", (*kind).to_owned())
                    .maybe("total", sizes.map(|(total, _)| total))
                    .maybe("available", sizes.map(|(_, free)| free))
                    .done(),
            );
        }
        Ok(Val::List(mounts))
    }

    fn processes(&self, argv: bool) -> Result<Val, Fault> {
        let mut list = Vec::new();
        for pid in pids(&self.proc) {
            // A process that has ended since the directory was read is not in the list.
            let Some(who) = self.who(pid) else {
                continue;
            };
            let dir = self.proc.join(pid.to_string());
            let io = read_if(&dir.join("io"));
            let counted = |key: &str| {
                io.as_deref()
                    .and_then(|text| pairs(text).find(|(name, _)| *name == key))
                    .and_then(|(_, value)| value.parse::<u64>().ok())
            };
            let user = name_of(who.uid);
            let stat = &who.stat;
            let mut entry = self
                .short(&who, pid)?
                .maybe("user", user)
                .put("state", state(stat.state))
                .put("nice", stat.nice)
                .put("threads", stat.threads)
                .put("cpu_time", (stat.utime + stat.stime) / self.ticks)
                .put("memory", stat.resident_pages * self.page as f64)
                .put("virtual", stat.virtual_bytes)
                .maybe("read", counted("read_bytes"))
                .maybe("written", counted("write_bytes"));
            if argv {
                entry = entry.put("argv", Val::List(self.argv(pid)));
            }
            list.push(entry.done());
        }
        Ok(Val::List(list))
    }

    fn process(&self, pid: i32) -> Result<Option<Val>, Fault> {
        match self.who(pid) {
            Some(who) => Ok(Some(self.short(&who, pid)?.done())),
            None => Ok(None),
        }
    }

    fn detail(&self, pid: i32) -> Result<Option<Val>, Fault> {
        let Some(who) = self.who(pid) else {
            return Ok(None);
        };
        let dir = self.proc.join(pid.to_string());
        let link = |name: &str| {
            std::fs::read_link(dir.join(name))
                .ok()
                .map(|target| target.as_os_str().as_bytes().to_vec())
        };
        let env = std::fs::read(dir.join("environ")).ok().map(|bytes| {
            Val::List(
                bytes
                    .split(|byte| *byte == 0)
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
        let open_files = std::fs::read_dir(dir.join("fd"))
            .ok()
            .map(|fds| fds.count());
        Ok(Some(
            self.short(&who, pid)?
                .put("argv", Val::List(self.argv(pid)))
                .maybe("exe", link("exe"))
                .maybe("cwd", link("cwd"))
                .maybe("env", env)
                .maybe("open_files", open_files)
                .done(),
        ))
    }

    fn listening(&self, protocol: Option<Protocol>, uid: Option<u32>) -> Result<Val, Fault> {
        let mut found = Vec::new();
        let tables: [(Protocol, &str, &'static str, u32); 4] = [
            (Protocol::Tcp, "net/tcp", "tcp", 4),
            (Protocol::Tcp, "net/tcp6", "tcp", 6),
            (Protocol::Udp, "net/udp", "udp", 4),
            (Protocol::Udp, "net/udp6", "udp", 6),
        ];
        let mut any = false;
        for (kind, file, name, family) in tables {
            if protocol.is_some_and(|wanted| wanted != kind) {
                continue;
            }
            // A table that is not there (no IPv6 in the kernel) has no sockets in it.
            match std::fs::read(self.proc.join(file)) {
                Ok(bytes) => {
                    any = true;
                    found.extend(sockets(&String::from_utf8_lossy(&bytes), name, family));
                }
                Err(why) if why.kind() == ErrorKind::NotFound => {}
                Err(why) => return Err(Fault::Io(self.proc.join(file), why)),
            }
        }
        if !any {
            return Err(Fault::Unsupported(
                "the kernel does not list its sockets (/proc/net)".to_owned(),
            ));
        }
        // Who holds each: the process with a descriptor for its inode. Only the processes this user
        // may look into can be seen; and with a user given, only that user's are looked into.
        let mut wanted: HashSet<u64> = found.iter().map(|socket| socket.inode).collect();
        let mut holders: HashMap<u64, i32> = HashMap::new();
        if !wanted.is_empty() {
            for pid in pids(&self.proc) {
                if wanted.is_empty() {
                    break;
                }
                if let Some(user) = uid
                    && self.who(pid).is_none_or(|who| who.euid != user)
                {
                    continue;
                }
                let Ok(descriptors) = std::fs::read_dir(self.proc.join(pid.to_string()).join("fd"))
                else {
                    continue;
                };
                for descriptor in descriptors.flatten() {
                    let Ok(target) = std::fs::read_link(descriptor.path()) else {
                        continue;
                    };
                    let Some(inode) = target
                        .to_str()
                        .and_then(|text| text.strip_prefix("socket:["))
                        .and_then(|text| text.strip_suffix(']'))
                        .and_then(|digits| digits.parse::<u64>().ok())
                    else {
                        continue;
                    };
                    if wanted.remove(&inode) {
                        holders.insert(inode, pid);
                    }
                }
            }
        }
        let list = found
            .into_iter()
            .filter(|socket| uid.is_none() || holders.contains_key(&socket.inode))
            .map(|socket| {
                Rec::new()
                    .put("protocol", socket.protocol)
                    .put("family", socket.family)
                    .put("address", socket.address)
                    .put("port", socket.port)
                    .maybe("pid", holders.get(&socket.inode).copied())
                    .done()
            })
            .collect();
        Ok(Val::List(list))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, text: &str) {
        let at = root.join(path);
        std::fs::create_dir_all(at.parent().expect("a parent")).expect("made");
        std::fs::write(at, text).expect("written");
    }

    /// The files of a small machine: two processors, two processes (one of them a name with a
    /// parenthesis in it), a disk with a partition and a mapped volume, a tcp and a udp socket.
    fn machine(label: &str) -> (PathBuf, Root) {
        let base = std::env::temp_dir().join(format!("pencere-sys-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let proc = base.join("proc");
        let sys = base.join("sys");
        let etc = base.join("etc");
        write(
            &etc,
            "os-release",
            "NAME=\"Test\"\nPRETTY_NAME=\"Test OS 1.2\"\n",
        );
        write(&proc, "sys/kernel/osrelease", "6.8.0-test\n");
        write(
            &proc,
            "cpuinfo",
            "processor\t: 0\nmodel name\t: Fake CPU @ 3GHz\nphysical id\t: 0\ncore id\t\t: 0\ncpu MHz\t\t: 2400.5\n\n\
             processor\t: 1\nmodel name\t: Fake CPU @ 3GHz\nphysical id\t: 0\ncore id\t\t: 0\ncpu MHz\t\t: 2600.0\n\n",
        );
        write(
            &proc,
            "stat",
            "cpu  400 10 200 1000 30 5 5 20 0 0\ncpu0 200 5 100 500 15 3 2 10 0 0\ncpu1 200 5 100 500 15 2 3 10 0 0\nbtime 1700000000\n",
        );
        write(
            &proc,
            "meminfo",
            "MemTotal:       16000 kB\nMemFree:         2000 kB\nMemAvailable:    9000 kB\nBuffers:          500 kB\n\
             Cached:          5000 kB\nSwapTotal:       4000 kB\nSwapFree:        3000 kB\nShmem:            700 kB\nSReclaimable:     200 kB\n",
        );
        write(
            &proc,
            "pressure/memory",
            "some avg10=1.50 avg60=0.50 avg300=0.10 total=123\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
        );
        write(&proc, "loadavg", "0.50 1.25 2.00 1/200 12345\n");
        write(
            &proc,
            "net/dev",
            "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n\
             \x20 lo: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n eth0: 5000 50 0 0 0 0 0 0 7000 70 0 0 0 0 0 0\n",
        );
        write(
            &proc,
            "diskstats",
            "   8       0 sda 100 0 2000 50 200 0 4000 80 0 0 0\n   8       1 sda1 90 0 1800 40 190 0 3800 70 0 0 0\n 252       0 dm-0 10 0 200 5 20 0 400 8 0 0 0\n   7       0 loop0 1 0 8 0 0 0 0 0 0 0 0\n",
        );
        for name in ["sda", "dm-0", "loop0"] {
            std::fs::create_dir_all(sys.join("block").join(name).join("slaves")).expect("made");
        }
        std::fs::create_dir_all(sys.join("block/sda/sda1")).expect("made");
        write(&sys, "block/dm-0/slaves/sda1", "");
        write(
            &proc,
            "self/mounts",
            &format!(
                "/dev/sda1 {} ext4 rw 0 0\nserver:/x /mnt/a\\040b nfs rw 0 0\n",
                base.display()
            ),
        );
        // Processes: 100 (a shell with a pair of parentheses in its name) and 200 (a kernel thread).
        write(
            &proc,
            "100/stat",
            "100 (we(ird) name) S 1 100 100 0 -1 4194304 0 0 0 0 150 50 0 0 20 5 3 0 500 8192000 250 0\n",
        );
        write(
            &proc,
            "100/status",
            "Name:\twe(ird) name\nUid:\t1000\t1001\t1000\t1000\n",
        );
        write(
            &proc,
            "100/io",
            "rchar: 1\nwchar: 2\nread_bytes: 4096\nwrite_bytes: 8192\n",
        );
        write(&proc, "100/cmdline", "sh\0-c\0echo hi\0");
        write(&proc, "100/environ", "HOME=/home/a\0LANG=C\0ODD\0");
        write(
            &proc,
            "200/stat",
            "200 (kworker/0:1) I 2 0 0 0 -1 69238880 0 0 0 0 0 0 0 0 20 0 1 0 900 0 0 0\n",
        );
        write(
            &proc,
            "200/status",
            "Name:\tkworker/0:1\nUid:\t0\t0\t0\t0\n",
        );
        write(&proc, "200/cmdline", "");
        // Sockets: tcp 127.0.0.1:8080 and [::]:22 listening, one established; udp 0.0.0.0:5353 bound.
        let header = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";
        write(
            &proc,
            "net/tcp",
            &format!(
                "{header}   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1001        0 7001 1 0\n   1: 0100007F:1F91 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1001        0 7002 1 0\n"
            ),
        );
        write(
            &proc,
            "net/tcp6",
            &format!(
                "{header}   0: 00000000000000000000000000000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 7003 1 0\n"
            ),
        );
        write(
            &proc,
            "net/udp",
            &format!(
                "{header}   0: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000     0        0 7004 2 0\n"
            ),
        );
        write(&proc, "net/udp6", header);
        std::fs::create_dir_all(proc.join("100/fd")).expect("made");
        std::os::unix::fs::symlink("socket:[7001]", proc.join("100/fd/3")).expect("linked");
        std::os::unix::fs::symlink("/dev/null", proc.join("100/fd/4")).expect("linked");
        std::os::unix::fs::symlink("/home/a", proc.join("100/cwd")).expect("linked");
        std::os::unix::fs::symlink("/bin/sh", proc.join("100/exe")).expect("linked");
        let root = Root::new(proc, sys, etc, 100.0, 4096);
        (base, root)
    }

    fn num(value: &Val, path: &[&str]) -> f64 {
        let mut at = value;
        for key in path {
            at = at.get(key).unwrap_or_else(|| panic!("no {key} in {at:?}"));
        }
        at.num()
            .unwrap_or_else(|| panic!("{path:?} is not a number: {at:?}"))
    }

    #[test]
    fn what_the_machine_is_and_how_much_it_has_come_out_of_its_files() {
        let (base, root) = machine("info");
        let info = root.info().expect("read");
        assert_eq!(
            info.get("os_name").and_then(Val::text).as_deref(),
            Some("Test OS 1.2")
        );
        assert_eq!(
            info.get("kernel").and_then(Val::text).as_deref(),
            Some("6.8.0-test")
        );
        assert_eq!(
            info.get("cpu").and_then(Val::text).as_deref(),
            Some("Fake CPU @ 3GHz")
        );
        assert_eq!(
            (num(&info, &["logical"]), num(&info, &["physical"])),
            (2.0, 1.0)
        );
        assert_eq!(num(&info, &["memory"]), 16_000.0 * 1024.0);
        assert_eq!(num(&info, &["boot_time"]), 1_700_000_000.0);

        let cpu = root.cpu().expect("read");
        // 100 ticks a second: user 400 -> 4 s; other = nice + iowait + irq + softirq + steal.
        assert_eq!(num(&cpu, &["total", "user"]), 4.0);
        assert_eq!(
            num(&cpu, &["total", "other"]),
            (10.0 + 30.0 + 5.0 + 5.0 + 20.0) / 100.0
        );
        let cores = cpu.get("cores").expect("cores").list();
        assert_eq!(cores.len(), 2);
        assert_eq!(num(&cores[1], &["idle"]), 5.0);
        assert_eq!(num(&cores[0], &["frequency"]), 2400.5);

        let memory = root.memory().expect("read");
        let kib = 1024.0;
        assert_eq!(num(&memory, &["total"]), 16_000.0 * kib);
        assert_eq!(num(&memory, &["available"]), 9_000.0 * kib);
        assert_eq!(num(&memory, &["used"]), 7_000.0 * kib);
        assert_eq!(
            num(&memory, &["cached"]),
            (5000.0 + 500.0 + 200.0 - 700.0) * kib
        );
        let sum = num(&memory, &["app"]) + num(&memory, &["cached"]) + num(&memory, &["free"]);
        assert_eq!(sum, num(&memory, &["total"]));
        assert_eq!(
            (num(&memory, &["swap_total"]), num(&memory, &["swap_used"])),
            (4000.0 * kib, 1000.0 * kib)
        );
        assert_eq!(num(&memory, &["pressure"]), 1.5);
        assert!(memory.get("wired").is_none() && memory.get("compressed").is_none());

        let load = root.load().expect("read");
        assert_eq!(
            (
                num(&load, &["one"]),
                num(&load, &["five"]),
                num(&load, &["fifteen"])
            ),
            (0.5, 1.25, 2.0)
        );

        let network = root.network().expect("read");
        assert_eq!(network.list().len(), 2);
        assert_eq!(
            network.list()[1].get("name").and_then(Val::text).as_deref(),
            Some("eth0")
        );
        assert_eq!(
            (
                num(&network.list()[1], &["received"]),
                num(&network.list()[1], &["sent"])
            ),
            (5000.0, 7000.0)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn disks_are_whole_ones_and_mounts_are_all_of_them_with_their_room_where_it_is_told() {
        let (base, root) = machine("disks");
        let disks = root.disks().expect("read");
        // sda only: not its partition, not the volume stacked on it, not the loop device.
        assert_eq!(disks.list().len(), 1);
        assert_eq!(
            disks.list()[0].get("name").and_then(Val::text).as_deref(),
            Some("sda")
        );
        assert_eq!(
            (
                num(&disks.list()[0], &["read"]),
                num(&disks.list()[0], &["written"])
            ),
            (2000.0 * 512.0, 4000.0 * 512.0)
        );

        let volumes = root.volumes().expect("read");
        assert_eq!(volumes.list().len(), 2);
        assert!(num(&volumes.list()[0], &["total"]) > 0.0);
        assert!(num(&volumes.list()[0], &["available"]) <= num(&volumes.list()[0], &["total"]));
        // A mount that is not there on this machine has no room told, and its name is unescaped.
        assert_eq!(
            volumes.list()[1]
                .get("mount")
                .and_then(Val::text)
                .as_deref(),
            Some("/mnt/a b")
        );
        assert!(volumes.list()[1].get("total").is_none());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn processes_say_who_they_are_and_what_they_have_used_and_one_that_has_ended_is_none() {
        let (base, root) = machine("processes");
        let list = root.processes(false).expect("read");
        assert_eq!(list.list().len(), 2);
        let shell = &list.list()[0];
        assert_eq!(
            shell.get("name").and_then(Val::text).as_deref(),
            Some("we(ird) name")
        );
        assert_eq!(
            (
                num(shell, &["pid"]),
                num(shell, &["ppid"]),
                num(shell, &["uid"]),
                num(shell, &["euid"])
            ),
            (100.0, 1.0, 1000.0, 1001.0)
        );
        // Started 500 ticks after boot: 5 s.
        assert_eq!(num(shell, &["start"]), 1_700_000_005.0);
        assert_eq!(shell.get("state").and_then(Val::text).as_deref(), Some("S"));
        assert_eq!(
            (num(shell, &["nice"]), num(shell, &["threads"])),
            (5.0, 3.0)
        );
        assert_eq!(num(shell, &["cpu_time"]), 2.0);
        assert_eq!(
            (num(shell, &["memory"]), num(shell, &["virtual"])),
            (250.0 * 4096.0, 8_192_000.0)
        );
        assert_eq!(
            (num(shell, &["read"]), num(shell, &["written"])),
            (4096.0, 8192.0)
        );
        assert!(shell.get("argv").is_none());
        // The thread of the kernel has no io file: those fields are left out; its state is idle.
        assert!(list.list()[1].get("read").is_none());
        assert_eq!(
            list.list()[1].get("state").and_then(Val::text).as_deref(),
            Some("I")
        );
        let with = root.processes(true).expect("read");
        let words: Vec<String> = with.list()[0]
            .get("argv")
            .expect("argv")
            .list()
            .iter()
            .filter_map(Val::text)
            .collect();
        assert_eq!(words, ["sh", "-c", "echo hi"]);
        assert!(with.list()[1].get("argv").expect("argv").list().is_empty());

        let short = root.process(100).expect("read").expect("there");
        assert_eq!(num(&short, &["ppid"]), 1.0);
        assert!(short.get("argv").is_none());
        assert!(root.process(999).expect("read").is_none());

        let detail = root.detail(100).expect("read").expect("there");
        assert_eq!(
            detail.get("exe").and_then(Val::text).as_deref(),
            Some("/bin/sh")
        );
        assert_eq!(
            detail.get("cwd").and_then(Val::text).as_deref(),
            Some("/home/a")
        );
        assert_eq!(num(&detail, &["open_files"]), 2.0);
        let env = detail.get("env").expect("env").list();
        assert_eq!(env.len(), 2);
        assert_eq!(
            env[0].get("name").and_then(Val::text).as_deref(),
            Some("HOME")
        );
        assert_eq!(
            env[1].get("value").and_then(Val::text).as_deref(),
            Some("C")
        );
        // Refused or not there: left out.
        let kernel = root.detail(200).expect("read").expect("there");
        assert!(
            kernel.get("exe").is_none()
                && kernel.get("env").is_none()
                && kernel.get("open_files").is_none()
        );
        assert!(root.detail(999).expect("read").is_none());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn listening_sockets_are_the_waiting_tcp_ones_and_the_bound_udp_ones_with_the_holder_where_it_can_be_seen()
     {
        let (base, root) = machine("listening");
        let all = root.listening(None, None).expect("read");
        // The established connection is not in it.
        assert_eq!(all.list().len(), 3);
        let first = &all.list()[0];
        assert_eq!(
            first.get("address").and_then(Val::text).as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            (
                num(first, &["port"]),
                num(first, &["family"]),
                num(first, &["pid"])
            ),
            (8080.0, 4.0, 100.0)
        );
        assert_eq!(
            first.get("protocol").and_then(Val::text).as_deref(),
            Some("tcp")
        );
        let v6 = &all.list()[1];
        assert_eq!(
            (
                v6.get("address").and_then(Val::text).as_deref(),
                num(v6, &["port"]),
                num(v6, &["family"])
            ),
            (Some("::"), 22.0, 6.0)
        );
        // No process of this tree holds it: no pid.
        assert!(v6.get("pid").is_none());
        let udp = root.listening(Some(Protocol::Udp), None).expect("read");
        assert_eq!(udp.list().len(), 1);
        assert_eq!(
            (
                udp.list()[0].get("address").and_then(Val::text).as_deref(),
                num(&udp.list()[0], &["port"])
            ),
            (Some("0.0.0.0"), 5353.0)
        );
        // Only the processes of one effective user, and only their sockets.
        assert_eq!(
            root.listening(None, Some(1001)).expect("read").list().len(),
            1
        );
        assert!(
            root.listening(None, Some(4242))
                .expect("read")
                .list()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(base);
    }
}

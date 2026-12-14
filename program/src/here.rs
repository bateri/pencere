//! Whether another program runs on this machine, as this account sees it (specification §4.11),
//! and what a program of this machine may take on trust from that.
//!
//! A program makes a named pipe of the terminal's token in a folder of its machine that every
//! program of the account shares, holds it open for reading as long as it lives, and tries the
//! other pipes there for writing without waiting. A pipe that opens has a reader on the same
//! kernel, the same account's: the programs are on one machine. Nothing is written to any pipe;
//! the proof is that it opens. That is all this module proves; what a path is, in two programs that
//! share a kernel and not a file system, is the `mark` of a `lend` (§8.13, [`mark_of`]).

use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::payload::is_pipe_name;
use crate::pipes;

/// The environment variable that names the folder instead of `/tmp/pencere-here-<uid>`: another
/// folder is another machine to the programs that use it, which is how a test puts two programs on
/// two machines and a container that shares a folder with another puts them on one. The folder is
/// held to the same rules (the account's own, nobody else's access).
pub(crate) const DIR_VARIABLE: &str = "PENCERE_HERE_DIR";

/// How long a pipe nobody reads is left before whoever finds it sweeps it away: a program that was
/// killed left it, and no program of this account reads it.
const STALE: Duration = Duration::from_secs(60);

/// The folder every program of this account keeps its pipe in (§4.11): the temporary folder of the
/// machine itself and not `$TMPDIR`, which some systems give each login.
pub(crate) fn directory() -> PathBuf {
    match env::var_os(DIR_VARIABLE) {
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => PathBuf::from(format!("/tmp/pencere-here-{}", pipes::euid())),
    }
}

/// The folder, opened without following a link, when it is the account's own and nobody else can
/// reach it: made, if `make` says so and it is not there.
fn open_directory(path: &Path, make: bool) -> Option<File> {
    if make {
        let _ = DirBuilder::new().mode(0o700).create(path);
    }
    let held = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let meta = held.metadata().ok()?;
    (meta.is_dir() && meta.uid() == pipes::euid() && meta.mode() & 0o077 == 0).then_some(held)
}

/// The pipe of this program, kept open for reading for as long as it lives, and taken away with it.
pub(crate) struct Mine {
    path: PathBuf,
    _held: File,
}

impl Drop for Mine {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// What a program found when it made its pipe: the pipe, if it could make one, and the tokens of the
/// pipes that opened (the programs that were there).
pub(crate) struct Found {
    pub(crate) mine: Option<Mine>,
    pub(crate) seen: Vec<String>,
}

/// Makes the pipe of `token` in `directory`, and looks at the others, as §4.11 says. A folder that
/// is not the account's, or a pipe that cannot be made, leaves nothing to say: the program has no
/// proof that it shares a machine with anybody and says so with an empty list.
pub(crate) fn announce(token: &str, directory: &Path) -> Found {
    announce_sweeping(token, directory, STALE)
}

fn announce_sweeping(token: &str, directory: &Path, stale: Duration) -> Found {
    let nothing = Found {
        mine: None,
        seen: Vec::new(),
    };
    if !is_pipe_name(token) {
        return nothing;
    }
    let Some(held) = open_directory(directory, true) else {
        return nothing;
    };
    let path = directory.join(token);
    let _ = fs::remove_file(&path);
    let mine = pipes::mkfifo(&path, 0o600)
        .ok()
        .and_then(|()| pipes::open_at(&held, token, libc::O_RDONLY | libc::O_NONBLOCK).ok())
        .map(|file| Mine {
            path: path.clone(),
            _held: file,
        });
    let mut seen = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return Found { mine, seen };
    };
    for entry in entries.flatten() {
        if seen.len() >= pencere_wire::message::MAX_SEEN {
            break;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == token || !is_pipe_name(name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_fifo() || meta.uid() != pipes::euid() {
            continue;
        }
        match pipes::open_at(&held, name, libc::O_WRONLY | libc::O_NONBLOCK) {
            Ok(_) => seen.push(name.to_owned()),
            // Nobody reads it: a program that is gone left it, unless it is one of another kernel
            // (a folder two machines share), which opens no pipe of the other's and is not
            // missed for it.
            Err(error) if error.raw_os_error() == Some(libc::ENXIO) => {
                let old = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.elapsed().ok())
                    .is_some_and(|age| age >= stale);
                if old {
                    let _ = fs::remove_file(entry.path());
                }
            }
            Err(_) => {}
        }
    }
    Found { mine, seen }
}

/// Whether the program whose token this is reads its pipe on this machine, by this account: the
/// pipe opens for writing without waiting, and is a pipe of the account's.
pub(crate) fn sees(token: &str) -> bool {
    sees_in(token, &directory())
}

fn sees_in(token: &str, directory: &Path) -> bool {
    if !is_pipe_name(token) {
        return false;
    }
    let Some(held) = open_directory(directory, false) else {
        return false;
    };
    pipes::open_at(&held, token, libc::O_WRONLY | libc::O_NONBLOCK)
        .and_then(|file| file.metadata())
        .is_ok_and(|meta| meta.file_type().is_fifo() && meta.uid() == pipes::euid())
}

/// What a path was when the program lent it, in words only the program reads again: the device and
/// the file number of what is at the path (not followed, if it is a link) and its kind. Two paths
/// of two mounts that end alike, or a file put in the place of the one that was lent, have another.
pub(crate) fn mark_of(path: &Path) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    let kind = if meta.file_type().is_symlink() {
        'l'
    } else if meta.is_dir() {
        'd'
    } else if meta.is_file() {
        'f'
    } else {
        'o'
    };
    Ok(format!("{}:{}:{kind}", meta.dev(), meta.ino()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> PathBuf {
        let root = env::temp_dir().join(format!("pencere-here-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a directory");
        root
    }

    fn token(digit: char) -> String {
        digit.to_string().repeat(32)
    }

    #[test]
    fn a_program_sees_the_pipes_that_have_a_reader_and_the_one_that_came_later_sees_it() {
        let root = scratch("seen");
        let dir = root.join("shared");
        let first = announce(&token('a'), &dir);
        assert!(first.mine.is_some());
        assert!(first.seen.is_empty(), "nobody was there");
        let second = announce(&token('b'), &dir);
        assert_eq!(second.seen, vec![token('a')]);
        // The one that came first did not see the second; it asks by token when it wants to
        // know (`sees`).
        assert!(sees_in(&token('b'), &dir));
        assert!(sees_in(&token('a'), &dir));
        assert!(!sees_in(&token('c'), &dir));
        assert!(!sees_in("not-a-token", &dir));
        // A program that ended took its pipe with it.
        drop(second);
        assert!(!sees_in(&token('b'), &dir));
        assert!(announce(&token('c'), &dir).seen == vec![token('a')]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_folders_are_two_machines() {
        let root = scratch("machines");
        let one = announce(&token('a'), &root.join("one"));
        let two = announce(&token('b'), &root.join("two"));
        assert!(one.mine.is_some() && two.mine.is_some());
        assert!(two.seen.is_empty());
        assert!(!sees_in(&token('a'), &root.join("two")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pipe_nobody_reads_is_not_seen_and_is_swept_once_it_is_old() {
        let root = scratch("stale");
        let dir = root.join("shared");
        let held = open_directory(&dir, true).expect("a folder");
        let dead = token('d');
        pipes::mkfifo(&dir.join(&dead), 0o600).expect("a pipe");
        drop(held);
        // Young: left alone, and not seen.
        let found = announce_sweeping(&token('a'), &dir, Duration::from_secs(3600));
        assert!(found.seen.is_empty());
        assert!(dir.join(&dead).exists());
        // Old: the program that finds it sweeps it away.
        let found = announce_sweeping(&token('b'), &dir, Duration::ZERO);
        assert_eq!(found.seen, vec![token('a')]);
        assert!(!dir.join(&dead).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_that_others_can_reach_is_no_proof_and_nothing_is_made_in_it() {
        let root = scratch("open");
        let dir = root.join("shared");
        fs::create_dir(&dir).expect("a folder");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o770)).expect("a mode");
        let found = announce(&token('a'), &dir);
        assert!(found.mine.is_none() && found.seen.is_empty());
        assert!(!dir.join(token('a')).exists());
        assert!(!sees_in(&token('a'), &dir));
        // A link in place of the folder is not followed.
        let real = root.join("real");
        fs::create_dir(&real).expect("a folder");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).expect("a mode");
        std::os::unix::fs::symlink(&real, root.join("link")).expect("a link");
        let found = announce(&token('b'), &root.join("link"));
        assert!(found.mine.is_none());
        // Entries that are not pipes of the account's, and names that are not tokens, are not
        // tried.
        let dir = root.join("plain");
        let held = open_directory(&dir, true).expect("a folder");
        fs::write(dir.join(token('e')), b"x").expect("a file");
        fs::write(dir.join("notes"), b"x").expect("a file");
        drop(held);
        assert!(announce(&token('f'), &dir).seen.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_mark_tells_what_was_at_the_path() {
        let root = scratch("mark");
        let a = root.join("a");
        let b = root.join("b");
        fs::write(&a, b"x").expect("a file");
        fs::write(&b, b"x").expect("a file");
        let before = mark_of(&a).expect("a mark");
        assert!(before.ends_with(":f"), "{before}");
        assert_eq!(mark_of(&a).expect("a mark"), before);
        assert_ne!(mark_of(&b).expect("a mark"), before);
        // Another file put where the lent one was has another mark.
        fs::remove_file(&a).expect("removed");
        fs::rename(&b, &a).expect("renamed");
        assert_ne!(mark_of(&a).expect("a mark"), before);
        assert!(mark_of(&root).expect("a mark").ends_with(":d"));
        let link = root.join("link");
        std::os::unix::fs::symlink(&a, &link).expect("a link");
        assert!(mark_of(&link).expect("a mark").ends_with(":l"));
        assert!(mark_of(&root.join("missing")).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

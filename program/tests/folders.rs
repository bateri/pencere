//! A folder of this machine sent to the place of a folder the terminal made (specification §8.12):
//! the program walks it and says each entry, and a terminal of the test builds what it says on the
//! disk, as a terminal does.

// A test fails by panicking, and the helpers here are the test's.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pencere::{
    Conversation, EntryKind, FileError, FolderSent, LeftOutReason, Options, Said, ViewControl,
};

const WITHIN: Duration = Duration::from_secs(10);

/// The handle of the place of the folder, which the terminal of the test made.
const FOLDER: &str = "664de63fcac3e6e61bd577ba1ea4b4be";

/// A directory of the test's, empty, thrown away when it ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pencere-folders-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // What a test made unreadable is made readable again to be deleted.
        fn open_up(path: &Path) {
            let Ok(meta) = fs::symlink_metadata(path) else {
                return;
            };
            if meta.file_type().is_symlink() {
                return;
            }
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
            if meta.is_dir() {
                for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                    open_up(&entry.path());
                }
            }
        }
        open_up(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the terminal of the test does with what the program says: it builds the folder under `root`,
/// by the rules of §8.12 that matter here (a path is made under the folder and never through a
/// link), and answers.
struct Terminal {
    root: PathBuf,
    next: u32,
    /// The path of each place of a file, by handle.
    places: BTreeMap<String, PathBuf>,
    /// Entries the terminal refuses, by path, with the code.
    refuse: BTreeMap<String, &'static str>,
    /// A write whose path ends so is answered `space`.
    full: Option<&'static str>,
    /// What the program said, in order.
    said: Vec<String>,
    /// The program ended the folder with a `finish`, or gave it up.
    finished: Option<bool>,
}

impl Terminal {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            next: 1,
            places: BTreeMap::new(),
            refuse: BTreeMap::new(),
            full: None,
            said: Vec::new(),
            finished: None,
        }
    }

    fn handle(&mut self) -> String {
        self.next += 1;
        format!("{:032x}", u128::from(self.next))
    }

    /// Hears the program say one thing and answers it.
    fn hear(&mut self, said: Said) {
        match said {
            Said::Make(making) => {
                let path = making.path().to_owned();
                self.said.push(format!("make {:?} {path}", making.kind()));
                if let Some(code) = self.refuse.get(&path) {
                    return making.refused(code);
                }
                let at = self.root.join(&path);
                match making.kind() {
                    EntryKind::Folder => {
                        fs::create_dir_all(&at).expect("a folder");
                        making.made();
                    }
                    EntryKind::Link => {
                        let target = making.target().expect("a target").to_owned();
                        std::os::unix::fs::symlink(target, &at).expect("a link");
                        making.made();
                    }
                    EntryKind::File => {
                        let handle = self.handle();
                        self.places.insert(handle.clone(), at);
                        making.made_file(&handle);
                    }
                    _ => making.refused("kind"),
                }
            }
            Said::Write(writing) => {
                let Some(at) = self.places.get(writing.handle()).cloned() else {
                    return writing.refused("handle");
                };
                if self.full.is_some_and(|name| at.ends_with(name)) {
                    return writing.refused("space");
                }
                let mut options = fs::OpenOptions::new();
                options.create(true).append(true);
                use std::io::Write as _;
                options
                    .open(&at)
                    .and_then(|mut file| file.write_all(writing.bytes()))
                    .expect("bytes");
                writing.written();
            }
            Said::Finish(finishing) => {
                self.said.push(format!(
                    "finish {}{}",
                    if finishing.handle() == FOLDER {
                        "folder"
                    } else {
                        "file"
                    },
                    if finishing.cancel() { " cancel" } else { "" }
                ));
                if finishing.cancel() {
                    if let Some(at) = self.places.remove(finishing.handle()) {
                        let _ = fs::remove_file(at);
                    }
                    finishing.refused("cancelled");
                    return;
                }
                self.finished = Some(true);
                finishing.done();
            }
            other => panic!("something the test did not expect: {other:?}"),
        }
    }
}

/// Sends the folder `from` to a terminal that builds it under `to`, and says what came of it.
fn send(
    from: &Path,
    to: &Path,
    set_up: impl FnOnce(&mut Terminal),
    progress: impl FnMut(u64) -> bool + Send + 'static,
) -> (Result<FolderSent, FileError>, Terminal) {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let mut terminal = Terminal::new(to);
    set_up(&mut terminal);
    let from = from.to_owned();
    let walker: JoinHandle<Result<FolderSent, FileError>> =
        std::thread::spawn(move || control.send_folder(FOLDER, &from, progress));
    let until = Instant::now() + WITHIN;
    while !walker.is_finished() {
        assert!(Instant::now() < until, "the walk does not end");
        if let Some(said) = conversation.receive(Duration::from_millis(20)) {
            terminal.hear(said);
        }
    }
    // What the program said last, before the walk was over.
    while let Some(said) = conversation.try_receive() {
        terminal.hear(said);
    }
    (walker.join().expect("the walk does not panic"), terminal)
}

/// Every path under `root` with what it is: `file` and its bytes, `folder`, or `link` and its
/// target; sorted.
fn tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(dir).expect("a listing").flatten() {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let kind = fs::symlink_metadata(&path).unwrap().file_type();
            if kind.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                out.insert(rel, format!("link {}", target.display()));
            } else if kind.is_dir() {
                out.insert(rel, "folder".to_owned());
                walk(root, &path, out);
            } else {
                let bytes = fs::read(&path).unwrap();
                out.insert(rel, format!("file {}", String::from_utf8_lossy(&bytes)));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn expected(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(path, what)| ((*path).to_owned(), (*what).to_owned()))
        .collect()
}

/// A folder with files (one empty, one in a folder that starts with a dot), an empty folder, and
/// links of each kind: a relative one, an absolute one, a broken one, and one to a folder.
fn a_tree(at: &Path) {
    fs::create_dir_all(at.join("src/assets")).unwrap();
    fs::create_dir_all(at.join("empty")).unwrap();
    fs::create_dir_all(at.join(".git")).unwrap();
    fs::write(at.join("src/main.rs"), b"fn main() {}").unwrap();
    fs::write(at.join("src/assets/blank"), b"").unwrap();
    fs::write(at.join(".git/config"), b"[core]").unwrap();
    fs::write(at.join(".gitignore"), b"target").unwrap();
    std::os::unix::fs::symlink("main.rs", at.join("src/current")).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", at.join("absolute")).unwrap();
    std::os::unix::fs::symlink("nowhere/at/all", at.join("broken")).unwrap();
    std::os::unix::fs::symlink("src", at.join("to-a-folder")).unwrap();
}

const WHOLE: &[(&str, &str)] = &[
    (".git", "folder"),
    (".git/config", "file [core]"),
    (".gitignore", "file target"),
    ("absolute", "link /etc/hosts"),
    ("broken", "link nowhere/at/all"),
    ("empty", "folder"),
    ("src", "folder"),
    ("src/assets", "folder"),
    ("src/assets/blank", "file "),
    ("src/current", "link main.rs"),
    ("src/main.rs", "file fn main() {}"),
    ("to-a-folder", "link src"),
];

#[test]
fn a_tree_goes_entry_by_entry_and_lands_as_it_is_with_its_links_as_links() {
    let from = Scratch::new("whole-from");
    let to = Scratch::new("whole-to");
    a_tree(&from.0);
    let (sent, terminal) = send(&from.0, &to.0, |_| {}, |_| true);
    let sent = sent.expect("the folder is sent");
    assert_eq!(tree(&to.0), expected(WHOLE));
    assert_eq!(
        (sent.files, sent.folders, sent.links, sent.bytes),
        (4, 4, 4, 12 + 6 + 6)
    );
    assert!(sent.left_out.is_empty(), "{:?}", sent.left_out);
    // A folder is said before what is in it, and the folder is ended last.
    let position = |what: &str| {
        terminal
            .said
            .iter()
            .position(|said| said == what)
            .expect(what)
    };
    assert!(position("make Folder src") < position("make File src/main.rs"));
    assert!(position("make Folder src/assets") < position("make File src/assets/blank"));
    assert_eq!(
        terminal.said.last().map(String::as_str),
        Some("finish folder")
    );
    assert_eq!(terminal.finished, Some(true));
}

#[test]
fn a_file_that_cannot_be_read_a_name_the_terminal_does_not_take_and_what_is_not_a_file_are_left_out()
 {
    use std::os::unix::ffi::OsStrExt;
    let from = Scratch::new("leftout-from");
    let to = Scratch::new("leftout-to");
    a_tree(&from.0);
    fs::write(from.0.join("secret"), b"no").unwrap();
    fs::set_permissions(from.0.join("secret"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(from.0.join("secret")).is_ok() {
        // Whoever may read anything (root) has no file that cannot be read to leave out.
        return;
    }
    fs::create_dir(from.0.join("closed")).unwrap();
    fs::write(from.0.join("closed/inside"), b"x").unwrap();
    fs::set_permissions(from.0.join("closed"), fs::Permissions::from_mode(0o000)).unwrap();
    // Not UTF-8, a backslash, a control character: names the wire does not take.
    // (A disk that takes no such name, as macOS's does not, has none.)
    let not_utf8 = fs::write(from.0.join(std::ffi::OsStr::from_bytes(b"caf\xe9")), b"x").is_ok();
    fs::write(from.0.join("a\\b"), b"x").unwrap();
    fs::write(from.0.join("line\nbreak"), b"x").unwrap();
    // A pipe and a socket are no files.
    let pipe = std::ffi::CString::new(from.0.join("pipe").to_str().unwrap()).unwrap();
    // SAFETY: mkfifo is given a path that is a C string.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let _socket = std::os::unix::net::UnixListener::bind(from.0.join("socket")).unwrap();
    let (sent, terminal) = send(&from.0, &to.0, |_| {}, |_| true);
    let sent = sent.expect("the rest of the folder is sent");
    // The rest of the folder lands, and nothing of what was left out (no part of a file either).
    let mut landed = expected(WHOLE);
    landed.insert("closed".to_owned(), "folder".to_owned());
    assert_eq!(tree(&to.0), landed);
    let mut left: Vec<(String, String)> = sent
        .left_out
        .iter()
        .map(|left| (left.path.clone(), left.reason.code().to_owned()))
        .collect();
    left.sort();
    let mut want = vec![
        ("a\\b", "name"),
        ("closed", "unreadable"),
        ("line\nbreak", "name"),
        ("pipe", "special"),
        ("secret", "unreadable"),
        ("socket", "special"),
    ];
    if not_utf8 {
        want.push(("caf\u{fffd}", "name"));
    }
    want.sort_unstable();
    let want: Vec<(String, String)> = want
        .into_iter()
        .map(|(path, code)| (path.to_owned(), code.to_owned()))
        .collect();
    assert_eq!(left, want);
    // No place was asked for a file that could not be opened.
    assert!(
        !terminal.said.iter().any(|said| said.contains("secret")),
        "{:?}",
        terminal.said
    );
    assert_eq!(terminal.finished, Some(true));
}

#[test]
fn an_entry_the_terminal_refuses_is_left_out_with_its_code_and_a_refused_folder_is_not_walked() {
    let from = Scratch::new("refused-from");
    let to = Scratch::new("refused-to");
    a_tree(&from.0);
    let (sent, terminal) = send(
        &from.0,
        &to.0,
        |terminal| {
            terminal.refuse.insert("src".to_owned(), "exists");
            terminal.refuse.insert(".gitignore".to_owned(), "io");
            terminal.refuse.insert("absolute".to_owned(), "kind");
        },
        |_| true,
    );
    let sent = sent.expect("the rest of the folder is sent");
    let mut left: Vec<(String, String)> = sent
        .left_out
        .iter()
        .map(|left| (left.path.clone(), left.reason.code().to_owned()))
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            (".gitignore".to_owned(), "io".to_owned()),
            ("absolute".to_owned(), "kind".to_owned()),
            ("src".to_owned(), "exists".to_owned()),
        ]
    );
    assert!(
        !terminal.said.iter().any(|said| said.contains("src/")),
        "a folder the terminal refused is not walked: {:?}",
        terminal.said
    );
    let landed = tree(&to.0);
    assert!(landed.contains_key(".git/config") && landed.contains_key("broken"));
    assert!(!landed.contains_key("src/main.rs") && !landed.contains_key(".gitignore"));
}

#[test]
fn a_folder_that_has_no_room_stops_the_walk_and_the_folder_is_given_up() {
    let from = Scratch::new("space-from");
    let to = Scratch::new("space-to");
    a_tree(&from.0);
    let (sent, terminal) = send(
        &from.0,
        &to.0,
        |terminal| terminal.full = Some("main.rs"),
        |_| true,
    );
    assert!(
        matches!(&sent, Err(FileError::Refused(code)) if code == "space"),
        "{sent:?}"
    );
    // The folder is given up, not ended.
    assert_eq!(
        terminal.said.last().map(String::as_str),
        Some("finish folder cancel")
    );
    assert_eq!(terminal.finished, None);
}

#[test]
fn a_progress_that_says_stop_gives_the_folder_up_between_files() {
    let from = Scratch::new("stop-from");
    let to = Scratch::new("stop-to");
    a_tree(&from.0);
    let (sent, terminal) = send(&from.0, &to.0, |_| {}, |bytes| bytes == 0);
    assert!(matches!(sent, Err(FileError::Ended)), "{sent:?}");
    assert_eq!(
        terminal.said.last().map(String::as_str),
        Some("finish folder cancel")
    );
    assert_eq!(terminal.finished, None);
    assert!(
        terminal
            .said
            .iter()
            .filter(|said| said.starts_with("make File"))
            .count()
            == 1,
        "{:?}",
        terminal.said
    );
}

#[test]
fn a_progress_that_says_stop_is_heard_where_only_folders_and_links_are_made() {
    // A tree of folders and links has no file whose pieces ask: the giving up is heard before each entry
    // and before the folder is ended, or the folder lands whole after the person gave it up.
    let from = Scratch::new("stop-entries-from");
    let to = Scratch::new("stop-entries-to");
    fs::create_dir_all(from.0.join("a/b")).unwrap();
    std::os::unix::fs::symlink("a", from.0.join("link")).unwrap();
    let (sent, terminal) = send(&from.0, &to.0, |_| {}, |_| false);
    assert!(matches!(sent, Err(FileError::Ended)), "{sent:?}");
    assert_eq!(
        terminal.said,
        vec!["finish folder cancel".to_owned()],
        "nothing is made for a folder that was given up before it began: {:?}",
        terminal.said
    );
    assert_eq!(terminal.finished, None);

    // Every entry was let be made, and the answer comes at the end: it is asked there too.
    let to = Scratch::new("stop-end-to");
    let mut asked = 0;
    let (sent, terminal) = send(
        &from.0,
        &to.0,
        |_| {},
        move |_| {
            asked += 1;
            asked <= 3
        },
    );
    assert!(matches!(sent, Err(FileError::Ended)), "{sent:?}");
    assert_eq!(
        terminal.said.last().map(String::as_str),
        Some("finish folder cancel")
    );
    assert_eq!(terminal.finished, None);
}

#[test]
fn what_is_not_a_folder_is_not_sent_as_one_and_nothing_is_asked_of_the_terminal() {
    let from = Scratch::new("notfolder-from");
    let to = Scratch::new("notfolder-to");
    a_tree(&from.0);
    for what in ["src/main.rs", "to-a-folder", "nowhere"] {
        let (sent, terminal) = send_without_a_walk(&from.0.join(what), &to.0);
        assert!(matches!(sent, Err(FileError::Io(_))), "{what}: {sent:?}");
        assert!(terminal.is_empty(), "{what}: {terminal:?}");
    }
}

/// `send_folder` of something that is no folder: it fails before it says anything.
fn send_without_a_walk(from: &Path, _to: &Path) -> (Result<FolderSent, FileError>, Vec<String>) {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let result = control.send_folder(FOLDER, from, |_| true);
    let said = std::iter::from_fn(|| conversation.try_receive())
        .map(|said| format!("{said:?}"))
        .collect();
    (result, said)
}

#[test]
fn a_reason_is_a_word_a_program_says() {
    assert_eq!(LeftOutReason::Unreadable.code(), "unreadable");
    assert_eq!(LeftOutReason::Special.code(), "special");
    assert_eq!(LeftOutReason::Name.code(), "name");
    assert_eq!(LeftOutReason::Refused("link".to_owned()).code(), "link");
}

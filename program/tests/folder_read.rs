//! A folder the person gave, received by the program (specification §8.14): the terminal of the test
//! lists a tree on the disk a page at a time and opens its files by handle, and the program builds it
//! beside the place it is to have, and names it last.

// A test fails by panicking, and the helpers here are the test's.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pencere::{
    Conversation, EntryKind, FileError, FolderProgress, FolderReceived, LeftOutReason, Options,
    Said, ViewControl,
};

const WITHIN: Duration = Duration::from_secs(10);

/// The handle of the folder the person gave, which the terminal of the test made.
const FOLDER: &str = "664de63fcac3e6e61bd577ba1ea4b4be";

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pencere-folder-read-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a directory");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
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

/// One thing a terminal of the test lists: a path, what it is, and (a file's) the bytes it has.
#[derive(Clone)]
struct Item {
    path: String,
    kind: EntryKind,
    size: Option<u64>,
    target: Option<String>,
}

/// What the terminal of the test does with what the program says: it lists the entries it was given,
/// `page` at a time, opens a file by handle from `source`, and reads it.
struct Terminal {
    source: PathBuf,
    entries: Vec<Item>,
    page: usize,
    at: usize,
    /// What it says is left out, with the last page.
    left: Vec<(String, String)>,
    /// Files it opens with this code instead, by path.
    refuse: BTreeMap<String, &'static str>,
    next: u32,
    opened: BTreeMap<String, PathBuf>,
    /// What the program said, in order.
    said: Vec<String>,
    forgotten: Vec<String>,
}

impl Terminal {
    /// A terminal that lists the tree at `source` in the order of its paths (a folder before what is
    /// in it).
    fn over(source: &Path) -> Self {
        let mut entries = Vec::new();
        fn walk(root: &Path, dir: &Path, out: &mut Vec<Item>) {
            let mut names: Vec<_> = fs::read_dir(dir).expect("a listing").flatten().collect();
            names.sort_by_key(fs::DirEntry::file_name);
            for entry in names {
                let path = entry.path();
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let kind = fs::symlink_metadata(&path).unwrap().file_type();
                if kind.is_symlink() {
                    out.push(Item {
                        path: rel,
                        kind: EntryKind::Link,
                        size: None,
                        target: Some(fs::read_link(&path).unwrap().to_string_lossy().into_owned()),
                    });
                } else if kind.is_dir() {
                    out.push(Item {
                        path: rel,
                        kind: EntryKind::Folder,
                        size: None,
                        target: None,
                    });
                    walk(root, &path, out);
                } else {
                    out.push(Item {
                        path: rel,
                        kind: EntryKind::File,
                        size: Some(fs::metadata(&path).unwrap().len()),
                        target: None,
                    });
                }
            }
        }
        walk(source, source, &mut entries);
        Self {
            source: source.to_owned(),
            entries,
            page: 3,
            at: 0,
            left: Vec::new(),
            refuse: BTreeMap::new(),
            next: 1,
            opened: BTreeMap::new(),
            said: Vec::new(),
            forgotten: Vec::new(),
        }
    }

    fn hear(&mut self, said: Said) {
        match said {
            Said::List(listing) => {
                self.said.push("list".to_owned());
                assert_eq!(listing.folder(), FOLDER);
                let rest = &self.entries[self.at..];
                let page = &rest[..rest.len().min(self.page)];
                self.at += page.len();
                let end = self.at >= self.entries.len();
                let told: Vec<(&str, EntryKind, Option<u64>, Option<&str>)> = page
                    .iter()
                    .map(|item| {
                        (
                            item.path.as_str(),
                            item.kind,
                            item.size,
                            item.target.as_deref(),
                        )
                    })
                    .collect();
                let left: Vec<(&str, &str)> = if end {
                    self.left
                        .iter()
                        .map(|(path, why)| (path.as_str(), why.as_str()))
                        .collect()
                } else {
                    Vec::new()
                };
                listing.page(&told, end, &left);
            }
            Said::OpenFile(opening) => {
                let path = opening.path().to_owned();
                self.said.push(format!("open {path}"));
                if let Some(code) = self.refuse.get(&path) {
                    return opening.refused(code);
                }
                let at = self.source.join(&path);
                let Ok(meta) = fs::metadata(&at) else {
                    return opening.refused("gone");
                };
                self.next += 1;
                let handle = format!("{:032x}", u128::from(self.next));
                self.opened.insert(handle.clone(), at);
                opening.opened(&handle, Some(meta.len()));
            }
            Said::Read(reading) => {
                let Some(at) = self.opened.get(reading.handle()) else {
                    return reading.refused("handle");
                };
                let Ok(mut file) = fs::File::open(at) else {
                    return reading.refused("io");
                };
                std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(reading.offset()))
                    .expect("a place");
                let mut bytes = Vec::new();
                file.take(reading.length()).read_to_end(&mut bytes).unwrap();
                reading.bytes(bytes);
            }
            Said::Forgot(handle) => {
                self.said.push("forget".to_owned());
                self.opened.remove(&handle);
                self.forgotten.push(handle);
            }
            other => panic!("something the test did not expect: {other:?}"),
        }
    }
}

type Outcome = (
    Result<FolderReceived, FileError>,
    Terminal,
    Vec<FolderProgress>,
);

/// Receives the folder the terminal lists into `to`, from `given` if the program is told a path.
fn receive(
    terminal: Terminal,
    to: &Path,
    given: Option<&Path>,
    mut keep_going: impl FnMut(&FolderProgress) -> bool + Send + 'static,
) -> Outcome {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let mut terminal = terminal;
    let to = to.to_owned();
    let given = given.map(Path::to_owned);
    let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = told.clone();
    let receiver: JoinHandle<Result<FolderReceived, FileError>> = std::thread::spawn(move || {
        control.receive_folder(FOLDER, &to, given.as_deref(), |progress| {
            heard.lock().unwrap().push(*progress);
            keep_going(progress)
        })
    });
    let until = Instant::now() + WITHIN;
    while !receiver.is_finished() {
        assert!(Instant::now() < until, "the receiving does not end");
        if let Some(said) = conversation.receive(Duration::from_millis(20)) {
            terminal.hear(said);
        }
    }
    while let Some(said) = conversation.try_receive() {
        terminal.hear(said);
    }
    let progress = told.lock().unwrap().clone();
    (receiver.join().expect("no panic"), terminal, progress)
}

/// Every path under `root` with what it is.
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
                out.insert(
                    rel,
                    format!("link {}", fs::read_link(&path).unwrap().display()),
                );
            } else if kind.is_dir() {
                out.insert(rel, "folder".to_owned());
                walk(root, &path, out);
            } else {
                out.insert(
                    rel,
                    format!(
                        "file {}",
                        String::from_utf8_lossy(&fs::read(&path).unwrap())
                    ),
                );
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

/// Nothing beside `to` is left: no hidden part of a folder or of a file.
fn nothing_left_beside(to: &Path) {
    let parent = to.parent().unwrap();
    let left: Vec<_> = fs::read_dir(parent)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("pencere-part"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_folder_listed_a_page_at_a_time_lands_as_it_is_and_every_file_opened_is_let_go_of() {
    let source = Scratch::new("whole-source");
    let place = Scratch::new("whole-place");
    a_tree(&source.0);
    let to = place.0.join("project");
    let (got, terminal, progress) = receive(Terminal::over(&source.0), &to, None, |_| true);
    let got = got.expect("the folder comes");
    assert_eq!(tree(&to), expected(WHOLE));
    assert_eq!(
        (got.files, got.folders, got.links, got.bytes),
        (4, 4, 4, 12 + 6 + 6)
    );
    assert!(got.left_out.is_empty(), "{:?}", got.left_out);
    nothing_left_beside(&to);
    // Four pages of three, and the end said by the last (12 entries): five asks at most, and each of the
    // four files was opened and let go of.
    assert_eq!(terminal.said.iter().filter(|s| *s == "list").count(), 4);
    assert_eq!(terminal.said.iter().filter(|s| *s == "forget").count(), 4);
    assert_eq!(terminal.forgotten.len(), 4);
    assert!(terminal.opened.is_empty(), "nothing is left open");
    // The person is told how far it has come, and at the end all the files are listed.
    let last = progress.last().expect("progress");
    assert_eq!((last.files, last.bytes), (4, 24));
    assert!(last.listed_all && last.listed_files == 4);
}

#[test]
fn what_the_terminal_lists_that_breaks_the_rule_or_lies_beneath_a_link_is_left_out_and_never_written()
 {
    let source = Scratch::new("rule-source");
    let place = Scratch::new("rule-place");
    fs::write(source.0.join("fine"), b"fine").unwrap();
    let mut terminal = Terminal::over(&source.0);
    let item = |path: &str, kind: EntryKind, target: Option<&str>| Item {
        path: path.to_owned(),
        kind,
        size: Some(1),
        target: target.map(str::to_owned),
    };
    terminal.entries.splice(
        0..0,
        [
            item("../escape", EntryKind::File, None),
            item("/abs", EntryKind::File, None),
            item("a//b", EntryKind::File, None),
            item("hop", EntryKind::Link, Some("/tmp")),
            // A file and a folder beneath a link the program made: nothing is made through it.
            item("hop/through", EntryKind::File, None),
            item("hop/deeper/still", EntryKind::Folder, None),
        ],
    );
    terminal.page = 100;
    let to = place.0.join("rule");
    let (got, terminal, _) = receive(terminal, &to, None, |_| true);
    let got = got.expect("the rest comes");
    let landed = tree(&to);
    assert_eq!(
        landed,
        expected(&[("fine", "file fine"), ("hop", "link /tmp")])
    );
    assert!(!place.0.join("escape").exists() && !Path::new("/tmp/through").exists());
    let mut left: Vec<_> = got
        .left_out
        .iter()
        .map(|left| (left.path.as_str(), left.reason.code()))
        .collect();
    left.sort_unstable();
    assert_eq!(
        left,
        [
            ("../escape", "name"),
            ("/abs", "name"),
            ("a//b", "name"),
            ("hop/deeper/still", "link"),
            ("hop/through", "link"),
        ]
    );
    assert!(!terminal.said.iter().any(|said| said.contains("through")));
    nothing_left_beside(&to);
}

#[test]
fn a_file_the_terminal_cannot_open_and_what_it_says_it_left_out_are_left_out_and_the_rest_lands() {
    let source = Scratch::new("left-source");
    let place = Scratch::new("left-place");
    a_tree(&source.0);
    let mut terminal = Terminal::over(&source.0);
    terminal.refuse.insert("src/main.rs".to_owned(), "gone");
    terminal.refuse.insert(".gitignore".to_owned(), "io");
    terminal
        .left
        .push(("secret".to_owned(), "unreadable".to_owned()));
    terminal
        .left
        .push(("sock".to_owned(), "special".to_owned()));
    let to = place.0.join("left");
    let (got, _, _) = receive(terminal, &to, None, |_| true);
    let got = got.expect("the rest comes");
    let mut left: Vec<_> = got
        .left_out
        .iter()
        .map(|left| (left.path.clone(), left.reason.code().to_owned()))
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            (".gitignore".to_owned(), "io".to_owned()),
            ("secret".to_owned(), "unreadable".to_owned()),
            ("sock".to_owned(), "special".to_owned()),
            ("src/main.rs".to_owned(), "gone".to_owned()),
        ]
    );
    let landed = tree(&to);
    assert!(landed.contains_key(".git/config") && landed.contains_key("src/assets/blank"));
    assert!(!landed.contains_key("src/main.rs") && !landed.contains_key(".gitignore"));
    assert!(matches!(
        got.left_out
            .iter()
            .find(|l| l.path == "secret")
            .map(|l| &l.reason),
        Some(LeftOutReason::Unreadable)
    ));
    nothing_left_beside(&to);
}

#[test]
fn a_folder_whose_walk_was_given_up_is_not_walked_again_by_its_handle() {
    let source = Scratch::new("again-source");
    let place = Scratch::new("again-place");
    a_tree(&source.0);
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let mut terminal = Terminal::over(&source.0);
    let (first_to, second_to) = (place.0.join("first"), place.0.join("second"));
    let receiver = std::thread::spawn(move || {
        let mut calls = 0;
        let first = control.receive_folder(FOLDER, &first_to, None, |_| {
            calls += 1;
            calls < 6
        });
        let second = control.receive_folder(FOLDER, &second_to, None, |_| true);
        (first, second)
    });
    let until = Instant::now() + WITHIN;
    while !receiver.is_finished() {
        assert!(Instant::now() < until, "the receiving does not end");
        if let Some(said) = conversation.receive(Duration::from_millis(20)) {
            terminal.hear(said);
        }
    }
    let (first, second) = receiver.join().expect("no panic");
    assert!(matches!(first, Err(FileError::Ended)), "{first:?}");
    // The terminal's listing goes on from where it was: a tree from the rest of it would be a tree
    // with its first pages missing, so the second is refused and nothing is made.
    assert!(
        matches!(&second, Err(FileError::Refused(code)) if code == "handle"),
        "{second:?}"
    );
    assert!(!place.0.join("second").exists());
    nothing_left_beside(&place.0.join("second"));
}

#[test]
fn a_name_that_is_taken_in_the_tree_or_too_long_for_its_part_is_left_out_and_the_rest_lands() {
    let source = Scratch::new("taken-source");
    let place = Scratch::new("taken-place");
    fs::write(source.0.join("fine"), b"first").unwrap();
    let long = "n".repeat(250);
    fs::write(source.0.join(&long), b"long").unwrap();
    let mut terminal = Terminal::over(&source.0);
    // Two entries a file system takes for one (`Makefile` and `makefile` on a Mac) are shown by one
    // that is listed twice: the second is not written over the first.
    let again = Item {
        path: "fine".to_owned(),
        kind: EntryKind::File,
        size: Some(5),
        target: None,
    };
    terminal.entries.push(again);
    terminal.page = 100;
    let to = place.0.join("taken");
    let (got, _, _) = receive(terminal, &to, None, |_| true);
    let got = got.expect("the rest comes");
    assert_eq!(tree(&to), expected(&[("fine", "file first")]));
    let mut left: Vec<_> = got
        .left_out
        .iter()
        .map(|left| (left.path.clone(), left.reason.code().to_owned()))
        .collect();
    left.sort_unstable();
    assert_eq!(
        left,
        [
            ("fine".to_owned(), "exists".to_owned()),
            (long, "name".to_owned()),
        ]
    );
    nothing_left_beside(&to);
}

#[test]
fn a_folder_given_up_leaves_nothing_and_a_name_that_is_taken_is_not_written_over() {
    let source = Scratch::new("stop-source");
    let place = Scratch::new("stop-place");
    a_tree(&source.0);
    let to = place.0.join("stopped");
    let mut calls = 0;
    let (got, terminal, _) = receive(Terminal::over(&source.0), &to, None, move |_| {
        calls += 1;
        calls < 6
    });
    assert!(matches!(got, Err(FileError::Ended)), "{got:?}");
    assert!(!to.exists());
    nothing_left_beside(&to);
    assert!(terminal.opened.is_empty(), "what was opened is let go of");

    // A name that is taken: nothing is asked of the terminal, nothing is written.
    fs::create_dir(place.0.join("taken")).unwrap();
    fs::write(place.0.join("taken/mine"), b"mine").unwrap();
    let (got, terminal, _) = receive(
        Terminal::over(&source.0),
        &place.0.join("taken"),
        None,
        |_| true,
    );
    assert!(
        matches!(&got, Err(FileError::Io(why)) if why.kind() == std::io::ErrorKind::AlreadyExists),
        "{got:?}"
    );
    assert!(terminal.said.is_empty(), "{:?}", terminal.said);
    assert_eq!(
        tree(&place.0.join("taken")),
        expected(&[("mine", "file mine")])
    );
    nothing_left_beside(&place.0.join("taken"));
}

#[test]
fn the_tree_at_the_path_the_view_was_handed_is_copied_where_the_program_may_read_it() {
    let source = Scratch::new("path-source");
    let place = Scratch::new("path-place");
    a_tree(&source.0);
    fs::write(source.0.join("secret"), b"no").unwrap();
    fs::set_permissions(source.0.join("secret"), fs::Permissions::from_mode(0o000)).unwrap();
    let readable = fs::File::open(source.0.join("secret")).is_ok();
    let to = place.0.join("copy");
    let (got, terminal, _) = receive(Terminal::over(&source.0), &to, Some(&source.0), |_| true);
    let got = got.expect("the folder is copied");
    let mut whole = expected(WHOLE);
    if readable {
        whole.insert("secret".to_owned(), "file no".to_owned());
    }
    assert_eq!(tree(&to), whole);
    // Not a byte of it crossed the terminal.
    assert!(terminal.said.is_empty(), "{:?}", terminal.said);
    if !readable {
        assert_eq!(
            got.left_out
                .iter()
                .map(|l| (l.path.as_str(), l.reason.code()))
                .collect::<Vec<_>>(),
            [("secret", "unreadable")]
        );
    }
    nothing_left_beside(&to);
    // A path that is no folder is not the folder: the terminal's listing is used.
    let to = place.0.join("listed");
    let (got, terminal, _) = receive(
        Terminal::over(&source.0),
        &to,
        Some(&source.0.join("src/main.rs")),
        |_| true,
    );
    got.expect("the folder comes by the terminal");
    assert!(terminal.said.iter().any(|s| s == "list"));
}

#[test]
fn what_the_program_could_not_send_goes_to_the_terminal_with_the_finish() {
    // The folder written to a terminal that was told what was left out of it (§8.12).
    let source = Scratch::new("finish-source");
    fs::write(source.0.join("ok"), b"ok").unwrap();
    fs::write(source.0.join("secret"), b"no").unwrap();
    fs::set_permissions(source.0.join("secret"), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(source.0.join("secret")).is_ok() {
        return;
    }
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let from = source.0.clone();
    let walker = std::thread::spawn(move || control.send_folder(FOLDER, &from, |_| true));
    let until = Instant::now() + WITHIN;
    let mut told = None;
    let mut places = BTreeMap::new();
    while !walker.is_finished() {
        assert!(Instant::now() < until, "the walk does not end");
        match conversation.receive(Duration::from_millis(20)) {
            Some(Said::Make(making)) => {
                let handle = format!("{:032x}", places.len() + 2);
                places.insert(handle.clone(), making.path().to_owned());
                making.made_file(&handle);
            }
            Some(Said::Write(writing)) => writing.written(),
            Some(Said::Finish(finishing)) => {
                if !finishing.cancel() && finishing.handle() == FOLDER {
                    told = Some(finishing.left_out().to_vec());
                }
                finishing.done();
            }
            Some(other) => panic!("{other:?}"),
            None => {}
        }
    }
    walker.join().unwrap().expect("sent");
    assert_eq!(
        told,
        Some(vec![("secret".to_owned(), "unreadable".to_owned())])
    );
}

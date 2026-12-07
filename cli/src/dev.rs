//! `pencere dev`: the app in a directory, run in this pane, and run again when its files change.
//! What is looked at is the app's own files (`src/` of a directory with the layout, the page's
//! build directory when `--web` names one), and no leavings of its tools.
//!
//! A change to a script starts the program again; a change to the page or to what is in `assets/`
//! shows the view again without ending the program (the terminal is asked to close the view and
//! open the new one; one that cannot is handled as a change to a script). The program's `print` and
//! errors go to a log file, because the terminal is under the view.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::files::{Files, Project};
use crate::leaving;
use crate::runtime::{Config, Exit, Reloaded, Remote, Runner};

/// How often the files are looked at.
const EVERY: Duration = Duration::from_millis(250);

/// What a change to a file is to the app that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A script: the program is run again.
    Program(String),
    /// A page, a picture, a file of a web page: the view is shown again.
    View(String),
}

/// What changed in a file at `path`, when `pages` are the scripts that are pages of the view. The
/// scripts in `view/` are the page's to `require`, as the pages are: a change to one shows the view
/// again.
pub fn classify(path: &str, pages: &[String]) -> Change {
    let of_the_view = pages.iter().any(|page| page == path) || path.starts_with("view/");
    if (path.ends_with(".lua") || path.ends_with(".luau")) && !of_the_view {
        Change::Program(path.to_owned())
    } else {
        Change::View(path.to_owned())
    }
}

/// The files of a directory and when each last changed.
pub type Stamps = BTreeMap<String, (SystemTime, u64)>;

fn stamps(files: &Files) -> Stamps {
    let mut stamps = BTreeMap::new();
    for path in files.paths().unwrap_or_default() {
        if let Some(disk) = files.on_disk(&path)
            && let Ok(meta) = std::fs::metadata(disk)
        {
            stamps.insert(
                path,
                (
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                ),
            );
        }
    }
    stamps
}

/// The files that are different between two looks at a directory: changed, new, or gone.
pub fn changed(before: &Stamps, after: &Stamps) -> Vec<String> {
    let mut found = Vec::new();
    for (path, stamp) in after {
        if before.get(path) != Some(stamp) {
            found.push(path.clone());
        }
    }
    for path in before.keys() {
        if !after.contains_key(path) {
            found.push(path.clone());
        }
    }
    found
}

/// What is told of the files that change: a file that changed is told once the files hold still for
/// a look, not at the look that found them changing. A save is a truncation and a write, and a
/// look can come between them: it finds a file that is empty and, a look later, one that is
/// whole, and told at once that would be two changes (the view shown again twice, or the app run
/// again on a script that was half written).
pub struct Settling {
    told: Stamps,
    last: Stamps,
}

impl Settling {
    /// What the files are at the start: nothing is told of it.
    pub fn new(first: Stamps) -> Self {
        Self {
            told: first.clone(),
            last: first,
        }
    }

    /// Looks at the files as they are now; the files that differ from what was told before, if
    /// they are as they were at the look before this one.
    pub fn look(&mut self, now: Stamps) -> Vec<String> {
        let still = now == self.last;
        self.last = now;
        if !still {
            return Vec::new();
        }
        let found = changed(&self.told, &self.last);
        if !found.is_empty() {
            self.told.clone_from(&self.last);
        }
        found
    }
}

/// Looks at the directory until `stop`, and tells which files change.
fn watch(project: Arc<Project>, tell: Sender<String>, stop: Arc<AtomicBool>) {
    watch_by(|| stamps(&project.files()), EVERY, &tell, &stop);
}

/// Looks at the files with `look` every `every` until `stop`, and tells which change (see
/// [`Settling`]).
pub fn watch_by(
    mut look: impl FnMut() -> Stamps,
    every: Duration,
    tell: &Sender<String>,
    stop: &AtomicBool,
) {
    let mut settling = Settling::new(look());
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(every);
        for path in settling.look(look()) {
            if tell.send(path).is_err() {
                return;
            }
        }
    }
}

/// Follows the changes while one run of the app goes on: reloads the view, or ends the run.
fn follow(
    changes: Arc<Mutex<Receiver<String>>>,
    remote: Remote,
    project: Arc<Project>,
    log: PathBuf,
    over: Arc<AtomicBool>,
) {
    while !over.load(Ordering::SeqCst) {
        let received = match changes.lock() {
            Ok(changes) => changes.recv_timeout(Duration::from_millis(100)),
            Err(_) => return,
        };
        let first = match received {
            Ok(path) => path,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // A save is often two or three writes.
        std::thread::sleep(Duration::from_millis(120));
        let mut paths = vec![first];
        if let Ok(changes) = changes.lock() {
            paths.extend(changes.try_iter());
        }
        let pages = remote.pages(&project.files());
        let program_changed = paths
            .iter()
            .any(|path| matches!(classify(path, &pages), Change::Program(_)));
        if program_changed {
            remote.restart();
            return;
        }
        match remote.reload_view(&project.files()) {
            Reloaded::Yes | Reloaded::NoView => {}
            Reloaded::Unsupported => {
                // The terminal cannot close a view for the program: the program is run again.
                remote.restart();
                return;
            }
            Reloaded::Failed(why) => {
                append(
                    &log,
                    &format!("pencere dev: the view could not be shown again: {why}"),
                );
            }
        }
    }
}

pub fn append(log: &Path, line: &str) {
    use std::io::Write as _;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        let _ = writeln!(file, "{line}");
    }
}

pub fn command(args: &[String]) -> ExitCode {
    let mut dir = None;
    let mut web = None;
    let mut name = None;
    let mut log = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--log" => match args.next() {
                Some(file) => log = Some(PathBuf::from(file)),
                None => return crate::usage("--log needs the file to write to"),
            },
            "--web" => match args.next() {
                Some(directory) => web = Some(PathBuf::from(directory)),
                None => return crate::usage("--web needs the directory the page is built into"),
            },
            "--name" => match args.next() {
                Some(value) => name = Some(value.clone()),
                None => return crate::usage("--name needs a name"),
            },
            other if other.starts_with('-') => {
                return crate::usage(format!("{other:?} is not an option of `dev`"));
            }
            other if dir.is_none() => dir = Some(PathBuf::from(other)),
            other => return crate::usage(format!("{other:?}: one directory is enough")),
        }
    }
    let root = dir.unwrap_or_else(|| PathBuf::from("."));
    // A program in Rust: Cargo builds it, and the `pencere` library shows its view again.
    if crate::dev_cargo::is_project(&root) {
        if web.is_some() {
            return crate::usage("--web is for a Lua app; a Rust program's view is in src/view/");
        }
        return crate::dev_cargo::command(&root, name, log);
    }
    let project = match Project::find(&root, web.as_deref()) {
        Ok(project) => Arc::new(project),
        Err(why) => {
            eprintln!("pencere: {why}");
            return ExitCode::from(1);
        }
    };
    let name = match name {
        Some(name) => name,
        None => match project.name() {
            Ok(name) => name,
            Err(why) => {
                eprintln!("pencere: {why}");
                return ExitCode::from(1);
            }
        },
    };
    // The editor's types of the library are the ones of this runner, whichever wrote them before.
    if let Err(why) = crate::types_cmd::write_into(project.root()) {
        eprintln!("pencere: .pencere/types: {why}");
    }
    let log = log.unwrap_or_else(|| root.join(".pencere/log"));
    if let Some(parent) = log.parent()
        && let Err(why) = std::fs::create_dir_all(parent)
    {
        eprintln!("pencere: {}: {why}", parent.display());
        return ExitCode::from(1);
    }
    eprintln!(
        "pencere dev: {name}; print and errors go to {} (a change to a file runs the app again)",
        log.display()
    );
    let (tell, changed) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let (project, stop) = (Arc::clone(&project), Arc::clone(&stop));
        std::thread::spawn(move || watch(project, tell, stop));
    }
    let changed = Arc::new(Mutex::new(changed));
    let status = loop {
        let config = Config::process(
            project.files(),
            name.clone(),
            Vec::<String>::new(),
            Some(log.clone()),
        );
        let runner = match Runner::new(config) {
            Ok(runner) => runner,
            Err(why) => {
                eprintln!("pencere: {why}");
                break 1;
            }
        };
        let remote = runner.remote();
        let over = Arc::new(AtomicBool::new(false));
        let following = {
            let (changed, project, log, over) = (
                Arc::clone(&changed),
                Arc::clone(&project),
                log.clone(),
                Arc::clone(&over),
            );
            std::thread::spawn(move || follow(changed, remote, project, log, over))
        };
        let exit = runner.run();
        over.store(true, Ordering::SeqCst);
        let _ = following.join();
        match exit {
            Exit::Restart => {
                eprintln!("pencere dev: a file changed; running {name} again");
            }
            Exit::Done(status) if status == 130 || status == 143 => break status,
            Exit::Done(status) => {
                if let Ok(changed) = changed.lock()
                    && leaving::wait_for_change(&changed, || {
                        eprintln!(
                            "pencere dev: {name} finished (status {status}); waiting for a change, ⌃C to leave"
                        );
                    })
                    .is_none()
                {
                    break status;
                }
            }
            Exit::Failed(why) => {
                if let Ok(changed) = changed.lock()
                    && leaving::wait_for_change(&changed, || {
                        eprintln!(
                            "pencere dev: {why}\npencere dev: waiting for a change, ⌃C to leave"
                        );
                    })
                    .is_none()
                {
                    break 1;
                }
            }
        }
    };
    stop.store(true, Ordering::SeqCst);
    leaving::ending(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(n: u64) -> (SystemTime, u64) {
        (SystemTime::UNIX_EPOCH + Duration::from_secs(n), n)
    }

    #[test]
    fn a_script_runs_the_program_again_and_the_page_and_the_files_of_the_view_show_it_again() {
        let before: Stamps = [
            ("app.lua".to_owned(), stamp(1)),
            ("page.lua".to_owned(), stamp(1)),
            ("assets/a.svg".to_owned(), stamp(1)),
            ("web/app.js".to_owned(), stamp(1)),
            ("lib/x.lua".to_owned(), stamp(1)),
        ]
        .into();
        let mut after = before.clone();
        assert!(changed(&before, &after).is_empty());
        after.insert("app.lua".to_owned(), stamp(2));
        after.insert("page.lua".to_owned(), stamp(2));
        after.remove("assets/a.svg");
        after.insert("web/app.js".to_owned(), stamp(2));
        after.insert("lib/new.lua".to_owned(), stamp(2));
        let pages = ["page.lua".to_owned()];
        let found: Vec<Change> = changed(&before, &after)
            .iter()
            .map(|path| classify(path, &pages))
            .collect();
        assert!(found.contains(&Change::Program("app.lua".into())));
        assert!(found.contains(&Change::Program("lib/new.lua".into())));
        assert!(found.contains(&Change::View("page.lua".into())));
        assert!(found.contains(&Change::View("assets/a.svg".into())));
        assert!(found.contains(&Change::View("web/app.js".into())));
        // A view that is only a web page has no script that is its page.
        assert_eq!(
            classify("page.lua", &[]),
            Change::Program("page.lua".into())
        );
        // The page of an app with the layout is in `view/`.
        let pages = ["view/page.lua".to_owned()];
        assert_eq!(
            classify("view/page.lua", &pages),
            Change::View("view/page.lua".into())
        );
        assert_eq!(
            classify("api/files.lua", &pages),
            Change::Program("api/files.lua".into())
        );
        assert_eq!(
            classify("app.luau", &pages),
            Change::Program("app.luau".into())
        );
        // What the page requires is in `view/` too, and is the page's.
        assert_eq!(
            classify("view/screens/logs.lua", &pages),
            Change::View("view/screens/logs.lua".into())
        );
        assert_eq!(
            classify("view/parts/init.luau", &pages),
            Change::View("view/parts/init.luau".into())
        );
    }

    #[test]
    fn a_save_seen_half_done_is_told_once_when_it_is_done() {
        let at_first: Stamps = [("page.lua".to_owned(), stamp(1))].into();
        let mut settling = Settling::new(at_first.clone());
        // Nothing changed: nothing is told, at any look.
        assert!(settling.look(at_first.clone()).is_empty());
        // The file was truncated, and a look came before the write.
        let truncated: Stamps = [("page.lua".to_owned(), (stamp(2).0, 0))].into();
        assert!(settling.look(truncated).is_empty());
        // The write came: the files are not as they were at the look before.
        let written: Stamps = [("page.lua".to_owned(), stamp(3))].into();
        assert!(settling.look(written.clone()).is_empty());
        // Then they hold still: the change is told, once.
        assert_eq!(settling.look(written.clone()), ["page.lua"]);
        assert!(settling.look(written.clone()).is_empty());
        // A file that is new is told the same way, and one that is gone.
        let mut more = written;
        more.insert("lib/new.lua".to_owned(), stamp(4));
        assert!(settling.look(more.clone()).is_empty());
        assert_eq!(settling.look(more.clone()), ["lib/new.lua"]);
        let gone: Stamps = [("lib/new.lua".to_owned(), stamp(4))].into();
        assert!(settling.look(gone.clone()).is_empty());
        assert_eq!(settling.look(gone), ["page.lua"]);
    }

    #[test]
    fn a_save_that_a_look_comes_in_the_middle_of_is_one_change_to_the_watch() {
        let first: Stamps = [("page.lua".to_owned(), stamp(1))].into();
        let truncated: Stamps = [("page.lua".to_owned(), (stamp(2).0, 0))].into();
        let written: Stamps = [("page.lua".to_owned(), stamp(3))].into();
        let looks = [
            first.clone(),
            first,
            truncated,
            written.clone(),
            written.clone(),
            written,
        ];
        let stop = AtomicBool::new(false);
        let (tell, told) = channel();
        let mut next = 0;
        watch_by(
            || {
                let now = looks[next].clone();
                next += 1;
                if next == looks.len() {
                    stop.store(true, Ordering::SeqCst);
                }
                now
            },
            Duration::from_millis(1),
            &tell,
            &stop,
        );
        drop(tell);
        assert_eq!(told.iter().collect::<Vec<_>>(), ["page.lua"]);
    }
}

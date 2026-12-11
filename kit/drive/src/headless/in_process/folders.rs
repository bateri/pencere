//! The places for folders the person let a drag go on, in the program a page under the headless
//! host speaks to (specification §8.12): the test host plays the application that takes a folder.
//!
//! The folder is built where the person does not see it: a folder of the host's own beside its place
//! (`.name.handle.pencere-part`) that holds the tree the program makes, entry by entry, and, apart
//! from it, the part of each file the program writes. The parts are never in the tree: the program
//! names every path of the tree, links among them, and a part inside it could be a name it made a
//! link of. The tree is given its name in one step when the program finishes it, under the next
//! free name where the name is taken, never in place of what is there; whatever stops it leaves
//! nothing. What the session of a real host rules on is ruled here by the same words: the path is
//! refused, never cleaned ([`pencere_wire::tree`]); nothing is made beneath a link, by the names
//! the program made and by what the disk has; at most [`MOST_OPEN`] places of files are open at
//! once.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use pencere::{EntryKind, Finishing, Making};
use pencere_wire::tree;

use super::{InProcess, MOST_NAME, Place};
use crate::headless::numbered_name;

/// How many places of files of one folder are open at once (specification §8.12).
const MOST_OPEN: usize = 8;

/// How many names a link or a folder tries before it is given up (`io`).
const TRIES: u32 = 10_000;

/// The place the host made of a folder.
pub(super) struct FolderPlace {
    /// Where the folder will be, once the program has finished it.
    target: PathBuf,
    /// The host's own folder beside it, which holds `tree` and `parts`.
    root: PathBuf,
    /// What the program builds: the folder, which is moved to `target` when it is whole.
    tree: PathBuf,
    /// The parts of the files the program writes, one for each, which no path of the program reaches.
    parts: PathBuf,
    /// The paths the program made as links, by the name they landed under.
    links: HashSet<String>,
    /// The handles of the places of its files that are open.
    open: HashSet<String>,
}

impl FolderPlace {
    pub(super) fn new(handle: &str, target: PathBuf) -> Self {
        let name = target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tail = format!(".{handle}.pencere-part");
        let room = MOST_NAME.saturating_sub(1 + tail.len());
        let mut end = name.len().min(room);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        let root = target.with_file_name(format!(".{}{tail}", &name[..end]));
        Self {
            tree: root.join("tree"),
            parts: root.join("parts"),
            root,
            target,
            links: HashSet::new(),
            open: HashSet::new(),
        }
    }

    /// Makes the host's folders; false where they cannot be made.
    fn make(&self) -> bool {
        // A part left by an earlier run is not this folder's.
        self.discard();
        fs::create_dir(&self.root).is_ok()
            && fs::create_dir(&self.tree).is_ok()
            && fs::create_dir(&self.parts).is_ok()
    }

    /// Throws away what was built, and the parts.
    pub(super) fn discard(&self) {
        let _ = fs::remove_dir_all(&self.root);
    }

    /// Gives the tree its name: the first free one of the target's, made exclusively (`create_dir`
    /// fails where anything is, a link or a dangling one included) and then replaced by the tree,
    /// which a rename moves onto the folder of our own that nobody else could have put there.
    fn land(&self) -> std::io::Result<()> {
        let (Some(directory), Some(name)) = (
            self.target.parent(),
            self.target.file_name().and_then(|name| name.to_str()),
        ) else {
            return Err(std::io::ErrorKind::InvalidInput.into());
        };
        for number in 1..=TRIES {
            let candidate = directory.join(numbered_name(name, number));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    return fs::rename(&self.tree, &candidate).inspect_err(|_| {
                        let _ = fs::remove_dir(&candidate);
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

impl InProcess {
    /// The host made a place of a folder: the program writes a tree into it.
    pub(super) fn place_folder(&mut self, handle: &str, target: PathBuf) {
        self.spent.remove(handle);
        self.given_up.remove(handle);
        let place = FolderPlace::new(handle, target);
        if place.make() {
            self.folders.insert(handle.to_owned(), place);
        } else {
            // No place: what the program says of it is refused.
            place.discard();
            self.spent.insert(handle.to_owned());
        }
    }

    /// The place of a folder, or of a file of one, is taken back.
    pub(super) fn displace_folder(&mut self, handle: &str) -> bool {
        let Some(place) = self.folders.remove(handle) else {
            return false;
        };
        self.give_up_children(&place);
        place.discard();
        self.spent.insert(handle.to_owned());
        self.given_up.insert(handle.to_owned());
        true
    }

    /// The places of the files of a folder that are open are over, and what was written is thrown
    /// away.
    fn give_up_children(&mut self, place: &FolderPlace) {
        for child in &place.open {
            if let Some(file) = self.places.remove(child) {
                file.discard();
            }
            self.children.remove(child);
            self.spent.insert(child.clone());
        }
    }

    /// The view is over: every folder is thrown away with the places of its files.
    pub(super) fn end_folders(&mut self) {
        self.given_up.clear();
        for (handle, place) in self.folders.drain().collect::<Vec<_>>() {
            place.discard();
            self.spent.insert(handle);
        }
        for (handle, _) in self.children.drain() {
            self.spent.insert(handle);
        }
    }

    /// The program makes an entry of a folder.
    pub(super) fn make(&mut self, making: Making) {
        let handle = making.folder().to_owned();
        // Whatever is not the open place of a folder is refused `handle`, as the session of a real
        // host refuses it.
        let Some(folder) = self.folders.get(&handle) else {
            return making.refused("handle");
        };
        let kind = match making.kind() {
            kind @ (EntryKind::File | EntryKind::Folder | EntryKind::Link) => kind,
            _ => return making.refused("kind"),
        };
        let Some(parts) = tree::parts(making.path()) else {
            return making.refused("path");
        };
        let target = match (kind, making.target()) {
            (EntryKind::Link, Some(target)) if tree::is_target(target) => target.to_owned(),
            (EntryKind::Link, _) => return making.refused("path"),
            _ => String::new(),
        };
        // Nothing is made beneath a link the program made.
        let mut prefix = String::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if folder.links.contains(&prefix) {
                return making.refused("link");
            }
        }
        if kind == EntryKind::File && folder.open.len() >= MOST_OPEN {
            return making.refused("busy");
        }
        let Some((last, on_the_way)) = parts.split_last() else {
            return making.refused("path");
        };
        // The folders on the way, made one at a time and none followed: what is a link on the disk
        // is a link whatever the names have said, and what is not a folder is in the way.
        let mut dir = folder.tree.clone();
        let parts_dir = folder.parts.clone();
        for part in on_the_way {
            dir.push(part);
            match fs::symlink_metadata(&dir) {
                Ok(meta) if meta.file_type().is_symlink() => return making.refused("link"),
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return making.refused("exists"),
                Err(_) => {
                    if fs::create_dir(&dir).is_err() {
                        return making.refused("io");
                    }
                }
            }
        }
        match kind {
            EntryKind::Folder => {
                let at = dir.join(last);
                match fs::symlink_metadata(&at) {
                    Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => making.made(),
                    // A link at the last part is something that is not a folder: `link` is for
                    // a part before the last.
                    Ok(_) => making.refused("exists"),
                    Err(_) => match fs::create_dir(&at) {
                        Ok(()) => making.made(),
                        Err(_) => making.refused("io"),
                    },
                }
            }
            EntryKind::Link => {
                // The next free name, by `symlink`, which fails where anything is.
                let mut landed = None;
                for number in 1..=TRIES {
                    let name = numbered_name(last, number);
                    match std::os::unix::fs::symlink(&target, dir.join(&name)) {
                        Ok(()) => {
                            landed = Some(name);
                            break;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(_) => return making.refused("io"),
                    }
                }
                let Some(name) = landed else {
                    return making.refused("io");
                };
                // By the path it landed at, as the session of a real host holds it.
                let mut at: Vec<&str> = on_the_way.to_vec();
                at.push(&name);
                if let Some(folder) = self.folders.get_mut(&handle) {
                    folder.links.insert(at.join("/"));
                }
                making.made();
            }
            EntryKind::File => {
                let file = format!("{:032x}", self.next_file());
                // The part is the host's, apart from the tree; the name is chosen when the file
                // lands.
                self.places.insert(
                    file.clone(),
                    Place::in_folder(parts_dir.join(&file), dir.join(last)),
                );
                self.children.insert(file.clone(), handle.clone());
                if let Some(folder) = self.folders.get_mut(&handle) {
                    folder.open.insert(file.clone());
                }
                making.made_file(&file);
            }
            _ => making.refused("kind"),
        }
    }

    /// A handle for a place of a file of a folder: its own run of digits, apart from the handles the
    /// session of a real host draws.
    fn next_file(&mut self) -> u128 {
        self.files_made += 1;
        0xf11e_0000_0000_0000_0000_0000_0000_0000 | u128::from(self.files_made)
    }

    /// The place of a file of a folder has ended (its last write, or it failed): the folder has one
    /// place less open.
    pub(super) fn child_over(&mut self, handle: &str) {
        if let Some(folder) = self.children.remove(handle)
            && let Some(folder) = self.folders.get_mut(&folder)
        {
            folder.open.remove(handle);
        }
    }

    /// The program ends a folder, or gives up a place.
    pub(super) fn finish(&mut self, finishing: Finishing) {
        let handle = finishing.handle().to_owned();
        // The place of a file of a folder: only given up (`cancel`) by the program.
        if self.children.contains_key(&handle) {
            if finishing.cancel() {
                if let Some(file) = self.places.remove(&handle) {
                    file.discard();
                }
                self.child_over(&handle);
                self.spent.insert(handle);
                finishing.refused("cancelled");
            } else {
                finishing.refused("handle");
            }
            return;
        }
        if self.places.contains_key(&handle) {
            // Not a place of a folder.
            return finishing.refused("handle");
        }
        let Some(place) = self.folders.remove(&handle) else {
            // A folder that was given up is `cancelled`; any other handle is no folder's.
            return finishing.refused(if self.given_up.contains(&handle) {
                "cancelled"
            } else {
                "handle"
            });
        };
        if finishing.cancel() {
            self.give_up_children(&place);
            place.discard();
            self.spent.insert(handle.clone());
            self.given_up.insert(handle);
            return finishing.refused("cancelled");
        }
        // What the program did not end is not part of the folder.
        self.give_up_children(&place);
        let given = place.land();
        place.discard();
        self.spent.insert(handle);
        match given {
            Ok(()) => finishing.done(),
            Err(_) => finishing.refused("io"),
        }
    }
}

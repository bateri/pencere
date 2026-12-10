//! The places for folders the person let a drag go on, in the program a page under the headless
//! host speaks to (specification §8.12): the test host plays the application that takes a folder.
//!
//! The folder is built where the person does not see it (a folder beside its place whose name
//! says what it is), entry by entry as the program says them, and is given its name in one step when
//! the program finishes it, never in place of what is there; whatever stops it leaves nothing. What
//! the session of a real host rules on is ruled here by the same words: the path is refused, never
//! cleaned ([`pencere_wire::tree`]); nothing is made beneath a link, by the names the program made
//! and by what the disk has; at most [`MOST_OPEN`] places of files are open at once.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use pencere::{EntryKind, Finishing, Making};
use pencere_wire::tree;

use super::{InProcess, MOST_NAME, Place};
use crate::headless::free_name;

/// How many places of files of one folder are open at once (specification §8.12).
const MOST_OPEN: usize = 8;

/// The place the host made of a folder.
pub(super) struct FolderPlace {
    /// Where the folder will be, once the program has finished it.
    target: PathBuf,
    /// Where it is built meanwhile.
    build: PathBuf,
    /// The paths the program made as links.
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
        let build = target.with_file_name(format!(".{}{tail}", &name[..end]));
        Self {
            target,
            build,
            links: HashSet::new(),
            open: HashSet::new(),
        }
    }

    /// Throws away what was built.
    pub(super) fn discard(&self) {
        let _ = fs::remove_dir_all(&self.build);
    }
}

impl InProcess {
    /// The host made a place of a folder: the program writes a tree into it.
    pub(super) fn place_folder(&mut self, handle: &str, target: PathBuf) {
        self.spent.remove(handle);
        self.given_up.remove(handle);
        let place = FolderPlace::new(handle, target);
        // A part left by an earlier run is not this folder's.
        place.discard();
        match fs::create_dir(&place.build) {
            Ok(()) => {
                self.folders.insert(handle.to_owned(), place);
            }
            // No place: what the program says of it is refused.
            Err(_) => {
                self.spent.insert(handle.to_owned());
            }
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
            (EntryKind::Link, Some(target)) if tree::is_target(target) => Some(target.to_owned()),
            (EntryKind::Link, _) => return making.refused("path"),
            _ => None,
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
        let build = folder.build.clone();
        let Some((last, on_the_way)) = parts.split_last() else {
            return making.refused("path");
        };
        // The folders on the way, made one at a time and none followed: what is a link on the disk
        // is a link whatever the names have said, and what is not a folder is in the way.
        let mut dir = build;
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
                    Ok(meta) if meta.file_type().is_symlink() => making.refused("link"),
                    Ok(_) => making.refused("exists"),
                    Err(_) => match fs::create_dir(&at) {
                        Ok(()) => making.made(),
                        Err(_) => making.refused("io"),
                    },
                }
            }
            EntryKind::Link => {
                let taken = self.taken_in(&handle, &dir);
                let name = free_name(&dir, last, &taken);
                match std::os::unix::fs::symlink(target.unwrap_or_default(), dir.join(&name)) {
                    Ok(()) => {
                        // By the path the program said, as the session of a real host holds it.
                        if let Some(folder) = self.folders.get_mut(&handle) {
                            folder.links.insert(parts.join("/"));
                        }
                        making.made();
                    }
                    Err(_) => making.refused("io"),
                }
            }
            EntryKind::File => {
                let taken = self.taken_in(&handle, &dir);
                let name = free_name(&dir, last, &taken);
                let file = format!("{:032x}", self.next_file());
                self.places
                    .insert(file.clone(), Place::new(&file, dir.join(&name)));
                self.children.insert(file.clone(), handle.clone());
                if let Some(folder) = self.folders.get_mut(&handle) {
                    folder.open.insert(file.clone());
                }
                making.made_file(&file);
            }
            _ => making.refused("kind"),
        }
    }

    /// The places of the files of a folder that are to be written to `dir`: names that are taken.
    fn taken_in(&self, folder: &str, dir: &Path) -> Vec<PathBuf> {
        self.folders
            .get(folder)
            .map(|folder| {
                folder
                    .open
                    .iter()
                    .filter_map(|handle| self.places.get(handle))
                    .map(|place| place.target.clone())
                    .filter(|target| target.parent() == Some(dir))
                    .collect()
            })
            .unwrap_or_default()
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
        let given = match fs::symlink_metadata(&place.target) {
            Err(_) => fs::rename(&place.build, &place.target),
            Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
        };
        self.spent.insert(handle);
        match given {
            Ok(()) => finishing.done(),
            Err(_) => {
                place.discard();
                finishing.refused("io");
            }
        }
    }
}

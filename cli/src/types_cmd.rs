//! `pencere types`: the file that tells an editor what `require("@pencere")` gives, written into the
//! project (`.pencere/types/pencere.luau`), where the `.luaurc` of `src/program/` points an alias.
//!
//! The file is the library's reference, the one the runner is tested against: a program's editor
//! completes from it, shows its comments on hover and warns of a wrong argument.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::files::Project;

/// The reference of the library, as this version of the runner has it.
pub const REFERENCE: &str = include_str!("../types/pencere.luau");

/// Where it is in a project.
const FILE: &str = ".pencere/types/pencere.luau";

/// Writes the reference into the project at `root`, unless it is there as it is (a file that is not
/// touched is not a change to the editor's analysis). Where it was written.
pub fn write_into(root: &Path) -> std::io::Result<PathBuf> {
    let file = root.join(FILE);
    if std::fs::read(&file).is_ok_and(|have| have == REFERENCE.as_bytes()) {
        return Ok(file);
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&file, REFERENCE)?;
    Ok(file)
}

/// `pencere types [DIR]`.
pub fn command(args: &[String]) -> ExitCode {
    let mut dir = None;
    for arg in args {
        match arg.as_str() {
            other if other.starts_with('-') => {
                return crate::usage(format!("{other:?} is not an option of `types`"));
            }
            other if dir.is_none() => dir = Some(PathBuf::from(other)),
            other => return crate::usage(format!("{other:?}: one directory is enough")),
        }
    }
    let root = dir.unwrap_or_else(|| PathBuf::from("."));
    let project = match Project::find(&root, None) {
        Ok(project) => project,
        Err(why) => {
            eprintln!("pencere: {why}");
            return ExitCode::from(1);
        }
    };
    match write_into(project.root()) {
        Ok(file) => {
            println!("{}", file.display());
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("pencere: {}: {why}", project.root().display());
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_is_written_where_the_alias_points_and_not_again_when_it_is_there() {
        let dir = std::env::temp_dir().join(format!("pencere-types-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let written = write_into(&dir).expect("the reference is written");
        assert_eq!(written, dir.join(".pencere/types/pencere.luau"));
        assert_eq!(
            std::fs::read_to_string(&written).expect("a file"),
            REFERENCE
        );
        // Another text is put right; the same text is left alone.
        std::fs::write(&written, "old").expect("a file");
        write_into(&dir).expect("written again");
        assert_eq!(
            std::fs::read_to_string(&written).expect("a file"),
            REFERENCE
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

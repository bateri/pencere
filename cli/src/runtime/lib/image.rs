//! `image`: what a picture is, and a small one of it; and the source `pdf` reads its file from too.
//!
//! The decoders are the kit's (`pencere-images`), the ones a view shows its pictures with, so that a
//! file is taken or refused the same way here and there. Both functions wait: the file is read and
//! decoded off the loop.

use std::io::Read as _;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use mlua::{Function, Lua, MultiValue, Table, Value};
use pencere_images::decode::{Failure as Unreadable, Format};
use pencere_images::thumbnail::{self, KIT_SIDE, Limits, Wanted};

use super::fs::{PIECE, path_of, wanted};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{self, Cancel, Reply};

/// A picture or a document: a path, or the bytes themselves.
pub(super) enum Source {
    Path(PathBuf),
    Data(Vec<u8>),
}

/// What a function that reads a picture is given as its first argument: a path, or `{ data = bytes }`.
pub(super) fn source(core: &Core, what: &str, value: Value) -> mlua::Result<Source> {
    let mistake = || {
        crate::runtime::fault(format!(
            "{what}: the first argument is a path, or a table {{ data = bytes }}"
        ))
    };
    match value {
        Value::String(path) => Ok(Source::Path(path_of(core, &path))),
        Value::Table(table) => {
            let mut data = None;
            for pair in table.pairs::<Value, Value>() {
                match pair? {
                    (Value::String(key), Value::String(bytes)) if &*key.as_bytes() == b"data" => {
                        data = Some(bytes.as_bytes().to_vec());
                    }
                    (Value::String(key), _) if &*key.as_bytes() == b"data" => {
                        return Err(mistake());
                    }
                    (Value::String(key), _) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: `{}` is not an option of it (they are data)",
                            key.to_string_lossy()
                        )));
                    }
                    _ => return Err(mistake()),
                }
            }
            data.map(Source::Data).ok_or_else(mistake)
        }
        _ => Err(mistake()),
    }
}

impl Source {
    /// What a failure says the file is called.
    fn subject(&self) -> String {
        match self {
            Self::Path(path) => path.display().to_string(),
            Self::Data(_) => "the data".to_owned(),
        }
    }

    /// The bytes, if there are not more than `limit`; a file is read in pieces, and given up on as
    /// soon as the task is.
    pub(super) fn read(
        &mut self,
        what: &str,
        limit: usize,
        cancel: &Cancel,
    ) -> Result<Arc<[u8]>, Failure> {
        let subject = self.subject();
        let too_big =
            |bytes: usize| failure(what, &subject, &Unreadable::Source { bytes, most: limit });
        match self {
            Self::Data(bytes) => {
                if bytes.len() > limit {
                    return Err(too_big(bytes.len()));
                }
                Ok(std::mem::take(bytes).into())
            }
            Self::Path(path) => {
                let path: &std::path::Path = path;
                let fail = |why: std::io::Error| machine_failure(what, path, &why);
                let mut file = std::fs::File::open(path).map_err(fail)?;
                let meta = file.metadata().map_err(fail)?;
                if meta.is_dir() {
                    return Err(Failure::new(
                        "is-a-directory",
                        format!("{what}: {}: is a directory", path.display()),
                    )
                    .path(path));
                }
                let size = usize::try_from(meta.len()).unwrap_or(usize::MAX);
                if size > limit {
                    return Err(too_big(size).path(path));
                }
                let mut bytes = Vec::with_capacity(size);
                let mut chunk = vec![0u8; PIECE];
                loop {
                    wanted(cancel, what)?;
                    let got = match file.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(got) => got,
                        Err(why) if why.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(why) => return Err(fail(why)),
                    };
                    bytes.extend_from_slice(chunk.get(..got).unwrap_or_default());
                    if bytes.len() > limit {
                        return Err(too_big(bytes.len()).path(path));
                    }
                }
                Ok(bytes.into())
            }
        }
    }

    /// The path a failure names, if there is one.
    pub(super) fn named(&self, failure: Failure) -> Failure {
        match self {
            Self::Path(path) => failure.path(path),
            Self::Data(_) => failure,
        }
    }

    pub(super) fn describe(&self) -> String {
        self.subject()
    }
}

/// What the decoders say, as a failure of the library: the code of its kind and the words.
pub(super) fn failure(what: &str, subject: &str, why: &Unreadable) -> Failure {
    let mib = |bytes: &usize| bytes >> 20;
    let (code, said) = match why {
        Unreadable::Unknown => (
            "unsupported",
            "is not a PNG, JPEG, SVG or PDF file".to_owned(),
        ),
        Unreadable::Broken(words) => ("invalid", format!("could not be read: {words}")),
        Unreadable::Source { bytes, most } => (
            "too-large",
            format!("is {bytes} bytes, past the {most} bytes a picture may be here"),
        ),
        Unreadable::TooLarge {
            width,
            height,
            side,
        } => (
            "too-large",
            format!("is {width}\u{d7}{height} pixels, past the {side} a side may be"),
        ),
        Unreadable::Whole { bytes, most } | Unreadable::Work { bytes, most } => (
            "too-large",
            format!(
                "would take {} MiB, past the {} MiB one picture may here",
                mib(bytes),
                mib(most)
            ),
        ),
        Unreadable::Complex { nodes, most } => (
            "too-large",
            format!("is a drawing of {nodes} parts, past the {most} a drawing may have"),
        ),
        Unreadable::Pages { count, most } => (
            "too-large",
            format!("has {count} pages, past the {most} a document may have"),
        ),
        Unreadable::Missing | Unreadable::Budget { .. } | Unreadable::Paths { .. } => {
            ("invalid", why.to_string())
        }
    };
    Failure::new(code, format!("{what}: {subject}: {said}"))
}

pub(super) fn format_name(format: Format) -> &'static str {
    match format {
        Format::Png => "png",
        Format::Jpeg => "jpeg",
        Format::Svg => "svg",
        Format::Pdf => "pdf",
    }
}

/// A whole number of pixels in `1..=most`, from an option.
fn pixels(options: &Table, what: &str, key: &str, most: u32) -> mlua::Result<u32> {
    let value = options.get::<Option<f64>>(key)?;
    match value {
        Some(n) if n.fract() == 0.0 && (1.0..=f64::from(most)).contains(&n) => Ok(n as u32),
        Some(_) => Err(crate::runtime::fault(format!(
            "{what}: {key} is a whole number of pixels from 1 to {most}"
        ))),
        None => Err(crate::runtime::fault(format!("{what}: {key} is required"))),
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // image.info(source) -> { format, width, height, pages }
    let at = Rc::clone(core);
    table.set(
        "info",
        lua.create_function(move |_, (done, from): (Function, Value)| {
            let from = source(&at, "image.info", from)?;
            Ok(work::start(&at, done, None, move |cancel| {
                let what = "image.info";
                let mut from = from;
                let bytes = from.read(what, Limits::PROGRAM.file_bytes, cancel)?;
                let info = thumbnail::info(&bytes, &Limits::PROGRAM)
                    .map_err(|why| from.named(failure(what, &from.describe(), &why)))?;
                let reply: Reply = Box::new(move |lua| {
                    let table = lua.create_table()?;
                    table.set("format", format_name(info.format))?;
                    table.set("width", info.width)?;
                    table.set("height", info.height)?;
                    table.set("pages", info.pages)?;
                    Ok(MultiValue::from_iter([Value::Table(table)]))
                });
                Ok(reply)
            }))
        })?,
    )?;
    // image.thumbnail(source, { width, height, page = 1 }) -> png bytes
    let at = Rc::clone(core);
    table.set(
        "thumbnail",
        lua.create_function(move |_, (done, from, options): (Function, Value, Table)| {
            let what = "image.thumbnail";
            crate::runtime::options::check(what, &options)?;
            let from = source(&at, what, from)?;
            let width = pixels(&options, what, "width", KIT_SIDE)?;
            let height = pixels(&options, what, "height", KIT_SIDE)?;
            let page = match options.get::<Option<f64>>("page")? {
                None => 0,
                Some(n) if n.fract() == 0.0 && n >= 1.0 && n <= f64::from(u32::MAX) => {
                    n as usize - 1
                }
                Some(_) => {
                    return Err(crate::runtime::fault(format!(
                        "{what}: page is a whole number, from 1"
                    )));
                }
            };
            Ok(work::start(&at, done, None, move |cancel| {
                let mut from = from;
                let bytes = from.read(what, Limits::PROGRAM.file_bytes, cancel)?;
                let wanted = Wanted {
                    width,
                    height,
                    page,
                };
                let png = thumbnail::thumbnail(&bytes, wanted, &Limits::PROGRAM).map_err(|why| {
                    let said = match why {
                        // The file was read within its limit: what is past one is the picture made.
                        Unreadable::Source { bytes, most } if bytes <= Limits::PROGRAM.file_bytes => {
                            Failure::new(
                                "too-large",
                                format!(
                                    "{what}: {}: the picture made is {bytes} bytes, past the {most} a view takes: ask for a smaller one",
                                    from.describe()
                                ),
                            )
                        }
                        Unreadable::Broken(words) if words == "it has no such page" => {
                            Failure::new(
                                "invalid",
                                format!(
                                    "{what}: {}: it has no page {}",
                                    from.describe(),
                                    page + 1
                                ),
                            )
                        }
                        other => failure(what, &from.describe(), &other),
                    };
                    from.named(said)
                })?;
                let reply: Reply = Box::new(move |lua| {
                    Ok(MultiValue::from_iter([Value::String(lua.create_string(&png)?)]))
                });
                Ok(reply)
            }))
        })?,
    )?;
    Ok(table)
}

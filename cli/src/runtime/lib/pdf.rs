//! `pdf`: a document opened, with the size of its pages and the text each carries.
//!
//! The reader is the kit's (`pencere-images`, `hayro`): the one a view shows a PDF with, which reads
//! nothing of the machine and follows no link. The document is read and parsed off the loop, and so is
//! the text of a page; the document is kept as it is parsed, so that asking for the text of another
//! page does not read the file again.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value};
use pencere_images::pdf::Document;
use pencere_images::text::{Limits as TextLimits, Text};
use pencere_images::thumbnail::{Limits, contained};

use super::image::{Source, failure, source};
use crate::runtime::core::Core;
use crate::runtime::failure::Failure;
use crate::runtime::work::{self, Reply};

/// How long the text of a page is gathered for, and how many glyphs are kept, unless the caller says.
const SECONDS: f64 = 10.0;
const MAX_GLYPHS: usize = 200_000;

/// A document: made when `pdf.open` is called, read and parsed by `:opening` (which waits), and
/// open until `:close()`.
struct Doc {
    core: Rc<Core>,
    source: RefCell<Option<Source>>,
    document: Arc<Mutex<Option<Arc<Document>>>>,
}

fn pages_reply(sizes: Vec<pencere_images::Size>) -> Reply {
    Box::new(move |lua| {
        let list = lua.create_table()?;
        for size in sizes {
            let page = lua.create_table()?;
            page.set("width", size.w)?;
            page.set("height", size.h)?;
            list.push(page)?;
        }
        Ok(MultiValue::from_iter([Value::Table(list)]))
    })
}

fn text_reply(text: Text) -> Reply {
    Box::new(move |lua| {
        let lines = lua.create_table()?;
        for line in text.lines {
            let item = lua.create_table()?;
            item.set("x", line.x)?;
            item.set("y", line.y)?;
            item.set("w", line.w)?;
            item.set("h", line.h)?;
            item.set("text", lua.create_string(line.text.as_bytes())?)?;
            item.set("xs", lua.create_sequence_from(line.xs)?)?;
            lines.push(item)?;
        }
        let result = lua.create_table()?;
        result.set("lines", lines)?;
        result.set("whole", text.whole)?;
        Ok(MultiValue::from_iter([Value::Table(result)]))
    })
}

/// A number option that is a whole number from 1.
fn count(options: &Option<Table>, what: &str, key: &str) -> mlua::Result<Option<usize>> {
    let Some(options) = options else {
        return Ok(None);
    };
    match options.get::<Option<f64>>(key)? {
        None => Ok(None),
        Some(n) if n.fract() == 0.0 && n >= 1.0 && n <= u32::MAX as f64 => Ok(Some(n as usize)),
        Some(_) => Err(crate::runtime::fault(format!(
            "{what}: {key} is a whole number from 1"
        ))),
    }
}

impl UserData for Doc {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // doc:opening(done) -> { { width, height } }: reads and parses the file.
        methods.add_method("opening", |_, this, done: Function| {
            let what = "pdf.open";
            let Some(mut from) = this.source.borrow_mut().take() else {
                return Err(crate::runtime::fault(format!("{what}: it is open already")));
            };
            let kept = Arc::clone(&this.document);
            Ok(work::start(&this.core, done, None, move |cancel| {
                let bytes = from.read(what, Limits::PROGRAM.file_bytes, cancel)?;
                let document = open(&bytes)
                    .map_err(|why| from.named(failure(what, &from.describe(), &why)))?;
                let sizes = document.sizes().to_vec();
                *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(document));
                Ok(pages_reply(sizes))
            }))
        });
        // doc:text(done, page[, { seconds =, max_glyphs = }]) -> { lines, whole }
        methods.add_method(
            "text",
            |_, this, (done, page, options): (Function, f64, Option<Table>)| {
                let what = "doc:text";
                if let Some(options) = &options {
                    crate::runtime::options::check("doc.text", options)?;
                }
                let open = this
                    .document
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                let pages = open.as_ref().map_or(0, |document| document.sizes().len());
                if open.is_some() && (page.fract() != 0.0 || page < 1.0 || page > pages as f64) {
                    return Err(crate::runtime::fault(format!(
                        "{what}: page is a whole number from 1 to {pages}"
                    )));
                }
                let seconds = match options.as_ref() {
                    None => None,
                    Some(options) => options.get::<Option<f64>>("seconds")?,
                };
                let seconds = match seconds {
                    None => SECONDS,
                    Some(n) if n.is_finite() && n > 0.0 => n,
                    Some(_) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: seconds is a number above 0"
                        )));
                    }
                };
                let glyphs = count(&options, what, "max_glyphs")?.unwrap_or(MAX_GLYPHS);
                let limits = TextLimits {
                    glyphs,
                    time: Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX),
                };
                let index = (page as usize).saturating_sub(1);
                Ok(work::start(&this.core, done, None, move |_| {
                    let Some(document) = open else {
                        return Err(Failure::new(
                            "invalid",
                            format!("{what}: the document is closed"),
                        ));
                    };
                    let text = contained(|| document.text(index, limits))
                        .map_err(|why| failure(what, "the document", &why))?;
                    Ok(text_reply(text))
                }))
            },
        );
        // doc:close()
        methods.add_method("close", |_, this, ()| {
            this.document
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            Ok(())
        });
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // pdf.open(source) -> a document to `:opening(done)`; the prelude makes it what the app has.
    let at = Rc::clone(core);
    table.set(
        "open",
        lua.create_function(move |_, from: Value| {
            let from = source(&at, "pdf.open", from)?;
            Ok(Doc {
                core: Rc::clone(&at),
                source: RefCell::new(Some(from)),
                document: Arc::new(Mutex::new(None)),
            })
        })?,
    )?;
    Ok(table)
}

fn open(bytes: &Arc<[u8]>) -> Result<Document, pencere_images::decode::Failure> {
    contained(|| match pencere_images::decode::sniff(bytes) {
        Some(pencere_images::decode::Format::Pdf) => Document::parse(bytes),
        _ => Err(pencere_images::decode::Failure::Unknown),
    })
}

//! The page of a test, as Lua holds it: the headless host with the program of the page, and
//! what a test may do to either.

use std::cell::RefCell;
use std::path::Path;
use std::process::ExitStatus;
use std::rc::Rc;

use pencere_cli::mlua::{self, Lua, Table, UserData, UserDataMethods, Value};
use pencere_cli::{from_json, to_json};
use pencere_drive::Field;
use pencere_drive::headless::{Error, Fixed, Focus, Headless};
use pencere_drive::keyboards::Layout;
use pencere_drive::reading::{full, keys_of};
use pencere_drive::shot::{Fonts, Palette};
use pencere_view::edit::EditCommand;
use pencere_view::{AccessibleRole, FieldKind, Id, Measure, OpenTarget, Payload, Point, Rect};
use serde_json::Value as Json;

mod browsing;
mod inspecting;

use crate::peer::Any;
use crate::program::App;

/// A page under the host with no screen, and everything that is running to serve it.
pub struct Open {
    /// The page; none once it is let go of.
    pub page: Option<Headless<Any>>,
    /// The app's own program, when the page's program is that.
    pub app: Option<App>,
    /// How to open the page again with the same program.
    pub remake: Option<Remake>,
    /// The program's words, for a failure: the file its `print` goes to.
    pub log: Option<std::path::PathBuf>,
    /// Where the pictures of the test go.
    pub shots: Rc<dyn Fn(&str) -> std::path::PathBuf>,
    /// The time of the app's own program, which moves with the page's.
    pub time: Option<crate::program::Time>,
}

impl Open {
    /// The program's clock is where the page's is.
    pub fn sync_time(&mut self) {
        if let (Some(time), Some(page)) = (&self.time, &self.page) {
            time.set(page.now());
        }
    }

    /// Lets go of the page and of the program that served it.
    pub fn close(&mut self) {
        // The page first: it holds the conversation with the program, which the program's end waits
        // for.
        self.page = None;
        if let Some(app) = self.app.take() {
            app.stop();
        }
    }
}

impl Open {
    /// The program closed its view: its `serve` returns, as it does under a terminal.
    fn let_serve_end<R>(&mut self, done: &Result<R, Error>) {
        if let Err(Error::Closed(why)) = done
            && why.starts_with("the program closed its view")
            && let Some(app) = self.app.as_mut()
        {
            app.end_view();
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.close();
    }
}

/// How a page is made ready again with the settings it was opened with.
pub type Remake = Box<
    dyn Fn() -> Result<pencere_drive::headless::Opening<pencere_drive::headless::Calls>, String>,
>;

/// The handle Lua has of a page.
#[derive(Clone)]
pub struct Handle(pub Rc<RefCell<Open>>);

fn trouble(error: &Error) -> mlua::Error {
    mlua::Error::runtime(error.to_string())
}

fn words(text: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(text.into())
}

impl Handle {
    /// Does something to the page.
    fn act<R>(&self, f: impl FnOnce(&mut Headless<Any>) -> Result<R, Error>) -> mlua::Result<R> {
        let mut open = self.0.try_borrow_mut().map_err(|_| {
            words("the page is in use: a stand-in handler of a call cannot drive the page")
        })?;
        let page = open
            .page
            .as_mut()
            .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
        let done = f(page);
        open.sync_time();
        open.let_serve_end(&done);
        done.map_err(|error| trouble(&error))
    }

    /// Takes a frame's time, as `Headless::tick` does, but a page whose view is over is no failure
    /// of it: what is left to wait for is the program, which goes on after its view and on its own
    /// time (what it does once its `serve` has returned). Why the view is over, if it is: the
    /// moment is given to the program all the same.
    fn wait(&self) -> mlua::Result<Option<String>> {
        let mut open = self.0.try_borrow_mut().map_err(|_| {
            words("the page is in use: a stand-in handler of a call cannot drive the page")
        })?;
        let page = open
            .page
            .as_mut()
            .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
        let done = page.tick();
        open.sync_time();
        open.let_serve_end(&done);
        match done {
            Err(Error::Closed(why)) => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                Ok(Some(why))
            }
            other => other.map(|()| None).map_err(|error| trouble(&error)),
        }
    }

    /// A place of the editor `name` as the script gives it (bytes of its text, from 1) as the
    /// editor holds it (characters from 0). A place inside a character is the script's mistake; one
    /// past the end is left for the editor to refuse, as it is for a page.
    fn place_in(&self, name: &str, place: f64) -> mlua::Result<usize> {
        if !(place >= 1.0 && place.fract() == 0.0) {
            return Err(words("a place is a whole number of bytes from 1"));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let byte = place as usize - 1;
        let found = self.look(|page| page.editor(name).map(|buffer| buffer.char_of_byte(byte)))?;
        match found {
            Some(Err(pencere_view::edit::Refusal::MidCharacter)) => Err(words(format!(
                "{place} is inside a character of the text of {name:?}: a place is where one starts"
            ))),
            Some(Ok(place)) => Ok(place),
            // Past the end, or no such editor: left to the page's own answer.
            _ => Ok(usize::MAX),
        }
    }

    /// Looks at the page.
    fn look<R>(&self, f: impl FnOnce(&Headless<Any>) -> R) -> mlua::Result<R> {
        let open = self.0.try_borrow().map_err(|_| {
            words("the page is in use: a stand-in handler of a call cannot drive the page")
        })?;
        let page = open
            .page
            .as_ref()
            .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
        Ok(f(page))
    }
}

/// Modifiers written as words, `"cmd+shift"` (none: `""`).
fn mods_of(written: &str) -> Result<pencere_view::Mods, mlua::Error> {
    let mut mods = pencere_view::Mods::default();
    for word in written.split('+').filter(|word| !word.is_empty()) {
        match word.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" => mods.command = true,
            "ctrl" | "control" => mods.control = true,
            "alt" | "option" | "opt" => mods.alt = true,
            "shift" => mods.shift = true,
            other => return Err(words(format!("\"{other}\" is no modifier"))),
        }
    }
    Ok(mods)
}

/// A turn of a trackpad's gesture, written as the page is told it: `"begin"`, `"move"`, `"end"` or
/// `"coast"` (a wheel that turns in steps is `wheel_at`'s).
fn scroll_phase_of(written: &str) -> Result<pencere_view::Phase, mlua::Error> {
    match written {
        "begin" => Ok(pencere_view::Phase::Begin),
        "move" => Ok(pencere_view::Phase::Move),
        "end" => Ok(pencere_view::Phase::Lift),
        "coast" => Ok(pencere_view::Phase::Coast),
        other => Err(words(format!(
            "\"{other}\" is no phase of a trackpad's gesture (\"begin\", \"move\", \"end\" or \"coast\")"
        ))),
    }
}

/// The part of a pinch, written as the page is told it: `"begin"`, `"move"` or `"end"`.
fn gesture_phase_of(written: &str) -> Result<pencere_view::GesturePhase, mlua::Error> {
    match written {
        "begin" => Ok(pencere_view::GesturePhase::Begin),
        "move" => Ok(pencere_view::GesturePhase::Move),
        "end" => Ok(pencere_view::GesturePhase::End),
        other => Err(words(format!(
            "\"{other}\" is no part of a pinch (\"begin\", \"move\" or \"end\")"
        ))),
    }
}

/// A button of the pointer beyond the third, counted from 1 as the system does (4 is the first).
fn extra_button_of(button: f64) -> Result<u8, mlua::Error> {
    if (4.0..=255.0).contains(&button) && button.fract() == 0.0 {
        Ok(button as u8)
    } else {
        Err(words(format!(
            "button {button} is none beyond the third: they are counted from 1, so the first of them is 4"
        )))
    }
}

/// The step a swipe takes: -1, 0 or 1 (by the sign of what the test says).
fn step_of(n: f64) -> i32 {
    if n > 0.0 {
        1
    } else if n < 0.0 {
        -1
    } else {
        0
    }
}

fn point(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

/// How a test is told the colour of a shape: the role of the theme (`warning`) or the value the page gave (`#d9a441`).
fn tint_name(color: &pencere_view::Color) -> String {
    let name = match color.source {
        pencere_view::Source::Role(role) => format!("{role:?}").to_lowercase(),
        pencere_view::Source::Rgba { light, .. } => {
            format!("#{:02x}{:02x}{:02x}", light.r, light.g, light.b)
        }
    };
    // A colour that is a share of its own says how much: `accent@0.18`.
    if (color.alpha - 1.0).abs() > f32::EPSILON {
        format!("{name}@{:.2}", color.alpha)
    } else {
        name
    }
}

fn rect_table(lua: &Lua, rect: Rect) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("x", rect.x)?;
    table.set("y", rect.y)?;
    table.set("w", rect.w)?;
    table.set("h", rect.h)?;
    Ok(table)
}

fn role_name(role: AccessibleRole) -> (&'static str, Option<u8>) {
    match role {
        AccessibleRole::Button => ("button", None),
        AccessibleRole::Field(_) => ("field", None),
        AccessibleRole::Editor => ("editor", None),
        AccessibleRole::Browser => ("browser", None),
        AccessibleRole::Text => ("text", None),
        AccessibleRole::Link => ("link", None),
        AccessibleRole::Checkbox => ("checkbox", None),
        AccessibleRole::Switch => ("switch", None),
        AccessibleRole::Radio => ("radio", None),
        AccessibleRole::Tab => ("tab", None),
        AccessibleRole::MenuItem => ("menuitem", None),
        AccessibleRole::Heading(level) => ("heading", Some(level)),
        AccessibleRole::Image => ("image", None),
        AccessibleRole::Progress => ("progress", None),
        AccessibleRole::Slider => ("slider", None),
        AccessibleRole::None => ("none", None),
        AccessibleRole::Dialog => ("dialog", None),
        AccessibleRole::AlertDialog => ("alertdialog", None),
        AccessibleRole::Group => ("group", None),
        AccessibleRole::List => ("list", None),
        AccessibleRole::ListItem => ("listitem", None),
        AccessibleRole::ListBox => ("listbox", None),
        AccessibleRole::ListOption => ("option", None),
        AccessibleRole::Table => ("table", None),
        AccessibleRole::Row => ("row", None),
        AccessibleRole::Cell => ("cell", None),
        AccessibleRole::ColumnHeader => ("columnheader", None),
        AccessibleRole::Tree => ("tree", None),
        AccessibleRole::TreeItem => ("treeitem", None),
        AccessibleRole::TabList => ("tablist", None),
        AccessibleRole::Status => ("status", None),
        AccessibleRole::Alert => ("alert", None),
    }
}

fn kind_name(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Line => "line",
        FieldKind::Lines => "lines",
        FieldKind::Secret => "secret",
    }
}

/// What a test carries about an element to name it again: the whole id (`pencere_drive::reading::full`:
/// 16 hexadecimal digits), as text, since a number of Lua's holds 53 bits of an id's 64.
fn key_of(id: Id) -> String {
    full(id)
}

/// The id a key names ([`key_of`]).
fn id_of(key: &str) -> Option<Id> {
    u64::from_str_radix(key, 16).ok().map(Id::new)
}

/// A field of the host as a test reads it, written here and nowhere else (the page's snapshot and its
/// outline both say it): its box, its kind, the words that say what it is, its place among the
/// fields, the `key` it is filled by, and the `text` it holds (what the person typed, or the page
/// filled it with: a secret field's too, as the test is its page's author's; `reading` is what masks it).
fn field_table(lua: &Lua, index: usize, field: &Field, text: &str) -> mlua::Result<Table> {
    let table = rect_table(lua, field.rect)?;
    table.set("kind", kind_name(field.kind))?;
    table.set("hint", field.hint.as_deref())?;
    table.set("label", field.label.as_deref())?;
    table.set("index", index + 1)?;
    table.set("key", key_of(field.id))?;
    table.set("text", text)?;
    Ok(table)
}

/// What measures the text of the page of a test: the headless host's own fixed measure (every
/// character as wide as every other, every line as tall), said here once so that the page is laid
/// out by what the lines of its words are read by (`snapshot`).
pub fn measure() -> Fixed {
    Fixed::default()
}

/// What the page has on it now, for the locators of the test (they look for things in Lua): what
/// a screen reader is told of it, its fields, and the words drawn with where they start.
fn snapshot(lua: &Lua, page: &Headless<Any>) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let place = page.page().placement();
    let accessible = lua.create_table()?;
    let mut count = 0;
    for item in &page.outline().accessible {
        let table = rect_table(lua, item.rect)?;
        let (role, level) = role_name(item.role);
        table.set("role", role)?;
        table.set("level", level)?;
        table.set("name", item.words.as_str())?;
        table.set("words", item.words.as_str())?;
        let state = lua.create_table()?;
        state.set("checked", item.state.checked)?;
        state.set("mixed", item.state.mixed)?;
        state.set("selected", item.state.selected)?;
        state.set("expanded", item.state.expanded)?;
        state.set("disabled", item.state.disabled)?;
        state.set("value", item.state.value.as_deref())?;
        table.set("state", state)?;
        // Whether a press at its middle reaches it: only a thing with a name can be told.
        let middle = point(
            item.rect.x + item.rect.w / 2.0,
            item.rect.y + item.rect.h / 2.0,
        );
        let reachable = match (item.id, page.laid()) {
            (Some(id), Some(laid)) => laid.ids_at(place.to_page(middle)).contains(&id),
            _ => true,
        };
        table.set("reachable", reachable)?;
        // The element it is of, where it has a name: how a field read by its role is the field.
        if let Some(id) = item.id {
            table.set("key", key_of(id))?;
        }
        count += 1;
        accessible.raw_set(count, table)?;
    }
    out.set("accessible", accessible)?;
    let fields = lua.create_table()?;
    for (index, field) in page.outline().fields.iter().enumerate() {
        let text = page.field_of(field.id).unwrap_or_default();
        fields.raw_set(index + 1, field_table(lua, index, field, text)?)?;
    }
    out.set("fields", fields)?;
    let runs = lua.create_table()?;
    let mut count = 0;
    // The draw list is in the view's pixels, and what a test is told is in the host's points like
    // the boxes of the screen reader, so that the one is placed by the other at any scale. A page
    // that was not laid out has drawn nothing.
    if let Some(laid) = page.laid() {
        let scale = laid.scale().max(f32::MIN_POSITIVE);
        let mut measure = measure();
        for item in &page.list().items {
            if let pencere_view::Paint::Text(run) = item {
                // A run starts at the top of its line's box, which is as tall as the measure says
                // the line is.
                let line = measure.measure(&run.font, &run.text).height;
                let width = ((run.clip.rect.x + run.clip.rect.w - run.origin.x) / scale).max(1.0);
                let rect = place.to_host(Rect::new(
                    run.origin.x / scale,
                    run.origin.y / scale,
                    width,
                    line / scale,
                ));
                let table = rect_table(lua, rect)?;
                table.set("text", run.text.as_str())?;
                let grounds = lua.create_table()?;
                for (at, ground) in run.grounds.iter().enumerate() {
                    grounds.raw_set(at + 1, tint_name(ground))?;
                }
                table.set("grounds", grounds)?;
                // How far in from the end of its clip the words are whole before they thin out,
                // points (0 where the clip has no soft edge there): a text that may thin out
                // (`truncate("fade")`), or one in a box that fades at its end.
                let fade = run
                    .clip
                    .fade
                    .and_then(|edge| edge.widths.get(2).copied())
                    .unwrap_or(0.0);
                table.set("fade", fade / scale)?;
                count += 1;
                runs.raw_set(count, table)?;
            }
        }
    }
    out.set("runs", runs)?;
    // The images, as the runs are: where each is drawn and the colour it is a shape in (a role's name, as `warning`, or
    // `#rrggbb`; nothing for a picture that is not a shape).
    let images = lua.create_table()?;
    if let Some(laid) = page.laid() {
        let scale = laid.scale().max(f32::MIN_POSITIVE);
        let mut count = 0;
        for item in &page.list().items {
            if let pencere_view::Paint::Image(picture) = item {
                let rect = place.to_host(Rect::new(
                    picture.rect.x / scale,
                    picture.rect.y / scale,
                    picture.rect.w / scale,
                    picture.rect.h / scale,
                ));
                let table = rect_table(lua, rect)?;
                table.set("src", picture.src.as_str())?;
                table.set("tint", picture.tint.map(|color| tint_name(&color)))?;
                table.set("opacity", picture.opacity)?;
                count += 1;
                images.raw_set(count, table)?;
            }
        }
    }
    out.set("images", images)?;
    Ok(out)
}

/// The parts of the messages the page sent that are calls: their numbers, methods and params, and
/// whether the program has answered.
fn calls(lua: &Lua, page: &Headless<Any>, wanted: Option<&str>) -> mlua::Result<Table> {
    let answered: Vec<u64> = page
        .received()
        .iter()
        .filter_map(|text| serde_json::from_str::<Json>(text).ok())
        .filter_map(|message| message.get("response")?.get("id")?.as_u64())
        .collect();
    let cancelled: Vec<u64> = page
        .sent()
        .iter()
        .filter_map(|text| serde_json::from_str::<Json>(text).ok())
        .filter_map(|message| message.get("cancel")?.get("id")?.as_u64())
        .collect();
    let list = lua.create_table()?;
    let mut count = 0;
    for text in page.sent() {
        let Ok(message) = serde_json::from_str::<Json>(text) else {
            continue;
        };
        let Some(call) = message.get("call") else {
            continue;
        };
        // What the page prints is not a call of the app's: `page:logged()` has it. Nor is what it
        // leaves for when it starts again, which the program's library answers: not listed, unless
        // asked for by its name.
        let method = call.get("method").and_then(Json::as_str);
        // Nor what it says for its terminal (`page:title()`, `page:status()`).
        if method == Some(pencere_drive::headless::LOG_METHOD)
            || (matches!(
                method,
                Some("pencere.kept" | "pencere.keep" | "pencere.title" | "pencere.status")
            ) && method != wanted)
        {
            continue;
        }
        let id = call.get("id").and_then(Json::as_u64).unwrap_or(0);
        let table = lua.create_table()?;
        table.set("id", id)?;
        table.set(
            "method",
            call.get("method").and_then(Json::as_str).unwrap_or(""),
        )?;
        table.set(
            "params",
            from_json(lua, call.get("params").unwrap_or(&Json::Null))?,
        )?;
        table.set("answered", answered.contains(&id))?;
        table.set("cancelled", cancelled.contains(&id))?;
        count += 1;
        list.raw_set(count, table)?;
    }
    Ok(list)
}

/// The lines the page printed (`print`, `warn`), in order, as it sent them: `{ level =, text = }`.
/// They are what the page told its program to write to its log, whatever the program is.
fn logged(lua: &Lua, page: &Headless<Any>) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    let mut count = 0;
    for text in page.sent() {
        let Ok(message) = serde_json::from_str::<Json>(text) else {
            continue;
        };
        let Some(call) = message.get("call") else {
            continue;
        };
        if call.get("method").and_then(Json::as_str) != Some(pencere_drive::headless::LOG_METHOD) {
            continue;
        }
        let Some(line) = call
            .get("params")
            .and_then(|params| params.get("text")?.as_str())
        else {
            continue;
        };
        let warn = call
            .get("params")
            .and_then(|params| params.get("level")?.as_str())
            == Some("warn");
        let table = lua.create_table()?;
        table.set("level", if warn { "warn" } else { "info" })?;
        table.set("text", line)?;
        count += 1;
        list.raw_set(count, table)?;
    }
    Ok(list)
}

fn subscriptions(lua: &Lua, page: &Headless<Any>) -> mlua::Result<Table> {
    let cancelled: Vec<u64> = page
        .sent()
        .iter()
        .filter_map(|text| serde_json::from_str::<Json>(text).ok())
        .filter_map(|message| message.get("cancel")?.get("id")?.as_u64())
        .collect();
    let list = lua.create_table()?;
    let mut count = 0;
    for text in page.sent() {
        let Ok(message) = serde_json::from_str::<Json>(text) else {
            continue;
        };
        let Some(subscribe) = message.get("subscribe") else {
            continue;
        };
        let id = subscribe.get("id").and_then(Json::as_u64).unwrap_or(0);
        let table = lua.create_table()?;
        table.set("id", id)?;
        table.set(
            "topic",
            subscribe.get("topic").and_then(Json::as_str).unwrap_or(""),
        )?;
        table.set(
            "params",
            from_json(lua, subscribe.get("params").unwrap_or(&Json::Null))?,
        )?;
        table.set("live", !cancelled.contains(&id))?;
        count += 1;
        list.raw_set(count, table)?;
    }
    Ok(list)
}

/// The editor command a test names: `"select_all"`, `"undo"`, `"insert"` with its text.
fn edit_command(name: &str, argument: Option<String>) -> Result<EditCommand, String> {
    let need = |what: &str| {
        argument
            .clone()
            .ok_or_else(|| format!("edit {name:?} takes {what}"))
    };
    Ok(match name {
        "insert" => EditCommand::Insert(need("the text to insert")?),
        "newline" => EditCommand::Newline,
        "delete_backward" => EditCommand::DeleteBackward,
        "delete_forward" => EditCommand::DeleteForward,
        "delete_word_backward" => EditCommand::DeleteWordBackward,
        "delete_word_forward" => EditCommand::DeleteWordForward,
        "indent" => EditCommand::Indent,
        "outdent" => EditCommand::Outdent,
        "move_lines_up" => EditCommand::MoveLinesUp,
        "move_lines_down" => EditCommand::MoveLinesDown,
        "duplicate_lines" => EditCommand::DuplicateLines,
        "toggle_comment" => EditCommand::ToggleComment,
        "toggle_block_comment" => EditCommand::ToggleBlockComment,
        "select_all" => EditCommand::SelectAll,
        "add_caret_above" => EditCommand::AddCaretAbove,
        "add_caret_below" => EditCommand::AddCaretBelow,
        "select_next" => EditCommand::SelectNext,
        "single_selection" => EditCommand::SingleSelection,
        "undo" => EditCommand::Undo,
        "redo" => EditCommand::Redo,
        "fold" => EditCommand::Fold,
        "unfold" => EditCommand::Unfold,
        "toggle_fold" => EditCommand::ToggleFold,
        "unfold_all" => EditCommand::UnfoldAll,
        "find" => EditCommand::Find {
            pattern: need("the pattern to find")?,
            regex: false,
            case: false,
            word: false,
        },
        "find_next" => EditCommand::FindNext,
        "find_previous" => EditCommand::FindPrevious,
        "stop_finding" => EditCommand::StopFinding,
        "replace" => EditCommand::Replace(need("the text to put in its place")?),
        "replace_all" => EditCommand::ReplaceAll(need("the text to put in its place")?),
        "select_found" => EditCommand::SelectFound,
        "select_occurrences" => EditCommand::SelectOccurrences,
        "copy" => EditCommand::Copy,
        "cut" => EditCommand::Cut,
        other => {
            return Err(format!(
                "there is no editor command {other:?} (insert, newline, delete_backward, select_all, undo, redo, fold, toggle_fold, find, replace …); moves are keys: page:press(\"left\")"
            ));
        }
    })
}

fn to_f32(value: f64) -> f32 {
    #[allow(clippy::cast_possible_truncation)]
    let narrowed = value as f32;
    narrowed
}

/// The place of a carried file in the page's drags (from 0 for both): the `carry`th of them from 1,
/// the last by default, and the `index`th file from 1.
fn carried_place(
    this: &Handle,
    carry: Option<f64>,
    index: f64,
    what: &str,
) -> mlua::Result<(usize, usize)> {
    // `!(x >= 1.0)`: a number that is not one (NaN) is not a place in a count either.
    if index.is_nan() || index < 1.0 {
        return Err(words(format!(
            "{what}: files are counted from 1, not {index}"
        )));
    }
    let carry = match carry {
        Some(carry) if carry >= 1.0 => index_of(carry).saturating_sub(1),
        Some(carry) => {
            return Err(words(format!(
                "{what}: drags out of the view are counted from 1, not {carry}"
            )));
        }
        None => this
            .look(|page| page.carries().len())?
            .checked_sub(1)
            .ok_or_else(|| words(format!("{what}: no drag out of the view began")))?,
    };
    Ok((carry, index_of(index).saturating_sub(1)))
}

/// The place of a copied file in the page's puts of files on the pasteboard (from 0 for both): the
/// `copy`th of them from 1, the last by default, and the `index`th file from 1.
fn copied_place(
    this: &Handle,
    copy: Option<f64>,
    index: f64,
    what: &str,
) -> mlua::Result<(usize, usize)> {
    if index.is_nan() || index < 1.0 {
        return Err(words(format!(
            "{what}: files are counted from 1, not {index}"
        )));
    }
    let copy = match copy {
        Some(copy) if copy >= 1.0 => index_of(copy).saturating_sub(1),
        Some(copy) => {
            return Err(words(format!(
                "{what}: copies are counted from 1, not {copy}"
            )));
        }
        None => this
            .look(|page| page.copied_files().len())?
            .checked_sub(1)
            .ok_or_else(|| words(format!("{what}: the page copied no files")))?,
    };
    Ok((copy, index_of(index).saturating_sub(1)))
}

/// The files a drag or a copy says it is, as a list of `{ name =, size =, type =, folder = }`.
fn said_files(lua: &Lua, files: &[pencere_view::CarryFile]) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for (place, file) in files.iter().enumerate() {
        let made = lua.create_table()?;
        made.set("name", file.name.as_str())?;
        made.set("size", file.size)?;
        if let Some(media_type) = &file.media_type {
            made.set("type", media_type.as_str())?;
        }
        if file.folder {
            made.set("folder", true)?;
        }
        list.set(place + 1, made)?;
    }
    Ok(list)
}

fn index_of(value: f64) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = value.max(0.0) as usize;
    index
}

impl UserData for Handle {
    #[allow(clippy::too_many_lines)]
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        browsing::add(methods);
        inspecting::add(methods);
        // ---- the keyboard ----
        // The keys on a keyboard: the US one, or the layout `options.layout` names (`"us"`,
        // `"turkish-q"`), whose keys the keys must be pressed with as they are written.
        methods.add_method(
            "press",
            |_, this, (keys, options): (String, Option<Table>)| {
                let layout = match options {
                    Some(options) => options.get::<Option<String>>("layout")?,
                    None => None,
                };
                let Some(name) = layout else {
                    return this.act(|page| page.press(&keys).map(drop));
                };
                let layout = Layout::named(&name).ok_or_else(|| {
                    let known: Vec<_> = Layout::all().into_iter().map(Layout::name).collect();
                    words(format!(
                        "{name:?} is no keyboard layout: they are {}",
                        known.join(", ")
                    ))
                })?;
                this.act(|page| page.press_on(&keys, layout).map(drop))
            },
        );
        methods.add_method("type_text", |_, this, text: String| {
            this.act(|page| page.type_text(&text))
        });
        methods.add_method("insert", |_, this, text: String| {
            this.act(|page| page.insert_text(&text))
        });
        methods.add_method("paste", |_, this, text: String| {
            this.act(|page| page.paste(&text))
        });
        methods.add_method(
            "compose",
            |_, this, (text, from, to, replace): (String, f64, f64, Option<Table>)| {
                let replace = match replace {
                    Some(range) => Some((
                        index_of(range.get::<f64>(1)?),
                        index_of(range.get::<f64>(2)?),
                    )),
                    None => None,
                };
                this.act(|page| page.compose(&text, (index_of(from), index_of(to)), replace))
            },
        );
        methods.add_method("unmark", |_, this, ()| this.act(Headless::unmark));
        methods.add_method("focus_editor", |_, this, name: String| {
            this.act(|page| page.focus_editor(&name))
        });
        methods.add_method("select", |_, this, (name, a, b): (String, f64, f64)| {
            let (a, b) = (this.place_in(&name, a)?, this.place_in(&name, b)?);
            this.act(|page| page.select(&name, a, b))
        });
        methods.add_method("caret_to", |_, this, (name, at): (String, f64)| {
            let at = this.place_in(&name, at)?;
            this.act(|page| page.caret_to(&name, at))
        });
        methods.add_method(
            "edit",
            |_, this, (name, argument): (String, Option<String>)| {
                let command = edit_command(&name, argument).map_err(words)?;
                this.act(|page| page.edit(command))
            },
        );
        methods.add_method("command", |_, this, name: String| {
            this.act(|page| page.command(&name))
        });
        methods.add_method("command_on", |_, this, (target, name): (String, String)| {
            this.act(|page| page.command_on(&target, &name))
        });
        methods.add_method(
            "reveal",
            |_, this, (target, index): (String, Option<u32>)| {
                this.act(|page| page.reveal(&target, index))
            },
        );
        methods.add_method("pick", |_, this, which: Value| match which {
            Value::String(title) => {
                let title = title.to_str()?.to_owned();
                this.act(|page| page.pick_titled(&title))
            }
            Value::Integer(_) | Value::Number(_) => {
                let number = match which {
                    Value::Integer(n) => f64::from(i32::try_from(n).unwrap_or(0)),
                    Value::Number(n) => n,
                    _ => 0.0,
                };
                // The test counts from 1, as Lua does.
                this.act(|page| page.pick(index_of(number).saturating_sub(1)))
            }
            _ => Err(words(
                "pick takes the number of an entry (from 1) or its title",
            )),
        });

        // ---- the pointer, by name and by place ----
        methods.add_method("click_id", |_, this, name: String| {
            this.act(|page| page.click(&name))
        });
        methods.add_method("double_click_id", |_, this, name: String| {
            this.act(|page| page.double_click(&name))
        });
        methods.add_method("right_click_id", |_, this, name: String| {
            this.act(|page| page.right_click(&name))
        });
        methods.add_method("hover_id", |_, this, name: String| {
            this.act(|page| page.hover(&name))
        });
        methods.add_method(
            "click_gutter",
            |_, this, (editor, column, line, button): (String, String, usize, Option<String>)| {
                let button = match button.as_deref() {
                    None | Some("left") => pencere_view::Button::Left,
                    Some("right") => pencere_view::Button::Right,
                    Some("middle") => pencere_view::Button::Middle,
                    Some(other) => {
                        return Err(words(format!(
                            "click_gutter takes the button \"left\", \"right\" or \"middle\", not \"{other}\""
                        )));
                    }
                };
                this.act(|page| page.click_gutter(&editor, &column, line, button))
            },
        );
        methods.add_method(
            "hover_gutter",
            |_, this, (editor, column, line): (String, String, usize)| {
                this.act(|page| page.hover_gutter(&editor, &column, line))
            },
        );
        methods.add_method(
            "gutter_cell",
            |lua, this, (editor, column, line): (String, String, usize)| match this
                .look(|page| page.gutter_cell(&editor, &column, line))?
            {
                Some(rect) => Ok(Value::Table(rect_table(lua, rect)?)),
                None => Ok(Value::Nil),
            },
        );
        methods.add_method(
            "zone",
            |lua, this, (editor, zone): (String, String)| match this
                .look(|page| page.zone(&editor, &zone))?
            {
                Some(rect) => Ok(Value::Table(rect_table(lua, rect)?)),
                None => Ok(Value::Nil),
            },
        );
        methods.add_method(
            "anchor_rect",
            |lua, this, (editor, name): (String, String)| match this
                .look(|page| page.anchor_rect(&editor, &name))?
            {
                Some(rect) => Ok(Value::Table(rect_table(lua, rect)?)),
                None => Ok(Value::Nil),
            },
        );
        methods.add_method("hold", |_, this, mods: String| {
            let mods = mods_of(&mods)?;
            this.act(|page| page.hold(mods))
        });
        methods.add_method("release", |_, this, ()| this.act(|page| page.release()));
        methods.add_method(
            "click_holding",
            |_, this, (x, y, mods): (f64, f64, String)| {
                let mods = mods_of(&mods)?;
                this.act(|page| page.click_holding(point(to_f32(x), to_f32(y)), mods))
            },
        );
        methods.add_method("dwell", |_, this, (name, x, y): (String, f64, f64)| {
            this.act(|page| page.dwell(&name, to_f32(x), to_f32(y)))
        });
        methods.add_method("click_at", |_, this, (x, y): (f64, f64)| {
            this.act(|page| page.click_at(point(to_f32(x), to_f32(y))))
        });
        methods.add_method("double_click_at", |_, this, (x, y): (f64, f64)| {
            this.act(|page| {
                use pencere_view::{Button, Input, Mods};
                let at = point(to_f32(x), to_f32(y));
                for count in [1, 2] {
                    page.pointer(Input::Press {
                        at,
                        button: Button::Left,
                        mods: Mods::default(),
                        count,
                    })?;
                    page.pointer(Input::Release {
                        at,
                        button: Button::Left,
                        mods: Mods::default(),
                    })?;
                }
                Ok(())
            })
        });
        methods.add_method("right_click_at", |_, this, (x, y): (f64, f64)| {
            this.act(|page| {
                use pencere_view::{Button, Input, Mods};
                let at = point(to_f32(x), to_f32(y));
                page.pointer(Input::Press {
                    at,
                    button: Button::Right,
                    mods: Mods::default(),
                    count: 1,
                })?;
                page.pointer(Input::Release {
                    at,
                    button: Button::Right,
                    mods: Mods::default(),
                })
            })
        });
        methods.add_method("move_to", |_, this, (x, y): (f64, f64)| {
            this.act(|page| page.move_to(point(to_f32(x), to_f32(y))))
        });
        methods.add_method("leave", |_, this, ()| this.act(Headless::leave));
        methods.add_method("drag_ids", |_, this, (from, to): (String, String)| {
            this.act(|page| page.drag(&from, &to))
        });
        methods.add_method(
            "drag_between",
            |_, this, (x1, y1, x2, y2): (f64, f64, f64, f64)| {
                this.act(|page| {
                    page.drag_between(point(to_f32(x1), to_f32(y1)), point(to_f32(x2), to_f32(y2)))
                })
            },
        );
        methods.add_method("hold_drag_ids", |_, this, (from, to): (String, String)| {
            this.act(|page| page.hold_drag(&from, &to))
        });
        methods.add_method(
            "hold_drag_between",
            |_, this, (x1, y1, x2, y2): (f64, f64, f64, f64)| {
                this.act(|page| {
                    page.hold_drag_between(
                        point(to_f32(x1), to_f32(y1)),
                        point(to_f32(x2), to_f32(y2)),
                    )
                })
            },
        );
        methods.add_method("let_go", |_, this, ()| this.act(Headless::let_go));
        methods.add_method(
            "drag_out_id",
            |_, this, (name, x, y): (String, f64, f64)| {
                this.act(|page| page.drag_out(&name, point(to_f32(x), to_f32(y))))
            },
        );
        methods.add_method("carries", |lua, this, ()| {
            let carries = this.look(|page| page.carries().to_vec())?;
            let list = lua.create_table()?;
            for (index, carry) in carries.iter().enumerate() {
                let item = lua.create_table()?;
                match &carry.carry.payload {
                    Payload::Text(words) => item.set("text", words.as_str())?,
                    Payload::Path(path) => item.set("path", path.as_str())?,
                }
                if let Some(url) = &carry.carry.url {
                    item.set("url", url.as_str())?;
                }
                if !carry.carry.files.is_empty() {
                    item.set("files", said_files(lua, &carry.carry.files)?)?;
                }
                if carry.carry.lends {
                    item.set("lends", true)?;
                }
                item.set("x", carry.at.x)?;
                item.set("y", carry.at.y)?;
                item.set("rect", rect_table(lua, carry.rect)?)?;
                list.set(index + 1, item)?;
            }
            Ok(list)
        });
        // Every put of files on the pasteboard the page made by the person's act (⌘C, ⌘X), oldest first,
        // each `{ files =, cut = }`: the files as the page said them.
        methods.add_method("copies", |lua, this, ()| {
            let copies = this.look(|page| page.copied_files().to_vec())?;
            let list = lua.create_table()?;
            for (index, copy) in copies.iter().enumerate() {
                let item = lua.create_table()?;
                item.set("files", said_files(lua, &copy.files)?)?;
                item.set("cut", copy.cut)?;
                list.set(index + 1, item)?;
            }
            Ok(list)
        });
        methods.add_method("finish_carry", |_, this, done: Option<bool>| {
            this.act(|page| page.finish_carry(done.unwrap_or(true)))
        });
        // The application a drag out of the view was let go on asks for the `index`th (from 1) of
        // the files the drag said (the `n`th of `carries()`, the last by default): the host makes a
        // place for it in `directory` under the page's name cut to one part of a path, and the page
        // is told. Gives { handle =, name =, path =, folder = }, or nil where the name left nothing to
        // name a file by (the page is told that file will not be written). A folder (`folder = true`)
        // is a place for the program to write a tree into, `files.send_folder(handle, from)`.
        methods.add_method(
            "deliver",
            |lua, this, (index, directory, carry): (f64, String, Option<f64>)| {
                if this.look(|page| page.peer().on_pty())? {
                    return Err(words(
                        "deliver: a program on a pty writes the files it sends by the terminal's own session, which a test does not play: open the page with the app's program (`cwd`) or with `calls`",
                    ));
                }
                let (carry, index) = carried_place(this, carry, index, "deliver")?;
                let made = this.act(|page| page.deliver(carry, index, Path::new(&directory)))?;
                let Some(made) = made else {
                    return Ok(Value::Nil);
                };
                let table = lua.create_table()?;
                table.set("handle", made.handle)?;
                table.set("name", made.name)?;
                table.set("path", made.path.to_string_lossy().into_owned())?;
                table.set("folder", made.folder)?;
                Ok(Value::Table(table))
            },
        );
        // The person gives up that file in the application that asked for it: the host takes its
        // place back, what was written there is thrown away, and the page is told it will not be
        // written.
        methods.add_method(
            "give_up_delivery",
            |_, this, (index, carry): (f64, Option<f64>)| {
                let (carry, index) = carried_place(this, carry, index, "give_up_delivery")?;
                this.act(|page| page.give_up_delivery(carry, index))
            },
        );
        methods.add_method("wheel_id", |_, this, (name, dx, dy): (String, f64, f64)| {
            this.act(|page| page.wheel(&name, to_f32(dx), to_f32(dy)))
        });
        methods.add_method(
            "wheel_at",
            |_, this, (x, y, dx, dy): (f64, f64, f64, f64)| {
                this.act(|page| page.wheel_at(point(to_f32(x), to_f32(y)), to_f32(dx), to_f32(dy)))
            },
        );
        // What a trackpad's fingers and a mouse's side buttons do (specification of the kit, §2.3):
        // over the thing named, or over a point.
        methods.add_method("pinch_id", |_, this, (name, by): (String, f64)| {
            this.act(|page| page.pinch(&name, to_f32(by)))
        });
        methods.add_method("pinch_at", |_, this, (x, y, by): (f64, f64, f64)| {
            this.act(|page| page.pinch_at(point(to_f32(x), to_f32(y)), to_f32(by)))
        });
        methods.add_method(
            "magnify_at",
            |_, this, (x, y, by, phase): (f64, f64, f64, String)| {
                let phase = gesture_phase_of(&phase)?;
                this.act(|page| page.magnify_at(point(to_f32(x), to_f32(y)), to_f32(by), phase))
            },
        );
        methods.add_method("smart_magnify_id", |_, this, name: String| {
            this.act(|page| page.smart_magnify(&name))
        });
        methods.add_method("smart_magnify_at", |_, this, (x, y): (f64, f64)| {
            this.act(|page| page.smart_magnify_at(point(to_f32(x), to_f32(y))))
        });
        methods.add_method("rotate_id", |_, this, (name, degrees): (String, f64)| {
            this.act(|page| page.rotate(&name, to_f32(degrees)))
        });
        methods.add_method("rotate_at", |_, this, (x, y, degrees): (f64, f64, f64)| {
            this.act(|page| page.rotate_at(point(to_f32(x), to_f32(y)), to_f32(degrees)))
        });
        methods.add_method("swipe", |_, this, (dx, dy): (f64, f64)| {
            this.act(|page| page.swipe(step_of(dx), step_of(dy)))
        });
        methods.add_method(
            "force_id",
            |_, this, (name, stage, pressure): (String, f64, f64)| {
                this.act(|page| page.force(&name, stage.clamp(0.0, 2.0) as u8, to_f32(pressure)))
            },
        );
        methods.add_method(
            "force_at",
            |_, this, (x, y, stage, pressure): (f64, f64, f64, f64)| {
                this.act(|page| {
                    page.force_at(
                        point(to_f32(x), to_f32(y)),
                        stage.clamp(0.0, 2.0) as u8,
                        to_f32(pressure),
                    )
                })
            },
        );
        methods.add_method(
            "click_extra_id",
            |_, this, (name, button): (String, f64)| {
                let button = extra_button_of(button)?;
                this.act(|page| page.click_extra(&name, button))
            },
        );
        methods.add_method(
            "click_extra_at",
            |_, this, (x, y, button): (f64, f64, f64)| {
                let button = extra_button_of(button)?;
                this.act(|page| page.click_extra_at(point(to_f32(x), to_f32(y)), button))
            },
        );
        methods.add_method(
            "trackpad_at",
            |_, this, (x, y, dx, dy, phase): (f64, f64, f64, f64, String)| {
                let phase = scroll_phase_of(&phase)?;
                this.act(|page| {
                    page.trackpad_at(point(to_f32(x), to_f32(y)), to_f32(dx), to_f32(dy), phase)
                })
            },
        );
        methods.add_method("text_size", |_, this, ()| {
            this.act(|page| Ok(page.text_size()))
        });
        methods.add_method("zoom_of", |_, this, name: String| {
            this.act(|page| page.zoom_of(&name).map(f64::from))
        });
        methods.add_method("scroll_to", |_, this, (name, y): (String, f64)| {
            this.act(|page| page.scroll_to(&name, to_f32(y)))
        });
        methods.add_method("fill_id", |_, this, (name, text): (String, String)| {
            this.act(|page| page.fill(&name, &text))
        });
        // The field a `key` of the page's snapshot names (`field_table`): a field, and no other
        // element, so that what is not one is said so and not typed into.
        methods.add_method("fill_key", |_, this, (key, text): (String, String)| {
            this.act(|page| {
                let id = id_of(&key)
                    .filter(|id| page.outline().fields.iter().any(|field| field.id == *id))
                    .ok_or_else(|| Error::NoSuch("the field".to_owned()))?;
                page.fill_field(id, &text)
            })
        });
        methods.add_method("fill_field", |_, this, (index, text): (f64, String)| {
            this.act(|page| {
                let id = page
                    .outline()
                    .fields
                    .get(index_of(index).saturating_sub(1))
                    .map(|field| field.id)
                    .ok_or_else(|| Error::NoSuch("the field".to_owned()))?;
                page.fill_field(id, &text)
            })
        });
        methods.add_method(
            "drop_files",
            |_, this, (name, paths): (String, Vec<String>)| {
                this.act(|page| page.drop_files(&name, paths))
            },
        );
        // An address the person drops on the element named `name`.
        methods.add_method("drop_link", |_, this, (name, url): (String, String)| {
            this.act(|page| page.drop_link(&name, &url))
        });
        // Files the person gives the page (specification §8.9): `{ { name =, data = }, ... }`
        // dropped on the element named `name` (`source` "drop", the default) or pasted
        // ("paste"). The handles the host made, in order.
        methods.add_method(
            "give_files",
            |_, this, (name, given, source): (String, mlua::Table, Option<String>)| {
                let source = match source.as_deref() {
                    None | Some("drop") => pencere_view::FileSource::Drop,
                    Some("paste") => pencere_view::FileSource::Paste,
                    Some(other) => {
                        return Err(words(format!(
                            "give_files: a file is given by \"drop\" or \"paste\", not {other:?}"
                        )));
                    }
                };
                let files = given_files(&given)?;
                let files: Vec<(&str, &[u8])> = files
                    .iter()
                    .map(|(name, data)| (name.as_str(), data.as_slice()))
                    .collect();
                this.act(|page| page.give_files(&name, source, &files))
            },
        );
        // A folder the person gives the page (specification §8.14): the real directory `dir` (a path
        // of this machine) dropped on the element named `name` (`source` "drop", the default) or
        // pasted ("paste"). The program lists it and opens its files by the handle the host made, which
        // is given.
        methods.add_method(
            "give_folder",
            |_, this, (name, dir, source): (String, String, Option<String>)| {
                let source = match source.as_deref() {
                    None | Some("drop") => pencere_view::FileSource::Drop,
                    Some("paste") => pencere_view::FileSource::Paste,
                    Some(other) => {
                        return Err(words(format!(
                            "give_folder: a folder is given by \"drop\" or \"paste\", not {other:?}"
                        )));
                    }
                };
                let dir = std::path::PathBuf::from(dir);
                if !dir.is_dir() {
                    return Err(words(format!(
                        "give_folder: {} is no directory",
                        dir.display()
                    )));
                }
                this.act(|page| page.give_folder(&name, source, &dir))
            },
        );
        // Files another pane of the application lent (specification §8.13): `{ { name =, size =, path =,
        // mark =, token =, handle = }, ... }` given on the element named `name`, `move` as the person
        // moves them (the way the pane that received them was told). A file with no `path` has only the
        // handle. Nothing is read: the handles are for a program to read, if one is played.
        methods.add_method(
            "give_pane_files",
            |_, this, (name, given, moving): (String, mlua::Table, Option<bool>)| {
                let mut entries = Vec::new();
                for (at, item) in given.sequence_values::<mlua::Table>().enumerate() {
                    let item = item?;
                    let text = |key: &str| item.get::<Option<String>>(key);
                    let file_name =
                        text("name")?.ok_or_else(|| words("give_pane_files: a file has a name"))?;
                    entries.push(pencere_view::FileEntry {
                        handle: Some(text("handle")?.unwrap_or_else(|| format!("{:032x}", at + 1))),
                        size: item.get::<Option<u64>>("size")?.unwrap_or(0),
                        media_type: "application/octet-stream".to_owned(),
                        name: file_name,
                        path: text("path")?,
                        folder: item.get::<Option<bool>>("folder")?.unwrap_or(false),
                        mark: text("mark")?,
                        token: text("token")?,
                    });
                }
                this.act(|page| {
                    page.give_entries(
                        &name,
                        pencere_view::FileSource::Pane,
                        entries,
                        moving.unwrap_or(false),
                    )
                })
            },
        );
        // A pane of the application asks where the `index`th (from 1) of the files the `carry`th drag
        // out of the view said (the last by default) is: the page is told `lending`, and the handle is
        // given.
        methods.add_method("lend", |_, this, (index, carry): (f64, Option<f64>)| {
            let (carry, index) = carried_place(this, carry, index, "lend")?;
            this.act(|page| page.lend(carry, index))
        });
        // As `lend`, for the `copy`th (from 1, the last by default) of `copies()`.
        methods.add_method("lend_copy", |_, this, (index, copy): (f64, Option<f64>)| {
            let (copy, index) = copied_place(this, copy, index, "lend_copy")?;
            this.act(|page| page.lend_copied(copy, index))
        });
        methods.add_method(
            "drag_files_over",
            |_, this, (name, count): (String, f64)| {
                this.act(|page| page.drag_files_over(&name, index_of(count)))
            },
        );
        methods.add_method("drag_files_away", |_, this, ()| {
            this.act(Headless::drag_files_away)
        });
        // The panel the page asked for, while it is up: `{ kind = "pick", multiple = }` or
        // `{ kind = "save", name =, type = }`.
        methods.add_method("panel", |lua, this, ()| {
            let panel = this.look(|page| page.panel().cloned())?;
            let Some(panel) = panel else {
                return Ok(Value::Nil);
            };
            let table = lua.create_table()?;
            match panel {
                pencere_view::Panel::Pick { multiple } => {
                    table.set("kind", "pick")?;
                    table.set("multiple", multiple)?;
                }
                pencere_view::Panel::Save { name, media_type } => {
                    table.set("kind", "save")?;
                    table.set("name", name)?;
                    table.set("type", media_type)?;
                }
                pencere_view::Panel::Paste { moving } => {
                    table.set("kind", "paste")?;
                    table.set("move", moving)?;
                }
            }
            Ok(Value::Table(table))
        });
        // The person chooses files in the Open panel that is up (none: turns it away); the handles.
        methods.add_method("choose_files", |_, this, given: mlua::Table| {
            let files = given_files(&given)?;
            let files: Vec<(&str, &[u8])> = files
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect();
            this.act(|page| page.choose_files(&files))
        });
        // The person chooses a place of this name in the Save panel that is up (nil: turns it
        // away); its handle.
        methods.add_method("choose_place", |_, this, name: Option<String>| {
            this.act(|page| page.choose_place(name.as_deref()))
        });
        // The app's program attached these bytes to the page: the name the page draws them by.
        methods.add_method("attach", |_, this, data: mlua::String| {
            let data = data.as_bytes().to_vec();
            this.act(|page| Ok(page.attach(&data)))
        });

        // ---- the view and the clock ----
        methods.add_method("resize", |_, this, (w, h): (f64, f64)| {
            this.act(|page| page.resize(to_f32(w), to_f32(h)))
        });
        methods.add_method("zoom", |_, this, zoom: f64| {
            this.act(|page| page.zoom(to_f32(zoom)))
        });
        methods.add_method("set_active", |_, this, active: bool| {
            this.act(|page| page.set_active(active))
        });
        // How the host's terminal draws its cursor and its selection is now as the table says: the
        // page is told it changed where it did.
        methods.add_method("set_terminal_look", |_, this, look: mlua::Table| {
            let look = crate::look::terminal_look(&look)?;
            this.act(|page| page.set_terminal_look(look))
        });
        methods.add_method("refresh", |_, this, ()| this.act(Headless::refresh));
        methods.add_method("settle", |_, this, ()| this.act(Headless::settle));
        methods.add_method("advance", |_, this, seconds: f64| {
            // The program's clock goes on with the page's, at most a second to a step: a timer of
            // the program that falls due on the way is seen by the page at its time.
            let time = this.0.try_borrow().ok().and_then(|open| open.time.clone());
            let mut left = seconds;
            // A time that is none is the page's to refuse.
            let mut first = true;
            while first || left > 0.0 {
                first = false;
                let step = if seconds.is_finite() {
                    left.min(1.0)
                } else {
                    seconds
                };
                this.act(|page| {
                    if let Some(time) = &time {
                        time.set(page.now() + step);
                    }
                    page.advance(step)
                })?;
                left -= step;
            }
            Ok(())
        });
        methods.add_method("step", |_, this, ()| this.act(Headless::step));
        methods.add_method("idle", |_, this, ()| this.act(Headless::idle));
        methods.add_method("hide", |_, this, seconds: f64| {
            this.act(|page| page.hide(seconds))
        });
        methods.add_method("tick", |_, this, ()| this.act(Headless::tick));
        methods.add_method("wait", |_, this, ()| this.wait());
        methods.add_method("now", |_, this, ()| this.look(Headless::now));
        methods.add_method("asks_at", |_, this, ()| this.look(Headless::asks_at));
        methods.add_method("tell", |_, this, message: String| {
            this.act(|page| page.tell(&message))
        });

        // ---- what the page shows ----
        methods.add_method("words", |_, this, ()| {
            this.look(|page| {
                page.words()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
        });
        methods.add_method("says", |_, this, text: String| {
            this.look(|page| page.says(&text))
        });
        methods.add_method("words_in", |_, this, name: String| {
            this.look(|page| page.words_in(&name))
        });
        methods.add_method("tree_words", |_, this, ()| this.look(Headless::tree_words));
        methods.add_method("bounds", |lua, this, name: String| {
            match this.look(|page| page.bounds(&name))? {
                Some(rect) => Ok(Value::Table(rect_table(lua, rect)?)),
                None => Ok(Value::Nil),
            }
        });
        methods.add_method("spills", |lua, this, ()| {
            let spills = this.look(Headless::spills)?;
            let out = lua.create_table()?;
            for (at, spill) in spills.into_iter().enumerate() {
                let [left, above, right, below] = spill.past;
                let item = lua.create_table()?;
                item.set("box", rect_table(lua, spill.rect)?)?;
                item.set("inside", rect_table(lua, spill.inside)?)?;
                item.set("left", left)?;
                item.set("above", above)?;
                item.set("right", right)?;
                item.set("below", below)?;
                item.set("words", spill.words)?;
                item.set("around", spill.around)?;
                out.set(at + 1, item)?;
            }
            Ok(out)
        });
        methods.add_method("reaches", |_, this, name: String| {
            this.look(|page| {
                let Some(rect) = page.bounds(&name) else {
                    return false;
                };
                let middle = point(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                let place = page.page().placement();
                page.laid().is_some_and(|laid| {
                    laid.ids_at(place.to_page(middle))
                        .contains(&Id::named(&name))
                })
            })
        });
        methods.add_method("editor", |lua, this, name: String| {
            let found = this.look(|page| {
                page.editor(&name).map(|buffer| {
                    (
                        buffer.text(),
                        buffer.version(),
                        // As a script counts a place: bytes of the text, from 1.
                        buffer
                            .ranges()
                            .iter()
                            .map(|range| {
                                (
                                    buffer.byte_of(range.anchor) + 1,
                                    buffer.byte_of(range.head) + 1,
                                )
                            })
                            .collect::<Vec<_>>(),
                    )
                })
            })?;
            let Some((text, version, ranges)) = found else {
                return Ok(Value::Nil);
            };
            let table = lua.create_table()?;
            table.set("text", text)?;
            table.set("version", version)?;
            let selections = lua.create_table()?;
            for (index, (anchor, head)) in ranges.into_iter().enumerate() {
                let range = lua.create_table()?;
                range.set("anchor", anchor)?;
                range.set("head", head)?;
                selections.raw_set(index + 1, range)?;
            }
            table.set("selections", selections)?;
            Ok(Value::Table(table))
        });
        methods.add_method("editor_text", |_, this, name: String| {
            this.look(|page| page.editor_text(&name))
        });
        methods.add_method("focus", |lua, this, ()| {
            let focus = this.look(Headless::focus)?;
            let table = lua.create_table()?;
            table.set(
                "kind",
                match focus {
                    Focus::Page => "page",
                    Focus::Field(_) => "field",
                    Focus::Editor(_) => "editor",
                    Focus::Browser(_) => "browser",
                },
            )?;
            Ok(table)
        });
        methods.add_method("has_focus", |_, this, name: String| {
            this.look(|page| match page.focus() {
                Focus::Page => name == "page",
                Focus::Field(id) | Focus::Editor(id) | Focus::Browser(id) => id == Id::named(&name),
            })
        });
        methods.add_method("field", |_, this, name: String| {
            this.look(|page| page.field(&name).map(str::to_owned))
        });
        // The key a test carries of the element the page names `name`.
        methods.add_method("key_named", |_, _, name: String| {
            Ok(key_of(Id::named(&name)))
        });
        // What the field the page names `name` holds (empty where it was not written in), and nil
        // where the page has no such field: unlike `field`, which is nil for both.
        methods.add_method("field_text", |_, this, name: String| {
            this.look(|page| {
                let id = Id::named(&name);
                page.outline()
                    .fields
                    .iter()
                    .any(|field| field.id == id)
                    .then(|| page.field_of(id).unwrap_or_default().to_owned())
            })
        });
        methods.add_method("outline", |lua, this, ()| {
            let (fields, tips, commands) = this.look(|page| {
                let fields: Vec<(Field, String)> = page
                    .outline()
                    .fields
                    .iter()
                    .map(|field| {
                        let text = page.field_of(field.id).unwrap_or_default().to_owned();
                        (field.clone(), text)
                    })
                    .collect();
                (
                    fields,
                    page.outline().tips.clone(),
                    page.outline().commands.clone(),
                )
            })?;
            let out = lua.create_table()?;
            let list = lua.create_table()?;
            for (index, (field, text)) in fields.iter().enumerate() {
                list.raw_set(index + 1, field_table(lua, index, field, text)?)?;
            }
            out.set("fields", list)?;
            let list = lua.create_table()?;
            for (index, tip) in tips.iter().enumerate() {
                let table = rect_table(lua, tip.rect)?;
                table.set("words", tip.words.as_str())?;
                list.raw_set(index + 1, table)?;
            }
            out.set("tips", list)?;
            let list = lua.create_table()?;
            for (index, command) in commands.iter().enumerate() {
                let table = lua.create_table()?;
                table.set("title", command.title.as_str())?;
                table.set("enabled", command.enabled)?;
                list.raw_set(index + 1, table)?;
            }
            out.set("commands", list)?;
            Ok(out)
        });
        // What an agent reads of the page (`Headless::reading`), written as text: what a golden
        // reading of a pen's page is set against.
        methods.add_method("reading", |_, this, ()| {
            this.act(|page| Ok(page.reading().text()))
        });
        // What is wrong with that reading (`Headless::audit`), a line for each flaw; empty where the
        // page is read well.
        methods.add_method("audit", |lua, this, ()| {
            let found = this.act(|page| Ok(page.audit()))?;
            let list = lua.create_table()?;
            for (index, finding) in found.iter().enumerate() {
                list.raw_set(index + 1, finding.to_string())?;
            }
            Ok(list)
        });
        methods.add_method("snapshot", |lua, this, ()| {
            this.look(|page| snapshot(lua, page))?
        });
        methods.add_method("cursor", |_, this, ()| {
            this.look(|page| {
                page.cursor()
                    .map(|cursor| format!("{cursor:?}").to_lowercase())
            })
        });
        methods.add_method("pasteboard", |_, this, ()| {
            this.look(|page| page.pasteboard().map(str::to_owned))
        });
        methods.add_method("selection", |_, this, ()| {
            this.look(|page| page.selected_text())
        });
        methods.add_method("opened", |lua, this, ()| {
            let asked = this.look(|page| page.opened().to_vec())?;
            let list = lua.create_table()?;
            for (open, by_person) in asked {
                let entry = lua.create_table()?;
                match open.target {
                    OpenTarget::Url(url) => entry.set("url", url)?,
                    OpenTarget::File { path, line, column } => {
                        entry.set("file", path)?;
                        entry.set("line", line)?;
                        entry.set("column", column)?;
                    }
                    OpenTarget::Folder(path) => entry.set("folder", path)?,
                }
                entry.set("outside", open.outside)?;
                entry.set("person", by_person)?;
                list.push(entry)?;
            }
            Ok(list)
        });
        // What the page asked the trackpad to do, in order: a list of the events of each pattern
        // (`at`, `seconds`, `intensity`, `intensity_end`, `sharpness`, `sharpness_end`), or `false`
        // where it asked for the end of what was playing. A test has no finger and no device, so
        // every ask is kept.
        methods.add_method("haptics", |lua, this, ()| {
            let asks = this.look(|page| page.haptics().to_vec())?;
            let list = lua.create_table()?;
            for (index, ask) in asks.iter().enumerate() {
                match ask {
                    pencere_view::haptic::Haptic::Stop => list.raw_set(index + 1, false)?,
                    pencere_view::haptic::Haptic::Play(pattern) => {
                        let events = lua.create_table()?;
                        for (place, event) in pattern.events().iter().enumerate() {
                            let item = lua.create_table()?;
                            item.set("at", event.at)?;
                            item.set("seconds", event.seconds)?;
                            item.set("intensity", event.intensity)?;
                            item.set("intensity_end", event.intensity_end)?;
                            item.set("sharpness", event.sharpness)?;
                            item.set("sharpness_end", event.sharpness_end)?;
                            events.raw_set(place + 1, item)?;
                        }
                        list.raw_set(index + 1, events)?;
                    }
                }
            }
            Ok(list)
        });
        // What the page asked of its sounds, in order: a table for each sound (`name` for one of the
        // kit's own or `file` for a file of the page's, the `volume` and `pitch` the page said, and
        // the samples the host was given: `seconds`, `frames`, `rate`, `channels` and `peak`), or
        // `false` where it asked for the end of every sound. A test has no speaker, so every ask is
        // kept, however many play at once.
        methods.add_method("sounds", |lua, this, ()| {
            use pencere_view::sound::{Ask, Source};
            let asks = this.look(|page| page.sounds().to_vec())?;
            let list = lua.create_table()?;
            for (index, ask) in asks.iter().enumerate() {
                match ask {
                    Ask::Stop => list.raw_set(index + 1, false)?,
                    Ask::Play(play) => {
                        let item = lua.create_table()?;
                        match &play.source {
                            Source::Kit(name) => item.set("name", name.as_str())?,
                            Source::File(path) => item.set("file", path.as_str())?,
                        }
                        item.set("volume", play.volume)?;
                        item.set("pitch", play.pitch)?;
                        if let Some(sound) = &play.samples {
                            item.set("seconds", sound.seconds())?;
                            item.set("frames", sound.frames())?;
                            item.set("rate", sound.rate())?;
                            item.set("channels", sound.channels())?;
                            item.set("peak", sound.peak())?;
                        }
                        list.raw_set(index + 1, item)?;
                    }
                }
            }
            Ok(list)
        });
        methods.add_method("menu", |lua, this, ()| {
            let menu = this.look(|page| page.menu().cloned())?;
            let Some(menu) = menu else {
                return Ok(Value::Nil);
            };
            let table = lua.create_table()?;
            table.set("x", menu.at.x)?;
            table.set("y", menu.at.y)?;
            let entries = lua.create_table()?;
            for (index, entry) in menu.entries.iter().enumerate() {
                let item = lua.create_table()?;
                match entry {
                    pencere_view::MenuEntry::Item {
                        title,
                        keys,
                        enabled,
                    } => {
                        item.set("title", title.as_str())?;
                        item.set("keys", keys.map(keys_of))?;
                        item.set("enabled", *enabled)?;
                    }
                    pencere_view::MenuEntry::Paste {
                        title,
                        enabled,
                        editor,
                    } => {
                        item.set("title", title.as_str())?;
                        item.set("enabled", *enabled)?;
                        item.set("paste", editor.number())?;
                    }
                    pencere_view::MenuEntry::Separator => item.set("separator", true)?,
                }
                entries.raw_set(index + 1, item)?;
            }
            table.set("entries", entries)?;
            Ok(Value::Table(table))
        });
        methods.add_method("closed", |_, this, ()| this.look(Headless::closed));
        methods.add_method("diagnostics", |_, this, ()| {
            this.look(|page| page.diagnostics().to_vec())
        });
        methods.add_method("ended", |_, this, ()| {
            this.look(|page| page.ended().map(ToString::to_string))
        });
        methods.add_method("sent", |_, this, ()| this.look(|page| page.sent().to_vec()));
        methods.add_method("received", |_, this, ()| {
            this.look(|page| page.received().to_vec())
        });
        methods.add_method("calls", |lua, this, wanted: Option<String>| {
            this.look(|page| calls(lua, page, wanted.as_deref()))?
        });
        methods.add_method("subscriptions", |lua, this, ()| {
            this.look(|page| subscriptions(lua, page))?
        });
        methods.add_method("logged", |lua, this, ()| {
            this.look(|page| logged(lua, page))?
        });
        methods.add_method("title", |_, this, ()| this.look(|page| page.peer().title()));
        methods.add_method("status", |lua, this, id: Option<String>| {
            this.look(|page| {
                page.peer()
                    .status(id.as_deref().unwrap_or_default())
                    .map(|status| from_json(lua, &status))
                    .transpose()
            })?
        });

        // ---- the program ----
        methods.add_method("waits", |_, this, ()| this.look(|page| page.peer().waits()));
        methods.add_method("push", |lua, this, (topic, value): (String, Value)| {
            let json = to_json(lua, &value).map_err(words)?;
            this.act(|page| {
                let Some(calls) = page.peer_mut().calls() else {
                    return Err(Error::NoSuch(
                        "a stand-in program (open the page with `calls`)".to_owned(),
                    ));
                };
                let pushed = calls.push(&topic, &json);
                page.settle()?;
                Ok(pushed)
            })
        });
        methods.add_method("answer", |lua, this, (method, value): (String, Value)| {
            let json = to_json(lua, &value).map_err(words)?;
            this.act(|page| {
                let Some(calls) = page.peer_mut().calls() else {
                    return Err(Error::NoSuch(
                        "a stand-in program (open the page with `calls`)".to_owned(),
                    ));
                };
                let answered = calls.answer(&method, Ok(json));
                page.settle()?;
                Ok(answered)
            })
        });
        methods.add_method(
            "fail",
            |_, this, (method, code, message): (String, String, Option<String>)| {
                this.act(|page| {
                    let Some(calls) = page.peer_mut().calls() else {
                        return Err(Error::NoSuch(
                            "a stand-in program (open the page with `calls`)".to_owned(),
                        ));
                    };
                    let answered = calls.answer(
                        &method,
                        Err(pencere_drive::headless::Failure {
                            code,
                            message: message.unwrap_or_default(),
                        }),
                    );
                    page.settle()?;
                    Ok(answered)
                })
            },
        );
        methods.add_method("lent", |lua, this, ()| {
            let command = this.act(|page| {
                Ok(page.peer_mut().in_process().and_then(|program| {
                    program.lent().map(|command| {
                        (
                            command.get_program().to_string_lossy().into_owned(),
                            command
                                .get_args()
                                .map(|arg| arg.to_string_lossy().into_owned())
                                .collect::<Vec<_>>(),
                        )
                    })
                }))
            })?;
            let Some((program, args)) = command else {
                return Ok(Value::Nil);
            };
            let table = lua.create_table()?;
            table.set("program", program)?;
            table.set("args", args)?;
            Ok(Value::Table(table))
        });
        methods.add_method("give_back", |_, this, code: Option<f64>| {
            use std::os::unix::process::ExitStatusExt as _;
            let status = ExitStatus::from_raw(
                i32::try_from(index_of(code.unwrap_or(0.0))).unwrap_or(0) << 8,
            );
            this.act(|page| {
                Ok(page
                    .peer_mut()
                    .in_process()
                    .is_some_and(|program| program.give_back(status)))
            })
        });
        for (name, after_failure) in [("restart", false), ("restart_after_failure", true)] {
            methods.add_method(name, move |_, this, ()| {
                let mut open = this
                    .0
                    .try_borrow_mut()
                    .map_err(|_| words("the page is in use"))?;
                // The page is made ready before the program is told anything: where it cannot be, the
                // program's view is as it was.
                let opening = {
                    let Some(remake) = open.remake.as_ref() else {
                        return Err(words(format!(
                            "{name}: a program on a pty keeps its terminal in the test's pty, and is not told it restarted: open the page again with `test.open`"
                        )));
                    };
                    remake().map_err(words)?
                };
                let page = open
                    .page
                    .as_mut()
                    .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
                match page.peer_mut() {
                    Any::InProcess(program) => {
                        let started = if after_failure {
                            program.restart_after_failure()
                        } else {
                            program.restart()
                        };
                        if !started {
                            return Err(words(format!(
                                "{name}: the program has no view up to start again: it closed its view or lent the terminal"
                            )));
                        }
                    }
                    // A stand-in holds the value the page left, as a program's library does.
                    Any::Calls(calls) => {
                        if after_failure {
                            calls.restart_after_failure();
                        } else {
                            calls.restart();
                        }
                    }
                    Any::Program(_) => {
                        return Err(words(format!(
                            "{name}: a program on a pty is not told it restarted: open the page again with `test.open`"
                        )));
                    }
                }
                let page = open
                    .page
                    .take()
                    .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
                let restarted = opening
                    .peer(page.into_peer())
                    .open()
                    .map_err(|error| trouble(&error))?;
                open.page = Some(restarted);
                Ok(())
            });
        }
        methods.add_method("reopen", |_, this, ()| {
            let mut open = this
                .0
                .try_borrow_mut()
                .map_err(|_| words("the page is in use"))?;
            let Some(remake) = open.remake.as_ref() else {
                return Err(words(
                    "reopen: a program on a pty shows its own view again to a page it opens: open the page again with `test.open`",
                ));
            };
            let opening = remake().map_err(words)?;
            let page = open
                .page
                .take()
                .ok_or_else(|| words("the page is over: the test that opened it has ended"))?;
            let peer = page.into_peer();
            let reopened = opening.peer(peer).open().map_err(|error| trouble(&error))?;
            open.page = Some(reopened);
            Ok(())
        });
        methods.add_method("log", |_, this, ()| {
            let log = this
                .0
                .try_borrow()
                .map_err(|_| words("the page is in use"))?
                .log
                .clone();
            Ok(log
                .and_then(|path| std::fs::read_to_string(path).ok())
                .unwrap_or_default())
        });
        methods.add_method(
            "shot",
            |_, this, (name, theme): (String, Option<String>)| {
                let palette = if theme.as_deref() == Some("light") {
                    Palette::Light
                } else {
                    Palette::Dark
                };
                let png = this.look(|page| page.shot_in(&Fonts::none(), palette))?;
                let png = png.map_err(|error| words(format!("shot: {error}")))?;
                let shots = this
                    .0
                    .try_borrow()
                    .map_err(|_| words("the page is in use"))?
                    .shots
                    .clone();
                let path = shots(&name);
                if let Some(directory) = path.parent() {
                    std::fs::create_dir_all(directory).map_err(|error| {
                        words(format!("shot: {}: {error}", directory.display()))
                    })?;
                }
                std::fs::write(&path, png)
                    .map_err(|error| words(format!("shot: {}: {error}", path.display())))?;
                Ok(path.display().to_string())
            },
        );
    }
}

/// The files a test gives the page: `{ { name =, data = }, ... }`.
fn given_files(given: &mlua::Table) -> mlua::Result<Vec<(String, Vec<u8>)>> {
    given
        .sequence_values::<mlua::Table>()
        .map(|file| {
            let file = file?;
            let name: String = file
                .get("name")
                .map_err(|_| words("a file given is { name =, data = }: its name is a string"))?;
            let data: mlua::String = file
                .get("data")
                .map_err(|_| words("a file given is { name =, data = }: its data is a string"))?;
            Ok((name, data.as_bytes().to_vec()))
        })
        .collect()
}

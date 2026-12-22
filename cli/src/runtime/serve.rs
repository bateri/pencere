//! `serve`: the view of an app. The library's `serve` runs on a thread of its own, and hands the
//! calls and the subscriptions of the view to the loop in the order the view made them (its
//! deferred handlers); the loop runs the Lua handler on its thread, and the answer goes back when
//! the handler gives it, none waiting for another's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;

use mlua::{Function, Lua, Table, UserData, UserDataFields, UserDataMethods, Value};
use pencere::{
    Bundle, Call, EndedBy, File, Icon, Kind, LogLevel, NoViewReason, Options, Outcome,
    RESERVED_PREFIX, Subscription, View, ViewError,
};

use super::convert::{from_json, from_json_keeping_nulls, to_json};
use super::core::{Core, ServePlan, ServeRun, ViewSpec};
use super::events::{CallEvent, Event, SubscribeEvent};
use super::failure::Failure;
use super::work::{self, Lane};
use crate::files::{ASSETS, Files, VIEW, is_page_script};

/// The versions of the page API this runner shows views of, the one it prefers first: `lua` 0.1, which
/// has the files beside the bundle (`files` of the module). While the specification is a draft the
/// kit has the one version.
pub(super) const VERSIONS: [&str; 1] = ["0.1"];

/// The page of the kit and the web page of an app, where `pencere new` puts them: in `view/`.
const PAGE: &str = "view/page.lua";

/// The pages of the simple form, which has them beside `app.lua` and in `web/`.
const SIMPLE_PAGE: &str = "page.lua";
const SIMPLE_WEB: &str = "web";

/// The script of the kit's page API the app has: that of `view/`, or in the simple form the one
/// beside `app.lua`. The name `serve` is told when it is told none.
fn default_page(files: &Files) -> String {
    [PAGE, SIMPLE_PAGE]
        .into_iter()
        .find(|page| files.has(page))
        .unwrap_or(PAGE)
        .to_owned()
}

/// The directory of the web page the app has: `view/`, or in the simple form `web/`.
fn default_web(files: &Files) -> String {
    [VIEW, SIMPLE_WEB]
        .into_iter()
        .find(|dir| files.has(&format!("{dir}/index.html")))
        .unwrap_or(VIEW)
        .to_owned()
}

/// The views an app has when `serve` is not told which: the page of the kit if there is one, then
/// the web page if there is one. What a terminal takes is the first of them it can show.
pub fn offered(files: &Files, access: Option<pencere::Access>) -> Vec<ViewSpec> {
    let mut specs = Vec::new();
    if files.has(PAGE) || files.has(SIMPLE_PAGE) {
        specs.push(ViewSpec::Lua {
            page: default_page(files),
            assets: ASSETS.to_owned(),
        });
    }
    if files.has(&format!("{VIEW}/index.html")) || files.has(&format!("{SIMPLE_WEB}/index.html")) {
        specs.push(ViewSpec::Web {
            dir: default_web(files),
            access,
        });
    }
    specs
}

/// The numbers subscriptions are told apart by, across `serve`s.
static SUBSCRIPTIONS: AtomicU64 = AtomicU64::new(1);

/// A view made from the app's files: a bundle of the kind the spec says.
pub fn view_of(files: &Files, spec: &ViewSpec) -> Result<View, String> {
    match spec {
        ViewSpec::Lua { page, assets } => {
            let script = files
                .read(page)
                .map_err(|why| format!("the page {page:?} cannot be read: {why}"))?;
            // The page is the entry of its bundle by the name it has in the directory of the page.
            let entry = page
                .strip_prefix(VIEW)
                .and_then(|name| name.strip_prefix('/'))
                .unwrap_or(page);
            let mut list = vec![File::new(entry, script)];
            // The other scripts of the page's directory are the ones the page may `require`, with
            // the paths it writes them by: relative to `view/`, as the entry is.
            for path in files.under(VIEW).map_err(|why| why.to_string())? {
                let relative = path
                    .strip_prefix(VIEW)
                    .and_then(|rest| rest.strip_prefix('/'));
                let Some(relative) = relative.filter(|relative| *relative != entry) else {
                    continue;
                };
                if !is_page_script(relative) {
                    continue;
                }
                let bytes = files.read(&path).map_err(|why| format!("{path}: {why}"))?;
                list.push(File::new(relative, bytes));
            }
            for path in files.under(assets).map_err(|why| why.to_string())? {
                let bytes = files.read(&path).map_err(|why| format!("{path}: {why}"))?;
                list.push(File::new(path, bytes));
            }
            let bundle = Bundle::new(entry, list).map_err(|why| why.to_string())?;
            Ok(View::new(Kind::Lua, &VERSIONS, bundle))
        }
        ViewSpec::Web { dir, access } => {
            let prefix = format!("{}/", dir.trim_end_matches('/'));
            let mut list = Vec::new();
            for path in files.under(dir).map_err(|why| why.to_string())? {
                let bytes = files.read(&path).map_err(|why| format!("{path}: {why}"))?;
                let relative = path.strip_prefix(&prefix).unwrap_or(&path).to_owned();
                list.push(File::new(relative, bytes));
            }
            if list.is_empty() {
                return Err(format!(
                    "the web view's directory {dir:?} has no files in the app"
                ));
            }
            let bundle = Bundle::new("index.html", list)
                .map_err(|why| format!("the web view {dir:?}: {why}"))?;
            let view = View::web(bundle);
            Ok(match access {
                Some(access) => view.access(access.clone()),
                None => view,
            })
        }
    }
}

/// The views of a plan, in the order the app prefers them.
pub fn views_of(files: &Files, specs: &[ViewSpec]) -> Result<Vec<View>, String> {
    specs.iter().map(|spec| view_of(files, spec)).collect()
}

/// A web page's `access`, from the Lua table: the origins it may reach (`connect`, `resources`,
/// `frames`, `base`) and the capabilities it may ask for (`permissions`).
fn access_of(table: &Table) -> mlua::Result<pencere::Access> {
    let list = |name: &str| -> mlua::Result<Vec<String>> {
        Ok(table.get::<Option<Vec<String>>>(name)?.unwrap_or_default())
    };
    let mut permissions = Vec::new();
    for name in list("permissions")? {
        permissions.push(match name.as_str() {
            "camera" => pencere::Permission::Camera,
            "microphone" => pencere::Permission::Microphone,
            "geolocation" => pencere::Permission::Geolocation,
            "clipboardWrite" => pencere::Permission::ClipboardWrite,
            other => {
                return Err(super::fault(format!(
                    "access.permissions: {other:?} is not camera, microphone, geolocation or clipboardWrite"
                )));
            }
        });
    }
    Ok(pencere::Access {
        connect: list("connect")?,
        resources: list("resources")?,
        frames: list("frames")?,
        base: list("base")?,
        permissions,
    })
}

/// The views `serve` was asked for. `views = { {kind = "lua", page = …}, {kind = "web", dir = …} }`
/// names them in the order the app prefers them; short of that, `page` is a Lua view and `web` a
/// web one (the Lua one first), and `access` is the web one's. Told none of the three, `serve`
/// shows what the app has: `view/page.lua` and `view/index.html` (`offered`). The paths are those
/// of the packed app.
pub fn specs_of(options: &Table, files: &Files) -> mlua::Result<Vec<ViewSpec>> {
    let access = |table: &Table| -> mlua::Result<Option<pencere::Access>> {
        table
            .get::<Option<Table>>("access")?
            .map(|table| access_of(&table))
            .transpose()
    };
    if let Some(list) = options.get::<Option<Table>>("views")? {
        for name in ["page", "web", "access"] {
            if options.get::<Value>(name)? != Value::Nil {
                return Err(super::fault(format!(
                    "serve: `views` lists the views, so `{name}` goes in its entries"
                )));
            }
        }
        let mut specs = Vec::new();
        for entry in list.sequence_values::<Table>() {
            let entry = entry?;
            let kind: String = entry.get::<Option<String>>("kind")?.unwrap_or_default();
            specs.push(match kind.as_str() {
                "lua" => ViewSpec::Lua {
                    page: entry
                        .get::<Option<String>>("page")?
                        .unwrap_or_else(|| default_page(files)),
                    assets: entry
                        .get::<Option<String>>("assets")?
                        .unwrap_or_else(|| ASSETS.to_owned()),
                },
                "web" => ViewSpec::Web {
                    dir: entry
                        .get::<Option<String>>("dir")?
                        .unwrap_or_else(|| default_web(files)),
                    access: access(&entry)?,
                },
                other => {
                    return Err(super::fault(format!(
                        "serve: a view is of kind \"lua\" or \"web\", not {other:?}"
                    )));
                }
            });
        }
        if specs.is_empty() {
            return Err(super::fault(
                "serve: `views` is empty: an app offers a view",
            ));
        }
        return Ok(specs);
    }
    let page = options.get::<Option<String>>("page")?;
    let web = options.get::<Option<String>>("web")?;
    if page.is_none() && web.is_none() {
        let specs = offered(files, access(options)?);
        if specs.is_empty() {
            return Err(super::fault(format!(
                "serve: the app has no view: {PAGE} is a page of the kit and {VIEW}/index.html a web \
                 page (`page`, `web` or `views` name another)"
            )));
        }
        return Ok(specs);
    }
    let mut specs = Vec::new();
    if let Some(page) = page {
        specs.push(ViewSpec::Lua {
            page,
            assets: options
                .get::<Option<String>>("assets")?
                .unwrap_or_else(|| ASSETS.to_owned()),
        });
    }
    if let Some(dir) = web {
        specs.push(ViewSpec::Web {
            dir,
            access: access(options)?,
        });
    }
    Ok(specs)
}

/// An icon from a file of the app, as the `data:` URI the protocol wants.
fn icon_of(files: &Files, path: &str) -> Result<Icon, String> {
    let bytes = files
        .read(path)
        .map_err(|why| format!("the icon {path:?} cannot be read: {why}"))?;
    let mime = match path
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        // A terminal hands an icon to an image decoder of its own, and takes only these.
        _ => {
            return Err(format!(
                "the icon {path:?} is not a PNG, a JPEG or a WebP picture"
            ));
        }
    };
    let mut icon = Icon::new(format!(
        "data:{mime};base64,{}",
        pencere_wire::base64::encode(&bytes)
    ));
    icon.mime_type = Some(mime.to_owned());
    // A PNG says its size in its header (after its signature and the `IHDR` chunk that has to come
    // first), and a terminal picks the icon whose size it wants by it. A file that says it is a PNG
    // and is not one has no size to read.
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if mime == "image/png"
        && bytes.get(..8) == Some(&PNG_SIGNATURE)
        && bytes.get(12..16) == Some(b"IHDR")
        && let (Some(width), Some(height)) = (
            bytes
                .get(16..20)
                .and_then(|part| <[u8; 4]>::try_from(part).ok()),
            bytes
                .get(20..24)
                .and_then(|part| <[u8; 4]>::try_from(part).ok()),
        )
    {
        icon.sizes = vec![format!(
            "{}x{}",
            u32::from_be_bytes(width),
            u32::from_be_bytes(height)
        )];
    }
    Ok(icon)
}

/// The icons of `icons = { { file = "assets/icon-32-dark.png", theme = "dark" }, … }`: a picture for
/// each background and size, from files of the app.
pub fn icons_of(files: &Files, list: &Table) -> mlua::Result<Vec<Icon>> {
    let mut icons = Vec::new();
    for entry in list.sequence_values::<Table>() {
        let entry = entry?;
        let Some(file) = entry.get::<Option<String>>("file")? else {
            return Err(super::fault(
                "serve: an icon of `icons` is { file = …, theme = … }",
            ));
        };
        let mut icon = icon_of(files, &file).map_err(super::fault)?;
        icon.theme = match entry.get::<Option<String>>("theme")?.as_deref() {
            None => None,
            Some("dark") => Some(pencere::IconTheme::Dark),
            Some("light") => Some(pencere::IconTheme::Light),
            Some(other) => {
                return Err(super::fault(format!(
                    "serve: an icon's theme is \"dark\" or \"light\", not {other:?}"
                )));
            }
        };
        icons.push(icon);
    }
    Ok(icons)
}

/// `serve{ page =, web =, views =, assets =, access =, title =, program =, icon =, icons =, filter =, tui =, calls =, topics =, on_host = }`,
/// from the prelude: starts the library's `serve` on a thread, and calls `done` with how it ended.
pub fn start(core: &Rc<Core>, options: Table, done: Function) -> mlua::Result<()> {
    if core.serve.borrow().is_some() {
        return Err(super::fault(
            "a view is already being shown: an app shows one at a time",
        ));
    }
    let (mut serving, calls, topics, specs) = prepare(core, &options)?;
    // The library tells the thread that runs `serve`; Lua runs on the loop's alone.
    let on_host = options.get::<Option<Function>>("on_host")?;
    if on_host.is_some() {
        let events = core.events.clone();
        serving = serving.on_host(move |host| {
            events.send(Event::Host(host.clone()));
        });
    }
    // Where no terminal hosts the view, this runner draws the app's `lua` view in the terminal itself
    // (a runner with no terminal in it, and an app that says `tui = false`, leave it to `fallback`).
    let drawn_here = options.get::<Option<bool>>("tui")?.unwrap_or(true)
        && serving.views().iter().any(|view| view.kind() == Kind::Lua);
    if let Ok(mut plan) = core.plan.lock() {
        *plan = Some(ServePlan { views: specs });
    }
    // Handed over: whoever holds the other end serves the view, and says when it is over. No thread
    // is started, and so none is waited for when the app ends.
    let thread = if let Some(hand) = &core.hand {
        let served = super::Served::new(core.events.clone());
        hand.send(super::Handed {
            options: serving,
            served,
        })
        .map_err(|_| super::fault("the view cannot be shown: nobody takes it"))?;
        None
    } else {
        // The app goes on while the thread starts: what it starts from here does not get the
        // token a terminal that brings programs back gave.
        pencere::take_resume_token();
        Some(spawn(core, serving, drawn_here)?)
    };
    *core.serve.borrow_mut() = Some(ServeRun {
        calls,
        topics,
        done,
        on_host,
        thread,
    });
    Ok(())
}

type Handlers = HashMap<String, Function>;

/// The names that begin with `pencere.` are the protocol's (specification §9.2), and the library
/// answers the ones it knows itself: an app that gives one is told at its `serve`, not by a view
/// that never gets it.
fn reserved(name: &str, table: &str) -> mlua::Result<()> {
    if name.starts_with(RESERVED_PREFIX) {
        return Err(super::fault(format!(
            "{table}[{name:?}]: the names that begin with \"{RESERVED_PREFIX}\" are the protocol's, not an app's"
        )));
    }
    Ok(())
}

/// The library's options for what `serve` was given, and the Lua handlers they call.
pub(super) fn prepare(
    core: &Rc<Core>,
    options: &Table,
) -> mlua::Result<(Options, Handlers, Handlers, Vec<ViewSpec>)> {
    let fail = |why: String| super::fault(why);
    super::options::check("serve", options)?;
    let specs = specs_of(options, &core.files)?;
    let mut serving = Options::new()
        .program(
            options
                .get::<Option<String>>("program")?
                .unwrap_or_else(|| core.name.clone()),
        )
        .control(core.control.clone())
        // What the page prints goes to the loop, which writes it where the app's own `print` goes: the
        // library calls this on the thread that reads the view, and Lua runs on the loop's alone.
        .log({
            let events = core.events.clone();
            move |level, text| {
                events.send(Event::ViewLog {
                    level,
                    text: text.to_owned(),
                });
            }
        });
    for view in views_of(&core.files, &specs).map_err(fail)? {
        serving = serving.view(view);
    }
    // A filter in a pipeline: its standard streams are its data, so the view is shown on the
    // controlling terminal (specification section 13). Where there is none, the view cannot be
    // shown, which `serve` says as it does for a program that has no terminal at all.
    if options.get::<Option<bool>>("filter")?.unwrap_or(false)
        && let Ok(terminal) = pencere::Terminal::controlling()
    {
        serving = serving.terminal(terminal);
    }
    if let Some(title) = options.get::<Option<String>>("title")? {
        serving = serving.title(title);
    }
    if let Some(icon) = options.get::<Option<String>>("icon")? {
        serving = serving.icon(icon_of(&core.files, &icon).map_err(super::fault)?);
    }
    if let Some(list) = options.get::<Option<Table>>("icons")? {
        for icon in icons_of(&core.files, &list)? {
            serving = serving.icon(icon);
        }
    }
    // What the app takes while it runs (specification §10.9): the view subscribes to
    // `pencere.take` and is pushed each thing the terminal hands the app.
    if let Some(list) = options.get::<Option<Table>>("takes")? {
        let mut kinds = Vec::new();
        for name in list.sequence_values::<String>() {
            let name = name?;
            kinds.push(pencere::TakeKind::from_name(&name).ok_or_else(|| {
                super::fault(format!(
                    "takes: {name:?} is not one of \"url\", \"file\" and \"folder\""
                ))
            })?);
        }
        serving = serving.takes(&kinds);
    }
    let mut calls = HashMap::new();
    if let Some(table) = options.get::<Option<Table>>("calls")? {
        for pair in table.pairs::<String, Function>() {
            let (name, handler) = pair?;
            reserved(&name, "calls")?;
            let events = core.events.clone();
            let method = name.clone();
            // Handed to the loop as it comes, in the order the view sent it: the loop sees the
            // calls in that order, and answers each when its handler does.
            serving = serving.call_deferred(name.clone(), move |params, call: Call, reply| {
                // A call the app ends without answering is one the view may ask again.
                let reply = reply.unanswered(ViewError::with_message("unavailable", "no answer"));
                let handed = events.hand(Event::Call(CallEvent {
                    method: method.clone(),
                    params,
                    call,
                    reply,
                }));
                if let Err(refused) = handed
                    && let Event::Call(call) = *refused
                {
                    call.reply
                        .send::<serde_json::Value>(Err(ViewError::with_message(
                            "unavailable",
                            "the app is ending",
                        )));
                }
            });
            calls.insert(name, handler);
        }
    }
    let mut topics = HashMap::new();
    if let Some(table) = options.get::<Option<Table>>("topics")? {
        for pair in table.pairs::<String, Function>() {
            let (name, handler) = pair?;
            reserved(&name, "topics")?;
            let events = core.events.clone();
            serving = serving.topic_deferred(
                name.clone(),
                move |params, subscription: Subscription, started: pencere::Answer<()>| {
                    let started =
                        started.unanswered(ViewError::with_message("unavailable", "no answer"));
                    let id = SUBSCRIPTIONS.fetch_add(1, Ordering::SeqCst);
                    let ended = events.clone();
                    subscription.on_end(move || {
                        ended.send(Event::SubscriptionEnded(id));
                    });
                    let handed = events.hand(Event::Subscribe(SubscribeEvent {
                        id,
                        topic: subscription.topic().to_owned(),
                        params,
                        subscription,
                        started,
                    }));
                    if let Err(refused) = handed
                        && let Event::Subscribe(subscribe) = *refused
                    {
                        subscribe.started.send(Err(ViewError::with_message(
                            "unavailable",
                            "the app is ending",
                        )));
                    }
                },
            );
            topics.insert(name, handler);
        }
    }
    Ok((serving, calls, topics, specs))
}

/// The library's `serve`, with the terminal's own screen behind it when this runner has one
/// (`terminal`) and `drawn_here` asks for it: a terminal that hosts the view is still the one that
/// shows it, and what no terminal hosts is drawn as pictures in the one the app was started in, where
/// that speaks Kitty graphics. Where that cannot be done (no such terminal, no `lua` view, a screen
/// that fails) the outcome is the library's
/// `NoView` as it always was, and the Lua `fallback` runs on it.
#[cfg(feature = "terminal")]
fn serve_view(serving: Options, drawn_here: bool) -> Result<Outcome, pencere::Error> {
    if drawn_here {
        pencere_tui::serve(serving)
    } else {
        pencere::serve(serving)
    }
}

#[cfg(not(feature = "terminal"))]
fn serve_view(serving: Options, _drawn_here: bool) -> Result<Outcome, pencere::Error> {
    pencere::serve(serving)
}

/// Runs the library's `serve` on a thread of its own, and tells the loop how it ended.
fn spawn(core: &Rc<Core>, serving: Options, drawn_here: bool) -> mlua::Result<JoinHandle<()>> {
    let events = core.events.clone();
    std::thread::Builder::new()
        .name("pencere-serve".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                serve_view(serving, drawn_here)
            }))
            .unwrap_or_else(|_| {
                Err(pencere::Error::Io(std::io::Error::other(
                    "the view's thread panicked",
                )))
            });
            events.send(Event::Served(result));
        })
        .map_err(|why| super::fault(format!("the view cannot be started: {why}")))
}

/// The name the app reads for why no view was shown.
pub fn reason_name(reason: NoViewReason) -> &'static str {
    match reason {
        NoViewReason::NoTty => "no-tty",
        NoViewReason::NoHost => "no-host",
        NoViewReason::NoCommonVersion => "no-common-version",
        NoViewReason::NoCommonView => "no-common-view",
        NoViewReason::Refused => "refused",
        NoViewReason::Failed => "failed",
        NoViewReason::Timeout => "timeout",
        NoViewReason::Interrupted(_) => "interrupted",
        _ => "other",
    }
}

/// What the loop does with what another thread handed it.
pub fn handle(core: &Core, event: Event) {
    let lua = core.lua();
    match event {
        Event::Call(call) => on_call(core, lua, call),
        Event::Subscribe(subscribe) => on_subscribe(core, lua, subscribe),
        Event::SubscriptionEnded(id) => {
            let cleanups = core.sub_ends.borrow_mut().remove(&id).unwrap_or_default();
            for cleanup in cleanups {
                core.callback(cleanup, Vec::new());
            }
        }
        Event::ViewLog { level, text } => on_view_log(core, level, &text),
        Event::Host(host) => on_host(core, lua, &host),
        Event::Served(result) => on_served(core, lua, result),
        Event::Restart => core.end(super::core::Exit::Restart),
        Event::Watched { id, changes } => on_watched(core, lua, id, &changes),
        Event::FileProgress {
            id,
            bytes,
            detail,
            answer,
        } => {
            super::transfer::on_progress(core, lua, id, bytes, detail.as_ref(), &answer);
        }
        Event::FileDone { id, result } => super::transfer::on_done(core, lua, id, result),
        Event::Work { id, ended } => super::work::on_done(core, lua, id, ended),
        Event::WorkProgress { id } => super::work::on_progress(core, lua, id),
        Event::CallCancelled(id) => {
            // Taken out before it runs: the hook may end the handler, whose answer looks at the hooks.
            let hook = core.call_cancels.borrow_mut().remove(&id);
            if let Some(hook) = hook {
                core.callback(hook, Vec::new());
            }
        }
        Event::Said(text) => core.log.print(&text),
        Event::Run(run) => run(core),
    }
}

/// `status{ state =, percent =, text =, id = }`: what the app says it is doing. A value of another
/// kind, or a state the library has not, is the app's mistake.
pub fn status_of(status: &Table) -> mlua::Result<pencere::Status> {
    use pencere::StatusState;
    super::options::check("status", status)?;
    let state = match status.get::<Value>("state")? {
        Value::String(state) => match &*state.as_bytes() {
            b"idle" => Some(StatusState::Idle),
            b"working" => Some(StatusState::Working),
            b"blocked" => Some(StatusState::Blocked),
            b"done" => Some(StatusState::Done),
            b"error" => Some(StatusState::Error),
            _ => None,
        },
        _ => None,
    };
    let Some(state) = state else {
        return Err(super::fault(
            "status: `state` is \"idle\", \"working\", \"blocked\", \"done\" or \"error\"",
        ));
    };
    let mut said = pencere::Status::new(state);
    let text = |key: &str| match status.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(text.to_string_lossy())),
        other => Err(super::fault(format!(
            "status: `{key}` is text, not a {}",
            other.type_name()
        ))),
    };
    let percent = match status.get::<Value>("percent")? {
        Value::Nil => None,
        Value::Integer(percent) => Some(percent.clamp(0, 100) as f64),
        Value::Number(percent) if percent.is_finite() => Some(percent.clamp(0.0, 100.0)),
        _ => return Err(super::fault("status: `percent` is a number, 0 to 100")),
    };
    // Held to 0 to 100 above.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    if let Some(percent) = percent {
        said = said.percent(percent.round() as u8);
    }
    if let Some(text) = text("text")? {
        said = said.text(text);
    }
    if let Some(id) = text("id")? {
        said = said.id(id);
    }
    Ok(said)
}

/// `{ name =, version = }`: the terminal the app runs in, as the terminal named itself.
pub fn host_table(lua: &Lua, host: &pencere::Host) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("name", host.name.as_str())?;
    table.set("version", host.version.as_str())?;
    Ok(table)
}

/// The app's `on_host` is told the terminal that named itself, with the host as it was named.
fn on_host(core: &Core, lua: &Lua, host: &pencere::Host) {
    let func = core
        .serve
        .borrow()
        .as_ref()
        .and_then(|run| run.on_host.clone());
    let Some(func) = func else {
        return;
    };
    match host_table(lua, host) {
        Ok(table) => core.callback(func, vec![Value::Table(table)]),
        Err(why) => core.log.error(&format!("pencere: {why}")),
    }
}

/// A line the view printed goes where the app's own `print` goes, behind `view: ` so that the two
/// are told apart in the one log (`warn` as the app's own `warn` is, with `warning:`).
fn on_view_log(core: &Core, level: LogLevel, text: &str) {
    match level {
        LogLevel::Warn => core.log.print(&format!("view: warning: {text}")),
        _ => core.log.print(&format!("view: {text}")),
    }
}

/// A list of changes for the function of a watch: `{ path =, relative =, kind =, dir = }` each.
fn on_watched(core: &Core, lua: &Lua, id: u64, changes: &[super::watch::Change]) {
    let Some(func) = core.watches.borrow().get(&id).map(|(func, _)| func.clone()) else {
        return;
    };
    let built = (|| -> mlua::Result<Table> {
        let list = lua.create_table()?;
        for (index, change) in changes.iter().enumerate() {
            let item = lua.create_table()?;
            item.set("path", change.path.display().to_string())?;
            item.set("kind", change.kind)?;
            item.set("dir", change.dir)?;
            list.raw_set(index + 1, item)?;
        }
        Ok(list)
    })();
    match built {
        Ok(list) => core.callback(func, vec![Value::Table(list)]),
        Err(why) => core.log.error(&format!("pencere: {why}")),
    }
}

/// What a handler is given beside its params: a function that gives them again with each `null` kept
/// as `json.null`, which a schema that has `nullable` in it reads (the params are read without them
/// when no schema asks).
fn nulls_of(lua: &Lua, params: &serde_json::Value) -> mlua::Result<Value> {
    let params = params.clone();
    Ok(Value::Function(lua.create_function(move |lua, ()| {
        from_json_keeping_nulls(lua, &params)
    })?))
}

fn on_call(core: &Core, lua: &Lua, event: CallEvent) {
    let handler = core
        .serve
        .borrow()
        .as_ref()
        .and_then(|run| run.calls.get(&event.method).cloned());
    let Some(handler) = handler else {
        event
            .reply
            .send::<serde_json::Value>(Err(ViewError::with_message(
                "not-found",
                "there is nothing to call by that name",
            )));
        return;
    };
    // The view gave it up while it waited for the loop: nobody wants the answer.
    if event.call.is_cancelled() {
        return;
    }
    // The handler answers once, by `done` or `fail`, whichever comes first.
    let reply = Rc::new(RefCell::new(Some(event.reply)));
    // The loop of a page's test knows by this that an answer is owed (`Core::owes_the_view`).
    let owed = Owed::new(event.call.clone());
    {
        // What was answered or given up is forgotten as the next call comes, so an app that runs for
        // days does not keep a list of every call it took.
        let mut owing = core.owing.borrow_mut();
        owing.retain(|call| !call.answered.get() && !call.call.is_cancelled());
        if owing.is_empty() {
            // A call after one that is answered begins a wait of its own, though no turn saw none owed.
            core.taken_on.set(0.0);
        }
        owing.push(owed.clone());
    }
    let built = (|| -> mlua::Result<(Table, Vec<Value>)> {
        let params = from_json(lua, &event.params)?;
        let with_nulls = nulls_of(lua, &event.params)?;
        let call = lua.create_userdata(CallHandle {
            call: event.call,
            core: core.rc(),
            hooks: Rc::clone(&owed.hooks),
        })?;
        let answer = Rc::clone(&reply);
        let settled = owed.clone();
        let held = core.rc();
        let done = lua.create_function(move |lua, value: Value| {
            let result =
                to_json(lua, &value).map_err(|why| ViewError::with_message("internal", why));
            settled.settle(&held);
            if let Some(answer) = answer.borrow_mut().take() {
                answer.send(result);
            }
            Ok(())
        })?;
        let answer = Rc::clone(&reply);
        let settled = owed.clone();
        let held = core.rc();
        let fail = lua.create_function(move |_, error: Value| {
            settled.settle(&held);
            if let Some(answer) = answer.borrow_mut().take() {
                answer.send::<serde_json::Value>(Err(view_error(&error)));
            }
            Ok(())
        })?;
        let handlers = lua.create_table()?;
        handlers.set("done", done)?;
        handlers.set("fail", fail)?;
        Ok((handlers, vec![params, Value::UserData(call), with_nulls]))
    })();
    match built {
        Ok((handlers, args)) => core.run_task(handler, Value::Table(handlers), args),
        Err(why) => {
            owed.answered.set(true);
            if let Some(answer) = reply.borrow_mut().take() {
                answer.send::<serde_json::Value>(Err(ViewError::with_message(
                    "internal",
                    why.to_string(),
                )));
            }
        }
    }
}

/// A call of the view a handler has taken, until it is answered: a test's clock is taken on to the
/// timers while the page waits for such a call and nothing else is pending. It is let go of when the
/// handler's task ends (it answers then, however it ends) and when the view gives the call up or is over;
/// a call that never ends and that the view never gives up stays as long as it runs, as it does for the page.
#[derive(Clone)]
pub struct Owed {
    pub call: Call,
    pub answered: Rc<std::cell::Cell<bool>>,
    /// The `on_cancel` hooks its handler left, by the ids they are kept under.
    hooks: Rc<RefCell<Vec<u64>>>,
}

impl Owed {
    fn new(call: Call) -> Self {
        Self {
            call,
            answered: Rc::new(std::cell::Cell::new(false)),
            hooks: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// The handler answered: the call is owed nothing. Where the view still wanted the answer, its
    /// `on_cancel` hooks are let go of, so an app that runs for days does not keep the hook of every
    /// call it answered. Where the view gave the call up, each hook is told so and lets go of itself
    /// as it runs (`Event::CallCancelled`), also the ones the handler's end comes before.
    fn settle(&self, core: &Core) {
        self.answered.set(true);
        if self.call.is_cancelled() {
            return;
        }
        let mut hooks = core.call_cancels.borrow_mut();
        for id in self.hooks.borrow_mut().drain(..) {
            hooks.remove(&id);
        }
    }
}

fn on_subscribe(core: &Core, lua: &Lua, event: SubscribeEvent) {
    let handler = core
        .serve
        .borrow()
        .as_ref()
        .and_then(|run| run.topics.get(&event.topic).cloned());
    let Some(handler) = handler else {
        event.started.send(Err(ViewError::with_message(
            "not-found",
            "there is nothing to subscribe to by that name",
        )));
        return;
    };
    if event.subscription.is_cancelled() {
        event.started.send(Ok(()));
        return;
    }
    // Said once, by `done` or `fail`, whichever comes first.
    let started = Rc::new(RefCell::new(Some(event.started)));
    let built = (|| -> mlua::Result<(Table, Vec<Value>)> {
        let params = from_json(lua, &event.params)?;
        let with_nulls = nulls_of(lua, &event.params)?;
        let me = core.rc();
        let subscription = lua.create_userdata(SubscriptionHandle {
            id: event.id,
            subscription: event.subscription,
            core: me,
            lane: RefCell::new(None),
        })?;
        let answer = Rc::clone(&started);
        let done = lua.create_function(move |_, _: Value| {
            if let Some(answer) = answer.borrow_mut().take() {
                answer.send(Ok(()));
            }
            Ok(())
        })?;
        let answer = Rc::clone(&started);
        let fail = lua.create_function(move |_, error: Value| {
            if let Some(answer) = answer.borrow_mut().take() {
                answer.send(Err(view_error(&error)));
            }
            Ok(())
        })?;
        let handlers = lua.create_table()?;
        handlers.set("done", done)?;
        handlers.set("fail", fail)?;
        Ok((
            handlers,
            vec![params, Value::UserData(subscription), with_nulls],
        ))
    })();
    match built {
        Ok((handlers, args)) => core.run_task(handler, Value::Table(handlers), args),
        Err(why) => {
            if let Some(answer) = started.borrow_mut().take() {
                answer.send(Err(ViewError::with_message("internal", why.to_string())));
            }
        }
    }
}

fn on_served(core: &Core, lua: &Lua, result: Result<Outcome, pencere::Error>) {
    let run = core.serve.borrow_mut().take();
    if let Ok(mut plan) = core.plan.lock() {
        *plan = None;
    }
    let Some(mut run) = run else {
        return;
    };
    if let Some(thread) = run.thread.take() {
        let _ = thread.join();
    }
    let (outcome, failure) = match result {
        Ok(outcome) => {
            // An app that ends with a status of its own (`exit(3)` while the view is up) keeps it.
            if !core.status_said.get() {
                core.status.set(i32::from(outcome.shell_status()));
            }
            match outcome_table(lua, &outcome) {
                Ok(table) => {
                    // A signal that ended the view is the app's too: what it asked to be called on it is.
                    if let Ok(Some(signal)) = table.get::<Option<i32>>("signal") {
                        super::signals::dispatch(core, signal);
                    }
                    (Value::Table(table), Value::Nil)
                }
                Err(why) => (Value::Nil, text(lua, &why.to_string())),
            }
        }
        Err(why) => (Value::Nil, text(lua, &why.to_string())),
    };
    if let Err(why) = run.done.call::<()>((outcome, failure)) {
        core.log.error(&format!("pencere: {why}"));
    }
}

fn text(lua: &Lua, text: &str) -> Value {
    lua.create_string(text).map_or(Value::Nil, Value::String)
}

/// What `serve` came to, as the app sees it.
fn outcome_table(lua: &Lua, outcome: &Outcome) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("status", i32::from(outcome.shell_status()))?;
    match outcome {
        Outcome::Closed(closed) => {
            table.set("shown", true)?;
            table.set("kind", closed.view.kind.name())?;
            table.set("version", closed.view.version.as_str())?;
            let ended = match closed.by {
                EndedBy::User => "user",
                EndedBy::View => "view",
                EndedBy::Program => "program",
                EndedBy::Error => "error",
                EndedBy::Signal(number) => {
                    table.set("signal", number)?;
                    "signal"
                }
                EndedBy::Terminal => "terminal",
                _ => "other",
            };
            table.set("ended", ended)?;
            table.set("code", closed.code.as_deref())?;
            table.set("message", closed.message.as_deref())?;
        }
        Outcome::NoView(no_view) => {
            table.set("shown", false)?;
            if let NoViewReason::Interrupted(number) = no_view.reason {
                table.set("signal", number)?;
            }
            table.set("reason", reason_name(no_view.reason))?;
            table.set("code", no_view.code.as_deref())?;
            table.set("message", no_view.message.as_deref())?;
        }
    }
    Ok(table)
}

/// What a handler raised, as the view gets it: a table with a `code` (and a `message`) is the
/// handler's own answer, anything else is a failure of the handler.
pub(super) fn view_error(error: &Value) -> ViewError {
    match error {
        Value::Table(table) => {
            let code = table.get::<Option<String>>("code").ok().flatten();
            let message = table.get::<Option<String>>("message").ok().flatten();
            match (code, message) {
                (Some(code), Some(message)) => ViewError::with_message(code, message),
                (Some(code), None) => ViewError::new(code),
                (None, message) => ViewError::with_message(
                    "internal",
                    message.unwrap_or_else(|| "the handler raised a table with no code".into()),
                ),
            }
        }
        Value::String(text) => {
            let text = text.to_string_lossy();
            // The first line: the rest is the traceback, for the log.
            let first = text.lines().next().unwrap_or("").to_owned();
            ViewError::with_message("internal", first)
        }
        _ => ViewError::new("internal"),
    }
}

// ---- what a handler is given ---------------------------------------------------------------

/// The call a handler is answering.
struct CallHandle {
    call: Call,
    core: Rc<Core>,
    /// The ids of the hooks `on_cancel` left, which the answer lets go of ([`Owed::settle`]).
    hooks: Rc<RefCell<Vec<u64>>>,
}

impl UserData for CallHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("method", |_, this| Ok(this.call.method().to_owned()));
        fields.add_field_method_get("cancelled", |_, this| Ok(this.call.is_cancelled()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // call:progress(done, total, note)
        methods.add_method(
            "progress",
            |_, this, (done, total, note): (f64, Option<f64>, Option<String>)| {
                this.call.progress(done, total, note.as_deref());
                Ok(())
            },
        );
        // call:on_cancel(function) runs the function, as a callback, when the view gives the call up
        // (at once where it has).
        methods.add_method("on_cancel", |_, this, hook: Function| {
            let id = this.core.id();
            this.core.call_cancels.borrow_mut().insert(id, hook);
            this.hooks.borrow_mut().push(id);
            let events = this.core.events.clone();
            this.call.on_cancel(move || {
                events.send(Event::CallCancelled(id));
            });
            Ok(())
        });
    }
}

/// The subscription a topic's handler feeds.
struct SubscriptionHandle {
    id: u64,
    subscription: Subscription,
    core: Rc<Core>,
    /// What is pushed goes through one thread, so that it keeps its order and a terminal that is
    /// behind holds only the task that pushes.
    lane: RefCell<Option<Lane>>,
}

impl UserData for SubscriptionHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("topic", |_, this| Ok(this.subscription.topic().to_owned()));
        fields.add_field_method_get("cancelled", |_, this| Ok(this.subscription.is_cancelled()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // sub:push(value, done) pushes the value, in order with the others, on a thread of its own,
        // and calls `done(sent)` when the terminal has taken it (`sent` is whether it was).
        methods.add_method("push", |lua, this, (value, done): (Value, Function)| {
            let json = to_json(lua, &value)
                .map_err(|why| Failure::new("invalid", format!("sub:push: {why}")).raise())?;
            if !this.subscription.would_fit(&json) {
                return Err(Failure::new(
                    "too-large",
                    "sub:push: the value is more than the terminal takes in a message",
                )
                .raise());
            }
            let mut lane = this.lane.borrow_mut();
            if lane.is_none() {
                *lane = Some(Lane::new().map_err(|why| {
                    Failure::new(
                        "io",
                        format!("a thread to push on could not be made: {why}"),
                    )
                    .raise()
                })?);
            }
            let subscription = this.subscription.clone();
            if let Some(lane) = lane.as_ref() {
                lane.start(&this.core, done, move |_| {
                    Ok(work::value(subscription.push(json)))
                });
            }
            Ok(())
        });
        // sub:close(code, message) ends the subscription from the app's side: the view is told.
        methods.add_method(
            "close",
            |_, this, (code, message): (String, Option<String>)| {
                this.subscription.close(match message {
                    Some(message) => ViewError::with_message(code, message),
                    None => ViewError::new(code),
                });
                Ok(())
            },
        );
        // sub:on_end(function) runs when the subscription ends: the view cancelled it, or is over.
        methods.add_method("on_end", |_, this, cleanup: Function| {
            if this.subscription.is_cancelled() {
                this.core.callback(cleanup, Vec::new());
            } else {
                this.core
                    .sub_ends
                    .borrow_mut()
                    .entry(this.id)
                    .or_default()
                    .push(cleanup);
            }
            Ok(())
        });
    }
}

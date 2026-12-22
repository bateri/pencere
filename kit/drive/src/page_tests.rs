//! A page driven as a host drives it, frame by frame: what it is before it arrives, what its editors
//! do with what the person does and what the page asks, its wakes, its files and its images, and
//! that a page at rest asks for nothing and wakes nobody. Most of these run the interpreter and are
//! heavy (`make check-heavy`).

use pencere_view::Press;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pencere_sandbox::{Assets, Program, Script};
use pencere_view::wire::Kind;
use pencere_view::{
    Button, DrawList, Font, Id, Input, Key, Measure, Metrics, Mods, Paint, Point, Rect, Role,
};

use crate::{Drained, FrameAt, Outline, Page, Placement, Route, Setup};

/// Text measured with no renderer: each character half its font's size across, a line a quarter
/// again as high as the font.
struct Even;

impl Measure for Even {
    fn measure(&mut self, font: &Font, text: &str) -> Metrics {
        Metrics {
            width: text.chars().count() as f32 * font.size * 0.5,
            height: font.size * 1.25,
            ascent: font.size,
        }
    }
}

/// A host's view of a page: the page below a strip of 32 points, and what woke the host.
struct Rig {
    page: Page,
    woken: Receiver<()>,
}

/// What a test sets up a page with: the strip, the even measure, and the files.
fn setup(assets: Option<Arc<dyn Assets>>) -> Setup {
    Setup {
        placement: Placement {
            inset: 32.0,
            zoom: 1.0,
        },
        measure: Box::new(Even),
        assets,
        ..Setup::default()
    }
}

fn woken() -> (impl Fn() + Send + Sync + 'static, Receiver<()>) {
    let (told, woken) = channel();
    let told = Mutex::new(told);
    (
        move || {
            let _ = told.lock().unwrap().send(());
        },
        woken,
    )
}

fn script(source: &str, bundle: Option<Arc<dyn Assets>>) -> Script {
    Script {
        path: "page.lua".to_owned(),
        source: source.as_bytes().to_vec(),
        bundle,
    }
}

/// The page of the script `source`, started.
fn script_rig(source: &str) -> Rig {
    let (wake, woken) = woken();
    Rig {
        page: Page::script(script(source, None), setup(None), wake),
        woken,
    }
}

/// A frame of 1000 × 600 points at two pixels to a point, at `now`: the size the container list is
/// written for.
fn wide_at(now: f64) -> FrameAt {
    FrameAt {
        size: (2000, 1200),
        scale: 2.0,
        now,
        reduce_motion: false,
    }
}

/// A frame of 800 × 600 pixels at one pixel to a point, at `now`.
fn frame_at(now: f64) -> FrameAt {
    FrameAt {
        size: (800, 600),
        scale: 1.0,
        now,
        reduce_motion: false,
    }
}

impl Rig {
    /// Waits for the module to hand out its first page (it is compiled first), as a host does when
    /// it is woken: what the drain said then.
    fn first(&mut self) -> Drained {
        assert!(
            self.page.module().flush(Duration::from_secs(60)),
            "the module never came to what it was told"
        );
        self.page.drain()
    }

    /// Frames and drains, as a host does, until the page has nothing more to say: the last frame's
    /// list. Each round waits for the module to have done what it was told (and the images to have
    /// come), so that nothing is guessed about how long that takes.
    fn settle_at(&mut self, at: FrameAt) -> DrawList {
        let mut list = self.page.frame(at).list;
        for _ in 0..100 {
            assert!(self.page.module().flush(Duration::from_secs(30)));
            while self
                .page
                .images()
                .is_some_and(pencere_sandbox::Images::busy)
            {
                let _ = self.woken.recv_timeout(Duration::from_secs(1));
            }
            let drained = self.page.drain();
            if !drained.redraw && !self.page.animating() {
                // What the host was woken for is taken.
                while self.woken.try_recv().is_ok() {}
                return list;
            }
            list = self.page.frame(at).list;
        }
        panic!("the page never came to rest");
    }

    fn settle(&mut self) -> DrawList {
        self.settle_at(frame_at(0.0))
    }

    fn press_key(&mut self, key: char) {
        self.page.input(Input::Key {
            key: Key::Character(key),
            base: None,
            mods: Mods::default(),
        });
    }

    /// A left click at `at`, the host's points: pressed and let go.
    fn click(&mut self, at: Point) {
        self.page.input(Input::Press {
            at,
            button: Button::Left,
            mods: Mods::default(),
            count: 1,
        });
        self.page.input(Input::Release {
            at,
            button: Button::Left,
            mods: Mods::default(),
        });
    }

    /// Drains, as a host does when it is woken, until `what` holds of a drain: that drain.
    fn drain_until(&mut self, mut what: impl FnMut(&Drained, &mut Page) -> bool) -> Drained {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let _ = self.woken.recv_timeout(Duration::from_millis(100));
            let drained = self.page.drain();
            if what(&drained, &mut self.page) {
                return drained;
            }
            assert!(
                Instant::now() < deadline,
                "what was waited for never came: {drained:?}"
            );
        }
    }

    /// Nothing wakes the host for a while.
    fn quiet(&self) -> bool {
        self.woken.recv_timeout(Duration::from_millis(300)).is_err()
    }

    fn editor_text(&self) -> String {
        self.page
            .editor(Id::named("e"))
            .map(pencere_editor::Buffer::text)
            .unwrap_or_default()
    }
}

/// The words of the page as the module last made it.
fn page_words(page: &Page) -> Vec<String> {
    page.root()
        .map(|root| {
            root.fold()
                .into_iter()
                .filter_map(|node| match node.kind {
                    Kind::Text(words) => Some(words),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The words drawn in `list`.
fn drawn(list: &DrawList) -> Vec<String> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Paint::Text(run) => Some(run.text.clone()),
            _ => None,
        })
        .collect()
}

fn boxes(list: &DrawList) -> usize {
    list.items
        .iter()
        .filter(|item| matches!(item, Paint::Quad(_)))
        .count()
}

// --- A page that goes wrong ---------------------------------------------------------------------

/// The program's clock and the frames' are one: a host whose program reads another clock (one from
/// nought, while its frames are stamped with the system's) would have time stand still between
/// frames, and a debug build stops on it. A reading a little behind a frame (a frame stamped with
/// when it will be shown) is no mistake.
#[cfg(debug_assertions)]
#[test]
fn a_program_clock_behind_the_frames_is_a_mistake_a_debug_build_stops_on() {
    use pencere_sandbox::{Fault, Frame, Runner};
    use pencere_view::{Event, Laid, Reply, Size};

    struct FromNought;
    impl Program for FromNought {
        fn may_say(&self, _bytes: usize) -> bool {
            true
        }
        fn taken(&self, _bytes: usize) {}
        fn now(&self) -> Option<f64> {
            Some(0.5)
        }
    }
    /// A page that never comes: its module fails to start.
    struct Never;
    impl Runner for Never {
        fn render(&mut self, _size: Size, _now: f64, _reduce: bool) -> Result<Frame, Fault> {
            Err(Fault::Load("no page".to_owned()))
        }
        fn settle(&mut self) -> Result<bool, Fault> {
            Ok(false)
        }
        fn handle(&mut self, _event: Event) -> Result<Reply, Fault> {
            Ok(Reply::none())
        }
        fn lay_out(&mut self, _laid: Arc<Laid>) {}
    }
    let (wake, _woken) = woken();
    let program = Arc::new(FromNought);
    let mut page = Page::spawn::<Never>(
        || Err(Fault::Load("no page".to_owned())),
        Setup {
            program,
            ..setup(None)
        },
        wake,
    );
    let key = Input::Key {
        key: Key::Character('a'),
        base: None,
        mods: Mods::default(),
    };
    page.frame(frame_at(1.0));
    page.input(key);
    page.frame(frame_at(1000.0));
    let stopped = panic::catch_unwind(AssertUnwindSafe(|| page.input(key)));
    let why = stopped.expect_err("a debug build stops on another clock");
    let why = why
        .downcast_ref::<String>()
        .map(String::as_str)
        .unwrap_or_default();
    assert!(why.contains("must be one clock"), "{why}");
}

/// A script that makes an error ends its page with the error and the line it is on, which is what
/// the program is told, once.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_script_that_makes_an_error_ends_with_its_line_told_once() {
    let mut rig = script_rig("local ok = 1\nerror('no page for you', 0)");
    assert_eq!(
        rig.first().ended.map(|why| why.to_string()).as_deref(),
        Some("no page for you")
    );
    assert_eq!(rig.page.drain().ended, None);

    let mut rig = script_rig("local x = 1\nlocal y = = 2");
    let why = rig.first().ended.expect("a reason").to_string();
    assert!(why.starts_with("page.lua:2:"), "{why}");
}

// --- The page arrives, is drawn, and rests ------------------------------------------------------

/// A script's page: a line in its place until the interpreter has made it, then the page.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_scripts_page_is_a_line_until_it_comes_and_then_drawn() {
    let mut rig = script_rig(
        r#"return { render = function()
        return pencere.div():bg("raised1"):p(8):child(pencere.text("hello")):child(
            pencere.div():size(20, 20):bg("accent"))
    end }"#,
    );
    let starting = rig.page.frame(frame_at(0.0));
    assert_eq!(boxes(&starting.list), 0);
    assert_eq!(drawn(&starting.list), ["Starting the page\u{2026}"]);
    let drained = rig.first();
    assert!(drained.redraw && drained.ended.is_none(), "{drained:?}");
    let list = rig.page.frame(frame_at(0.1)).list;
    assert!(boxes(&list) >= 2, "the two boxes of the page");
    assert_eq!(drawn(&list), ["hello"]);
}

/// The container list, as the host shows it: the line that stands for the page until it arrives
/// (told to a screen reader, with no field), then the list, its field below the strip; a page at
/// rest asks nothing of the module and wakes nobody; the pointer over a row changes it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_scripts_container_list_is_drawn_then_at_rest_and_answers_the_pointer() {
    let mut rig = script_rig(include_str!("../../luau/examples/containers.lua"));
    let mut told: Vec<Outline> = Vec::new();
    // A line instead of a page yet, and the first frame does not wait for the interpreter.
    let began = Instant::now();
    let first = rig.page.frame(wide_at(0.0));
    assert_eq!(boxes(&first.list), 0);
    assert!(began.elapsed() < Duration::from_secs(1));
    told.extend(first.outline);
    let drained = rig.first();
    assert!(drained.redraw, "{drained:?}");
    assert_eq!(drained.ended, None);
    let shown = rig.page.frame(wide_at(0.1));
    assert!(boxes(&shown.list) > 100, "the rows and dots of the list");
    told.extend(shown.outline);
    let field = rig
        .page
        .fields()
        .first()
        .expect("room for the filter's field")
        .rect;
    assert!(field.y >= 32.0, "below the strip: {field:?}");
    rig.settle_at(wide_at(0.2));
    assert!(!rig.page.animating());
    for step in 0..3 {
        told.extend(rig.page.frame(wide_at(1.0 + f64::from(step))).outline);
    }
    assert!(rig.quiet(), "a page at rest woke the host");
    // The host is told where the fields are as they change: none before the page, the filter's
    // once it comes. In between, the line that stands for the page is read out, and has none.
    let mut places: Vec<Vec<Rect>> = told
        .iter()
        .map(|outline| outline.fields.iter().map(|f| f.rect).collect())
        .collect();
    places.dedup();
    assert_eq!(places, [Vec::new(), vec![field]]);
    assert!(
        told.iter().any(|outline| outline.fields.is_empty()
            && outline
                .accessible
                .iter()
                .any(|a| a.words == "Starting the page\u{2026}")),
        "the line that stands for the page is told to a screen reader: {told:?}"
    );

    // The pointer over a row: the page answers, changes, and the host is told.
    rig.page.input(Input::Move {
        at: Point::new(300.0, 32.0 + 150.0),
        mods: Mods::default(),
    });
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    let drained = rig.page.drain();
    assert!(drained.redraw);
    assert_eq!(drained.replies.len(), 1);
    assert!(
        drained.replies[0].pointer && drained.replies[0].reply.redraw,
        "a pointer move is the pointer's"
    );
}

/// The page of a script a program opened: it asks the program for what it shows, takes what the
/// program pushes, redraws once for it, and a page at rest after that wakes nobody; what is not one
/// of the program's messages changes nothing.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_page_asks_its_program_for_readings_takes_them_and_is_at_rest_after() {
    let mut rig = script_rig(include_str!("../../luau/examples/containers.lua"));
    rig.page.frame(wide_at(0.0));
    let drained = rig.first();
    // Said at its start, to a program that may be there: one message, a subscription.
    assert_eq!(
        drained.sent,
        [r#"{"subscribe":{"id":1,"topic":"stats"}}"#.to_owned()]
    );
    rig.settle_at(wide_at(0.1));

    // The program pushes a reading: the page changes, once, and nothing is said back.
    rig.page.message(
        r#"{"push":{"id":1,"value":{"readings":[{"name":"api","cpu":42.5,"memory":"130MiB","share":0.3}]}}}"#,
    );
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    let drained = rig.page.drain();
    assert!(drained.redraw, "{drained:?}");
    assert!(drained.sent.is_empty());
    rig.settle_at(wide_at(0.3));
    for step in 0..3 {
        rig.page.frame(wide_at(1.0 + f64::from(step)));
    }
    assert!(rig.quiet(), "a page at rest woke the host");

    // A message that is not one of the program's, or is for nobody: nothing changes.
    for noise in [
        "not json",
        r#"{"push":{"id":9,"value":{}}}"#,
        r#"{"response":{"id":1,"result":{}}}"#,
    ] {
        rig.page.message(noise);
    }
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    assert!(!rig.page.drain().redraw, "noise made the page change");
}

/// A key that does a command of the page is told to it as the command, and so is a command picked
/// from the host's list; the page's commands are in its outline, and a figure it draws is in the
/// list as one.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_key_that_does_a_command_is_the_command_and_a_canvas_is_a_figure() {
    let mut rig = script_rig(
        r#"local said = "nothing"
        return {
            render = function()
                return pencere.div()
                    :command("find", "Find", "cmd+f")
                    :child(pencere.text(said))
                    :child(pencere.canvas({ pencere.path():circle(10, 10, 8):fill("accent") }):size(20, 20))
            end,
            handle = function(event)
                said = event.type .. " " .. tostring(event.id or event.key)
                return true
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    let list = rig.settle();
    assert_eq!(
        list.items
            .iter()
            .filter(|item| matches!(item, Paint::Figure(_)))
            .count(),
        1,
        "the canvas is a figure"
    );
    let commands = rig.page.outline().commands.clone();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].title, "Find");

    let command = Mods {
        command: true,
        ..Mods::default()
    };
    rig.page.input(Input::Key {
        key: Key::Character('f'),
        base: None,
        mods: command,
    });
    rig.settle();
    assert_eq!(page_words(&rig.page), ["command find"]);
    rig.press_key('g');
    rig.settle();
    assert_eq!(page_words(&rig.page), ["key g"]);
    rig.page.command(Id::named("find"));
    rig.settle();
    assert_eq!(page_words(&rig.page), ["command find"]);
}

// --- Editors ------------------------------------------------------------------------------------

/// A page with an editor 200 points high below 40 of its own, and a line of what it was told: `l`
/// loads the editor and gives it the keyboard; an edit is read back from the text the host posted;
/// ⌘⏎ is a command of the page's.
const EDITOR_PAGE: &str = r#"local said = {}
local function note(words) said[#said + 1] = words end
return {
    render = function()
        return pencere.div():size_full()
            :command("run", "Run", "cmd+enter")
            :child(pencere.div():h(40))
            :child(pencere.editor("e", { gutter = false }):h(200):w(400))
            :child(pencere.text(table.concat(said, "|")))
    end,
    handle = function(event)
        if event.type == "key" and event.key == "l" then
            note("load")
            pencere.focus("e")
            pencere.tell_editor("e", { load = "hello\nworld" })
            return true
        elseif event.type == "edit" then
            note("edit " .. event.origin .. " " .. pencere.layout.editor_text("e", 1, pencere.layout.editor_length("e") + 1))
        elseif event.type == "focus" then
            note("focus " .. tostring(event.field))
        elseif event.type == "press" then
            note("press " .. (event.place and (event.place.editor .. "@" .. event.place.at) or "page"))
        elseif event.type == "command" then
            note("command " .. event.id)
        elseif event.type == "key" then
            note("key " .. event.key)
        end
        return true
    end,
}"#;

/// The editor's page, up and settled, its editor loaded and given the keyboard by `l`.
fn loaded(source: &str) -> Rig {
    let mut rig = script_rig(source);
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    rig.press_key('l');
    rig.settle();
    rig
}

/// A dead press (⌥E on a US keyboard, ⌥ and the comma on a Turkish one) is no command of the page's,
/// whatever the page binds (the bare comma), and the editor is told it as the system's text, to make an
/// accent of with the next key: the press of the comma that types one is the page's command.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_dead_press_is_the_editors_text_and_no_command_of_the_page() {
    let source = EDITOR_PAGE.replace(
        ":command(\"run\", \"Run\", \"cmd+enter\")",
        ":command(\"run\", \"Run\", \"cmd+enter\"):command(\"comma\", \"Comma\", \",\")",
    );
    let mut rig = loaded(&source);
    assert_eq!(rig.page.editors().focused(), Some(Id::named("e")));
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    let dead = Press::new(Key::Dead(','), alt).with_base(',');
    assert_eq!(rig.page.key(dead), Route::Type);
    assert!(matches!(
        rig.page
            .key(Press::new(Key::Character(','), Mods::default())),
        Route::Command(_)
    ));
}

/// The page's editor: a reply loads it and gives it the keyboard, the frame draws its lines in its
/// room; the host's keys and text reach it, the page reads the edit from the text posted before it
/// is told; the page's command comes first.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_pages_editor_is_loaded_by_its_reply_drawn_and_typed_into() {
    let mut rig = script_rig(EDITOR_PAGE);
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    assert_eq!(rig.page.editors().focused(), None);
    // `l` is the page's while no editor has the keyboard.
    assert_eq!(
        rig.page
            .key(Press::new(Key::Character('l'), Mods::default())),
        Route::NotEditor
    );
    let list = rig.settle();
    assert_eq!(rig.editor_text(), "hello\nworld");
    assert_eq!(rig.page.editors().focused(), Some(Id::named("e")));
    let words = drawn(&list);
    assert!(words.iter().any(|w| w == "hello"), "{words:?}");
    assert!(words.iter().any(|w| w == "world"), "{words:?}");
    assert!(
        list.items
            .iter()
            .all(|item| !matches!(item, Paint::Editor(_))),
        "every editor's place is filled"
    );
    // A character types (the host's system says what), and the page reads it back.
    assert_eq!(
        rig.page
            .key(Press::new(Key::Character('x'), Mods::default())),
        Route::Type
    );
    rig.page.editors().type_text("x");
    rig.settle();
    assert_eq!(rig.editor_text(), "xhello\nworld");
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("edit person xhello\nworld"), "{said}");
    // ⌥ types what it makes (⌥Q on a Turkish keyboard).
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    assert_eq!(
        rig.page.key(Press::new(Key::Character('@'), alt)),
        Route::Type
    );
    // The editor's own keys; the pasteboard is the host's.
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    assert_eq!(
        rig.page.key(Press::new(Key::Character('a'), command)),
        Route::Done
    );
    assert_eq!(
        rig.page.key(Press::new(Key::Character('c'), command)),
        Route::Copy("xhello\nworld".into())
    );
    assert_eq!(
        rig.page.key(Press::new(Key::Character('v'), command)),
        Route::Paste
    );
    rig.page.editors().paste("pasted");
    rig.settle();
    assert_eq!(rig.editor_text(), "pasted");
    assert_eq!(
        rig.page.key(Press::new(Key::Character('z'), command)),
        Route::Done
    );
    rig.settle();
    assert_eq!(rig.editor_text(), "xhello\nworld");
    // The page's command for a key comes before the editor's.
    assert_eq!(
        rig.page.key(Press::new(Key::Enter, command)),
        Route::Command(Id::named("run"))
    );
    rig.settle();
    assert!(page_words(&rig.page).join(" ").contains("command run"));
    // Esc with one caret is the page's, told as a key.
    assert_eq!(
        rig.page.key(Press::new(Key::Escape, Mods::default())),
        Route::Page
    );
    rig.settle();
    assert!(page_words(&rig.page).join(" ").contains("key escape"));
}

/// What an input method composes is in the document until it is done, and it asks where the caret
/// is in the host's points and what is around it, in units of UTF-16; a press ends what it composes.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn an_input_method_composes_in_the_editor_and_is_answered_in_units_of_utf16() {
    let mut rig = loaded(EDITOR_PAGE);
    let mut editors = rig.page.editors();
    assert_eq!(editors.selected(), Some((0, 0)));
    editors.compose("k", (1, 0), None);
    assert_eq!(editors.marked(), Some((0, 1)));
    assert_eq!(
        editors.key(Press::new(Key::Down, Mods::default())),
        Route::Type
    );
    editors.compose("か", (1, 0), None);
    editors.type_text("か");
    rig.settle();
    let mut editors = rig.page.editors();
    assert_eq!(editors.marked(), None);
    assert_eq!(editors.selected(), Some((1, 0)));
    assert_eq!(editors.text(0, 3).as_deref(), Some("かhe"));
    assert_eq!(editors.length(), Some(12));
    // The caret's box: in the editor's room, below the strip and the page's own 40 points.
    let caret = editors.rect(1).expect("a caret");
    assert!(
        caret.y >= 32.0 + 40.0 && caret.y < 32.0 + 240.0,
        "{caret:?}"
    );
    assert!(caret.h > 0.0, "{caret:?}");
    // What is under a point of the host's, there.
    let under = Point::new(caret.x + 0.5, caret.y + caret.h / 2.0);
    assert_eq!(editors.index_at(under), Some(1));
    let (text, selected) = editors.contents(Id::named("e")).expect("contents");
    assert_eq!((text.as_str(), selected), ("かhello\nworld", (1, 0)));
    assert_eq!(rig.editor_text(), "かhello\nworld");
    // A press ends what is composed: it stays, as typed.
    rig.page.editors().compose("x", (1, 0), None);
    assert!(rig.page.editors().marked().is_some());
    rig.click(under);
    assert_eq!(rig.page.editors().marked(), None);
    rig.settle();
    assert_eq!(rig.editor_text(), "かxhello\nworld");
}

/// The height of a line of the editor, points (one pixel to a point in these tests).
fn editors_line_height(page: &Page) -> f32 {
    let laid = page.laid().expect("laid out");
    let room = laid.editors().into_iter().next().expect("the room");
    room.font.size * 1.25
}

/// A press in the editor is the editor's — it takes the keyboard and puts the caret — and the page
/// hears it with the place under it; a press elsewhere on the page gives the keyboard back to the
/// page.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_press_in_an_editor_puts_its_caret_and_one_elsewhere_takes_the_keyboard_back() {
    let mut rig = loaded(EDITOR_PAGE);
    rig.press_key('l');
    rig.settle();
    // The keyboard back to the page by a press below the editor, then into it by one on the
    // second line (the host's points: the strip is 32 high, the room starts 40 below it).
    rig.click(Point::new(500.0, 32.0 + 300.0));
    rig.settle();
    assert_eq!(rig.page.editors().focused(), None);
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("focus nil|press page"), "{said}");
    let line = editors_line_height(&rig.page);
    rig.click(Point::new(390.0, 32.0 + 40.0 + line * 1.5 + 4.0));
    rig.settle();
    assert_eq!(rig.page.editors().focused(), Some(Id::named("e")));
    // At the end of the second line: "hello\n" is 6, "world" 5.
    assert_eq!(rig.page.editors().selected(), Some((11, 0)));
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("focus e|press e@12"), "{said}");
}

/// A caret moved out of the room is brought into view by the host's scrolling of the room, and the
/// page is told the lines in view; the caret blinks on the frames' clock, which is all a page at
/// rest with an editor that has the keyboard wants a frame for.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn the_caret_is_kept_in_view_by_the_rooms_scrolling_and_blinks_at_rest() {
    let long: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let source = EDITOR_PAGE
        .replace(r#"load = "hello\nworld""#, &format!("load = {long:?}"))
        .replace(
            r#"elseif event.type == "command" then"#,
            r#"elseif event.type == "viewport" then
            note("viewport " .. event.first .. "-" .. event.last)
        elseif event.type == "command" then"#,
        );
    let mut rig = loaded(&source);
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    assert_eq!(rig.page.key(Press::new(Key::Down, command)), Route::Done);
    rig.settle();
    let offset = rig
        .page
        .laid()
        .and_then(|laid| laid.scroll_extent(Id::named("e")))
        .map(|extent| extent.offset.y)
        .expect("the room scrolls");
    assert!(offset > 0.0, "the room is scrolled to the caret: {offset}");
    let said = page_words(&rig.page).join(" ");
    let told = said
        .rsplit("viewport ")
        .next()
        .and_then(|lines| lines.split(['-', '|']).nth(1))
        .and_then(|last| last.trim().parse::<usize>().ok());
    assert!(told.is_some_and(|last| last >= 60), "{said}");
    // At rest: no frame is asked for but the caret's next blink.
    assert!(!rig.page.animating());
    assert_eq!(rig.page.wake_at(), Some(0.5));
}

/// The caret blinks as the options of the editor that has the keyboard say (`blink`, `blink_interval`,
/// `blink_for`) on the frames' clock, and while the window does not have the keyboard it is what
/// `unfocused` says and does not blink.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn the_caret_blinks_as_the_editors_options_say_and_is_what_they_say_away_from_the_keyboard() {
    let with = |caret: &str| {
        EDITOR_PAGE.replace(
            "{ gutter = false }",
            &format!("{{ gutter = false, caret = {caret} }}"),
        )
    };
    // The caret's quads of the page's last frame: by its colour, the theme's cursor.
    let drawn = |rig: &mut Rig, now: f64| {
        let painted = rig.page.frame(frame_at(now));
        painted
            .list
            .items
            .iter()
            .filter_map(|item| match item {
                Paint::Quad(quad)
                    if quad.fill.and_then(|fill| fill.role()) == Some(Role::Cursor)
                        || quad
                            .border
                            .is_some_and(|border| border.color.role() == Some(Role::Cursor)) =>
                {
                    Some(quad.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The default: lit, dark a half second after, and a frame for the next change.
    let mut rig = loaded(&with("{}"));
    assert_eq!(drawn(&mut rig, 0.0).len(), 1);
    assert_eq!(rig.page.wake_at(), Some(0.5));
    assert!(drawn(&mut rig, 0.5).is_empty(), "dark");
    assert_eq!(drawn(&mut rig, 1.0).len(), 1, "lit again");
    // A quarter of a second, for a second.
    let mut rig = loaded(&with("{ blink_interval = 0.25, blink_for = 1 }"));
    assert_eq!(drawn(&mut rig, 0.0).len(), 1);
    assert_eq!(rig.page.wake_at(), Some(0.25));
    assert!(drawn(&mut rig, 0.25).is_empty());
    assert!(drawn(&mut rig, 0.75).is_empty());
    assert_eq!(
        drawn(&mut rig, 1.0).len(),
        1,
        "lit and still after a second"
    );
    assert_eq!(rig.page.wake_at(), None);
    // No blinking: lit, and no frame asked for.
    let mut rig = loaded(&with("{ blink = false }"));
    assert_eq!(drawn(&mut rig, 0.0).len(), 1);
    assert_eq!(drawn(&mut rig, 3.3).len(), 1);
    assert_eq!(rig.page.wake_at(), None);
    // Away from the keyboard: hidden, hollow (an outline for a block) and solid; none blinks.
    for (caret, shows, outline) in [
        (r#"{ shape = "block" }"#, false, false),
        (r#"{ shape = "block", unfocused = "hollow" }"#, true, true),
        (r#"{ shape = "block", unfocused = "solid" }"#, true, false),
        (r#"{ shape = "bar", unfocused = "hollow" }"#, true, false),
    ] {
        let mut rig = loaded(&with(caret));
        rig.page.set_active(false);
        let quads = drawn(&mut rig, 0.7);
        assert_eq!(quads.len(), usize::from(shows), "{caret}");
        assert_eq!(
            quads.first().is_some_and(|quad| quad.fill.is_none()),
            outline,
            "{caret}"
        );
        assert_eq!(rig.page.wake_at(), None, "{caret}: it does not blink away");
        rig.page.set_active(true);
        assert_eq!(drawn(&mut rig, 1.0).len(), 1, "{caret}: back, and lit");
    }
    // Reduce Motion: lit and still.
    let mut rig = loaded(&with("{}"));
    let painted = rig.page.frame(FrameAt {
        reduce_motion: true,
        ..frame_at(0.6)
    });
    assert!(painted.list.items.iter().any(|item| matches!(
        item,
        Paint::Quad(quad) if quad.fill.and_then(|fill| fill.role()) == Some(Role::Cursor)
    )));
    assert_eq!(rig.page.wake_at(), None);
}

/// A page the module makes again that is the page it made is not laid out again: what a reply or a
/// timer that changed nothing the page shows asks for is a page, and the layout the page has is its
/// own. A page that shows what changed is.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_page_made_again_that_is_the_page_it_was_is_not_laid_out_again() {
    let page = |shows: &str| {
        format!(
            r#"local presses = 0
return {{
    render = function()
        return pencere.div():size_full()
            :child(pencere.text({shows}))
            :child(pencere.div():h(40):w(100))
    end,
    handle = function(event)
        if event.type == "key" then
            presses = presses + 1
        end
        return true
    end,
}}"#
        )
    };
    let mut rig = script_rig(&page(r#""the same""#));
    rig.page.frame(frame_at(0.0));
    rig.first();
    let shown = rig.settle();
    let (taken, laid) = rig.page.counts();
    rig.press_key('a');
    rig.press_key('b');
    let after = rig.settle();
    let (taken_after, laid_after) = rig.page.counts();
    assert!(taken_after > taken, "the page was made again");
    assert_eq!(laid_after, laid, "and not laid out again");
    assert_eq!(after, shown, "what is drawn is what was");
    // The layout it did not do is the one it would: laid out anew (the host's measure said again),
    // the page is the same.
    rig.page.set_measure(Box::new(Even));
    assert_eq!(rig.settle(), shown);
    assert!(rig.page.counts().1 > laid_after, "that did lay it out");
    // So is motion reduced: a spinner stands still when it is, and runs when it is not.
    let laid_before = rig.page.counts().1;
    rig.settle_at(FrameAt {
        reduce_motion: true,
        ..frame_at(0.0)
    });
    assert!(
        rig.page.counts().1 > laid_before,
        "laid out for motion reduced"
    );

    // A page that shows the key is laid out for each page the key makes.
    let mut rig = script_rig(&page("tostring(presses)"));
    rig.page.frame(frame_at(0.0));
    rig.first();
    let shown = rig.settle();
    let (_, laid) = rig.page.counts();
    rig.press_key('a');
    let after = rig.settle();
    assert!(rig.page.counts().1 > laid, "laid out");
    assert_ne!(after, shown);
}

/// A page with a chip that a key changes: `chip` is what the script says of it (its look, which
/// `on` changes) and `motion` how a change of it moves.
fn chip_page(chip: &str, motion: &str) -> String {
    format!(
        r#"local on = false
return {{
    render = function()
        return pencere.div():size_full():child(
            pencere.div():id("chip"){chip}:motion({{ seconds = 0.5, {motion} }}))
    end,
    handle = function(event)
        if event.type == "key" then on = not on end
        return true
    end,
}}"#
    )
}

/// The frames of a change over its time (a key changes the chip at 1.0, the frames follow every
/// 0.05 s; with no `key`, the page just runs): their draw lists, and how many times the page was laid
/// out for them. `forced`: it is laid out for every frame, as a page that moves was before.
fn frames_of_a_change(script: &str, key: bool, forced: bool) -> (Vec<DrawList>, usize) {
    let mut rig = script_rig(script);
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.page.frame(frame_at(0.0));
    if key {
        rig.press_key('a');
        rig.first();
    }
    let laid = rig.page.counts().1;
    let lists = (0..15)
        .map(|step| {
            if forced {
                rig.page.set_measure(Box::new(Even));
            }
            rig.page.frame(frame_at(1.0 + f64::from(step) * 0.05)).list
        })
        .collect();
    (lists, rig.page.counts().1 - laid)
}

/// A change that only paints (a fill, a turn) is drawn at each frame of its time on the layout the
/// page has, as it would be drawn on one made for the frame; one that takes room (a width in points,
/// the colour of the words, which are laid out in it) lays the page out for every frame.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_change_that_only_paints_lays_the_page_out_once_and_one_that_takes_room_at_every_frame() {
    let paints = [
        (
            "fill",
            chip_page(
                r#":size(100, 40):bg(on and "accent" or "dim")"#,
                "color = true",
            ),
            true,
        ),
        (
            "opacity",
            chip_page(
                r#":size(100, 40):bg("accent"):opacity(on and 1 or 0.2)"#,
                "opacity = true",
            ),
            true,
        ),
        (
            "spin",
            r#"return {
    render = function()
        return pencere.div():size_full():child(
            pencere.canvas({ pencere.path():move_to(10, 0):line_to(10, 5):stroke(1, "accent") })
                :size(20, 20):motion({ spin = 0.5 }))
    end,
}"#
            .to_owned(),
            false,
        ),
    ];
    for (name, script, key) in paints {
        let (lists, laid) = frames_of_a_change(&script, key, false);
        let (forced, forced_laid) = frames_of_a_change(&script, key, true);
        assert_eq!(
            laid,
            usize::from(key),
            "{name}: laid out for the change, not for the frames"
        );
        assert_eq!(
            forced_laid,
            lists.len(),
            "{name}: the frames laid out for each are the ones to compare"
        );
        assert_eq!(
            lists, forced,
            "{name}: what is drawn on the layout there is is what a layout would draw"
        );
        assert_ne!(lists[1], lists[7], "{name}: it moves");
    }
    let room = [
        (
            "width",
            chip_page(r#":h(40):w(on and 160 or 100):bg("accent")"#, "size = true"),
        ),
        (
            "words",
            chip_page(
                r#":size(100, 40):color(on and "accent" or "dim"):child(pencere.text("words"))"#,
                "color = true",
            ),
        ),
    ];
    for (name, script) in room {
        let (lists, laid) = frames_of_a_change(&script, true, false);
        let (forced, _) = frames_of_a_change(&script, true, true);
        // Every frame of its half second, and the one it ends on; then the layout it has is the page.
        assert!(
            (10..=12).contains(&laid),
            "{name}: laid out for every frame: {laid}"
        );
        assert_eq!(lists, forced, "{name}");
        assert_ne!(lists[1], lists[7], "{name}: it moves");
    }
}

/// A letter typed into an editor is told the page as the change of its text and the move of its
/// carets, and it is one page for both, not one for each: the page the module makes (and the host lays
/// out and draws) is the one that shows what both said, the one a page made at once would be.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_letter_typed_into_an_editor_is_one_page_that_shows_what_both_events_said() {
    for pattern in [
        "local said = {}",
        "return pencere.div():size_full()",
        "pencere.text(table.concat(said, \"|\"))",
        "elseif event.type == \"edit\" then",
    ] {
        assert!(EDITOR_PAGE.contains(pattern), "the page has {pattern}");
    }
    let counting = EDITOR_PAGE
        .replace("local said = {}", "local said = {}\nlocal renders = 0")
        .replace(
            "return pencere.div():size_full()",
            "renders = renders + 1\n        return pencere.div():size_full()",
        )
        .replace(
            "pencere.text(table.concat(said, \"|\"))",
            "pencere.text(table.concat(said, \"|\") .. \" renders \" .. renders)",
        )
        .replace(
            "elseif event.type == \"edit\" then",
            "elseif event.type == \"selection\" then\n            note(\"selection\")\n        elseif event.type == \"edit\" then",
        );
    // What the page says and how many times it was made, from the words of the page.
    let shown = |rig: &Rig| {
        let words = page_words(&rig.page).join(" ");
        let (said, renders) = words.rsplit_once(" renders ").expect("the render count");
        (
            said.to_owned(),
            renders.trim().parse::<u32>().expect("a count"),
        )
    };
    let mut rig = loaded(&counting);
    let (_, before) = shown(&rig);
    let made = rig.page.module().renders();
    assert_eq!(
        rig.page
            .key(Press::new(Key::Character('x'), Mods::default())),
        Route::Type
    );
    rig.page.editors().type_text("x");
    rig.settle();
    let (said, after) = shown(&rig);
    assert_eq!(after - before, 1, "one page for the letter: {said}");
    assert_eq!(
        rig.page.module().renders() - made,
        1,
        "and the module made no other that the page did not take"
    );
    assert!(
        said.ends_with("edit person xhello\nworld|selection"),
        "the page shows both: {said}"
    );
    // A page made at once is the same page.
    rig.page
        .module()
        .render(pencere_view::Size::new(800.0, 600.0), 0.0, false);
    rig.settle();
    let (again, last) = shown(&rig);
    assert_eq!(last - after, 1);
    assert_eq!(again, said);
}

/// A caret goes from a place to another as the editor's `motion` says, on the frames' clock: at once
/// (`snap`), over 0.18 seconds (`ease`) or as a spring with no overshoot; the page is not asked for a
/// frame of its own while it does, the caret is lit, and with Reduce Motion it is at its place at once.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_caret_glides_as_the_options_say_without_asking_the_page_for_a_frame() {
    let with = |motion: &str| {
        EDITOR_PAGE
            .replace(
                "{ gutter = false }",
                &format!("{{ gutter = false, caret = {{ motion = {motion} }} }}"),
            )
            .replace("local said = {}", "local said = {}\nlocal renders = 0")
            .replace(
                "return pencere.div():size_full()",
                "renders = renders + 1\n        return pencere.div():size_full()",
            )
            .replace(
                "pencere.text(table.concat(said, \"|\"))",
                "pencere.text(table.concat(said, \"|\") .. \" renders \" .. renders)",
            )
    };
    let renders = |rig: &Rig| {
        page_words(&rig.page)
            .join(" ")
            .rsplit("renders ")
            .next()
            .and_then(|n| n.trim().split(['|', ' ']).next().map(str::to_owned))
            .and_then(|n| n.parse::<u32>().ok())
            .expect("the render count")
    };
    // Where the caret is drawn across, in the frame at `now`.
    let caret_x = |rig: &mut Rig, now: f64, still: bool| {
        let painted = rig.page.frame(FrameAt {
            reduce_motion: still,
            ..frame_at(now)
        });
        painted.list.items.iter().find_map(|item| match item {
            Paint::Quad(quad) if quad.fill.and_then(|fill| fill.role()) == Some(Role::Cursor) => {
                Some(quad.rect.x)
            }
            _ => None,
        })
    };
    let right = |rig: &mut Rig| {
        assert_eq!(
            rig.page.key(Press::new(Key::Right, Mods::default())),
            Route::Done
        );
    };
    // Snap, the default: at its place in the frame after the key.
    let mut rig = loaded(&with(r#""snap""#));
    let start = caret_x(&mut rig, 0.0, false).expect("a caret");
    right(&mut rig);
    let place = caret_x(&mut rig, 1.0, false).expect("a caret");
    assert!(place > start);
    assert!(!rig.page.animating());
    // Ease: where it was, between, there; and no frame asked for after.
    let mut rig = loaded(&with(r#""ease""#));
    let start = caret_x(&mut rig, 0.0, false).expect("a caret");
    right(&mut rig);
    assert_eq!(caret_x(&mut rig, 1.0, false), Some(start), "where it was");
    // The key's events made the page again; the glide's frames do not.
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    rig.page.drain();
    rig.page.frame(frame_at(1.0));
    let before = renders(&rig);
    assert!(rig.page.animating(), "frames for it");
    let between = caret_x(&mut rig, 1.09, false).expect("a caret");
    assert!(
        between > start && between < place,
        "{start} {between} {place}"
    );
    assert_eq!(caret_x(&mut rig, 1.18, false), Some(place));
    assert!(!rig.page.animating(), "no more frames");
    assert_eq!(
        renders(&rig),
        before,
        "the page is not asked for a frame of its own"
    );
    // Lit the whole way, though a half second of the blink would have made it dark.
    right(&mut rig);
    for step in 0..30 {
        let at = caret_x(&mut rig, 3.0 + f64::from(step) * 0.016, false);
        assert!(at.is_some(), "lit at step {step}");
    }
    // A spring: never past its place, and at it before the belt.
    let mut rig = loaded(&with(r#"{ spring = 30 }"#));
    let start = caret_x(&mut rig, 0.0, false).expect("a caret");
    right(&mut rig);
    let mut last = caret_x(&mut rig, 1.0, false).expect("a caret");
    assert_eq!(last, start);
    let mut now = 1.0;
    while rig.page.animating() {
        now += 1.0 / 60.0;
        let at = caret_x(&mut rig, now, false).expect("a caret");
        assert!(at <= place + 1e-3 && at >= last - 1e-3, "{at} {last}");
        last = at;
        assert!(now < 1.8, "settles inside the belt");
    }
    assert_eq!(last, place);
    // Reduce Motion: at its place at once.
    let mut rig = loaded(&with(r#""spring""#));
    caret_x(&mut rig, 0.0, false);
    right(&mut rig);
    assert_eq!(caret_x(&mut rig, 1.0, true), Some(place));
    assert!(!rig.page.animating());
    // A caret the page puts in a place that is out of the room is there at once (the room scrolls).
    let long: String = (0..60).map(|n| format!("line {n}\n")).collect();
    let source = with(r#""ease""#).replace(r#"load = "hello\nworld""#, &format!("load = {long:?}"));
    let mut rig = loaded(&source);
    caret_x(&mut rig, 0.0, false);
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    assert_eq!(rig.page.key(Press::new(Key::Down, command)), Route::Done);
    caret_x(&mut rig, 1.0, false);
    assert!(
        !rig.page.animating(),
        "a caret that goes out of the room does not glide"
    );
}

/// A block caret that glides shows the text it passes over from the first frame of the glide, as a
/// terminal's block cursor does: every row the moving box reaches has its text drawn on it, cut at
/// the box, in the caret's text colour. At rest the one character under it is drawn as ever.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_block_caret_that_glides_shows_the_text_it_covers_from_the_first_frame() {
    let page = EDITOR_PAGE
        .replace(
            "{ gutter = false }",
            r#"{ gutter = false, caret = { shape = "block", blink = false, motion = { spring = 30 } } }"#,
        )
        .replace(r#"load = "hello\nworld""#, r#"load = "hello world\nsecond""#);
    // The caret's box, and the runs of text drawn in the caret's text colour (the background), in
    // the frame at `now`.
    let frame = |rig: &mut Rig, now: f64| {
        let painted = rig.page.frame(frame_at(now));
        let caret = painted.list.items.iter().find_map(|item| match item {
            Paint::Quad(quad) if quad.fill.and_then(|fill| fill.role()) == Some(Role::Cursor) => {
                Some(quad.rect)
            }
            _ => None,
        });
        let on_it: Vec<(String, Rect)> = painted
            .list
            .items
            .iter()
            .filter_map(|item| match item {
                Paint::Text(run) if run.color.role() == Some(Role::Background) => {
                    Some((run.text.clone(), run.clip.rect))
                }
                _ => None,
            })
            .collect();
        (caret.expect("a caret"), on_it)
    };
    let mut rig = loaded(&page);
    // At rest on the first character: that one alone, cut at the box.
    let (rest, on_it) = frame(&mut rig, 0.0);
    assert_eq!(on_it.len(), 1, "{on_it:?}");
    assert_eq!(on_it[0].0, "h");
    assert_eq!(on_it[0].1, on_it[0].1.intersect(rest));
    // Four steps right: the box starts where it was and glides across "ello".
    for _ in 0..4 {
        assert_eq!(
            rig.page.key(Press::new(Key::Right, Mods::default())),
            Route::Done
        );
    }
    let (first, on_it) = frame(&mut rig, 1.0);
    assert_eq!(first.x, rest.x, "the first frame is where it was");
    assert!(rig.page.animating());
    assert!(
        on_it.iter().any(|(text, _)| text == "h"),
        "the letter it covers shows on the first frame: {on_it:?}"
    );
    // Mid-glide: the box is between, and the letters it overlaps show, each cut at the box.
    let mut now = 1.0;
    let mut seen = std::collections::BTreeSet::new();
    while rig.page.animating() {
        now += 1.0 / 60.0;
        let (moving, on_it) = frame(&mut rig, now);
        assert!(!on_it.is_empty(), "text on the box at {now}: {moving:?}");
        for (text, clip) in &on_it {
            assert_eq!(*clip, clip.intersect(moving), "{text} is cut at the box");
            seen.insert(text.clone());
        }
        assert!(now < 1.8, "settles inside the belt");
    }
    for letter in ["h", "e", "l", "o"] {
        assert!(
            seen.contains(letter),
            "{letter} shows while it glides: {seen:?}"
        );
    }
    // At rest on "o": as before, that one character.
    let (place, on_it) = frame(&mut rig, now + 1.0);
    assert!(place.x > rest.x);
    assert_eq!(on_it.len(), 1, "{on_it:?}");
    assert_eq!(on_it[0].0, "o");
    // Down a row and back: the box reaches both rows while it goes, each row's text cut at it.
    assert_eq!(
        rig.page.key(Press::new(Key::Down, Mods::default())),
        Route::Done
    );
    let (_, on_it) = frame(&mut rig, now + 2.0);
    assert!(on_it.iter().any(|(text, _)| text == "o"), "{on_it:?}");
    let (_, on_it) = frame(&mut rig, now + 2.0 + 1.0 / 60.0);
    assert!(!on_it.is_empty(), "{on_it:?}");
}

/// On a screen of two pixels to a point, the page drawn half as large again as its own size: the
/// caret's box an input method is told and the place under a point are each other's, a press there
/// puts the caret there, and a press below the room gives the keyboard back.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn an_editor_answers_in_the_hosts_points_at_any_scale_and_zoom() {
    let mut rig = script_rig(EDITOR_PAGE);
    rig.page.set_zoom(1.5);
    let at = FrameAt {
        size: (1600, 1200),
        scale: 2.0,
        now: 0.0,
        reduce_motion: false,
    };
    rig.page.frame(at);
    rig.first();
    rig.settle_at(at);
    rig.press_key('l');
    rig.settle_at(at);
    assert_eq!(rig.page.editors().focused(), Some(Id::named("e")));
    let middle = |rect: Rect| Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    for k in [0, 3, 6, 8, 11] {
        let mut editors = rig.page.editors();
        let caret = editors.rect(k).expect("a caret");
        assert!(
            caret.y >= 32.0 + 40.0 * 1.5,
            "below the strip and 40 points: {caret:?}"
        );
        assert_eq!(editors.index_at(middle(caret)), Some(k), "{caret:?}");
    }
    let eighth = rig.page.editors().rect(8).expect("a caret");
    rig.click(middle(eighth));
    rig.settle_at(at);
    assert_eq!(rig.page.editors().selected(), Some((8, 0)));
    let room = {
        let laid = rig.page.laid().expect("laid out");
        let room = laid.editors().into_iter().next().expect("the room").rect;
        rig.page.placement().to_host(room)
    };
    rig.click(Point::new(room.x + 10.0, room.y + room.h + 5.0));
    rig.settle_at(at);
    assert_eq!(rig.page.editors().focused(), None, "{room:?}");
}

/// An editor whose long lines wrap comes to rest like any page: its room's width is what its rows
/// are, and nothing is laid out again for ever.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn an_editor_of_wrapped_lines_comes_to_rest() {
    let long: String = (0..40)
        .map(|n| format!("{n} {}\n", "word ".repeat(60)))
        .collect();
    let source = EDITOR_PAGE
        .replace("{ gutter = false }", "{ gutter = false, wrap = true }")
        .replace(r#"load = "hello\nworld""#, &format!("load = {long:?}"));
    let mut rig = loaded(&source);
    assert!(rig.editor_text().starts_with("0 word"));
    let extent = rig
        .page
        .laid()
        .and_then(|laid| laid.scroll_extent(Id::named("e")))
        .expect("the room scrolls");
    assert!(extent.content.w <= extent.view.w + 0.5, "{extent:?}");
    assert!(extent.content.h > extent.view.h, "{extent:?}");
    for step in 0..3 {
        rig.page.frame(frame_at(0.1 * f64::from(step)));
        assert!(!rig.page.animating(), "frame {step} asked for another");
    }
}

// --- Wakes --------------------------------------------------------------------------------------

/// A page that notes each wake it is given (`woke` and the time), drawn as one line of what it
/// noted: `w` asks to be woken in 2 seconds and `f` in 20, `a` asks for 0 and every wake after asks
/// for 0 again; `d` and `e` have the page ask to be drawn again at 500 and at 250 (`render`'s own
/// time, not a wake).
const WAKE_PAGE: &str = r#"local said = {}
local again = nil
local draw_at = nil
return {
    render = function()
        return pencere.text(table.concat(said, "|")), false, draw_at
    end,
    handle = function(event)
        if event.type == "key" then
            if event.key == "w" then pencere.time.wake(2); return false end
            if event.key == "f" then pencere.time.wake(20); return false end
            if event.key == "a" then again = 0; pencere.time.wake(0); return false end
            if event.key == "d" then draw_at = 500; return true end
            if event.key == "e" then draw_at = 250; return true end
        elseif event.type == "wake" then
            said[#said + 1] = "woke " .. event.now
            if again then pencere.time.wake(again) end
            return true
        end
        return false
    end,
}"#;

/// The wakes the page noted, in order.
fn wakes_noted(page: &Page) -> Vec<String> {
    page_words(page)
        .join("|")
        .split('|')
        .filter(|said| !said.is_empty())
        .map(str::to_owned)
        .collect()
}

fn wake_rig() -> Rig {
    let mut rig = script_rig(WAKE_PAGE);
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    rig
}

/// A page at rest that asks nothing has no time to be drawn or woken at, and its drain has none to
/// tell. A reply that asks to be woken is told by the drain though nothing is to be drawn; the
/// frames before the time do not wake the page, and the first at or after it does, once. The module
/// counts the seconds from its own clock (the frame's time and what passed since), so the times the
/// frames are given are well before and well after the one asked.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_wake_a_reply_asks_is_given_at_the_first_frame_at_its_time_and_a_page_at_rest_asks_none() {
    let mut rig = wake_rig();
    assert_eq!(rig.page.wake_at(), None, "a page at rest asks for no frame");
    assert!(!rig.page.animating());
    let drained = rig.page.drain();
    assert!(!drained.wake && !drained.redraw, "{drained:?}");

    rig.press_key('w');
    let drained = rig.drain_until(|drained, _| drained.wake);
    assert!(!drained.redraw, "a wake alone is not a frame: {drained:?}");
    assert!(rig.page.wake_at().is_some(), "the time to wake the page at");
    // The kit's timers count a wake asked outside a wake from the next one, which it asks for at
    // once: the frame at 50 wakes the kit, and it asks for the page's time from there.
    rig.settle_at(frame_at(50.0));
    assert!(
        wakes_noted(&rig.page).is_empty(),
        "{:?}",
        wakes_noted(&rig.page)
    );
    let due = rig.page.wake_at().expect("the page's own time");
    assert!((51.9..52.1).contains(&due), "{due}");
    rig.settle_at(frame_at(51.0));
    assert!(wakes_noted(&rig.page).is_empty(), "not before its time");
    rig.settle_at(frame_at(100.0));
    assert_eq!(wakes_noted(&rig.page), ["woke 100"]);
    // The wake that came is gone, and the page asked no other.
    assert_eq!(rig.page.wake_at(), None);
    let drained = rig.page.drain();
    assert!(!drained.wake, "{drained:?}");
}

/// Of the time the page asks to be drawn at and the one it asks to be woken at, the earliest is the
/// one its frame is asked at, whichever of the two it is.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn of_the_time_a_page_is_drawn_at_and_the_one_it_is_woken_at_the_earliest_is_asked() {
    let mut rig = wake_rig();
    rig.press_key('d');
    rig.settle();
    assert_eq!(rig.page.wake_at(), Some(500.0));
    // A wake in 2 seconds is before it (counted from the wake the kit asks for at once, at 100).
    rig.press_key('w');
    rig.drain_until(|drained, _| drained.wake);
    rig.settle_at(frame_at(100.0));
    let due = rig.page.wake_at().expect("a time");
    assert!((101.9..102.1).contains(&due), "{due}");
    rig.settle_at(frame_at(200.0));
    assert_eq!(wakes_noted(&rig.page), ["woke 200"]);
    assert_eq!(
        rig.page.wake_at(),
        Some(500.0),
        "the wake is gone, the frame's time stays"
    );
    // A frame's time at 250 is before a wake in 20 seconds from 240.
    rig.press_key('e');
    rig.settle_at(frame_at(200.0));
    assert_eq!(rig.page.wake_at(), Some(250.0));
    rig.press_key('f');
    rig.drain_until(|drained, _| drained.wake);
    rig.settle_at(frame_at(240.0));
    assert_eq!(rig.page.wake_at(), Some(250.0));
    assert_eq!(wakes_noted(&rig.page), ["woke 200"]);
}

/// A page that asks to be woken again at once each time it is woken is woken once a frame: its
/// answer asks for the time of the wake itself, which the next frame is after; the same frame built
/// again does not wake it again.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_page_that_asks_again_at_once_is_woken_once_a_frame() {
    let mut rig = wake_rig();
    rig.press_key('a');
    rig.drain_until(|drained, _| drained.wake);
    rig.page.frame(frame_at(100.0));
    rig.drain_until(|_, page| page.wake_at() == Some(100.0));
    rig.page.frame(frame_at(100.0));
    rig.settle_at(frame_at(100.0));
    assert_eq!(wakes_noted(&rig.page), ["woke 100"]);
    rig.settle_at(frame_at(100.5));
    assert_eq!(wakes_noted(&rig.page), ["woke 100", "woke 100.5"]);
    assert_eq!(
        rig.page.wake_at(),
        Some(100.5),
        "it waits for the next frame again"
    );
}

/// While its view is not seen, a page is woken by the host's clock, at its time and a second after
/// its last wake at the soonest, and the wake held back is given, not lost; seen again, the frames
/// wake it. A page that waits for no wake gives the host's clock nothing to do.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_page_whose_view_is_not_seen_is_woken_a_second_apart_and_loses_no_wake() {
    let mut rig = wake_rig();
    assert_eq!(
        rig.page.wake_unseen(50.0),
        None,
        "nothing asked, nothing armed"
    );
    rig.press_key('a');
    rig.drain_until(|drained, _| drained.wake);
    assert_eq!(
        rig.page.wake_unseen(50.0),
        None,
        "woken now, and nothing asked after"
    );
    // The wake's answer asks again at once: held back to a second after it. (The time it asks is
    // told before the page it drew for the wake comes.)
    rig.drain_until(|_, page| {
        page.wake_unseen(50.25) == Some(51.0) && !wakes_noted(page).is_empty()
    });
    assert_eq!(wakes_noted(&rig.page), ["woke 50"]);
    assert_eq!(rig.page.wake_unseen(51.0), None);
    rig.drain_until(|_, page| wakes_noted(page).len() == 2);
    assert_eq!(wakes_noted(&rig.page), ["woke 50", "woke 51"]);
    // Seen again: the next frame wakes it, with no second to wait.
    rig.drain_until(|_, page| page.wake_at() == Some(51.0));
    rig.settle_at(frame_at(51.25));
    assert_eq!(wakes_noted(&rig.page), ["woke 50", "woke 51", "woke 51.25"]);
}

// --- Several files ------------------------------------------------------------------------------

/// The files of a bundle as a manifest types them: a path, a media type and the text.
struct Typed(Vec<(&'static str, &'static str, &'static str)>);

impl Assets for Typed {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.0
            .iter()
            .find(|(name, _, _)| *name == path)
            .map(|(_, _, text)| Arc::from(text.as_bytes()))
    }

    fn media_type(&self, path: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(name, _, _)| *name == path)
            .map(|(_, media, _)| (*media).to_owned())
    }
}

const LUA: &str = "text/x-lua";

/// The page of the script `page.lua` of a bundle of `files`, started.
fn several_files(files: Vec<(&'static str, &'static str, &'static str)>) -> Rig {
    let page = files
        .iter()
        .find(|(path, _, _)| *path == "page.lua")
        .map(|(_, _, text)| *text)
        .expect("a page among the files");
    let bundle: Arc<dyn Assets> = Arc::new(Typed(files.clone()));
    let (wake, woken) = woken();
    Rig {
        page: Page::script(script(page, Some(bundle)), setup(None), wake),
        woken,
    }
}

/// A script of several files, like one of a single file: the script it requires is read from the
/// bundle, and what it makes is drawn.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_scripts_page_of_several_files_is_drawn() {
    let mut rig = several_files(vec![
        (
            "page.lua",
            LUA,
            "local box = require('./parts/box')\nreturn { render = function()\n  return pencere.div():bg('raised1'):p(8):child(pencere.text('two files')):child(box())\nend }",
        ),
        (
            "parts/box.lua",
            LUA,
            "return function() return pencere.div():size(20, 20):bg('accent') end",
        ),
    ]);
    assert_eq!(boxes(&rig.page.frame(frame_at(0.0)).list), 0);
    let drained = rig.first();
    assert!(drained.redraw && drained.ended.is_none(), "{drained:?}");
    // The page's own box, and the small one the other file made.
    assert!(boxes(&rig.page.frame(frame_at(0.1)).list) >= 2);
}

/// What the page requires that the bundle does not have ends the page, with the path the page
/// wrote and the line it wrote it on.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_script_that_requires_what_the_bundle_lacks_ends_with_the_path_and_the_line() {
    let mut rig = several_files(vec![(
        "page.lua",
        LUA,
        "local ok = 1\nrequire('./parts/missing')\nreturn {}",
    )]);
    let why = rig.first().ended.expect("a reason").to_string();
    assert!(why.starts_with("page.lua:2:"), "{why}");
    assert!(why.contains("\"./parts/missing\""), "{why}");
}

/// An error in the script that is required says that script's file and line, and a file the bundle
/// holds that its manifest does not call a script is not one to require.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_required_scripts_error_says_its_file_and_a_file_that_is_not_a_script_is_not_one() {
    let mut rig = several_files(vec![
        ("page.lua", LUA, "require('./parts/box')\nreturn {}"),
        ("parts/box.lua", LUA, "local x = nil\n\nreturn x.y"),
    ]);
    let why = rig.first().ended.expect("a reason").to_string();
    assert!(why.starts_with("parts/box.lua:3:"), "{why}");

    let mut rig = several_files(vec![
        ("page.lua", LUA, "require('./parts/box')\nreturn {}"),
        ("parts/box.lua", "text/plain", "return {}"),
    ]);
    let why = rig.first().ended.expect("a reason").to_string();
    assert!(
        why.contains("the bundle has no script at \"parts/box\""),
        "{why}"
    );
}

// --- Images -------------------------------------------------------------------------------------

/// A 2 × 2 PNG: red, green, blue, cream.
const PNG: [u8; 84] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x72, 0xb6, 0x0d,
    0x24, 0x00, 0x00, 0x00, 0x1b, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0xe1, 0xe0, 0xf0,
    0xdf, 0x61, 0x41, 0xc0, 0x7f, 0x06, 0x87, 0x84, 0x0b, 0xff, 0x1f, 0x5c, 0x98, 0xf0, 0x1f, 0x00,
    0x51, 0xbc, 0x0a, 0x25, 0x0f, 0x57, 0x03, 0xad, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="#c84040"/></svg>"##;

/// The files of a bundle that are read only when the test lets them be: the images' worker waits at
/// the gate, so the test knows what the page was before a file came and what it is after, and counts
/// what the host was woken for in between.
struct Gated {
    files: Vec<(&'static str, Vec<u8>)>,
    gate: Mutex<Receiver<()>>,
    /// Told, from the worker, that a file is wanted and the worker is at the gate.
    asked: Mutex<std::sync::mpsc::Sender<()>>,
    reads: std::sync::atomic::AtomicUsize,
}

impl Assets for Gated {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let _ = self.asked.lock().unwrap().send(());
        let _ = self
            .gate
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(30));
        self.files
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Arc::from(bytes.as_slice()))
    }

    fn media_type(&self, path: &str) -> Option<String> {
        self.files
            .iter()
            .any(|(name, _)| *name == path)
            .then(|| "application/octet-stream".to_owned())
    }
}

/// The pictures of `list` that have pixels to draw, as a host draws them.
fn pictures(page: &Page, list: &DrawList) -> usize {
    list.items
        .iter()
        .filter(|item| match item {
            Paint::Image(picture) => page
                .images()
                .and_then(|images| images.bitmap(&picture.src, picture.page, picture.full()))
                .is_some(),
            _ => false,
        })
        .count()
}

/// A page with a bundle, held where its decoder is at the gate.
struct ImageRig {
    rig: Rig,
    /// Lets the decoder have the file.
    open: std::sync::mpsc::Sender<()>,
    assets: Arc<Gated>,
}

/// A script that shows one file of its bundle, up, **with the decoder held at its gate**: the page
/// has been laid out, the file asked for, and nothing more is to come until the test opens the gate.
/// Returns what the page is until then.
fn image_rig(file: &'static str, bytes: Vec<u8>) -> (ImageRig, DrawList) {
    image_rig_saying(file, bytes, "")
}

/// [`image_rig`], with `chain` (`:page(2)`) after the image the script says.
fn image_rig_saying(file: &'static str, bytes: Vec<u8>, chain: &str) -> (ImageRig, DrawList) {
    let (open, gate) = channel();
    let (asked, was_asked) = channel();
    let assets = Arc::new(Gated {
        files: vec![(file, bytes)],
        gate: Mutex::new(gate),
        asked: Mutex::new(asked),
        reads: 0.into(),
    });
    let source = format!(
        r#"return {{ render = function()
            return pencere.div():p(8):child(pencere.image("{file}"){chain})
        end }}"#
    );
    let bundle: Arc<dyn Assets> = Arc::clone(&assets) as Arc<dyn Assets>;
    let (wake, woken) = woken();
    let mut rig = Rig {
        page: Page::script(script(&source, Some(bundle)), setup(None), wake),
        woken,
    };
    // The script's page comes, is laid out, and its image is asked for.
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.page.frame(frame_at(0.1));
    assert!(
        was_asked.recv_timeout(Duration::from_secs(30)).is_ok(),
        "the page did not ask for its image"
    );
    // And what the script says after its page, if anything, is said before the test goes on.
    let mut list = rig.page.frame(frame_at(0.2)).list;
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    while rig.page.drain().redraw {
        list = rig.page.frame(frame_at(0.3)).list;
        assert!(rig.page.module().flush(Duration::from_secs(30)));
    }
    while rig.woken.try_recv().is_ok() {}
    (ImageRig { rig, open, assets }, list)
}

fn wait(woken: &Receiver<()>) -> bool {
    woken.recv_timeout(Duration::from_secs(30)).is_ok()
}

/// A PNG is two arrivals, as an SVG is: its size (from the header), which lays the page out again,
/// then its pixels at the size the page gave it. Each wakes the host once, each drain says the page
/// is to be drawn again, and after them the page at rest asks for and wakes nothing.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_decoded_image_wakes_the_page_once_and_a_page_at_rest_not_at_all() {
    // The page is up and the file is asked for (the decoder is at its gate): a box with nothing in
    // it, and nothing more to come until the file does.
    let (
        ImageRig {
            mut rig,
            open,
            assets,
        },
        list,
    ) = image_rig("dot.png", PNG.to_vec());
    assert_eq!(
        pictures(&rig.page, &list),
        0,
        "nothing before the file is read"
    );
    assert_eq!(assets.reads.load(std::sync::atomic::Ordering::SeqCst), 1);

    // The file arrives: one wake for its size, one drain that says the page is to be laid out and
    // drawn again, and that frame asks for the pixels at the size it gives the picture. The file is
    // read twice, for its header and for its pixels, and the gate lets both through.
    open.send(()).unwrap();
    open.send(()).unwrap();
    assert!(wait(&rig.woken), "the size of the image woke nobody");
    let drained = rig.page.drain();
    assert!(drained.redraw, "{drained:?}");
    assert!(drained.diagnostics.is_empty(), "{drained:?}");
    let list = rig.page.frame(frame_at(0.4)).list;
    assert_eq!(pictures(&rig.page, &list), 0, "no pixels at this size yet");

    // The pixels arrive: one more wake, one drain that says the page is to be drawn again, and that
    // frame has the picture.
    assert!(wait(&rig.woken), "the pixels of the image woke nobody");
    let drained = rig.page.drain();
    assert!(drained.redraw, "{drained:?}");
    assert!(drained.diagnostics.is_empty(), "{drained:?}");
    let list = rig.page.frame(frame_at(0.5)).list;
    assert_eq!(pictures(&rig.page, &list), 1, "the image is in the list");
    assert!(rig.quiet(), "one image woke the host more than twice");

    // At rest: the frames that follow ask nothing, and the drain has nothing to say.
    for step in 0..3 {
        let list = rig.page.frame(frame_at(1.0 + f64::from(step))).list;
        assert_eq!(pictures(&rig.page, &list), 1);
    }
    let drained = rig.page.drain();
    assert!(!drained.redraw, "{drained:?}");
    assert!(rig.quiet(), "a page at rest woke the host");
    assert_eq!(
        assets.reads.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "the header, and the pixels at the one size: a page at rest reads nothing more"
    );
}

/// A frame that is built between an arrival (the size, then the pixels) and the drain of the wake
/// that came with it is the frame that shows it; the drain after it has no other frame to ask for.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_frame_built_before_the_drain_shows_the_arrived_image_and_no_other_is_asked_for() {
    let (ImageRig { mut rig, open, .. }, _) = image_rig("dot.png", PNG.to_vec());
    // The file is read twice, for its header and for its pixels: the gate lets the header through.
    open.send(()).unwrap();
    assert!(wait(&rig.woken), "the size of the image woke nobody");
    // The frame comes first, for a reason of its own (a pointer move, a tick): it lays the page
    // out with the size, and asks for the pixels at it. They are held at the gate until the drain
    // has spoken: pixels that came between the frame and the drain would be news for the drain,
    // and a frame worth asking for.
    let list = rig.page.frame(frame_at(0.4)).list;
    assert_eq!(pictures(&rig.page, &list), 0, "no pixels at this size yet");
    let drained = rig.page.drain();
    assert!(
        !drained.redraw,
        "the wake of a size a frame already laid out asked for one more: {drained:?}"
    );
    // The same for the pixels, which the gate lets through now.
    open.send(()).unwrap();
    assert!(wait(&rig.woken), "the pixels of the image woke nobody");
    let list = rig.page.frame(frame_at(0.5)).list;
    assert_eq!(pictures(&rig.page, &list), 1, "the frame has the picture");
    let drained = rig.page.drain();
    assert!(
        !drained.redraw,
        "the wake of an image a frame already drew asked for one more: {drained:?}"
    );
    assert!(rig.quiet());
}

/// An SVG is two arrivals — its size, which lays the page out again, then its pixels at that size —
/// and a page at rest after them wakes nobody.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_vector_image_wakes_the_page_for_its_size_then_for_its_pixels() {
    let (ImageRig { mut rig, open, .. }, list) = image_rig("dot.svg", SVG.as_bytes().to_vec());
    assert_eq!(pictures(&rig.page, &list), 0);
    open.send(()).unwrap();
    // Its size: the page is laid out again, and the frame asks for the pixels at the size the page
    // gave it.
    assert!(wait(&rig.woken), "the size of the image woke nobody");
    assert!(rig.page.drain().redraw);
    let list = rig.page.frame(frame_at(0.4)).list;
    assert_eq!(pictures(&rig.page, &list), 0, "no pixels at this size yet");
    // Its pixels.
    assert!(wait(&rig.woken), "the pixels of the image woke nobody");
    assert!(rig.page.drain().redraw);
    let list = rig.page.frame(frame_at(0.5)).list;
    assert_eq!(pictures(&rig.page, &list), 1, "the image is in the list");
    assert!(rig.quiet(), "the image woke the host a third time");
    assert!(!rig.page.drain().redraw);
}

/// A page of a PDF is a picture of its own: its size is the page's, and its pixels are the page's.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
#[cfg(feature = "pdf")]
fn the_page_of_a_pdf_a_script_names_is_the_picture_that_is_laid_out_and_drawn() {
    let pdf = include_bytes!("../../sandbox/src/fixtures/pages.pdf").to_vec();
    let (ImageRig { mut rig, open, .. }, list) =
        image_rig_saying("book.pdf", pdf, ":page(2):w(100)");
    assert_eq!(pictures(&rig.page, &list), 0);
    open.send(()).unwrap();
    assert!(wait(&rig.woken), "the sizes of the pages woke nobody");
    assert!(rig.page.drain().redraw);
    let list = rig.page.frame(frame_at(0.4)).list;
    assert_eq!(pictures(&rig.page, &list), 0, "no pixels at this size yet");
    // The second page is the picture, in the proportions of its own size (100 by 200 points).
    let picture = list
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Image(picture) => Some(picture.clone()),
            _ => None,
        })
        .expect("the page's picture");
    assert_eq!(picture.page, 2);
    assert_eq!((picture.rect.w, picture.rect.h), (100.0, 200.0));
    assert!(wait(&rig.woken), "the pixels of the page woke nobody");
    assert!(rig.page.drain().redraw);
    let list = rig.page.frame(frame_at(0.5)).list;
    assert_eq!(pictures(&rig.page, &list), 1, "the page is in the list");
    assert!(rig.quiet(), "the page woke the host a third time");
    // The green bottom half of the second page, and not the red half of the first.
    let images = rig.page.images().expect("the page's images");
    let bitmap = images
        .bitmap("book.pdf", 2, pencere_view::Size::new(100.0, 200.0))
        .expect("drawn");
    let at = ((150 * bitmap.width + 50) * 4) as usize;
    assert_eq!(bitmap.pixels()[at..at + 4], [0, 255, 0, 255]);
}

/// A file the decoder refuses is a box with nothing in it and a word for the page's author, told
/// once; the page goes on.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn an_image_that_is_not_one_is_left_out_with_a_word_for_the_author() {
    let (ImageRig { mut rig, open, .. }, list) = image_rig("dot.png", b"not an image".to_vec());
    assert_eq!(pictures(&rig.page, &list), 0);
    open.send(()).unwrap();
    assert!(wait(&rig.woken), "a refused image told nobody");
    let drained = rig.page.drain();
    assert_eq!(drained.diagnostics.len(), 1, "{drained:?}");
    assert!(drained.diagnostics[0].contains("dot.png"), "{drained:?}");
    assert_eq!(drained.ended, None);
    let list = rig.page.frame(frame_at(0.4)).list;
    assert_eq!(pictures(&rig.page, &list), 0);
    assert!(rig.page.drain().diagnostics.is_empty());
}

// --- Scrolling ----------------------------------------------------------------------------------

/// A list longer than its box: the host scrolls the box under the wheel itself, on the page as it
/// was laid out, tells the page where it went, and a turn no box takes is the page's.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn the_host_scrolls_the_box_under_the_wheel_and_a_turn_no_box_takes_is_the_pages() {
    let mut rig = script_rig(
        r#"local said = {}
        return {
            render = function()
                local list = pencere.div():id("list"):h(100):w(200):scroll()
                for n = 1, 50 do list:child(pencere.div():h(20):child(pencere.text("row " .. n))) end
                return pencere.div():size_full()
                    :child(list)
                    :child(pencere.text(table.concat(said, "|")))
            end,
            handle = function(event)
                if event.type == "scrolled" then
                    said[#said + 1] = "scrolled " .. event.boxes[1].id .. " " .. event.boxes[1].y
                elseif event.type == "wheel" then
                    said[#said + 1] = "scroll " .. event.dy
                end
                return true
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    // Over the list (the host's points: below the strip).
    rig.page.wheel(
        Point::new(50.0, 32.0 + 50.0),
        0.0,
        60.0,
        pencere_view::Phase::Wheel,
        false,
    );
    rig.settle();
    let offset = rig
        .page
        .laid()
        .and_then(|laid| laid.scroll_extent(Id::named("list")))
        .map(|extent| extent.offset.y)
        .expect("the list scrolls");
    assert_eq!(offset, 60.0);
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("scrolled list 60"), "{said}");
    // Below the list nothing scrolls: the turn is the page's.
    rig.page.wheel(
        Point::new(50.0, 32.0 + 400.0),
        0.0,
        30.0,
        pencere_view::Phase::Wheel,
        false,
    );
    rig.settle();
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("scroll 30"), "{said}");
}

/// A box that says it may be zoomed is zoomed by the host: the pinch, the command key with the wheel
/// and the double tap with two fingers are its, and the page is told the scale (and is not told
/// the gesture); the plain wheel scrolls it as it did.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_box_that_may_be_zoomed_is_zoomed_by_the_pinch_the_wheel_and_the_double_tap() {
    let mut rig = script_rig(
        r#"local said = {}
        return {
            render = function()
                local list = pencere.div():id("list"):h(100):w(200):scroll():zoom()
                for n = 1, 50 do list:child(pencere.div():h(20):no_shrink():child(pencere.text("row " .. n))) end
                return pencere.div():size_full()
                    :child(list)
                    :child(pencere.text(table.concat(said, "|") .. " z" .. string.format("%.2f", pencere.layout.zoom_of("list"))))
            end,
            handle = function(event)
                local t = event.type
                if t == "scrolled" then
                    said[#said + 1] = string.format("scrolled %.2f", event.boxes[1].zoom)
                elseif t == "magnify" or t == "wheel" or t == "smart_magnify" then
                    said[#said + 1] = t
                end
                return true
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    let over = Point::new(50.0, 32.0 + 50.0);
    let zoom = |rig: &Rig| {
        rig.page
            .laid()
            .and_then(|laid| laid.scroll_extent(Id::named("list")))
            .map(|extent| extent.zoom)
            .expect("the list scrolls")
    };
    let offset = |rig: &Rig| {
        rig.page
            .laid()
            .and_then(|laid| laid.scroll_extent(Id::named("list")))
            .map(|extent| extent.offset.y)
            .expect("the list scrolls")
    };
    assert_eq!(zoom(&rig), 1.0);
    // A pinch: the content twice as large, the point under the fingers where it was (its content
    // 50 down was 50 down, and the box scrolls to 50).
    for (by, phase) in [
        (0.0, pencere_view::GesturePhase::Begin),
        (1.0, pencere_view::GesturePhase::Move),
        (0.0, pencere_view::GesturePhase::End),
    ] {
        rig.page.magnify(over, by, phase);
        rig.settle();
    }
    assert!((zoom(&rig) - 2.0).abs() < 1e-3, "{}", zoom(&rig));
    assert!((offset(&rig) - 50.0).abs() < 1.0, "{}", offset(&rig));
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("scrolled 2.00"), "{said}");
    assert!(said.contains("z2.00"), "{said}");
    assert!(!said.contains("magnify"), "the pinch is the box's: {said}");
    // The wheel with the command key: bigger, and not the page's.
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    rig.page.input(Input::Mods(command));
    rig.page
        .wheel(over, 0.0, -50.0, pencere_view::Phase::Wheel, false);
    rig.settle();
    let wanted = 2.0 * (50.0f32 * 0.008).exp();
    assert!((zoom(&rig) - wanted).abs() < 1e-3, "{}", zoom(&rig));
    // The plain wheel scrolls the box and leaves its scale.
    rig.page.input(Input::Mods(Mods::default()));
    let before = offset(&rig);
    rig.page
        .wheel(over, 0.0, 30.0, pencere_view::Phase::Wheel, false);
    rig.settle();
    assert!(offset(&rig) > before, "{} after {before}", offset(&rig));
    assert!((zoom(&rig) - wanted).abs() < 1e-3);
    let said = page_words(&rig.page).join(" ");
    assert!(!said.contains("wheel"), "both turns are the box's: {said}");
    // A double tap: back to the size the page gave, over a moment.
    rig.page.smart_magnify(over);
    rig.settle_at(frame_at(10.0));
    assert!((zoom(&rig) - 1.0).abs() < 1e-3, "{}", zoom(&rig));
    let said = page_words(&rig.page).join(" ");
    assert!(!said.contains("smart_magnify"), "{said}");
    // Where nothing zooms (below the box) the gestures are the page's.
    let below = Point::new(50.0, 32.0 + 400.0);
    rig.page
        .magnify(below, 0.5, pencere_view::GesturePhase::Begin);
    rig.page.smart_magnify(below);
    rig.settle_at(frame_at(10.0));
    let said = page_words(&rig.page).join(" ");
    assert!(said.contains("magnify|smart_magnify"), "{said}");
}

/// What a page asks of the scale of a box before the box has ever been laid out is done when it comes,
/// with no input to ask a frame for it; what it asks past the range, or of a box that does not
/// zoom, is answered with where the box is, not left as the page thinks it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn what_a_page_asks_of_the_scale_of_a_box_is_done_when_the_box_comes_and_answered_past_its_range() {
    let mut rig = script_rig(
        r#"local asked = false
        return {
            render = function()
                if not asked then
                    asked = true
                    pencere.layout.zoom_to("list", 2)
                    pencere.layout.zoom_to("plain", 5)
                    pencere.layout.zoom_to("later", 2)
                end
                local list = pencere.div():id("list"):h(100):w(200):scroll():zoom({ max = 3 })
                for n = 1, 50 do list:child(pencere.div():h(20):no_shrink():child(pencere.text("row " .. n))) end
                local plain = pencere.div():id("plain"):h(40):w(200):scroll():child(pencere.div():h(400):no_shrink())
                return pencere.div():size_full():child(list):child(plain):child(
                    pencere.text(string.format("z%.2f p%.2f", pencere.layout.zoom_of("list"), pencere.layout.zoom_of("plain"))))
            end,
            handle = function(event)
                if event.type == "key" then
                    pencere.layout.zoom_to("list", 40)
                    return true
                elseif event.type == "scrolled" then
                    return true
                end
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    let said = |rig: &Rig| page_words(&rig.page).join(" ");
    // Asked before the box was on the page, and done with nothing more than frames.
    assert!(said(&rig).contains("z2.00 p1.00"), "{}", said(&rig));
    // Past the range: the end of it, and the page is told so.
    rig.press_key('x');
    rig.settle();
    assert!(said(&rig).contains("z3.00 p1.00"), "{}", said(&rig));
    // Again, at the end already: nothing changes for the box, and the page is still told where it is.
    rig.press_key('x');
    rig.settle();
    assert!(said(&rig).contains("z3.00 p1.00"), "{}", said(&rig));
    // A page with nothing but frames after it has asked for no more of them.
    assert!(!rig.page.animating());
}

/// A pinch keeps the point of the content under the fingers where it is at any scale of the screen
/// and any zoom of the host's text: the host's points are not the page's.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_pinch_keeps_the_point_under_the_fingers_on_a_screen_of_two_pixels_and_a_larger_zoom() {
    let (wake, woken) = woken();
    let mut rig = Rig {
        page: Page::script(
            script(
                r#"return {
                    render = function()
                        local list = pencere.div():id("list"):h(100):w(200):scroll():zoom()
                        for n = 0, 29 do
                            list:child(pencere.div():id("r" .. n):h(20):no_shrink():child(pencere.text("row " .. n)))
                        end
                        return pencere.div():size_full():child(list)
                    end,
                    handle = function() return true end,
                }"#,
                None,
            ),
            Setup {
                placement: Placement {
                    inset: 32.0,
                    zoom: 1.5,
                },
                measure: Box::new(Even),
                ..Setup::default()
            },
            wake,
        ),
        woken,
    };
    let at = |now: f64| FrameAt {
        size: (2400, 1500),
        scale: 2.0,
        now,
        reduce_motion: false,
    };
    rig.page.frame(at(0.0));
    rig.first();
    rig.settle_at(at(0.0));
    let top = |rig: &Rig, n: u32| {
        rig.page
            .laid()
            .and_then(|laid| laid.bounds(Id::named(&format!("r{n}"))))
            .map_or(f32::NAN, |rect| rect.y)
    };
    assert!((top(&rig, 2) - 40.0).abs() < 1e-3, "{}", top(&rig, 2));
    // The fingers at (40, 50) of the page: the host's point is 1.5 times that, under a strip of 32.
    let fingers = Point::new(40.0 * 1.5, 32.0 + 50.0 * 1.5);
    for (by, phase) in [
        (0.0, pencere_view::GesturePhase::Begin),
        (1.0, pencere_view::GesturePhase::Move),
        (0.0, pencere_view::GesturePhase::End),
    ] {
        rig.page.magnify(fingers, by, phase);
        rig.settle_at(at(0.0));
    }
    // The row 40 down was 10 above the fingers: it is 20 above them now, at twice the size.
    assert!((top(&rig, 2) - 30.0).abs() < 1e-3, "{}", top(&rig, 2));
    assert!((top(&rig, 3) - 70.0).abs() < 1e-3, "{}", top(&rig, 3));
}

/// A gesture no box takes is the page's with what the host said of it: the part of it, whether it is
/// a trackpad's, the modifiers held; what a trackpad's fingers do besides, and the buttons of a
/// mouse beyond the third, are told as events of their own, in the page's points. A turn that moves
/// nothing is told to no one.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn what_a_trackpad_and_a_mouse_do_is_the_pages_with_what_the_host_said_of_it() {
    let mut rig = script_rig(
        r#"local said = {}
        local function mods(m)
            return (m.shift and "S" or "") .. (m.command and "M" or "")
        end
        return {
            render = function()
                local list = pencere.div():id("list"):h(100):w(200):scroll()
                for n = 1, 50 do list:child(pencere.div():h(20):child(pencere.text("row " .. n))) end
                return pencere.div():size_full()
                    :child(list)
                    :child(pencere.text(table.concat(said, "|")))
            end,
            handle = function(event)
                local t = event.type
                if t == "wheel" then
                    said[#said + 1] = string.format("wheel %g %g %s %s %s", event.x, event.y, event.phase, tostring(event.precise), mods(event.mods))
                elseif t == "magnify" then
                    said[#said + 1] = string.format("magnify %g %g %g %s %s", event.x, event.y, event.by, event.phase, mods(event.mods))
                elseif t == "smart_magnify" then
                    said[#said + 1] = string.format("smart %g %g", event.x, event.y)
                elseif t == "rotate" then
                    said[#said + 1] = string.format("rotate %g %s", event.degrees, event.phase)
                elseif t == "swipe" then
                    said[#said + 1] = string.format("swipe %d %d", event.dx, event.dy)
                elseif t == "pressure" then
                    said[#said + 1] = string.format("pressure %d %g", event.stage, event.pressure)
                elseif t == "extra_press" or t == "extra_release" then
                    said[#said + 1] = string.format("%s %d", t, event.button)
                elseif t == "press" or t == "release" then
                    said[#said + 1] = t
                end
                return true
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    let below = Point::new(50.0, 32.0 + 400.0);
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    // The modifiers the host said last are the ones a gesture has.
    rig.page.input(Input::Mods(command));
    rig.page
        .wheel(below, 0.0, 0.0, pencere_view::Phase::Begin, true);
    rig.settle();
    rig.page
        .wheel(below, 0.0, 30.0, pencere_view::Phase::Move, true);
    rig.settle();
    rig.page.input(Input::Mods(Mods::default()));
    rig.page
        .magnify(below, 0.5, pencere_view::GesturePhase::Begin);
    rig.page.smart_magnify(below);
    rig.page
        .rotate(below, 15.0, pencere_view::GesturePhase::End);
    rig.page.swipe(-1, 0);
    rig.page.pressure(below, 2, 0.5);
    rig.page.input(Input::Extra {
        at: below,
        button: 4,
        down: true,
        mods: Mods::default(),
    });
    rig.page.input(Input::Extra {
        at: below,
        button: 4,
        down: false,
        mods: Mods::default(),
    });
    rig.settle();
    let said = page_words(&rig.page).join(" ");
    // The strip above the page is not the page's: its points are 32 less (432 is 400).
    assert!(
        said.contains(
            "wheel 50 400 move true M|magnify 50 400 0.5 begin |smart 50 400|rotate 15 end|swipe -1 0|pressure 2 0.5|extra_press 4|extra_release 4"
        ),
        "{said}"
    );
    // None of the extra button's two events was a press or a release.
    assert!(
        said.split('|')
            .all(|told| told != "press" && told != "release"),
        "{said}"
    );
}

/// What replies ask of a field the host does not have yet (the texts and the keyboard) is held, in
/// the order it was asked, with all that comes after it; what names a field it has is told at once.
#[test]
fn what_replies_ask_of_fields_not_yet_laid_is_held_in_order() {
    use crate::Held;
    use crate::page::hold;
    use pencere_sandbox::Answer;
    use pencere_view::{Fill, Keyboard, Reply};

    let there = Id::named("there");
    let coming = Id::named("coming");
    let fields = [crate::Field {
        id: there,
        kind: pencere_view::FieldKind::Line,
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        padding_box: Rect::new(0.0, 0.0, 10.0, 10.0),
        text: Rect::new(0.0, 0.0, 10.0, 10.0),
        font: pencere_view::Font {
            family: pencere_view::Family::Terminal,
            size: crate::ZOOM_TEXT,
            weight: 400,
            italic: false,
        },
        hint: None,
        label: None,
        covered: false,
    }];
    let answer = |reply: Reply| Answer {
        reply,
        pointer: false,
        person: false,
        acted: false,
    };
    let mut replies = [
        answer(Reply {
            fill: vec![(there, Fill::text("a"))],
            keyboard: Some(Keyboard::Field(there)),
            ..Reply::none()
        }),
        answer(Reply {
            fill: vec![(there, Fill::text("b")), (coming, Fill::text("c"))],
            keyboard: Some(Keyboard::Field(coming)),
            ..Reply::none()
        }),
        // After what is held, what names a field there is waits too, or it would come first.
        answer(Reply {
            fill: vec![(there, Fill::text("d"))],
            keyboard: Some(Keyboard::Page),
            ..Reply::none()
        }),
    ];
    let mut held = Vec::new();
    hold(&mut replies, &fields, &[], true, &mut held);
    assert_eq!(replies[0].reply.fill, [(there, Fill::text("a"))]);
    assert_eq!(replies[0].reply.keyboard, Some(Keyboard::Field(there)));
    assert_eq!(replies[1].reply.fill, [(there, Fill::text("b"))]);
    assert_eq!(replies[1].reply.keyboard, None);
    assert!(replies[2].reply.fill.is_empty());
    assert_eq!(replies[2].reply.keyboard, None);
    assert_eq!(
        held,
        [
            Held::Fill(coming, Fill::text("c")),
            Held::Keyboard(Keyboard::Field(coming)),
            Held::Fill(there, Fill::text("d")),
            Held::Keyboard(Keyboard::Page),
        ]
    );
}

/// What replies ask of a browser the host has not made yet (an ask, and the keyboard) is held with
/// all that comes after it, as a field's is; what names a browser it has is told at once, and the
/// keyboard may go to one.
#[test]
fn what_replies_ask_of_browsers_not_yet_laid_is_held_in_order() {
    use crate::page::hold;
    use crate::{Browser, Held};
    use pencere_sandbox::Answer;
    use pencere_view::{BrowserAsk, BrowserOptions, Fill, Keyboard, Reply};

    let there = Id::named("there");
    let coming = Id::named("coming");
    let browsers = [Browser {
        id: there,
        options: BrowserOptions::default(),
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        hidden: false,
        label: None,
    }];
    let answer = |reply: Reply| Answer {
        reply,
        pointer: false,
        person: false,
        acted: false,
    };
    let mut replies = [
        answer(Reply {
            browser: vec![(there, BrowserAsk::Reload { cache: true })],
            keyboard: Some(Keyboard::Field(there)),
            ..Reply::none()
        }),
        answer(Reply {
            browser: vec![
                (coming, BrowserAsk::Go("about:blank".into())),
                (there, BrowserAsk::Stop),
            ],
            fill: vec![(there, Fill::text("a"))],
            ..Reply::none()
        }),
    ];
    let mut held = Vec::new();
    hold(&mut replies, &[], &browsers, true, &mut held);
    assert_eq!(
        replies[0].reply.browser,
        [(there, BrowserAsk::Reload { cache: true })]
    );
    assert_eq!(replies[0].reply.keyboard, Some(Keyboard::Field(there)));
    assert!(replies[1].reply.browser.is_empty());
    assert!(replies[1].reply.fill.is_empty());
    assert_eq!(
        held,
        [
            Held::Browser(coming, BrowserAsk::Go("about:blank".into())),
            Held::Browser(there, BrowserAsk::Stop),
            Held::Fill(there, Fill::text("a")),
        ]
    );
}

/// A host that shows no browser has none to give the keyboard to: a reply that gives it to a
/// browser's room is not held for a field that will never come, and what follows it is not held
/// behind it.
#[test]
fn the_keyboard_given_to_a_browser_a_host_does_not_show_is_dropped_and_holds_nothing_back() {
    use crate::page::hold;
    use crate::{Browser, Held};
    use pencere_sandbox::Answer;
    use pencere_view::{BrowserOptions, Keyboard, Reply};

    let room = Id::named("room");
    let browsers = [Browser {
        id: room,
        options: BrowserOptions::default(),
        rect: Rect::new(0.0, 0.0, 10.0, 10.0),
        hidden: false,
        label: None,
    }];
    let mut replies = [Answer {
        reply: Reply {
            keyboard: Some(Keyboard::Field(room)),
            ..Reply::none()
        },
        pointer: false,
        person: false,
        acted: false,
    }];
    let mut held: Vec<Held> = Vec::new();
    hold(&mut replies, &[], &browsers, false, &mut held);
    assert_eq!(replies[0].reply.keyboard, None);
    assert!(held.is_empty());
}

/// A reply that gives the keyboard to the page's editor and asks for no page of its own, taken by a
/// frame that happened to be built before the drain (a pointer move, a tick), is held for the next
/// frame like any name the host's outline does not have: so the drain says that frame is wanted, or
/// on a page at rest nothing ever tells the host where the keyboard went.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn a_keyboard_held_for_an_editor_by_a_frame_before_the_drain_asks_for_the_frame_that_tells_it() {
    let mut rig = script_rig(
        r#"return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("e", { gutter = false }):h(200):w(400))
            end,
            handle = function(event)
                if event.type == "key" and event.key == "k" then
                    pencere.focus("e")
                    return true
                end
                return true
            end,
        }"#,
    );
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    rig.press_key('k');
    assert!(rig.page.module().flush(Duration::from_secs(30)));
    // The frame comes first, for a reason of its own: it takes the reply, and shows what it can.
    let painted = rig.page.frame(frame_at(0.5));
    assert!(painted.held.is_empty(), "nothing was held before the drain");
    let drained = rig.page.drain();
    assert_eq!(
        drained.replies[0].reply.keyboard, None,
        "the host's outline does not name an editor, so the keyboard waits: {drained:?}"
    );
    assert!(
        drained.redraw,
        "the keyboard waits for a frame and nobody asked for one: {drained:?}"
    );
    let painted = rig.page.frame(frame_at(0.6));
    assert_eq!(painted.held.len(), 1, "the frame has the keyboard to tell");
}

/// A page with an editor that hears of the pointer's rest.
const REST_PAGE: &str = r#"
return {
	render = function()
		return pencere.div():size_full():child(
			pencere.editor("code", { gutter = false, events = { "hover" } }):size_full())
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = "alpha beta" } })
			return false
		end
		return nil
	end,
}
"#;

/// The pointer coming to a word of an editor that hears of its rest says no frame is wanted, and the
/// time it is told at is the host's clock to arm: the drain says so (`wake`), and `wake_at` has it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it; make check-heavy"]
fn the_pointer_coming_to_a_word_an_editor_hears_of_tells_the_host_to_arm_its_clock() {
    let mut rig = script_rig(REST_PAGE);
    rig.page.frame(frame_at(0.0));
    rig.first();
    rig.settle();
    let _ = rig.page.drain();
    assert_eq!(rig.page.wake_at(), None);
    rig.page.input(Input::Move {
        at: Point::new(12.0, 32.0 + 10.0),
        mods: Mods::default(),
    });
    let drained = rig.page.drain();
    assert!(drained.wake && !drained.redraw, "{drained:?}");
    assert!(rig.page.wake_at().is_some(), "the time the rest is told at");
    // And it goes when the pointer does.
    rig.page.input(Input::Leave);
    let _ = rig.page.drain();
    assert_eq!(rig.page.wake_at(), None);
}

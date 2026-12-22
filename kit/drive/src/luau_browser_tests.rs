//! A Lua page with a browser, driven by the host with no screen: the room laid out as a browser's,
//! what the page asks of it kept for the test, what the browser would tell the page sent to it, and
//! what stands in the room of a host that shows none. The page is the example's
//! (`examples/browser-lua`), and some short scripts besides. Heavy: the interpreter is compiled and
//! run (`make check-heavy`).

use pencere_sandbox::Fault;
use pencere_view::Press;
use pencere_view::{
    BrowserAsk, BrowserError, BrowserFound, BrowserRefusal, BrowserState, BrowserWindows, Event,
    Id, Key, Mods, Paint,
};

use crate::UNSUPPORTED;
use crate::headless::{Error, Focus, Headless};

const PAGE: &str = include_str!("../../../examples/browser-lua/src/view/page.lua");

/// A script page whose room of a browser is `room`, and which keeps what it is told.
fn script(room: &str) -> String {
    format!(
        r#"
local told = {{}}
return {{
	render = function()
		return pencere.div():size_full():child({room}:grow(1))
	end,
	handle = function(event)
		if event.type == "browser" or event.type == "browser_refused" or event.type == "browser_window" then
			told[#told + 1] = event.type
			if event.type == "browser" and event.status == "ready" and #told == 1 then
				pencere.tell_browser("web", {{ go = "https://example.com/" }})
			end
			if event.type == "browser_window" then
				pencere.tell_browser("web", {{ go = event.url }})
			end
		end
		if event.type == "key" then
			pencere.tell_browser("web", {{ go = "file:///etc/passwd" }})
		end
	end,
}}
"#
    )
}

fn open(source: &str) -> Result<Headless, Error> {
    Headless::script(source).size(800.0, 600.0).open()
}

fn browser_events(page: &Headless) -> Vec<&Event> {
    page.told()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::Browser { .. } | Event::BrowserRefused { .. } | Event::BrowserWindow { .. }
            )
        })
        .collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_room_is_a_browser_with_the_options_the_page_made_it_by() -> Result<(), Error> {
    let page = open(&script(
        r#"pencere.browser("web", { profile = "work-1", windows = "page", keys = { "mod+l", "f5" } })"#,
    ))?;
    let [room] = page.browsers() else {
        panic!("one browser: {:?}", page.browsers());
    };
    assert_eq!(room.id, Id::named("web"));
    assert_eq!(room.options.profile.as_deref(), Some("work-1"));
    assert_eq!(room.options.windows, BrowserWindows::Page);
    assert_eq!(room.options.keys.len(), 2);
    assert_eq!((room.rect.w, room.rect.h), (800.0, 600.0));
    // The picture the host draws is its engine's: the draw list has the place, and the host with no
    // screen has no placeholder for it, since it says it shows browsers.
    assert!(
        page.list()
            .items
            .iter()
            .any(|item| matches!(item, Paint::Browser(slot) if slot.id == room.id))
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_room_of_a_browser_in_a_box_with_a_border_and_a_padding_is_its_content_box()
-> Result<(), Error> {
    let page = open(&script(
        r#"pencere.browser("web"):w(300):h(200):border(2, "border"):p(4)"#,
    ))?;
    let [room] = page.browsers() else {
        panic!("one browser: {:?}", page.browsers());
    };
    // 6 in from the edges of its element on every side (the element grows to the page's 600 down).
    assert_eq!((room.rect.w, room.rect.h), (288.0, 588.0));
    let element = page
        .bounds("web")
        .expect("the element the browser is the room of");
    assert_eq!(
        (room.rect.x - element.x, room.rect.y - element.y),
        (6.0, 6.0)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_the_browser_says_reaches_the_page_and_what_the_page_asks_reaches_the_host()
-> Result<(), Error> {
    let mut page = open(&script(r#"pencere.browser("web")"#))?;
    // A browser that is made says nothing until its host does; and what is asked of it before the page
    // has heard that it is ready is nothing.
    assert!(browser_events(&page).is_empty());
    assert!(page.browser_asks().is_empty());
    page.browser_state("web", BrowserState::default())?;
    assert_eq!(
        page.browser_asks(),
        [(
            Id::named("web"),
            BrowserAsk::Go("https://example.com/".to_owned())
        )]
    );
    // What it is told is all of it, as the host said it.
    let state = BrowserState {
        url: "https://example.com/".into(),
        title: "Example".into(),
        loading: true,
        back: true,
        ..BrowserState::default()
    };
    page.browser_state("web", state.clone())?;
    assert!(matches!(
        browser_events(&page).last(),
        Some(Event::Browser { browser, state: told }) if *browser == Id::named("web") && **told == state
    ));
    // A link that opens a window is the page's to follow.
    page.browser_window("web", "https://example.org/", false)?;
    assert_eq!(
        page.browser_asks().last(),
        Some(&(
            Id::named("web"),
            BrowserAsk::Go("https://example.org/".to_owned())
        ))
    );
    assert!(matches!(
        page.browser_state("nowhere", state),
        Err(Error::NoSuch(_))
    ));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_address_a_browser_does_not_go_to_is_refused_to_the_page_and_is_not_asked_of_the_host()
-> Result<(), Error> {
    let mut page = open(&script(r#"pencere.browser("web")"#))?;
    page.browser_state("web", BrowserState::default())?;
    let asked = page.browser_asks().len();
    // Any key makes the script ask for a file.
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    assert_eq!(
        page.browser_asks().len(),
        asked,
        "the host was asked nothing"
    );
    assert!(matches!(
        browser_events(&page).last(),
        Some(Event::BrowserRefused { browser, reason: BrowserRefusal::Scheme }) if *browser == Id::named("web")
    ));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_browser_takes_the_keyboard_on_a_press_and_the_keys_the_page_kept_are_the_pages()
-> Result<(), Error> {
    let mut page = open(&script(r#"pencere.browser("web", { keys = { "mod+l" } })"#))?;
    assert_eq!(page.focus(), Focus::Page);
    page.click("web")?;
    assert_eq!(page.focus(), Focus::Browser(Id::named("web")));
    // `cmd+t` is not the page's: the browser takes it, and the page is told nothing.
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    page.key(Press::new(Key::Character('t'), command))?;
    assert_eq!(
        page.browser_keys(),
        [(Id::named("web"), Key::Character('t'), command)]
    );
    // `cmd+l` is: the script answers every key it is told by asking for a file, which is refused.
    page.key(Press::new(Key::Character('l'), command))?;
    assert_eq!(page.browser_keys().len(), 1);
    assert!(matches!(
        browser_events(&page).last(),
        Some(Event::BrowserRefused { .. })
    ));
    // A key the browser had no use for, and the web page in it, is the page's after all: it is told
    // as a key of its own, which the script answers as it does the others.
    let told = browser_events(&page).len();
    page.browser_unused("web", "cmd+t")?;
    assert_eq!(browser_events(&page).len(), told + 1);
    assert!(matches!(
        page.browser_unused("nowhere", "cmd+t"),
        Err(Error::NoSuch(_))
    ));
    assert!(matches!(
        page.browser_unused("web", "cmd+"),
        Err(Error::NoKey(_))
    ));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_a_host_says_of_a_browser_that_is_not_on_the_page_is_not_told_the_page() -> Result<(), Error>
{
    let mut page = open(&script(r#"pencere.browser("web")"#))?;
    // A browser the page never named, or one it named and took away: its engine may say a last word
    // after the page has let it go.
    page.page_mut()
        .browser(Id::named("gone"), BrowserState::default());
    page.settle()?;
    assert!(
        browser_events(&page).is_empty(),
        "{:?}",
        browser_events(&page)
    );
    page.browser_state("web", BrowserState::default())?;
    assert_eq!(browser_events(&page).len(), 1);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_agent_reads_that_the_browser_has_the_keyboard() -> Result<(), Error> {
    let mut page = open(&script(r#"pencere.browser("web")"#))?;
    page.click("web")?;
    assert_eq!(page.focus(), Focus::Browser(Id::named("web")));
    let reading = page.reading();
    let name = crate::reading::reference(Id::named("web"));
    assert!(
        reading
            .text()
            .starts_with(&format!("focus: browser {name}\n")),
        "{}",
        reading.text()
    );
    let json: serde_json::Value = serde_json::from_str(&reading.json()).expect("JSON");
    assert_eq!(json["focus"]["kind"], "browser", "{json}");
    assert_eq!(json["focus"]["ref"], name.as_str());
    Ok(())
}

/// A script page whose browser asks what `asks` says, as a reply to a key, and whose words are what
/// it was last told of it.
fn asking(asks: &str) -> String {
    format!(
        r#"
local line = "nothing"
return {{
	render = function()
		return pencere.div():size_full():child(pencere.text(line)):child(pencere.browser("web"):grow(1))
	end,
	handle = function(event)
		if event.type == "browser" then
			if event.error then
				line = "error " .. event.error.code .. " " .. tostring(event.error.certificate)
				return true
			end
			local found = event.found
			line = string.format(
				"state found=%s/%s zoom=%s",
				found and found.count or "-",
				found and found.current or "-",
				event.zoom
			)
			return true
		elseif event.type == "browser_refused" then
			line = "refused " .. event.reason
			return true
		elseif event.type == "browser_window" then
			line = "window " .. event.url .. " " .. tostring(event.background)
			return true
		elseif event.type == "key" then
			pencere.tell_browser("web", {asks})
		end
	end,
}}
"#
    )
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_finds_zooms_reloads_and_opens_the_tools_by_the_words_of_its_asks() -> Result<(), Error> {
    let mut page = open(&asking(
        r#"{
			{ command = "find", pattern = "word", case = false },
			{ command = "find", pattern = "Word" },
			{ command = "find_next" },
			{ command = "find_previous" },
			{ command = "stop_finding" },
			{ zoom = 9 },
			{ zoom = 1.25 },
			{ command = "reload", cache = false },
			{ command = "reload" },
			{ command = "devtools" },
			{ command = "clear_cache" },
			{ command = "clear_site_data" },
			{ command = "proceed" },
		}"#,
    ))?;
    page.browser_state("web", BrowserState::default())?;
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    let web = Id::named("web");
    assert_eq!(
        page.browser_asks(),
        [
            (
                web,
                BrowserAsk::Find {
                    pattern: "word".to_owned(),
                    case: false
                }
            ),
            // As an editor's search does, one that does not say matches the case written.
            (
                web,
                BrowserAsk::Find {
                    pattern: "Word".to_owned(),
                    case: true
                }
            ),
            (web, BrowserAsk::FindNext),
            (web, BrowserAsk::FindPrevious),
            (web, BrowserAsk::StopFinding),
            // A zoom outside what a browser may be zoomed to is put right before the host has it.
            (web, BrowserAsk::Zoom(5.0)),
            (web, BrowserAsk::Zoom(1.25)),
            (web, BrowserAsk::Reload { cache: false }),
            (web, BrowserAsk::Reload { cache: true }),
            (web, BrowserAsk::Devtools),
            (web, BrowserAsk::ClearCache),
            (web, BrowserAsk::ClearSiteData),
            (web, BrowserAsk::Proceed),
        ]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_failed_load_tells_the_page_why_when_it_was_a_certificate() -> Result<(), Error> {
    let mut page = open(&asking("{}"))?;
    let failed = |code, certificate: Option<&str>| BrowserState {
        error: Some(BrowserError {
            url: "https://localhost:8443/".into(),
            code,
            message: "ERR".into(),
            certificate: certificate.map(str::to_owned),
        }),
        ..BrowserState::default()
    };
    page.browser_state("web", failed(-202, Some("self-signed")))?;
    assert!(page.says("error -202 self-signed"), "{:?}", page.words());
    // Any other failure has no certificate to go on with.
    page.browser_state("web", failed(-105, None))?;
    assert!(page.says("error -105 nil"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_ask_the_kit_does_not_know_is_refused_to_the_page_and_does_not_fail_it() -> Result<(), Error> {
    for asks in [
        r#"{ command = "teleport" }"#,
        r#"{ teleport = true }"#,
        r#"{ { command = "stop" }, { command = "teleport" } }"#,
    ] {
        let mut page = open(&asking(asks))?;
        page.browser_state("web", BrowserState::default())?;
        page.key(Press::new(Key::Character('x'), Mods::default()))?;
        assert!(page.says("refused ask"), "{asks}: {:?}", page.words());
        assert!(
            page.browser_asks()
                .iter()
                .all(|(_, ask)| *ask != BrowserAsk::Unknown),
            "{asks}: the host was given it"
        );
    }
    // A table of no asks is no asks.
    let mut page = open(&asking("{}"))?;
    page.browser_state("web", BrowserState::default())?;
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    assert!(page.browser_asks().is_empty());
    assert!(!page.says("refused"), "{:?}", page.words());
    // A page that says two things of one ask, or a command that is no word, is still a mistake.
    for asks in [
        r#"{ go = "https://example.com/", zoom = 2 }"#,
        r#"{ command = 5 }"#,
        r#"{ command = "find" }"#,
        r#"{ zoom = "big" }"#,
    ] {
        let mut page = open(&asking(asks))?;
        page.browser_state("web", BrowserState::default())?;
        assert!(
            matches!(
                page.key(Press::new(Key::Character('x'), Mods::default())),
                Err(Error::Ended(Fault::Failed(_)))
            ),
            "{asks}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_a_search_finds_and_how_large_the_page_is_shown_reach_the_page_with_the_rest_of_the_state()
-> Result<(), Error> {
    let mut page = open(&asking("{}"))?;
    page.browser_state("web", BrowserState::default())?;
    assert!(page.says("state found=-/- zoom=1"), "{:?}", page.words());
    let state = BrowserState {
        found: Some(BrowserFound {
            count: 12,
            current: Some(3),
        }),
        zoom: 1.5,
        ..BrowserState::default()
    };
    page.browser_state("web", state)?;
    assert!(page.says("state found=12/3 zoom=1.5"), "{:?}", page.words());
    // A search with no match is a count of none and no match the browser is at.
    let state = BrowserState {
        found: Some(BrowserFound {
            count: 0,
            current: None,
        }),
        ..BrowserState::default()
    };
    page.browser_state("web", state)?;
    assert!(page.says("state found=0/- zoom=1"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_link_to_a_new_window_says_whether_the_person_asked_for_it_behind_the_page() -> Result<(), Error>
{
    let mut page = open(&asking("{}"))?;
    page.browser_window("web", "https://example.org/", false)?;
    assert!(
        page.says("window https://example.org/ false"),
        "{:?}",
        page.words()
    );
    page.browser_window("web", "https://example.net/", true)?;
    assert!(
        page.says("window https://example.net/ true"),
        "{:?}",
        page.words()
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_host_that_shows_no_browser_is_asked_nothing_and_has_a_placeholder_in_the_room()
-> Result<(), Error> {
    let mut page = Headless::script(script(r#"pencere.browser("web")"#))
        .size(800.0, 600.0)
        .browsers(false)
        .open()?;
    // The page is told the status once, with the sentence for the person.
    let told: Vec<_> = browser_events(&page)
        .into_iter()
        .filter_map(|event| match event {
            Event::Browser { state, .. } => Some((state.status.clone(), state.message.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        told,
        [("unsupported".to_owned(), Some(UNSUPPORTED.to_owned()))]
    );
    assert!(page.says(UNSUPPORTED), "{:?}", page.words());
    assert!(
        page.list()
            .items
            .iter()
            .all(|item| !matches!(item, Paint::Browser(_)))
    );
    // What the page asks of it (here a refused address as well as a good one) never reaches a host
    // that shows none.
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    page.browser_window("web", "https://example.org/", false)?;
    assert!(page.browser_asks().is_empty());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_browser_of_another_profile_under_the_same_name_is_another_browser_and_is_told_so()
-> Result<(), Error> {
    let source = r#"
local profile = "a"
return {
	render = function()
		return pencere.div():size_full():child(pencere.browser("web", { profile = profile }):grow(1))
	end,
	handle = function(event)
		if event.type == "key" then
			profile = "b"
			return true
		end
	end,
}
"#;
    let mut page = Headless::script(source)
        .size(400.0, 300.0)
        .browsers(false)
        .open()?;
    assert_eq!(browser_events(&page).len(), 1);
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    assert_eq!(page.browsers()[0].options.profile.as_deref(), Some("b"));
    assert_eq!(browser_events(&page).len(), 2, "told again, as a new one");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_that_names_a_browser_wrongly_fails_where_it_does() {
    for (room, why) in [
        (r#"pencere.browser("web", { profile = "Work" })"#, "profile"),
        (r#"pencere.browser("web", { profile = "" })"#, "profile"),
        (
            &format!(
                r#"pencere.browser("web", {{ profile = "{}" }})"#,
                "a".repeat(33)
            ),
            "profile",
        ),
        (r#"pencere.browser("web", { windows = "tab" })"#, "windows"),
        (r#"pencere.browser("web", { keys = { "mod+" } })"#, "key"),
        (
            r#"pencere.browser("web", { url = "https://example.com" })"#,
            "no option url",
        ),
        (r#"pencere.browser()"#, "named"),
    ] {
        let failed = match open(&script(room)).map(drop) {
            Err(Error::Ended(Fault::Failed(failed))) => failed,
            other => panic!("{room}: expected the page to fail, it is {other:?}"),
        };
        assert!(failed.contains(why), "{room}: {failed}");
    }
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_example_asks_for_its_first_address_when_the_browser_is_ready_and_says_what_it_was_told()
-> Result<(), Error> {
    let mut page = open(PAGE)?;
    page.browser_state(
        "web",
        BrowserState::with_status(BrowserState::STARTING, Some("The browser is starting.")),
    )?;
    assert!(page.browser_asks().is_empty());
    assert!(page.says("The browser is starting."));
    page.browser_state("web", BrowserState::default())?;
    assert_eq!(
        page.browser_asks(),
        [(
            Id::named("web"),
            BrowserAsk::Go("https://example.com/".to_owned())
        )]
    );
    Ok(())
}

/// A page that asks its browser to go somewhere in the reply to a timer (`y`), to its program's
/// answer (`z`) and to a key (any other).
const LATER: &str = r#"
local fired, answered = false, false
return {
	render = function()
		return pencere.div():size_full()
			:child(pencere.text((fired and "fired" or "waiting") .. " " .. (answered and "answered" or "asking")))
			:child(pencere.browser("web"):grow(1))
	end,
	handle = function(event)
		if event.type == "key" and event.key == "y" then
			pencere.time.after(0.1, function()
				fired = true
				pencere.tell_browser("web", { go = "https://timer.example/" })
				return true
			end)
		elseif event.type == "key" and event.key == "z" then
			pencere.call("probe", {}, function()
				answered = true
				pencere.tell_browser("web", { go = "https://call.example/" })
				return true
			end)
		elseif event.type == "key" then
			pencere.tell_browser("web", { go = "https://key.example/" })
			return false
		end
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_the_page_asks_of_a_browser_on_a_timer_or_its_programs_answer_reaches_the_host()
-> Result<(), Error> {
    let mut page = open(LATER)?;
    page.browser_state("web", BrowserState::default())?;
    let last = |page: &Headless| page.browser_asks().last().cloned();
    let go = |url: &str| Some((Id::named("web"), BrowserAsk::Go(url.to_owned())));
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    assert_eq!(last(&page), go("https://key.example/"));
    // A timer's reply: the timer ran (the page says so) and its ask reached the host.
    page.key(Press::new(Key::Character('y'), Mods::default()))?;
    page.advance(0.5)?;
    assert!(page.says("fired asking"), "{:?}", page.words());
    assert_eq!(last(&page), go("https://timer.example/"));
    // The reply to the program's answer.
    page.key(Press::new(Key::Character('z'), Mods::default()))?;
    assert!(page.answer("probe", Ok(serde_json::json!({})))?);
    assert!(page.says("fired answered"), "{:?}", page.words());
    assert_eq!(last(&page), go("https://call.example/"));
    assert_eq!(page.browser_asks().len(), 3, "{:?}", page.browser_asks());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_reply_asks_its_browsers_64_things_at_most_and_a_page_that_asks_more_fails_saying_so()
-> Result<(), Error> {
    let mut page = open(
        r#"
return {
	render = function()
		return pencere.div():size_full():child(pencere.browser("web"):grow(1))
	end,
	handle = function(event)
		if event.type == "key" then
			local asks = {}
			for i = 1, (event.key == "a" and 64 or 65) do
				asks[i] = { command = "stop" }
			end
			pencere.tell_browser("web", asks)
			return false
		end
	end,
}
"#,
    )?;
    page.key(Press::new(Key::Character('a'), Mods::default()))?;
    assert_eq!(page.browser_asks().len(), 64);
    let failed = match page.key(Press::new(Key::Character('b'), Mods::default())) {
        Err(Error::Ended(Fault::Failed(failed))) => failed,
        other => panic!("expected the page to fail, it is {other:?}"),
    };
    assert!(failed.contains("at most 64"), "{failed}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_timers_that_come_together_ask_of_the_browsers_all_reaches_the_host() -> Result<(), Error> {
    let mut page = open(
        r#"
return {
	render = function()
		return pencere.div():size_full()
			:child(pencere.browser("web"):grow(1))
			:child(pencere.browser("side"):grow(1))
	end,
	handle = function(event)
		if event.type == "key" then
			pencere.time.after(0.1, function() pencere.tell_browser("web", { go = "https://one.example/" }); return false end)
			pencere.time.after(0.1, function() pencere.tell_browser("side", { command = "stop" }); return false end)
			pencere.time.after(0.1, function() pencere.tell_browser("web", { { command = "reload" } }); return false end)
		end
	end,
}
"#,
    )?;
    page.key(Press::new(Key::Character('x'), Mods::default()))?;
    page.advance(0.5)?;
    let of = |name: &str| -> Vec<BrowserAsk> {
        page.browser_asks()
            .iter()
            .filter(|(id, _)| *id == Id::named(name))
            .map(|(_, ask)| ask.clone())
            .collect()
    };
    assert_eq!(
        of("web"),
        [
            BrowserAsk::Go("https://one.example/".to_owned()),
            BrowserAsk::Reload { cache: true }
        ]
    );
    assert_eq!(of("side"), [BrowserAsk::Stop]);
    Ok(())
}

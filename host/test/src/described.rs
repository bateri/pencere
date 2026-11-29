//! Every function a test file can call (`require("pencere.test")`, written in api.lua) is described
//! where it is defined, by a comment that opens with how it is called: `-- page:press(keys): …`,
//! `-- locator:fill(text): …`, `-- expect(value):to_equal(expected): …`, `-- test.open(options): …`.
//! The site's reference of the test API is made of those comments. So a function a test can call and
//! no comment describes, a comment that describes a function there is not, and a function of the
//! page that is passed on to the runner's page with nothing there to take it are each a mistake.

use std::collections::BTreeSet;

const API: &str = include_str!("api.lua");
const RUNNER: [&str; 3] = [
    include_str!("page.rs"),
    include_str!("page/browsing.rs"),
    include_str!("page/inspecting.rs"),
];

/// The receivers a function is called on, as a description writes them.
const RECEIVERS: [(&str, &str); 4] = [
    ("test", "M"),
    ("locator", "Locator"),
    ("page", "Page"),
    ("expect", "Expect"),
];

/// The word that opens a name: letters, digits and `_`.
fn word(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

/// The names in the first string literal of each call of `call(` in `text`.
fn first_arguments<'a>(text: &'a str, call: &str) -> Vec<&'a str> {
    text.match_indices(call)
        .filter_map(|(at, _)| {
            // The name may stand on the next line, where a long call is broken.
            let rest = text[at + call.len()..].trim_start().strip_prefix('"')?;
            Some(word(rest))
        })
        .collect()
}

/// The names of the page's functions that are passed on to the runner's page as they are: the list
/// the loop under "the page" goes through.
fn passed_on() -> Vec<&'static str> {
    let start = API
        .find("-- ---- the page ")
        .expect("api.lua has a part for the page");
    let list = &API[start..];
    let open = list
        .find("for _, name in ipairs({")
        .expect("the page's list of names");
    let close = list[open..]
        .find("}) do")
        .expect("the end of the page's list")
        + open;
    list[open..close]
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("--"))
        .flat_map(|line| line.split(','))
        .filter_map(|part| {
            let part = part.trim().strip_prefix('"')?;
            Some(word(part))
        })
        .collect()
}

/// The functions a test can call, by the receiver a description writes: `test`, `locator`, `page`
/// and `expect`.
fn public() -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for (receiver, table) in RECEIVERS {
        for line in API.lines() {
            for prefix in [format!("function {table}:"), format!("function {table}.")] {
                if let Some(rest) = line.strip_prefix(prefix.as_str()) {
                    found.insert((receiver.to_owned(), word(rest).to_owned()));
                }
            }
            if let Some(rest) = line.strip_prefix(&format!("{table}[\"")) {
                found.insert((receiver.to_owned(), word(rest).to_owned()));
            }
            if let Some(rest) = line.strip_prefix(&format!("{table}."))
                && rest.contains(" = ")
            {
                found.insert((receiver.to_owned(), word(rest).to_owned()));
            }
        }
    }
    for name in first_arguments(API, "\nby_point(") {
        found.insert(("locator".to_owned(), name.to_owned()));
    }
    for name in passed_on() {
        found.insert(("page".to_owned(), name.to_owned()));
    }
    // The module is called too: `test(name, fn)` registers a test.
    found.insert(("test".to_owned(), String::new()));
    // What starts with two underscores is the runner's, not a test's.
    found.retain(|(_, name)| !name.starts_with("__"));
    found
}

/// The functions the comments of api.lua describe, by the receiver they write.
fn described() -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for line in API.lines() {
        // A description may stand indented, in the list of the page's functions.
        let Some(said) = line.trim_start().strip_prefix("-- ") else {
            continue;
        };
        for (receiver, _) in RECEIVERS {
            let Some(rest) = said.strip_prefix(receiver) else {
                continue;
            };
            // `expect(value):to_equal(…)`: the subject is said in the parentheses.
            let rest = if receiver == "expect" {
                match rest
                    .strip_prefix('(')
                    .and_then(|inner| inner.split_once("):"))
                {
                    Some((_, name)) => name,
                    None => continue,
                }
            } else if let Some(name) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('.')) {
                name
            } else if receiver == "test" && rest.starts_with('(') {
                // `test(name, fn)`, the module itself.
                found.insert(("test".to_owned(), String::new()));
                continue;
            } else {
                continue;
            };
            let name = word(rest);
            if !name.is_empty() && rest[name.len()..].starts_with('(') {
                found.insert((receiver.to_owned(), name.to_owned()));
            }
        }
    }
    found
}

fn written((receiver, name): &(String, String)) -> String {
    match (receiver.as_str(), name.is_empty()) {
        ("test", true) => "test(…)".to_owned(),
        ("test", false) => format!("test.{name}"),
        ("expect", _) => format!("expect(…):{name}"),
        _ => format!("{receiver}:{name}"),
    }
}

#[test]
#[ignore = "until every function of api.lua is described"]
fn every_function_a_test_can_call_is_described_where_it_is_defined() {
    let public = public();
    let described = described();
    let missing: Vec<String> = public.difference(&described).map(written).collect();
    let stray: Vec<String> = described.difference(&public).map(written).collect();
    assert!(
        missing.is_empty() && stray.is_empty(),
        "api.lua: {} functions have no description ({}), and {} descriptions name no function ({})",
        missing.len(),
        missing.join(", "),
        stray.len(),
        stray.join(", "),
    );
}

#[test]
fn every_function_of_the_page_that_is_passed_on_has_a_function_of_the_runner_to_take_it() {
    let runner: BTreeSet<&str> = RUNNER
        .iter()
        .flat_map(|text| {
            let mut names = first_arguments(text, "add_method(");
            names.extend(first_arguments(text, "add_method_mut("));
            names
        })
        .collect();
    let mut wanted: Vec<&str> = passed_on();
    // A locator's point and its id are the runner's too.
    for line in API.lines().filter(|line| line.starts_with("by_point(")) {
        wanted.extend(line.split('"').skip(3).step_by(2));
    }
    let nothing: Vec<&str> = wanted
        .into_iter()
        .filter(|name| !runner.contains(name))
        .collect();
    assert!(
        nothing.is_empty(),
        "api.lua passes these on to the runner's page, which has nothing of the name: {}",
        nothing.join(", ")
    );
}

//! `regex`: patterns that are typed by a person, for a search. The standard library's tool for text
//! is Lua's own patterns, which have no alternation and no classes of letters; a program that lets the
//! person search with a pattern of their own needs the usual kind.
//!
//! The syntax is the one of regular expressions in most languages, without what needs a search to go
//! back: groups, `|`, repeats, `\d \w \s \b`, classes such as `\p{L}`, flags such as `(?i)`; no
//! back-references and no look-ahead or look-behind, which are refused with the words of what is
//! wrong. In return the time a search takes grows with the text and the size of the pattern, never
//! with the number of ways the pattern can match, so a pattern a person typed or a page sent cannot
//! hold the app.

use mlua::{Function, Lua, Table, UserData, UserDataMethods, Value};
use regex::{Captures, Regex, RegexBuilder};

/// How big a pattern may be once it is compiled (the size of the engine's program, in bytes). A
/// search takes time in proportion to it, and a pattern such as `(\w{1000}){1000}` is made to be big.
const SIZE_LIMIT: usize = 1 << 20;

/// How deep groups may nest in a pattern.
const NEST_LIMIT: u32 = 100;

/// How much a search for whole words may read again, as a multiple of the text and a floor. A match
/// that is a part of a word is passed over, and the search goes on from the next place; text made of
/// such matches would read the same stretch again and again. Past this the search says so and stops.
const RETRY_FACTOR: usize = 4;
const RETRY_FLOOR: usize = 1 << 16;

/// The table of `regex`.
pub fn natives(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    // regex.new(pattern[, { ignore_case =, whole_word =, multi_line =, dot_all = }]) -> a pattern with
    // `:find`, `:match`, `:matches`, `:lines`, `:replace` and `:split`. A pattern that is not one raises,
    // with the words of what is wrong. `whole_word` is a match that has no letter, digit or `_` before it or
    // after it; `multi_line` makes `^` and `$` the edges of a line; `dot_all` lets `.` match a line end.
    table.set(
        "new",
        lua.create_function(|_, (pattern, options): (String, Option<Table>)| {
            if let Some(options) = &options {
                super::options::check("regex.new", options)?;
            }
            let flag = |name: &str| -> mlua::Result<bool> {
                Ok(match &options {
                    Some(options) => options.get::<Option<bool>>(name)?.unwrap_or(false),
                    None => false,
                })
            };
            let flags = Flags {
                ignore_case: flag("ignore_case")?,
                whole_word: flag("whole_word")?,
                multi_line: flag("multi_line")?,
                dot_all: flag("dot_all")?,
            };
            compile(&pattern, flags).map_err(|why| {
                let failure = super::failure::Failure::new(
                    "invalid",
                    format!("regex.new: {}", readable(&why)),
                );
                match place(&why, &pattern) {
                    Some(at) => failure.at(at),
                    None => failure,
                }
                .raise()
            })
        })?,
    )?;

    // regex.escape(text) -> a pattern that matches the text and nothing else.
    table.set(
        "escape",
        lua.create_function(|_, text: String| Ok(regex::escape(&text)))?,
    )?;
    Ok(table)
}

/// A pattern, compiled.
struct Pattern {
    re: Regex,
    /// Only a match with no letter, digit or `_` beside it counts.
    whole_word: bool,
}

/// What a pattern is asked to do besides what it says.
#[derive(Clone, Copy, Default)]
struct Flags {
    ignore_case: bool,
    whole_word: bool,
    multi_line: bool,
    dot_all: bool,
}

#[cfg(test)]
fn build(pattern: &str, ignore_case: bool, whole_word: bool) -> Result<Pattern, String> {
    let flags = Flags {
        ignore_case,
        whole_word,
        ..Flags::default()
    };
    compile(pattern, flags).map_err(|why| readable(&why))
}

fn compile(pattern: &str, flags: Flags) -> Result<Pattern, regex::Error> {
    RegexBuilder::new(pattern)
        .case_insensitive(flags.ignore_case)
        .multi_line(flags.multi_line)
        .dot_matches_new_line(flags.dot_all)
        .size_limit(SIZE_LIMIT)
        .nest_limit(NEST_LIMIT)
        .build()
        .map(|re| Pattern {
            re,
            whole_word: flags.whole_word,
        })
}

/// Where in a pattern of one line the engine's message puts its mark: the byte, counted from 1.
fn place(error: &regex::Error, pattern: &str) -> Option<usize> {
    let regex::Error::Syntax(text) = error else {
        return None;
    };
    let mut lines = text.lines();
    let (_, shown, mark) = (lines.next()?, lines.next()?, lines.next()?);
    // The pattern and the mark are shown under four spaces.
    if shown.trim() != pattern {
        return None;
    }
    let column = mark.find('^')?.checked_sub(4)?;
    pattern
        .char_indices()
        .nth(column)
        .map(|(offset, _)| offset + 1)
        .or(Some(pattern.len() + 1))
}

/// What is wrong with a pattern, in a line: the engine's own message has the pattern and a mark
/// under the place in it, over several lines.
fn readable(error: &regex::Error) -> String {
    match error {
        regex::Error::Syntax(text) => {
            let said = text
                .lines()
                .rev()
                .find_map(|line| line.trim().strip_prefix("error:"))
                .map_or(text.as_str(), str::trim);
            if said.contains("backreferences") {
                "this pattern uses a back-reference, which search does not support".to_owned()
            } else if said.contains("look-around") {
                "this pattern uses look-ahead or look-behind, which search does not support"
                    .to_owned()
            } else {
                said.to_owned()
            }
        }
        regex::Error::CompiledTooBig(_) => "the pattern is too big".to_owned(),
        other => other.to_string(),
    }
}

/// Whether a character is part of a word: a letter, a digit or `_`.
fn is_word(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

/// Whether the text from `start` to `end` has no part of a word beside it.
fn is_whole(text: &str, start: usize, end: usize) -> bool {
    let before = text.get(..start).and_then(|head| head.chars().next_back());
    let after = text.get(end..).and_then(|tail| tail.chars().next());
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

/// The first place at or after `at` that has no part of a word before it, none where there is no
/// such place left.
fn next_edge(text: &str, at: usize) -> Option<usize> {
    if !text.get(..at)?.chars().next_back().is_some_and(is_word) {
        return Some(at);
    }
    // The place after a character is one when the character is not part of a word.
    text.get(at..)?
        .char_indices()
        .find(|(_, ch)| !is_word(*ch))
        .map(|(offset, ch)| at + offset + ch.len_utf8())
}

impl Pattern {
    /// The first match from the byte `from` (a place between characters), as the places it starts
    /// and ends.
    fn find(&self, text: &str, from: usize) -> Result<Option<(usize, usize)>, String> {
        if !self.whole_word {
            return Ok(self
                .re
                .find_at(text, from)
                .map(|found| (found.start(), found.end())));
        }
        // The search goes where a whole word can begin, and a match that is a part of a word is
        // passed over: the next try is from the character after its start.
        let budget = text
            .len()
            .saturating_mul(RETRY_FACTOR)
            .saturating_add(RETRY_FLOOR);
        let mut spent = 0usize;
        let mut at = from;
        loop {
            let Some(place) = next_edge(text, at) else {
                return Ok(None);
            };
            let Some(found) = self.re.find_at(text, place) else {
                return Ok(None);
            };
            if is_whole(text, found.start(), found.end()) {
                return Ok(Some((found.start(), found.end())));
            }
            spent = spent.saturating_add(found.end().saturating_sub(place) + 1);
            if spent > budget {
                return Err(
                    "the search gave up: this text has too many places where the pattern matches a part of a word"
                        .to_owned(),
                );
            }
            let Some(ch) = text
                .get(found.start()..)
                .and_then(|tail| tail.chars().next())
            else {
                return Ok(None);
            };
            at = found.start() + ch.len_utf8();
        }
    }
}

/// Where a search that begins at the byte `init` (1 by default; negative counts from the end, as
/// `string.find` does) starts, in a text; none where it is past the text.
fn start_of(text: &str, init: Option<i64>) -> Option<usize> {
    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
    let init = init.unwrap_or(1);
    let from = match init {
        1.. => init - 1,
        0 => 0,
        _ => (length + init).max(0),
    };
    let mut from = usize::try_from(from).ok()?;
    if from > text.len() {
        return None;
    }
    // A start in the middle of a character is the start of the next one.
    while !text.is_char_boundary(from) {
        from += 1;
    }
    Some(from)
}

/// `limit`: how many, from 1.
fn limit_of(options: Option<&Table>, what: &str) -> mlua::Result<Option<usize>> {
    let Some(options) = options else {
        return Ok(None);
    };
    super::options::check(what, options)?;
    match options.get::<Option<i64>>("limit")? {
        None => Ok(None),
        Some(count) => usize::try_from(count)
            .ok()
            .filter(|count| *count >= 1)
            .map(Some)
            .ok_or_else(|| super::fault(format!("{what}: limit is a number of 1 or more"))),
    }
}

/// A match as the app is given it: where it is, the text of each group (`false` for one that took no part)
/// and the groups that have a name.
fn match_table(lua: &Lua, re: &Regex, found: &Captures<'_>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    if let Some(whole) = found.get(0) {
        table.set("first", whole.start() + 1)?;
        table.set("last", whole.end())?;
    }
    for index in 1..found.len() {
        match found.get(index) {
            Some(group) => table.raw_set(index, lua.create_string(group.as_str())?)?,
            None => table.raw_set(index, false)?,
        }
    }
    let names = lua.create_table()?;
    for name in re.capture_names().flatten() {
        match found.name(name) {
            Some(group) => names.set(name, lua.create_string(group.as_str())?)?,
            None => names.set(name, false)?,
        }
    }
    table.set("names", names)?;
    Ok(table)
}

impl Pattern {
    /// The first match from the byte `from`, with its groups.
    fn captures<'t>(&self, text: &'t str, from: usize) -> Result<Option<Captures<'t>>, String> {
        if !self.whole_word {
            return Ok(self.re.captures_at(text, from));
        }
        // The match a search for whole words ends with is looked for again, from its start, for its groups.
        Ok(self
            .find(text, from)?
            .and_then(|(start, _)| self.re.captures_at(text, start)))
    }

    /// Calls `take` for each match of the text, one after the other and not over one another (an empty match
    /// right after one is no match), at most `limit` of them; how many there were.
    fn each<'t>(
        &self,
        text: &'t str,
        limit: Option<usize>,
        mut take: impl FnMut(&Captures<'t>) -> mlua::Result<()>,
    ) -> mlua::Result<usize> {
        let (mut from, mut count, mut after) = (0usize, 0usize, None);
        while from <= text.len() && limit.is_none_or(|most| count < most) {
            let Some(found) = self
                .captures(text, from)
                .map_err(|why| super::fault(format!("regex: {why}")))?
            else {
                break;
            };
            let Some(whole) = found.get(0) else { break };
            let (start, end) = (whole.start(), whole.end());
            let empty_after_one = start == end && after == Some(start);
            if !empty_after_one {
                take(&found)?;
                count += 1;
                after = Some(end);
            }
            from = if start == end {
                match text.get(end..).and_then(|rest| rest.chars().next()) {
                    Some(ch) => end + ch.len_utf8(),
                    None => break,
                }
            } else {
                end
            };
        }
        Ok(count)
    }
}

impl UserData for Pattern {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // pattern:find(text[, init]) -> first, last: where the first match from the byte `init` (1 by
        // default; negative counts from the end, as `string.find` does) is, as `string.find` says it;
        // last is first - 1 for a match with nothing in it. nil when there is none. The text is UTF-8.
        methods.add_method(
            "find",
            |_, this, (text, init): (mlua::String, Option<i64>)| {
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex find: the text is not UTF-8"))?;
                let Some(from) = start_of(&text, init) else {
                    return Ok((None, None));
                };
                let found = this
                    .find(&text, from)
                    .map_err(|why| super::fault(format!("regex find: {why}")))?;
                Ok(match found {
                    Some((start, end)) => (Some(start + 1), Some(end)),
                    None => (None, None),
                })
            },
        );
        // pattern:match(text[, init]) -> { first, last, [n] = the text of group n or false, names = {} }
        // for the first match, nil when there is none.
        methods.add_method(
            "match",
            |lua, this, (text, init): (mlua::String, Option<i64>)| {
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex match: the text is not UTF-8"))?;
                let Some(from) = start_of(&text, init) else {
                    return Ok(None);
                };
                let found = this
                    .captures(&text, from)
                    .map_err(|why| super::fault(format!("regex match: {why}")))?;
                found
                    .map(|found| match_table(lua, &this.re, &found))
                    .transpose()
            },
        );
        // pattern:matches(text[, { limit = }]) -> a list of what `match` gives, one for each match.
        methods.add_method(
            "matches",
            |lua, this, (text, options): (mlua::String, Option<Table>)| {
                let most = limit_of(options.as_ref(), "regex.matches")?;
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex matches: the text is not UTF-8"))?;
                let list = lua.create_table()?;
                let mut index = 0;
                this.each(&text, most, |found| {
                    index += 1;
                    list.raw_set(index, match_table(lua, &this.re, found)?)
                })?;
                Ok(list)
            },
        );
        // pattern:lines(text[, { limit = }]) -> { { line, first, last } }: each line (ended by `\n`, `\r\n` or
        // a lone `\r`) that has a match in it, with the number of the line and where its first match is in it.
        methods.add_method(
            "lines",
            |lua, this, (text, options): (mlua::String, Option<Table>)| {
                let most = limit_of(options.as_ref(), "regex.lines")?;
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex lines: the text is not UTF-8"))?;
                let list = lua.create_table()?;
                let mut count = 0;
                for (number, (from, to)) in super::text::line_spans(text.as_bytes())
                    .into_iter()
                    .enumerate()
                {
                    if most.is_some_and(|most| count >= most) {
                        break;
                    }
                    let line = text.get(from..to).unwrap_or_default();
                    let found = this
                        .find(line, 0)
                        .map_err(|why| super::fault(format!("regex lines: {why}")))?;
                    if let Some((start, end)) = found {
                        let entry = lua.create_table()?;
                        entry.set("line", number + 1)?;
                        entry.set("first", start + 1)?;
                        entry.set("last", end)?;
                        count += 1;
                        list.raw_set(count, entry)?;
                    }
                }
                Ok(list)
            },
        );
        // pattern:replace(text, replacement | fn[, { limit = }]) -> text, count. A replacement that is text
        // says `$1`, `${name}` for a group and `$$` for a `$`; a function is given what `match` gives and
        // answers the text that is put there (nil or false leaves the match as it is).
        methods.add_method(
            "replace",
            |lua, this, (text, with, options): (mlua::String, Value, Option<Table>)| {
                let most = limit_of(options.as_ref(), "regex.replace")?;
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex replace: the text is not UTF-8"))?;
                let with = match with {
                    Value::String(with) => Replacement::Text(with.as_bytes().to_vec()),
                    Value::Function(func) => Replacement::Call(func),
                    _ => {
                        return Err(super::fault(
                            "regex replace: the replacement is text or a function",
                        ));
                    }
                };
                let mut made: Vec<u8> = Vec::with_capacity(text.len());
                let mut last = 0usize;
                let count = this.each(&text, most, |found| {
                    let Some(whole) = found.get(0) else {
                        return Ok(());
                    };
                    made.extend_from_slice(text.get(last..whole.start()).unwrap_or_default().as_bytes());
                    last = whole.end();
                    match &with {
                        Replacement::Text(replacement) => {
                            let replacement = String::from_utf8_lossy(replacement);
                            let mut expanded = String::new();
                            found.expand(&replacement, &mut expanded);
                            made.extend_from_slice(expanded.as_bytes());
                        }
                        Replacement::Call(func) => {
                            match func.call::<Value>(match_table(lua, &this.re, found)?)? {
                                Value::Nil | Value::Boolean(false) => {
                                    made.extend_from_slice(whole.as_str().as_bytes());
                                }
                                Value::String(said) => made.extend_from_slice(&said.as_bytes()),
                                _ => {
                                    return Err(super::fault(
                                        "regex replace: the function answers text, or nil to leave the match",
                                    ));
                                }
                            }
                        }
                    }
                    Ok(())
                })?;
                made.extend_from_slice(text.get(last..).unwrap_or_default().as_bytes());
                Ok((lua.create_string(made)?, count))
            },
        );
        // pattern:split(text[, limit]) -> the pieces of the text between the matches; with a `limit` of n,
        // at most n pieces, the last one the rest of the text.
        methods.add_method(
            "split",
            |lua, this, (text, limit): (mlua::String, Option<i64>)| {
                let most = match limit {
                    None => None,
                    Some(count) => Some(
                        usize::try_from(count)
                            .ok()
                            .filter(|count| *count >= 1)
                            .ok_or_else(|| {
                                super::fault("regex split: limit is a number of 1 or more")
                            })?
                            - 1,
                    ),
                };
                let text = text
                    .to_str()
                    .map_err(|_| super::fault("regex split: the text is not UTF-8"))?;
                let list = lua.create_table()?;
                let (mut last, mut index) = (0usize, 0usize);
                this.each(&text, most, |found| {
                    if let Some(whole) = found.get(0) {
                        index += 1;
                        list.raw_set(
                            index,
                            lua.create_string(text.get(last..whole.start()).unwrap_or_default())?,
                        )?;
                        last = whole.end();
                    }
                    Ok(())
                })?;
                list.raw_set(
                    index + 1,
                    lua.create_string(text.get(last..).unwrap_or_default())?,
                )?;
                Ok(list)
            },
        );
    }
}

/// What a match is replaced with.
enum Replacement {
    Text(Vec<u8>),
    Call(Function),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The places a pattern finds one after the other, as an app that goes through a text does.
    fn all(pattern: &str, ignore_case: bool, whole: bool, text: &str) -> Vec<(usize, usize)> {
        let pattern = build(pattern, ignore_case, whole).unwrap_or_else(|why| panic!("{why}"));
        let mut found = Vec::new();
        let mut at = 0;
        while let Some((start, end)) = pattern.find(text, at).unwrap_or_else(|why| panic!("{why}"))
        {
            found.push((start, end));
            at = end.max(start + 1);
        }
        found
    }

    #[test]
    fn a_whole_word_has_no_word_letters_beside_it() {
        assert_eq!(
            all("order", false, true, "order orders (order)_order"),
            [(0, 5), (14, 19)]
        );
        assert_eq!(all("foo\\(", false, true, "foo( xfoo("), [(0, 4)]);
        assert_eq!(
            all("orders?\\b", false, false, "order orders ordered"),
            [(0, 5), (6, 12)]
        );
        // Letters and digits of every script are parts of a word.
        assert_eq!(all("ab", false, true, "éab ab aé"), [(5, 7)]);
        // The word is looked at from where the search begins, too: the `a` of `ba` is not a word.
        let pattern = build("a", false, true).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(pattern.find("ba a", 1), Ok(Some((3, 4))));
    }

    #[test]
    fn what_needs_a_search_to_go_back_is_refused_in_words() {
        let why = |pattern: &str| match build(pattern, false, false) {
            Ok(_) => String::new(),
            Err(why) => why,
        };
        assert_eq!(
            why("(a)\\1"),
            "this pattern uses a back-reference, which search does not support"
        );
        assert_eq!(
            why("(?<=a)b"),
            "this pattern uses look-ahead or look-behind, which search does not support"
        );
        assert_eq!(
            why("a(?!b)"),
            "this pattern uses look-ahead or look-behind, which search does not support"
        );
        assert_eq!(why("("), "unclosed group");
        assert_eq!(why("(\\w{1000}){1000}"), "the pattern is too big");
        // A group cannot be left by a pattern that is a part of a larger one: it is a pattern alone.
        assert_eq!(why("a)|(b"), "unopened group");
    }

    #[test]
    fn a_pattern_that_would_backtrack_for_ever_is_searched_in_the_time_of_the_text() {
        let started = std::time::Instant::now();
        let text = format!("{}b", "a".repeat(200_000));
        assert_eq!(all("(a+)+$", false, false, &text), []);
        assert_eq!(all("(a|aa)+$", false, false, &text), []);
        assert_eq!(all("(x+x+)+y", false, false, &"x".repeat(200_000)), []);
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
    }

    #[test]
    fn a_search_for_whole_words_over_text_made_of_parts_of_words_stops_instead_of_going_on() {
        // Every match is the run of spaces and the `x` after it, and a word follows the `x`: the
        // match is passed over, and the next try is from the next space.
        let text = format!("{}xy", " ".repeat(100_000));
        let pattern = build(" *x", false, true).unwrap_or_else(|why| panic!("{why}"));
        let started = std::time::Instant::now();
        let outcome = pattern.find(&text, 0);
        assert!(outcome.is_err(), "{outcome:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        // A run of one word is passed over in a step, not one for each of its letters.
        let word = format!("{}b c", "a".repeat(100_000));
        let pattern = build("a+", false, true).unwrap_or_else(|why| panic!("{why}"));
        assert_eq!(pattern.find(&word, 0), Ok(None));
    }
}

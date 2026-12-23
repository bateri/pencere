//! `pencere-drive`: a page of pencere's native views, driven.
//!
//! A page of the kit is a module or a script in a sandbox ([`pencere_sandbox`]) that hands out a
//! tree of boxes and lines of text ([`pencere_view`]) and answers what the person does. Between the
//! two stands what the kit's specification (`kit/spec/host.md`) asks of every host: the page laid out, its
//! boxes scrolled, its editors (`pencere-editor`) put in their rooms, a key sent to the page's
//! command for it, an editor's or the page, its replies done, its wakes given, what it says to its
//! program carried. That is this crate, written once, so that every host does it the same way:
//! [`Page`].
//!
//! What only a host can do stays the host's: measuring text and drawing the draw list in its fonts
//! and colours, its keyboard and input method, its pasteboard, its pointer, its fields, its menus,
//! its browser, its screen reader, its clock and its program. The drive tells the host what to do
//! ([`Drained`], [`Host`]) and never waits for it.
//!
//! The crate knows no window, no renderer, no font and no terminal.

pub mod audit;
mod browsers;
mod editing;
mod glide;
pub mod headless;
mod host;
mod inspect;
pub mod keyboards;
mod outline;
mod page;
pub mod reading;
mod scrolling;
mod selecting;
#[cfg(feature = "shot")]
pub mod shot;
mod sounding;
mod waking;

pub use audit::{Finding, Flaw};
pub use browsers::{Browser, UNSUPPORTED, frame, placeholder};
pub use host::{CarryOut, Copied, Drained, Held, Host};
pub use inspect::{Cost, Inspection, Item, Said};
pub use outline::{Field, Outline, Placement, Tip, ZOOM_TEXT};
pub use page::{FrameAt, NoText, Page, PageEditors, Painted, Setup, Unreachable, carriable};
pub use pencere_editor::Route;
pub use reading::{Reading, ReadingInput, Rest};
pub use scrolling::Scrolling;

#[cfg(test)]
mod audit_tests;
#[cfg(all(test, feature = "shot"))]
mod browser_shot_tests;
#[cfg(all(test, feature = "shot"))]
mod fonts_tests;
#[cfg(test)]
mod glide_tests;
#[cfg(test)]
mod golden_tests;
#[cfg(test)]
mod headless_tests;
#[cfg(all(test, feature = "program"))]
mod in_process_tests;
#[cfg(test)]
mod inspect_tests;
#[cfg(test)]
mod keyboards_tests;
#[cfg(test)]
mod library_fuzzy_tests;
#[cfg(test)]
mod library_languages_tests;
#[cfg(test)]
mod library_markdown_tests;
#[cfg(test)]
mod library_query_tests;
#[cfg(test)]
mod library_ui_tests;
#[cfg(test)]
mod luau_browser_tests;
#[cfg(test)]
mod luau_editor_tests;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod reading_tests;
#[cfg(test)]
mod selecting_tests;
#[cfg(all(test, feature = "shot"))]
mod shot_tests;
#[cfg(all(test, feature = "shot"))]
mod slide_tests;
#[cfg(test)]
mod sounding_tests;

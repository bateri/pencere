//! The decoders of the pictures and documents that pencere's views and programs read: PNG, JPEG,
//! SVG and PDF, each a library in Rust, and the limits they are read under.
//!
//! A file here is bytes a program or a person sent: every limit is checked before the memory a
//! decoder asks for is taken ([`decode::header`] says what a raster will take before one pixel is
//! made), and a decoder that panics on a file is the file's being unreadable, not the thread's.
//! Both the sandbox, which shows the pictures a page names, and the programs' library, which makes
//! a thumbnail of a file or reads the text of a PDF, read through this crate, so that a picture is
//! taken or refused the same way in both.
//!
//! The crate knows no window, no renderer, no terminal and no WebAssembly runtime (`make check`).

pub mod decode;
#[cfg(feature = "pdf")]
pub mod pdf;
#[cfg(not(feature = "pdf"))]
#[path = "pdf_off.rs"]
pub mod pdf;
#[cfg(feature = "pdf")]
mod pdf_text;
pub mod text;
pub mod thumbnail;

#[cfg(all(test, feature = "pdf"))]
mod pdf_tests;
#[cfg(all(test, feature = "pdf"))]
mod thumbnail_tests;

/// A width and a height, in points or pixels as the one that asks says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

impl Size {
    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}

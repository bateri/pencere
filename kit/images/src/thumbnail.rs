//! What a program that is not a view asks of a picture: what it is, and a small one of it as a PNG.
//!
//! A view shows a picture within the limits of its kit ([`KIT_SIDE`], [`KIT_FILE_BYTES`], and the
//! pixels and the memory a view may hold); a file that is more than that cannot be shown at all,
//! and what a gallery wants of such a file is a picture of it that can. So the file is read under
//! the limits of a program ([`Limits::PROGRAM`]), which are wider, and the picture made of it is
//! held to the kit's, so that a view can show it: the same decoders, and a result they take.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::decode::{self, Failure, Format, Part, Raster, Vector};
use crate::pdf::Document;

/// The most pixels a picture a view shows may be wide or tall.
pub const KIT_SIDE: u32 = 4096;

/// The most bytes a file of a view's bundle may be, and so a picture it shows.
pub const KIT_FILE_BYTES: usize = 8 << 20;

/// What a file is read under.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most bytes a file may be.
    pub file_bytes: usize,
    /// The most pixels a raster picture may be wide or tall.
    pub side: u32,
    /// The most bytes of pixels a raster picture may come to once decoded, 4 a pixel.
    pub pixel_bytes: usize,
    /// The most bytes a decoder may work in besides the pixels it makes.
    pub work_bytes: usize,
}

impl Limits {
    /// What a program reads a file under: past what a view holds, so that a thumbnail can be made of
    /// a picture a view cannot show.
    pub const PROGRAM: Self = Self {
        file_bytes: 64 << 20,
        side: 16_384,
        pixel_bytes: 256 << 20,
        work_bytes: 256 << 20,
    };
}

/// What a picture is, from its header: nothing of its pixels is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub format: Format,
    /// The size it is shown at (a drawing's or a page's own size, rounded up), of the first page.
    pub width: u32,
    pub height: u32,
    pub pages: usize,
}

/// Runs `work` so that a decoder's panic on a file is the file's being unreadable and not the
/// thread's.
pub fn contained<T>(work: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Failure::Broken("the decoder could not read it".into())))
}

fn checked(bytes: &[u8], limits: &Limits) -> Result<Format, Failure> {
    if bytes.len() > limits.file_bytes {
        return Err(Failure::Source {
            bytes: bytes.len(),
            most: limits.file_bytes,
        });
    }
    decode::sniff(bytes).ok_or(Failure::Unknown)
}

fn whole(points: f32) -> u32 {
    points.ceil().max(1.0) as u32
}

/// What `bytes` is: its format, its size and how many pages it has.
pub fn info(bytes: &Arc<[u8]>, limits: &Limits) -> Result<Info, Failure> {
    let format = checked(bytes, limits)?;
    contained(|| match format {
        Format::Png | Format::Jpeg => {
            let header = decode::header(bytes, format)?;
            Ok(Info {
                format,
                width: header.width,
                height: header.height,
                pages: 1,
            })
        }
        Format::Svg => {
            let (width, height) = Vector::parse(bytes)?.natural();
            Ok(Info {
                format,
                width: whole(width),
                height: whole(height),
                pages: 1,
            })
        }
        Format::Pdf => {
            let document = Document::parse(bytes)?;
            let first = document.sizes().first().copied().unwrap_or_default();
            Ok(Info {
                format,
                width: whole(first.w),
                height: whole(first.h),
                pages: document.sizes().len(),
            })
        }
    })
}

/// What a thumbnail is asked to fit in, and which page of the file it is of.
#[derive(Clone, Copy, Debug)]
pub struct Wanted {
    pub width: u32,
    pub height: u32,
    /// From 0.
    pub page: usize,
}

/// A PNG of the picture in `bytes` (the page `wanted.page` of a PDF) that fits in `wanted.width` by
/// `wanted.height`, the proportions kept, and is held to a view's limits: no side past
/// [`KIT_SIDE`], no more bytes than [`KIT_FILE_BYTES`]. A raster picture is not made larger; a
/// drawing or a page is drawn at the size, and is as sharp.
pub fn thumbnail(bytes: &Arc<[u8]>, wanted: Wanted, limits: &Limits) -> Result<Vec<u8>, Failure> {
    let format = checked(bytes, limits)?;
    if wanted.width == 0 || wanted.height == 0 || wanted.width.max(wanted.height) > KIT_SIDE {
        return Err(Failure::TooLarge {
            width: wanted.width,
            height: wanted.height,
            side: KIT_SIDE,
        });
    }
    if wanted.page != 0 && format != Format::Pdf {
        return Err(Failure::Broken("it has no such page".into()));
    }
    let raster = contained(|| match format {
        Format::Png | Format::Jpeg => {
            let whole = decode::raster(bytes, format, &mut |width, height, working| {
                approve(limits, width, height, working)
            })?;
            let (width, height) = fit(whole.width, whole.height, wanted, false);
            Ok(decode::shrink(whole, width, height))
        }
        Format::Svg => {
            let vector = Vector::parse(bytes)?;
            let (natural_w, natural_h) = vector.natural();
            let (width, height) = fit_points(natural_w, natural_h, wanted);
            approve(limits, width, height, vector.working(width, height))?;
            vector.draw_part(width, height, Part::whole(width, height))
        }
        Format::Pdf => {
            let document = Document::parse(bytes)?;
            let size = document
                .sizes()
                .get(wanted.page)
                .copied()
                .ok_or_else(|| Failure::Broken("it has no such page".into()))?;
            let (width, height) = fit_points(size.w, size.h, wanted);
            approve(limits, width, height, document.working(width, height))?;
            document.draw_part(wanted.page, width, height, Part::whole(width, height))
        }
    })?;
    let png = contained(|| encode(&raster))?;
    if png.len() > KIT_FILE_BYTES {
        return Err(Failure::Source {
            bytes: png.len(),
            most: KIT_FILE_BYTES,
        });
    }
    Ok(png)
}

/// What a raster picture's header says it will take, against the limits.
fn approve(limits: &Limits, width: u32, height: u32, working: usize) -> Result<(), Failure> {
    if width > limits.side || height > limits.side {
        return Err(Failure::TooLarge {
            width,
            height,
            side: limits.side,
        });
    }
    if working > limits.work_bytes {
        return Err(Failure::Work {
            bytes: working,
            most: limits.work_bytes,
        });
    }
    let bytes = decode::pixel_bytes(width, height).unwrap_or(usize::MAX);
    if bytes > limits.pixel_bytes {
        return Err(Failure::Whole {
            bytes,
            most: limits.pixel_bytes,
        });
    }
    Ok(())
}

/// `width` by `height` shrunk to fit in the box, the proportions kept; `grow` lets it be made
/// larger to fill the box.
fn fit(width: u32, height: u32, wanted: Wanted, grow: bool) -> (u32, u32) {
    let scale = (f64::from(wanted.width) / f64::from(width.max(1)))
        .min(f64::from(wanted.height) / f64::from(height.max(1)));
    let scale = if grow { scale } else { scale.min(1.0) };
    let scaled = |side: u32| {
        (f64::from(side) * scale)
            .round()
            .clamp(1.0, f64::from(KIT_SIDE)) as u32
    };
    (scaled(width), scaled(height))
}

/// A drawing's or a page's own size, in points, drawn to fill the box.
fn fit_points(width: f32, height: f32, wanted: Wanted) -> (u32, u32) {
    let scale = (f64::from(wanted.width) / f64::from(width.max(f32::EPSILON)))
        .min(f64::from(wanted.height) / f64::from(height.max(f32::EPSILON)));
    let scaled = |side: f32| {
        (f64::from(side) * scale)
            .round()
            .clamp(1.0, f64::from(KIT_SIDE)) as u32
    };
    (scaled(width), scaled(height))
}

/// The pixels as a PNG: straight (not premultiplied) colour, and no alpha where none is used.
fn encode(raster: &Raster) -> Result<Vec<u8>, Failure> {
    let opaque = raster
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|&[_, _, _, alpha]| alpha == u8::MAX);
    let mut data = Vec::with_capacity(raster.pixels.len());
    for &[red, green, blue, alpha] in raster.pixels.as_chunks::<4>().0 {
        let straight = |colour: u8| -> u8 {
            if alpha == 0 || alpha == u8::MAX {
                return colour;
            }
            let scaled = (u32::from(colour) * 255 + u32::from(alpha) / 2) / u32::from(alpha);
            u8::try_from(scaled.min(255)).unwrap_or(u8::MAX)
        };
        if alpha == 0 && !opaque {
            data.extend_from_slice(&[0, 0, 0, 0]);
        } else if opaque {
            data.extend_from_slice(&[red, green, blue]);
        } else {
            data.extend_from_slice(&[straight(red), straight(green), straight(blue), alpha]);
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, raster.width, raster.height);
    encoder.set_color(if opaque {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    encoder.set_depth(png::BitDepth::Eight);
    let broken = |why: png::EncodingError| Failure::Broken(why.to_string());
    let mut writer = encoder.write_header().map_err(broken)?;
    writer.write_image_data(&data).map_err(broken)?;
    writer.finish().map_err(broken)?;
    Ok(out)
}

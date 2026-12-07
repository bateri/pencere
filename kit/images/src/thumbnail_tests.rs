//! The guards of what a program asks of a picture: what it is, and a small one of it that a view can
//! show whatever the picture was.

use std::sync::Arc;

use crate::decode::{self, Failure, Format};
use crate::thumbnail::{Info, KIT_FILE_BYTES, KIT_SIDE, Limits, Wanted, info, thumbnail};

const WIDE_JPEG: &[u8] = include_bytes!("fixtures/wide-4200x1000.jpg");
const PAGES_PDF: &[u8] = include_bytes!("fixtures/pages.pdf");
const SVG: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"red\"/></svg>";

/// What a view is held to.
const KIT: Limits = Limits {
    file_bytes: KIT_FILE_BYTES,
    side: KIT_SIDE,
    pixel_bytes: 64 << 20,
    work_bytes: 192 << 20,
};

fn bytes(data: &[u8]) -> Arc<[u8]> {
    Arc::from(data)
}

fn wanted(width: u32, height: u32, page: usize) -> Wanted {
    Wanted {
        width,
        height,
        page,
    }
}

#[test]
fn what_a_picture_is_comes_from_its_header_and_a_file_past_a_view_is_told_as_it_is() {
    let wide = info(&bytes(WIDE_JPEG), &Limits::PROGRAM).unwrap();
    assert_eq!(
        wide,
        Info {
            format: Format::Jpeg,
            width: 4200,
            height: 1000,
            pages: 1
        }
    );
    let svg = info(&bytes(SVG), &Limits::PROGRAM).unwrap();
    assert_eq!((svg.format, svg.width, svg.height), (Format::Svg, 40, 20));
    let pdf = info(&bytes(PAGES_PDF), &Limits::PROGRAM).unwrap();
    assert_eq!((pdf.format, pdf.pages), (Format::Pdf, 3));
    assert_eq!((pdf.width, pdf.height), (200, 100));
    assert_eq!(
        info(&bytes(b"plain text"), &Limits::PROGRAM),
        Err(Failure::Unknown)
    );
    let small = Limits {
        file_bytes: 100,
        ..Limits::PROGRAM
    };
    assert!(matches!(
        info(&bytes(WIDE_JPEG), &small),
        Err(Failure::Source { most: 100, .. })
    ));
}

#[test]
fn the_thumbnail_of_a_picture_past_what_a_view_shows_is_a_png_a_view_takes() {
    // The view refuses the picture itself: it is wider than a side may be.
    assert!(matches!(
        thumbnail(&bytes(WIDE_JPEG), wanted(200, 200, 0), &KIT),
        Err(Failure::TooLarge { width: 4200, .. })
    ));
    // The program reads it under its own limits, and what it makes is within the view's.
    let png = thumbnail(&bytes(WIDE_JPEG), wanted(200, 200, 0), &Limits::PROGRAM).unwrap();
    assert_eq!(decode::sniff(&png), Some(Format::Png));
    let header = decode::header(&png, Format::Png).unwrap();
    assert_eq!((header.width, header.height), (200, 48));
    assert!(png.len() <= KIT_FILE_BYTES);
    let raster = decode::raster(&png, Format::Png, &mut |width, height, _| {
        if width > KIT_SIDE || height > KIT_SIDE {
            return Err(Failure::TooLarge {
                width,
                height,
                side: KIT_SIDE,
            });
        }
        Ok(())
    })
    .unwrap();
    // The picture is red, and a thumbnail of it still is.
    assert!(
        raster
            .pixels
            .chunks(4)
            .all(|pixel| pixel[0] > 200 && pixel[1] < 60)
    );
}

#[test]
fn a_page_of_a_document_and_a_drawing_are_drawn_at_the_size_of_the_thumbnail() {
    // Page 2 of the document is 100 by 200 points: fitted to 50 by 50 it is 25 by 50.
    let page = thumbnail(&bytes(PAGES_PDF), wanted(50, 50, 1), &Limits::PROGRAM).unwrap();
    let header = decode::header(&page, Format::Png).unwrap();
    assert_eq!((header.width, header.height), (25, 50));
    // A drawing is sharp at any size: asked for more than its own, it is drawn there.
    let drawing = thumbnail(&bytes(SVG), wanted(80, 80, 0), &Limits::PROGRAM).unwrap();
    let header = decode::header(&drawing, Format::Png).unwrap();
    assert_eq!((header.width, header.height), (80, 40));
    // A page that is not in the file, and a size no view takes, are refused.
    assert!(matches!(
        thumbnail(&bytes(PAGES_PDF), wanted(50, 50, 3), &Limits::PROGRAM),
        Err(Failure::Broken(_))
    ));
    assert!(matches!(
        thumbnail(&bytes(SVG), wanted(50, 50, 1), &Limits::PROGRAM),
        Err(Failure::Broken(_))
    ));
    assert!(matches!(
        thumbnail(&bytes(SVG), wanted(KIT_SIDE + 1, 50, 0), &Limits::PROGRAM),
        Err(Failure::TooLarge { .. })
    ));
}

//! The guards of the PDF reader: the sizes of the pages, and that a file that is cut, or is
//! not what it says it is, is refused or drawn as far as it goes and never takes the thread down.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::Size;

use crate::decode::{Failure, Format, Part, sniff};
use crate::pdf::Document;

const PAGES_PDF: &[u8] = include_bytes!("fixtures/pages.pdf");

fn document(bytes: &[u8]) -> Result<Document, Failure> {
    Document::parse(&Arc::<[u8]>::from(bytes))
}

#[test]
fn the_pages_of_a_pdf_have_the_size_the_document_says_with_its_quarter_turn_applied() {
    let document = document(PAGES_PDF).unwrap();
    assert_eq!(
        document.sizes(),
        [
            Size::new(200.0, 100.0),
            Size::new(100.0, 200.0),
            Size::new(100.0, 300.0)
        ]
    );
    // Paid for as its file and a share for each page.
    assert!(document.bytes() > PAGES_PDF.len());
    // A page that is not there is not drawn.
    assert!(matches!(document.draw(3, 10, 10), Err(Failure::Broken(_))));
}

#[test]
fn a_pdf_is_told_from_its_first_bytes() {
    assert_eq!(sniff(PAGES_PDF), Some(Format::Pdf));
    assert_eq!(sniff(b"%PDF-"), Some(Format::Pdf));
    assert_eq!(sniff(b"%PDF"), None);
    assert_eq!(sniff(b" %PDF-1.4"), None);
}

#[test]
fn a_page_is_drawn_at_the_size_asked_whatever_it_is() {
    let document = document(PAGES_PDF).unwrap();
    for (width, height) in [(1, 1), (7, 3), (200, 100), (4096, 4096)] {
        let raster = document.draw(0, width, height).unwrap();
        assert_eq!((raster.width, raster.height), (width, height));
        assert_eq!(raster.pixels.len(), (width * height * 4) as usize);
    }
    // More than the surface the renderer has is refused and not drawn.
    assert!(matches!(
        document.draw(0, 70_000, 10),
        Err(Failure::Broken(_))
    ));
    assert!(matches!(document.draw(0, 0, 10), Err(Failure::Broken(_))));
}

/// A part of a page is the pixels of that part of the page drawn whole at the same size, to the byte:
/// the surface of a part is the part's, and the page is moved on it by where the part starts.
#[test]
fn a_part_of_a_page_is_the_pixels_of_that_part_of_the_whole_page() {
    let document = document(PAGES_PDF).unwrap();
    let whole = document.draw(0, 800, 400).unwrap();
    // Across the red half's edge and the words of the page.
    let part = Part {
        x: 300,
        y: 100,
        w: 450,
        h: 300,
    };
    let cut = document.draw_part(0, 800, 400, part).unwrap();
    assert_eq!((cut.width, cut.height), (450, 300));
    for row in 0..300_usize {
        let from = ((100 + row) * 800 + 300) * 4;
        assert_eq!(
            cut.pixels[row * 450 * 4..(row + 1) * 450 * 4],
            whole.pixels[from..from + 450 * 4],
            "row {row}"
        );
    }
    // A part that is not within the page is refused.
    for outside in [
        Part {
            x: 600,
            y: 0,
            w: 300,
            h: 10,
        },
        Part {
            x: 0,
            y: 390,
            w: 10,
            h: 20,
        },
        Part {
            x: 0,
            y: 0,
            w: 0,
            h: 10,
        },
    ] {
        assert!(matches!(
            document.draw_part(0, 800, 400, outside),
            Err(Failure::Broken(_))
        ));
    }
}

#[test]
fn a_pdf_that_is_cut_or_spoiled_anywhere_is_refused_or_drawn_and_never_panics() {
    let mut refused = 0;
    let mut drawn = 0;
    let mut spoil = |bytes: &[u8]| {
        let outcome = catch_unwind(AssertUnwindSafe(|| match document(bytes) {
            Ok(document) => {
                for index in 0..document.sizes().len() {
                    document.draw(index, 40, 40).map(|_| ())?;
                }
                Ok(())
            }
            Err(failure) => Err(failure),
        }));
        match outcome {
            Ok(Ok(())) => drawn += 1,
            Ok(Err(_)) => refused += 1,
            Err(_) => panic!(
                "the reader panicked on {} bytes of {:?}",
                bytes.len(),
                &bytes[..bytes.len().min(40)]
            ),
        }
    };
    for cut in (0..PAGES_PDF.len()).step_by(11) {
        spoil(&PAGES_PDF[..cut]);
    }
    // Every byte of the file set to a few other values, one at a time.
    for at in (0..PAGES_PDF.len()).step_by(13) {
        for value in [0x00, 0xff, b'9'] {
            let mut bytes = PAGES_PDF.to_vec();
            bytes[at] = value;
            spoil(&bytes);
        }
    }
    assert!(refused > 0 && drawn > 0, "refused {refused}, drawn {drawn}");
}

const TEXT_PDF: &[u8] = include_bytes!("fixtures/text.pdf");

#[test]
fn the_text_of_a_page_is_its_lines_from_the_top_down_with_where_each_letter_begins() {
    use crate::text::Limits;
    let document = document(TEXT_PDF).unwrap();
    let limits = Limits {
        glyphs: 10_000,
        time: std::time::Duration::from_secs(10),
    };
    let text = document.text(0, limits).unwrap();
    assert!(text.whole);
    let said: Vec<&str> = text.lines.iter().map(|line| line.text.as_str()).collect();
    // Drawn bottom first; read from the top. A gap that only moves the pen is a space.
    assert_eq!(said, ["Hello world", "Big", "Bottom line"]);
    let hello = &text.lines[0];
    assert_eq!(hello.xs.len(), hello.text.chars().count());
    assert_eq!((hello.x, hello.h), (72.0, 12.0));
    // The baseline is 720 points up a page of 792, and the box rises 0.8 of the size above it.
    assert!((hello.y - 62.4).abs() < 0.01, "{}", hello.y);
    // `H` of Helvetica is 722 of a thousand wide: the next letter begins that far on.
    assert!(
        (hello.xs[1] - hello.xs[0] - 8.664).abs() < 0.01,
        "{:?}",
        hello.xs
    );
    assert!(hello.xs.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(hello.w > 0.0 && hello.x + hello.w > *hello.xs.last().unwrap());
    assert!(document.text(1, limits).is_err());
}

#[test]
fn a_limit_on_glyphs_or_on_time_cuts_the_text_short_and_says_so() {
    use crate::text::Limits;
    use std::time::Duration;
    let document = document(TEXT_PDF).unwrap();
    let few = document
        .text(
            0,
            Limits {
                glyphs: 5,
                time: Duration::from_secs(10),
            },
        )
        .unwrap();
    assert!(!few.whole);
    assert_eq!(
        few.lines
            .iter()
            .map(|line| line.text.chars().count())
            .sum::<usize>(),
        5
    );
    let no_time = document
        .text(
            0,
            Limits {
                glyphs: 10_000,
                time: Duration::ZERO,
            },
        )
        .unwrap();
    assert!(!no_time.whole && no_time.lines.is_empty());
}

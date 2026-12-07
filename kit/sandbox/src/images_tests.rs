//! The guards of the images: that a file is read and decoded off the thread that asks, once, and
//! that the host is woken once for what arrived and never at rest; the formats; the limits; and
//! that an SVG reaches nothing but itself.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use pencere_view::{Fit, Font, Measure, Metrics, Paint, Picture, Rect, Size, div, image, layout};

use crate::images::{Arrival, Assets, Bitmap, ImageLimits, Images};

// --- The files and the host ---------------------------------------------------------------------

/// A door that is shut until the test opens it.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

/// The files of a bundle, that remembers which it was asked for, and can keep the asking waiting.
struct Bundle {
    files: HashMap<String, Arc<[u8]>>,
    reads: Mutex<Vec<String>>,
    gate: Option<Arc<Gate>>,
}

impl Assets for Bundle {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        if let Some(gate) = &self.gate {
            gate.wait();
        }
        self.reads.lock().unwrap().push(path.to_owned());
        self.files.get(path).cloned()
    }

    fn media_type(&self, path: &str) -> Option<String> {
        self.files
            .contains_key(path)
            .then(|| "application/octet-stream".to_owned())
    }
}

struct Rig {
    images: Images,
    woke: Receiver<()>,
    bundle: Arc<Bundle>,
}

fn rig_with(files: Vec<(&str, Vec<u8>)>, limits: ImageLimits, gate: Option<Arc<Gate>>) -> Rig {
    let bundle = Arc::new(Bundle {
        files: files
            .into_iter()
            .map(|(path, bytes)| (path.to_owned(), Arc::from(bytes)))
            .collect(),
        reads: Mutex::new(Vec::new()),
        gate,
    });
    let (woken, woke) = channel();
    let woken = Mutex::new(woken);
    let images = Images::new(Arc::clone(&bundle) as Arc<dyn Assets>, limits, move || {
        let _ = woken.lock().unwrap().send(());
    });
    Rig {
        images,
        woke,
        bundle,
    }
}

fn rig(files: Vec<(&str, Vec<u8>)>) -> Rig {
    rig_with(files, ImageLimits::default(), None)
}

impl Rig {
    /// Waits to be woken, and takes what arrived.
    fn wait(&self) -> Arrival {
        self.woke
            .recv_timeout(Duration::from_secs(20))
            .expect("the images woke the host");
        self.images.poll()
    }

    /// Waits until what has arrived, all together, is what `done` says is enough.
    fn until(&self, done: impl Fn(&Arrival) -> bool) -> Arrival {
        let mut total = Arrival::default();
        while !done(&total) {
            let more = self.wait();
            total.relayout |= more.relayout;
            total.redraw |= more.redraw;
            total.diagnostics.extend(more.diagnostics);
        }
        total
    }

    /// Waits until the host has looked at all that came, the wakes for it are taken, and nothing is
    /// on its way: the host is at rest, as [`Rig::quiet`] has it. What it looked at on the way.
    ///
    /// What the host did not look at is woken for, once, and that wake may not have been sent yet
    /// when the state shows what came: a test that went on at the sight of it would find the wake
    /// at rest.
    fn rest(&self) -> Arrival {
        let mut total = Arrival::default();
        loop {
            let came = self.images.poll();
            if !came.is_empty() {
                self.woke
                    .recv_timeout(Duration::from_secs(20))
                    .expect("the wake of what came");
                total.relayout |= came.relayout;
                total.redraw |= came.redraw;
                total.diagnostics.extend(came.diagnostics);
                continue;
            }
            if !self.images.busy() {
                return total;
            }
            let more = self.wait();
            total.relayout |= more.relayout;
            total.redraw |= more.redraw;
            total.diagnostics.extend(more.diagnostics);
        }
    }

    /// Nothing wakes the host for a while.
    fn quiet(&self) {
        assert_eq!(
            self.woke.recv_timeout(Duration::from_millis(250)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            "the host was woken at rest"
        );
        assert!(self.images.poll().is_empty());
    }

    fn reads(&self) -> Vec<String> {
        self.bundle.reads.lock().unwrap().clone()
    }

    /// The pixels of `src` for a whole image of `whole`, asked for until they are there: the first
    /// asking starts to read the file, and each wake is a reason to ask again. Whatever is given
    /// (a drawing of another size stands in for one that is not yet) is what is returned.
    fn ready(&self, src: &str, whole: Size) -> Bitmap {
        loop {
            if let Some(bitmap) = self.images.bitmap(src, 1, whole) {
                return bitmap;
            }
            self.wait();
        }
    }

    /// The pixels of `src` at exactly `width` by `height`: asked for until a drawing of that size
    /// is there, which a smaller one stood in for before.
    fn ready_at(&self, src: &str, whole: Size, width: u32) -> Bitmap {
        loop {
            let bitmap = self.ready(src, whole);
            if bitmap.width == width {
                return bitmap;
            }
            self.wait();
        }
    }

    /// How many times the bundle was asked for `path`.
    fn read_count(&self, path: &str) -> usize {
        self.reads().iter().filter(|read| *read == path).count()
    }
}

// --- The files themselves -----------------------------------------------------------------------

fn png_of(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    if color == png::ColorType::Indexed {
        encoder.set_palette(vec![255, 0, 0, 0, 0, 255]);
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

/// A PNG of one colour, RGBA.
fn solid(width: u32, height: u32, pixel: [u8; 4]) -> Vec<u8> {
    let data: Vec<u8> = pixel
        .iter()
        .copied()
        .cycle()
        .take((width * height * 4) as usize)
        .collect();
    png_of(
        width,
        height,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &data,
    )
}

const GREEN_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect width="20" height="10" fill="#00ff00"/></svg>"##;

const RED_JPEG: &[u8] = include_bytes!("fixtures/red-16x8.jpg");

fn pixel(bitmap: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * bitmap.width + x) * 4) as usize;
    bitmap.pixels()[at..at + 4].try_into().unwrap()
}

fn whole(w: f32, h: f32) -> Size {
    Size::new(w, h)
}

// --- The size arrives, and the page is laid out again once -------------------------------------

/// What a host's measuring is: the text is not under test, and an image's size is what the
/// images know.
struct Host<'a> {
    images: &'a Images,
}

impl Measure for Host<'_> {
    fn measure(&mut self, _: &Font, _: &str) -> Metrics {
        Metrics::default()
    }

    fn image(&mut self, src: &str, page: u32) -> Option<Size> {
        self.images.size(src, page)
    }
}

#[test]
fn a_page_is_laid_out_before_its_image_is_decoded_and_once_more_after_and_never_at_rest() {
    let gate = Arc::new(Gate::default());
    let rig = rig_with(
        vec![("logo.png", solid(6, 3, [10, 20, 30, 255]))],
        ImageLimits::default(),
        Some(Arc::clone(&gate)),
    );
    let page = || div().items_start().child(image("logo.png", Fit::Contain));

    // The first layout: the file is being read, the image has no size, the box takes no room.
    let mut host = Host {
        images: &rig.images,
    };
    let first = layout(page(), Size::new(100.0, 100.0), 1.0, &mut host);
    assert_eq!(first.rects().nth(1).map(|r| (r.w, r.h)), Some((0.0, 0.0)));
    assert!(first.paint(&mut host).items.is_empty());
    // The layout again, while the file is still being read, starts nothing again and has nothing new.
    let again = layout(page(), Size::new(100.0, 100.0), 1.0, &mut host);
    assert_eq!(again.rects().nth(1).map(|r| (r.w, r.h)), Some((0.0, 0.0)));

    // The decoding ends: the host is woken once, and told that the page is to be laid out again.
    gate.open();
    let arrived = rig.wait();
    assert!(arrived.relayout && arrived.diagnostics.is_empty());
    let second = layout(page(), Size::new(100.0, 100.0), 1.0, &mut host);
    assert_eq!(second.rects().nth(1).map(|r| (r.w, r.h)), Some((6.0, 3.0)));
    let list = second.paint(&mut host);
    let Some(Paint::Image(picture)) = list.items.first() else {
        panic!("the picture, got {list:?}");
    };
    // The size is known from the header; the pixels are decoded when they are asked for, at the
    // size they are asked at, and the host is woken once more for them.
    assert_eq!(rig.images.bitmap(&picture.src, 1, picture.full()), None);
    let drawn = rig.wait();
    assert!(drawn.redraw && !drawn.relayout && drawn.diagnostics.is_empty());
    let bitmap = rig
        .images
        .bitmap(&picture.src, 1, picture.full())
        .expect("pixels");
    assert_eq!((bitmap.width, bitmap.height), (6, 3));
    assert_eq!(pixel(&bitmap, 0, 0), [10, 20, 30, 255]);

    // And at rest it costs nothing: asking again and again reads nothing, decodes nothing, wakes
    // nothing — the host that lays out and draws every frame it likes does not start the work again.
    for _ in 0..100 {
        let laid = layout(page(), Size::new(100.0, 100.0), 1.0, &mut host);
        assert!(!laid.paint(&mut host).items.is_empty());
        assert!(rig.images.bitmap("logo.png", 1, whole(6.0, 3.0)).is_some());
    }
    rig.quiet();
    // The header, and the pixels at the one size.
    assert_eq!(rig.reads(), ["logo.png", "logo.png"]);
}

/// A host that wants the page whole (a test, a picture) can tell whether anything is still on its
/// way: a file being decoded, an SVG being drawn at a size; once nothing is, what came is all there
/// is to take.
#[test]
fn the_images_say_whether_anything_is_still_on_its_way() {
    let gate = Arc::new(Gate::default());
    let rig = rig_with(
        vec![
            ("logo.png", solid(6, 3, [10, 20, 30, 255])),
            ("mark.svg", GREEN_SVG.as_bytes().to_vec()),
        ],
        ImageLimits::default(),
        Some(Arc::clone(&gate)),
    );
    assert!(!rig.images.busy(), "nothing asked, nothing on its way");
    assert_eq!(rig.images.size("logo.png", 1), None);
    assert!(rig.images.busy(), "the file is being read");
    gate.open();
    while rig.images.busy() {
        let _ = rig.woke.recv_timeout(Duration::from_secs(20));
    }
    assert!(rig.images.poll().relayout);
    // An SVG: decoded for its size, then drawn at the size it is asked at.
    assert_eq!(rig.images.size("mark.svg", 1), None);
    while rig.images.busy() {
        let _ = rig.woke.recv_timeout(Duration::from_secs(20));
    }
    assert!(rig.images.size("mark.svg", 1).is_some());
    // What arrived so far is taken, so that what is told next is of the drawing.
    rig.images.poll();
    assert!(
        rig.images
            .bitmap("mark.svg", 1, whole(40.0, 20.0))
            .is_none()
    );
    // Asked, it is on its way, or (the worker is quick, and this thread may be kept from looking)
    // it has come and is there to take: there is no moment at which it is neither.
    assert!(
        rig.images.busy() || rig.images.poll().redraw,
        "being drawn at its size, or drawn"
    );
    while rig.images.busy() {
        let _ = rig.woke.recv_timeout(Duration::from_secs(20));
    }
    assert!(
        rig.images
            .bitmap("mark.svg", 1, whole(40.0, 20.0))
            .is_some()
    );
    rig.images.poll();
    assert!(!rig.images.busy());
}

// --- The formats ------------------------------------------------------------------------------

#[test]
fn a_png_is_decoded_to_premultiplied_pixels_whatever_its_colour_type() {
    let rig = rig(vec![
        ("rgba.png", solid(2, 1, [200, 100, 50, 128])),
        (
            "grey.png",
            png_of(
                2,
                1,
                png::ColorType::Grayscale,
                png::BitDepth::Eight,
                &[7, 250],
            ),
        ),
        (
            "palette.png",
            png_of(2, 1, png::ColorType::Indexed, png::BitDepth::Eight, &[1, 0]),
        ),
        (
            "deep.png",
            // 16 bits a channel: the high byte is what is kept.
            png_of(
                1,
                1,
                png::ColorType::Rgb,
                png::BitDepth::Sixteen,
                &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc],
            ),
        ),
    ]);
    for name in ["rgba.png", "grey.png", "palette.png", "deep.png"] {
        assert_eq!(rig.images.size(name, 1), None, "not yet");
    }
    let arrived = rig.until(|a| a.relayout);
    assert!(arrived.diagnostics.is_empty(), "{:?}", arrived.diagnostics);
    // They arrive one after the other; wait for the last.
    while rig.images.size("deep.png", 1).is_none() {
        rig.wait();
    }
    let get = |name| rig.ready(name, whole(2.0, 1.0));
    // Premultiplied: the colour is the colour times the opacity.
    assert_eq!(pixel(&get("rgba.png"), 1, 0), [100, 50, 25, 128]);
    assert_eq!(pixel(&get("grey.png"), 0, 0), [7, 7, 7, 255]);
    assert_eq!(pixel(&get("grey.png"), 1, 0), [250, 250, 250, 255]);
    assert_eq!(pixel(&get("palette.png"), 0, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&get("palette.png"), 1, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&get("deep.png"), 0, 0), [0x12, 0x56, 0x9a, 255]);
}

#[test]
fn a_jpeg_is_decoded_and_is_solid() {
    let rig = rig(vec![("photo.jpg", RED_JPEG.to_vec())]);
    assert_eq!(rig.images.size("photo.jpg", 1), None);
    let arrived = rig.wait();
    assert!(
        arrived.relayout && arrived.diagnostics.is_empty(),
        "{arrived:?}"
    );
    assert_eq!(rig.images.size("photo.jpg", 1), Some(Size::new(16.0, 8.0)));
    let bitmap = rig.ready("photo.jpg", whole(16.0, 8.0));
    let [r, g, b, a] = pixel(&bitmap, 8, 4);
    assert!(r > 190 && g < 70 && b < 70, "red: {r} {g} {b}");
    assert_eq!(a, 255);
}

#[test]
fn the_format_is_told_from_the_bytes_and_not_from_the_name() {
    let rig = rig(vec![
        ("looks-like.png", GREEN_SVG.as_bytes().to_vec()),
        ("looks-like.svg", solid(3, 3, [1, 2, 3, 255])),
        (
            "declared.svg",
            format!("\u{feff}<?xml version=\"1.0\"?>\n<!-- a drawing -->\n{GREEN_SVG}")
                .into_bytes(),
        ),
    ]);
    for name in ["looks-like.png", "looks-like.svg", "declared.svg"] {
        rig.images.size(name, 1);
    }
    rig.until(|a| a.relayout);
    while ["looks-like.png", "looks-like.svg", "declared.svg"]
        .iter()
        .any(|name| rig.images.size(name, 1).is_none())
    {
        rig.wait();
    }
    assert_eq!(
        rig.images.size("looks-like.png", 1),
        Some(Size::new(20.0, 10.0))
    );
    assert_eq!(
        rig.images.size("looks-like.svg", 1),
        Some(Size::new(3.0, 3.0))
    );
    assert_eq!(
        rig.images.size("declared.svg", 1),
        Some(Size::new(20.0, 10.0))
    );
}

// --- SVG: drawn at the size it is wanted at ----------------------------------------------------

#[test]
fn an_svg_is_drawn_at_the_size_it_is_asked_and_again_when_that_changes() {
    let rig = rig(vec![("icon.svg", GREEN_SVG.as_bytes().to_vec())]);
    assert_eq!(rig.images.size("icon.svg", 1), None);
    // Its size is known at once it is parsed: the page is laid out again, nothing drawn yet.
    let arrived = rig.wait();
    assert!(arrived.relayout && !arrived.redraw);
    assert_eq!(rig.images.size("icon.svg", 1), Some(Size::new(20.0, 10.0)));

    // Drawn at what the page wants: not at once, and the host is woken for the pixels (a redraw,
    // not another layout).
    assert_eq!(rig.images.bitmap("icon.svg", 1, whole(40.0, 20.0)), None);
    let arrived = rig.wait();
    assert!(arrived.redraw && !arrived.relayout, "{arrived:?}");
    let small = rig.images.bitmap("icon.svg", 1, whole(40.0, 20.0)).unwrap();
    assert_eq!((small.width, small.height), (40, 20));
    assert!(
        small
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&px| px == [0, 255, 0, 255])
    );

    // The same size again is the same pixels, and costs nothing.
    assert_eq!(
        rig.images.bitmap("icon.svg", 1, whole(40.0, 20.0)),
        Some(small.clone())
    );
    rig.quiet();

    // A new size is a new drawing; until it is done what there is is the one before.
    let held = rig.images.bitmap("icon.svg", 1, whole(80.0, 40.0)).unwrap();
    assert_eq!(held, small);
    let arrived = rig.wait();
    assert!(arrived.redraw && !arrived.relayout);
    let big = rig.images.bitmap("icon.svg", 1, whole(80.0, 40.0)).unwrap();
    assert_eq!((big.width, big.height), (80, 40));
    assert_ne!(big.id, small.id, "a new drawing is new pixels");
    rig.quiet();
    assert_eq!(rig.reads(), ["icon.svg"], "the file is read once");
}

#[test]
fn an_svg_is_never_drawn_larger_than_an_image_may_be() {
    let limits = ImageLimits {
        side: 16,
        ..ImageLimits::default()
    };
    let rig = rig_with(
        vec![("icon.svg", GREEN_SVG.as_bytes().to_vec())],
        limits,
        None,
    );
    rig.images.size("icon.svg", 1);
    rig.wait();
    rig.images.bitmap("icon.svg", 1, whole(1000.0, 500.0));
    rig.wait();
    let bitmap = rig
        .images
        .bitmap("icon.svg", 1, whole(1000.0, 500.0))
        .unwrap();
    assert_eq!((bitmap.width, bitmap.height), (16, 8));
}

#[test]
fn an_svg_is_drawn_at_a_few_sizes_and_a_size_nothing_asks_for_any_more_gives_its_place_up() {
    let rig = rig(vec![("icon.svg", GREEN_SVG.as_bytes().to_vec())]);
    rig.images.size("icon.svg", 1);
    rig.wait();
    // A pane being dragged larger asks a new size at every frame, many of them in the time one
    // frame's passes take.
    for width in 20..60 {
        rig.images.bitmap("icon.svg", 1, whole(width as f32, 10.0));
    }
    // Eight are drawn (as many as a drawing has places), and the page is told once that the rest
    // are the nearest of them.
    let mut told = Vec::new();
    loop {
        told.extend(rig.wait().diagnostics);
        if rig
            .images
            .bitmap("icon.svg", 1, whole(27.0, 10.0))
            .is_some_and(|bitmap| bitmap.width == 27)
        {
            break;
        }
    }
    told.extend(rig.rest().diagnostics);
    let [one] = told.as_slice() else {
        panic!("told once, got {told:?}");
    };
    assert!(one.message.contains("more than 8 sizes"), "{one}");
    // A frame asks for every size it shows in one pass, and then for the one that has no place: the
    // eight are in use, and none of them is given up for it however long they took to draw.
    for width in 20..=27 {
        assert!(
            rig.images
                .bitmap("icon.svg", 1, whole(width as f32, 10.0))
                .is_some()
        );
    }
    let nearest = rig.images.bitmap("icon.svg", 1, whole(59.0, 10.0)).unwrap();
    assert_eq!(nearest.width, 27);
    rig.quiet();

    // The sizes of the drag are not asked for any more: a size that is wanted now takes the place of
    // the one that has gone unasked the longest, and is drawn.
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        rig.images
            .bitmap("icon.svg", 1, whole(59.0, 10.0))
            .is_some()
    );
    rig.wait();
    let last = rig.images.bitmap("icon.svg", 1, whole(59.0, 10.0)).unwrap();
    assert_eq!((last.width, last.height), (59, 10));
    rig.quiet();
}

#[test]
fn an_svg_used_at_two_sizes_on_one_page_is_drawn_once_at_each_and_the_page_settles() {
    let rig = rig(vec![("icon.svg", GREEN_SVG.as_bytes().to_vec())]);
    rig.images.size("icon.svg", 1);
    rig.wait();
    let (small, large) = (whole(16.0, 8.0), whole(32.0, 16.0));
    // A host that builds the page again, and asks for both sizes each time, for as long as it is
    // woken: the drawing of one must not undo the drawing of the other.
    let mut wakes = 0;
    let mut rounds = 0;
    loop {
        rig.images.bitmap("icon.svg", 1, small);
        rig.images.bitmap("icon.svg", 1, large);
        rounds += 1;
        assert!(rounds < 20, "the page never settled: {wakes} wakes");
        if rig.woke.recv_timeout(Duration::from_millis(400)).is_err() {
            break;
        }
        wakes += 1;
        rig.images.poll();
    }
    assert!((1..=3).contains(&wakes), "{wakes} wakes");
    // Each use has the raster of its own size, and they stay the same pixels.
    let (a, b) = (
        rig.images.bitmap("icon.svg", 1, small).unwrap(),
        rig.images.bitmap("icon.svg", 1, large).unwrap(),
    );
    assert_eq!((a.width, a.height), (16, 8));
    assert_eq!((b.width, b.height), (32, 16));
    assert_ne!(a.id, b.id);
    for _ in 0..50 {
        assert_eq!(rig.images.bitmap("icon.svg", 1, small).unwrap().id, a.id);
        assert_eq!(rig.images.bitmap("icon.svg", 1, large).unwrap().id, b.id);
    }
    rig.quiet();
    assert_eq!(rig.reads(), ["icon.svg"]);
}

// --- What an SVG cannot reach ---------------------------------------------------------------------

/// A directory of the test's own in the temporary directory, removed at the end by name.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("pencere-images-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(entries) = std::fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn an_svg_reaches_for_no_file_no_url_and_no_data_it_names_and_draws_no_words() {
    let scratch = Scratch::new("external");
    // A green drawing on the disk: the default of the SVG library is to draw it where an SVG names it.
    let green = scratch.write("green.svg", br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/></svg>"##);
    let nested = base64(br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#00ff00"/></svg>"##);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="8" height="8" viewBox="0 0 8 8">
  <rect width="8" height="8" fill="#ff0000"/>
  <image width="8" height="8" xlink:href="file://{path}"/>
  <image width="8" height="8" href="{path}"/>
  <image width="8" height="8" href="data:image/svg+xml;base64,{nested}"/>
  <text x="0" y="8" font-size="8" fill="#0000ff">hello</text>
</svg>"##,
        path = green.display()
    );

    // The premise: the library, left to its defaults, draws what the SVG names.
    {
        use resvg::{tiny_skia, usvg};
        let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(8, 8).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let (r, g) = (pixmap.data()[0], pixmap.data()[1]);
        assert!(
            g > 200 && r < 50,
            "the premise: left to its defaults, it draws the file ({r} {g})"
        );
    }

    let rig = rig(vec![("trap.svg", svg.into_bytes())]);
    rig.images.size("trap.svg", 1);
    rig.wait();
    rig.images.bitmap("trap.svg", 1, whole(8.0, 8.0));
    rig.wait();
    let bitmap = rig.images.bitmap("trap.svg", 1, whole(8.0, 8.0)).unwrap();
    // Red, all of it: neither the files, nor the data, nor the words.
    assert!(
        bitmap
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&px| px == [255, 0, 0, 255]),
        "something besides the SVG's own shapes was drawn"
    );
    // And nothing but the SVG itself was asked of the bundle.
    assert_eq!(rig.reads(), ["trap.svg"]);
}

#[test]
fn the_words_of_an_svg_are_not_drawn() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="12"><text x="0" y="10" font-size="12" font-family="Helvetica" fill="#000000">Words words words</text></svg>"##;
    let rig = rig(vec![("words.svg", svg.as_bytes().to_vec())]);
    rig.images.size("words.svg", 1);
    rig.wait();
    rig.images.bitmap("words.svg", 1, whole(40.0, 12.0));
    rig.wait();
    let bitmap = rig
        .images
        .bitmap("words.svg", 1, whole(40.0, 12.0))
        .unwrap();
    assert!(
        bitmap.pixels().iter().all(|byte| *byte == 0),
        "something was drawn"
    );
}

// --- The limits and the refusals -------------------------------------------------------------------

#[test]
fn an_image_past_the_side_limit_is_refused_with_a_diagnostic_and_leaves_its_box_empty() {
    let rig = rig(vec![
        ("wide.png", solid(4097, 1, [0, 0, 0, 255])),
        ("tall.png", solid(1, 4097, [0, 0, 0, 255])),
        ("just.png", solid(4096, 1, [0, 0, 0, 255])),
    ]);
    for name in ["wide.png", "tall.png", "just.png"] {
        rig.images.size(name, 1);
    }
    let arrived = rig.until(|a| a.diagnostics.len() == 2 && a.relayout);
    let words: Vec<String> = arrived
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        words.iter().any(|w| w.contains("wide.png")
            && w.contains("4097\u{d7}1")
            && w.contains("4096\u{d7}4096")),
        "{words:?}"
    );
    assert!(
        words
            .iter()
            .any(|w| w.contains("tall.png") && w.contains("1\u{d7}4097")),
        "{words:?}"
    );
    assert_eq!(rig.images.size("wide.png", 1), None);
    assert_eq!(rig.images.size("tall.png", 1), None);
    assert_eq!(rig.images.bitmap("wide.png", 1, whole(10.0, 10.0)), None);
    // The side itself is within the limit.
    while rig.images.size("just.png", 1).is_none() {
        rig.wait();
    }
    assert_eq!(rig.images.size("just.png", 1), Some(Size::new(4096.0, 1.0)));
    // Told once: asking again neither reads nor tells again.
    rig.images.size("wide.png", 1);
    rig.quiet();
    assert_eq!(rig.reads().iter().filter(|p| *p == "wide.png").count(), 1);
}

#[test]
fn the_pixels_of_a_view_are_held_to_a_budget_and_the_image_that_would_pass_it_is_refused() {
    let limits = ImageLimits {
        pixel_bytes: 2 * 4 * 4 * 4,
        ..ImageLimits::default()
    };
    let files = ["a.png", "b.png", "c.png"]
        .map(|name| (name, solid(4, 4, [1, 1, 1, 255])))
        .to_vec();
    let rig = rig_with(files, limits, None);
    // One at a time, so that which one is over is not a race.
    rig.ready("a.png", whole(4.0, 4.0));
    rig.ready("b.png", whole(4.0, 4.0));
    // The size of the third is known from its header; its pixels have no room.
    assert!(rig.images.size("c.png", 1).is_none());
    rig.until(|a| a.relayout);
    assert_eq!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)), None);
    let told = rig.until(|a| !a.diagnostics.is_empty());
    assert!(told.diagnostics[0].message.contains("past"), "{told:?}");
    assert!(rig.images.bitmap("a.png", 1, whole(4.0, 4.0)).is_some());
    assert!(rig.images.bitmap("b.png", 1, whole(4.0, 4.0)).is_some());
    // The refusal was told with the reason, once.
    assert_eq!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)), None);
    rig.quiet();
}

#[test]
fn the_budget_diagnostic_names_the_image_and_the_budget() {
    let limits = ImageLimits {
        pixel_bytes: 63,
        ..ImageLimits::default()
    };
    let rig = rig_with(vec![("a.png", solid(4, 4, [1, 1, 1, 255]))], limits, None);
    rig.images.size("a.png", 1);
    let arrived = rig.wait();
    let [diagnostic] = arrived.diagnostics.as_slice() else {
        panic!("one diagnostic, got {arrived:?}");
    };
    assert_eq!(diagnostic.path, "a.png");
    assert!(
        diagnostic
            .message
            .contains("past the 0 MiB a view may hold"),
        "{diagnostic}"
    );
    assert!(!arrived.relayout);
}

#[test]
fn a_new_drawing_of_an_svg_takes_the_room_of_one_nothing_asks_for() {
    // Room for the drawing's own shapes (a few hundred bytes) and one drawing of 16 by 8 (512
    // bytes) and not for two: kept pixels are let go for new ones when nothing asks for them. Here
    // that is at once, for the time they are kept is none.
    let limits = ImageLimits {
        pixel_bytes: 16 * 8 * 4 + 400,
        idle: Duration::ZERO,
        ..ImageLimits::default()
    };
    let rig = rig_with(
        vec![("icon.svg", GREEN_SVG.as_bytes().to_vec())],
        limits,
        None,
    );
    rig.images.size("icon.svg", 1);
    rig.wait();
    rig.images.bitmap("icon.svg", 1, whole(16.0, 8.0));
    rig.wait();
    rig.images.bitmap("icon.svg", 1, whole(8.0, 4.0));
    let arrived = rig.wait();
    assert!(arrived.diagnostics.is_empty(), "{arrived:?}");
    assert_eq!(
        rig.images
            .bitmap("icon.svg", 1, whole(8.0, 4.0))
            .map(|b| b.width),
        Some(8)
    );
    rig.images.bitmap("icon.svg", 1, whole(16.0, 8.0));
    let arrived = rig.wait();
    assert!(arrived.diagnostics.is_empty(), "{arrived:?}");
    assert_eq!(
        rig.images
            .bitmap("icon.svg", 1, whole(16.0, 8.0))
            .map(|b| b.width),
        Some(16)
    );
}

#[test]
fn an_image_that_does_not_fit_waits_and_is_had_when_the_pixels_of_one_nothing_asks_for_are_let_go()
{
    // Room for two images of 4 by 4 pixels, and three named.
    let limits = ImageLimits {
        pixel_bytes: 2 * 4 * 4 * 4,
        idle: Duration::from_millis(80),
        ..ImageLimits::default()
    };
    let files = ["a.png", "b.png", "c.png"]
        .map(|name| (name, solid(4, 4, [1, 1, 1, 255])))
        .to_vec();
    let rig = rig_with(files, limits, None);
    for name in ["a.png", "b.png"] {
        rig.ready(name, whole(4.0, 4.0));
    }
    // Both are in use, so the third has no room: told, once, and not refused for good.
    rig.images.bitmap("a.png", 1, whole(4.0, 4.0));
    rig.images.bitmap("b.png", 1, whole(4.0, 4.0));
    assert_eq!(rig.images.size("c.png", 1), None);
    rig.until(|a| a.relayout);
    assert_eq!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)), None);
    let told = rig.until(|a| !a.diagnostics.is_empty());
    let [one] = told.diagnostics.as_slice() else {
        panic!("one diagnostic, got {told:?}");
    };
    assert_eq!(one.path, "c.png");
    assert!(one.message.contains("past"), "{one}");
    // Asked again before the time the others are kept for, it starts nothing.
    assert_eq!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)), None);
    rig.quiet();
    assert_eq!(rig.reads(), ["a.png", "a.png", "b.png", "b.png", "c.png"]);

    // Later, when the other two have gone unasked for that time, it is had: the pixels of the one
    // asked for the longest ago are let go (its size is still known).
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)), None);
    let had = rig.until(|a| a.redraw);
    assert!(had.diagnostics.is_empty(), "told again: {had:?}");
    assert!(rig.images.bitmap("c.png", 1, whole(4.0, 4.0)).is_some());
    assert_eq!(rig.images.size("a.png", 1), Some(Size::new(4.0, 4.0)));
    // And its pixels come back when something asks for them, in the room of another that nothing asks for.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(rig.images.bitmap("a.png", 1, whole(4.0, 4.0)), None);
    rig.until(|a| a.redraw);
    assert!(rig.images.bitmap("a.png", 1, whole(4.0, 4.0)).is_some());
}

#[test]
fn what_is_not_an_image_is_refused_and_told_why_once() {
    let png = solid(4, 4, [1, 1, 1, 255]);
    let rig = rig(vec![
        ("notes.txt", b"hello".to_vec()),
        ("cut.png", png[..png.len() - 20].to_vec()),
        ("bad.svg", b"<svg><rect".to_vec()),
        ("zipped.svgz", vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]),
    ]);
    for name in [
        "notes.txt",
        "cut.png",
        "bad.svg",
        "zipped.svgz",
        "absent.png",
    ] {
        rig.images.size(name, 1);
    }
    // The truncated PNG has a whole header, and so a size: its pixels are what is not whole.
    let mut arrived = rig.until(|a| a.diagnostics.len() == 4 && a.relayout);
    assert_eq!(rig.images.size("cut.png", 1), Some(Size::new(4.0, 4.0)));
    assert_eq!(rig.images.bitmap("cut.png", 1, whole(4.0, 4.0)), None);
    let refused = rig.until(|a| !a.diagnostics.is_empty());
    // Its box is laid out again, empty, as one that cannot be read is.
    assert!(refused.relayout);
    arrived.diagnostics.extend(refused.diagnostics);
    assert_eq!(arrived.diagnostics.len(), 5);
    let say = |path: &str| {
        arrived
            .diagnostics
            .iter()
            .find(|d| d.path == path)
            .map(|d| d.message.clone())
            .unwrap_or_default()
    };
    assert!(
        say("notes.txt").contains("is not a PNG, JPEG, SVG or PDF file"),
        "{}",
        say("notes.txt")
    );
    assert!(say("zipped.svgz").contains("is not a PNG, JPEG, SVG or PDF file"));
    assert!(
        say("cut.png").contains("could not be decoded"),
        "{}",
        say("cut.png")
    );
    assert!(
        say("bad.svg").contains("could not be decoded"),
        "{}",
        say("bad.svg")
    );
    assert!(
        say("absent.png").contains("not a file of the view's bundle"),
        "{}",
        say("absent.png")
    );
    // Told once, and not read again.
    for name in [
        "notes.txt",
        "cut.png",
        "bad.svg",
        "zipped.svgz",
        "absent.png",
    ] {
        assert_eq!(rig.images.size(name, 1), None);
        assert_eq!(rig.images.bitmap(name, 1, whole(10.0, 10.0)), None);
    }
    rig.quiet();
    assert_eq!(rig.reads().len(), 6);
}

#[test]
fn a_file_larger_than_a_file_may_be_is_refused_unread() {
    let limits = ImageLimits {
        file_bytes: 100,
        ..ImageLimits::default()
    };
    let rig = rig_with(
        vec![("big.png", solid(64, 64, [9, 9, 9, 255]))],
        limits,
        None,
    );
    rig.images.size("big.png", 1);
    let arrived = rig.wait();
    assert!(
        arrived.diagnostics[0]
            .message
            .contains("past the 100 bytes"),
        "{arrived:?}"
    );
}

#[test]
fn a_page_that_names_more_images_than_it_may_is_told_once_and_the_rest_are_not_read() {
    let limits = ImageLimits {
        paths: 2,
        ..ImageLimits::default()
    };
    let rig = rig_with(Vec::new(), limits, None);
    for name in ["a", "b", "c", "d", "e"] {
        rig.images.size(name, 1);
    }
    let arrived = rig.until(|a| a.diagnostics.len() >= 3);
    assert_eq!(
        arrived.diagnostics.len(),
        3,
        "two absent and one for the rest: {arrived:?}"
    );
    assert!(
        arrived
            .diagnostics
            .iter()
            .any(|d| d.message.contains("past the 2 images"))
    );
    rig.images.size("f", 1);
    rig.quiet();
    assert_eq!(rig.reads().len(), 2);
}

#[test]
fn images_that_are_gone_wake_nobody() {
    let gate = Arc::new(Gate::default());
    let rig = rig_with(
        vec![("a.png", solid(2, 2, [1, 2, 3, 255]))],
        ImageLimits::default(),
        Some(Arc::clone(&gate)),
    );
    rig.images.size("a.png", 1);
    let Rig { images, woke, .. } = rig;
    drop(images);
    gate.open();
    assert!(woke.recv_timeout(Duration::from_millis(400)).is_err());
}

// --- What decoding and drawing may take ----------------------------------------------------------

#[test]
fn the_memory_a_decoder_works_in_is_approved_before_it_is_used() {
    // The pixels are 64 bytes; the decoders work in more than that besides, and one image may be
    // worked in no more than the limit.
    let limits = ImageLimits {
        work_bytes: 16,
        ..ImageLimits::default()
    };
    let rig = rig_with(
        vec![
            ("a.png", solid(4, 4, [1, 1, 1, 255])),
            ("b.jpg", RED_JPEG.to_vec()),
        ],
        limits,
        None,
    );
    for name in ["a.png", "b.jpg"] {
        rig.images.size(name, 1);
        let arrived = rig.wait();
        let [one] = arrived.diagnostics.as_slice() else {
            panic!("one diagnostic for {name}, got {arrived:?}");
        };
        assert_eq!(one.path, name);
        assert!(one.message.contains("to work in"), "{one}");
        assert_eq!(rig.images.size(name, 1), None);
    }
}

/// `levels` of groups that each use the one before ten times: ten to the `levels` minus one parts
/// in a file of two kilobytes.
fn use_bomb(levels: usize) -> String {
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><defs><g id="g0"><rect width="1" height="1"/></g>"##,
    );
    for level in 1..levels {
        svg.push_str(&format!(r##"<g id="g{level}">"##));
        for _ in 0..10 {
            svg.push_str(&format!(r##"<use xlink:href="#g{}"/>"##, level - 1));
        }
        svg.push_str("</g>");
    }
    svg.push_str(&format!(
        r##"</defs><use xlink:href="#g{}"/></svg>"##,
        levels - 1
    ));
    svg
}

#[test]
fn a_drawing_that_unfolds_into_far_more_than_its_file_says_is_refused() {
    // Ten thousand parts are a drawing; a hundred thousand and more are not.
    let rig = rig(vec![
        ("fine.svg", use_bomb(5).into_bytes()),
        ("bomb.svg", use_bomb(7).into_bytes()),
        ("worse.svg", use_bomb(9).into_bytes()),
    ]);
    rig.images.size("fine.svg", 1);
    rig.until(|a| a.relayout);
    assert!(rig.images.size("fine.svg", 1).is_some());
    for name in ["bomb.svg", "worse.svg"] {
        rig.images.size(name, 1);
        let arrived = rig.until(|a| !a.diagnostics.is_empty());
        let [one] = arrived.diagnostics.as_slice() else {
            panic!("one diagnostic for {name}, got {arrived:?}");
        };
        assert_eq!(one.path, name);
        assert_eq!(rig.images.size(name, 1), None);
    }
    // The first is refused for what it comes to, the second by the parser's own limit.
    rig.images.size("bomb.svg", 1);
    rig.quiet();
}

#[test]
fn a_drawing_is_held_to_the_budget_with_its_parsed_shapes() {
    // The pixels of a drawing at any size are a share of the budget, and so are its shapes.
    let limits = ImageLimits {
        pixel_bytes: 1000,
        ..ImageLimits::default()
    };
    let rig = rig_with(vec![("bomb.svg", use_bomb(5).into_bytes())], limits, None);
    rig.images.size("bomb.svg", 1);
    let arrived = rig.wait();
    let [one] = arrived.diagnostics.as_slice() else {
        panic!("one diagnostic, got {arrived:?}");
    };
    assert!(one.message.contains("MiB"), "{one}");
    assert!(!arrived.relayout);
}

#[test]
fn the_layers_a_drawing_is_drawn_on_are_approved_with_its_pixels() {
    // Thirty groups inside one another, each with an opacity, are thirty layers the size of the
    // surface while they are drawn.
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">"##,
    );
    for _ in 0..30 {
        svg.push_str(r##"<g opacity="0.9">"##);
    }
    svg.push_str(r##"<rect width="64" height="64" fill="#00ff00"/>"##);
    for _ in 0..30 {
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    // A surface of 64 by 64 is sixteen kilobytes: a few layers are within the limit, thirty are not.
    let limits = ImageLimits {
        work_bytes: 5 * 64 * 64 * 4,
        ..ImageLimits::default()
    };
    let rig = rig_with(vec![("deep.svg", svg.into_bytes())], limits, None);
    rig.images.size("deep.svg", 1);
    rig.wait();
    assert_eq!(rig.images.bitmap("deep.svg", 1, whole(64.0, 64.0)), None);
    let arrived = rig.until(|a| !a.diagnostics.is_empty());
    let [one] = arrived.diagnostics.as_slice() else {
        panic!("one diagnostic, got {arrived:?}");
    };
    assert!(one.message.contains("to work in"), "{one}");
    assert!(one.message.contains("drawn at 64\u{d7}64"), "{one}");
    // Told for that size once, and not asked again at it.
    assert_eq!(rig.images.bitmap("deep.svg", 1, whole(64.0, 64.0)), None);
    rig.quiet();
    // At a size the layers fit, it is drawn.
    assert_eq!(rig.images.bitmap("deep.svg", 1, whole(8.0, 8.0)), None);
    rig.wait();
    assert!(rig.images.bitmap("deep.svg", 1, whole(8.0, 8.0)).is_some());
}

// --- A photograph is held the way it was taken --------------------------------------------------

/// The fixture JPEG with the one EXIF block it has swapped for one that says only `orientation`.
fn jpeg_taken(orientation: u16) -> Vec<u8> {
    let app1 = RED_JPEG
        .windows(2)
        .position(|pair| pair == [0xFF, 0xE1])
        .expect("an EXIF block");
    let length = usize::from(u16::from_be_bytes([RED_JPEG[app1 + 2], RED_JPEG[app1 + 3]]));
    let mut tiff = b"II*\0".to_vec();
    tiff.extend(8_u32.to_le_bytes());
    tiff.extend(1_u16.to_le_bytes());
    // The orientation: tag 0x0112, a short, once.
    tiff.extend(0x0112_u16.to_le_bytes());
    tiff.extend(3_u16.to_le_bytes());
    tiff.extend(1_u32.to_le_bytes());
    tiff.extend(orientation.to_le_bytes());
    tiff.extend([0, 0]);
    tiff.extend(0_u32.to_le_bytes());
    let mut block = vec![0xFF, 0xE1];
    block.extend(((tiff.len() + 8) as u16).to_be_bytes());
    block.extend(b"Exif\0\0");
    block.extend(tiff);
    let mut bytes = RED_JPEG[..app1].to_vec();
    bytes.extend(block);
    bytes.extend(&RED_JPEG[app1 + 2 + length..]);
    bytes
}

#[test]
fn a_photograph_is_shown_upright_as_the_exif_of_its_file_says() {
    let rig = rig(vec![
        ("up.jpg", jpeg_taken(1)),
        ("turned.jpg", jpeg_taken(6)),
        ("mirrored.jpg", jpeg_taken(2)),
        ("odd.jpg", jpeg_taken(9)),
    ]);
    for name in ["up.jpg", "turned.jpg", "mirrored.jpg", "odd.jpg"] {
        rig.images.size(name, 1);
        rig.until(|a| a.relayout);
    }
    // 16 by 8 as it is held; a quarter turn makes it 8 by 16. A mirror, and a value that is none,
    // leave the size.
    assert_eq!(rig.images.size("up.jpg", 1), Some(Size::new(16.0, 8.0)));
    assert_eq!(rig.images.size("turned.jpg", 1), Some(Size::new(8.0, 16.0)));
    assert_eq!(
        rig.images.size("mirrored.jpg", 1),
        Some(Size::new(16.0, 8.0))
    );
    assert_eq!(rig.images.size("odd.jpg", 1), Some(Size::new(16.0, 8.0)));
    let turned = rig.ready("turned.jpg", whole(8.0, 16.0));
    assert_eq!((turned.width, turned.height), (8, 16));
    assert_eq!(pixel(&turned, 7, 15)[3], 255);
}

#[test]
fn the_eight_orientations_turn_the_pixels_as_a_web_view_does() {
    use pencere_images::decode::{Raster, Turn, orient};
    // a b c
    // d e f
    let held = |turn| {
        let raster = Raster {
            width: 3,
            height: 2,
            pixels: b"abcdef"
                .iter()
                .flat_map(|letter| [*letter, 0, 0, 255])
                .collect(),
        };
        let turned = orient(raster, turn);
        let letters: String = turned
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[red, ..]| char::from(red))
            .collect();
        (turned.width, turned.height, letters)
    };
    assert_eq!(held(Turn::Upright), (3, 2, "abcdef".into()));
    assert_eq!(held(Turn::Mirrored), (3, 2, "cbafed".into()));
    assert_eq!(held(Turn::Half), (3, 2, "fedcba".into()));
    assert_eq!(held(Turn::Flipped), (3, 2, "defabc".into()));
    assert_eq!(held(Turn::Transposed), (2, 3, "adbecf".into()));
    assert_eq!(held(Turn::Clockwise), (2, 3, "daebfc".into()));
    assert_eq!(held(Turn::Transversed), (2, 3, "fcebda".into()));
    assert_eq!(held(Turn::Anticlockwise), (2, 3, "cfbead".into()));
}

#[test]
fn an_exif_block_that_is_not_whole_says_nothing() {
    use pencere_images::decode::{Turn, orientation};
    let good = {
        let mut tiff = b"MM\0*".to_vec();
        tiff.extend(8_u32.to_be_bytes());
        tiff.extend(1_u16.to_be_bytes());
        tiff.extend(0x0112_u16.to_be_bytes());
        tiff.extend(3_u16.to_be_bytes());
        tiff.extend(1_u32.to_be_bytes());
        tiff.extend(8_u16.to_be_bytes());
        tiff.extend([0, 0]);
        tiff
    };
    assert_eq!(orientation(&good), Turn::Anticlockwise);
    // Every cut of it, and bytes that are not a header, are upright and do not panic.
    for end in 0..good.len() {
        let _ = orientation(&good[..end]);
    }
    assert_eq!(orientation(&good[..19]), Turn::Upright);
    assert_eq!(orientation(b"nonsense"), Turn::Upright);
    // An offset that points past the block.
    let mut far = good.clone();
    far[4..8].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(orientation(&far), Turn::Upright);
}

// --- A PNG or a JPEG is kept at the size it is drawn at -----------------------------------------

/// A PNG of `width` by `height`, its left half red and its right half blue.
fn two_halves(width: u32, height: u32) -> Vec<u8> {
    let row: Vec<u8> = (0..width)
        .flat_map(|x| {
            if x < width / 2 {
                [255, 0, 0]
            } else {
                [0, 0, 255]
            }
        })
        .collect();
    let data: Vec<u8> = row.repeat(height as usize);
    png_of(
        width,
        height,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &data,
    )
}

/// The wide figure of a screenshot, as a pane of 1560 pixels (780 points on a display of two
/// pixels to the point) draws it.
fn drawn_wide() -> Size {
    whole(1560.0, 975.0)
}

#[test]
fn six_screenshots_are_kept_at_the_size_they_are_drawn_and_scrolling_back_decodes_nothing() {
    // Six screenshots of 2560 by 1600 are 98 MB as they are decoded and 48 MB as they are drawn
    // in a pane of 1560 pixels; the view may hold 50 MiB, and a file is kept as long as its room
    // is not needed by another (and then for the time nothing asks for it, here 50 ms).
    let limits = ImageLimits {
        pixel_bytes: 50 << 20,
        idle: Duration::from_millis(50),
        ..ImageLimits::default()
    };
    let file = two_halves(2560, 1600);
    let names = ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png"];
    let rig = rig_with(
        names.iter().map(|name| (*name, file.clone())).collect(),
        limits.clone(),
        None,
    );
    // The page is laid out with every size and drawn as it is scrolled to: the first time each
    // is there it is decoded, and shrunk to the step of 256 pixels above the 1560 it is drawn at.
    let first: Vec<Bitmap> = names
        .iter()
        .map(|name| rig.ready(name, drawn_wide()))
        .collect();
    let kept: usize = first.iter().map(|bitmap| bitmap.pixels().len()).sum();
    for bitmap in &first {
        assert_eq!((bitmap.width, bitmap.height), (1792, 1120));
    }
    assert!(
        kept < limits.pixel_bytes,
        "{kept} bytes kept of {}",
        limits.pixel_bytes
    );
    // Their size, for the layout, is the file's.
    assert_eq!(rig.images.size("a.png", 1), Some(Size::new(2560.0, 1600.0)));
    let reads = rig.reads();
    assert_eq!(reads.len(), 2 * names.len(), "a header and a decoding each");

    // Scrolled through again and again, each an image that has gone unasked for longer than the
    // time they are kept: none is empty, none is decoded again, and none is another bitmap.
    for _ in 0..3 {
        for (name, before) in names.iter().zip(&first) {
            std::thread::sleep(limits.idle);
            let bitmap = rig
                .images
                .bitmap(name, 1, drawn_wide())
                .unwrap_or_else(|| panic!("{name} is empty"));
            assert_eq!(bitmap.id, before.id, "{name} was decoded again");
        }
    }
    rig.quiet();
    assert_eq!(rig.reads(), reads);
}

#[test]
fn an_image_nothing_draws_is_never_decoded() {
    let rig = rig(vec![("a.png", solid(4, 4, [1, 2, 3, 255]))]);
    assert_eq!(rig.images.size("a.png", 1), None);
    rig.until(|a| a.relayout);
    assert_eq!(rig.images.size("a.png", 1), Some(Size::new(4.0, 4.0)));
    rig.quiet();
    // The header was read and nothing more of the file.
    assert_eq!(rig.reads(), ["a.png"]);
    assert!(!rig.images.busy());
}

#[test]
fn a_png_is_drawn_no_larger_than_the_file_and_its_size_is_the_files() {
    let rig = rig(vec![("wide.png", two_halves(1200, 800))]);
    let bitmap = rig.ready("wide.png", whole(5000.0, 3333.0));
    assert_eq!((bitmap.width, bitmap.height), (1200, 800));
    assert_eq!(
        rig.images.size("wide.png", 1),
        Some(Size::new(1200.0, 800.0))
    );
    // And at a size asked far less, the long side is a step and the proportions are the file's.
    let rig = rig_with(
        vec![("wide.png", two_halves(1200, 800))],
        ImageLimits::default(),
        None,
    );
    let small = rig.ready("wide.png", whole(300.0, 200.0));
    assert_eq!((small.width, small.height), (512, 341));
    assert_eq!(
        rig.images.size("wide.png", 1),
        Some(Size::new(1200.0, 800.0))
    );
}

#[test]
fn a_larger_size_is_decoded_again_while_the_one_held_stands_in_and_a_smaller_one_decodes_nothing() {
    let rig = rig(vec![("wide.png", two_halves(1200, 800))]);
    let small = rig.ready("wide.png", whole(300.0, 200.0));
    assert_eq!(small.width, 512);
    assert_eq!(rig.read_count("wide.png"), 2);

    // The pane grows: what is held is what there is until the larger one is, and it is not empty.
    let wanted = whole(700.0, 467.0);
    let stood_in = rig
        .images
        .bitmap("wide.png", 1, wanted)
        .expect("never empty");
    assert_eq!(stood_in.id, small.id);
    let large = rig.ready_at("wide.png", wanted, 768);
    assert_eq!((large.width, large.height), (768, 512));
    assert_ne!(large.id, small.id, "a new size is a new bitmap");
    assert_eq!(rig.read_count("wide.png"), 3);

    // It shrinks again, or is asked at what is a step away: the larger one is what is given, and
    // nothing is read.
    for smaller in [whole(300.0, 200.0), whole(100.0, 67.0), whole(750.0, 500.0)] {
        let bitmap = rig.images.bitmap("wide.png", 1, smaller).expect("held");
        assert_eq!(bitmap.id, large.id);
    }
    rig.quiet();
    assert_eq!(rig.read_count("wide.png"), 3);
}

#[test]
fn a_pane_dragged_larger_decodes_a_file_once_for_each_step_and_not_for_each_pixel() {
    let rig = rig(vec![("wide.png", two_halves(1200, 800))]);
    rig.ready("wide.png", whole(300.0, 200.0));
    let mut widths = Vec::new();
    // Every ten pixels from 300 to 1100 wide: the pane is dragged and the page asks at each.
    for width in (300..=1100).step_by(10) {
        let width = width as f32;
        rig.images
            .bitmap("wide.png", 1, whole(width, width * 2.0 / 3.0));
        while rig.images.busy() {
            rig.wait();
        }
        let held = rig
            .images
            .bitmap("wide.png", 1, whole(width, width * 2.0 / 3.0))
            .expect("held")
            .width;
        if widths.last() != Some(&held) {
            widths.push(held);
        }
    }
    // The long side up to 512, 768 and 1024, then the file's own size, which is as much as it is.
    assert_eq!(widths, [512, 768, 1024, 1200]);
    // A header and four decodings.
    assert_eq!(rig.read_count("wide.png"), 5);
    rig.quiet();
}

#[test]
fn a_shrunken_image_has_its_colours_where_they_were() {
    let rig = rig(vec![("halves.png", two_halves(400, 200))]);
    let bitmap = rig.ready("halves.png", whole(100.0, 50.0));
    assert_eq!((bitmap.width, bitmap.height), (256, 128));
    // The halves meet at 128 of the 256, on a pixel's edge: no pixel is a mixture.
    for y in [0, 64, 127] {
        assert_eq!(pixel(&bitmap, 0, y), [255, 0, 0, 255]);
        assert_eq!(pixel(&bitmap, 127, y), [255, 0, 0, 255]);
        assert_eq!(pixel(&bitmap, 128, y), [0, 0, 255, 255]);
        assert_eq!(pixel(&bitmap, 255, y), [0, 0, 255, 255]);
    }
}

#[test]
fn a_jpeg_is_kept_at_the_size_it_is_drawn_at_too() {
    // 16 by 8 is the file; drawn as a thumbnail it is still not larger than it is.
    let rig = rig(vec![("photo.jpg", RED_JPEG.to_vec())]);
    let bitmap = rig.ready("photo.jpg", whole(4.0, 2.0));
    assert_eq!((bitmap.width, bitmap.height), (16, 8));
    assert_eq!(rig.images.size("photo.jpg", 1), Some(Size::new(16.0, 8.0)));
}

#[test]
fn shrinking_averages_the_pixels_each_covers() {
    use pencere_images::decode::{Raster, shrink};
    let raster = |width: u32, height: u32, pixels: Vec<[u8; 4]>| Raster {
        width,
        height,
        pixels: pixels.into_iter().flatten().collect(),
    };
    let pixels = |raster: &Raster| -> Vec<[u8; 4]> { raster.pixels.as_chunks::<4>().0.to_vec() };
    let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
    // Four pixels into three: the middle one is half the red one and half the blue one.
    let shrunk = shrink(raster(4, 1, vec![red, red, blue, blue]), 3, 1);
    assert_eq!((shrunk.width, shrunk.height), (3, 1));
    assert_eq!(pixels(&shrunk), [red, [128, 0, 128, 255], blue]);

    // A colour is the colour it was, whatever the sizes.
    let flat = shrink(raster(7, 5, vec![[10, 20, 30, 255]; 35]), 3, 2);
    assert_eq!((flat.width, flat.height), (3, 2));
    assert!(
        pixels(&flat)
            .iter()
            .all(|pixel| *pixel == [10, 20, 30, 255])
    );

    // Both ways at once, and premultiplied pixels are averaged as they are: a quarter each of
    // an opaque and of three clear ones is a quarter opaque.
    let clear = [0, 0, 0, 0];
    let grey = [200, 200, 200, 255];
    let corner = shrink(raster(2, 2, vec![grey, clear, clear, clear]), 1, 1);
    assert_eq!(pixels(&corner), [[50, 50, 50, 64]]);

    // Never made larger.
    let same = shrink(raster(2, 2, vec![red; 4]), 5, 9);
    assert_eq!((same.width, same.height), (2, 2));
}

#[test]
fn the_size_a_png_is_kept_at_is_a_step_above_the_size_it_is_drawn_at() {
    use crate::images::stepped;
    let natural = (2560, 1600);
    assert_eq!(stepped(natural, (1560, 975)), (1792, 1120));
    assert_eq!(stepped(natural, (1792, 1120)), (1792, 1120));
    assert_eq!(stepped(natural, (1793, 1121)), (2048, 1280));
    assert_eq!(stepped(natural, (1, 1)), (256, 160));
    // The file's own size is as much as it is, whatever is asked.
    assert_eq!(stepped(natural, (2500, 1600)), natural);
    assert_eq!(stepped(natural, (4096, 2560)), natural);
    // Tall as well as wide, and with the proportions of the file.
    assert_eq!(stepped((1000, 3000), (100, 300)), (171, 512));
    // A side that asks for more than the long one does decides.
    assert_eq!(stepped((2000, 1000), (100, 800)), (1792, 896));
}

// --- PDF: a file with pages ---------------------------------------------------------------------

/// Three pages of different sizes: 200 by 100 points with a red left half, 100 by 200 with a green
/// bottom half, and 300 by 100 turned a quarter (`/Rotate 90`, so 100 by 300) with a blue half. The
/// words on them are in Helvetica, which the file does not carry.
const PAGES_PDF: &[u8] = include_bytes!("fixtures/pages.pdf");

/// A build with no PDF reader (no `pdf` feature) refuses a PDF and says so, as it does a file that
/// is no image.
#[cfg(not(feature = "pdf"))]
#[test]
fn a_pdf_is_refused_in_a_build_with_no_pdf_reader() {
    let rig = rig(vec![("doc.pdf", PAGES_PDF.to_vec())]);
    rig.images.size("doc.pdf", 1);
    let arrived = rig.until(|a| !a.diagnostics.is_empty());
    let said = arrived
        .diagnostics
        .first()
        .map(|d| d.message.clone())
        .unwrap_or_default();
    assert!(said.contains("no PDF reader"), "{said}");
}

/// The size of page `page` of `src`, asked for until it is known.
fn page_size(rig: &Rig, src: &str, page: u32) -> Size {
    loop {
        if let Some(size) = rig.images.size(src, page) {
            return size;
        }
        rig.wait();
    }
}

/// The pixels of page `page` of `src` for a whole page of `whole`, asked for until a drawing of
/// that very width is there (another page's is never what stands in for it).
#[cfg(feature = "pdf")]
fn page_bitmap(rig: &Rig, src: &str, page: u32, whole: Size) -> Bitmap {
    loop {
        if let Some(bitmap) = rig.images.bitmap(src, page, whole)
            && bitmap.width == whole.w as u32
        {
            return bitmap;
        }
        rig.wait();
    }
}

#[test]
#[cfg(feature = "pdf")]
fn a_pdf_has_the_size_of_each_of_its_pages_and_is_drawn_at_the_size_it_is_asked_at() {
    let rig = rig(vec![("doc.pdf", PAGES_PDF.to_vec())]);
    assert_eq!(rig.images.size("doc.pdf", 1), None, "not yet");
    assert_eq!(page_size(&rig, "doc.pdf", 1), Size::new(200.0, 100.0));
    assert_eq!(page_size(&rig, "doc.pdf", 2), Size::new(100.0, 200.0));
    // The quarter turn is applied: the page is as tall as its media box is wide.
    assert_eq!(page_size(&rig, "doc.pdf", 3), Size::new(100.0, 300.0));

    let small = page_bitmap(&rig, "doc.pdf", 1, whole(200.0, 100.0));
    assert_eq!((small.width, small.height), (200, 100));
    assert_eq!(small.pixels().len(), 200 * 100 * 4);
    // The red half is the left one, the paper is white where nothing is drawn.
    assert_eq!(pixel(&small, 20, 80), [255, 0, 0, 255]);
    assert_eq!(pixel(&small, 190, 10), [255, 255, 255, 255]);
    // The words are Helvetica, which the file does not carry: the renderer's own substitute draws
    // them, and without it the page would be as blank there as paper.
    assert!(
        (105..170).any(|x| (45..70).any(|y| pixel(&small, x, y) != [255, 255, 255, 255])),
        "the words of a page in a font the file does not carry were not drawn"
    );

    // At another size it is drawn again from the page and not scaled: the same places, as sharp.
    let big = page_bitmap(&rig, "doc.pdf", 1, whole(800.0, 400.0));
    assert_eq!((big.width, big.height), (800, 400));
    assert_ne!(big.id, small.id);
    assert_eq!(pixel(&big, 40, 320), [255, 0, 0, 255]);
    assert_eq!(pixel(&big, 399, 200), [255, 0, 0, 255]);
    assert_eq!(pixel(&big, 401, 200), [255, 255, 255, 255]);

    let second = page_bitmap(&rig, "doc.pdf", 2, whole(100.0, 200.0));
    assert_eq!(pixel(&second, 50, 150), [0, 255, 0, 255]);
    assert_eq!(pixel(&second, 50, 20), [255, 255, 255, 255]);
    let third = page_bitmap(&rig, "doc.pdf", 3, whole(100.0, 300.0));
    // Turned a quarter clockwise: the blue left half of the media box is the top one.
    assert_eq!(pixel(&third, 50, 20), [0, 0, 255, 255]);
    assert_eq!(pixel(&third, 50, 280), [255, 255, 255, 255]);
    // The file was read once, for all its pages and every size they were drawn at.
    assert_eq!(rig.read_count("doc.pdf"), 1);
}

#[test]
#[cfg(feature = "pdf")]
fn a_page_is_drawn_by_itself_and_no_other_page_stands_in_for_it() {
    let rig = rig(vec![("doc.pdf", PAGES_PDF.to_vec())]);
    page_bitmap(&rig, "doc.pdf", 1, whole(200.0, 100.0));
    // The same size of another page: there is nothing for it yet, and not the first page's pixels.
    assert_eq!(rig.images.bitmap("doc.pdf", 2, whole(200.0, 100.0)), None);
    let asked = page_bitmap(&rig, "doc.pdf", 2, whole(200.0, 100.0));
    assert_eq!(pixel(&asked, 100, 80), [0, 255, 0, 255]);
}

/// A page of a PDF that has no room at the size it is shown at, because the pages the host shows
/// hold it, is drawn at half that size rather than left empty, and the host at rest is not woken for
/// it. Once the host shows something else and the pixels of what it no longer shows have gone
/// unasked for the time they are kept, the host is woken with nothing asked, asks, and the page is
/// drawn at its size.
#[test]
#[cfg(feature = "pdf")]
fn a_page_with_no_room_is_drawn_smaller_and_at_its_size_when_room_comes_with_nothing_asked() {
    // The first two pages at twice their size are 320 000 bytes each, the third 480 000 and at half
    // of that 120 000: two and the half fit, two and the third do not, the second, the third and
    // the half do.
    let limits = ImageLimits {
        pixel_bytes: PAGES_PDF.len() + 3 * 256 + 1_000_000,
        idle: Duration::from_millis(200),
        ..ImageLimits::default()
    };
    let rig = rig_with(vec![("doc.pdf", PAGES_PDF.to_vec())], limits, None);
    let (one, two, three) = (
        (1, whole(400.0, 200.0)),
        (2, whole(200.0, 400.0)),
        (3, whole(200.0, 600.0)),
    );
    let frame = |pages: &[(u32, Size)]| -> Vec<Option<Bitmap>> {
        pages
            .iter()
            .map(|(page, size)| rig.images.bitmap("doc.pdf", *page, *size))
            .collect()
    };
    page_size(&rig, "doc.pdf", 1);
    page_bitmap(&rig, "doc.pdf", 1, one.1);
    page_bitmap(&rig, "doc.pdf", 2, two.1);

    // The three are shown: the third is drawn at half its size, and stands in.
    assert_eq!(frame(&[one, two, three])[2], None);
    let arrived = rig.until(|a| a.redraw);
    assert!(
        arrived.diagnostics[0].message.contains("past"),
        "{arrived:?}"
    );
    let shown = frame(&[one, two, three]);
    assert!(shown[0].is_some() && shown[1].is_some(), "{shown:?}");
    let half = shown[2]
        .clone()
        .expect("the third page, smaller, and not an empty box");
    assert_eq!((half.width, half.height), (100, 300));
    assert_eq!(pixel(&half, 50, 20), [0, 0, 255, 255]);

    // The first is no longer shown, before the third may be tried again; then nothing is asked.
    std::thread::sleep(RECENT_ENOUGH);
    let shown = frame(&[two, three]);
    assert_eq!(shown[1].as_ref().map(|b| b.width), Some(100));
    // Woken by itself once the first has gone unasked for the time it is kept, and asked again:
    // the third at its size, in the room of the first.
    let woken = rig.until(|a| a.redraw);
    assert!(woken.diagnostics.is_empty(), "{woken:?}");
    let sharp = page_bitmap(&rig, "doc.pdf", 3, three.1);
    assert_eq!((sharp.width, sharp.height), (200, 600));
    assert!(frame(&[two])[0].is_some());
}

/// The three pages of the fixture all shown, two of them holding the room: the host is not woken for
/// the third, which waits for what it shows to change.
#[test]
#[cfg(feature = "pdf")]
fn a_host_at_rest_is_not_woken_for_a_page_whose_room_what_it_shows_holds() {
    let limits = ImageLimits {
        pixel_bytes: PAGES_PDF.len() + 3 * 256 + 1_000_000,
        idle: Duration::from_millis(50),
        ..ImageLimits::default()
    };
    let rig = rig_with(vec![("doc.pdf", PAGES_PDF.to_vec())], limits, None);
    page_size(&rig, "doc.pdf", 1);
    page_bitmap(&rig, "doc.pdf", 1, whole(400.0, 200.0));
    page_bitmap(&rig, "doc.pdf", 2, whole(200.0, 400.0));
    let frame = || {
        rig.images.bitmap("doc.pdf", 1, whole(400.0, 200.0));
        rig.images.bitmap("doc.pdf", 2, whole(200.0, 400.0));
        rig.images.bitmap("doc.pdf", 3, whole(200.0, 600.0))
    };
    assert_eq!(frame(), None);
    rig.until(|a| a.redraw);
    assert_eq!(frame().map(|b| b.width), Some(100));
    // At rest, for longer than the pixels are kept: no wake.
    rig.quiet();
    rig.quiet();
}

/// Longer than the asking of a frame takes (`RECENT` in images.rs).
#[cfg(feature = "pdf")]
const RECENT_ENOUGH: Duration = Duration::from_millis(120);

#[test]
#[cfg(feature = "pdf")]
fn a_pdf_is_one_path_however_many_pages_are_shown() {
    let rig = rig_with(
        vec![("doc.pdf", PAGES_PDF.to_vec())],
        ImageLimits {
            paths: 1,
            ..ImageLimits::default()
        },
        None,
    );
    for page in [1, 2, 3, 1] {
        page_size(&rig, "doc.pdf", page);
    }
    assert_eq!(rig.read_count("doc.pdf"), 1);
}

#[test]
#[cfg(feature = "pdf")]
fn a_page_the_pdf_does_not_have_is_no_image_and_the_page_is_told_once_how_many_it_has() {
    let rig = rig(vec![
        ("doc.pdf", PAGES_PDF.to_vec()),
        ("logo.png", solid(6, 3, [10, 20, 30, 255])),
    ]);
    page_size(&rig, "doc.pdf", 1);
    rig.images.poll();
    for page in [4, 4, 0] {
        assert_eq!(rig.images.size("doc.pdf", page), None);
        assert_eq!(rig.images.bitmap("doc.pdf", page, whole(10.0, 10.0)), None);
    }
    let told = rig.wait();
    assert_eq!(
        told.diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [
            r#"image "doc.pdf" has 3 pages, and no page 4"#,
            r#"image "doc.pdf" has 3 pages, and no page 0"#
        ]
    );
    // The pages it has are as they were.
    assert_eq!(page_size(&rig, "doc.pdf", 3), Size::new(100.0, 300.0));

    // A file that has no pages is its first page, and has no other.
    assert_eq!(page_size(&rig, "logo.png", 1), Size::new(6.0, 3.0));
    assert_eq!(rig.images.size("logo.png", 2), None);
    let told = rig.wait();
    assert_eq!(
        told.diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [r#"image "logo.png" has no page but the first, and no page 2"#]
    );
}

#[test]
#[cfg(feature = "pdf")]
fn a_pdf_is_told_from_its_bytes_and_a_broken_one_leaves_its_box_empty() {
    // Cut before the first page: what is left names no page.
    let cut = PAGES_PDF.len() / 5;
    let rig = rig(vec![
        // Not by its name.
        ("looks-like.png", PAGES_PDF.to_vec()),
        ("header-only.pdf", b"%PDF-1.7\n".to_vec()),
        ("cut.pdf", PAGES_PDF[..cut].to_vec()),
        (
            "garbage.pdf",
            b"%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n\x00\xff\xfe".to_vec(),
        ),
        ("late.pdf", [b"\n\n".as_slice(), PAGES_PDF].concat()),
    ]);
    assert_eq!(
        page_size(&rig, "looks-like.png", 2),
        Size::new(100.0, 200.0)
    );
    let mut told = Vec::new();
    for name in ["header-only.pdf", "cut.pdf", "garbage.pdf", "late.pdf"] {
        assert_eq!(rig.images.size(name, 1), None);
    }
    while told.len() < 4 {
        told.extend(rig.wait().diagnostics);
    }
    told.sort_by(|a, b| a.path.cmp(&b.path));
    let say = |name: &str| {
        told.iter()
            .find(|diagnostic| diagnostic.path == name)
            .map(ToString::to_string)
            .unwrap_or_default()
    };
    assert!(
        say("header-only.pdf").contains("could not be decoded"),
        "{told:?}"
    );
    assert!(say("cut.pdf").contains("could not be decoded"), "{told:?}");
    assert!(
        say("garbage.pdf").contains("could not be decoded"),
        "{told:?}"
    );
    // The specification lets a file begin with other bytes; a file that does is not taken for one.
    assert!(
        say("late.pdf").contains("is not a PNG, JPEG, SVG or PDF file"),
        "{told:?}"
    );
    for name in ["header-only.pdf", "cut.pdf", "garbage.pdf", "late.pdf"] {
        assert_eq!(rig.images.size(name, 1), None);
        assert_eq!(rig.images.bitmap(name, 1, whole(10.0, 10.0)), None);
    }
    rig.quiet();
}

// --- A large page is drawn where it is seen -----------------------------------------------------

/// A PDF whose pages are `(width, height)` points, each of four boxes, a quarter of the page each:
/// red at the top left, green at the top right, blue at the bottom left, yellow at the bottom right.
#[cfg(feature = "pdf")]
fn quadrants_pdf(pages: &[(u32, u32)]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &str| {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", offsets.len()).bytes());
    };
    object(&mut out, "<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..pages.len())
        .map(|at| format!("{} 0 R", 3 + 2 * at))
        .collect();
    object(
        &mut out,
        &format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            kids.join(" ")
        ),
    );
    for (at, (w, h)) in pages.iter().enumerate() {
        let (x, y) = (w / 2, h / 2);
        let content = format!(
            "1 0 0 rg 0 {y} {x} {y} re f\n0 1 0 rg {x} {y} {x} {y} re f\n\
             0 0 1 rg 0 0 {x} {y} re f\n1 1 0 rg {x} 0 {x} {y} re f\n"
        );
        object(
            &mut out,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R >>",
                4 + 2 * at
            ),
        );
        object(
            &mut out,
            &format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ),
        );
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
    for offset in &offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
            offsets.len() + 1
        )
        .bytes(),
    );
    out
}

/// A page `whole` pixels large with its top `top` pixels from the top of a view `view` large, as the
/// host has it in its draw list: its picture, with what of it is inside the view as the
/// engine says it ([`Picture::shown`]).
fn page_in(page: u32, top: f32, whole: Size, view: Size) -> Picture {
    let rect = Rect::new(0.0, top, whole.w, whole.h);
    let clip = Rect::new(0.0, 0.0, view.w, view.h);
    let seen = rect.intersect(clip);
    Picture {
        src: "doc.pdf".to_owned(),
        page,
        rect,
        crop: Rect::new(0.0, 0.0, 1.0, 1.0),
        shown: Rect::new(
            (seen.x - rect.x) / rect.w,
            (seen.y - rect.y) / rect.h,
            seen.w / rect.w,
            seen.h / rect.h,
        ),
        tint: None,
        opacity: 1.0,
        radii: [0.0; 4],
        clip: clip.into(),
        turn: 0.0,
    }
}

/// Whether the pixels are as many to a pixel of the page as the page has.
fn is_sharp(bitmap: &Bitmap, picture: &Picture) -> bool {
    bitmap.width as f32 >= 0.99 * bitmap.part.w * picture.full().w
}

impl Rig {
    /// The pixels of the pictures, asked for as a host that is woken asks, again and again, until
    /// each is as sharp as it is shown; they must be within `within` of the clock, not of the
    /// time pixels are kept.
    fn sharp(&self, pictures: &[Picture], within: Duration) -> Vec<Bitmap> {
        let began = std::time::Instant::now();
        loop {
            let got: Vec<Option<Bitmap>> = pictures
                .iter()
                .map(|picture| self.images.picture(picture))
                .collect();
            let sharp = |(bitmap, picture): (&Option<Bitmap>, &Picture)| {
                bitmap
                    .as_ref()
                    .is_some_and(|bitmap| is_sharp(bitmap, picture))
            };
            if got.iter().zip(pictures).all(sharp) {
                return got.into_iter().flatten().collect();
            }
            let left = within.checked_sub(began.elapsed());
            assert!(
                left.is_some(),
                "not sharp within {within:?}: {:?}",
                got.iter()
                    .map(|b| b.as_ref().map(|b| (b.width, b.height, b.part)))
                    .collect::<Vec<_>>()
            );
            let _ = self.woke.recv_timeout(left.unwrap_or_default());
            self.images.poll();
        }
    }
}

#[test]
#[cfg(feature = "pdf")]
fn a_large_page_is_drawn_where_it_is_seen_and_only_there() {
    let rig = rig(vec![("doc.pdf", quadrants_pdf(&[(1600, 1200)]))]);
    page_size(&rig, "doc.pdf", 1);
    // At two pixels to the point the page is 3200 by 2400; the view shows its lower part: from 1000
    // down, 3000 wide and 1500 tall, across where the quarters meet (1200 down, 1600 across).
    let whole = Size::new(3200.0, 2400.0);
    let picture = page_in(1, -1000.0, whole, Size::new(3000.0, 1500.0));
    let bitmap = rig
        .sharp(std::slice::from_ref(&picture), Duration::from_secs(20))
        .remove(0);
    assert!(
        bitmap.width <= 3200 && bitmap.height < 2400,
        "the part and not the page: {}x{}",
        bitmap.width,
        bitmap.height
    );
    // What it holds is at the page's own resolution, and what is seen is inside it.
    assert!((bitmap.width as f32 / bitmap.part.w - 3200.0).abs() < 1.0);
    assert!((bitmap.height as f32 / bitmap.part.h - 2400.0).abs() < 1.0);
    let (left, top) = (bitmap.part.x * 3200.0, bitmap.part.y * 2400.0);
    assert!(top <= 1000.0 && left <= 0.5 && top + bitmap.height as f32 >= 2400.0 - 0.5);
    // Where the quarters meet: the pixel of the page at (x, y) is the bitmap's at (x - left, y - top).
    let at = |x: f32, y: f32| pixel(&bitmap, (x - left).round() as u32, (y - top).round() as u32);
    assert_eq!(at(1000.0, 1100.0), [255, 0, 0, 255]);
    assert_eq!(at(2000.0, 1100.0), [0, 255, 0, 255]);
    assert_eq!(at(1000.0, 1300.0), [0, 0, 255, 255]);
    assert_eq!(at(2000.0, 1300.0), [255, 255, 0, 255]);
    // What the picture's rectangle shows of the bitmap, as shares of its pixels, a host draws as a
    // texture: the whole page is a rectangle larger than the pixels, and what is seen of it is
    // inside them.
    let crop = bitmap.crop_of(&picture);
    assert!(
        (crop.h * bitmap.height as f32 - 2400.0).abs() < 0.5,
        "{crop:?}"
    );
    let shown = picture.shown;
    let inside = |from: f32, len: f32, part_from: f32, part_len: f32| {
        (from - part_from) / part_len >= -0.001 && (from + len - part_from) / part_len <= 1.001
    };
    assert!(inside(shown.x, shown.w, bitmap.part.x, bitmap.part.w));
    assert!(inside(shown.y, shown.h, bitmap.part.y, bitmap.part.h));
}

const QUADRANTS_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1200" viewBox="0 0 1600 1200"><rect width="800" height="600" fill="#ff0000"/><rect x="800" width="800" height="600" fill="#00ff00"/><rect y="600" width="800" height="600" fill="#0000ff"/><rect x="800" y="600" width="800" height="600" fill="#ffff00"/></svg>"##;

/// A large SVG is drawn where it is seen, as a page of a PDF is.
#[test]
fn a_large_svg_is_drawn_where_it_is_seen_too() {
    let rig = rig(vec![("doc.pdf", QUADRANTS_SVG.as_bytes().to_vec())]);
    page_size(&rig, "doc.pdf", 1);
    let picture = page_in(
        1,
        -1000.0,
        Size::new(3200.0, 2400.0),
        Size::new(3000.0, 1500.0),
    );
    let bitmap = rig
        .sharp(std::slice::from_ref(&picture), Duration::from_secs(20))
        .remove(0);
    assert!(bitmap.height < 2400, "the part and not the whole");
    let (left, top) = (bitmap.part.x * 3200.0, bitmap.part.y * 2400.0);
    let at = |x: f32, y: f32| pixel(&bitmap, (x - left).round() as u32, (y - top).round() as u32);
    assert_eq!(at(1000.0, 1100.0), [255, 0, 0, 255]);
    assert_eq!(at(2000.0, 1100.0), [0, 255, 0, 255]);
    assert_eq!(at(1000.0, 1300.0), [0, 0, 255, 255]);
    assert_eq!(at(2000.0, 1300.0), [255, 255, 0, 255]);
}

#[test]
#[cfg(feature = "pdf")]
fn a_page_scrolled_a_little_is_not_drawn_again_and_one_scrolled_far_is_never_an_empty_box() {
    let rig = rig(vec![("doc.pdf", quadrants_pdf(&[(1600, 3200)]))]);
    page_size(&rig, "doc.pdf", 1);
    let whole = Size::new(3200.0, 6400.0);
    let view = Size::new(3000.0, 1500.0);
    let first = rig
        .sharp(&[page_in(1, -2000.0, whole, view)], Duration::from_secs(20))
        .remove(0);
    // A scroll of a few pixels asks for the same pixels, and nothing is drawn.
    for by in [10.0, 30.0, -30.0, 50.0] {
        let bitmap = rig.images.picture(&page_in(1, -2000.0 - by, whole, view));
        assert_eq!(bitmap.map(|b| b.id), Some(first.id), "scrolled {by}");
    }
    rig.quiet();
    // A scroll past what was drawn: the pixels that are there stand in, so that the box is not empty
    // (the whole page, small, if nothing else), and the part is drawn and replaces it.
    let far = page_in(1, -4000.0, whole, view);
    let standing = rig.images.picture(&far);
    assert!(standing.is_some(), "a box with nothing in it");
    let drawn = rig.sharp(&[far], Duration::from_secs(20)).remove(0);
    assert_ne!(drawn.id, first.id);
    assert!(drawn.part.y > first.part.y);
}

#[test]
#[cfg(feature = "pdf")]
fn the_size_a_large_page_is_drawn_at_goes_in_steps_so_that_a_dragged_pane_draws_it_once_for_each() {
    let rig = rig(vec![("doc.pdf", quadrants_pdf(&[(1600, 1200)]))]);
    page_size(&rig, "doc.pdf", 1);
    let view = Size::new(4000.0, 3000.0);
    let drawn_at = |width: f32| {
        let bitmap = rig
            .sharp(
                &[page_in(1, 0.0, Size::new(width, width * 0.75), view)],
                Duration::from_secs(20),
            )
            .remove(0);
        (
            (bitmap.width as f32 / bitmap.part.w).round() as u32,
            bitmap.id,
        )
    };
    // 3201 and 3260 pixels wide are the one size and the one drawing, a step of 64 above 3200; a
    // size a percent or more past it is the next step.
    let (first, id) = drawn_at(3201.0);
    assert_eq!(first, 3264);
    assert_eq!(drawn_at(3260.0), (first, id));
    assert_eq!(drawn_at(3400.0).0, 3456);
    // Sharp: the size drawn is never below the size asked.
    assert!(first >= 3201);
}

/// The user's own case: pages of 1536 by 1024 points at a hundred and twenty-five percent on a
/// display with two pixels to the point, in a view of 1500 by 1000 points, under the images' own
/// limits. Two pages in view are 79 MB of pixels whole, past the 64 MiB a view may hold; each page
/// is sharp at once when it comes into view, and what the view holds stays within the budget.
#[test]
#[cfg(feature = "pdf")]
fn pages_that_do_not_fit_whole_are_sharp_as_they_are_scrolled_to_within_the_budget() {
    let pages = [(1536, 1024); 5];
    let rig = rig(vec![("doc.pdf", quadrants_pdf(&pages))]);
    page_size(&rig, "doc.pdf", 1);
    let whole = Size::new(3840.0, 2560.0);
    let view = Size::new(3000.0, 2000.0);
    let budget = ImageLimits::default().pixel_bytes;
    let mut scrolled = 0.0;
    while scrolled < 3.0 * 2560.0 {
        let in_view: Vec<Picture> = (0..5)
            .map(|at| (at as u32 + 1, at as f32 * 2560.0 - scrolled))
            .filter(|(_, top)| *top < view.h && top + 2560.0 > 0.0)
            .map(|(page, top)| page_in(page, top, whole, view))
            .collect();
        // Within the time of drawing them: far under the two seconds pixels are kept.
        rig.sharp(&in_view, Duration::from_millis(1500));
        assert!(
            rig.images.held() <= budget,
            "{} at {scrolled}",
            rig.images.held()
        );
        scrolled += 900.0;
    }
    let told = rig.images.poll().diagnostics;
    assert!(told.is_empty(), "{told:?}");
}

/// At every zoom the keys go by, to four hundred percent, the pixels are as many to a point as the
/// display has (two) times the zoom, up to a step of the size, and a part is never past a side; what
/// the view holds stays within the budget at every one (at 400% the page is 400 MB whole).
#[test]
#[cfg(feature = "pdf")]
fn the_pixels_to_a_point_are_the_zoom_times_the_display_up_to_four_hundred_percent() {
    let rig = rig(vec![("doc.pdf", quadrants_pdf(&[(1536, 1024)]))]);
    page_size(&rig, "doc.pdf", 1);
    let view = Size::new(3000.0, 2000.0);
    for zoom in [0.5_f32, 1.0, 1.25, 2.0, 3.0, 4.0] {
        // Two pixels to the point.
        let whole = Size::new(1536.0 * 2.0 * zoom, 1024.0 * 2.0 * zoom);
        for top in [0.0, -(whole.h - view.h) / 2.0, -(whole.h - view.h)] {
            let picture = page_in(1, top, whole, view);
            let bitmap = rig.sharp(&[picture], Duration::from_secs(30)).remove(0);
            assert!(bitmap.width <= 4096 && bitmap.height <= 4096, "{zoom}");
            let density = bitmap.width as f32 / bitmap.part.w;
            assert!(
                density >= whole.w * 0.99 && density <= whole.w * 1.035,
                "{zoom}: {density} pixels across the page, asked for {}",
                whole.w
            );
            assert!(rig.images.held() <= ImageLimits::default().pixel_bytes);
        }
    }
}

#[test]
#[cfg(feature = "pdf")]
fn the_pixels_of_a_page_no_longer_in_view_give_their_room_up_at_once_and_not_after_two_seconds() {
    // Room for one page's part and not for two; the time they are kept is long.
    let limits = ImageLimits {
        pixel_bytes: 36 << 20,
        idle: Duration::from_secs(30),
        ..ImageLimits::default()
    };
    let rig = rig_with(
        vec![("doc.pdf", quadrants_pdf(&[(1536, 1024); 2]))],
        limits,
        None,
    );
    page_size(&rig, "doc.pdf", 1);
    let whole = Size::new(3840.0, 2560.0);
    let view = Size::new(3000.0, 2000.0);
    rig.sharp(&[page_in(1, 0.0, whole, view)], Duration::from_secs(20));
    // The first is no longer shown (it was not asked for at the host's last frame), the second is:
    // it is drawn, in the room of the first, with nothing waited out.
    std::thread::sleep(RECENT_ENOUGH);
    rig.sharp(&[page_in(2, 0.0, whole, view)], Duration::from_secs(5));
}

#[test]
#[cfg(feature = "pdf")]
fn the_small_page_that_stands_in_is_asked_for_as_long_as_the_page_is_seen_sharp_or_not() {
    let rig = rig_with(
        vec![("doc.pdf", quadrants_pdf(&[(1536, 1024)]))],
        ImageLimits::default(),
        None,
    );
    page_size(&rig, "doc.pdf", 1);
    let whole = Size::new(3840.0, 2560.0);
    let view = Size::new(3000.0, 2000.0);
    let picture = page_in(1, 0.0, whole, view);
    rig.sharp(std::slice::from_ref(&picture), Duration::from_secs(20));
    // The page is held still, asked for at every frame, with a sharp part that holds what is seen.
    for _ in 0..4 {
        std::thread::sleep(RECENT_ENOUGH / 2);
        assert!(rig.images.picture(&picture).is_some());
    }
    let asked = rig
        .images
        .small_asked("doc.pdf", 1)
        .expect("the small page is drawn");
    // It is not the first one it is: the first ask of it was longer ago than the pixels may be
    // thought still in view, and a page jumped to would find it let go of for room.
    assert!(
        asked.elapsed() < RECENT_ENOUGH / 2 + Duration::from_millis(30),
        "asked {:?} ago",
        asked.elapsed()
    );
}

#[test]
#[cfg(feature = "pdf")]
fn a_page_shown_in_two_places_at_two_sizes_is_sharp_in_both() {
    let rig = rig_with(
        vec![("doc.pdf", quadrants_pdf(&[(1536, 1024)]))],
        ImageLimits::default(),
        None,
    );
    page_size(&rig, "doc.pdf", 1);
    let view = Size::new(3000.0, 2000.0);
    // Each asked for at a frame, one after the other: a job for the part of one is not for the
    // part the other asked for last.
    let big = page_in(1, 0.0, Size::new(3840.0, 2560.0), view);
    let small = page_in(1, 0.0, Size::new(2880.0, 1920.0), view);
    rig.sharp(&[big, small], Duration::from_secs(20));
}

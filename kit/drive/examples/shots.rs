//! Pictures of the page scripts of a directory, in a dark terminal's colours and in a light one's:
//! what a site shows of the kit. Each `.lua` file is a page. Its lines that start with `--@` say
//! what is done before the picture is taken, in their order:
//!
//! - `--@ size <width> <height>`: the view, in points (640 × 360 unless said);
//! - `--@ click <name>`, `--@ hover <name>`, `--@ focus <editor>`, `--@ press <keys>`,
//!   `--@ type <words>`, `--@ wait <seconds>`: what the person does;
//! - `--@ crop <name>`: the picture is of the element `name` alone, with `--@ pad <points>` of the
//!   page around it;
//! - `--@ bleed`: the picture is a whole pane, and is shown to its edges: what lies over the whole
//!   page (a scrim) or at its edge (a toast) is cut where the pane is.
//!
//! Every shadow is in the picture whole, but in one that bleeds: a shadow cut at the picture's edge
//! reads as a drawing cut short, and the page is not pictured. The part is given room instead.
//!
//! The host's fields are drawn over the page as a host draws them: what one holds, or, while it is
//! empty, what it says. Motion is reduced, so that what opens is where it comes to rest. Each
//! picture is two pixels to the point, and `shots.json` says the size of each in points, whether it
//! bleeds, and what the page was told was wrong.
//!
//! ```sh
//! cargo run -p pencere-drive --features shot --example shots -- <scripts> <out> \
//!     --terminal Mono-Regular.ttf --bold Mono-Bold.ttf --italic Mono-Italic.ttf --system Sans.ttf
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pencere_drive::headless::{Calls, Files, Headless};
use pencere_drive::shot::{Fonts, Palette, png};
use pencere_view::{
    DrawList, Family, FieldKind, Font, Measure, Paint, Point, Rect, Role, Run, break_rows,
};
use tiny_skia::{IntRect, Pixmap};

/// Pixels to a point.
const SCALE: f32 = 2.0;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("shots: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut places = Vec::new();
    let mut fonts = Fonts::none();
    while let Some(arg) = args.next() {
        let set: fn(Fonts, &[u8]) -> Result<Fonts, pencere_drive::shot::FontError> =
            match arg.as_str() {
                "--terminal" => Fonts::terminal,
                "--bold" => Fonts::bold,
                "--italic" => Fonts::italic,
                "--system" => Fonts::system,
                _ => {
                    places.push(PathBuf::from(arg));
                    continue;
                }
            };
        let path = args.next().ok_or(format!("{arg} takes a font file"))?;
        let bytes = fs::read(&path).map_err(|why| format!("{path}: {why}"))?;
        fonts = set(fonts, &bytes).map_err(|why| format!("{path}: {why}"))?;
    }
    let [scripts, out] = places.as_slice() else {
        return Err(
            "shots <scripts> <out> [--terminal|--bold|--italic|--system <font>]".to_owned(),
        );
    };
    let mut found = Vec::new();
    collect(scripts, &mut found)?;
    found.sort();
    let mut manifest = serde_json::Map::new();
    for script in &found {
        let entry = script
            .strip_prefix(scripts)
            .unwrap_or(script)
            .to_string_lossy()
            .replace('\\', "/");
        let name = entry.strip_suffix(".lua").unwrap_or(&entry).to_owned();
        let shot = picture(scripts, &entry, &fonts)
            .map_err(|why| format!("{}: {why}", script.display()))?;
        for (theme, bytes) in [("dark", &shot.dark), ("light", &shot.light)] {
            let file = out.join(format!("{name}-{theme}.png"));
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent).map_err(|why| format!("{}: {why}", parent.display()))?;
            }
            fs::write(&file, bytes).map_err(|why| format!("{}: {why}", file.display()))?;
        }
        for words in &shot.diagnostics {
            eprintln!("{name}: {words}");
        }
        manifest.insert(
            name,
            serde_json::json!({
                "width": shot.width,
                "height": shot.height,
                "bleed": shot.bleed,
                "diagnostics": shot.diagnostics,
            }),
        );
        println!("{}", script.display());
    }
    let file = out.join("shots.json");
    let json = serde_json::to_string_pretty(&manifest).map_err(|why| why.to_string())?;
    fs::write(&file, json + "\n").map_err(|why| format!("{}: {why}", file.display()))
}

/// The page scripts under `dir`, at any depth: a script whose name starts with `_` is one the pages
/// require, and no page.
fn collect(dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|why| format!("{}: {why}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|why| why.to_string())?.path();
        if path.is_dir() {
            collect(&path, found)?;
        } else if path.extension().is_some_and(|ext| ext == "lua")
            && !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('_'))
        {
            found.push(path);
        }
    }
    Ok(())
}

/// A page's two pictures, the size they are of in points, and what the page was told was wrong.
struct Shot {
    width: f32,
    height: f32,
    bleed: bool,
    dark: Vec<u8>,
    light: Vec<u8>,
    diagnostics: Vec<String>,
}

/// The picture of the page `entry` of the bundle that is the directory `root`.
fn picture(root: &Path, entry: &str, fonts: &Fonts) -> Result<Shot, String> {
    let source = fs::read_to_string(root.join(entry)).map_err(|why| why.to_string())?;
    let mut size = (640.0_f32, 360.0_f32);
    let mut steps = Vec::new();
    let mut crop = None;
    let mut pad = 0.0_f32;
    let mut bleed = false;
    for line in source.lines() {
        let Some(rest) = line.strip_prefix("--@") else {
            continue;
        };
        let rest = rest.trim();
        let (verb, what) = rest
            .split_once(' ')
            .map_or((rest, ""), |(verb, what)| (verb, what.trim()));
        match verb {
            "size" => {
                let mut numbers = what.split_whitespace().map(str::parse::<f32>);
                let (Some(Ok(width)), Some(Ok(height))) = (numbers.next(), numbers.next()) else {
                    return Err(format!("a size is two numbers, not {what:?}"));
                };
                size = (width, height);
            }
            "crop" => crop = Some(what.to_owned()),
            "bleed" => bleed = true,
            "pad" => {
                pad = what
                    .parse()
                    .map_err(|_| format!("a pad is points, not {what:?}"))?
            }
            "click" | "hover" | "focus" | "press" | "type" | "wait" => {
                steps.push((verb.to_owned(), what.to_owned()));
            }
            _ => return Err(format!("no such step: {verb}")),
        }
    }
    let mut page = Headless::bundle(Files::dir(root), entry)
        .measure(fonts.clone())
        .size(size.0, size.1)
        .scale(f64::from(SCALE))
        .reduce_motion(true)
        .open()
        .map_err(|why| why.to_string())?;
    for (verb, what) in &steps {
        match verb.as_str() {
            "click" => page.click(what),
            "hover" => page.hover(what),
            "focus" => page.focus_editor(what),
            "press" => page.press(what).map(|_| ()),
            "type" => page.type_text(what),
            _ => {
                let seconds = what
                    .parse::<f64>()
                    .map_err(|_| format!("a wait is seconds, not {what:?}"))?;
                page.advance(seconds)
            }
        }
        .map_err(|why| format!("{verb} {what}: {why}"))?;
    }
    let list = with_fields(&page, fonts);
    let view = (pixels(size.0), pixels(size.1));
    let mut dark =
        png(&list, view, fonts, page.images(), Palette::Dark).map_err(|why| why.to_string())?;
    let mut light =
        png(&list, view, fonts, page.images(), Palette::Light).map_err(|why| why.to_string())?;
    let (mut width, mut height) = size;
    let (mut x, mut y) = (0.0, 0.0);
    if let Some(name) = &crop {
        let rect = page
            .bounds(name)
            .ok_or(format!("no element is named {name} to crop to"))?;
        x = (rect.x - pad).max(0.0);
        y = (rect.y - pad).max(0.0);
        width = (rect.x + rect.w + pad).min(size.0) - x;
        height = (rect.y + rect.h + pad).min(size.1) - y;
        let part = IntRect::from_xywh(px_i32(x), px_i32(y), pixels(width), pixels(height))
            .ok_or(format!("{name} has no room to crop to"))?;
        dark = cut(&dark, part)?;
        light = cut(&light, part)?;
    }
    if !bleed {
        let picture = Rect::new(x * SCALE, y * SCALE, width * SCALE, height * SCALE);
        let page = Rect::new(0.0, 0.0, size.0 * SCALE, size.1 * SCALE);
        if let Some(short) = shadow_cut(&list, page, picture) {
            return Err(format!(
                "a shadow is cut {short} points before its end at the picture's edge: give the part room \
                 (a larger `pad`, or a page that sets it further in), or say `--@ bleed` if the picture \
                 is a whole pane"
            ));
        }
    }
    Ok(Shot {
        width,
        height,
        bleed,
        dark,
        light,
        diagnostics: page.diagnostics().to_vec(),
    })
}

/// The last frame's draw list with the host's fields drawn over it: what each holds, or what it
/// says while it is empty, in the size of the page's words (a picture of a page reads as one: the
/// host's own field is the kit's text size, which the pictures leave to the page's).
fn with_fields(page: &Headless<Calls>, fonts: &Fonts) -> DrawList {
    let mut list = page.list().clone();
    let font = Font {
        family: Family::Terminal,
        size: words_size(&list),
        weight: 400,
        italic: false,
    };
    let mut measure = fonts.clone();
    let line = measure.measure(&font, "Hg").height.max(font.size);
    for field in &page.outline().fields {
        if field.covered {
            continue;
        }
        let held = page.field_of(field.id).filter(|text| !text.is_empty());
        let (words, role) = match (held, &field.hint) {
            (Some(text), _) if field.kind == FieldKind::Secret => {
                ("\u{2022}".repeat(text.chars().count()), Role::Foreground)
            }
            (Some(text), _) => (text.to_owned(), Role::Foreground),
            (None, Some(hint)) => (hint.clone(), Role::Quiet),
            (None, None) => continue,
        };
        // The text stands in its box, inside the padding of the element; the room is the pointer's.
        let room = Rect::new(
            field.text.x * SCALE,
            field.text.y * SCALE,
            field.text.w * SCALE,
            field.text.h * SCALE,
        );
        // One line is cut at the sides of its box and the top and bottom of its room, which is at
        // least a line high; lines at the padding box, which the rows past their box run on into.
        let (top, clip) = if field.kind == FieldKind::Lines {
            let padding_box = field.padding_box;
            (
                room.y,
                Rect::new(
                    padding_box.x * SCALE,
                    padding_box.y * SCALE,
                    padding_box.w * SCALE,
                    padding_box.h * SCALE,
                ),
            )
        } else {
            (
                room.y + (room.h - line) / 2.0,
                Rect::new(room.x, field.rect.y * SCALE, room.w, field.rect.h * SCALE),
            )
        };
        // A field of lines is broken at a word where its box is full, as the host's own is.
        let rows: Vec<&str> = if field.kind == FieldKind::Lines {
            break_rows(&words, room.w, &mut |run| measure.measure(&font, run).width)
                .into_iter()
                .filter_map(|span| words.get(span))
                .map(|row| row.trim_end_matches(' '))
                .collect()
        } else {
            words.lines().collect()
        };
        for (index, text) in rows.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let y = top + line * index as f32;
            list.items.push(Paint::Text(Run {
                origin: Point::new(room.x, y),
                text: text.to_owned(),
                font,
                color: role.solid(),
                opacity: 1.0,
                grounds: Vec::new(),
                clip: clip.into(),
                underline: false,
                strike: false,
            }));
        }
    }
    list
}

/// The size most of the page's words are in, in pixels.
fn words_size(list: &DrawList) -> f32 {
    let mut sizes: Vec<f32> = list
        .items
        .iter()
        .filter_map(|paint| match paint {
            Paint::Text(run) => Some(run.font.size),
            _ => None,
        })
        .collect();
    sizes.sort_by(f32::total_cmp);
    sizes.get(sizes.len() / 2).copied().unwrap_or(13.0 * SCALE)
}

/// How far, in points, the most cut of the list's shadows runs past `picture` (in pixels) of the page
/// `view` (in pixels): none where every shadow is in it. A shadow is counted to two of its blur's
/// deviations, past which it is too faint to be seen to end, and only as far as a clip it is drawn in
/// cuts it inside the page (a box that scrolls); the page's own edge is where the picture cuts it.
fn shadow_cut(list: &DrawList, view: Rect, picture: Rect) -> Option<f32> {
    let mut most = 0.0_f32;
    for paint in &list.items {
        let Paint::Quad(quad) = paint else { continue };
        let Some(shadow) = quad.shadow else { continue };
        // As the drive blurs it (pencere_drive::shot): its deviation is half its blur.
        let seen = 2.0 * (shadow.blur * 0.5).max(0.5);
        let clip = quad.clip.rect;
        let inside = |cut: f32, edge: f32, toward: f32| (cut - edge) * toward > 0.5;
        let mut left = quad.rect.x + shadow.dx - seen;
        let mut top = quad.rect.y + shadow.dy - seen;
        let mut right = quad.rect.right() + shadow.dx + seen;
        let mut bottom = quad.rect.bottom() + shadow.dy + seen;
        if inside(clip.x, view.x, 1.0) {
            left = left.max(clip.x);
        }
        if inside(clip.y, view.y, 1.0) {
            top = top.max(clip.y);
        }
        if inside(clip.right(), view.right(), -1.0) {
            right = right.min(clip.right());
        }
        if inside(clip.bottom(), view.bottom(), -1.0) {
            bottom = bottom.min(clip.bottom());
        }
        for past in [
            picture.x - left,
            picture.y - top,
            right - picture.right(),
            bottom - picture.bottom(),
        ] {
            most = most.max(past);
        }
    }
    (most >= SCALE).then(|| (most / SCALE).ceil())
}

/// `points` in pixels.
fn pixels(points: f32) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pixels = (points * SCALE).round().max(0.0) as u32;
    pixels
}

fn px_i32(points: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation)]
    let pixels = (points * SCALE).round() as i32;
    pixels
}

/// The part `part` of the picture `png`.
fn cut(png: &[u8], part: IntRect) -> Result<Vec<u8>, String> {
    let whole = Pixmap::decode_png(png).map_err(|why| why.to_string())?;
    whole
        .clone_rect(part)
        .ok_or("the part is not in the picture".to_owned())?
        .encode_png()
        .map_err(|why| why.to_string())
}

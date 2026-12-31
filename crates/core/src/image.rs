//! Reads the images of a document, and the ones that open in a tab (docs/spec.md, sections 4.2 and 4.3).

use crate::Error;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use usvg::fontdb::{Database, Family, Query};
use usvg::roxmltree::{self, NodeId};

pub const MAX_BYTES: u64 = 20 * 1024 * 1024;

/// On the screen, each pixel takes 4 bytes in every frame, and a small file can have a lot of them.
pub const MAX_PIXELS: usize = 40_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Svg,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    pub kind: ImageKind,
    pub bytes: Vec<u8>,
}

/// Reads an image that `resolve` found.
pub(crate) fn load(real: &Path) -> Result<Image, Error> {
    // Checked before opening, because opening a pipe waits for someone to write to it.
    if !fs::symlink_metadata(real)?.is_file() {
        return Err(Error::NotAFile);
    }
    read(File::open(real)?)
}

/// Stops at the limit. What comes from another computer may have no end.
pub(crate) fn read(from: impl Read) -> Result<Image, Error> {
    let mut bytes = vec![];
    from.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(match may_be_image(&bytes) {
            true => Error::LargeImage,
            false => Error::Binary,
        });
    }
    check(bytes)
}

/// With only the start of a file. Any text may be an SVG.
fn may_be_image(start: &[u8]) -> bool {
    use imagesize::ImageType::{Gif, Jpeg, Png, Webp};
    match imagesize::image_type(start) {
        Ok(kind) => matches!(kind, Png | Jpeg | Gif | Webp),
        // The start may end in the middle of a character.
        Err(_) => std::str::from_utf8(start).map_or_else(|e| e.error_len().is_none(), |_| true),
    }
}

fn check(mut bytes: Vec<u8>) -> Result<Image, Error> {
    use imagesize::ImageType;
    let kind = match imagesize::image_type(&bytes) {
        Ok(ImageType::Png) => ImageKind::Png,
        Ok(ImageType::Jpeg) => ImageKind::Jpeg,
        Ok(ImageType::Gif) => ImageKind::Gif,
        Ok(ImageType::Webp) => ImageKind::Webp,
        Ok(_) => return Err(Error::Binary),
        Err(_) => {
            let bytes = clean_svg(&bytes).ok_or(Error::Binary)?;
            return Ok(Image {
                kind: ImageKind::Svg,
                bytes,
            });
        }
    };
    let pixels = pixels(&bytes).ok_or(Error::DamagedImage)?;
    let fits = |frames: usize| pixels.saturating_mul(frames) <= MAX_PIXELS;
    if !fits(1) {
        return Err(Error::LargeImage);
    }
    match kind {
        // A long recording shows only its start, as a still image.
        ImageKind::Gif => {
            let (frames, first) = gif_frames(&bytes).ok_or(Error::DamagedImage)?;
            if !fits(frames) {
                bytes.truncate(first);
                bytes.push(GIF_END);
            }
        }
        ImageKind::Webp if !fits(webp_frames(&bytes)) => {
            return Err(Error::LargeImage);
        }
        _ => {}
    }
    Ok(Image { kind, bytes })
}

fn pixels(bytes: &[u8]) -> Option<usize> {
    let size = imagesize::blob_size(bytes).ok()?;
    size.width.checked_mul(size.height)
}

const GIF_END: u8 = 0x3B;

/// How many frames a GIF has, and where the first one ends.
fn gif_frames(bytes: &[u8]) -> Option<(usize, usize)> {
    // The size of a table of colors, which the last bits say, if there is one.
    let colors = |flags: u8| match flags & 0x80 {
        0 => 0,
        _ => 3 << ((flags & 7) + 1),
    };
    let mut at = 13 + colors(*bytes.get(10)?);
    let (mut frames, mut first) = (0, 0);
    // One that is cut short shows the frames it has.
    while let Some(&block) = bytes.get(at) {
        at += match block {
            0x21 => 2,
            0x2C => match bytes.get(at + 9) {
                Some(&flags) => 11 + colors(flags),
                None => break,
            },
            _ => break,
        };
        while let Some(&size) = bytes.get(at) {
            at += 1 + usize::from(size);
            if size == 0 {
                break;
            }
        }
        if block == 0x2C {
            frames += 1;
            if frames == 1 {
                first = at.min(bytes.len());
            }
        }
    }
    (frames > 0).then_some((frames, first))
}

/// How many frames a WebP has. One that does not move has no block for them.
fn webp_frames(bytes: &[u8]) -> usize {
    let (mut at, mut frames) = (12, 0);
    while let Some([a, b, c, d, size @ ..]) = bytes.get(at..at + 8) {
        frames += usize::from([*a, *b, *c, *d] == *b"ANMF");
        let size = u32::from_le_bytes(size.try_into().unwrap()) as usize;
        at = at.saturating_add(8 + size + size % 2);
        if at > bytes.len() {
            break;
        }
    }
    frames.max(1)
}

/// An SVG can name other files, and GPUI would read them from anywhere on the disk. This writes it again
/// with only what is inside it, and its text as shapes.
fn clean_svg(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let run = || {
        if !is_modest(text) {
            return None;
        }
        let tree = usvg::Tree::from_str(text, &svg_options()).ok()?;
        let clean = tree.to_string(&usvg::WriteOptions::default());
        // GPUI reads this one, with less room than here.
        is_modest(&clean).then(|| clean.into_bytes())
    };
    // `usvg` calls itself for each level, and the rules of a `<style>` add levels that `is_modest` does
    // not see. Running out of room would end the app.
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(64 * 1024 * 1024);
        thread.spawn_scoped(scope, run).ok()?.join().ok()?
    })
}

fn svg_options() -> usvg::Options<'static> {
    static FONTS: LazyLock<Arc<Database>> = LazyLock::new(|| {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let inside = usvg::ImageHrefResolver::default_data_resolver();
    options.image_href_resolver.resolve_data = Box::new(move |mime, data, options| {
        // An SVG inside this one has no size here, and stays out: nothing checked what it has.
        pixels(&data).filter(|pixels| *pixels <= MAX_PIXELS)?;
        inside(mime, data, options)
    });
    let named = usvg::FontResolver::default_font_selector();
    options.font_resolver.select_font = Box::new(move |font, fonts| {
        // Only when there is text, because finding every font takes time.
        if fonts.is_empty() {
            *fonts = FONTS.clone();
        }
        // Without a font, the text would go away.
        named(font, fonts).or_else(|| {
            let families = &[Family::SansSerif];
            let any = fonts.query(&Query {
                families,
                ..Default::default()
            });
            any.or_else(|| fonts.faces().next().map(|face| face.id))
        })
    });
    options
}

/// How many elements may be inside each other, with the ones that a reference brings.
const MAX_LEVELS: usize = 64;

/// About how many bytes an SVG may take when each reference becomes a copy.
const MAX_WEIGHT: usize = 20_000_000;

/// What an element brings to the drawing, with everything inside it and everything it refers to.
#[derive(Clone, Copy, Default)]
struct Weight {
    bytes: usize,
    /// The bytes that say the points of its lines. A marker may show at each point.
    points: usize,
    levels: usize,
}

/// False for an SVG that would take too much memory or have too many levels. A few hundred bytes are
/// enough for that, when each element refers twice to the one before.
fn is_modest(text: &str) -> bool {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: 500_000,
        ..Default::default()
    };
    let Ok(svg) = roxmltree::Document::parse_with_options(text, options) else {
        return false;
    };
    let mut ids = Ids::new();
    for node in svg.descendants() {
        for id in node.attributes().filter(|a| a.name() == "id") {
            // Or a reference to it could look like one to another.
            if id.value().contains(ends_name) {
                return false;
            }
            ids.entry(id.value()).or_default().push(node);
        }
    }
    // shortcut: these are refused instead of finding which elements each rule reaches. Do that if a
    // common tool ever writes masks or markers this way.
    let mut linked = 0;
    for style in svg.descendants().filter(|n| n.tag_name().name() == "style") {
        let texts = style.descendants().filter_map(|n| n.text());
        for target in texts
            .flat_map(names)
            .filter_map(|name| ids.get(name))
            .flatten()
        {
            match target.tag_name().name() {
                "marker" | "mask" => return false,
                "linearGradient" | "radialGradient" => {}
                _ => linked += 1,
            }
        }
    }
    linked <= 100 && weigh(svg.root_element(), 0, &ids, &mut HashMap::new()).is_some()
}

type Node<'a> = roxmltree::Node<'a, 'a>;
/// Two elements may have the same one.
type Ids<'a> = HashMap<&'a str, Vec<Node<'a>>>;

fn ends_name(c: char) -> bool {
    c.is_whitespace() || matches!(c, '#' | '(' | ')' | '"' | '\'' | ';' | '{' | '}' | ',')
}

/// What comes after each `#`, up to the end of the name.
fn names(text: &str) -> impl Iterator<Item = &str> {
    let after = text.split('#').skip(1);
    after.filter_map(|rest| rest.split(ends_name).next())
}

/// `None` when it is too much, or when it refers to itself.
fn weigh<'a>(
    node: Node<'a>,
    level: usize,
    ids: &Ids<'a>,
    known: &mut HashMap<NodeId, Option<Weight>>,
) -> Option<Weight> {
    let fits = |w: &Weight| w.bytes <= MAX_WEIGHT && level + w.levels <= MAX_LEVELS;
    if let Some(known) = known.get(&node.id()) {
        return known.filter(fits);
    }
    if level > MAX_LEVELS {
        return None;
    }
    known.insert(node.id(), None);
    let letters = node.children().filter(Node::is_text);
    let letters = letters.filter_map(|n| n.text()).flat_map(str::chars);
    // The shape of a letter takes about this much, and so does an element with its colors.
    let mut all = Weight {
        bytes: 200 + 500 * letters.filter(|c| !c.is_whitespace()).count(),
        ..Default::default()
    };
    if matches!(
        node.tag_name().name(),
        "style" | "script" | "metadata" | "title" | "desc"
    ) {
        all.bytes = 0;
    }
    let mut add = |part: Weight, times: usize| {
        all.bytes = all.bytes.saturating_add(part.bytes.saturating_mul(times));
        all.points = all.points.saturating_add(part.points);
        all.levels = all.levels.max(part.levels + 1);
    };
    for child in node.children().filter(Node::is_element) {
        add(weigh(child, level + 1, ids, known)?, 1);
    }
    let mut markers = vec![];
    for attribute in node.attributes() {
        let (name, value) = (attribute.name(), attribute.value());
        let points = match name {
            "d" | "points" => value.len(),
            _ => 0,
        };
        let own = Weight {
            bytes: value.len(),
            points,
            levels: 0,
        };
        add(own, 1);
        if value.starts_with("data:") {
            continue;
        }
        for target in names(value).filter_map(|name| ids.get(name)).flatten() {
            let target_weight = weigh(*target, level + 1, ids, known)?;
            match target.tag_name().name() {
                "marker" => markers.push(target_weight),
                _ => add(target_weight, 1),
            }
        }
    }
    // The ones on a group are for every line inside it.
    let points = all.points;
    for marker in markers {
        all.bytes = all
            .bytes
            .saturating_add(marker.bytes.saturating_mul(points));
        all.levels = all.levels.max(marker.levels + 1);
    }
    known.insert(node.id(), Some(all));
    Some(all).filter(fits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="9" height="9""#;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR".to_vec();
        png.extend(width.to_be_bytes());
        png.extend(height.to_be_bytes());
        png.extend(b"\x08\x06\0\0\0");
        png
    }

    #[test]
    fn an_image_with_too_many_pixels_is_refused() {
        assert_eq!(check(png(5_000, 8_000)).unwrap().kind, ImageKind::Png);
        for (width, height) in [(5_000, 8_001), (u32::MAX, u32::MAX)] {
            assert_eq!(check(png(width, height)), Err(Error::LargeImage));
        }
        assert_eq!(check(b"BM not one of these".to_vec()), Err(Error::Binary));
        assert_eq!(check(b"text".to_vec()), Err(Error::Binary));
        assert_eq!(check(vec![]), Err(Error::Binary));
        // It starts as one, and has nothing to show.
        let empty = b"GIF89a\x01\0\x01\0\0\0\0\x3B";
        assert_eq!(check(empty.to_vec()), Err(Error::DamagedImage));
    }

    #[test]
    fn a_large_file_is_only_a_large_image_if_it_is_one() {
        let large = |start: &[u8], rest: u8| {
            let rest = std::io::repeat(rest).take(MAX_BYTES);
            super::read(start.chain(rest))
        };
        assert_eq!(large(&png(1, 1), 0), Err(Error::LargeImage));
        assert_eq!(large(b"<svg>", b' '), Err(Error::LargeImage));
        assert_eq!(large(b"PK\x03\x04", 0xFF), Err(Error::Binary));
        assert_eq!(large(b"BM", 0), Err(Error::Binary));
    }

    #[test]
    fn a_long_recording_keeps_only_its_first_frame() {
        // The size, one table of two colors, and frames of one pixel.
        let gif = |side: u16, frames: usize| {
            let mut gif = b"GIF89a".to_vec();
            gif.extend(side.to_le_bytes());
            gif.extend(side.to_le_bytes());
            gif.extend(b"\x80\0\0\0\0\0\xFF\xFF\xFF");
            let start = gif.len();
            for _ in 0..frames {
                gif.extend(b"\x21\xF9\x04\0\x0A\0\0\0");
                gif.extend(b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
            }
            let first = start + (gif.len() - start) / frames;
            gif.push(GIF_END);
            (gif, first)
        };
        let (short, _) = gif(1_000, 40);
        assert_eq!(check(short.clone()).unwrap().bytes, short);
        let (long, first) = gif(1_000, 41);
        let still = check(long.clone()).unwrap().bytes;
        assert_eq!(still[..first], long[..first]);
        assert_eq!(still.len(), first + 1);
        assert_eq!(gif_frames(&still), Some((1, first)));
        for cut in 0..long.len() {
            let _ = check(long[..cut].to_vec());
        }

        let webp = |frames: usize| {
            let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0A\0\0\0\x02\0\0\0".to_vec();
            webp.extend(b"\xE7\x03\0\xE7\x03\0");
            webp.extend(b"ANMF\x03\0\0\0abc\0".repeat(frames));
            webp
        };
        assert_eq!(check(webp(40)).unwrap().kind, ImageKind::Webp);
        assert_eq!(check(webp(41)), Err(Error::LargeImage));
    }

    #[test]
    fn an_svg_keeps_only_what_is_inside_it() {
        let dir = std::env::temp_dir().join(format!("readtree-svg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let secret = dir.join("secret.svg");
        let mark = r##"<rect width="9" height="9" fill="#123456"/>"##;
        fs::write(&secret, format!("<svg {SVG}>{mark}</svg>")).unwrap();
        let secret = secret.to_str().unwrap().replace('\\', "/");
        let clean = |body: &str| {
            let image = check(format!("{body}</svg>").into_bytes()).unwrap();
            assert_eq!(image.kind, ImageKind::Svg);
            String::from_utf8(image.bytes).unwrap()
        };
        let image = |address: &str| format!(r#"<image width="9" height="9" {address}/>"#);
        // The inner one, as an address with the file inside it.
        let inner = format!("<svg {SVG}>{}</svg>", image(&format!("href='{secret}'")));
        let inner: String = inner.bytes().map(|b| format!("%{b:02X}")).collect();
        let shape = r##"<path fill="#abcdef" d="M0 0h5v5z"/>"##;
        for bad in [
            format!("<svg {SVG}>{shape}{}", image(&format!("href='{secret}'"))),
            format!(
                "<svg {SVG}>{shape}{}",
                image(&format!("xlink:href='{secret}'"))
            ),
            format!(
                "<svg {SVG}>{shape}{}",
                image(&format!("href='file://{secret}'"))
            ),
            format!(
                "<svg {SVG}>{shape}{}",
                image("href='https://example.com/a.png'")
            ),
            format!("<!DOCTYPE svg [<!ENTITY f '{secret}'>]><svg {SVG}>{shape}")
                + &image("href='&f;'"),
            format!(
                "<svg {SVG}>{shape}{}",
                image(&format!("href='data:image/svg+xml,{inner}'"))
            ),
            format!(
                "<svg {SVG}><filter id='f'><feImage href='{secret}'/></filter>\
                 <g filter='url(#f)'>{shape}</g>{shape}"
            ),
            format!("<svg {SVG}>{shape}<use href='{secret}#x'/>"),
            format!("<svg {SVG}><style>@import url('{secret}');</style>{shape}"),
        ] {
            let clean = clean(&bad);
            assert!(clean.contains("#abcdef"), "{bad} lost its own shape");
            for word in ["secret", "123456", "example.com", "file:"] {
                assert!(!clean.contains(word), "{bad} became {clean}");
            }
        }
        // Without the cleaning, the file would be read: this test would find it.
        let open = format!("<svg {SVG}>{}</svg>", image(&format!("href='{secret}'")));
        let open = usvg::Tree::from_data(open.as_bytes(), &usvg::Options::default()).unwrap();
        let open = open.to_string(&usvg::WriteOptions::default());
        fs::remove_dir_all(&dir).unwrap();
        assert!(open.contains("data:image/svg+xml"));

        // An image inside it stays, but not one with too many pixels.
        let embedded = |png: Vec<u8>| {
            let png: String = png.iter().map(|b| format!("%{b:02X}")).collect();
            clean(&format!(
                "<svg {SVG}>{}",
                image(&format!("href='data:image/png,{png}'"))
            ))
        };
        assert!(embedded(png(9, 9)).contains("data:image/png"));
        assert!(!embedded(png(9_000, 9_000)).contains("data:image/png"));
    }

    /// Every one of these ended the app or took all the memory, before the limits.
    #[test]
    fn an_svg_that_grows_too_much_is_refused() {
        let svg = |body: &str| format!("<svg {SVG}>{body}<path id='p0' d='M0 0h5v5z'/></svg>");
        let deep = |n: usize| svg(&("<g>".repeat(n) + &"</g>".repeat(n)));
        // Each level refers to the one before.
        let levels = |n: usize, level: &dyn Fn(usize, usize) -> String| {
            svg(&(1..n).map(|n| level(n, n - 1)).collect::<String>())
        };
        let entities: String = (1..30)
            .map(|n| format!("<!ENTITY e{n} '&e{0};&e{0};&e{0};&e{0};'>", n - 1))
            .collect();
        let twice = |n, by| format!("<g id='p{n}'><use href='#p{by}'/><use href='#p{by}'/></g>");
        let line = "d='M0 0h5v5l1 1l1 1z'";
        let marker = |n, by| {
            let line = format!("<path marker-mid='url(#p{by})' {line}/>");
            format!("<marker id='p{n}'>{line}{line}</marker>")
        };
        let mask = |n, by| {
            let line = format!("<path style='mask:url(#p{by})' {line}/>");
            format!("<mask id='p{n}'>{line}{line}</mask>")
        };
        let rule = |n, by| {
            format!("<style>.c{n}{{fill:url(#p{by})}}</style>")
                + &format!("<pattern id='p{n}'><path class='c{n}' {line}/></pattern>")
        };
        let refused = [
            deep(100),
            deep(100_000),
            format!(
                "<!DOCTYPE svg [<!ENTITY e0 '<g/>'>{entities}]>{}",
                svg("&e29;")
            ),
            levels(40, &|n, by| {
                format!("<g id='p{n}'><use href='#p{by}'/></g>")
            }),
            levels(30, &twice),
            levels(20, &marker),
            levels(30, &mask),
            levels(200, &rule),
            svg("<g id='a'><use href='#a'/><use href='#a'/></g>"),
            svg("<g id='a;b'/><use href='#a;b'/>"),
            svg("<marker id='m'/><style>path{marker-mid:url(#m)}</style>"),
            svg(&format!("<text>{}</text>", "a".repeat(50_000))),
        ];
        // The threads that read images may have a small stack.
        let small = std::thread::Builder::new().stack_size(512 * 1024);
        let run = move || {
            for svg in refused {
                let start: String = svg.chars().take(300).collect();
                assert_eq!(check(svg.into_bytes()), Err(Error::Binary), "{start}");
            }
        };
        small.spawn(run).unwrap().join().unwrap();

        for good in [
            deep(40),
            levels(10, &twice),
            levels(3, &marker),
            levels(5, &mask),
            levels(10, &rule),
            svg("<linearGradient id='a'/><style>path{fill:url(#a)}</style><text>Text</text>"),
        ] {
            assert!(check(good.clone().into_bytes()).is_ok(), "{good}");
        }
    }
}

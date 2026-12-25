//! Finds the Markdown that GPUI Kit cannot show, before it reads it.
//!
//! GPUI Kit calls itself once for each level, so a small hostile file could use up the stack and end the
//! app with every project. This reads the text with the same parser, but never calls itself.

use markdown::mdast::Node;
use markdown::{Constructs, ParseOptions, to_mdast};
use std::panic::catch_unwind;

/// With a debug build on macOS, GPUI Kit ends the app at about 38 levels of quotes.
const MAX_DEPTH: usize = 24;

/// Of quotes and lists that start in the same line. The parser takes more than a minute with 30,000.
const MAX_MARKERS: usize = 100;

/// In bytes. The time to lay out a paragraph grows with the square of its length, and one of 900 KB takes
/// more than 14 seconds each time.
const MAX_PARAGRAPH: usize = 200_000;

/// Whether GPUI Kit could freeze or end the app with this Markdown.
pub fn is_too_complex(text: &str) -> bool {
    text.lines().any(|line| markers(line) > MAX_MARKERS) || depth_of(text, true) > MAX_DEPTH
}

/// More than the quotes and lists that `line` may be in.
fn markers(line: &str) -> usize {
    let start = line.trim_start_matches(|c: char| c.is_ascii_digit() || " \t>-+*.)".contains(c));
    let start = &line.as_bytes()[..line.len() - start.len()];
    let is_space = |at: usize| start.get(at).is_none_or(|byte| b" \t".contains(byte));
    let is_marker = |(at, byte): (usize, &u8)| match byte {
        b'>' => true,
        b'-' | b'+' | b'*' | b'.' | b')' => is_space(at + 1),
        _ => false,
    };
    start.iter().enumerate().filter(|&at| is_marker(at)).count()
}

/// `math` is as in GPUI Kit, which reads the text with it, and then what is between two `$` without it.
fn depth_of(text: &str, math: bool) -> usize {
    let read = || {
        let options = ParseOptions {
            constructs: Constructs {
                math_flow: math,
                math_text: math,
                ..Constructs::gfm()
            },
            ..ParseOptions::gfm()
        };
        to_mdast(text, &options)
    };
    // The parser has bugs that stop it, and GPUI Kit then shows the text as it is.
    let Ok(Ok(root)) = catch_unwind(read) else {
        return 0;
    };
    let mut deepest = 0;
    let mut nodes = vec![(root, 0)];
    // Each node leaves its parent first, because dropping a deep tree also uses up the stack.
    while let Some((mut node, depth)) = nodes.pop() {
        let inside = match &node {
            Node::Html(html) => html_depth(&html.value.to_ascii_lowercase()),
            Node::InlineMath(_) if math => {
                let place = node.position().map(|at| at.start.offset..at.end.offset);
                place.map_or(0, |place| depth_of(&text[place], false))
            }
            _ => 0,
        };
        // This does not return yet, or it would drop the rest of the tree.
        let inside = if is_long(&node) {
            MAX_DEPTH + 1
        } else {
            inside
        };
        deepest = deepest.max(depth + inside);
        let level = match node {
            Node::Root(_) => 0,
            // GPUI Kit calls itself twice for these.
            Node::Emphasis(_) | Node::Strong(_) | Node::Delete(_) => 2,
            _ => 1,
        };
        let children = node.children_mut().map(std::mem::take);
        nodes.extend(
            children
                .into_iter()
                .flatten()
                .map(|child| (child, depth + level)),
        );
    }
    deepest
}

fn is_long(node: &Node) -> bool {
    let place = node
        .position()
        .map_or(0, |at| at.end.offset - at.start.offset);
    let length = match node {
        // An image may be in the address.
        Node::Paragraph(text) => {
            let addresses = text.children.iter().map(|child| match child {
                Node::Image(image) => image.url.len(),
                _ => 0,
            });
            place - addresses.sum::<usize>().min(place)
        }
        Node::Heading(_) | Node::TableCell(_) => place,
        Node::Code(code) => code.value.lines().map(str::len).max().unwrap_or(0),
        Node::Html(html) => {
            let texts = html.value.split('<').filter_map(|tag| tag.split_once('>'));
            texts.map(|(_, text)| text.len()).max().unwrap_or(0)
        }
        _ => 0,
    };
    length > MAX_PARAGRAPH
}

/// How deep `html`, in lowercase, goes. Where a browser may read the tags in another way, this is as if none
/// of them closed, so it says more than the real depth, never less.
fn html_depth(html: &str) -> usize {
    let all = html.split('<').skip(1).map(|tag| levels(name(tag))).sum();
    // Most HTML is this short.
    if all <= MAX_DEPTH {
        return all;
    }
    depth_of_tags(html).unwrap_or(all)
}

/// `None` when a browser may read these tags in another way.
fn depth_of_tags(html: &str) -> Option<usize> {
    let mut open: Vec<&str> = Vec::new();
    let (mut now, mut most) = (0, 0);
    // Tags in a comment do not close the ones before it.
    let mut comment: Option<usize> = None;
    let mut rest = html;
    while let Some(at) = rest.find(['<', '-']) {
        rest = &rest[at..];
        if rest.starts_with("-->") {
            comment = None;
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            comment = comment.or(Some(open.len()));
            rest = after;
            continue;
        }
        let Some(tag) = rest.strip_prefix('<') else {
            rest = &rest[1..];
            continue;
        };
        rest = tag;
        let closes = tag.starts_with('/');
        let name = name(tag.trim_start_matches('/'));
        if name.is_empty() && !tag.starts_with(['/', '!', '?']) {
            continue;
        }
        let end = end_of_tag(tag)?;
        let tag = &tag[..end];
        let hides = tag.match_indices('<').any(|(at, _)| {
            tag[at + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
        });
        if hides {
            return None;
        }
        rest = &rest[end..];
        if name.is_empty() {
            continue;
        }
        // Drawings have other rules.
        if matches!(name, "svg" | "math") {
            return None;
        }
        let floor = comment.unwrap_or(0);
        let mut top = open.len();
        while top > floor && closed_by(open[top - 1], name, closes) {
            top -= 1;
        }
        if closes {
            if top > floor && open[top - 1] == name {
                top -= 1;
            } else {
                top = open.len();
            }
        }
        now -= open.drain(top..).map(levels).sum::<usize>();
        if !closes && levels(name) > 0 {
            open.push(name);
            now += levels(name);
            most = most.max(now);
        }
    }
    Some(most)
}

/// The name at the start of `tag`, or nothing when it is only text.
fn name(tag: &str) -> &str {
    if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return "";
    }
    let end = tag.find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'));
    &tag[..end.unwrap_or(tag.len())]
}

fn end_of_tag(tag: &str) -> Option<usize> {
    if tag.starts_with(['!', '?']) {
        return tag.find('>');
    }
    let mut quote = None;
    let mut value = false;
    for (at, c) in tag.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '>' => return Some(at),
            None if value && matches!(c, '"' | '\'') => quote = Some(c),
            None => {}
        }
        value = c == '=' || value && c.is_ascii_whitespace();
    }
    None
}

/// How many levels a tag adds.
fn levels(name: &str) -> usize {
    match name {
        "" | "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link"
        | "meta" | "source" | "track" | "wbr" => 0,
        // The body and the row may have no tag.
        "table" => 3,
        _ => 1,
    }
}

/// Whether `open` needs no tag of its own to close before `next`. An item with no such tag counts as open
/// until its list closes, because GPUI Kit may drop the tags of what is inside it.
fn closed_by(open: &str, next: &str, closes: bool) -> bool {
    match (open, closes) {
        ("li", true) => matches!(next, "ul" | "ol"),
        ("dt" | "dd", true) => next == "dl",
        ("p", false) => next == "p",
        ("p", true) => matches!(
            next,
            "div" | "li" | "ul" | "ol" | "td" | "th" | "tr" | "table" | "center" | "blockquote"
        ),
        ("td" | "th", false) => matches!(next, "td" | "th" | "tr"),
        ("td" | "th", true) => matches!(next, "tr" | "tbody" | "thead" | "table"),
        ("tr", false) => matches!(next, "tr" | "tbody"),
        ("tr", true) => matches!(next, "tbody" | "thead" | "table"),
        ("tbody" | "thead", false) => next == "tbody",
        ("tbody" | "thead", true) => next == "table",
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GPUI Kit reads the text in a thread this small on macOS.
    fn in_small_thread(check: impl FnOnce() + Send + 'static) {
        let thread = std::thread::Builder::new().stack_size(512 * 1024);
        thread.spawn(check).unwrap().join().unwrap();
    }

    #[test]
    fn deep_documents_are_too_complex() {
        for (start, limit) in [
            ("> ", 24),
            ("- ", 12),
            ("<div>", 24),
            ("<table><tr><td>", 4),
            ("<div><!--</div>-->", 24),
            ("<div><a title='</a></div>'>", 12),
            ("<p><b></p>", 12),
            ("<table><td>", 6),
            ("<p><svg><g><![CDATA[></g>]]>", 12),
        ] {
            in_small_thread(move || {
                assert!(!is_too_complex(&start.repeat(limit / 2)), "{start}");
                for times in [limit + 1, 100, 3_000] {
                    let text = start.repeat(times) + "x";
                    assert!(is_too_complex(&text), "{times} of {start}");
                }
            });
        }
        // Between two `$`, GPUI Kit reads the text a second time.
        let bold = "*a **b ".repeat(20) + &"c** d* ".repeat(20);
        assert!(is_too_complex(&bold));
        assert!(is_too_complex(&format!("$ {} $", bold.trim())));
        in_small_thread(|| {
            assert!(is_too_complex(
                &("*a **b ".repeat(2_000) + &"c** d* ".repeat(2_000))
            ))
        });
    }

    #[test]
    fn long_text_is_too_complex_and_a_long_document_is_not() {
        let long = "word ".repeat(50_000);
        for start in ["", "# ", "```\n", "<p>", "|a|\n|-|\n|"] {
            assert!(is_too_complex(&format!("{start}{long}")), "{start}");
        }
        for text in [
            "word\n\n".repeat(50_000),
            format!("```\n{}```\n", "word\n".repeat(50_000)),
            format!("|a|b|\n|-|-|\n{}", "|**a**|*b*|\n".repeat(20_000)),
            format!("![](data:image/png;base64,{})", "A".repeat(300_000)),
        ] {
            assert!(!is_too_complex(&text), "{}", &text[..20]);
        }
    }

    #[test]
    fn common_documents_are_not_too_complex() {
        let row = "<tr>\n<td align=\"center\"><a href=\"https://example.com\"><img src=\"a.png\" \
                   width=\"100px;\"/><br /><sub><b>Name</b></sub></a></td>\n</tr>\n";
        let rule = "-".repeat(500);
        for text in [
            format!("<table>\n{}</table>\n", row.repeat(200)),
            format!("<!-- <table>\n{}</table> -->\n", row.repeat(200)),
            format!("<ul>\n{}</ul>\n", "<li>a <code>b</code></li>\n".repeat(200)),
            format!("<p>{}", "a<br>\n".repeat(200)),
            format!("```\n{}\n```\n", "Vec<Option<String>>\n".repeat(200)),
            format!("a\n\n{rule}\n\n+{rule}+\n\n    - deep: yaml\n"),
            "- [`a_b`](https://example.com/_a*b) **bold** _it_\n".repeat(500),
            (0..5).map(|n| "    ".repeat(n) + "- a\n").collect(),
        ] {
            assert!(!is_too_complex(&text), "{}", &text[..40]);
        }
    }
}

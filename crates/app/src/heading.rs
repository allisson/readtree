//! Finds the headings of a document, and the one that a link such as `#section` names, with the rule of
//! GitHub (docs/spec.md, D3 and N5).

use std::collections::HashMap;

pub struct Heading {
    /// In the source.
    pub start: usize,
    /// What it shows.
    pub text: String,
    /// What a link to it names.
    pub section: String,
}

/// Where `section` starts in the source of a document.
pub fn find(source: &str, section: &str) -> Option<usize> {
    let wanted = name(section);
    let mut named = None;
    let mut heading = None;
    walk(source, |start, text, found| {
        heading = found
            .filter(|found| found.section == wanted && !wanted.is_empty())
            .map(|found| found.start);
        if named.is_none() && has_name(text, section) {
            named = Some(start);
        }
        heading.is_none()
    });
    heading.or(named)
}

/// Without the YAML at the start, whose last line would make a heading of the one above.
pub fn all(source: &str) -> Vec<Heading> {
    let mut size = 0;
    let mut lines = source.split_inclusive('\n').map(|line| {
        size += line.len();
        (line.trim_end() == "---").then_some(size)
    });
    let starts = lines.next().flatten().is_some();
    let yaml = lines.flatten().next().filter(|_| starts).unwrap_or(0);
    let mut all = vec![];
    walk(source, |_, _, found| {
        all.extend(found.filter(|found| found.start >= yaml && !found.text.is_empty()));
        true
    });
    all
}

/// Gives each line out of a block of code, with the heading that ends in it, until `see` returns false.
///
/// shortcut: headings inside lists and quotes are not found. Look for them if a real document needs it.
fn walk(source: &str, mut see: impl FnMut(usize, &str, Option<Heading>) -> bool) {
    let mut repeated = HashMap::new();
    let mut fence = None;
    // The line before, if it may be the text of a heading with a line of `=` or `-` under it.
    let mut above: Option<(usize, &str)> = None;
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let text = line.trim();
        let mark = ["```", "~~~"].into_iter().find(|m| text.starts_with(m));
        if fence.is_some() || mark.is_some() {
            fence = match fence {
                Some(open) if mark == Some(open) => None,
                Some(open) => Some(open),
                None => mark,
            };
            above = None;
            continue;
        }
        let title = text.trim_start_matches('#');
        let is_line = |c| !text.is_empty() && text.trim_end_matches(c).is_empty();
        let found = match above.take() {
            _ if (1..=6).contains(&(text.len() - title.len()))
                && title.starts_with(char::is_whitespace) =>
            {
                Some((start, title.trim().trim_end_matches('#')))
            }
            Some(above) if is_line('=') || is_line('-') => Some(above),
            _ => html_heading(text).map(|title| (start, title)),
        };
        if found.is_none() && !text.is_empty() {
            above = Some((start, text));
        }
        let found = found.map(|(start, title)| {
            let text = shown(title);
            let title = name(&text);
            let times = repeated.entry(title.clone()).or_insert(0);
            let section = match *times {
                0 => title,
                n => format!("{title}-{n}"),
            };
            *times += 1;
            let text = text.trim().to_string();
            Heading {
                start,
                text,
                section,
            }
        });
        if !see(start, text, found) {
            return;
        }
    }
}

/// The text of `<h2 align="center">Text</h2>`, in one line.
fn html_heading(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("<h").or(line.strip_prefix("<H"))?;
    let rest = rest.strip_prefix(|c| ('1'..='6').contains(&c))?;
    rest.starts_with(['>', ' '])
        .then(|| rest.split_once('>'))?
        .map(|(_, text)| text)
}

/// Something such as `<a name="section">`.
fn has_name(line: &str, section: &str) -> bool {
    let is = |attribute: &str| {
        let mut values = line
            .match_indices(attribute)
            .map(|(at, a)| &line[at + a.len()..]);
        values.any(|value| {
            let mut parts = value.splitn(3, ['"', '\'']);
            parts.next() == Some("") && parts.next() == Some(section)
        })
    };
    !section.is_empty() && line.contains('<') && (is("id=") || is("name="))
}

/// What a heading shows, without tags, the address of links and the name of characters such as `&amp;`.
/// The signs that stay are not in a name.
fn shown(title: &str) -> String {
    let (mut out, mut rest, mut code) = (String::new(), title, false);
    while let Some(at) = rest.find(['`', '*', '<', '&', ']']) {
        out += &rest[..at];
        rest = &rest[at..];
        let end = match rest.as_bytes() {
            [b'`', ..] => {
                code = !code;
                None
            }
            _ if code => None,
            [b'<', b'/' | b'!' | b'a'..=b'z' | b'A'..=b'Z', ..] => rest.find('>'),
            [b'&', ..] => {
                let name = |c: char| c.is_alphanumeric() || c == '#';
                rest.find(';').filter(|end| rest[1..*end].chars().all(name))
            }
            [b']', b'(', ..] => rest.find(')'),
            [b']', b'[', ..] => rest[1..].find(']').map(|end| end + 1),
            _ => None,
        };
        match rest.as_bytes()[0] {
            b'`' => {}
            b'*' if !code => {}
            // Of a link, whose text is already there.
            b']' if end.is_some() => {
                if let Some(start) = out.rfind('[') {
                    out.remove(start);
                }
            }
            _ if end.is_some() => {}
            sign => out.push(sign.into()),
        }
        rest = &rest[end.unwrap_or(0) + 1..];
    }
    out + rest
}

/// GitHub also keeps some marks that do not show. They go away from the two sides here.
fn name(title: &str) -> String {
    let title = title.trim().to_lowercase();
    let kept = title
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c));
    kept.map(|c| if c == ' ' { '-' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_heading_that_github_would() {
        let source = "\
---
title: Page
---
# Getting *Started*

```sh
# Setup
```

## Setup
## [Setup](https://example.com/setup) ##
### `Vec<T>` & more &amp; snake_case
Two words
=========
Last line
---
## \u{1F680} Launch
## \u{2699}\u{FE0F} Options
## Instala\u{e7}\u{e3}o
<h2 align=\"center\">In <b>HTML</b></h2>
<a name=\"Old-Name\"></a>
#hashtag
####### Seven
";
        let line = |section: &str| {
            let at = find(source, section)?;
            source[at..].lines().next()
        };
        for (section, found) in [
            ("getting-started", "# Getting *Started*"),
            ("setup", "## Setup"),
            ("setup-1", "## [Setup](https://example.com/setup) ##"),
            (
                "vect--more--snake_case",
                "### `Vec<T>` & more &amp; snake_case",
            ),
            ("two-words", "Two words"),
            ("last-line", "Last line"),
            ("-launch", "## \u{1F680} Launch"),
            ("\u{FE0F}-options", "## \u{2699}\u{FE0F} Options"),
            ("instala\u{e7}\u{e3}o", "## Instala\u{e7}\u{e3}o"),
            ("Setup", "## Setup"),
            ("in-html", "<h2 align=\"center\">In <b>HTML</b></h2>"),
            ("Old-Name", "<a name=\"Old-Name\"></a>"),
        ] {
            assert_eq!(line(section), Some(found), "{section}");
        }
        for nothing in ["setup-2", "hashtag", "seven", "old", ""] {
            assert_eq!(line(nothing), None, "{nothing}");
        }
        // Text cut in any place.
        for (at, _) in source.char_indices() {
            find(&source[at..], "setup-9");
            find(&source[..at], "setup-9");
        }
    }
}

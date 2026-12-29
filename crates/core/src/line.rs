//! A line after the name of a file, as compilers write it (docs/spec.md, N1).

/// Where to go in a file. Both start at zero, and the column is in characters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub line: u32,
    pub column: u32,
}

/// Splits `name:line` or `name:line:column`. A name can also end like that, so look for the whole text first.
pub fn split_line(text: &str) -> Option<(&str, Line)> {
    let (rest, last) = split_number(text)?;
    let (name, line, column) = match split_number(rest) {
        Some((name, line)) => (name, line, last),
        None => (rest, last, 0),
    };
    Some((name, Line { line, column }))
}

/// The number becomes the one that starts at zero.
fn split_number(text: &str) -> Option<(&str, u32)> {
    let (rest, number) = text.rsplit_once(':')?;
    let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    // One that does not fit is after the end of any file.
    digits.then(|| (rest, number.parse().unwrap_or(u32::MAX).saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_comes_after_the_name() {
        let split = |text| split_line(text).map(|(name, at)| (name, at.line, at.column));
        assert_eq!(split("src/a.rs:42"), Some(("src/a.rs", 41, 0)));
        assert_eq!(split("src/a.rs:42:7"), Some(("src/a.rs", 41, 6)));
        assert_eq!(split(r"C:\a.rs:3"), Some((r"C:\a.rs", 2, 0)));
        assert_eq!(split(":0"), Some(("", 0, 0)));
        assert_eq!(split("a:1:2:3"), Some(("a:1", 1, 2)));
        assert_eq!(split("a:99999999999"), Some(("a", u32::MAX - 1, 0)));
        for name in ["a.rs", "a:", "a:b", "a:-1", "a:+1", "a:1:", ""] {
            assert_eq!(split(name), None, "{name}");
        }
    }
}

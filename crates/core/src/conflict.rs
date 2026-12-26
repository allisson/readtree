//! The lines that Git writes in a file in conflict.

/// The lines, from zero, that separate the versions of each conflict in `text`.
///
/// The ones in the middle only count between a start and an end, because seven `=` alone are also the
/// underline of a heading in Markdown.
///
/// shortcut: only marks of seven characters, the size that Git uses. Read `conflict-marker-size` of
/// `.gitattributes` if someone has a project that sets it.
pub fn conflict_lines(text: &str) -> Vec<usize> {
    let mut found = vec![];
    // Most files have none, and this is much faster than going through the lines.
    if !text.contains("<<<<<<<") {
        return found;
    }
    // The marks since the last start. The versions are not separated yet while `middle` is false.
    let (mut open, mut middle) = (vec![], false);
    for (row, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let is = |mark: &str| {
            let rest = line.strip_prefix(mark);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        if is("<<<<<<<") {
            (open, middle) = (vec![row], false);
        } else if open.is_empty() {
            continue;
        } else if is("|||||||") && !middle && open.len() == 1 {
            open.push(row);
        } else if is("=======") && !middle {
            open.push(row);
            middle = true;
        } else if is(">>>>>>>") && middle {
            open.push(row);
            found.append(&mut open);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_lines_of_each_conflict() {
        let one = "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> other\nd\n";
        assert_eq!(conflict_lines(one), [1, 3, 5]);
        assert_eq!(conflict_lines(&one.replace('\n', "\r\n")), [1, 3, 5]);
        assert_eq!(conflict_lines(&one.repeat(2)), [1, 3, 5, 8, 10, 12]);
        // With the common version, as in the `diff3` style.
        let three = "<<<<<<< HEAD\na\n||||||| 1234567\nb\n=======\nc\n>>>>>>> other";
        assert_eq!(conflict_lines(three), [0, 2, 4, 6]);
        // A heading of Markdown before, between and after.
        let heading = "Title\n=======\n";
        let text = format!("{heading}{one}{heading}{one}");
        assert_eq!(conflict_lines(&text), [3, 5, 7, 12, 14, 16]);
        for none in [
            "",
            heading,
            "<<<<<<< HEAD\na\n",
            "<<<<<<< HEAD\na\n>>>>>>> other\n",
            "=======\n>>>>>>> other\n",
            "x <<<<<<< HEAD\n=======\n>>>>>>> other\n",
            "<<<<<<<< HEAD\n=======\n>>>>>>> other\n",
        ] {
            assert!(conflict_lines(none).is_empty(), "{none}");
        }
    }
}

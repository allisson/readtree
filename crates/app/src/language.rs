//! The language of a file, from its name (docs/spec.md, C2).

/// The name the editor uses for the colors. `text` means no colors.
pub fn of(file: &str) -> &'static str {
    let file = file.to_lowercase();
    match file.as_str() {
        ".bashrc" | ".bash_profile" | ".profile" | ".zshrc" => return "bash",
        "cargo.lock" | "poetry.lock" | "uv.lock" => return "toml",
        "gemfile" | "rakefile" => return "ruby",
        _ => {}
    }
    match file.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "py" | "pyi" => "python",
        "rs" => "rust",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "cpp",
        "cs" => "csharp",
        "php" => "php",
        "rb" | "rake" | "gemspec" => "ruby",
        "html" | "htm" => "html",
        "css" => "css",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "bash",
        "json" | "jsonc" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::of;
    use gpui_kit::component::{
        Rope,
        highlighter::{HighlightTheme, SyntaxHighlighter},
    };

    #[test]
    fn knows_a_file_by_its_name() {
        assert_eq!(of("Main.RS"), "rust");
        assert_eq!(of("a.test.ts"), "typescript");
        assert_eq!(of("Gemfile"), "ruby");
        for plain in ["LICENSE", "rs", ".gitignore", "notes.txt", ""] {
            assert_eq!(of(plain), "text", "{plain}");
        }
    }

    /// Every language in the list of the spec. A grammar missing in `Cargo.toml` shows as plain text.
    #[test]
    fn every_language_has_colors() {
        for (file, code) in [
            ("a.js", "const a = 'b'; // c\n"),
            ("a.jsx", "const a = <p id=\"b\">c</p>;\n"),
            ("a.ts", "const a: string = 'b'; // c\n"),
            ("a.tsx", "const a: string = <p id=\"b\">c</p>;\n"),
            ("a.py", "def a():\n    return 'b'  # c\n"),
            ("a.rs", "fn a() -> &'static str { \"b\" } // c\n"),
            ("a.go", "package a\n\nfunc b() string { return \"c\" }\n"),
            ("A.java", "class A { String b = \"c\"; } // d\n"),
            ("a.c", "int a(void) { return 1; } // b\n"),
            ("a.cpp", "class A { int b = 1; }; // c\n"),
            ("a.cs", "class A { string b = \"c\"; } // d\n"),
            ("a.php", "<?php function a() { return 'b'; } // c\n"),
            ("a.rb", "def a\n  'b' # c\nend\n"),
            ("a.html", "<p id=\"a\">b</p> <!-- c -->\n"),
            ("a.css", "a { color: red; } /* b */\n"),
            ("a.sql", "SELECT a FROM b WHERE c = 'd'; -- e\n"),
            ("a.sh", "if true; then echo 'a'; fi # b\n"),
            ("a.json", "{\"a\": [1, \"b\", true]}\n"),
            ("a.yaml", "a: 'b' # c\n"),
            ("a.toml", "a = 'b' # c\n"),
            ("a.md", "# A\n\n**b** [c](d) `e`\n"),
        ] {
            let mut highlighter = SyntaxHighlighter::new(of(file));
            highlighter.update(None, &Rope::from(code), None);
            for theme in [
                HighlightTheme::default_light(),
                HighlightTheme::default_dark(),
            ] {
                let mut colors = Vec::new();
                for (_, style) in highlighter.styles(&(0..code.len()), &*theme) {
                    if style.color.is_some() && !colors.contains(&style.color) {
                        colors.push(style.color);
                    }
                }
                assert!(colors.len() >= 2, "{file}: {colors:?}");
            }
        }
    }
}

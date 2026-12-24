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

    #[test]
    fn knows_a_file_by_its_name() {
        assert_eq!(of("Main.RS"), "rust");
        assert_eq!(of("a.test.ts"), "typescript");
        assert_eq!(of("Gemfile"), "ruby");
        for plain in ["LICENSE", "rs", ".gitignore", "notes.txt", ""] {
            assert_eq!(of(plain), "text", "{plain}");
        }
    }
}

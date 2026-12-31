//! The functions, types and headings of a file (docs/spec.md, N5). It reads names, and not what they mean.

use crate::{heading, text};
use gpui_kit::component::highlighter::LanguageRegistry;
use readtree_core::Line;
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};
use tree_sitter::{
    ParseOptions, Parser, Query, QueryCursor, QueryCursorOptions, StreamingIterator as _,
};

/// The file is not trusted, and one made for it could take much longer.
const TIME: Duration = Duration::from_secs(2);

pub struct Symbol {
    pub name: String,
    /// What it is, in the language of the interface.
    pub kind: text::Text,
    pub line: Line,
    /// The section of a document that a link would name.
    pub section: Option<String>,
}

/// In the order of the file. `None` when the app does not know the symbols of the language, or reading them takes
/// too long. Outside the interface thread.
pub fn of(language: &str, source: &str) -> Option<Vec<Symbol>> {
    if language == "markdown" {
        return Some(headings(source));
    }
    let until = Instant::now() + TIME;
    let query = query(language)?;
    let grammar = LanguageRegistry::singleton().language(language)?.language?;
    let query = Query::new(&grammar, &query).ok()?;
    let is_late = || match Instant::now() > until {
        true => ControlFlow::Break(()),
        false => ControlFlow::Continue(()),
    };

    let mut parser = Parser::new();
    parser.set_language(&grammar).ok()?;
    let mut progress = |_: &_| is_late();
    let options = ParseOptions::new().progress_callback(&mut progress);
    let mut read = |at: usize, _| source.as_bytes().get(at..).unwrap_or_default();
    let tree = parser.parse_with_options(&mut read, None, Some(options))?;

    let mut cursor = QueryCursor::new();
    let mut progress = |_: &_| is_late();
    let options = QueryCursorOptions::new().progress_callback(&mut progress);
    let mut matches =
        cursor.matches_with_options(&query, tree.root_node(), source.as_bytes(), options);
    let mut found = vec![];
    while let Some(found_one) = matches.next() {
        for capture in found_one.captures() {
            let kind = match query.capture_names()[capture.index as usize] {
                "function" => text::symbol_function,
                "type" => text::symbol_type,
                "module" => text::symbol_module,
                _ => text::symbol_macro,
            };
            found.push((capture.node.byte_range(), kind));
        }
    }
    drop(matches);
    if Instant::now() > until {
        return None;
    }
    found.sort_by_key(|(at, _)| at.start);
    let mut seen = HashSet::new();
    found.retain(|(at, _)| seen.insert(at.start));
    let mut lines = Lines::new(source);
    let symbol = |(at, kind): (std::ops::Range<usize>, text::Text)| {
        let name = source.get(at.clone())?;
        // A name may have spaces and more than one line, such as the one of an operator.
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        (!name.is_empty()).then(|| Symbol {
            name,
            kind,
            line: lines.at(at.start),
            section: None,
        })
    };
    Some(found.into_iter().filter_map(symbol).collect())
}

fn headings(source: &str) -> Vec<Symbol> {
    let mut lines = Lines::new(source);
    let symbol = |heading: heading::Heading| Symbol {
        name: heading.text,
        kind: text::symbol_heading,
        line: lines.at(heading.start),
        section: Some(heading.section),
    };
    heading::all(source).into_iter().map(symbol).collect()
}

/// Finds the line of places that come in order, without reading the text from the start for each one.
struct Lines<'a> {
    source: &'a str,
    line: u32,
    start: usize,
}

impl<'a> Lines<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            line: 0,
            start: 0,
        }
    }

    fn at(&mut self, at: usize) -> Line {
        while let Some(end) = self.source[self.start..at].find('\n') {
            self.line += 1;
            self.start += end + 1;
        }
        Line {
            line: self.line,
            column: self.source[self.start..at].chars().count() as u32,
        }
    }
}

/// What to look for in the tree of the grammar that gives the colors.
fn query(language: &str) -> Option<String> {
    const C: &str = "
        (function_declarator declarator: (identifier) @function)
        (struct_specifier name: (type_identifier) @type body: (_))
        (union_specifier name: (type_identifier) @type body: (_))
        (enum_specifier name: (type_identifier) @type body: (_))
        (type_definition declarator: (type_identifier) @type)
        (preproc_function_def name: (identifier) @macro)";
    const JAVASCRIPT: &str = "
        (function_declaration name: (identifier) @function)
        (generator_function_declaration name: (identifier) @function)
        (method_definition name: (_) @function)
        (variable_declarator
            name: (identifier) @function
            value: [(arrow_function) (function_expression)])
        (class_declaration name: (_) @type)";
    let query = match language {
        "rust" => {
            "
            (function_item name: (_) @function)
            (function_signature_item name: (_) @function)
            (struct_item name: (_) @type)
            (enum_item name: (_) @type)
            (union_item name: (_) @type)
            (trait_item name: (_) @type)
            (type_item name: (_) @type)
            (mod_item name: (_) @module)
            (macro_definition name: (_) @macro)"
        }
        "python" => {
            "
            (function_definition name: (_) @function)
            (class_definition name: (_) @type)"
        }
        "go" => {
            "
            (function_declaration name: (_) @function)
            (method_declaration name: (_) @function)
            (type_spec name: (_) @type)
            (type_alias name: (_) @type)"
        }
        "java" => {
            "
            (method_declaration name: (_) @function)
            (constructor_declaration name: (_) @function)
            (class_declaration name: (_) @type)
            (interface_declaration name: (_) @type)
            (enum_declaration name: (_) @type)
            (record_declaration name: (_) @type)
            (annotation_type_declaration name: (_) @type)"
        }
        "csharp" => {
            "
            (method_declaration name: (_) @function)
            (constructor_declaration name: (_) @function)
            (local_function_statement name: (_) @function)
            (class_declaration name: (_) @type)
            (struct_declaration name: (_) @type)
            (interface_declaration name: (_) @type)
            (enum_declaration name: (_) @type)
            (record_declaration name: (_) @type)
            (delegate_declaration name: (_) @type)
            (namespace_declaration name: (_) @module)
            (file_scoped_namespace_declaration name: (_) @module)"
        }
        "php" => {
            "
            (function_definition name: (_) @function)
            (method_declaration name: (_) @function)
            (class_declaration name: (_) @type)
            (interface_declaration name: (_) @type)
            (trait_declaration name: (_) @type)
            (enum_declaration name: (_) @type)
            (namespace_definition name: (_) @module)"
        }
        "ruby" => {
            "
            (method name: (_) @function)
            (singleton_method name: (_) @function)
            (class name: (_) @type)
            (module name: (_) @module)"
        }
        "c" => C,
        "cpp" => {
            return Some(format!(
                "{C}
                (function_declarator declarator: (field_identifier) @function)
                (function_declarator declarator: (qualified_identifier) @function)
                (function_declarator declarator: (destructor_name) @function)
                (function_declarator declarator: (operator_name) @function)
                (class_specifier name: (type_identifier) @type body: (_))
                (alias_declaration name: (_) @type)
                (concept_definition name: (_) @type)
                (namespace_definition name: (_) @module)"
            ));
        }
        "javascript" => {
            return Some(format!(
                "{JAVASCRIPT}
                (field_definition
                    property: (_) @function
                    value: [(arrow_function) (function_expression)])"
            ));
        }
        "typescript" | "tsx" => {
            return Some(format!(
                "{JAVASCRIPT}
                (public_field_definition
                    name: (_) @function
                    value: [(arrow_function) (function_expression)])
                (function_signature name: (_) @function)
                (method_signature name: (_) @function)
                (abstract_method_signature name: (_) @function)
                (abstract_class_declaration name: (_) @type)
                (interface_declaration name: (_) @type)
                (type_alias_declaration name: (_) @type)
                (enum_declaration name: (_) @type)
                (internal_module name: (_) @module)
                (module name: (_) @module)"
            ));
        }
        _ => return None,
    };
    Some(query.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(language: &str, source: &str) -> Vec<String> {
        let symbols = of(language, source).unwrap_or_else(|| panic!("{language}"));
        symbols.into_iter().map(|symbol| symbol.name).collect()
    }

    /// Every language that has symbols. A grammar that changes the name of a node fails here.
    #[test]
    fn finds_the_symbols_of_each_language() {
        for (language, source, expected) in [
            (
                "rust",
                "mod a { struct B; enum C {} }\ntrait D { fn e(); }\nimpl D for B { fn e() {} }\nmacro_rules! f { () => {} }\ntype G = u8;",
                "a B C D e e f G",
            ),
            (
                "python",
                "class A:\n    def b(self):\n        def c(): pass\nasync def d(): pass\n",
                "A b c d",
            ),
            (
                "go",
                "package a\ntype B struct{}\ntype C = B\nfunc (b B) D() {}\nfunc E() {}\n",
                "B C D E",
            ),
            (
                "java",
                "class A { A() {} void b() {} enum C {} }\ninterface D {}\nrecord E() {}\n@interface F {}",
                "A A b C D E F",
            ),
            (
                "csharp",
                "namespace A.B { class C { C() {} void D() { void E() {} } } struct F {} enum G {} interface H {} record I(); delegate void J(); }",
                "A.B C C D E F G H I J",
            ),
            (
                "php",
                "<?php\nnamespace A;\nfunction b() {}\nclass C { function d() {} }\ninterface E {}\ntrait F {}\nenum G {}\n",
                "A b C d E F G",
            ),
            (
                "ruby",
                "module A\n  class B\n    def c; end\n    def self.d; end\n  end\nend\n",
                "A B c d",
            ),
            (
                "c",
                "#define A(x) x\nstruct B { int c; };\ntypedef int D;\nenum E { F };\nint *g(void) { struct B b; return 0; }\nint h(void);\n",
                "A B D E g h",
            ),
            (
                "cpp",
                "namespace a { class B { B(); ~B(); void c() {} }; }\nvoid a::B::d() {}\nusing E = int;\ntemplate <class T> T f(T t) { return t; }",
                "a B B ~B c a::B::d E f",
            ),
            (
                "javascript",
                "function a() {}\nclass B { c() {} d = () => {} }\nconst e = () => {}, f = 1;\nfunction* g() {}\n",
                "a B c d e g",
            ),
            (
                "typescript",
                "function a(): void {}\nabstract class B { abstract c(): void; d() {} }\nclass E {}\ninterface F { g(): void }\ntype H = string;\nenum I { J }\nnamespace K {}\nconst l = async (): Promise<void> => {};\n",
                "a B c d E F g H I K l",
            ),
            (
                "tsx",
                "export default function A() { return <p>b</p>; }\nconst C = () => <A />;\n",
                "A C",
            ),
            (
                "markdown",
                "---\ntitle: No\n---\n# *One* `two<T>`\n\ntext\n\n## [Three](a.md)\n```\n# No\n```\nFour\n====\n",
                "One two<T>|Three|Four",
            ),
        ] {
            let separator = if language == "markdown" { "|" } else { " " };
            assert_eq!(
                names(language, source).join(separator),
                expected,
                "{language}"
            );
        }
        for without in ["text", "json", "css"] {
            assert!(of(without, "{}").is_none(), "{without}");
        }
    }

    #[test]
    fn says_where_each_one_is() {
        let symbols = of(
            "rust",
            "// \u{e7}\r\n\r\n/* \u{e7} */ fn a() {}\r\nfn b() {}",
        )
        .unwrap();
        let places: Vec<_> = symbols
            .iter()
            .map(|s| (s.line.line, s.line.column))
            .collect();
        assert_eq!(places, [(2, 11), (3, 3)]);
        // The second heading with the same text has the section that a link to it would name.
        let symbols = of("markdown", "# A b\n# A b\n").unwrap();
        let sections: Vec<_> = symbols.iter().map(|s| s.section.as_deref()).collect();
        assert_eq!(sections, [Some("a-b"), Some("a-b-1")]);
    }

    /// Text that is not finished, or was made to be slow, ends in time.
    #[test]
    fn hostile_text_ends() {
        let start = Instant::now();
        of("rust", &"fn a() { (".repeat(200_000));
        of("typescript", &"class A { b() { <".repeat(200_000));
        assert!(start.elapsed() < 4 * TIME, "{:?}", start.elapsed());
    }
}

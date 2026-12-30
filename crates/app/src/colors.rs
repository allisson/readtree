//! The colors of the app. The ones of GPUI Kit, without the text that is hard to read (docs/spec.md,
//! section 7).

use gpui::App;
use gpui_kit::component::{Theme, ThemeRegistry};

const THEMES: &str = include_str!("colors.json");
const NAMES: [&str; 2] = ["Readtree Light", "Readtree Dark"];

pub fn install(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(THEMES)
        .expect("the test reads it");
    let [light, dark] = NAMES.map(|n| registry.themes()[n].clone());
    Theme::update(cx, |theme| {
        (theme.light_theme, theme.dark_theme) = (light, dark);
        // The ring of GPUI Kit is half transparent, and the panels cut it. This leaves a solid line.
        theme.focus_ring = false;
        // GPUI Kit makes the other color of a selected row almost transparent.
        theme.list.active_highlight = false;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{changes, icons, look, window};
    use gpui::{Hsla, Rgba, rgb};
    use gpui_kit::component::highlighter::HighlightTheme;
    use readtree_core::ChangeKind;

    /// From 1 to 21, as WCAG defines it.
    fn contrast(text: Hsla, background: Hsla) -> f32 {
        let light = |color: Hsla| {
            let Rgba { r, g, b, .. } = color.into();
            let [r, g, b] = [r, g, b].map(|c| match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (text, background) = (light(background.blend(text)), light(background));
        text.max(background) / text.min(background)
    }

    fn themes() -> [Theme; 2] {
        let mut registry = ThemeRegistry::default();
        registry.load_themes_from_str(THEMES).unwrap();
        NAMES.map(|name| {
            let mut theme = Theme::default();
            theme.apply_config(&registry.themes()[name]);
            theme
        })
    }

    #[test]
    fn every_text_is_readable() {
        let mut low = vec![];
        for theme in themes() {
            let page = theme.background;
            let on_page = |color: Hsla| page.blend(color);
            let mut check = |name: String, min: f32, text: Hsla, behind: &[(&str, Hsla)]| {
                for (place, background) in behind {
                    let is = contrast(text, *background);
                    if is < min {
                        low.push(format!("{:?}: {name} on {place}: {is:.2}", theme.mode));
                    }
                }
            };
            // GPUI Kit paints the changes with these.
            let (added, removed) = (theme.success, theme.danger);
            let [line_in, line_out] = [added, removed].map(|c| on_page(c.opacity(0.12)));
            // The signs say which lines are new to who does not see the colors.
            check("+".into(), 4.5, added, &[("added line", line_in)]);
            check("−".into(), 4.5, removed, &[("removed line", line_out)]);
            let code: &HighlightTheme = &theme.highlight_theme;
            // How the editor paints what it finds.
            let gray = Hsla {
                s: 0.1,
                ..theme.selection
            };
            let code_places = [
                ("page", page),
                ("editor", code.style.editor_background.unwrap()),
                ("current line", code.style.editor_active_line.unwrap()),
                ("code block", theme.muted),
                ("added line", line_in),
                ("removed line", line_out),
                ("added word", line_in.blend(added.opacity(0.3))),
                ("removed word", line_out.blend(removed.opacity(0.3))),
                ("conflict", on_page(theme.warning.opacity(0.25))),
                ("selection", on_page(theme.selection)),
                ("found text", on_page(gray)),
                ("current found text", on_page(gray).blend(theme.selection)),
            ];
            let mut syntax = 0;
            for color in (0..100).filter_map(|ix| code.style.syntax.style_for_index(ix)?.color) {
                check(format!("code {color:?}"), 4.5, color, &code_places);
                syntax += 1;
            }
            assert!(syntax > 20, "{syntax}");
            let plain = code.style.editor_foreground.unwrap();
            check("code".into(), 4.5, plain, &code_places);
            // Next to the line, so never on a word.
            let mut beside = code_places.to_vec();
            beside.retain(|(place, _)| !place.ends_with("word"));
            check("line number".into(), 4.5, theme.muted_foreground, &beside);

            let rows = [
                ("page", page),
                ("row under the mouse", on_page(theme.list_hover)),
                ("selected row", theme.accent),
                ("menu", theme.popover),
                ("bar", on_page(theme.tab_bar)),
                ("ground", theme.sidebar),
                (
                    "row of the ground under the mouse",
                    theme.sidebar.blend(theme.list_hover),
                ),
            ];
            let found = [("found text", on_page(theme.warning.opacity(0.4)))];
            check("text".into(), 4.5, theme.foreground, &rows);
            check("text".into(), 4.5, theme.foreground, &found);
            // The reading view finds in links and in code too, which has another background.
            let in_code = theme.muted.blend(gray);
            let found = [
                ("found text", on_page(gray)),
                ("found text in code", in_code),
            ];
            check("link".into(), 4.5, theme.link, &found);
            // The first row of a table.
            check("weak text".into(), 4.5, theme.muted_foreground, &found);
            for color in (0..100).filter_map(|ix| code.style.syntax.style_for_index(ix)?.color) {
                check(format!("code {color:?}"), 4.5, color, &found);
            }
            // The current one has the color of the text.
            let current = in_code.blend(theme.selection);
            let current = [("current found text in code", current)];
            check("text".into(), 4.5, theme.foreground, &current);
            check("weak text".into(), 4.5, theme.muted_foreground, &rows);
            check("tab".into(), 4.5, theme.tab_foreground, &rows);
            check("link".into(), 4.5, theme.link, &rows);
            for kind in [
                ChangeKind::Modified,
                ChangeKind::Renamed,
                ChangeKind::Type,
                ChangeKind::Added,
                ChangeKind::Untracked,
                ChangeKind::Deleted,
                ChangeKind::Conflict,
                ChangeKind::NotCompared,
            ] {
                check(
                    format!("{kind:?}"),
                    4.5,
                    changes::color(kind, &theme),
                    &rows[..3],
                );
            }
            for kind in [ChangeKind::Modified, ChangeKind::Added, ChangeKind::Deleted] {
                let color = changes::color(kind, &theme);
                let tint = |(place, behind): (&'static str, Hsla)| {
                    (place, behind.blend(color.opacity(changes::TINT)))
                };
                check(
                    format!("{kind:?} letter"),
                    4.5,
                    color,
                    &[rows[2], rows[5]].map(tint),
                );
            }
            let branch = [("branch", theme.sidebar_accent)];
            check("branch".into(), 4.5, theme.blue, &branch);
            // Not a text, so WCAG asks for less. The name next to it says the same.
            for file in ["a.rs", "a.md", "a.toml", "a.png", "a"] {
                check(
                    format!("icon of {file}"),
                    3.,
                    icons::of(file, &theme).1,
                    &rows,
                );
            }
            let primary = [("button", theme.primary)];
            check("primary".into(), 4.5, theme.primary_foreground, &primary);
            let tiles = window::COLORS.map(|color| ("project", rgb(color).into()));
            check("letter".into(), 4.5, gpui::white(), &tiles);
            // Not a text, so WCAG asks for less.
            let around = [("page", page), ("button that is on", theme.muted)];
            check("on".into(), 3., look::on_border(&theme), &around);
            check("focus".into(), 3., theme.ring, &rows);
            check(
                "focus".into(),
                3.,
                theme.ring,
                &[("button", theme.secondary)],
            );
        }
        assert!(low.is_empty(), "{}", low.join("\n"));
    }
}

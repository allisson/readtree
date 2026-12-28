//! The icons of the files, and the ones that GPUI Kit does not bring by itself.

use crate::language;
use gpui::{AssetSource, Hsla, Pixels, Result, SharedString, prelude::*, svg};
pub use gpui_kit::assets::IconName;
use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::component::{Icon, Theme};
use std::borrow::Cow;

icon_assets!(
    More,
    [
        AArrowDown,
        AArrowUp,
        FileCode,
        FileCog,
        FileImage,
        GitBranch,
        GitCompare,
        Keyboard,
        Lock,
        SlidersHorizontal,
        CaseSensitive,
        Regex,
        Layers,
        BookOpen,
        Palette
    ]
);

/// The mark of the app, as in `assets/icon.svg`, in two parts because each one has only one color.
const MARK: [(&str, &str); 2] = [
    ("mark/branches.svg", include_str!("mark-branches.svg")),
    ("mark/bars.svg", include_str!("mark-bars.svg")),
];

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, mark)) = MARK.iter().find(|(name, _)| *name == path) {
            return Ok(Some(mark.as_bytes().into()));
        }
        match More.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = Assets.list(path)?;
        all.extend(More.list(path)?);
        Ok(all)
    }
}

/// The type of a file, from its name. Its color only helps the shape.
pub fn of(file: &str, theme: &Theme) -> (IconName, Hsla) {
    let name = file.to_lowercase();
    let is = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
    match language::of(file) {
        "markdown" => (IconName::FileText, theme.blue),
        "json" | "yaml" | "toml" => (IconName::FileCog, theme.muted_foreground),
        "text" if is(&[".txt"]) => (IconName::FileText, theme.muted_foreground),
        "text" if is(&[".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".ico"]) => {
            (IconName::FileImage, theme.muted_foreground)
        }
        "text" => (IconName::File, theme.muted_foreground),
        _ => (IconName::FileCode, theme.yellow),
    }
}

pub fn file(name: &str, theme: &Theme) -> Icon {
    let (icon, color) = of(name, theme);
    Icon::new(icon).size_4().flex_none().text_color(color)
}

/// The mark of the app without its square.
pub fn mark(size: Pixels) -> impl IntoElement {
    let part = |ix: usize, color| {
        let part = svg().path(MARK[ix].0).text_color(color);
        part.absolute().top_0().left_0().size(size)
    };
    let mark = gpui::div().relative().flex_none().size(size);
    mark.child(part(0, gpui::rgb(0xa9bcff)))
        .child(part(1, gpui::rgb(0xffffff)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_every_icon_it_names() {
        let names = [
            IconName::AArrowDown,
            IconName::AArrowUp,
            IconName::BookOpen,
            IconName::CaseSensitive,
            IconName::GitCompare,
            IconName::Keyboard,
            IconName::Layers,
            IconName::Palette,
            IconName::Regex,
            IconName::SlidersHorizontal,
            IconName::File,
            IconName::FileCode,
            IconName::FileCog,
            IconName::FileImage,
            IconName::FileText,
            IconName::GitBranch,
            IconName::Lock,
        ];
        let paths = names.map(|name| name.path().to_string());
        for path in paths.iter().map(|p| &**p).chain(MARK.map(|(p, _)| p)) {
            assert!(Icons.load(path).unwrap().is_some(), "{path}");
        }
    }
}

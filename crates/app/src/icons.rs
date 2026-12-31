//! The icons of the files, and the ones that GPUI Kit does not bring by itself.

use crate::language;
use gpui::{AssetSource, Hsla, Pixels, Result, SharedString, prelude::*};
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
        FileClock,
        GitCommitHorizontal,
        Keyboard,
        Lock,
        Pencil,
        CircleDot,
        SlidersHorizontal,
        CaseSensitive,
        Regex,
        Space,
        Layers,
        BookOpen,
        Palette
    ]
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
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

/// The mark of the app, as in `assets/icon.svg`, without its square. Made of boxes, because a picture of
/// this size takes 40 MB.
pub fn mark(size: Pixels) -> impl IntoElement {
    // The places are the ones of the file, where the mark goes from 212 to 812.
    let at = move |length: f32| size * (length / 600.);
    let part = move |[left, top, width, height]: [f32; 4]| {
        let part = gpui::div()
            .absolute()
            .left(at(left - 212.))
            .top(at(top - 212.));
        part.w(at(width)).h(at(height))
    };
    // Each one starts and ends behind a bar. A corner is never larger than half of its box.
    let branches = [[260., 318., 164., 226.], [440., 550., 164., 226.]].map(|place| {
        let branch = part(place).border_color(gpui::rgb(0xa9bcff));
        branch
            .border_l(at(64.))
            .border_b(at(64.))
            .rounded_bl(at(78.))
    });
    let bars = [
        [232., 232., 360., 96.],
        [412., 464., 300., 96.],
        [572., 696., 220., 96.],
    ]
    .map(|place| part(place).bg(gpui::rgb(0xffffff)).rounded(at(48.)));
    let mark = gpui::div().relative().flex_none().size(size);
    mark.children(branches).children(bars)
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
            IconName::Pencil,
            IconName::CircleDot,
        ];
        let paths = names.map(|name| name.path().to_string());
        for path in paths.iter().map(|p| &**p) {
            assert!(Icons.load(path).unwrap().is_some(), "{path}");
        }
    }
}

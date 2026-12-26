//! The changes of one file (docs/spec.md, G5), in a tab.

use crate::{language, project, settings, text};
use gpui::prelude::*;
use gpui::{App, BackgroundExecutor, Context, Entity, FocusHandle, Focusable as _, Role, div};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::diff::{Diff, DiffFile, DiffHunkSeparator, DiffMode, DiffState};
use gpui_kit::component::v_flex;
use readtree_core::{Core, Error, Group, NotText, ProjectId, RelPath, Settings};
use std::sync::Arc;

/// The mode that Git gives to a submodule.
const SUBMODULE: u32 = 0o160000;

/// Two versions of a file, ready to show.
pub struct Compared {
    file: DiffFile,
    old_mode: Option<u32>,
    new_mode: Option<u32>,
    not_text: Option<NotText>,
    /// It does not wrap, like a file with such a line.
    long_line: bool,
}

/// Outside the interface thread.
pub async fn compare(
    core: Arc<Core>,
    id: ProjectId,
    group: Group,
    path: RelPath,
    large: bool,
    background: &BackgroundExecutor,
) -> Result<Compared, Error> {
    let work = async move {
        let diff = core.diff(id, group, &path, large)?;
        let files = DiffFile::parse(&diff.patch).map_err(|e| Error::Other(e.to_string()))?;
        let file = files.into_iter().next().ok_or(Error::NotFound)?;
        let language = match diff.patch.len() <= project::MAX_COLORED_BYTES {
            true => language::of(&path.name()),
            false => "text",
        };
        Ok(Compared {
            file: file.with_language(language),
            old_mode: diff.old_mode,
            new_mode: diff.new_mode,
            not_text: diff.not_text,
            long_line: project::has_long_line(&diff.patch),
        })
    };
    background.spawn(work).await
}

pub struct DiffView {
    state: Entity<DiffState>,
    now: Compared,
    /// What the person chose in this tab. Without a choice, it follows the settings.
    split: Option<bool>,
}

impl DiffView {
    pub fn new(now: Compared, settings: &Settings, cx: &mut App) -> Self {
        let state = cx.new(|cx| DiffState::new([now.file.clone()], cx));
        let split = None;
        let diff = Self { state, now, split };
        diff.use_settings(settings, cx);
        diff
    }

    /// The same text stays at the top. Other lines around the changes fold what the person unfolded.
    pub fn use_settings(&self, settings: &Settings, cx: &mut App) {
        let mode = match self.split.unwrap_or(settings.side_by_side) {
            true => DiffMode::Split,
            false => DiffMode::Unified,
        };
        self.state.update(cx, |state, cx| {
            state.set_mode(mode, cx);
            state.set_context_lines(settings.diff_lines, cx);
        });
    }

    /// The page stays where it is if no line is different.
    pub fn show(&mut self, now: Compared, cx: &mut App) {
        if !self.now.file.source_lines().eq(now.file.source_lines()) {
            let file = now.file.clone();
            self.state
                .update(cx, |state, cx| state.set_files([file], cx));
        }
        self.now = now;
    }

    /// `None` when no line changed, because then nothing here takes the keyboard.
    pub fn focus_handle(&self, cx: &App) -> Option<FocusHandle> {
        self.has_lines().then(|| self.state.focus_handle(cx))
    }

    pub fn has_lines(&self) -> bool {
        self.now.file.additions() + self.now.file.deletions() > 0
    }

    /// The file is still there, and can open.
    pub fn has_file(&self) -> bool {
        self.now.new_mode.is_some_and(|mode| mode != SUBMODULE)
    }

    pub fn is_split(&self, cx: &App) -> bool {
        self.state.read(cx).mode() == DiffMode::Split
    }

    pub fn set_split(&mut self, split: bool, settings: &Settings, cx: &mut App) {
        self.split = Some(split);
        self.use_settings(settings, cx);
    }

    /// After the last change comes the first one.
    pub fn go_to_change(&self, forward: bool, cx: &mut App) {
        self.state.update(cx, |state, cx| match forward {
            true => state.next_change(cx),
            false => state.previous_change(cx),
        });
    }

    pub fn summary(&self) -> String {
        text::changed_lines(self.now.file.additions(), self.now.file.deletions())
    }

    pub fn view<T>(&self, name: &str, settings: &Settings, cx: &Context<T>) -> gpui::Div {
        let modes = self.now.old_mode.zip(self.now.new_mode);
        let mode = modes.filter(|(old, new)| old != new).map(|(old, new)| {
            let text = text::mode_changed(old, new);
            // The driver of the tests does not see the alert.
            div()
                .id("mode")
                .test_support()
                .role(Role::Group)
                .aria_label(text.clone())
                .child(project::banner(Alert::info("alert", text), cx))
        });
        let lines = match &self.now.not_text {
            Some(not_text) => {
                let (title, text) = (text::not_text_title(name), text::not_text(not_text));
                // The driver of the tests sees only an element with a role.
                div()
                    .id("not-text")
                    .test_support()
                    .role(Role::Group)
                    .aria_label(text.clone())
                    .size_full()
                    .child(project::message(title, text, cx))
                    .into_any_element()
            }
            None if self.has_lines() => Diff::new(&self.state)
                // The tab and the bar already have the name.
                .header_visible(false)
                .hunk_separator(DiffHunkSeparator::LineInfo)
                .line_number(settings.line_numbers)
                .soft_wrap(settings.wrap_lines && !self.now.long_line)
                .font_features(settings::font_features(settings))
                .border_0()
                .into_any_element(),
            None => project::message(text::NO_CHANGED_LINES, text::NO_CHANGED_LINES_HINT, cx)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .children(mode)
            .when(settings.wrap_lines && self.now.long_line, |diff| {
                diff.child(project::banner(
                    Alert::info("not-wrapped", text::NOT_WRAPPED),
                    cx,
                ))
            })
            .child(div().flex_1().min_h_0().child(lines))
    }
}

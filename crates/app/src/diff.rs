//! The changes of one file (docs/spec.md, G5), in a tab.

use crate::{find, language, project, settings, text};
use gpui::prelude::*;
use gpui::{App, BackgroundExecutor, Context, Entity, FocusHandle, Focusable as _, Role, div, px};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::Button;
use gpui_kit::component::diff::{
    Diff, DiffFile, DiffGutterMarker, DiffHunkSeparator, DiffLinePosition, DiffMode, DiffSide,
    DiffSpanHighlight, DiffState,
};
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use readtree_core::{CommitId, Core, Error, NotText, ProjectId, RelPath, Settings, Versions};
use std::sync::Arc;

/// The mode that Git gives to a submodule.
const SUBMODULE: u32 = 0o160000;

/// Two versions of a file, ready to show.
pub struct Compared {
    file: DiffFile,
    old_mode: Option<u32>,
    new_mode: Option<u32>,
    not_text: Option<NotText>,
    from: Option<RelPath>,
    commit: Option<CommitId>,
    /// It was compared this way.
    ignores_spaces: bool,
    only_spaces: bool,
    /// It does not wrap, like a file with such a line.
    long_line: bool,
    /// How many lines come before the first change.
    unchanged: usize,
    lines: Arc<DiffText>,
}

/// Every line of the changes, to find something in them. An unchanged one is there once.
#[derive(PartialEq)]
pub struct DiffText {
    pub text: String,
    /// Where each line starts in `text`.
    lines: Vec<(DiffLinePosition, usize)>,
    /// The lines far from the changes are not here.
    pub is_part: bool,
}

impl DiffText {
    fn new(file: &DiffFile, is_part: bool) -> Self {
        let (mut text, mut lines) = (String::new(), vec![]);
        for (at, line) in file.source_lines() {
            lines.push((at, text.len()));
            text.push_str(line);
            text.push('\n');
        }
        Self {
            text,
            lines,
            is_part,
        }
    }

    /// The line with the byte `at` of the text, and where it starts.
    pub fn line_at(&self, at: usize) -> Option<(&DiffLinePosition, usize)> {
        let after = self.lines.partition_point(|(_, start)| *start <= at);
        let (line, start) = self.lines.get(after.checked_sub(1)?)?;
        Some((line, *start))
    }

    pub fn start_of(&self, line: &DiffLinePosition) -> Option<usize> {
        let found = self.lines.iter().find(|(at, _)| at == line);
        found.map(|(_, start)| *start)
    }
}

/// The line at the top of the page.
pub fn top_line(state: &DiffState) -> Option<DiffLinePosition> {
    let top = state.top_visible_line(DiffSide::Modified);
    top.or_else(|| state.top_visible_line(DiffSide::Original))
}

impl Compared {
    /// The line at the top of the page before it scrolls.
    fn first_line(&self, around: Option<usize>) -> usize {
        let hidden = around.map_or(0, |lines| self.unchanged.saturating_sub(lines));
        let first = self.file.source_lines().nth(hidden);
        first.map_or(1, |(at, _)| at.line())
    }

    /// The same line, or the last one before it when it is not here anymore.
    fn near(&self, line: &DiffLinePosition) -> Option<DiffLinePosition> {
        let lines = self.file.source_lines().map(|(at, _)| at);
        let same_side = lines.filter(|at| at.side() == line.side());
        same_side.take_while(|at| at.line() <= line.line()).last()
    }
}

/// Outside the interface thread. The file comes with its old name, if it had another one.
pub async fn compare(
    core: Arc<Core>,
    id: ProjectId,
    versions: Versions,
    (path, from): (RelPath, Option<RelPath>),
    large: bool,
    ignore_spaces: bool,
    background: &BackgroundExecutor,
) -> Result<Compared, Error> {
    let work = async move {
        let diff = core.diff(id, versions, &path, from.as_ref(), large, ignore_spaces)?;
        let files = DiffFile::parse(&diff.patch).map_err(|e| Error::Other(e.to_string()))?;
        let file = files.into_iter().next().ok_or(Error::NotFound)?;
        let language = match diff.patch.len() <= project::MAX_COLORED_BYTES {
            true => language::of(&path.name()),
            false => "text",
        };
        let lines = diff
            .patch
            .lines()
            .skip_while(|line| !line.starts_with("@@"));
        Ok(Compared {
            unchanged: lines.skip(1).take_while(|l| l.starts_with(' ')).count(),
            lines: Arc::new(DiffText::new(&file, diff.is_part)),
            file: file.with_language(language),
            old_mode: diff.old_mode,
            new_mode: diff.new_mode,
            not_text: diff.not_text,
            from: diff.from,
            commit: diff.commit,
            ignores_spaces: ignore_spaces,
            only_spaces: diff.only_spaces,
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

    /// The page stays at the same line number, like the one of a file that changes.
    ///
    /// shortcut: if a line is different, GPUI Kit folds what the person unfolded and forgets the selected
    /// text. Keep them when it lets the app read which lines are unfolded.
    pub fn show(&mut self, now: Compared, cx: &mut App) {
        if !self.now.file.source_lines().eq(now.file.source_lines()) {
            let top = self.top(cx);
            self.state.update(cx, |state, cx| {
                let around = state.context_lines();
                let scrolled = top.filter(|top| top.line() > self.now.first_line(around));
                state.set_files([now.file.clone()], cx);
                if let Some(line) = scrolled.and_then(|top| now.near(&top)) {
                    // Going to a line that is folded would unfold it, so this goes there with none folded.
                    state.set_context_lines(None, cx);
                    state.scroll_to_line(line, cx);
                    state.set_context_lines(around, cx);
                }
            });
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

    pub fn ignores_spaces(&self) -> bool {
        self.now.ignores_spaces
    }

    /// The file is still there, and can open.
    pub fn has_file(&self) -> bool {
        self.now.new_mode.is_some_and(|mode| mode != SUBMODULE)
    }

    /// The commit that has the version to open, which may be the last one of a deleted file.
    pub fn commit(&self) -> Option<CommitId> {
        self.now.commit
    }

    pub fn is_split(&self, cx: &App) -> bool {
        self.state.read(cx).mode() == DiffMode::Split
    }

    pub fn set_split(&mut self, split: bool, settings: &Settings, cx: &mut App) {
        self.split = Some(split);
        self.use_settings(settings, cx);
    }

    /// The line at the top of the page.
    pub fn top(&self, cx: &App) -> Option<DiffLinePosition> {
        top_line(self.state.read(cx))
    }

    pub fn go_back(&self, top: DiffLinePosition, cx: &mut App) {
        // Going to a line that is folded would unfold it.
        if self.top(cx).as_ref() != Some(&top) {
            self.state
                .update(cx, |state, cx| state.scroll_to_line(top, cx));
        }
    }

    /// After the last change comes the first one.
    pub fn go_to_change(&self, forward: bool, cx: &mut App) {
        self.state.update(cx, |state, cx| match forward {
            true => state.next_change(cx),
            false => state.previous_change(cx),
        });
    }

    /// Where to find something. `None` without lines.
    pub fn find_place(&self) -> Option<find::Place> {
        let place = || find::Place::Diff(self.state.clone(), self.now.lines.clone());
        self.has_lines().then(place)
    }

    pub fn summary(&self) -> String {
        text::changed_lines(self.now.file.additions(), self.now.file.deletions())
    }

    /// The same as `summary`, to see at once. Only the drawing, because the footer has the words.
    pub fn amount(&self, cx: &App) -> impl IntoElement {
        const PARTS: usize = 6;
        let (added, removed) = (self.now.file.additions(), self.now.file.deletions());
        let theme = cx.theme();
        let part = (added * PARTS).div_ceil((added + removed).max(1));
        // One part at least for each side that has something.
        let part = part.min(PARTS - usize::from(removed > 0));
        let blocks = (0..PARTS).map(|ix| {
            let color = if ix < part { theme.green } else { theme.red };
            div().w(px(7.)).h(px(12.)).rounded(px(2.)).bg(color)
        });
        h_flex()
            .gap_2()
            .text_size(px(12.5))
            .font_semibold()
            .font_family(theme.mono_font_family.clone())
            .child(div().text_color(theme.green).child(format!("+{added}")))
            .child(div().text_color(theme.red).child(format!("−{removed}")))
            .child(h_flex().gap(px(2.)).children(blocks))
    }

    /// `found` is what find in file marks. `show_spaces` compares the spaces again.
    pub fn view<T>(
        &self,
        name: &str,
        settings: &Settings,
        found: Vec<DiffSpanHighlight>,
        show_spaces: Button,
        cx: &Context<T>,
    ) -> gpui::Div {
        let modes = self.now.old_mode.zip(self.now.new_mode);
        let modes = modes.filter(|(old, new)| old != new);
        let notices = [
            ("from", self.now.from.as_ref().map(text::renamed)),
            ("mode", modes.map(|(old, new)| text::mode_changed(old, new))),
        ];
        let notices = notices.into_iter().filter_map(|(id, text)| {
            let text = text?;
            // The driver of the tests does not see the alert.
            let notice = div()
                .id(id)
                .test_support()
                .role(Role::Group)
                .aria_label(text.clone());
            Some(notice.child(project::banner(Alert::info("alert", text), cx)))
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
                // An empty lane, to separate the numbers from the text. Side by side has no room for it.
                .when(!self.is_split(cx), |diff| {
                    let first = self.now.file.source_lines().next();
                    let lane = first.map(|(at, _)| DiffGutterMarker::new("lane", at));
                    diff.gutter_markers(lane)
                        .render_gutter_marker(|_, _, _| div())
                })
                // The tab and the bar already have the name.
                .header_visible(false)
                .span_highlights(found)
                .hunk_separator(DiffHunkSeparator::LineInfo)
                .line_number(settings.line_numbers)
                .soft_wrap(settings.wrap_lines && !self.now.long_line)
                .font_features(settings::font_features(settings))
                .border_0()
                .into_any_element(),
            None if self.now.only_spaces => {
                project::message(text::only_spaces(), text::only_spaces_hint(), cx)
                    .child(show_spaces.label(text::show_spaces()))
                    .into_any_element()
            }
            None => project::message(text::no_changed_lines(), text::no_changed_lines_hint(), cx)
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .children(notices)
            .when(settings.wrap_lines && self.now.long_line, |diff| {
                diff.child(project::banner(
                    Alert::info("not-wrapped", text::not_wrapped()),
                    cx,
                ))
            })
            .child(div().flex_1().min_h_0().child(lines))
    }
}

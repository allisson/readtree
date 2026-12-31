//! Who wrote each line of the file on the screen, next to the lines, and the commit of the line with the cursor
//! (docs/spec.md, section 4.8).

use crate::look::{hash_button, text_button, text_button_if};
use crate::project::{Place, ProjectView};
use crate::text;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, ContentMask, Context, Entity, Pixels, Role, ScrollEvent, Task,
    Window, canvas, div, point, px, size,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex};
use readtree_core::{
    Blame, BlamedCommit, Commit, CommitId, Core, Error, Line, ProjectId, RelPath, Versions,
};
use std::sync::{Arc, Weak};

const WIDTH: Pixels = px(220.);

/// What the core answers. `None` when Git does not have the file as the screen shows it.
type Read = Result<Option<Arc<Blame>>, Error>;

/// Of one tab, while the person wants to see it.
pub struct LineCommits {
    /// Dropping it stops the core.
    wanted: Arc<()>,
    read: Option<Read>,
    pub reading: Task<()>,
    /// The file or the repository may have changed since the app started to read.
    pub is_old: bool,
}

impl LineCommits {
    pub fn new() -> Self {
        Self {
            wanted: Arc::new(()),
            read: None,
            reading: Task::ready(()),
            is_old: true,
        }
    }

    /// What to read now, if something may have changed.
    pub fn next(&mut self) -> Option<Next> {
        std::mem::take(&mut self.is_old).then(|| Next {
            last: self.read.clone().and_then(Result::ok).flatten(),
            wanted: Arc::downgrade(&self.wanted),
        })
    }

    pub fn set(&mut self, read: Read) {
        self.read = Some(read);
    }

    /// Only when it has the same lines as the text on the screen, which may be newer.
    fn shown(&self, state: &EditorState) -> Option<&Arc<Blame>> {
        let text = state.text();
        // The editor has one more after the last end of line.
        let last = text.lines_len().saturating_sub(1);
        let lines = last + usize::from(text.line_start_offset(last) < text.len());
        let blame = self.read.as_ref()?.as_ref().ok()?.as_ref()?;
        (blame.lines() == lines).then_some(blame)
    }

    /// The commits next to the lines. It must come after the editor, which says where each line is.
    pub fn column(&self, state: &Entity<EditorState>, cx: &App) -> impl IntoElement + use<> {
        let blame = self.shown(state.read(cx)).cloned();
        let wheel = {
            let state = state.clone();
            move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                let by = event.delta.pixel_delta(window.line_height()).y;
                state.update(cx, |state, cx| {
                    state.scroll_by_y_f64(f32::from(by).into(), cx)
                });
            }
        };
        let state = state.clone();
        let commits = canvas(
            move |bounds, window, cx| {
                let mut all = match blame {
                    Some(blame) => labels(&blame, &state, cx),
                    None => vec![],
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (label, top, height) in &mut all {
                        let space = size(bounds.size.width, *height).map(AvailableSpace::Definite);
                        label.prepaint_as_root(point(bounds.left(), *top), space, window, cx);
                    }
                });
                all
            },
            |bounds, all, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (mut label, ..) in all {
                        label.paint(window, cx);
                    }
                });
            },
        );
        div()
            .id("line-commits")
            .flex_none()
            .w(WIDTH)
            .h_full()
            .on_scroll(wheel)
            .child(commits.size_full())
    }

    /// The commit of the line with the cursor, from the keyboard too.
    pub fn bar(&self, state: &EditorState, cx: &Context<ProjectView>) -> impl IntoElement {
        let line = state.cursor_position().line as usize;
        let blame = self.shown(state);
        // The empty line at the end goes with the one before.
        let run = blame.and_then(|blame| blame.run_at(line).or(blame.runs.last()));
        let blamed = blame.zip(run).map(|(blame, run)| blame.commit_of(run));
        let (what, who) = match (&self.read, blamed) {
            (_, Some(Some(BlamedCommit { commit, .. }))) => (
                commit.subject.clone(),
                Some((format!("{} · {} ·", commit.author, day(commit)), commit.id)),
            ),
            (_, Some(None)) => (text::not_committed().into(), None),
            (Some(Err(e)), _) => (text::error(e), None),
            _ if !self.reading.is_ready() => (text::finding_commits().into(), None),
            (Some(Ok(Some(blame))), _) if blame.runs.is_empty() => (text::no_lines().into(), None),
            _ => (text::no_line_commits().into(), None),
        };
        let notice = blame.filter(|blame| blame.misses_ignored());
        let notice = notice.map(|_| text::ignored_unread());
        let said = who.as_ref().map(|(who, hash)| format!("{who} {hash}"));
        let parts = [Some(&*what), said.as_deref(), notice];
        let label = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let open = blamed.flatten().and_then(|blamed| {
            let (path, from) = blamed.file.clone()?;
            let versions = Versions::Commit(blamed.commit.id);
            let open = cx.listener(move |this, _, window, cx| {
                this.open_diff(path.clone(), from.clone(), versions, true, window, cx)
            });
            Some(text_button("view-commit", text::view_commit(), cx).on_click(open))
        });
        // The empty line at the end goes with the one before here too.
        let before = blame.and_then(|blame| {
            let last = blame.lines().checked_sub(1)?;
            let (commit, path, line) = blame.before(line.min(last))?;
            Some((commit, path.clone(), line as u32))
        });
        let has_before = before.is_some();
        let go_before = cx.listener(move |this, _, window, cx| {
            if let Some((commit, path, line)) = before.clone() {
                let place = Place::Line(Line { line, column: 0 });
                this.open_before(path, commit, place, window, cx)
            }
        });
        let go_before = text_button_if(has_before, "blame-before", text::blame_before(), cx)
            .tooltip(text::blame_before_hint())
            .on_click(go_before);
        let theme = cx.theme();
        h_flex()
            .id("line-commit")
            .test_support()
            .role(Role::Group)
            .aria_label(label)
            .flex_none()
            // The same with and without View commit, so that the text does not move.
            .h(px(46.))
            .pl_5()
            .pr_3()
            .gap_3()
            .text_size(px(13.))
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(div().min_w_0().truncate().child(what))
                    .children(who.map(|(who, hash)| {
                        let who = div().min_w_0().truncate().child(who);
                        h_flex()
                            .flex_shrink_0()
                            .max_w(px(420.))
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child(who)
                            .child(hash_button(hash, cx))
                    }))
                    .children(notice.map(|notice| {
                        div()
                            .id("ignored-unread")
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .child(notice)
                            .tooltip(|window, cx| {
                                Tooltip::new(text::ignored_unread_hint()).build(window, cx)
                            })
                    })),
            )
            .children(open)
            .child(go_before)
    }
}

/// The hour and the time zone are in the tooltip.
fn day(commit: &Commit) -> &str {
    commit.date.split(' ').next().unwrap_or_default()
}

pub struct Next {
    last: Option<Arc<Blame>>,
    wanted: Weak<()>,
}

impl Next {
    /// It takes time in a long history.
    pub fn read(
        self,
        core: &Core,
        id: ProjectId,
        file: &RelPath,
        at: Option<CommitId>,
        large: bool,
    ) -> Read {
        core.blame(id, file, at, large, self.last, &self.wanted)
    }
}

/// One for each run of lines on the screen, with its top and its height.
fn labels(
    blame: &Arc<Blame>,
    state: &Entity<EditorState>,
    cx: &App,
) -> Vec<(AnyElement, Pixels, Pixels)> {
    let editor = state.read(cx);
    let Some(rows) = editor.visible_row_range() else {
        return vec![];
    };
    let theme = cx.theme();
    let current = blame.run_at(editor.cursor_position().line as usize);
    let current = current.and_then(|run| run.commit);
    let start = blame
        .runs
        .partition_point(|run| run.lines.end <= rows.start);
    let shown = blame.runs[start..]
        .iter()
        .take_while(|run| run.lines.start < rows.end);
    let label = |run: &readtree_core::Run| {
        // The name stays on the screen while some line of the run does.
        let (first, last) = (
            run.lines.start.max(rows.start),
            run.lines.end.min(rows.end) - 1,
        );
        let top = editor.row_bounds(first)?.top();
        let bottom = editor.row_bounds(last)?.bottom();
        let line_height = editor.line_height()?;
        let commit = blame.commit_of(run).map(|of| &of.commit);
        let is_current = commit.is_some() && run.commit == current;
        let (who, day, whole) = match commit {
            Some(commit) => (
                commit.author.clone(),
                day(commit).to_string(),
                format!("{}\n{} · {}", commit.subject, commit.author, commit.date),
            ),
            None => {
                let text = text::not_committed();
                (text.to_string(), String::new(), text.to_string())
            }
        };
        let go = {
            let state = state.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| {
                    let text = state.text();
                    let line = text.offset_to_position(text.line_start_offset(first));
                    state.set_cursor_position(line, window, cx);
                })
            }
        };
        let label = div()
            .id(("line-commit", first))
            .size_full()
            .cursor_pointer()
            .border_t_1()
            .border_color(match first == run.lines.start && first > 0 {
                true => theme.border,
                false => gpui::transparent_black(),
            })
            .on_click(go)
            .tooltip(move |window, cx| {
                Tooltip::new(whole.clone())
                    .max_w(px(480.))
                    .build(window, cx)
            })
            .child(
                h_flex()
                    .h(line_height - px(1.))
                    .pl_4()
                    .pr_2()
                    .gap_2()
                    .text_size(px(12.))
                    .text_color(match is_current {
                        true => theme.foreground,
                        false => theme.muted_foreground,
                    })
                    .when(is_current, |label| label.font_semibold())
                    .child(div().flex_1().min_w_0().truncate().child(who))
                    .child(div().flex_none().child(day)),
            );
        Some((label.into_any_element(), top, bottom - top))
    };
    shown.filter_map(label).collect()
}

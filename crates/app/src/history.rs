//! The commits of the project, in the side panel, and the files of the selected one (docs/spec.md, section
//! 4.6).

use crate::changes::{change_row, is_focused, row};
use crate::look::inner_ring;
use crate::{project::ProjectView, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Role, ScrollHandle,
    SharedString, Subscription, Task, WeakEntity, Window, div, point, px, relative,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, StyledExt as _, h_flex, v_flex};
use readtree_core::{
    ChangeKind, Commit, CommitDetails, Core, Error, History, ProjectId, RelPath, Versions,
};
use std::sync::Arc;

pub struct HistoryPanel {
    core: Arc<Core>,
    id: ProjectId,
    /// Where the commits on the screen start. Empty until the first time.
    start: Option<Result<Option<History>, Error>>,
    /// What comes after them. Empty while it reads, and after an error.
    rest: Option<History>,
    /// Why the older commits are not there.
    problem: Option<Error>,
    commits: Entity<ListState<Commits>>,
    /// The selected commit.
    shown: Option<Commit>,
    details: Option<Result<CommitDetails, Error>>,
    files: Entity<ListState<Files>>,
    message: FocusHandle,
    message_scroll: ScrollHandle,
    /// Dropping one of them cancels what it reads.
    starting: Task<()>,
    loading: Task<()>,
    reading: Task<()>,
    _events: [Subscription; 2],
}

struct Commits {
    panel: WeakEntity<HistoryPanel>,
    all: Vec<Commit>,
    has_more: bool,
    selected: Option<IndexPath>,
    focused: bool,
}

struct Files {
    all: Vec<(ChangeKind, RelPath)>,
    selected: Option<IndexPath>,
    focused: bool,
}

impl HistoryPanel {
    pub fn new(
        view: WeakEntity<ProjectView>,
        core: Arc<Core>,
        id: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let commits = Commits {
            panel: cx.weak_entity(),
            all: vec![],
            has_more: false,
            selected: None,
            focused: false,
        };
        let files = Files {
            all: vec![],
            selected: None,
            focused: false,
        };
        let commits = cx.new(|cx| ListState::new(commits, window, cx));
        let files = cx.new(|cx| ListState::new(files, window, cx));
        // GPUI Kit leaves a list out of the Tab order.
        let _ = commits.focus_handle(cx).tab_stop(true);
        let _ = files.focus_handle(cx).tab_stop(true);
        let on_commit = cx.subscribe_in(&commits, window, |this, _, event, window, cx| {
            if let ListEvent::Select(at) | ListEvent::Confirm(at) = event {
                let commit = this.commits.read(cx).delegate().all.get(at.row).cloned();
                this.show(commit, window, cx);
            }
        });
        let on_file = cx.subscribe_in(&files, window, move |this, _, event, window, cx| {
            let ListEvent::Confirm(at) = event else {
                return;
            };
            let file = this.files.read(cx).delegate().all.get(at.row);
            if let Some(((_, path), commit)) = file.cloned().zip(this.shown.as_ref()) {
                let versions = Versions::Commit(commit.id);
                // The keyboard stays in the list, to open the next one.
                let _ = view.update(cx, |view, cx| {
                    view.open_diff(path, versions, false, window, cx)
                });
            }
        });
        Self {
            core,
            id,
            start: None,
            rest: None,
            problem: None,
            commits,
            shown: None,
            details: None,
            files,
            message: cx.focus_handle().tab_stop(true),
            message_scroll: ScrollHandle::new(),
            starting: Task::ready(()),
            loading: Task::ready(()),
            reading: Task::ready(()),
            _events: [on_commit, on_file],
        }
    }

    /// Reads the commits again if the project is at another one now.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (core, id) = (self.core.clone(), self.id);
        let start = cx.background_spawn(async move { core.history(id) });
        self.starting = cx.spawn_in(window, async move |this, cx| {
            let start = start.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.start.as_ref() == Some(&start) {
                    return;
                }
                // As many as before, so that the page stays in its place.
                let wanted = this.commits.read(cx).delegate().all.len().max(1);
                let history = start.as_ref().ok().cloned().flatten();
                this.start = Some(start);
                match history {
                    Some(history) => this.load(history, wanted, true, window, cx),
                    None => this.add(vec![], None, None, true, window, cx),
                }
            });
        });
    }

    fn load_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rest) = self.rest.take() {
            self.load(rest, 1, false, window, cx);
        }
    }

    /// Reads at least `wanted` commits, if there are so many. When `fresh`, they take the place of the ones
    /// on the screen.
    fn load(
        &mut self,
        mut history: History,
        wanted: usize,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (core, id) = (self.core.clone(), self.id);
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let (mut found, mut problem) = (vec![], None);
            // One page at a time, so that dropping this task stops it.
            while found.len() < wanted && !history.is_done() && problem.is_none() {
                let core = core.clone();
                let page = cx.background_spawn(async move {
                    let commits = core.commits(id, &mut history);
                    (commits, history)
                });
                let commits;
                (commits, history) = page.await;
                match commits {
                    Ok(commits) => found.extend(commits),
                    Err(e) => problem = Some(e),
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.add(found, Some(history), problem, fresh, window, cx)
            });
        });
    }

    fn add(
        &mut self,
        found: Vec<Commit>,
        rest: Option<History>,
        problem: Option<Error>,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rest = rest.filter(|rest| problem.is_none() && !rest.is_done());
        self.problem = problem;
        let has_more = self.rest.is_some();
        let shown = self.shown.as_ref().map(|commit| commit.id);
        let selected = self.commits.update(cx, |list, cx| {
            let rows = list.delegate_mut();
            if fresh {
                rows.all.clear();
            }
            rows.all.extend(found);
            rows.has_more = has_more;
            let row = rows.all.iter().position(|commit| Some(commit.id) == shown);
            if fresh {
                list.set_selected_index(row.map(IndexPath::new), window, cx);
            }
            cx.notify();
            row
        });
        // It is not in this branch anymore.
        if selected.is_none() {
            self.show(None, window, cx);
        }
        cx.notify();
    }

    fn show(&mut self, commit: Option<Commit>, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown == commit {
            return;
        }
        self.shown = commit;
        self.details = None;
        self.reading = Task::ready(());
        self.set_files(vec![], window, cx);
        self.message_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
        let Some(id) = self.shown.as_ref().map(|commit| commit.id) else {
            return;
        };
        let (core, project) = (self.core.clone(), self.id);
        let details = cx.background_spawn(async move { core.commit(project, id) });
        self.reading = cx.spawn_in(window, async move |this, cx| {
            let details = details.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let files = details.as_ref().map_or(vec![], |d| d.files.clone());
                this.set_files(files, window, cx);
                this.details = Some(details);
                cx.notify();
            });
        });
    }

    fn set_files(
        &mut self,
        files: Vec<(ChangeKind, RelPath)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.files.update(cx, |list, cx| {
            list.delegate_mut().all = files;
            list.set_selected_index(None, window, cx);
            cx.notify();
        });
    }

    /// The message may be longer than its place.
    fn on_message_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let page = self.message_scroll.bounds().size.height;
        let by = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "up" => px(20.),
            "down" => px(-20.),
            "pageup" => page,
            "pagedown" | "space" => -page,
            _ => return,
        };
        cx.stop_propagation();
        let y = self.message_scroll.offset().y + by;
        let y = y.min(px(0.)).max(-self.message_scroll.max_offset().y);
        self.message_scroll.set_offset(point(px(0.), y));
        cx.notify();
    }

    fn details(&self, commit: &Commit, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let small = |text: String| div().text_size(px(12.)).text_color(muted).child(text);
        let (message, notice) = match &self.details {
            None => (commit.subject.clone(), None),
            Some(Err(e)) => (commit.subject.clone(), Some(text::commit_error(e))),
            Some(Ok(details)) => {
                let notice = match (details.files.is_empty(), details.is_merge) {
                    (true, _) => Some(text::no_changed_files()),
                    (false, true) => Some(text::merge()),
                    (false, false) => None,
                };
                (details.message.clone(), notice)
            }
        };
        let has_keyboard = self.message.is_focused(window) && window.last_input_was_keyboard();
        let files = is_focused(&self.files, window, cx);
        let nothing_selected = self.files.read(cx).delegate().selected.is_none();
        v_flex()
            .child(
                div()
                    .id("message")
                    .test_support()
                    .role(Role::Group)
                    .aria_label(message.clone())
                    .track_focus(&self.message)
                    .on_key_down(cx.listener(Self::on_message_key))
                    .flex_none()
                    .max_h(relative(0.4))
                    .overflow_y_scroll()
                    .track_scroll(&self.message_scroll)
                    .px(px(10.))
                    .py_1()
                    .rounded(px(9.))
                    .when(has_keyboard, |message| message.shadow(inner_ring(cx)))
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .child(message),
            )
            .child(
                small(format!("{} · {}", commit.author, commit.id))
                    .px(px(10.))
                    .pt_1()
                    .truncate(),
            )
            .child(small(commit.date.clone()).px(px(10.)).pb_1())
            .children(notice.map(|notice| small(notice.into()).px(px(10.)).pb_1()))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(9.))
                    .when(files && nothing_selected, |list| {
                        list.shadow(inner_ring(cx))
                    })
                    .child(List::new(&self.files).size_full()),
            )
    }
}

impl ListDelegate for Commits {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.all.len()
    }

    fn has_more(&self, _: &App) -> bool {
        self.has_more
    }

    fn load_more(&mut self, window: &mut Window, cx: &mut Context<ListState<Self>>) {
        // Until the next ones come.
        self.has_more = false;
        let _ = (self.panel).update(cx, |panel, cx| panel.load_more(window, cx));
    }

    fn render_item(
        &mut self,
        at: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let commit = self.all.get(at.row)?;
        let selected = self.selected == Some(at);
        let muted = cx.theme().muted_foreground;
        // The panel has the hour and the time zone below.
        let day = commit.date.split(' ').next().unwrap_or_default();
        Some(
            row(at, selected, self.focused, cx).my(px(1.)).child(
                v_flex()
                    .h(px(46.))
                    .justify_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .line_height(px(19.))
                            .when(selected, |subject| subject.font_semibold())
                            .child(commit.subject.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(muted)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(commit.author.clone()),
                            )
                            .child(div().flex_none().child(day.to_string())),
                    ),
            ),
        )
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let commit = self.all.get(at.row)?;
        let Commit {
            subject,
            author,
            date,
            ..
        } = commit;
        Some(format!("{subject}, {author}, {date}").into())
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        // The text above the list already says it.
        div()
    }

    fn set_selected_index(
        &mut self,
        at: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = at;
    }
}

impl ListDelegate for Files {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.all.len()
    }

    fn render_item(
        &mut self,
        at: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let (kind, path) = self.all.get(at.row)?;
        let selected = self.selected == Some(at);
        Some(change_row(at, *kind, path, selected, self.focused, cx))
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let (kind, path) = self.all.get(at.row)?;
        Some(format!("{path}, {}", text::change(*kind).1).into())
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
    }

    fn set_selected_index(
        &mut self,
        at: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.selected = at;
    }
}

impl Render for HistoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = is_focused(&self.commits, window, cx);
        let (nothing_selected, is_empty) = self.commits.update(cx, |list, _| {
            let rows = list.delegate_mut();
            rows.focused = focused;
            (rows.selected.is_none(), rows.all.is_empty())
        });
        let files = is_focused(&self.files, window, cx);
        (self.files).update(cx, |list, _| list.delegate_mut().focused = files);
        let muted = cx.theme().muted_foreground;
        let notice = |id: &'static str, text: &'static str| {
            div()
                .id(id)
                .test_support()
                .role(Role::Group)
                .aria_label(text)
                .p_3()
                .text_sm()
                .text_color(muted)
                .child(text)
        };
        // While the first ones come, the panel is only empty.
        let still_reading = is_empty && self.problem.is_none() && !self.loading.is_ready();
        let above = (self.start.as_ref())
            .filter(|_| !still_reading)
            .and_then(|start| text::history_notice(start, is_empty && self.problem.is_none()));
        let below = self.problem.as_ref().map(text::older_commits);
        v_flex()
            .size_full()
            .children(above.map(|text| notice("history", text)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(9.))
                    .when(focused && nothing_selected, |list| {
                        list.shadow(inner_ring(cx))
                    })
                    .child(List::new(&self.commits).size_full()),
            )
            .children(below.map(|text| notice("older", text)))
            .children(self.shown.as_ref().map(|commit| {
                self.details(commit, window, cx)
                    .flex_none()
                    .h(relative(0.5))
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
            }))
    }
}

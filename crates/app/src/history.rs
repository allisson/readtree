//! The commits of a branch, or the ones that another branch does not have, in the side panel, and the files of
//! the selected one (docs/spec.md, sections 4.6 and 4.7).

use crate::changes::{change_row, is_focused, row};
use crate::icons::{self, IconName};
use crate::look::{hash_button, icon_button, inner_ring, sized};
use crate::project::{ProjectView, after_drawing};
use crate::text;
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Pixels, Role, ScrollHandle,
    ScrollStrategy, SharedString, Subscription, Task, WeakEntity, Window, div, point, px, relative,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::actions::SelectDown;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::select::{Select, SelectDelegate, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, IndexPath, StyledExt as _, h_flex, v_flex};
use readtree_core::{
    Branch, ChangedFile, Commit, CommitDetails, Core, Error, Fork, History, ProjectId, RelPath,
    Versions,
};
use std::sync::Arc;

pub struct HistoryPanel {
    core: Arc<Core>,
    id: ProjectId,
    branches: Vec<Branch>,
    /// `None` is the current one, whatever it is.
    branch: Option<Branch>,
    /// The one to compare it with.
    base: Option<Branch>,
    /// Only the commits that changed it are here, from the current one. The two above wait until it goes away.
    file: Option<RelPath>,
    branch_field: Entity<BranchField>,
    base_field: Entity<BranchField>,
    text_field: Entity<InputState>,
    /// Only the commits with it are on the screen. Empty for all of them.
    text: String,
    /// There may be more commits with the text, besides the ones on the screen.
    looking: bool,
    /// Where the commits on the screen start. Empty until the first time.
    start: Option<Result<Option<History>, Error>>,
    /// What comes after them. Empty while it reads, and after an error.
    rest: Option<History>,
    /// Why the older commits are not there.
    problem: Option<Error>,
    commits: Entity<ListState<Commits>>,
    /// The selected row.
    shown: Option<Row>,
    details: Option<Result<CommitDetails, Error>>,
    /// Of the part below the commits, which takes its room from them.
    details_height: Pixels,
    files: Entity<ListState<Files>>,
    message: FocusHandle,
    message_scroll: ScrollHandle,
    /// Dropping one of them cancels what it reads.
    starting: Task<()>,
    loading: Task<()>,
    reading: Task<()>,
    _events: [Subscription; 5],
}

type BranchField = SelectState<Choices>;

#[derive(Clone)]
struct Choice {
    branch: Option<Branch>,
    /// What it means without a branch.
    none: text::Text,
    /// The first paragraph of the message of a commit, until the person chooses it.
    subject: Option<String>,
}

impl SelectItem for Choice {
    type Value = Option<Branch>;

    fn title(&self) -> SharedString {
        match &self.branch {
            Some(commit) if commit.is_commit() => match &self.subject {
                Some(subject) => format!("{commit} {subject}").into(),
                None => commit.to_string().into(),
            },
            Some(tag) if tag.is_tag() => text::tag(tag).into(),
            Some(branch) => branch.to_string().into(),
            None => (self.none)().into(),
        }
    }

    fn value(&self) -> &Self::Value {
        &self.branch
    }
}

/// What one of the two fields offers: the branches and the tags, and a commit when the text is the start of its hash.
#[derive(Clone)]
struct Choices {
    core: Arc<Core>,
    id: ProjectId,
    field: WeakEntity<BranchField>,
    /// Everything besides the commits, and the commit that the person chose.
    all: Vec<Choice>,
    shown: Vec<Choice>,
    chosen: Option<Branch>,
}

impl Choices {
    fn new(
        (core, id): (Arc<Core>, ProjectId),
        branches: &[Branch],
        none: text::Text,
        chosen: &Option<Branch>,
        cx: &Context<BranchField>,
    ) -> Self {
        let commit = chosen.iter().filter(|branch| branch.is_commit());
        let branches = branches.iter().chain(commit).cloned().map(Some);
        let choice = |branch| Choice {
            branch,
            none,
            subject: None,
        };
        let all: Vec<_> = std::iter::once(None).chain(branches).map(choice).collect();
        Self {
            core,
            id,
            field: cx.weak_entity(),
            shown: all.clone(),
            all,
            chosen: chosen.clone(),
        }
    }
}

impl SelectDelegate for Choices {
    type Item = Choice;

    fn items_count(&self, _: usize) -> usize {
        self.shown.len()
    }

    fn item(&self, at: IndexPath) -> Option<&Choice> {
        self.shown.get(at.row)
    }

    fn position<V>(&self, value: &V) -> Option<IndexPath>
    where
        Choice: SelectItem<Value = V>,
        V: PartialEq,
    {
        let at = self.shown.iter().position(|choice| choice.value() == value);
        at.map(IndexPath::new)
    }

    fn perform_search(&mut self, text: &str, window: &mut Window, cx: &mut App) -> Task<()> {
        let text = text.trim().to_string();
        let matching = self.all.iter().filter(|choice| choice.matches(&text));
        self.shown = matching.cloned().collect();
        let (core, id, mut with_commits) = (self.core.clone(), self.id, self.clone());
        let find = cx.background_spawn(async move { core.commits_like(id, &text) });
        // The next letter drops this.
        window.spawn(cx, async move |cx| {
            // What is wrong with the repository shows in place of the commits.
            let mut found = find.await.unwrap_or_default();
            found.retain(|(id, _)| {
                let mut shown = with_commits.shown.iter();
                !shown.any(|choice| choice.branch.as_ref() == Some(id))
            });
            let (is_first, Some(none)) = (
                with_commits.shown.is_empty(),
                with_commits.all.first().map(|choice| choice.none),
            ) else {
                return;
            };
            if found.is_empty() {
                return;
            }
            let commits = found.into_iter().map(|(id, commit)| Choice {
                branch: Some(id),
                none,
                subject: Some(commit.subject),
            });
            with_commits.shown.extend(commits);
            // Or the field would forget it, also when the person chooses nothing.
            if with_commits.position(&with_commits.chosen).is_none() {
                let mut all = with_commits.all.iter();
                let chosen = all.find(|choice| choice.branch == with_commits.chosen);
                with_commits.shown.extend(chosen.cloned());
            }
            let field = with_commits.field.clone();
            let _ = field.update_in(cx, |field, window, cx| {
                field.set_items(with_commits, window, cx);
                if is_first {
                    // GPUI Kit goes to the first row only when the text changes, and Enter needs one.
                    after_drawing(window, |window, cx| {
                        window.dispatch_action(Box::new(SelectDown), cx)
                    });
                }
            });
        })
    }
}

#[derive(Clone, PartialEq)]
enum Row {
    /// Everything that a comparison found.
    All(Fork),
    Commit(Commit),
}

impl Row {
    /// The same one, even if the branch has more commits now.
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Commit(a), Self::Commit(b)) => a.id == b.id,
            (Self::All(_), Self::All(_)) => true,
            _ => false,
        }
    }

    fn versions(&self) -> Versions {
        match self {
            Self::All(fork) => Versions::Between(fork.from, fork.to),
            Self::Commit(commit) => Versions::Commit(commit.id),
        }
    }
}

struct Commits {
    panel: WeakEntity<HistoryPanel>,
    all: Vec<Row>,
    has_more: bool,
    selected: Option<IndexPath>,
    focused: bool,
}

struct Files {
    all: Vec<ChangedFile>,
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
            if let Some((file, row)) = file.cloned().zip(this.shown.as_ref()) {
                let versions = row.versions();
                // The keyboard stays in the list, to open the next one.
                let _ = view.update(cx, |view, cx| {
                    view.open_diff(file.path, file.from, versions, false, window, cx)
                });
            }
        });
        let mut field = |none: text::Text| {
            let first = Some(IndexPath::default());
            cx.new(|cx| {
                let choices = Choices::new((core.clone(), id), &[], none, &None, cx);
                SelectState::new(choices, first, window, cx).searchable(true)
            })
        };
        let (branch_field, base_field) = (field(text::current_branch), field(text::no_comparison));
        let on_branch = cx.subscribe_in(&branch_field, window, |this, _, event, window, cx| {
            let SelectEvent::Confirm(branch) = event;
            let branch = branch.clone().flatten();
            if this.branch != branch {
                this.branch = branch;
                this.offer(window, cx);
                this.start_again(window, cx);
            }
        });
        let on_base = cx.subscribe_in(&base_field, window, |this, _, event, window, cx| {
            let SelectEvent::Confirm(base) = event;
            let base = base.clone().flatten();
            if this.base != base {
                this.base = base;
                this.offer(window, cx);
                this.start_again(window, cx);
            }
        });
        let text_field = cx.new(|cx| InputState::new(window, cx).placeholder(text::find_commit()));
        let on_text = cx.subscribe_in(&text_field, window, |this, _, event, window, cx| {
            if let InputEvent::Change = event {
                this.find(window, cx);
            }
        });
        Self {
            core,
            id,
            branches: vec![],
            branch: None,
            base: None,
            file: None,
            branch_field,
            base_field,
            text_field,
            text: String::new(),
            looking: false,
            start: None,
            rest: None,
            problem: None,
            commits,
            shown: None,
            details: None,
            details_height: px(0.),
            files,
            message: cx.focus_handle().tab_stop(true),
            message_scroll: ScrollHandle::new(),
            starting: Task::ready(()),
            loading: Task::ready(()),
            reading: Task::ready(()),
            _events: [on_commit, on_file, on_branch, on_base, on_text],
        }
    }

    /// The field keeps its text from when it was created.
    pub fn use_language(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = text::find_commit();
        (self.text_field).update(cx, |field, cx| field.set_placeholder(name, window, cx));
    }

    /// Shows only the commits with the text of the field.
    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text_field.read(cx).value().trim().to_string();
        if self.text == text {
            return;
        }
        self.text = text;
        // Without a start, the commits come after it is read.
        if let Some(Ok(Some(start))) = &self.start {
            // With a text, the first page takes the place of the old commits even when it has none.
            let wanted = usize::from(self.text.is_empty());
            self.load(start.clone(), wanted, true, window, cx);
            self.commits.update(cx, |list, cx| {
                let first = IndexPath::default();
                list.scroll_to_item(first, ScrollStrategy::Top, window, cx);
            });
        }
    }

    /// Shows only the commits that changed a file, or all of them again. The keyboard goes to the list, because
    /// what asked for it may go away.
    pub fn show_file(
        &mut self,
        file: Option<RelPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.file = file;
        // It was about the other commits.
        self.text = String::new();
        (self.text_field).update(cx, |field, cx| field.set_value("", window, cx));
        self.start_again(window, cx);
        self.commits.update(cx, |list, cx| {
            list.scroll_to_item(IndexPath::default(), ScrollStrategy::Top, window, cx);
            list.focus_handle(cx).focus(window, cx);
        });
    }

    fn stop(&mut self) {
        self.loading = Task::ready(());
        self.looking = false;
    }

    /// Other commits were chosen.
    fn start_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop();
        self.start = None;
        self.add(vec![], None, None, true, window, cx);
        self.show(None, window, cx);
        self.refresh(window, cx);
    }

    fn set_branches(&mut self, branches: Vec<Branch>, window: &mut Window, cx: &mut Context<Self>) {
        if self.branches != branches {
            self.branches = branches;
            self.offer(window, cx);
        }
    }

    /// Puts the branches, and the commit that the person chose, in the two fields.
    fn offer(&self, window: &mut Window, cx: &mut Context<Self>) {
        for (field, none, chosen) in [
            (
                &self.branch_field,
                text::current_branch as text::Text,
                &self.branch,
            ),
            (&self.base_field, text::no_comparison, &self.base),
        ] {
            field.update(cx, |field, cx| {
                let project = (self.core.clone(), self.id);
                let choices = Choices::new(project, &self.branches, none, chosen, cx);
                field.set_items(choices, window, cx);
                // One that went away may be back.
                field.set_selected_value(chosen, window, cx);
            });
        }
        cx.notify();
    }

    /// Reads the commits again if the branch is at another one now.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (core, id) = (self.core.clone(), self.id);
        let (branch, base) = (self.branch.clone(), self.base.clone());
        let file = self.file.clone();
        let read = cx.background_spawn(async move {
            // What is wrong with the repository shows in place of the commits.
            let branches = core.branches(id).unwrap_or_default();
            let start = match file {
                Some(file) => core.file_history(id, &file),
                None => core.history(id, branch.as_ref(), base.as_ref()),
            };
            (branches, start)
        });
        self.starting = cx.spawn_in(window, async move |this, cx| {
            let (branches, start) = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.set_branches(branches, window, cx);
                if this.start.as_ref() == Some(&start) {
                    return;
                }
                // As many as before, so that the page stays in its place.
                let wanted = this.commits.read(cx).delegate().all.len().max(1);
                let history = start.as_ref().ok().cloned().flatten();
                this.start = Some(start);
                match history {
                    Some(history) => this.load(history, wanted, true, window, cx),
                    None => {
                        this.stop();
                        this.add(vec![], None, None, true, window, cx)
                    }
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
    /// on the screen. With a text to find, it goes on to the end, and shows the others as they come.
    fn load(
        &mut self,
        mut history: History,
        mut wanted: usize,
        mut fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (core, id) = (self.core.clone(), self.id);
        history.find(&self.text);
        let finding = !self.text.is_empty();
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let (mut found, mut problem) = (vec![], None);
            // One page at a time, so that dropping this task stops it.
            loop {
                if !history.is_done() {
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
                let is_over = history.is_done() || problem.is_some();
                let is_enough = is_over || found.len() >= wanted;
                if !is_enough && !finding {
                    continue;
                }
                let (page, rest) = match is_enough {
                    true => (std::mem::take(&mut found), !finding),
                    false => (vec![], false),
                };
                let rest = rest.then(|| history.clone());
                let problem = problem.take();
                let shown = this.update_in(cx, |this, window, cx| {
                    this.looking = finding && !is_over;
                    match is_enough {
                        true => this.add(page, rest, problem, fresh, window, cx),
                        false => cx.notify(),
                    }
                });
                if is_over || !finding || shown.is_err() {
                    return;
                }
                if is_enough {
                    (wanted, fresh) = (1, false);
                }
            }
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
        let fork = rest.as_ref().and_then(|rest| rest.fork);
        self.rest = rest.filter(|rest| problem.is_none() && !rest.is_done());
        self.problem = problem;
        let has_more = self.rest.is_some();
        let shown = self.shown.clone();
        let selected = self.commits.update(cx, |list, cx| {
            let rows = list.delegate_mut();
            if fresh {
                rows.all.clear();
                rows.all.extend(fork.map(Row::All));
            }
            rows.all.extend(found.into_iter().map(Row::Commit));
            rows.has_more = has_more;
            let row = match shown {
                Some(shown) => rows.all.iter().position(|row| row.is(&shown)),
                // A comparison starts with everything.
                None => fork.map(|_| 0),
            };
            let selected = row.map(|row| rows.all[row].clone());
            if fresh {
                list.set_selected_index(row.map(IndexPath::new), window, cx);
            }
            cx.notify();
            selected
        });
        // Nothing when it is not in this branch anymore.
        self.show(selected, window, cx);
        cx.notify();
    }

    fn show(&mut self, row: Option<Row>, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown == row {
            return;
        }
        self.shown = row;
        self.details = None;
        self.reading = Task::ready(());
        self.set_files(vec![], window, cx);
        self.message_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
        let Some(row) = self.shown.clone() else {
            self.details_height = px(0.);
            return;
        };
        let (core, project) = (self.core.clone(), self.id);
        let details = cx.background_spawn(async move {
            match row {
                Row::Commit(commit) => core.commit(project, commit.id),
                Row::All(fork) => {
                    let files = core.changed_files(project, fork.from, fork.to);
                    files.map(|files| CommitDetails {
                        message: String::new(),
                        is_merge: false,
                        files,
                    })
                }
            }
        });
        self.reading = cx.spawn_in(window, async move |this, cx| {
            let details = details.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let files = details.as_ref().map_or(vec![], |d| d.files.clone());
                this.set_files(files, window, cx);
                this.select_file(window, cx);
                this.details = Some(details);
                cx.notify();
            });
        });
    }

    fn set_files(&mut self, files: Vec<ChangedFile>, window: &mut Window, cx: &mut Context<Self>) {
        self.files.update(cx, |list, cx| {
            list.delegate_mut().all = files;
            list.set_selected_index(None, window, cx);
            cx.notify();
        });
    }

    /// The one of the list, in the history of a file.
    fn select_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Row::Commit(Commit {
            file: Some(file), ..
        })) = &self.shown
        else {
            return;
        };
        self.files.update(cx, |list, cx| {
            let files = &list.delegate().all;
            let is_new = files.iter().position(|f| f.path == *file);
            // Another file may have taken its content.
            let is_old = || files.iter().position(|f| f.from.as_ref() == Some(file));
            let at = is_new.or_else(is_old).map(IndexPath::new);
            list.set_selected_index(at, window, cx);
            list.scroll_to_selected_item(window, cx);
        });
    }

    /// The commits have another height, and the selected one may be out of it.
    fn set_details_height(&mut self, height: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        self.details_height = height;
        self.commits
            .update(cx, |list, cx| list.scroll_to_selected_item(window, cx));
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

    fn details(&self, row: &Row, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let small = |text: String| div().text_size(px(12.)).text_color(muted).child(text);
        let (subject, who, hash, date) = match row {
            Row::Commit(commit) => (
                commit.subject.clone(),
                format!("{} ·", commit.author),
                Some(hash_button(commit.id, cx)),
                Some(commit.date.clone()),
            ),
            Row::All(fork) => {
                let hint = match fork.is_related {
                    true => text::all_changes_hint(),
                    false => text::not_related(),
                };
                (
                    hint.into(),
                    format!("{}..{}", fork.from, fork.to),
                    None,
                    None,
                )
            }
        };
        let (message, notice) = match &self.details {
            None => (subject, None),
            Some(Err(e)) => (subject, Some(text::commit_error(e))),
            Some(Ok(details)) => {
                let notice = match (details.files.is_empty(), details.is_merge) {
                    (true, _) => Some(text::no_changed_files()),
                    (false, true) => Some(text::merge()),
                    (false, false) => None,
                };
                let message = match row {
                    Row::Commit(_) => details.message.clone(),
                    Row::All(_) => subject,
                };
                (message, notice)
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
                h_flex()
                    .px(px(10.))
                    .pt_1()
                    .child(small(who).min_w_0().truncate())
                    .children(hash),
            )
            .children(date.map(|date| small(date).px(px(10.)).pb_1()))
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
        let selected = self.selected == Some(at);
        let commit = match self.all.get(at.row)? {
            Row::Commit(commit) => commit,
            Row::All(fork) => {
                // GPUI Kit gives the same height to all the rows.
                let name = v_flex()
                    .h(px(46.))
                    .justify_center()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .line_height(px(19.))
                            .when(selected, |name| name.font_semibold())
                            .child(text::all_changes()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{}..{}", fork.from, fork.to)),
                    );
                return Some(row(at, selected, self.focused, cx).my(px(1.)).child(name));
            }
        };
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
        let Row::Commit(Commit {
            subject,
            author,
            date,
            ..
        }) = self.all.get(at.row)?
        else {
            return Some(text::all_changes().into());
        };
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
        let ChangedFile { kind, path, from } = self.all.get(at.row)?;
        let (names, selected) = ((path, from.as_ref()), self.selected == Some(at));
        Some(change_row(at, *kind, names, selected, self.focused, cx))
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let file = self.all.get(at.row)?;
        Some(text::changed_file(file.kind, &file.path, file.from.as_ref()).into())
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
        let finding = !self.text.is_empty();
        // While the first ones come, the panel is only empty.
        let still_reading = is_empty && self.problem.is_none() && !self.loading.is_ready();
        let above = (self.start.as_ref())
            .filter(|_| !still_reading)
            .and_then(|start| {
                text::history_notice(start, is_empty && !finding && self.problem.is_none())
            });
        let has_start = matches!(self.start, Some(Ok(Some(_))));
        let nothing = finding && has_start && is_empty && !still_reading && !self.looking;
        let nothing = nothing && self.problem.is_none();
        let field = |field: &Entity<BranchField>, id: &'static str, name: &'static str| {
            let label = name.trim_end().trim_end_matches(':');
            Select::new(field)
                .id(id)
                // Like the other fields of the app.
                .h(px(34.))
                .px(px(10.))
                .rounded(px(10.))
                .bg(cx.theme().background)
                .text_size(px(13.))
                .title_prefix(name)
                .accessibility_label(label)
                .placeholder(text::choose_branch())
                .search_placeholder(text::find_branch())
        };
        let file = self.file.as_ref().map(|file| {
            let (name, full) = (file.name(), file.to_string());
            let folder = full.strip_suffix(&name).unwrap_or_default();
            let folder = folder.trim_end_matches('/').to_string();
            let all = cx.listener(|this, _, window, cx| this.show_file(None, window, cx));
            let path = h_flex()
                .id("history-file")
                .test_support()
                .role(Role::Group)
                .aria_label(full.clone())
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .child(icons::file(&name, cx.theme()))
                .child(div().min_w_0().truncate().font_semibold().child(name))
                .child(div().min_w_0().truncate().text_color(muted).child(folder))
                .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx));
            h_flex()
                .flex_none()
                .h(px(34.))
                .mb_1p5()
                .pl(px(10.))
                .gap_1()
                .text_size(px(13.))
                .child(path)
                .child(
                    icon_button("all-commits", IconName::Close, cx)
                        .accessibility_label(text::all_commits())
                        .tooltip(text::all_commits())
                        .on_click(all),
                )
        });
        let has_fields = file.is_none() && !self.branches.is_empty();
        let fields = has_fields.then(|| {
            v_flex()
                .flex_none()
                .gap_1p5()
                .pb_1p5()
                .child(field(&self.branch_field, "branch", text::branch()))
                .child(field(&self.base_field, "base", text::compare_with()))
        });
        // A repository may have commits and no branch.
        let can_find = finding || !is_empty || !self.branches.is_empty();
        let text_field = can_find.then(|| {
            // `Input` has another `h`, only for one with many lines.
            let field = Styled::h(Input::new(&self.text_field), px(34.))
                .aria_label(text::find_commit())
                .px(px(10.))
                .rounded(px(10.))
                .bg(cx.theme().background)
                .text_size(px(13.))
                .prefix(Icon::new(IconName::Search).size(px(14.)).text_color(muted));
            div().flex_none().pb_2().child(field)
        });
        let below = match &self.problem {
            Some(e) => Some(text::older_commits(e)),
            None => (finding && self.looking).then(text::still_looking),
        };
        v_flex()
            .size_full()
            .children(file)
            .children(fields)
            .children(text_field)
            .children(nothing.then(|| notice("nothing", text::no_commit_found())))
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
            .children(self.shown.as_ref().map(|row| {
                let panel = cx.entity();
                self.details(row, window, cx)
                    .relative()
                    .child(sized(move |size, window, cx| {
                        if panel.read(cx).details_height != size.height {
                            window.on_next_frame(move |window, cx| {
                                panel.update(cx, |panel, cx| {
                                    panel.set_details_height(size.height, window, cx)
                                })
                            });
                        }
                    }))
                    .flex_none()
                    .h(relative(0.5))
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
            }))
    }
}

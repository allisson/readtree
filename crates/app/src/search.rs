//! Search the project (docs/spec.md, C8): the term and the results, in the side panel.

use crate::icons::IconName;
use crate::look::{icon_button, inner_ring};
use crate::{
    changes, icons,
    project::{Place, ProjectView},
    text,
};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Focusable as _, SharedString, Subscription, Task, WeakEntity, Window,
    div, px,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Selectable as _, StyledExt as _, h_flex, v_flex,
};
use readtree_core::{Core, Found, Progress, ProjectId};
use std::sync::Arc;
use std::time::Duration;

/// Results come from many files at once. This draws them together.
const GATHER: Duration = Duration::from_millis(30);

/// One per project, so each keeps its own term.
pub struct SearchPanel {
    view: WeakEntity<ProjectView>,
    core: Arc<Core>,
    project: ProjectId,
    term: Entity<InputState>,
    match_case: bool,
    /// The term of the results on the screen.
    searched: String,
    results: Entity<ListState<Results>>,
    progress: Option<Progress>,
    /// Dropping it stops the search.
    running: Task<()>,
    _subscriptions: [Subscription; 2],
}

struct Results {
    found: Vec<Found>,
    selected: Option<IndexPath>,
    /// The person is using the list from the keyboard.
    focused: bool,
}

impl SearchPanel {
    pub fn new(
        view: WeakEntity<ProjectView>,
        core: Arc<Core>,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let term = cx.new(|cx| InputState::new(window, cx).placeholder(text::search_term()));
        let results = cx.new(|cx| {
            let empty = Results {
                found: vec![],
                selected: None,
                focused: false,
            };
            ListState::new(empty, window, cx)
        });
        // GPUI Kit leaves the list out of the Tab order.
        let _ = results.focus_handle(cx).tab_stop(true);
        let typed = cx.subscribe_in(&term, window, |this, _, event: &InputEvent, window, cx| {
            // Enter searches again, because the files may have changed.
            if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                this.search(window, cx);
            }
        });
        let chosen = cx.subscribe_in(&results, window, |this, _, event, window, cx| {
            if let ListEvent::Confirm(at) = event {
                this.open(*at, window, cx);
            }
        });
        Self {
            view,
            core,
            project,
            term,
            match_case: false,
            searched: String::new(),
            results,
            progress: None,
            running: Task::ready(()),
            _subscriptions: [typed, chosen],
        }
    }

    /// The field keeps its text from when it was created.
    pub fn use_language(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.term.update(cx, |term, cx| {
            term.set_placeholder(text::search_term(), window, cx)
        });
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.term.update(cx, |term, cx| {
            term.focus(window, cx);
            term.select_all(window, cx);
        });
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let term = self.term.read(cx).value();
        if term.is_empty() {
            self.running = Task::ready(());
            self.progress = None;
            self.show(vec![], true, cx);
            return;
        }
        let search = self.core.search(self.project, &term, self.match_case);
        self.running = cx.spawn_in(window, async move |this, cx| {
            let mut first = true;
            loop {
                search.changed().await;
                let (found, progress) = search.take();
                let done = progress.done;
                let shown = this.update(cx, |this, cx| {
                    this.progress = Some(progress);
                    if first {
                        this.searched = term.to_string();
                    }
                    this.show(found, first, cx);
                    cx.notify();
                });
                if done || shown.is_err() {
                    return;
                }
                first = false;
                cx.background_executor().timer(GATHER).await;
            }
        });
    }

    /// The results of the last term stay until there are new ones, so the list does not blink.
    fn show(&mut self, found: Vec<Found>, first: bool, cx: &mut Context<Self>) {
        self.results.update(cx, |list, cx| {
            let results = list.delegate_mut();
            if first {
                results.found.clear();
                results.selected = None;
            }
            results.found.extend(found);
            cx.notify();
        });
    }

    fn open(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let found = &self.results.read(cx).delegate().found;
        let Some((file, hit)) = found
            .get(at.section)
            .and_then(|file| Some((file, file.hits.get(at.row)?)))
        else {
            return;
        };
        let path = file.path.clone();
        let place = Place {
            line: hit.line,
            columns: hit.columns.clone(),
            term: self.searched.clone(),
            match_case: self.match_case,
        };
        // The keyboard stays in the list, to open the next one, like in the tree.
        let _ = self.view.update(cx, |view, cx| {
            view.open_file(path, Some(place), false, window, cx)
        });
    }
}

impl ListDelegate for Results {
    type Item = ListItem;

    fn sections_count(&self, _: &App) -> usize {
        self.found.len()
    }

    fn items_count(&self, section: usize, _: &App) -> usize {
        self.found.get(section).map_or(0, |file| file.hits.len())
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        let file = self.found.get(section)?;
        let (name, full) = (file.path.name(), file.path.to_string());
        let folder = full.strip_suffix(&name).unwrap_or("");
        let folder = folder.trim_end_matches('/').to_string();
        let muted = cx.theme().muted_foreground;
        Some(
            h_flex()
                .px(px(10.))
                // Away from the file above. GPUI Kit gives the same height to all.
                .pt(px(18.))
                .pb_1p5()
                .gap_2()
                .text_size(px(13.))
                .line_height(px(16.))
                .child(icons::file(&name, cx.theme()))
                .child(div().flex_none().font_semibold().child(name))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(folder),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(file.hits.len().to_string()),
                ),
        )
    }

    fn render_item(
        &mut self,
        at: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let hit = self.found.get(at.section)?.hits.get(at.row)?;
        let theme = cx.theme();
        let (before, rest) = hit.excerpt.split_at(hit.marked.start);
        let (marked, after) = rest.split_at(hit.marked.len());
        let marked = div()
            .flex_none()
            .rounded(px(3.))
            .line_height(px(16.))
            .bg(theme.warning.opacity(0.4))
            .child(marked.to_string());
        let number = div()
            .flex_none()
            .min_w(px(20.))
            .text_right()
            .text_color(theme.muted_foreground)
            .child((hit.line + 1).to_string());
        Some(
            changes::row(at, self.selected == Some(at), self.focused, cx).child(
                h_flex()
                    .h(px(28.))
                    .text_size(px(12.))
                    .font_family(theme.mono_font_family.clone())
                    .child(number.mr(px(10.)))
                    .child(div().flex_none().child(before.to_string()))
                    .child(marked)
                    .child(div().min_w_0().truncate().child(after.to_string())),
            ),
        )
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let file = self.found.get(at.section)?;
        let hit = file.hits.get(at.row)?;
        Some(format!("{}:{} {}", file.path, hit.line + 1, hit.excerpt).into())
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        // The line above the list already says it.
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

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = changes::is_focused(&self.results, window, cx);
        let nothing_selected = self.results.update(cx, |list, _| {
            let results = list.delegate_mut();
            results.focused = focused;
            results.selected.is_none()
        });
        let status = self.progress.as_ref().map(text::progress);
        v_flex()
            .size_full()
            .child(
                // `Input` has another `h`, only for one with many lines.
                Styled::h(
                    Input::new(&self.term)
                        .aria_label(text::search_term())
                        .pl_3()
                        .pr(px(5.))
                        .rounded(px(11.))
                        .border(px(1.5))
                        .bg(cx.theme().background)
                        .text_size(px(14.))
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(px(15.))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .suffix(
                            icon_button("match-case", IconName::CaseSensitive, cx)
                                .size(px(28.))
                                .rounded(px(8.))
                                .accessibility_label(text::MATCH_CASE_LABEL)
                                .tooltip(text::match_case())
                                .toggled(self.match_case)
                                .selected(self.match_case)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.match_case = !this.match_case;
                                    this.search(window, cx);
                                })),
                        ),
                    px(38.),
                ),
            )
            .children(status.map(|status| {
                div()
                    .px(px(10.))
                    .pt_3()
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .text_color(cx.theme().muted_foreground)
                    .child(status)
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(9.))
                    .when(focused && nothing_selected, |list| {
                        list.shadow(inner_ring(cx))
                    })
                    .child(List::new(&self.results).size_full()),
            )
    }
}

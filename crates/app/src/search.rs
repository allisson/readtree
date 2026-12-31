//! Search the project, or every open one (docs/spec.md, C8): the term and the results, in the side panel.

use crate::icons::IconName;
use crate::look::{icon_button, inner_ring, tile};
use crate::window::{self, Main};
use crate::{changes, icons, project::Place, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Focusable as _, SharedString, Subscription, Task, WeakEntity, Window,
    div, px, relative, rgb,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Selectable as _, StyledExt as _, h_flex, v_flex,
};
use readtree_core::{Core, Error, Found, Progress, ProjectId, Query};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// Results come from many files at once. This draws them together.
const GATHER: Duration = Duration::from_millis(30);

/// One per project, so each keeps its own term, and one for all of them.
pub struct SearchPanel {
    main: WeakEntity<Main>,
    core: Arc<Core>,
    /// `None` for every open project.
    project: Option<ProjectId>,
    term: Entity<InputState>,
    /// The words that the path of a file must have (C11).
    files: Entity<InputState>,
    match_case: bool,
    regex: bool,
    /// What found the results on the screen.
    searched: Query,
    results: Entity<ListState<Results>>,
    /// Of each project, in the order of the results. Empty without a search.
    progress: Vec<(Rc<Owner>, Progress)>,
    /// Dropping it stops the search.
    running: Task<()>,
    _subscriptions: [Subscription; 3],
}

/// The project of a result.
struct Owner {
    id: ProjectId,
    name: SharedString,
    color: usize,
}

struct Results {
    found: Vec<(Rc<Owner>, Found)>,
    /// Each file says its project.
    everywhere: bool,
    selected: Option<IndexPath>,
    /// The person is using the list from the keyboard.
    focused: bool,
}

impl SearchPanel {
    pub fn new(
        main: WeakEntity<Main>,
        core: Arc<Core>,
        project: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = term_name(project.is_none());
        let term = cx.new(|cx| InputState::new(window, cx).placeholder(name));
        let files = cx.new(|cx| InputState::new(window, cx).placeholder(text::search_files()));
        let results = cx.new(|cx| {
            let empty = Results {
                found: vec![],
                everywhere: project.is_none(),
                selected: None,
                focused: false,
            };
            ListState::new(empty, window, cx)
        });
        // GPUI Kit leaves the list out of the Tab order.
        let _ = results.focus_handle(cx).tab_stop(true);
        let [typed, typed_files] = [&term, &files].map(|field| {
            cx.subscribe_in(field, window, |this, _, event: &InputEvent, window, cx| {
                // Enter searches again, because the files may have changed.
                if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    this.search(window, cx);
                }
            })
        });
        let chosen = cx.subscribe_in(&results, window, |this, _, event, window, cx| {
            if let ListEvent::Confirm(at) = event {
                this.open(*at, window, cx);
            }
        });
        Self {
            main,
            core,
            project,
            term,
            files,
            match_case: false,
            regex: false,
            searched: Query::default(),
            results,
            progress: vec![],
            running: Task::ready(()),
            _subscriptions: [typed, typed_files, chosen],
        }
    }

    /// Each field keeps its text from when it was created.
    pub fn use_language(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = term_name(self.project.is_none());
        self.term
            .update(cx, |term, cx| term.set_placeholder(name, window, cx));
        self.files.update(cx, |files, cx| {
            files.set_placeholder(text::search_files(), window, cx)
        });
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.term.update(cx, |term, cx| {
            term.focus(window, cx);
            term.select_all(window, cx);
        });
    }

    fn query(&self, cx: &App) -> Query {
        Query {
            term: self.term.read(cx).value().to_string(),
            match_case: self.match_case,
            regex: self.regex,
        }
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let query = self.query(cx);
        if query.term.is_empty() {
            self.running = Task::ready(());
            self.start(vec![], query, cx);
            return;
        }
        let owners = self.owners(cx);
        let files = self.files.read(cx).value();
        let core = self.core.clone();
        self.running = cx.spawn_in(window, async move |this, cx| {
            let mut first = true;
            // One at a time, so that the others do not delay the first.
            for owner in &owners {
                let search = core.search(owner.id, query.clone(), &files);
                loop {
                    search.changed().await;
                    let (found, progress) = search.take();
                    let done = progress.done;
                    let invalid = matches!(progress.error, Some(Error::InvalidPattern(_)));
                    let shown = this.update(cx, |this, cx| {
                        if std::mem::take(&mut first) {
                            this.start(owners.clone(), query.clone(), cx);
                        }
                        this.show(owner, found, progress, cx)
                    });
                    match shown {
                        Ok(true) if !done => {}
                        // It is the same in every project.
                        Ok(_) if invalid => return,
                        Ok(_) => break,
                        Err(_) => return,
                    }
                    cx.background_executor().timer(GATHER).await;
                }
            }
        });
    }

    /// Where to search, the one on the screen first.
    fn owners(&self, cx: &App) -> Vec<Rc<Owner>> {
        let projects = self.main.upgrade().map(|main| main.read(cx).in_order());
        let owners = projects.into_iter().flatten().map(|project| {
            let project = project.read(cx);
            Rc::new(Owner {
                id: project.id(),
                name: project.name(),
                color: project.color,
            })
        });
        let here = |owner: &Rc<Owner>| self.project.is_none_or(|id| id == owner.id);
        owners.filter(here).collect()
    }

    /// The results of the last term stay until there are new ones, so the list does not blink.
    fn start(&mut self, owners: Vec<Rc<Owner>>, query: Query, cx: &mut Context<Self>) {
        self.searched = query;
        let waiting = |owner| (owner, Progress::default());
        self.progress = owners.into_iter().map(waiting).collect();
        self.results.update(cx, |list, cx| {
            let results = list.delegate_mut();
            results.found.clear();
            results.selected = None;
            cx.notify();
        });
    }

    /// False if the project closed meanwhile.
    fn show(
        &mut self,
        owner: &Rc<Owner>,
        found: Vec<Found>,
        progress: Progress,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(last) = self.progress.iter_mut().find(|(o, _)| o.id == owner.id) else {
            return false;
        };
        last.1 = progress;
        self.results.update(cx, |list, cx| {
            let found = found.into_iter().map(|file| (owner.clone(), file));
            list.delegate_mut().found.extend(found);
            cx.notify();
        });
        cx.notify();
        true
    }

    /// Takes away what a project that closes has here.
    pub fn forget(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.progress.retain(|(owner, _)| owner.id != project);
        self.results.update(cx, |list, cx| {
            let results = list.delegate_mut();
            let before = results.found.len();
            results.found.retain(|(owner, _)| owner.id != project);
            // Its place is the one of another result now.
            if results.found.len() != before {
                results.selected = None;
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Changes between this project and every open one, with the same term.
    fn change_reach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self
            .main
            .upgrade()
            .and_then(|m| m.read(cx).active().cloned());
        let Some(project) = project else { return };
        let (query, wide) = (self.query(cx), self.project.is_some());
        let files = self.files.read(cx).value();
        self.running = Task::ready(());
        let other = project.update(cx, |project, cx| project.search_wide(wide, window, cx));
        other.update(cx, |other, cx| {
            other.match_case = query.match_case;
            other.regex = query.regex;
            other
                .term
                .update(cx, |term, cx| term.set_value(query.term, window, cx));
            other
                .files
                .update(cx, |field, cx| field.set_value(files, window, cx));
            other.search(window, cx);
            other.focus(window, cx);
        });
    }

    fn status(&self) -> Option<String> {
        let everywhere = self.project.is_none();
        let mut total = Progress {
            done: true,
            ..Progress::default()
        };
        // One with an error says so by itself.
        let mut read = self.progress.iter().filter(|(_, p)| p.error.is_none());
        total.no_files = read.all(|(_, p)| p.no_files);
        let mut errors = vec![];
        for (owner, p) in &self.progress {
            match &p.error {
                Some(e) if everywhere && !matches!(e, Error::InvalidPattern(_)) => {
                    let what = text::cannot_open(Some(&owner.name));
                    errors.push(format!("{what}. {}", text::error(e)));
                }
                Some(e) => total.error = Some(e.clone()),
                None => {}
            }
            total.done &= p.done;
            total.more |= p.more;
            total.hits += p.hits;
            total.files += p.files;
            total.large += p.large;
            total.encoding += p.encoding;
            total.unread += p.unread;
        }
        self.progress.first()?;
        errors.insert(0, text::progress(&total, everywhere));
        Some(errors.join(" "))
    }

    fn open(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let found = &self.results.read(cx).delegate().found;
        let Some((owner, file, hit)) = found
            .get(at.section)
            .and_then(|(owner, file)| Some((owner.id, file, file.hits.get(at.row)?)))
        else {
            return;
        };
        let path = file.path.clone();
        let place = Place::Result {
            line: hit.line,
            columns: hit.columns.clone(),
            term: self.searched.term.clone(),
            match_case: self.searched.match_case,
            regex: self.searched.regex,
        };
        // The keyboard stays in the list, to open the next one, like in the tree.
        if self.project.is_some() {
            let project = self
                .main
                .upgrade()
                .and_then(|m| m.read(cx).active().cloned());
            if let Some(project) = project {
                project.update(cx, |p, cx| {
                    p.open_file(path, Some(place), false, window, cx)
                });
            }
            return;
        }
        let shown = self.main.update(cx, |main, cx| {
            main.open_result(owner, path, place, window, cx)
        });
        // Another project that comes to the screen takes it.
        if shown.is_ok_and(|shown| shown) {
            self.results.focus_handle(cx).focus(window, cx);
        }
    }
}

fn term_name(everywhere: bool) -> &'static str {
    match everywhere {
        true => text::search_everywhere(),
        false => text::search_term(),
    }
}

impl ListDelegate for Results {
    type Item = ListItem;

    fn sections_count(&self, _: &App) -> usize {
        self.found.len()
    }

    fn items_count(&self, section: usize, _: &App) -> usize {
        self.found
            .get(section)
            .map_or(0, |(_, file)| file.hits.len())
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        let (owner, file) = self.found.get(section)?;
        let (name, full) = (file.path.name(), file.path.to_string());
        let folder = full.strip_suffix(&name).unwrap_or("");
        let folder = folder.trim_end_matches('/').to_string();
        let owner = self.everywhere.then(|| {
            let color = rgb(window::COLORS[owner.color % window::COLORS.len()]).into();
            let letter = window::initial(&owner.name);
            h_flex()
                .flex_none()
                .max_w(relative(0.4))
                .gap_1p5()
                .text_size(px(12.))
                .child(tile(letter, color, px(16.), px(5.)).text_size(px(9.5)))
                .child(div().min_w_0().truncate().child(owner.name.clone()))
        });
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
                .children(owner)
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
        let hit = self.found.get(at.section)?.1.hits.get(at.row)?;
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
        let (owner, file) = self.found.get(at.section)?;
        let hit = file.hits.get(at.row)?;
        let project = match self.everywhere {
            true => format!("{}: ", owner.name),
            false => String::new(),
        };
        Some(format!("{project}{}:{} {}", file.path, hit.line + 1, hit.excerpt).into())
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
        let everywhere = self.project.is_none();
        let option = |id, icon, name, on| {
            icon_button(id, icon, cx)
                .size(px(28.))
                .rounded(px(8.))
                .tooltip(name)
                .toggled(on)
                .selected(on)
        };
        let options = h_flex()
            .gap(px(1.))
            .child(
                option(
                    "match-case",
                    IconName::CaseSensitive,
                    text::match_case(),
                    self.match_case,
                )
                .accessibility_label(text::MATCH_CASE_LABEL)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.match_case = !this.match_case;
                    this.search(window, cx);
                })),
            )
            .child(
                option("regex", IconName::Regex, text::use_regex(), self.regex).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.regex = !this.regex;
                        this.search(window, cx);
                    }),
                ),
            )
            .child(
                option(
                    "everywhere",
                    IconName::Layers,
                    text::search_everywhere(),
                    everywhere,
                )
                .on_click(cx.listener(|this, _, window, cx| this.change_reach(window, cx))),
            );
        let field = |state, icon, name| {
            let input = Input::new(state)
                .aria_label(name)
                .pl_3()
                .pr(px(5.))
                .rounded(px(11.))
                .border(px(1.5))
                .bg(cx.theme().background)
                .text_size(px(14.))
                .prefix(
                    Icon::new(icon)
                        .size(px(15.))
                        .text_color(cx.theme().muted_foreground),
                );
            // `Input` has another `h`, only for one with many lines.
            Styled::h(input, px(38.))
        };
        let term = field(&self.term, IconName::Search, term_name(everywhere));
        let files = field(&self.files, IconName::File, text::search_files_label());
        v_flex()
            .size_full()
            .child(term.suffix(options))
            .child(files.mt_1p5())
            .children(self.status().map(|status| {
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

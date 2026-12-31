//! Go to a file of any open project by its name, to a line of it, and to a symbol of the one on the screen
//! (docs/spec.md, C5, N1 and N5).

use crate::look::{key, tile};
use crate::project::{ProjectView, after_drawing};
use crate::symbols::{self, Symbol};
use crate::window::{self, Main};
use crate::{icons, text};
use gpui::prelude::*;
use gpui::{
    Context, Entity, FontWeight, HighlightStyle, SharedString, StyledText, Subscription, Task,
    WeakEntity, Window, div, px, rgb,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, StyledExt as _, WindowExt as _,
    h_flex,
};
use readtree_core::{Core, Line, RelPath, split_line};
use std::sync::Arc;

/// From each project. More than anyone reads: typing another letter is faster.
const MAX_SHOWN: usize = 50;

pub struct GoTo {
    main: WeakEntity<Main>,
    core: Arc<Core>,
    /// The one on the screen comes first.
    projects: Vec<WeakEntity<ProjectView>>,
    /// Only the projects with something to show, so the first result is always in the first group.
    found: Vec<Group>,
    state: Entity<CommandState>,
    name: Entity<InputState>,
    /// What the person typed, without the line and in lower case.
    query: String,
    line: Option<Line>,
    symbols: Symbols,
    /// The ones that show, by their place in `symbols`. `None` while the text is about files.
    found_symbols: Option<Vec<usize>>,
    /// The row that Enter opens.
    chosen: IndexPath,
    /// Reading a list stops without it.
    wanted: Arc<()>,
    reading: Task<()>,
    reading_symbols: Task<()>,
    _typed: Subscription,
}

/// Of the file on the screen.
enum Symbols {
    /// Nobody asked for them since the list opened.
    Unread,
    Reading,
    /// `None` when the app does not know them.
    Read(Option<Arc<[Symbol]>>),
}

struct Group {
    project: WeakEntity<ProjectView>,
    name: SharedString,
    color: usize,
    /// Or why its list could not be read.
    files: Result<Vec<RelPath>, String>,
}

impl GoTo {
    pub fn new(
        main: WeakEntity<Main>,
        core: Arc<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe_in(
            &name,
            window,
            |this, name, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let query = name.read(cx).value();
                    this.find(&query, window, cx);
                }
            },
        );
        Self {
            main,
            core,
            projects: vec![],
            found: vec![],
            state: cx.new(|cx| CommandState::new(window, cx)),
            name,
            query: String::new(),
            line: None,
            symbols: Symbols::Unread,
            found_symbols: None,
            chosen: IndexPath::default(),
            wanted: Arc::new(()),
            reading: Task::ready(()),
            reading_symbols: Task::ready(()),
            _typed: typed,
        }
    }

    pub fn open(
        &mut self,
        projects: &[Entity<ProjectView>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop();
        self.symbols = Symbols::Unread;
        self.projects = projects.iter().map(Entity::downgrade).collect();
        self.name.update(cx, |name, cx| {
            name.set_placeholder(text::go_to_hint(), window, cx);
            name.set_value("", window, cx);
        });
        self.refresh(window, cx);
        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .close_button(false)
                .w(px(622.))
                .margin_top(px(96.))
                .rounded(px(18.))
                .p_0()
                .child(this.clone())
        });
        self.name.update(cx, |name, cx| name.focus(window, cx));

        let (core, projects) = (self.core.clone(), self.projects.clone());
        let wanted = Arc::downgrade(&self.wanted);
        self.reading = cx.spawn_in(window, async move |this, cx| {
            // One at a time, so that the others do not delay the first.
            for project in projects {
                let old = project.read_with(cx, |p, _| p.files_old.then(|| p.id()));
                let Ok(Some(id)) = old else { continue };
                let (core, wanted) = (core.clone(), wanted.clone());
                let files = cx
                    .background_executor()
                    .spawn(async move { core.files(id, &wanted) })
                    .await;
                let _ = project.update(cx, |p, _| p.set_files(files));
                let _ = this.update_in(cx, |this, window, cx| this.refresh(window, cx));
            }
        });
    }

    /// The lists that were not read yet wait for the next time.
    pub fn stop(&mut self) {
        self.reading = Task::ready(());
        self.reading_symbols = Task::ready(());
        self.wanted = Arc::new(());
    }

    /// Finds again after a list changes.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.name.read(cx).value();
        self.find(&query, window, cx);
        self.say_loading(window, cx);
    }

    fn say_loading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut projects = self.projects.iter().filter_map(WeakEntity::upgrade);
        let loading = match self.found_symbols {
            Some(_) => matches!(self.symbols, Symbols::Reading),
            None => projects.any(|p| p.read(cx).files.is_none()),
        };
        self.state
            .update(cx, |state, cx| state.set_loading(loading, window, cx));
    }

    /// It runs in the interface thread, so Enter never opens a result of the previous text. With 65,701
    /// files it takes up to 9 ms.
    fn find(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.found.clear();
        let query = query.trim();
        let was_symbols = self.found_symbols.take().is_some();
        if let Some(name) = query.strip_prefix('@') {
            self.find_symbols(name, window, cx);
        }
        if was_symbols != self.found_symbols.is_some() {
            self.say_loading(window, cx);
        }
        if self.found_symbols.is_some() {
            return;
        }
        // A name can also end like a line.
        let is_name = |p: &WeakEntity<ProjectView>| {
            let project = p.upgrade();
            let files = project.as_ref().and_then(|p| p.read(cx).files.as_ref());
            files.is_some_and(|f| f.as_ref().is_ok_and(|f| !f.find(query, 1).is_empty()))
        };
        let split = split_line(query).filter(|_| !self.projects.iter().any(is_name));
        let (query, line) = split.map_or((query, None), |(name, line)| (name, Some(line)));
        self.line = line;
        self.query = query.to_lowercase();
        // Without a name, it is a line of the file on the screen.
        let only_line = line.is_some() && query.is_empty();
        for project in self.projects.iter().filter_map(WeakEntity::upgrade) {
            let view = project.read(cx);
            let files = match &view.files {
                _ if only_line => Ok(view.file().into_iter().cloned().collect()),
                // The next ones wait, so that nothing comes in above what the person reads.
                None => break,
                Some(Ok(files)) => Ok(files.find(query, MAX_SHOWN).into_iter().cloned().collect()),
                Some(Err(e)) => Err(text::error(e)),
            };
            if files.as_ref().is_ok_and(Vec::is_empty) {
                continue;
            }
            self.found.push(Group {
                project: project.downgrade(),
                name: view.name(),
                color: view.color,
                files,
            });
        }
        self.select(IndexPath::new(self.heading_rows()), window, cx);
    }

    fn select(&mut self, first: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = first;
        self.state.update(cx, |state, cx| {
            state.set_selected_index(Some(first), window, cx)
        });
        cx.notify();
        // GPUI Kit refuses a row that is not drawn yet, such as when the list was empty.
        let this = cx.weak_entity();
        after_drawing(window, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                let first = this.chosen;
                this.state.update(cx, |state, cx| {
                    if state.selected_index().is_none() {
                        state.set_selected_index(Some(first), window, cx);
                    }
                })
            });
        });
    }

    fn find_symbols(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Symbols::Unread = self.symbols {
            self.read_symbols(window, cx);
        }
        self.query = query.trim().to_lowercase();
        let words: Vec<_> = self.query.split_whitespace().collect();
        let is_wanted = |symbol: &Symbol| {
            let name = symbol.name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        };
        let all = match &self.symbols {
            Symbols::Read(Some(all)) => &all[..],
            _ => &[],
        };
        let found = all.iter().enumerate().filter(|(_, s)| is_wanted(s));
        self.found_symbols = Some(found.map(|(ix, _)| ix).collect());
        self.select(IndexPath::default(), window, cx);
    }

    /// Once for each time that the list opens, because the file does not change under it.
    fn read_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.projects.first().and_then(WeakEntity::upgrade);
        let source = project.and_then(|p| p.read(cx).symbol_source(cx));
        let Some((language, source)) = source else {
            self.symbols = Symbols::Read(None);
            return;
        };
        self.symbols = Symbols::Reading;
        let read = cx.background_spawn(async move { symbols::of(language, &source.to_string()) });
        self.reading_symbols = cx.spawn_in(window, async move |this, cx| {
            let read = read.await.map(Arc::from);
            let _ = this.update_in(cx, |this, window, cx| {
                this.symbols = Symbols::Read(read);
                this.refresh(window, cx);
            });
        });
    }

    /// The name of the project is a row that nobody chooses, because GPUI Kit draws only text in the ones
    /// of its groups.
    fn heading_rows(&self) -> usize {
        usize::from(self.projects.len() > 1)
    }

    fn choose(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(found) = &self.found_symbols {
            let Symbols::Read(Some(all)) = &self.symbols else {
                return;
            };
            let (all, ix) = (all.clone(), found.get(at.row).copied());
            if let Some(symbol) = ix.and_then(|ix| all.get(ix)) {
                window.close_dialog(cx);
                let _ = self
                    .main
                    .update(cx, |main, cx| main.go_to_symbol(symbol, window, cx));
            }
            return;
        }
        let Some(group) = self.found.get(at.section) else {
            return;
        };
        let path = group
            .files
            .as_ref()
            .ok()
            .and_then(|f| f.get(at.row.checked_sub(self.heading_rows())?));
        let (Some(path), Some(project)) = (path.cloned(), group.project.upgrade()) else {
            return;
        };
        window.close_dialog(cx);
        let line = self.line;
        let _ = self.main.update(cx, |main, cx| {
            main.open_file(&project, path, line, window, cx)
        });
    }
}

impl Render for GoTo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query.clone();
        let item = |path: &RelPath, chosen: bool| {
            let (name, full) = (path.name(), path.to_string());
            let folder = full.strip_suffix(&name).unwrap_or("");
            let folder = folder.trim_end_matches('/').to_string();
            // The search also finds letters that are not together, which stay without a mark.
            let found = name.to_ascii_lowercase().find(&query);
            let found = found.filter(|_| !query.is_empty());
            let found = found.map(|start| start..start + query.len());
            CommandItem::new().label(full).child(move |_, cx| {
                let theme = cx.theme();
                let mark = HighlightStyle {
                    color: Some(theme.blue),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                };
                let marks = found.clone().map(|found| (found, mark));
                let text = StyledText::new(name.clone()).with_highlights(marks);
                h_flex()
                    .w_full()
                    .h(px(30.))
                    .px_1()
                    .gap(px(10.))
                    .text_size(px(14.))
                    .child(icons::file(&name, theme))
                    .child(
                        div()
                            .flex_none()
                            .when(chosen, |name| name.font_semibold())
                            .child(text),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(theme.muted_foreground)
                            .child(folder.clone()),
                    )
                    .when(chosen, |row| row.child(key(text::ENTER, cx)))
            })
        };
        let empty = match (&self.found_symbols, &self.symbols) {
            (None, _) => text::no_file_found(),
            (Some(_), Symbols::Read(None)) => text::no_symbols_here(),
            (Some(_), Symbols::Read(Some(_))) => text::no_symbol_found(),
            (Some(_), _) => text::finding_symbols(),
        };
        let symbols = self.found_symbols.as_ref().map(|found| {
            let all = match &self.symbols {
                Symbols::Read(Some(all)) => &all[..],
                _ => &[],
            };
            let rows = found.iter().filter_map(|&ix| all.get(ix)).enumerate();
            CommandGroup::new().items(
                rows.map(|(row, symbol)| symbol_item(symbol, self.chosen == IndexPath::new(row))),
            )
        });
        let headings = self.heading_rows();
        let groups = self.found.iter().enumerate().map(|(section, found)| {
            let mut group = CommandGroup::new();
            if headings > 0 {
                let (name, color) = (found.name.clone(), found.color);
                let heading = CommandItem::new().label(name.clone()).disabled(true);
                group = group.item(heading.child(move |_, cx| {
                    let letter = window::initial(&name);
                    let color = rgb(window::COLORS[color % window::COLORS.len()]).into();
                    h_flex()
                        .w_full()
                        .h(px(22.))
                        .px_1()
                        .gap_2()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(cx.theme().muted_foreground)
                        .child(tile(letter, color, px(18.), px(6.)).text_size(px(10.)))
                        .child(name.clone())
                }));
            }
            match &found.files {
                Ok(files) => group.items(files.iter().enumerate().map(|(row, path)| {
                    let at = IndexPath::new(row + headings).section(section);
                    item(path, self.chosen == at)
                })),
                Err(e) => group.item(CommandItem::new().label(e.clone()).disabled(true)),
            }
        });
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        let name = self.name.clone();
        let command = Command::new(&self.state)
            .bordered(false)
            // Or its corners would show around the ones of the dialog.
            .rounded(px(18.))
            .filterable(false)
            // Its own field is smaller.
            .searchable(false)
            .header(move |_, _, cx| {
                h_flex()
                    .h(px(60.))
                    .px_5()
                    .gap_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Icon::new(IconName::Search)
                            .size(px(19.))
                            .flex_none()
                            .text_color(cx.theme().blue),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&name)
                                .aria_label(text::go_to_file())
                                .appearance(false)
                                .p_0()
                                .text_size(px(18.)),
                        ),
                    )
                    .child(key(text::ESCAPE, cx))
            })
            .footer(|_, _, cx| {
                let one =
                    |keys: &'static str, what| h_flex().gap_1().child(key(keys, cx)).child(what);
                h_flex()
                    .px_5()
                    .py(px(10.))
                    .gap(px(18.))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(one(text::UP_DOWN, text::choose()))
                    .child(one(text::ENTER, text::open()))
            })
            .empty(move |_, _, _| div().p_4().child(empty))
            .on_select(move |at, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.chosen = at;
                    cx.notify();
                });
            })
            .on_confirm(move |at, window, cx| {
                let _ = that.update(cx, |this, cx| this.choose(at, window, cx));
            });
        let command = match symbols {
            Some(symbols) => command.group(symbols),
            None => groups.fold(command, Command::group),
        };
        // The row that `select` chose shows before GPUI Kit accepts it, and Enter would do nothing.
        div()
            .capture_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.state.read(cx).selected_index().is_none() {
                    cx.stop_propagation();
                    this.choose(this.chosen, window, cx);
                }
            }))
            .child(command)
    }
}

fn symbol_item(symbol: &Symbol, chosen: bool) -> CommandItem {
    let name = SharedString::from(symbol.name.clone());
    let (kind, line) = ((symbol.kind)(), symbol.line.line + 1);
    let label = format!("{name}, {kind}, {line}");
    CommandItem::new().label(label).child(move |_, cx| {
        let muted = cx.theme().muted_foreground;
        h_flex()
            .w_full()
            .h(px(30.))
            .px_1()
            .gap(px(10.))
            .text_size(px(14.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(chosen, |name| name.font_semibold())
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex_grow(1.)
                    .flex_shrink(0.)
                    .text_size(px(12.5))
                    .text_color(muted)
                    .child(kind),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.5))
                    .text_color(muted)
                    .child(line.to_string()),
            )
            .when(chosen, |row| row.child(key(text::ENTER, cx)))
    })
}

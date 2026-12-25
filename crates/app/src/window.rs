//! The window: the file tree, the open file and the footer.

use crate::{go_to::GoTo, language, picker, search::SearchPanel, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Pixels, SharedString,
    Subscription, Task, Window, actions, div, px, relative,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, RopeExt as _};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, Theme, ThemeMode, h_flex, v_flex,
};
use readtree_core::{
    Changes, Core, Entry, Error, Kind, ProjectId, RelPath, Settings, TEXT_SIZES, Theme as Choice,
    Watch,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

actions!(
    readtree,
    [
        Quit,
        OpenProject,
        GoToFile,
        FindInFile,
        SearchProject,
        ToggleSide,
        NextPanel,
        PreviousPanel
    ]
);

/// Over this size a file opens without colors (docs/spec.md, section 6).
const MAX_COLORED_BYTES: usize = 5 * 1024 * 1024;

/// A program often changes many files at once. This waits for the others before it reads again.
const SETTLE: Duration = Duration::from_millis(100);

/// How much one press of an arrow key moves the divider between the panels.
const DIVIDER_STEP: Pixels = px(20.);

/// A file or folder already listed. Its place in `Main::nodes` is its id in the tree.
struct Node {
    entry: Entry,
    expanded: bool,
    children: Option<Result<Vec<usize>, Error>>,
}

enum Shown {
    Nothing,
    /// With an error, the file could not be read again and this is its last content.
    File(RelPath, Entity<EditorState>, Option<Error>),
    /// The name of the file, or `None` when it is the project that did not open.
    Problem(Option<SharedString>, Error),
}

/// Where a result of the project search is in its file.
pub struct Place {
    /// Starts at zero.
    pub line: usize,
    /// In bytes.
    pub columns: Range<usize>,
    pub term: String,
    pub match_case: bool,
}

pub struct Main {
    core: Arc<Core>,
    project: Option<ProjectId>,
    /// The project folder is the first one.
    nodes: Vec<Node>,
    tree: Entity<TreeState>,
    file: Option<RelPath>,
    /// `file` may be a large one: the person agreed to it, or it grew after it opened.
    large: bool,
    shown: Shown,
    /// Dropping it cancels the file that was still opening.
    opening: Task<()>,
    /// Empty until the watch starts, which takes time in a large project.
    watch: Option<Arc<Watch>>,
    /// Dropping it stops the watch.
    watching: Task<()>,
    go_to: Option<Entity<GoTo>>,
    search: Option<Entity<SearchPanel>>,
    /// The side panel shows the search, and not the files.
    searching: bool,
    side_hidden: bool,
    panels: Entity<ResizableState>,
    divider: FocusHandle,
    /// Why the last change of the settings was not saved.
    not_saved: Option<Error>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl Main {
    pub fn new(
        core: Arc<Core>,
        opened: Vec<Result<ProjectId, Error>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let tree = cx.new(|cx| TreeState::new(cx));
            // GPUI Kit leaves the tree out of the Tab order.
            let _ = tree.focus_handle(cx).tab_stop(true);
            let events = cx.subscribe_in(&tree, window, Self::on_tree_event);
            let active = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if window.is_window_active() {
                    // On macOS and Windows, GPUI Kit reads it only when the app opens.
                    gpui_kit::base::apply_system_reduce_motion(cx);
                }
                if let Some(watch) = this.watch.as_ref().filter(|w| w.is_partial())
                    && window.is_window_active()
                {
                    watch.refresh();
                }
            });
            let settings = core.settings();
            apply_theme(settings.theme, window, cx);
            Theme::update(cx, |theme| {
                theme.mono_font_size = px(settings.text_size.into());
            });
            let appearance = cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
                // With another choice this changes nothing, except what the button offers next.
                apply_theme(this.core.settings().theme, window, cx);
                cx.notify();
            });
            let mut main = Self {
                core,
                project: None,
                nodes: vec![],
                tree,
                file: None,
                large: false,
                shown: Shown::Nothing,
                opening: Task::ready(()),
                watch: None,
                watching: Task::ready(()),
                go_to: None,
                search: None,
                searching: false,
                side_hidden: false,
                panels: cx.new(|_| ResizableState::default()),
                divider: cx.focus_handle().tab_stop(true),
                not_saved: None,
                focus: cx.focus_handle(),
                _subscriptions: [events, active, appearance],
            };
            main.focus.focus(window, cx);
            // shortcut: one project at a time, so the last folder wins. Phase 2 keeps them all.
            if let Some(last) = opened.into_iter().next_back() {
                main.set_project(last, window, cx);
            }
            main
        })
    }

    fn set_project(
        &mut self,
        opened: Result<ProjectId, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        self.opening = Task::ready(());
        self.file = None;
        let id = match opened {
            Ok(id) => id,
            Err(e) => {
                self.shown = Shown::Problem(None, e);
                // The keyboard may be in the file that was on the screen.
                self.focus_content(window, cx);
                return;
            }
        };
        self.project = Some(id);
        self.go_to = None;
        self.search = None;
        self.searching = false;
        self.side_hidden = false;
        self.shown = Shown::Nothing;
        let (name, path) = (self.core.name(id), RelPath::root());
        let kind = Kind::Folder;
        self.nodes = vec![Node {
            entry: Entry {
                name,
                path,
                kind,
                ignored: false,
            },
            expanded: true,
            children: None,
        }];
        self.load(0, window, cx);
        self.start_watch(id, window, cx);
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    fn start_watch(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        self.watch = None;
        let core = self.core.clone();
        self.watching = cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let start = background.spawn({
                let core = core.clone();
                async move { Arc::new(core.watch(project)) }
            });
            let watch = start.await;
            let _ = this.update(cx, |this, cx| {
                this.watch = Some(watch.clone());
                cx.notify();
            });
            loop {
                watch.changed().await;
                background.timer(SETTLE).await;
                let changes = watch.take();
                let Ok((folders, file, large)) = this.update(cx, |this, cx| {
                    // The watch may have found its limit now.
                    cx.notify();
                    let mut folders = vec![];
                    this.changed_folders(0, &changes, &mut folders);
                    (folders, this.file.clone(), this.large)
                }) else {
                    return;
                };
                let core = core.clone();
                let read = background.spawn(async move {
                    let list = |(ix, path)| (ix, core.list(project, &path));
                    let listed: Vec<_> = folders.into_iter().map(list).collect();
                    let read = file.and_then(|file| {
                        let read = core.read_changed(project, &changes, &file, large)?;
                        Some((file, read))
                    });
                    (listed, read)
                });
                let (listed, read) = read.await;
                let updated = this.update_in(cx, |this, window, cx| {
                    let mut different = false;
                    for (ix, listed) in listed {
                        different |= this.set_children(ix, listed);
                    }
                    if different {
                        this.refresh_tree(cx);
                    }
                    if let Some((file, read)) = read.filter(|(f, _)| this.file.as_ref() == Some(f))
                    {
                        this.show(file, read, window, cx);
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        });
    }

    /// The folders already listed that `changes` reach, from `ix` down.
    fn changed_folders(&self, ix: usize, changes: &Changes, found: &mut Vec<(usize, RelPath)>) {
        let Node {
            entry,
            expanded,
            children,
        } = &self.nodes[ix];
        // One without children may be loading a list that is already old.
        if (children.is_some() || *expanded) && changes.in_folder(&entry.path) {
            found.push((ix, entry.path.clone()));
        }
        for &child in children.iter().flatten().flatten() {
            self.changed_folders(child, changes, found);
        }
    }

    fn on_open_project(&mut self, _: &OpenProject, window: &mut Window, cx: &mut Context<Self>) {
        let opened = picker::open_project(self.core.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(opened) = opened.await {
                let _ = this.update_in(cx, |this, w, cx| this.set_project(opened, w, cx));
            }
        })
        .detach();
    }

    fn on_go_to_file(&mut self, _: &GoToFile, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project else { return };
        let (main, core) = (cx.weak_entity(), self.core.clone());
        let go_to = self
            .go_to
            .get_or_insert_with(|| cx.new(|cx| GoTo::new(main, core, project, window, cx)));
        go_to.update(cx, |go_to, cx| go_to.open(window, cx));
    }

    fn on_find_in_file(&mut self, _: &FindInFile, _: &mut Window, cx: &mut Context<Self>) {
        if let Shown::File(_, state, _) = &self.shown {
            state.update(cx, |state, cx| state.open_search(false, cx));
        }
    }

    fn on_search_project(
        &mut self,
        _: &SearchProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_some() {
            self.searching = true;
            self.side_hidden = false;
            let panel = self.search_panel(window, cx);
            panel.update(cx, |panel, cx| panel.focus(window, cx));
            cx.notify();
        }
    }

    fn on_toggle_side(&mut self, _: &ToggleSide, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        self.side_hidden = !self.side_hidden;
        if self.side_hidden {
            // The keyboard may be in the panel, and shortcuts stop working if its place goes away.
            self.focus_content(window, cx);
        }
        cx.notify();
    }

    /// With the mouse, GPUI Kit moves the divider. This is for the keyboard.
    fn on_divider_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = match event.keystroke.key.as_str() {
            "left" => -DIVIDER_STEP,
            "right" => DIVIDER_STEP,
            _ => return,
        };
        cx.stop_propagation();
        self.panels.update(cx, |panels, cx| {
            if let Some(&size) = panels.sizes().first() {
                panels.resize_panel(0, size + step, window, cx);
            }
        });
    }

    fn focus_content(&self, window: &mut Window, cx: &mut App) {
        let content = match &self.shown {
            Shown::File(_, state, _) => state.focus_handle(cx),
            _ => self.focus.clone(),
        };
        content.focus(window, cx);
    }

    /// Uses the settings from now on, and saves them.
    fn change_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.core.set_settings(settings);
        let core = self.core.clone();
        let save = cx.background_spawn(async move { core.save_settings() });
        cx.spawn(async move |this, cx| {
            let saved = save.await;
            let _ = this.update(cx, |this, cx| {
                this.not_saved = saved.err();
                cx.notify();
            });
        })
        .detach();
    }

    fn change_text_size(&mut self, by: i8, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = self.core.settings();
        let size = settings.text_size.saturating_add_signed(by);
        if !TEXT_SIZES.contains(&size) {
            return;
        }
        settings.text_size = size;
        self.change_settings(settings, cx);
        let (old, new) = (cx.theme().mono_font_size, px(size.into()));
        Theme::update(cx, |theme| theme.mono_font_size = new);
        if let Shown::File(_, state, _) = &self.shown {
            // The same line stays at the top. The editor rounds the height of a line, 1.5 times the size.
            let height = |size: Pixels| (size * 1.5).round();
            let mut scroll = state.read(cx).scroll_offset();
            scroll.y *= height(new) / height(old);
            let state = state.clone();
            state.update(cx, |state, cx| state.set_scroll_offset(scroll, cx));
            // Near the end, the first call stops at the old height of the text.
            after_drawing(window, move |_, cx| {
                // After another change, only the last one is right.
                if cx.theme().mono_font_size == new {
                    state.update(cx, |state, cx| state.set_scroll_offset(scroll, cx));
                }
            });
        }
    }

    fn switch_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = self.core.settings();
        settings.theme = next_theme(
            settings.theme,
            ThemeMode::from(window.appearance()).is_dark(),
        );
        apply_theme(settings.theme, window, cx);
        self.change_settings(settings, cx);
        cx.notify();
    }

    fn search_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchPanel> {
        let project = self.project.expect("the panel shows only with a project");
        let (main, core) = (cx.weak_entity(), self.core.clone());
        self.search
            .get_or_insert_with(|| cx.new(|cx| SearchPanel::new(main, core, project, window, cx)))
            .clone()
    }

    fn on_tree_event(
        &mut self,
        _: &Entity<TreeState>,
        event: &TreeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (TreeEvent::Expanded(id) | TreeEvent::Collapsed(id)) = event;
        let Some(ix) = node_index(id) else { return };
        self.nodes[ix].expanded = matches!(event, TreeEvent::Expanded(_));
        // After an error, opening the folder again tries again.
        if self.nodes[ix].expanded && !matches!(self.nodes[ix].children, Some(Ok(_))) {
            self.load(ix, window, cx);
        }
    }

    /// Lists one folder outside the interface thread.
    fn load(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project else { return };
        let (core, path) = (self.core.clone(), self.nodes[ix].entry.path.clone());
        let listed = cx
            .background_executor()
            .spawn(async move { core.list(project, &path) });
        cx.spawn_in(window, async move |this, cx| {
            let listed = listed.await;
            let _ = this.update(cx, |this, cx| {
                // Another project may have opened meanwhile, or the same folder may have loaded twice.
                let loaded = |n: &Node| matches!(n.children, Some(Ok(_)));
                if this.project != Some(project) || this.nodes.get(ix).is_none_or(loaded) {
                    return;
                }
                if this.set_children(ix, listed) {
                    this.refresh_tree(cx);
                }
            });
        })
        .detach();
    }

    /// Keeps the nodes that are still there, with what is open inside them. False if nothing is different.
    ///
    /// shortcut: a node that goes away stays in `nodes`, unused, until another project opens. Reuse its
    /// place if a folder that changes all day ever takes too much memory.
    fn set_children(&mut self, ix: usize, listed: Result<Vec<Entry>, Error>) -> bool {
        let old = self.nodes[ix].children.take();
        let mut different = old.is_none();
        let children = match (listed, old) {
            (Ok(entries), old) => {
                let old = old
                    .and_then(Result::ok)
                    .inspect(|old| different |= old.len() != entries.len());
                different |= old.is_none();
                let old = old.unwrap_or_default();
                let mut by_path: HashMap<_, _> = old
                    .iter()
                    .map(|&ix| (self.nodes[ix].entry.path.clone(), ix))
                    .collect();
                let mut children = Vec::with_capacity(entries.len());
                for entry in entries {
                    let is_folder = |kind| kind == Kind::Folder;
                    let kept = by_path.remove(&entry.path).filter(|&ix| {
                        is_folder(self.nodes[ix].entry.kind) == is_folder(entry.kind)
                    });
                    children.push(match kept {
                        Some(ix) => {
                            different |= self.nodes[ix].entry != entry;
                            self.nodes[ix].entry = entry;
                            ix
                        }
                        None => {
                            self.nodes.push(Node {
                                entry,
                                expanded: false,
                                children: None,
                            });
                            self.nodes.len() - 1
                        }
                    });
                }
                different |= children != old;
                Ok(children)
            }
            (Err(e), old) => {
                different |= !matches!(old, Some(Err(old)) if old == e);
                Err(e)
            }
        };
        self.nodes[ix].children = Some(children);
        different
    }

    fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        let items = self.items(0);
        self.tree.update(cx, |tree, cx| {
            let (selected, at) = (tree.selected_item().cloned(), tree.selected_index());
            tree.set_items(items, cx);
            tree.set_selected_item(selected.as_ref(), cx);
            // The selected one went away, so the keyboard goes on from the same place.
            if let Some(at) = at.filter(|_| tree.selected_index().is_none()) {
                let near = (0..=at).rev().find(|&ix| tree.entry(ix).is_some());
                tree.set_selected_index(near, cx);
            }
        });
        cx.notify();
    }

    fn items(&self, ix: usize) -> Vec<TreeItem> {
        let message =
            |text: String| vec![TreeItem::new(format!("message-{ix}"), text).disabled(true)];
        match &self.nodes[ix].children {
            None => vec![],
            Some(Err(e)) => message(text::error(e)),
            Some(Ok(children)) if children.is_empty() => message(text::EMPTY_FOLDER.into()),
            Some(Ok(children)) => children.iter().map(|&ix| self.item(ix)).collect(),
        }
    }

    fn item(&self, ix: usize) -> TreeItem {
        let node = &self.nodes[ix];
        TreeItem::new(ix.to_string(), node.entry.name.clone())
            .folder(node.entry.kind == Kind::Folder)
            .expanded(node.expanded)
            .children(self.items(ix))
    }

    fn on_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.tree.read(cx).selected_item().map(|i| i.id.clone());
        if let Some(ix) = selected.and_then(|id| node_index(&id)) {
            self.open_node(ix, window, cx);
        }
    }

    fn open_node(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.nodes[ix].entry;
        if entry.kind != Kind::Folder {
            self.open_file(entry.path.clone(), None, false, window, cx);
        }
    }

    /// `focus` moves the keyboard to the file. From the tree it stays there, to open the next one.
    pub fn open_file(
        &mut self,
        path: RelPath,
        place: Option<Place>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project else { return };
        if self.file.as_ref() != Some(&path) {
            self.file = Some(path.clone());
            self.large = false;
        }
        let (core, file, large) = (self.core.clone(), path.clone(), self.large);
        let read = cx
            .background_executor()
            .spawn(async move { core.read(project, &file, large) });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.show(path, read, window, cx);
                if let (Some(place), Shown::File(_, state, _)) = (place, &this.shown) {
                    go_to_place(state.clone(), place, window);
                }
                if focus {
                    this.focus_content(window, cx);
                }
            });
        });
        cx.notify();
    }

    fn open_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.file.clone() {
            self.large = true;
            self.open_file(file, None, true, window, cx);
        }
    }

    /// If the file is already on the screen, it keeps its place and, after an error, its last content.
    fn show(
        &mut self,
        path: RelPath,
        read: Result<String, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        self.large |= read.is_ok();
        if let Shown::File(shown, state, problem) = &mut self.shown
            && *shown == path
        {
            *problem = match read {
                Ok(text) => {
                    state.update(cx, |state, cx| replace_text(state, text, window, cx));
                    None
                }
                Err(e) => Some(e),
            };
            return;
        }
        let name = path.name();
        self.shown = match read {
            Ok(text) => {
                let state = cx.new(|cx| {
                    let colors = text.len() <= MAX_COLORED_BYTES;
                    let language = if colors { language::of(&name) } else { "text" };
                    EditorState::new(window, cx)
                        .language(language)
                        .line_number(true)
                        .soft_wrap(false)
                        .searchable(true)
                        .default_value(text)
                });
                show_first_match(&state, cx);
                Shown::File(path, state, None)
            }
            Err(e) => Shown::Problem(Some(name.into()), e),
        };
    }

    fn row(&self, ix: usize, entry: &TreeEntry, selected: bool, main: Entity<Self>) -> ListItem {
        let indent = px(8. + 14. * entry.depth() as f32);
        let row = ListItem::new(ix).selected(selected).pl(indent).py_0p5();
        let label = div().truncate().text_sm().child(entry.item().label.clone());
        let Some(node_ix) = node_index(&entry.item().id) else {
            return row.child(label.italic().opacity(0.7));
        };
        let entry_shown = &self.nodes[node_ix].entry;
        let (icon, note) = match entry_shown.kind {
            Kind::Folder if entry.is_expanded() => (IconName::FolderOpen, None),
            Kind::Folder => (IconName::Folder, None),
            Kind::File | Kind::Special => (IconName::File, None),
            Kind::LinkToFile => (IconName::File, Some(text::LINK)),
            Kind::LinkToFolder => (IconName::Folder, Some(text::LINK)),
            Kind::LinkOutside => (IconName::ExternalLink, Some(text::LINK_OUTSIDE)),
            Kind::LinkBroken => (IconName::TriangleAlert, Some(text::LINK_BROKEN)),
        };
        let note = note.map(|n| div().flex_none().text_xs().opacity(0.7).child(n));
        row.child(
            h_flex()
                .gap_1p5()
                .when(entry_shown.ignored, |row| row.opacity(0.5))
                .child(Icon::new(icon).size_4())
                .child(label)
                .children(note),
        )
        .on_click(move |_, window, cx| {
            main.update(cx, |main, cx| main.open_node(node_ix, window, cx))
        })
    }

    fn message(
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        cx: &App,
    ) -> gpui::Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(div().text_lg().child(title.into()))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(body.into()),
            )
    }

    fn top_bar(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let button = |id, icon| Button::new(id).ghost().small().icon(icon);
        let theme = self.core.settings().theme;
        let theme_icon = match theme {
            Choice::System => IconName::Palette,
            Choice::Light => IconName::Sun,
            Choice::Dark => IconName::Moon,
        };
        let system_dark = ThemeMode::from(window.appearance()).is_dark();
        let next = match next_theme(theme, system_dark) {
            Choice::System => text::USE_SYSTEM,
            Choice::Light => text::USE_LIGHT,
            Choice::Dark => text::USE_DARK,
        };
        let resize =
            |by| cx.listener(move |this, _, window, cx| this.change_text_size(by, window, cx));
        let name = self.nodes.first().map(|n| n.entry.name.clone());
        let has_project = self.project.is_some();
        h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(has_project, |bar| {
                bar.child(
                    button("toggle-side", IconName::PanelLeft)
                        .tooltip_with_action(text::TOGGLE_SIDE, &ToggleSide, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSide), cx)),
                )
            })
            .child(div().flex_1().min_w_0().truncate().text_sm().children(name))
            .when(has_project, |bar| {
                bar.child(
                    Button::new("go-to-file")
                        .outline()
                        .small()
                        .label(text::GO_TO_FILE)
                        .tooltip_with_action(text::GO_TO_FILE, &GoToFile, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(GoToFile), cx)),
                )
            })
            .child(
                Button::new("smaller-text")
                    .ghost()
                    .small()
                    .label(text::SMALLER_TEXT_LABEL)
                    .tooltip(text::SMALLER_TEXT)
                    .on_click(resize(-1)),
            )
            .child(
                Button::new("larger-text")
                    .ghost()
                    .small()
                    .label(text::LARGER_TEXT_LABEL)
                    .tooltip(text::LARGER_TEXT)
                    .on_click(resize(1)),
            )
            .child(
                button("theme", theme_icon)
                    .tooltip(next)
                    .on_click(cx.listener(|this, _, window, cx| this.switch_theme(window, cx))),
            )
    }

    fn content(&self, cx: &Context<Self>) -> gpui::Div {
        let open_project = || {
            Button::new("open-project")
                .primary()
                .label(text::OPEN_PROJECT)
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx))
        };
        match &self.shown {
            Shown::Nothing if self.project.is_none() => {
                Self::message(text::NO_PROJECT, text::NO_PROJECT_HINT, cx).child(open_project())
            }
            Shown::Nothing => Self::message(text::NO_FILE, text::NO_FILE_HINT, cx),
            Shown::Problem(Some(name), e @ Error::Large(_)) => {
                Self::message(text::large_file(name), text::error(e), cx).child(
                    Button::new("open-anyway")
                        .label(text::OPEN_ANYWAY)
                        .on_click(cx.listener(|this, _, window, cx| this.open_anyway(window, cx))),
                )
            }
            Shown::Problem(name, e) => {
                Self::message(text::cannot_open(name.as_deref()), text::error(e), cx)
                    .when(name.is_none(), |message| message.child(open_project()))
            }
            Shown::File(_, state, problem) => v_flex()
                .size_full()
                .children(problem.as_ref().map(|e| {
                    let text = format!("{} {}", text::LAST_CONTENT, text::error(e));
                    Alert::warning("last-content", text).banner()
                }))
                .child(
                    div().flex_1().min_h_0().child(
                        Editor::new(state)
                            .readonly(true)
                            .appearance(false)
                            .h(relative(1.)),
                    ),
                ),
        }
    }
}

fn apply_theme(theme: Choice, window: &mut Window, cx: &mut App) {
    match theme {
        Choice::System => Theme::sync_system_appearance(Some(window), cx),
        Choice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        Choice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }
}

/// From the system theme, the first click always changes the colors, and the third comes back to it.
fn next_theme(now: Choice, system_dark: bool) -> Choice {
    match (now, system_dark) {
        (Choice::System, true) | (Choice::Dark, false) => Choice::Light,
        (Choice::System, false) | (Choice::Light, true) => Choice::Dark,
        (Choice::Light, false) | (Choice::Dark, true) => Choice::System,
    }
}

/// Puts the new text without moving the page, and leaves the cursor in the same line and column.
fn replace_text(
    state: &mut EditorState,
    text: String,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    if state.value() == text {
        return;
    }
    let (scroll, cursor) = (state.scroll_offset(), state.cursor_position());
    state.set_value(text, window, cx);
    // `set_cursor_position` would also take the keyboard from the tree.
    let cursor = state.text().position_to_offset(&cursor);
    state.set_selected_range(cursor..cursor, cx);
    state.set_scroll_offset(scroll, cx);
}

/// Scrolls to a result and highlights it. The file may have changed after the search.
fn go_to_place(state: Entity<EditorState>, place: Place, window: &mut Window) {
    // The editor only scrolls after it is drawn once.
    after_drawing(window, move |window, cx| {
        let keep = window.focused(cx);
        let start = state.update(cx, |state, cx| {
            let size = state.text().len();
            let line = state.text().line_start_offset(place.line).min(size);
            let [start, end] = [place.columns.start, place.columns.end].map(|c| line + c);
            // This scrolls, and also takes the keyboard.
            let cursor = state.text().offset_to_position(start.min(size));
            state.set_cursor_position(cursor, window, cx);
            state.set_selected_range(start.min(size)..end.min(size), cx);
            start
        });
        if let Some(keep) = keep {
            keep.focus(window, cx);
        }
        // Highlights every match. The current one starts as the first on the screen, so by now this one
        // is only a few away, even in a file with many.
        after_drawing(window, move |_, cx| {
            state.update(cx, |state, cx| {
                state.set_search_query("", !place.match_case, cx);
                state.set_search_query(place.term, !place.match_case, cx);
                let matcher = &state.search_session().matcher;
                let (now, all) = (matcher.current_match_index(), matcher.matched_ranges());
                // Its search ignores the case only in ASCII, so it may miss this one.
                if let Ok(this) = all.binary_search_by_key(&start, |m| m.start) {
                    for _ in now..this {
                        state.next_search_match(cx);
                    }
                    for _ in this..now {
                        state.previous_search_match(cx);
                    }
                }
            });
        });
    });
}

fn after_drawing(window: &mut Window, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    // A function for the next frame runs before it is drawn.
    window.on_next_frame(|window, _| {
        window.on_next_frame(f);
        window.refresh();
    });
}

/// The editor counts and highlights the matches while someone types, but only scrolls to one with Enter,
/// and Enter goes to the second.
fn show_first_match(state: &Entity<EditorState>, cx: &mut App) {
    let mut last = (String::new(), true);
    cx.observe(state, move |state, cx| {
        let search = state.read(cx).search_session();
        let now = (search.query.clone(), search.case_insensitive);
        if !search.is_active() || now == last {
            return;
        }
        last = now;
        state.update(cx, |state, cx| {
            // There is no call to scroll to the current match, so this leaves it and comes back.
            state.next_search_match(cx);
            state.previous_search_match(cx);
        });
    })
    .detach();
}

/// Rows that only show a message have no node.
fn node_index(id: &SharedString) -> Option<usize> {
    id.parse().ok()
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity();
        let border = cx.theme().border;
        // Shows which panel has the keyboard, only for who is using it.
        let ring = |focused: bool| match focused && window.last_input_was_keyboard() {
            true => cx.theme().ring,
            false => gpui::transparent_black(),
        };
        let tree_ring = ring(self.tree.focus_handle(cx).is_focused(window));
        let file_ring = ring(match &self.shown {
            Shown::File(_, state, _) => state.focus_handle(cx).is_focused(window),
            _ => false,
        });
        let divider_ring = ring(self.divider.is_focused(window));
        let path = self.file.as_ref().map(|f| f.to_string());
        let content = v_flex()
            .size_full()
            .children(path.map(|p| {
                let bar = div().px_3().py_1p5().text_sm().truncate();
                bar.border_b_1().border_color(border).child(p)
            }))
            .child(
                div()
                    .key_context("Reading")
                    .on_action(|_: &NextPanel, window, cx| window.focus_next(cx))
                    .on_action(|_: &PreviousPanel, window, cx| window.focus_prev(cx))
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(file_ring)
                    .child(self.content(cx)),
            );
        let side = match self.project {
            Some(_) if self.searching => div()
                .size_full()
                .child(self.search_panel(window, cx))
                .into_any_element(),
            _ => div()
                .id("files")
                .aria_label(text::FILES)
                .size_full()
                .py_1()
                .border_1()
                .border_color(tree_ring)
                .capture_action(cx.listener(Self::on_confirm))
                .child(
                    tree(&self.tree, move |ix, entry, selected, _, cx| {
                        main.read(cx).row(ix, entry, selected, main.clone())
                    })
                    .size_full(),
                )
                .into_any_element(),
        };
        let tabs = TabBar::new("side")
            .segmented()
            .selected_index(usize::from(self.searching))
            .children([text::FILES, text::SEARCH].map(|name| Tab::new().label(name)))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.searching = *ix == 1;
                cx.notify();
            }));
        let body = match self.project {
            None => div().size_full().child(content),
            Some(_) => div().size_full().child(
                h_resizable("panels")
                    .with_state(&self.panels)
                    .child(
                        resizable_panel()
                            .visible(!self.side_hidden)
                            .size(px(280.))
                            .size_range(px(160.)..px(600.))
                            .child(
                                v_flex()
                                    .size_full()
                                    .relative()
                                    // It comes first so that one Tab still goes from the tree to the file.
                                    .child(
                                        div()
                                            .id("divider")
                                            .aria_label(text::DIVIDER)
                                            .track_focus(&self.divider)
                                            .on_key_down(cx.listener(Self::on_divider_key))
                                            .absolute()
                                            .top_0()
                                            .right_0()
                                            .h_full()
                                            .w(px(3.))
                                            .bg(divider_ring),
                                    )
                                    .child(div().p_2().pb_0().child(tabs))
                                    .child(div().flex_1().min_h_0().child(side)),
                            ),
                    )
                    .child(resizable_panel().child(content)),
            ),
        };
        let partial = self.watch.as_ref().is_some_and(|w| w.is_partial());
        let notice = match &self.not_saved {
            Some(e) => Some(format!("{} {}", text::NOT_SAVED, text::error(e)).into()),
            None => partial.then(|| SharedString::from(text::NOT_WATCHED)),
        };
        let name = self.nodes.first().map(|n| n.entry.name.clone());
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_open_project))
            .on_action(cx.listener(Self::on_go_to_file))
            .on_action(cx.listener(Self::on_find_in_file))
            .on_action(cx.listener(Self::on_search_project))
            .on_action(cx.listener(Self::on_toggle_side))
            .child(self.top_bar(window, cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(
                h_flex()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .border_t_1()
                    .border_color(border)
                    .text_color(cx.theme().muted_foreground)
                    .child(name.unwrap_or_default())
                    .children(notice.map(|n| div().px_3().truncate().child(n)))
                    .child(text::READ_ONLY),
            )
    }
}

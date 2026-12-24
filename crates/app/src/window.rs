//! The window: the file tree, the open file and the footer.

use crate::{go_to::GoTo, language, picker, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable as _, SharedString, Subscription, Task, Window,
    actions, div, px, relative,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, h_flex, v_flex};
use readtree_core::{Core, Entry, Error, Kind, ProjectId, RelPath};
use std::sync::Arc;

actions!(
    readtree,
    [OpenProject, GoToFile, FindInFile, NextPanel, PreviousPanel]
);

/// Over this size a file opens without colors (docs/spec.md, section 6).
const MAX_COLORED_BYTES: usize = 5 * 1024 * 1024;

/// A file or folder already listed. Its place in `Main::nodes` is its id in the tree.
struct Node {
    entry: Entry,
    expanded: bool,
    children: Option<Result<Vec<usize>, Error>>,
}

enum Shown {
    Nothing,
    File(Entity<EditorState>),
    Problem(SharedString, Error),
}

pub struct Main {
    core: Arc<Core>,
    project: Option<ProjectId>,
    /// The project folder is the first one.
    nodes: Vec<Node>,
    tree: Entity<TreeState>,
    file: Option<RelPath>,
    shown: Shown,
    /// Dropping it cancels the file that was still opening.
    opening: Task<()>,
    go_to: Option<Entity<GoTo>>,
    focus: FocusHandle,
    _tree_events: Subscription,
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
            let mut main = Self {
                core,
                project: None,
                nodes: vec![],
                tree,
                file: None,
                shown: Shown::Nothing,
                opening: Task::ready(()),
                go_to: None,
                focus: cx.focus_handle(),
                _tree_events: events,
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
                self.shown = Shown::Problem(text::OPEN_PROJECT.into(), e);
                return;
            }
        };
        self.project = Some(id);
        self.go_to = None;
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
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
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
        if let Shown::File(state) = &self.shown {
            state.update(cx, |state, cx| state.open_search(false, cx));
        }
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
                let children = listed.map(|entries| {
                    let first = this.nodes.len();
                    this.nodes.extend(entries.into_iter().map(|entry| Node {
                        entry,
                        expanded: false,
                        children: None,
                    }));
                    (first..this.nodes.len()).collect()
                });
                this.nodes[ix].children = Some(children);
                this.refresh_tree(cx);
            });
        })
        .detach();
    }

    fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        let items = self.items(0);
        self.tree.update(cx, |tree, cx| {
            let selected = tree.selected_item().cloned();
            tree.set_items(items, cx);
            tree.set_selected_item(selected.as_ref(), cx);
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
            self.open_file(entry.path.clone(), false, window, cx);
        }
    }

    /// `focus` moves the keyboard to the file. From the tree it stays there, to open the next one.
    pub fn open_file(
        &mut self,
        path: RelPath,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project else { return };
        self.file = Some(path.clone());
        let (core, name) = (self.core.clone(), path.name());
        let read = cx
            .background_executor()
            .spawn(async move { core.read(project, &path) });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.shown = match read {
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
                        Shown::File(state)
                    }
                    Err(e) => Shown::Problem(name.into(), e),
                };
                if focus {
                    let content = match &this.shown {
                        Shown::File(state) => state.focus_handle(cx),
                        _ => this.focus.clone(),
                    };
                    content.focus(window, cx);
                }
                cx.notify();
            });
        });
        cx.notify();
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

    fn content(&self, cx: &App) -> gpui::Div {
        match &self.shown {
            Shown::Nothing if self.project.is_none() => {
                Self::message(text::NO_PROJECT, text::NO_PROJECT_HINT, cx).child(
                    Button::new("open-project")
                        .primary()
                        .label(text::OPEN_PROJECT)
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(OpenProject), cx)
                        }),
                )
            }
            Shown::Nothing => Self::message(text::NO_FILE, text::NO_FILE_HINT, cx),
            Shown::Problem(name, e) => {
                Self::message(format!("{} {name}", text::CANNOT_OPEN), text::error(e), cx)
            }
            Shown::File(state) => div().size_full().child(
                Editor::new(state)
                    .readonly(true)
                    .appearance(false)
                    .h(relative(1.)),
            ),
        }
    }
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
            Shown::File(state) => state.focus_handle(cx).is_focused(window),
            _ => false,
        });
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
        let files = tree(&self.tree, move |ix, entry, selected, _, cx| {
            main.read(cx).row(ix, entry, selected, main.clone())
        });
        let body = match self.project {
            None => div().size_full().child(content),
            Some(_) => div().size_full().child(
                h_resizable("panels")
                    .child(
                        resizable_panel()
                            .size(px(280.))
                            .size_range(px(160.)..px(600.))
                            .child(
                                div()
                                    .id("files")
                                    .aria_label(text::FILES)
                                    .size_full()
                                    .py_1()
                                    .border_1()
                                    .border_color(tree_ring)
                                    .capture_action(cx.listener(Self::on_confirm))
                                    .child(files.size_full()),
                            ),
                    )
                    .child(resizable_panel().child(content)),
            ),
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
                    .child(text::READ_ONLY),
            )
    }
}

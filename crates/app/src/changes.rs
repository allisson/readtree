//! What changed since the last commit (docs/spec.md, G3 and G4), in the side panel.

use crate::look::inner_ring;
use crate::{icons, project::ProjectView, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Focusable as _, Hsla, Role, SharedString, Subscription, WeakEntity,
    Window, div, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, IndexPath, StyledExt as _, Theme, h_flex, v_flex};
use readtree_core::{Change, ChangeKind, Error, Group, RelPath, Status, Versions};
use std::collections::HashSet;

/// The changes, or `None` without Git.
pub type Read = Result<Option<Status>, Error>;

pub struct ChangesPanel {
    /// Empty until the first time.
    read: Option<Read>,
    /// The files with changes. One that is both staged and unstaged counts once.
    pub count: usize,
    list: Entity<ListState<Rows>>,
    _chosen: Subscription,
}

struct Rows {
    /// Only the ones with changes.
    groups: Vec<(Group, Vec<Change>)>,
    selected: Option<IndexPath>,
    /// The person is using the list from the keyboard.
    focused: bool,
}

impl Rows {
    fn get(&self, at: IndexPath) -> Option<&Change> {
        self.groups.get(at.section)?.1.get(at.row)
    }

    fn find(&self, change: &Change) -> Option<IndexPath> {
        let section = self.groups.iter().position(|(g, _)| *g == change.group)?;
        let mut rows = self.groups[section].1.iter();
        let row = rows.position(|c| c.path == change.path)?;
        Some(IndexPath::new(row).section(section))
    }
}

impl ChangesPanel {
    pub fn new(view: WeakEntity<ProjectView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rows = Rows {
            groups: vec![],
            selected: None,
            focused: false,
        };
        let list = cx.new(|cx| ListState::new(rows, window, cx));
        // GPUI Kit leaves the list out of the Tab order.
        let _ = list.focus_handle(cx).tab_stop(true);
        let chosen = cx.subscribe_in(&list, window, move |this, _, event, window, cx| {
            let ListEvent::Confirm(at) = event else {
                return;
            };
            let change = this.list.read(cx).delegate().get(*at);
            // The keyboard stays in the list, to open the next one, like in the tree.
            if let Some(change) = change.cloned() {
                let (path, from) = (change.path, change.from);
                let _ = view.update(cx, |view, cx| match change.group {
                    Group::Conflict => view.open_file(path, None, false, window, cx),
                    group => view.open_diff(path, from, Versions::Local(group), false, window, cx),
                });
            }
        });
        Self {
            read: None,
            count: 0,
            list,
            _chosen: chosen,
        }
    }

    /// The selected one stays selected, even if it is in another place now.
    pub fn show(&mut self, read: Read, window: &mut Window, cx: &mut Context<Self>) {
        if self.read.as_ref() == Some(&read) {
            return;
        }
        let changes = match &read {
            Ok(Some(status)) => &*status.changes,
            _ => &[],
        };
        self.count = changes
            .iter()
            .map(|c| &c.path)
            .collect::<HashSet<_>>()
            .len();
        let groups = changes.chunk_by(|a, b| a.group == b.group);
        let groups = groups.map(|g| (g[0].group, g.to_vec())).collect();
        self.list.update(cx, |list, cx| {
            let rows = list.delegate_mut();
            let selected = rows.selected.and_then(|at| rows.get(at)).cloned();
            rows.groups = groups;
            let selected = selected.and_then(|change| rows.find(&change));
            list.set_selected_index(selected, window, cx);
            cx.notify();
        });
        self.read = Some(read);
        cx.notify();
    }
}

/// How much of its color is behind the letter of a change.
pub const TINT: f32 = 0.12;

/// A row of a list in the side panel. The keyboard is in the list when it is `focused`.
pub fn row(at: IndexPath, selected: bool, focused: bool, cx: &App) -> ListItem {
    ListItem::new(at)
        .selected(selected)
        .px(px(10.))
        .py_0()
        .rounded(px(9.))
        .when(selected && focused, |row| row.shadow(inner_ring(cx)))
}

/// A file that changed, with the letter of the change, and its old name if it has another one now.
pub fn change_row(
    at: IndexPath,
    kind: ChangeKind,
    (path, from): (&RelPath, Option<&RelPath>),
    selected: bool,
    focused: bool,
    cx: &App,
) -> ListItem {
    let (name, full) = (path.name(), path.to_string());
    let folder = full.strip_suffix(&name).unwrap_or("");
    let folder = folder.trim_end_matches('/').to_string();
    let folder = match from {
        Some(from) => text::after(&folder, from),
        None => folder,
    };
    let (letter, meaning) = text::change(kind);
    // The keyboard has no other way to see what the letter means.
    let shown = if selected { meaning } else { letter };
    let theme = cx.theme();
    let letter = div()
        .id("kind")
        .flex_none()
        .text_size(px(11.))
        .line_height(px(14.))
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .font_bold()
        .text_color(color(kind, theme))
        .bg(tint(kind, theme))
        .tooltip(move |window, cx| Tooltip::new(meaning).build(window, cx))
        .child(shown);
    row(at, selected, focused, cx).my(px(1.)).child(
        h_flex()
            .h(px(32.))
            .gap_2()
            .text_size(px(13.5))
            .child(icons::file(&name, theme))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(selected, |name| name.font_semibold())
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(folder),
            )
            .child(letter),
    )
}

/// If the keyboard is in the list, for who is using it.
pub fn is_focused<D: ListDelegate>(list: &Entity<ListState<D>>, window: &Window, cx: &App) -> bool {
    list.focus_handle(cx).is_focused(window) && window.last_input_was_keyboard()
}

/// What is behind the letter of a change.
pub fn tint(kind: ChangeKind, theme: &Theme) -> Hsla {
    match kind {
        ChangeKind::Modified | ChangeKind::Renamed | ChangeKind::Type => {
            theme.description_list_label
        }
        _ => color(kind, theme).opacity(TINT),
    }
}

pub fn color(kind: ChangeKind, theme: &Theme) -> Hsla {
    match kind {
        ChangeKind::Modified | ChangeKind::Renamed | ChangeKind::Type => theme.blue,
        ChangeKind::Added | ChangeKind::Untracked => theme.green,
        ChangeKind::Deleted | ChangeKind::Conflict => theme.red,
        ChangeKind::NotCompared => theme.muted_foreground,
    }
}

impl ListDelegate for Rows {
    type Item = ListItem;

    fn sections_count(&self, _: &App) -> usize {
        self.groups.len()
    }

    fn items_count(&self, section: usize, _: &App) -> usize {
        self.groups.get(section).map_or(0, |(_, all)| all.len())
    }

    fn render_section_header(
        &mut self,
        section: usize,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<impl IntoElement> {
        let (group, all) = self.groups.get(section)?;
        Some(
            h_flex()
                .px(px(10.))
                // Away from the group above. GPUI Kit gives the same height to all.
                .pt(px(14.))
                .pb_1()
                .gap_2()
                .text_size(px(12.))
                .line_height(px(15.))
                .text_color(cx.theme().muted_foreground)
                .child(div().font_semibold().child(text::group(*group)))
                .child(div().child(all.len().to_string())),
        )
    }

    fn render_item(
        &mut self,
        at: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let change = self.get(at)?;
        let selected = self.selected == Some(at);
        Some(change_row(
            at,
            change.kind,
            (&change.path, change.from.as_ref()),
            selected,
            self.focused,
            cx,
        ))
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let change = self.get(at)?;
        let group = text::group(change.group);
        let file = text::changed_file(change.kind, &change.path, change.from.as_ref());
        Some(format!("{group}: {file}").into())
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

impl Render for ChangesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = is_focused(&self.list, window, cx);
        let nothing_selected = self.list.update(cx, |list, _| {
            let rows = list.delegate_mut();
            rows.focused = focused;
            rows.selected.is_none()
        });
        let text = self.read.as_ref().and_then(text::changes_notice);
        v_flex()
            .size_full()
            .children(text.map(|text| {
                div()
                    .id("changes")
                    .test_support()
                    .role(Role::Group)
                    .aria_label(text)
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(text)
            }))
            // It stays without changes too, because the keyboard may be in it.
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .mt(px(-8.))
                    .rounded(px(9.))
                    .when(focused && nothing_selected, |list| {
                        list.shadow(inner_ring(cx))
                    })
                    .child(List::new(&self.list).size_full()),
            )
    }
}

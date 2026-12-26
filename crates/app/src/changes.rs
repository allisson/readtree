//! What changed since the last commit (docs/spec.md, G3 and G4), in the side panel.

use crate::{project::ProjectView, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Focusable as _, Hsla, Role, SharedString, Subscription, WeakEntity,
    Window, div,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::list::{List, ListDelegate, ListEvent, ListItem, ListState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, IndexPath, StyledExt as _, h_flex, v_flex};
use readtree_core::{Change, ChangeKind, Error, Group, Status};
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
            if let Some((group, path)) = change.map(|c| (c.group, c.path.clone())) {
                let _ = view.update(cx, |view, cx| match group {
                    Group::Conflict => view.open_file(path, None, false, window, cx),
                    _ => view.open_diff(path, group, false, window, cx),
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

fn color(kind: ChangeKind, cx: &App) -> Hsla {
    let theme = cx.theme();
    match kind {
        ChangeKind::Modified | ChangeKind::Type => theme.blue,
        // The green alone has little contrast on white.
        ChangeKind::Added | ChangeKind::Untracked => {
            theme.green.blend(theme.foreground.opacity(0.3))
        }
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
        let count = div().text_color(cx.theme().muted_foreground);
        Some(
            h_flex()
                .px_3()
                .pt_2()
                .pb_0p5()
                .gap_1p5()
                .text_sm()
                .child(div().font_semibold().child(text::group(*group)))
                .child(count.child(all.len().to_string())),
        )
    }

    fn render_item(
        &mut self,
        at: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let change = self.get(at)?;
        let (name, full) = (change.path.name(), change.path.to_string());
        let folder = full.strip_suffix(&name).unwrap_or("");
        let folder = folder.trim_end_matches('/').to_string();
        let selected = self.selected == Some(at);
        let (letter, kind) = text::change(change.kind);
        // The keyboard has no other way to see what the letter means.
        let shown = if selected { kind } else { letter };
        let theme = cx.theme();
        let letter = div()
            .id("kind")
            .flex_none()
            .text_xs()
            .text_color(color(change.kind, cx))
            .when(shown == letter && letter != kind, |letter| {
                letter
                    .font_family(theme.mono_font_family.clone())
                    .font_bold()
            })
            .tooltip(move |window, cx| Tooltip::new(kind).build(window, cx))
            .child(shown);
        Some(
            ListItem::new(at).selected(selected).px_3().py_0p5().child(
                h_flex()
                    .gap_1p5()
                    .text_sm()
                    .child(div().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(folder),
                    )
                    .child(letter),
            ),
        )
    }

    fn item_accessibility_label(&self, at: IndexPath, _: &App) -> Option<SharedString> {
        let change = self.get(at)?;
        let (group, (_, kind)) = (text::group(change.group), text::change(change.kind));
        Some(format!("{group}: {}, {kind}", change.path).into())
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
        let focused = self.list.focus_handle(cx).is_focused(window);
        let ring = match focused && window.last_input_was_keyboard() {
            true => cx.theme().ring,
            false => gpui::transparent_black(),
        };
        let text = self.read.as_ref().and_then(text::changes);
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
                    .border_1()
                    .border_color(ring)
                    .child(List::new(&self.list).size_full()),
            )
    }
}

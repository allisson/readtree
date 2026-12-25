//! Go to a file by its name (docs/spec.md, C5).

use crate::{project::ProjectView, text};
use gpui::prelude::*;
use gpui::{Context, Entity, WeakEntity, Window, div, px};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, WindowExt as _, h_flex};
use readtree_core::{Core, Error, Files, ProjectId, RelPath};
use std::sync::Arc;

/// More than anyone reads. Typing another letter is faster.
const MAX_SHOWN: usize = 50;

/// One per project, so the last list shows while it reads a new one.
pub struct GoTo {
    view: WeakEntity<ProjectView>,
    core: Arc<Core>,
    project: ProjectId,
    files: Option<Result<Files, Error>>,
    found: Vec<RelPath>,
    state: Entity<CommandState>,
    /// Reading the list stops without it.
    wanted: Arc<()>,
}

impl GoTo {
    pub fn new(
        view: WeakEntity<ProjectView>,
        core: Arc<Core>,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            view,
            core,
            project,
            files: None,
            found: vec![],
            state: cx.new(|cx| CommandState::new(window, cx)),
            wanted: Arc::new(()),
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reading = self.files.is_none();
        self.state.update(cx, |state, cx| {
            state.set_query("", window, cx);
            state.set_loading(reading, window, cx);
        });
        self.find("", cx);
        let this = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .close_button(false)
                .w(px(640.))
                .p_0()
                .child(this.clone())
        });
        let state = self.state.clone();
        state.update(cx, |state, cx| state.focus(window, cx));

        let (core, project) = (self.core.clone(), self.project);
        let wanted = Arc::downgrade(&self.wanted);
        let files = cx
            .background_executor()
            .spawn(async move { core.files(project, &wanted) });
        cx.spawn_in(window, async move |this, cx| {
            let files = files.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.files = Some(files);
                let query = this.state.read(cx).query(cx);
                this.find(&query, cx);
                this.state
                    .update(cx, |state, cx| state.set_loading(false, window, cx));
            });
        })
        .detach();
    }

    /// It runs in the interface thread, so Enter never opens a result of the previous text. With 65,701
    /// files it takes up to 9 ms.
    fn find(&mut self, query: &str, cx: &mut Context<Self>) {
        self.found = match &self.files {
            Some(Ok(files)) => files.find(query, MAX_SHOWN).into_iter().cloned().collect(),
            _ => vec![],
        };
        cx.notify();
    }

    fn choose(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.found.get(at.row).cloned() else {
            return;
        };
        window.close_dialog(cx);
        let _ = self
            .view
            .update(cx, |view, cx| view.open_file(path, None, true, window, cx));
    }
}

impl Render for GoTo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.found.iter().map(|path| {
            let (name, full) = (path.name(), path.to_string());
            let folder = full.strip_suffix(&name).unwrap_or("");
            let folder = folder.trim_end_matches('/').to_string();
            CommandItem::new().label(full).child(move |_, cx| {
                let muted = cx.theme().muted_foreground;
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_none().child(name.clone()))
                    .child(div().truncate().text_color(muted).child(folder.clone()))
            })
        });
        let empty = match &self.files {
            Some(Err(e)) => text::error(e),
            _ => text::NO_FILE_FOUND.into(),
        };
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        Command::new(&self.state)
            .bordered(false)
            .filterable(false)
            .placeholder(text::GO_TO_FILE)
            .items(items)
            .empty(move |_, _, _| div().p_4().child(empty.clone()))
            .on_query(move |query, _, cx| {
                let _ = this.update(cx, |this, cx| this.find(query, cx));
            })
            .on_confirm(move |at, window, cx| {
                let _ = that.update(cx, |this, cx| this.choose(at, window, cx));
            })
    }
}

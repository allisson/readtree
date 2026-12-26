//! Go to a file of any open project by its name (docs/spec.md, C5).

use crate::{project::ProjectView, text, window::Main};
use gpui::prelude::*;
use gpui::{Context, Entity, SharedString, Task, WeakEntity, Window, div, px};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IndexPath, WindowExt as _, h_flex};
use readtree_core::{Core, RelPath};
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
    /// Reading a list stops without it.
    wanted: Arc<()>,
    reading: Task<()>,
}

struct Group {
    project: WeakEntity<ProjectView>,
    name: SharedString,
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
        Self {
            main,
            core,
            projects: vec![],
            found: vec![],
            state: cx.new(|cx| CommandState::new(window, cx)),
            wanted: Arc::new(()),
            reading: Task::ready(()),
        }
    }

    pub fn open(
        &mut self,
        projects: &[Entity<ProjectView>],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop();
        self.projects = projects.iter().map(Entity::downgrade).collect();
        self.state
            .update(cx, |state, cx| state.set_query("", window, cx));
        self.refresh(window, cx);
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
        self.wanted = Arc::new(());
    }

    /// Finds again after a list changes.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.state.read(cx).query(cx);
        self.find(&query, cx);
        let mut projects = self.projects.iter().filter_map(WeakEntity::upgrade);
        let loading = projects.any(|p| p.read(cx).files.is_none());
        self.state
            .update(cx, |state, cx| state.set_loading(loading, window, cx));
    }

    /// It runs in the interface thread, so Enter never opens a result of the previous text. With 65,701
    /// files it takes up to 9 ms.
    fn find(&mut self, query: &str, cx: &mut Context<Self>) {
        self.found.clear();
        for project in self.projects.iter().filter_map(WeakEntity::upgrade) {
            let view = project.read(cx);
            let files = match &view.files {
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
                files,
            });
        }
        cx.notify();
    }

    fn choose(&mut self, at: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.found.get(at.section) else {
            return;
        };
        let path = group.files.as_ref().ok().and_then(|f| f.get(at.row));
        let (Some(path), Some(project)) = (path.cloned(), group.project.upgrade()) else {
            return;
        };
        window.close_dialog(cx);
        let _ = self
            .main
            .update(cx, |main, cx| main.open_file(&project, path, window, cx));
    }
}

impl Render for GoTo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |path: &RelPath| {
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
        };
        let several = self.projects.len() > 1;
        let groups = self.found.iter().map(|found| {
            let mut group = CommandGroup::new();
            if several {
                group = group.label(found.name.clone());
            }
            match &found.files {
                Ok(files) => group.items(files.iter().map(item)),
                Err(e) => group.item(CommandItem::new().label(e.clone()).disabled(true)),
            }
        });
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        let command = Command::new(&self.state)
            .bordered(false)
            .filterable(false)
            .placeholder(text::go_to_file())
            .empty(|_, _, _| div().p_4().child(text::no_file_found()))
            .on_query(move |query, _, cx| {
                let _ = this.update(cx, |this, cx| this.find(query, cx));
            })
            .on_confirm(move |at, window, cx| {
                let _ = that.update(cx, |this, cx| this.choose(at, window, cx));
            });
        groups.fold(command, Command::group)
    }
}

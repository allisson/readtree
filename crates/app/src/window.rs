//! The window: the projects in the sidebar, the top bar and the footer.

use crate::go_to::GoTo;
use crate::look::{MEDIUM, ground, icon_button, key_style, sheet, tile};
use crate::project::{Place, ProjectView, Shared};
use crate::search::SearchPanel;
use crate::settings::{FONTS, TypedFonts};
use crate::symbols::Symbol;
use crate::{edit, icons, picker, settings, text};
use gpui::prelude::*;
use gpui::{
    Action, AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, Menu, MenuItem, Role,
    SharedString, Subscription, Task, Window, actions, deferred, div, px, relative, rgb,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::TypographyTokens;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::resizable::ResizableState;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Placement, StyledExt as _, Theme,
    ThemeMode, TitleBar, WindowExt as _, h_flex, v_flex,
};
use readtree_core::{
    CommitId, Core, Error, Given, Language, Line, Opened, ProjectId, RelPath, Session, Settings,
    TEXT_SIZES, Theme as Choice,
};
use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

actions!(
    readtree,
    [
        Quit,
        OpenProject,
        CloseProject,
        MoveProjectUp,
        MoveProjectDown,
        GoToFile,
        FindInFile,
        SearchProject,
        ToggleSide,
        CloseTab,
        ToggleEdit,
        SaveFile,
        CopyPath,
        CopyPathWithLine,
        NextTab,
        PreviousTab,
        GoBack,
        GoForward,
        NextChange,
        PreviousChange,
        NextPanel,
        PreviousPanel,
        ToggleSettings
    ]
);

/// How long the footer says what was copied.
const COPIED: Duration = Duration::from_secs(5);

/// White is readable on all of them, in both themes.
pub const COLORS: [u32; 6] = [0x1f6aa5, 0x8a3f7c, 0x2d7358, 0x8f3f12, 0x59651c, 0x5b4a8a];

/// Goes to a project by its place in the sidebar, from zero.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = readtree, no_json)]
pub struct GoToProject(pub usize);

/// Copies the whole hash of a commit.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = readtree, no_json)]
pub struct CopyHash(pub CommitId);

/// A project that the mouse takes to another place in the sidebar.
#[derive(Clone)]
struct DraggedProject {
    id: ProjectId,
    /// Its place when the mouse took it.
    ix: usize,
    letter: String,
    color: gpui::Hsla,
}

impl Render for DraggedProject {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tile(self.letter.clone(), self.color, px(38.), px(12.)).text_size(px(16.))
    }
}

pub struct Main {
    core: Arc<Core>,
    projects: Vec<Entity<ProjectView>>,
    /// The one on the screen. Without it, `problem` or the first screen shows.
    active: Option<usize>,
    /// Why the last folder did not open.
    problem: Option<Error>,
    go_to: Entity<GoTo>,
    /// The settings are on the screen, in place of the project.
    in_settings: bool,
    pub settings: settings::Place,
    typed_fonts: TypedFonts,
    shared: Shared,
    /// Why the last change of the settings or of the session was not saved.
    not_saved: Option<Error>,
    /// The person already chose what to do with the text that was not saved, and the app is about to close.
    answered: bool,
    /// What the footer says after copying a path.
    copied: Option<SharedString>,
    /// Takes `copied` away.
    forgetting: Task<()>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 4 + FONTS.len()],
}

impl Main {
    pub fn new(
        core: Arc<Core>,
        session: Session,
        given: Vec<Given>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let active = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if window.is_window_active() {
                    // On macOS and Windows, GPUI Kit reads it only when the app opens.
                    gpui_kit::base::apply_system_reduce_motion(cx);
                    if let Some(project) = this.active() {
                        project
                            .clone()
                            .update(cx, |p, cx| p.on_window_active(window, cx));
                    }
                }
            });
            apply_settings(&core.settings(), window, cx);
            let appearance = cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
                // With another choice this changes nothing, except what the button offers next.
                this.apply_settings(window, cx);
                cx.notify();
            });
            let lost = cx.on_focus_lost(window, Self::on_focus_lost);
            let typed_fonts = FONTS.map(|(_, font)| {
                let name = std::mem::take(font(&mut core.settings()));
                cx.new(|cx| {
                    let input = InputState::new(window, cx).placeholder(text::system_font());
                    input.default_value(name)
                })
            });
            let [code, document] = std::array::from_fn(|ix| {
                let typed = move |this: &mut Self,
                                  input: &Entity<InputState>,
                                  event: &_,
                                  window: &mut Window,
                                  cx: &mut Context<Self>| {
                    if let InputEvent::Change = event {
                        let name = input.read(cx).value();
                        this.change_settings(|s| *FONTS[ix].1(s) = name.into(), window, cx);
                    }
                };
                cx.subscribe_in(&typed_fonts[ix], window, typed)
            });
            let closing = cx.on_app_quit(|this: &mut Self, cx| {
                this.leave_drafts(cx);
                async {}
            });
            let this = cx.weak_entity();
            window.on_window_should_close(cx, {
                let this = this.clone();
                move |window, cx| {
                    let quit = this.update(cx, |this, cx| this.quit(window, cx));
                    // It closes by itself, or after the answer.
                    quit.is_err()
                }
            });
            // For the whole app, so that the menu works even without the keyboard in the window.
            App::on_action(cx, {
                let (this, window) = (this.clone(), window.window_handle());
                move |_: &Quit, cx| {
                    let this = this.clone();
                    // The window may be the one that sent it.
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            this.update(cx, |this, cx| this.quit(window, cx))
                        });
                    });
                }
            });
            let shared = Shared {
                main: this.clone(),
                panels: cx.new(|_| ResizableState::default()),
                wide_search: cx
                    .new(|cx| SearchPanel::new(this.clone(), core.clone(), None, window, cx)),
            };
            let mut main = Self {
                go_to: cx.new(|cx| GoTo::new(this, core.clone(), window, cx)),
                core,
                projects: vec![],
                active: None,
                problem: None,
                in_settings: false,
                settings: settings::Place::new(cx),
                typed_fonts,
                shared,
                not_saved: None,
                answered: false,
                copied: None,
                forgetting: Task::ready(()),
                focus: cx.focus_handle(),
                _subscriptions: [active, appearance, lost, closing, code, document],
            };
            main.focus.focus(window, cx);
            for project in session.projects {
                main.add(project, window, cx);
            }
            let first = (!main.projects.is_empty()).then_some(0);
            if let Some(ix) = session.current.or(first).filter(|_| given.is_empty()) {
                main.show(Ok(ix), window, cx);
            }
            main.open_given(given, window, cx);
            main.wait_for_requests(window, cx);
            main
        })
    }

    /// The last one shows, unless one did not open.
    fn open_given(&mut self, given: Vec<Given>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut last, mut problem) = (None, None);
        for what in given {
            match what {
                Ok((id, file)) => {
                    let ix = self.add(Opened::new(id), window, cx);
                    if let Some((file, line)) = file {
                        self.open_file(&self.projects[ix].clone(), file, line, window, cx);
                    }
                    last = Some(ix);
                }
                Err(e) => problem = Some(e),
            }
        }
        match (problem, last) {
            (Some(e), _) => self.show(Err(e), window, cx),
            (None, Some(ix)) => self.show(Ok(ix), window, cx),
            (None, None) => {}
        }
    }

    /// Opens here what the person opens from the terminal while the app is open.
    fn wait_for_requests(&self, window: &Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let start = core.clone();
            let watch = background.spawn(async move { start.watch_requests() });
            let Some(watch) = watch.await else { return };
            loop {
                watch.take();
                let core = core.clone();
                if let Some(given) = background.spawn(async move { core.requests() }).await {
                    let done = this.update_in(cx, |this, window, cx| {
                        window.close_all_dialogs(cx);
                        this.open_given(given, window, cx);
                        cx.activate(true);
                        window.activate_window();
                    });
                    if done.is_err() {
                        return;
                    }
                }
                match watch.is_partial() {
                    true => background.timer(Duration::from_secs(1)).await,
                    false => watch.changed().await,
                }
            }
        })
        .detach();
    }

    pub fn active(&self) -> Option<&Entity<ProjectView>> {
        self.active.map(|ix| &self.projects[ix])
    }

    /// The place of the project in the sidebar. One that is already open keeps its own.
    fn add(&mut self, opened: Opened, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let open = |p: &Entity<ProjectView>| p.read(cx).id() == opened.id;
        if let Some(ix) = self.projects.iter().position(open) {
            return ix;
        }
        let taken = |color| self.projects.iter().any(|p| p.read(cx).color == color);
        let color = (0..).find(|&color| !taken(color)).unwrap();
        let (core, shared) = (self.core.clone(), self.shared.clone());
        let project = cx.new(|cx| ProjectView::new(core, opened, color, shared, window, cx));
        // The footer shows if its watch is partial, and the session has its tabs.
        cx.observe(&project, |this, _, cx| {
            this.keep_session(cx);
            cx.notify();
        })
        .detach();
        self.projects.push(project);
        self.projects.len() - 1
    }

    /// Brings a project to the screen, or why a folder did not open.
    fn show(&mut self, what: Result<usize, Error>, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.active.is_some() && self.active == what.as_ref().ok().copied();
        if same && !self.in_settings {
            return;
        }
        // The settings already took it from the screen.
        if !std::mem::take(&mut self.in_settings) {
            self.leave(window, cx);
        }
        self.active = what.as_ref().ok().copied();
        self.problem = what.err();
        self.enter(window, cx);
    }

    /// The settings take the place of the project, which comes back as it was.
    fn toggle_settings(&mut self, _: &ToggleSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.in_settings = !self.in_settings;
        if !self.in_settings {
            return self.enter(window, cx);
        }
        self.leave(window, cx);
        self.settings.focus.focus(window, cx);
        cx.notify();
    }

    /// A dialog takes the keyboard from a click while it goes away, and then no shortcut would work.
    fn on_focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI Kit gives it back to an open dialog.
        if window.has_active_dialog(cx) {
            return;
        }
        match self.active().cloned() {
            _ if self.in_settings => self.settings.focus.focus(window, cx),
            Some(project) => project.update(cx, |p, cx| p.take_keyboard(window, cx)),
            None => self.focus.focus(window, cx),
        }
        cx.notify();
    }

    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.active() {
            old.clone().update(cx, |old, cx| old.leave(window, cx));
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.active().cloned() {
            Some(project) => project.update(cx, |project, cx| project.enter(window, cx)),
            None => self.focus.focus(window, cx),
        }
        self.keep_session(cx);
        cx.notify();
    }

    /// Saves what is open now, if it changed.
    fn keep_session(&mut self, cx: &mut Context<Self>) {
        let session = Session {
            projects: self.projects.iter().map(|p| p.read(cx).opened()).collect(),
            current: self.active,
        };
        let done = self.core.keep_drafts(|id, path| {
            let mut projects = self.projects.iter().map(|p| p.read(cx));
            projects.any(|p| p.id() == id && p.is_unsaved(path))
        });
        if self.core.set_session(session) || done {
            self.save(cx);
        }
    }

    /// Offers the recent projects and the folder picker, or goes straight to it without any.
    fn on_open_project(&mut self, _: &OpenProject, window: &mut Window, cx: &mut Context<Self>) {
        let recent = self.core.recent();
        if recent.is_empty() {
            return self.pick_folder(window, cx);
        }
        let state = cx.new(|cx| CommandState::new(window, cx));
        let (core, this, list) = (self.core.clone(), cx.weak_entity(), state.clone());
        window.open_dialog(cx, move |dialog, _, cx| {
            let item = |&id: &ProjectId| {
                let (name, folder) = (core.name(id), core.folder(id));
                let item = CommandItem::new().label(name.clone());
                item.keywords([folder.clone()])
                    .child(move |_, cx| name_and_folder(name.clone(), folder.clone(), cx))
            };
            let (this, ids) = (this.clone(), recent.clone());
            let command = Command::new(&list)
                .bordered(false)
                // Or its corners would show around the ones of the dialog.
                .rounded(cx.theme().radius_lg)
                .placeholder(text::find_recent())
                .empty(|_, _, _| div().p_4().child(text::no_recent_found()))
                .group(CommandGroup::new().item(CommandItem::new().label(text::choose_folder())))
                .group(
                    CommandGroup::new()
                        .label(text::recent())
                        .items(recent.iter().map(item)),
                )
                .on_confirm(move |at, window, cx| {
                    window.close_dialog(cx);
                    let _ = this.update(cx, |this, cx| match at.section {
                        0 => this.pick_folder(window, cx),
                        _ => this.open_recent(ids[at.row], window, cx),
                    });
                });
            dialog.close_button(false).w(px(640.)).p_0().child(command)
        });
        state.update(cx, |state, cx| state.focus(window, cx));
    }

    fn open_recent(&mut self, id: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.add(Opened::new(id), window, cx);
        self.show(Ok(ix), window, cx);
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = picker::open_project(self.core.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(opened) = opened.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let what = opened.map(|id| this.add(Opened::new(id), window, cx));
                    this.show(what, window, cx);
                });
            }
        })
        .detach();
    }

    fn on_go_to_project(
        &mut self,
        &GoToProject(ix): &GoToProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ix < self.projects.len() {
            self.show(Ok(ix), window, cx);
        }
    }

    /// Puts a project in another place of the sidebar. The one on the screen stays there (P8).
    fn move_project(&mut self, id: ProjectId, to: usize, cx: &mut Context<Self>) {
        let from = self.projects.iter().position(|p| p.read(cx).id() == id);
        let Some(from) = from.filter(|_| to < self.projects.len()) else {
            return;
        };
        let active = self.active().cloned();
        let project = self.projects.remove(from);
        self.projects.insert(to, project);
        self.active = active.and_then(|active| self.projects.iter().position(|p| *p == active));
        self.keep_session(cx);
        cx.notify();
    }

    fn move_active(&mut self, step: isize, cx: &mut Context<Self>) {
        let to = self.active.and_then(|ix| ix.checked_add_signed(step));
        if let (Some(project), Some(to)) = (self.active(), to) {
            self.move_project(project.read(cx).id(), to, cx);
        }
    }

    /// The one on the screen comes first.
    pub fn in_order(&self) -> Vec<Entity<ProjectView>> {
        let mut projects = self.projects.clone();
        if let Some(ix) = self.active {
            projects[..=ix].rotate_right(1);
        }
        projects
    }

    fn on_go_to_file(&mut self, _: &GoToFile, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self.in_order();
        if !projects.is_empty() {
            self.go_to
                .update(cx, |go_to, cx| go_to.open(&projects, window, cx));
        }
    }

    /// Opens a file that may be in another project.
    pub fn open_file(
        &mut self,
        project: &Entity<ProjectView>,
        path: RelPath,
        line: Option<Line>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.projects.iter().position(|p| p == project) {
            self.show(Ok(ix), window, cx);
            let place = line.map(Place::Line);
            project.update(cx, |p, cx| p.open_file(path, place, true, window, cx));
        }
    }

    /// Goes to a symbol of the file on the screen, also when the settings are in its place.
    pub fn go_to_symbol(&mut self, symbol: &Symbol, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(ix), Some(project)) = (self.active, self.active().cloned()) {
            self.show(Ok(ix), window, cx);
            project.update(cx, |project, cx| project.go_to_symbol(symbol, window, cx));
        }
    }

    /// Opens a result of the search in every open project, which goes to the side panel of that project. Says
    /// if the panel is on the screen.
    pub fn open_result(
        &mut self,
        id: ProjectId,
        path: RelPath,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.projects.iter().position(|p| p.read(cx).id() == id) else {
            return false;
        };
        self.show(Ok(ix), window, cx);
        self.projects[ix].clone().update(cx, |project, cx| {
            project.search_wide(true, window, cx);
            project.open_file(path, Some(place), false, window, cx);
            !project.is_missing()
        })
    }

    fn unsaved<'a>(
        projects: impl IntoIterator<Item = &'a Entity<ProjectView>>,
        cx: &App,
    ) -> Vec<edit::OpenFile> {
        let files = |project: &'a Entity<ProjectView>| {
            let files = project.read(cx).unsaved().into_iter();
            files.map(|path| (project.clone(), path))
        };
        projects.into_iter().flat_map(files).collect()
    }

    /// Closes the app. It asks first if some file has text that was not saved.
    ///
    /// shortcut: the Dock of macOS and the end of the session of the system close the app without asking, because
    /// GPUI has no way to stop them, and `leave_drafts` keeps the text. Ask there too when it has one.
    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut files = Self::unsaved(&self.projects, cx);
        files.retain(|(project, path)| !project.read(cx).is_waiting(path));
        if files.is_empty() {
            return cx.quit();
        }
        let this = cx.entity();
        edit::ask(files, window, cx, move |_, cx| {
            this.update(cx, |this, _| this.answered = true);
            cx.quit()
        });
    }

    /// Keeps the text that nobody could be asked about, right before the app ends.
    fn leave_drafts(&self, cx: &App) {
        let projects = self.projects.iter();
        let drafts = projects.flat_map(|p| p.read(cx).drafts(self.answered, cx));
        self.core.set_drafts(drafts.collect());
        // Nobody is there to be told.
        let _ = self.core.save();
    }

    /// It asks first if some file of the project has text that was not saved.
    fn on_close_project(&mut self, _: &CloseProject, window: &mut Window, cx: &mut Context<Self>) {
        let files = Self::unsaved(self.active(), cx);
        if files.is_empty() {
            return self.close_project(window, cx);
        }
        let this = cx.entity();
        edit::ask(files, window, cx, move |window, cx| {
            this.update(cx, |this, cx| this.close_project(window, cx))
        });
    }

    /// Closes the project on the screen, with everything it was doing. The next one takes its place.
    fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.active else { return };
        self.go_to.update(cx, |go_to, _| go_to.stop());
        self.in_settings = false;
        let closed = self.projects.remove(ix).read(cx).id();
        self.shared
            .wide_search
            .update(cx, |search, cx| search.forget(closed, cx));
        self.active = self.projects.len().checked_sub(1).map(|last| ix.min(last));
        self.enter(window, cx);
    }

    /// The project on the screen.
    fn shown(&self) -> Option<&Entity<ProjectView>> {
        self.active().filter(|_| !self.in_settings)
    }

    /// Runs `f` in the project on the screen.
    fn in_project(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ProjectView, &mut Context<ProjectView>),
    ) {
        if let Some(project) = self.shown().filter(|p| !p.read(cx).is_missing()) {
            project.clone().update(cx, f);
        }
    }

    fn copy_path(&mut self, with_line: bool, cx: &mut Context<Self>) {
        let project = self.shown().map(|p| p.read(cx));
        let project = project.filter(|p| !p.is_missing());
        let Some(path) = project.and_then(|p| p.front_path(with_line, cx)) else {
            return;
        };
        // The name comes from the project, and a terminal may run what comes before a line break.
        let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
        let said = match path.contains(breaks) {
            true => text::path_not_copied().into(),
            false => {
                let said = text::copied(&path);
                cx.write_to_clipboard(ClipboardItem::new_string(path));
                said.into()
            }
        };
        self.say_copied(said, cx);
    }

    fn copy_hash(&mut self, CopyHash(commit): &CopyHash, cx: &mut Context<Self>) {
        let hash = commit.whole();
        let said = text::copied(&hash);
        cx.write_to_clipboard(ClipboardItem::new_string(hash));
        self.say_copied(said.into(), cx);
    }

    fn say_copied(&mut self, said: SharedString, cx: &mut Context<Self>) {
        self.copied = Some(said);
        self.forgetting = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            });
        });
        cx.notify();
    }

    pub fn change_settings(
        &mut self,
        change: impl FnOnce(&mut Settings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.core.change_settings(change) {
            self.use_settings(window, cx);
        }
    }

    fn apply_settings(&self, window: &mut Window, cx: &mut Context<Self>) {
        if apply_settings(&self.core.settings(), window, cx) {
            for project in &self.projects {
                project.update(cx, |project, cx| project.use_language(window, cx));
            }
            self.shared
                .wide_search
                .update(cx, |search, cx| search.use_language(window, cx));
            for input in &self.typed_fonts {
                input.update(cx, |input, cx| {
                    input.set_placeholder(text::system_font(), window, cx)
                });
            }
        }
    }

    /// Uses the settings after a change, in every project, and saves them.
    pub fn use_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_settings(window, cx);
        self.save(cx);
        // After restoring the defaults.
        let mut settings = self.core.settings();
        for (typed, (_, font)) in self.typed_fonts.iter().zip(FONTS) {
            let name = std::mem::take(font(&mut settings));
            if typed.read(cx).value() != name {
                typed.update(cx, |input, cx| input.set_value(name, window, cx));
            }
        }
        self.in_project(cx, |project, cx| project.use_settings(window, cx));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let save = cx.background_spawn(async move { core.save() });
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
        let size = self.core.settings().text_size.saturating_add_signed(by);
        if TEXT_SIZES.contains(&size) {
            self.change_settings(|settings| settings.text_size = size, window, cx);
        }
    }

    fn switch_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let system_dark = ThemeMode::from(window.appearance()).is_dark();
        let change = |s: &mut Settings| s.theme = next_theme(s.theme, system_dark);
        self.change_settings(change, window, cx);
    }

    /// It takes the place of the title bar of the system, so an empty part of it moves the window.
    fn top_bar(&self, window: &Window, cx: &Context<Self>) -> TitleBar {
        let theme = self.core.settings().theme;
        let theme_icon = match theme {
            Choice::System => IconName::Palette,
            Choice::Light => IconName::Sun,
            Choice::Dark => IconName::Moon,
        };
        let system_dark = ThemeMode::from(window.appearance()).is_dark();
        let next = match next_theme(theme, system_dark) {
            Choice::System => text::use_system(),
            Choice::Light => text::use_light(),
            Choice::Dark => text::use_dark(),
        };
        let resize =
            |by| cx.listener(move |this, _, window, cx| this.change_text_size(by, window, cx));
        let project = self.active().map(|p| p.read(cx));
        let head = project.and_then(|project| project.head.as_ref());
        let head = head.map(|head| {
            let text = text::head(head);
            h_flex()
                .id("branch")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .min_w_0()
                .h_6()
                .px(px(10.))
                .gap_1p5()
                .rounded_full()
                .text_size(px(12.))
                .font_weight(MEDIUM)
                .bg(cx.theme().sidebar_accent)
                .text_color(cx.theme().blue)
                .child(
                    Icon::new(icons::IconName::GitBranch)
                        .size(px(13.))
                        .flex_none(),
                )
                .child(div().min_w_0().truncate().child(text))
        });
        let side = project.map(|project| {
            let button = |id: &'static str, icon, name, action: &dyn Action, is_on: bool| {
                let run = action.boxed_clone();
                icon_button(id, icon, cx)
                    .disabled(!is_on)
                    .when(!is_on, |button| button.opacity(0.4))
                    .tooltip_with_action(name, action, None)
                    .on_click(move |_, window, cx| window.dispatch_action(run.boxed_clone(), cx))
            };
            let on = !self.in_settings;
            let [back, forward] = [false, true].map(|forward| on && project.can_go(forward));
            let (left, right) = (IconName::ArrowLeft, IconName::ArrowRight);
            let side = IconName::PanelLeft;
            buttons("side-button").child(
                h_flex()
                    .child(button(
                        "toggle-side",
                        side,
                        text::toggle_side(),
                        &ToggleSide,
                        on,
                    ))
                    .child(button("back", left, text::go_back(), &GoBack, back))
                    .child(button(
                        "forward",
                        right,
                        text::go_forward(),
                        &GoForward,
                        forward,
                    )),
            )
        });
        let is_first = self.active == Some(0);
        let is_last = self.active == self.projects.len().checked_sub(1);
        let menu = project.map(|project| {
            buttons("menu-button").child(
                Button::new("project-menu")
                    .ghost()
                    .h(px(32.))
                    .px_2()
                    .rounded(px(9.))
                    .accessibility_label(text::project_menu())
                    .child(
                        h_flex()
                            .gap_1p5()
                            .child(
                                div()
                                    .max_w((window.viewport_size().width * 0.2).min(px(240.)))
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_semibold()
                                    .child(project.name()),
                            )
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .size(px(14.))
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    )
                    .dropdown_menu(move |menu, _, _| {
                        menu.menu(text::open_project(), Box::new(OpenProject))
                            .menu_with_disabled(text::move_up(), Box::new(MoveProjectUp), is_first)
                            .menu_with_disabled(
                                text::move_down(),
                                Box::new(MoveProjectDown),
                                is_last,
                            )
                            .menu(text::close_project(), Box::new(CloseProject))
                    }),
            )
        });
        // The buttons of the window on macOS, which leave in full screen.
        let system = cfg!(target_os = "macos") && !window.is_fullscreen();
        let left = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .when(system, |bar| bar.child(div().flex_none().w(px(64.))))
            .children(side)
            .children(menu)
            .children(head);
        let go_to_file = project.map(|_| {
            buttons("go-to-button").child(
                Button::new("go-to-file")
                    .ghost()
                    // GPUI Kit does not let the bar get narrower than what is in it.
                    .w((window.viewport_size().width * 0.3).min(px(360.)))
                    .h(px(32.))
                    .pl_3()
                    .pr_1p5()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().background)
                    .accessibility_label(text::go_to_file())
                    .tooltip_with_action(text::go_to_file(), &GoToFile, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(GoToFile), cx))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap_2()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(Icon::new(IconName::Search).size(px(15.)).flex_none())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(text::go_to_file()),
                            )
                            .children(shortcut(&GoToFile, window, cx)),
                    ),
            )
        });
        let right = h_flex()
            .gap(px(2.))
            .child(
                icon_button("smaller-text", icons::IconName::AArrowDown, cx)
                    .accessibility_label(text::SMALLER_TEXT_LABEL)
                    .tooltip(text::smaller_text())
                    .on_click(resize(-1)),
            )
            .child(
                icon_button("larger-text", icons::IconName::AArrowUp, cx)
                    .accessibility_label(text::LARGER_TEXT_LABEL)
                    .tooltip(text::larger_text())
                    .on_click(resize(1)),
            )
            .child(
                icon_button("theme", theme_icon, cx)
                    .tooltip(next)
                    .on_click(cx.listener(|this, _, window, cx| this.switch_theme(window, cx))),
            );
        // With room, the field is in the middle. Without it, the branch needs the space.
        let middle = window.viewport_size().width >= px(1130.);
        let right = h_flex()
            .flex_none()
            .when(middle, |right| right.flex_1())
            .justify_end()
            .child(buttons("view-buttons").child(right));
        TitleBar::new()
            .h(px(52.))
            .border_b_0()
            .bg(gpui::transparent_black())
            .pl(px(14.))
            .on_close_window(|_, window, cx| window.dispatch_action(Box::new(Quit), cx))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .pr(px(14.))
                    .gap_3()
                    .child(left)
                    .children(go_to_file)
                    .child(right),
            )
    }

    /// One button for each project, one to open another, and the settings at the bottom.
    fn sidebar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let project = |(ix, project): (usize, &Entity<ProjectView>)| {
            let project = project.read(cx);
            let missing = project.is_missing();
            let letter = initial(&project.name());
            let changed = if missing {
                0
            } else {
                project.changed_files(cx)
            };
            let name = match (missing, changed) {
                (true, _) => text::unavailable(&project.name()).into(),
                (false, 0) => project.name(),
                (false, _) => text::with_changes(&project.name(), changed).into(),
            };
            let active = self.active == Some(ix);
            // The tooltip shows only with the mouse.
            let focused = project.button.is_focused(window) && window.last_input_was_keyboard();
            let name_on_focus = focused.then(|| {
                let label = div()
                    .absolute()
                    .top_2()
                    .left(px(52.))
                    .px_2()
                    .py_1()
                    .text_sm();
                let label = label
                    .whitespace_nowrap()
                    .border_1()
                    .rounded(cx.theme().radius);
                let (background, border) = (cx.theme().popover, cx.theme().border);
                deferred(
                    label
                        .bg(background)
                        .border_color(border)
                        .child(name.clone()),
                )
            });
            let button = Button::new(("project", ix))
                .ghost()
                .size(px(46.))
                .p_0()
                .rounded(px(16.))
                .toggled(active)
                .track_focus(&project.button)
                .tooltip_placement(Placement::Right)
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(GoToProject(ix)), cx)
                });
            let button = match ix {
                0..9 => button.tooltip_with_action(name.clone(), &GoToProject(ix), None),
                _ => button.tooltip(name.clone()),
            };
            let mark = match (missing, changed) {
                (true, _) => Some("!".into()),
                (false, 0) => None,
                (false, 1..100) => Some(changed.to_string()),
                (false, _) => Some("99+".into()),
            };
            let button = button
                .child(match missing {
                    true => tile(letter, cx.theme().muted, px(38.), px(12.))
                        .text_color(cx.theme().muted_foreground),
                    false => tile(letter, project_color(project.color), px(38.), px(12.))
                        .text_size(px(16.)),
                })
                .children(name_on_focus);
            let dragged = DraggedProject {
                id: project.id(),
                ix,
                letter: initial(&project.name()),
                color: match missing {
                    true => cx.theme().muted,
                    false => project_color(project.color),
                },
            };
            let line = cx.theme().ring;
            // It also takes the space between two buttons, so that no place refuses the project.
            let target = div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(-4.))
                .bottom(px(-4.))
                .border_color(line)
                .drag_over(
                    move |style, dragged: &DraggedProject, _, _| match dragged.ix.cmp(&ix) {
                        Ordering::Less => style.border_b_2(),
                        Ordering::Equal => style,
                        Ordering::Greater => style.border_t_2(),
                    },
                )
                .on_drop(cx.listener(move |this, dragged: &DraggedProject, _, cx| {
                    this.move_project(dragged.id, ix, cx)
                }));
            // Out of the button, which would cut what does not fit in it.
            div()
                .id(("project-place", ix))
                .relative()
                .on_drag(dragged, |dragged, _, _, cx| {
                    let dragged = dragged.clone();
                    cx.new(|_| dragged)
                })
                .child(target)
                .when(active, |project| {
                    let ring = div().absolute().inset_0().rounded(px(16.));
                    project.child(ring.border_2().border_color(cx.theme().ring))
                })
                .child(button)
                .children(mark.map(|mark: String| {
                    h_flex()
                        .absolute()
                        .right(px(-2.))
                        .bottom(px(-1.))
                        .h(px(18.))
                        .min_w(px(18.))
                        .px(px(3.))
                        .justify_center()
                        .rounded_full()
                        .text_size(px(10.))
                        .line_height(px(14.))
                        .font_bold()
                        .border_2()
                        .border_color(cx.theme().sidebar)
                        .bg(cx.theme().foreground)
                        .text_color(cx.theme().background)
                        .child(mark)
                }))
        };
        let projects = v_flex()
            .id("projects")
            .flex_1()
            .min_h_0()
            .w_full()
            .pt_1()
            .pb_2()
            .gap_2()
            .items_center()
            .overflow_y_scroll()
            .children(self.projects.iter().enumerate().map(project))
            .child(
                Button::new("add-project")
                    .ghost()
                    .size(px(46.))
                    .p_0()
                    .rounded(px(16.))
                    .child(
                        h_flex()
                            .size(px(38.))
                            .justify_center()
                            .rounded(px(12.))
                            .border(px(1.5))
                            .border_dashed()
                            .border_color(cx.theme().muted_foreground)
                            .text_color(cx.theme().muted_foreground)
                            .child(Icon::new(IconName::Plus).size(px(18.))),
                    )
                    .tooltip_placement(Placement::Right)
                    .tooltip_with_action(text::open_project(), &OpenProject, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
            );
        let settings = Button::new("settings")
            .ghost()
            .size(px(38.))
            .p_0()
            .rounded(px(12.))
            .when(self.in_settings, |button| {
                button.bg(cx.theme().sidebar_accent)
            })
            .child(
                Icon::new(IconName::Settings)
                    .size_5()
                    .text_color(match self.in_settings {
                        true => cx.theme().blue,
                        false => cx.theme().muted_foreground,
                    }),
            )
            .toggled(self.in_settings)
            .tooltip_placement(Placement::Right)
            .tooltip_with_action(text::settings(), &ToggleSettings, None)
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSettings), cx));
        v_flex()
            .flex_none()
            .w(px(64.))
            .h_full()
            .items_center()
            .child(projects)
            .child(div().flex_none().pb_3().child(settings))
    }

    /// What shows without a project.
    fn welcome(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let (title, hint) = match &self.problem {
            Some(e) => (text::cannot_open(None), text::error(e)),
            None => (text::no_project().into(), text::no_project_hint().into()),
        };
        let recent = self.core.recent();
        let row = |(ix, id): (usize, ProjectId)| {
            let (name, folder) = (self.core.name(id), self.core.folder(id));
            Button::new(("recent", ix))
                .ghost()
                .w_full()
                .h(px(56.))
                .px(px(14.))
                .rounded(px(12.))
                .tooltip(name.clone())
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(14.))
                        .text_size(px(15.))
                        .child(tile(initial(&name), project_color(ix), px(34.), px(11.)))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(14.5))
                                        .line_height(px(17.))
                                        .font_semibold()
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.5))
                                        .line_height(px(15.))
                                        .text_color(muted)
                                        .child(folder),
                                ),
                        ),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_recent(id, window, cx)))
        };
        let start = v_flex()
            .id("start")
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(px(480.))
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            // In the middle when it fits, and from the top when it does not.
            .child(div().flex_1())
            .child(
                v_flex()
                    .flex_none()
                    .w_full()
                    .px(px(56.))
                    .py_10()
                    .gap_7()
                    .child(
                        v_flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .text_size(px(34.))
                                    .line_height(relative(1.12))
                                    .font_bold()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(15.5))
                                    .line_height(relative(1.5))
                                    .text_color(muted)
                                    .child(hint),
                            ),
                    )
                    .child(self.start_buttons(window, cx))
                    .when(!recent.is_empty(), |start| {
                        let title = div().px(px(14.)).pb_1p5().text_size(px(12.5));
                        let title = title.line_height(px(15.)).font_semibold();
                        start.child(
                            v_flex()
                                .w_full()
                                .child(title.text_color(muted).child(text::recent()))
                                .children(recent.into_iter().enumerate().map(row)),
                        )
                    }),
            )
            .child(div().flex_1());
        let mark = div()
            .relative()
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(px(380.))
            .min_w_0()
            .h_full()
            .rounded_l(px(16.))
            .overflow_hidden()
            .bg(rgb(0x2347c5))
            .child(
                div()
                    .absolute()
                    .left(px(44.))
                    .top(px(70.))
                    .child(icons::mark(px(640.))),
            );
        let wide = window.viewport_size().width >= px(900.);
        h_flex()
            .size_full()
            .when(wide, |row| row.child(mark))
            .child(start)
    }

    /// Says if the file on the screen can be edited, and changes it.
    fn edit_button(&self, cx: &App) -> AnyElement {
        let editing = self.shown().and_then(|p| p.read(cx).is_editing());
        let (icon, name, hint) = match editing {
            Some(true) => (icons::IconName::Pencil, text::editing(), text::lock_file()),
            _ => (
                icons::IconName::Lock,
                text::read_only(),
                text::allow_editing(),
            ),
        };
        let state = h_flex()
            .flex_none()
            .gap_1p5()
            .text_size(px(12.))
            .text_color(cx.theme().muted_foreground)
            .child(Icon::new(icon).size_3())
            .child(name);
        // Nothing on the screen can be edited.
        if editing.is_none() {
            return state.into_any_element();
        }
        Button::new("edit")
            .ghost()
            .flex_none()
            .h(px(24.))
            .px_2()
            .rounded(px(7.))
            .accessibility_label(name)
            .tooltip_with_action(hint, &ToggleEdit, None)
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleEdit), cx))
            .child(state)
            .into_any_element()
    }

    fn start_buttons(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let open = Button::new("open-project")
            .primary()
            .h(px(44.))
            .px_5()
            .rounded(px(13.))
            .accessibility_label(text::open_project())
            .child(
                h_flex()
                    .gap(px(10.))
                    .text_size(px(14.5))
                    .font_semibold()
                    .child(Icon::new(IconName::FolderOpen).size(px(18.)))
                    .child(text::open_project()),
            )
            // The recent ones are below.
            .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx)));
        h_flex()
            .gap(px(14.))
            .child(open)
            .children(shortcut(&OpenProject, window, cx))
    }
}

/// The key of an action, drawn as in the rest of the app.
pub fn shortcut(action: &dyn Action, window: &Window, cx: &App) -> Option<Kbd> {
    Some(key_style(
        Kbd::global_binding_for_action(action, window)?,
        cx,
    ))
}

fn project_color(ix: usize) -> gpui::Hsla {
    rgb(COLORS[ix % COLORS.len()]).into()
}

/// Buttons in the top bar. Two quick clicks on them would also reach the bar, and maximize the window.
fn buttons(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .on_click(|_, _, cx| cx.stop_propagation())
}

/// A project in a list. The folder tells apart two with the same name.
fn name_and_folder(name: String, folder: String, cx: &App) -> gpui::Div {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            Icon::new(IconName::Folder)
                .size_4()
                .flex_none()
                .text_color(cx.theme().blue),
        )
        .child(div().flex_none().font_semibold().child(name))
        .child(div().min_w_0().truncate().text_color(muted).child(folder))
}

pub fn initial(name: &str) -> String {
    let letter = name.chars().find(|c| c.is_alphanumeric());
    let first = letter.or(name.chars().next());
    first.map_or(String::new(), |c| c.to_uppercase().collect())
}

/// Says if the language is another one.
fn apply_settings(settings: &Settings, window: &mut Window, cx: &mut App) -> bool {
    let new_language = apply_language(settings.language, window, cx);
    apply_theme(settings.theme, window, cx);
    let code_font = settings::installed_font(&settings.code_font, cx);
    Theme::update(cx, |theme| {
        theme.mono_font_size = px(settings.text_size.into());
        // GPUI Kit changes its own for another one if the system does not have it.
        theme.mono_font_family = code_font.unwrap_or(TypographyTokens::default().mono);
    });
    new_language
}

fn apply_language(language: Language, window: &mut Window, cx: &mut App) -> bool {
    let code = text::use_language(language);
    // GPUI Kit starts in English. It has texts of its own, such as the menu of a text field.
    let new = *gpui_kit::component::locale() != *code;
    if new {
        gpui_kit::component::set_locale(code);
        window.refresh();
    }
    if cfg!(target_os = "macos") {
        let quit = MenuItem::action(text::quit(), Quit);
        cx.set_menus([Menu::new(text::APP).items([quit])]);
    }
    new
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
impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.active() {
            _ if self.in_settings => {
                let settings = self.core.settings();
                let screen =
                    settings::screen(&self.settings, &self.typed_fonts, &settings, window, cx);
                sheet(cx).child(screen).into_any_element()
            }
            Some(project) => project.clone().into_any_element(),
            None => sheet(cx).child(self.welcome(window, cx)).into_any_element(),
        };
        let partial = self.shown().is_some_and(|p| p.read(cx).is_partial());
        let recovered = self.core.draft_files().into_iter();
        let recovered: Vec<_> = recovered.map(|(_, path)| path.name()).collect();
        let notice = match (&self.copied, &self.not_saved) {
            (Some(copied), _) => Some(copied.clone()),
            (None, Some(e)) => Some(format!("{} {}", text::not_saved(), text::error(e)).into()),
            (None, None) if !recovered.is_empty() => Some(text::recovered(&recovered).into()),
            (None, None) => partial.then(|| SharedString::from(text::not_watched())),
        };
        let notice = notice.map(|text| {
            div()
                .id("notice")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .px_3()
                .truncate()
                .child(text)
        });
        let summary = self.shown().and_then(|p| p.read(cx).summary());
        let summary = summary.map(|text| {
            div()
                .id("summary")
                .test_support()
                .role(Role::Group)
                .aria_label(text.clone())
                .flex_none()
                .child(text)
        });
        v_flex()
            .size_full()
            .bg(ground(cx))
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            // Around the bars too, so that Esc closes the settings from any button.
            .when(self.in_settings, |window| window.key_context("Settings"))
            .on_action(cx.listener(Self::on_open_project))
            .on_action(cx.listener(Self::on_close_project))
            .on_action(cx.listener(|this, _: &MoveProjectUp, _, cx| this.move_active(-1, cx)))
            .on_action(cx.listener(|this, _: &MoveProjectDown, _, cx| this.move_active(1, cx)))
            .on_action(cx.listener(Self::on_go_to_project))
            .on_action(cx.listener(Self::on_go_to_file))
            .on_action(cx.listener(Self::toggle_settings))
            .on_action(cx.listener(|this, _: &FindInFile, window, cx| {
                this.in_project(cx, |project, cx| project.find_in_file(window, cx))
            }))
            .on_action(cx.listener(|this, _: &SearchProject, window, cx| {
                this.in_project(cx, |project, cx| project.search_project(window, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleSide, window, cx| {
                this.in_project(cx, |project, cx| project.toggle_side(window, cx))
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.in_project(cx, |project, cx| project.close_front_tab(window, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleEdit, window, cx| {
                this.in_project(cx, |project, cx| project.toggle_edit(window, cx))
            }))
            .on_action(cx.listener(|this, _: &SaveFile, window, cx| {
                this.in_project(cx, |project, cx| project.save_front(window, cx))
            }))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| this.copy_path(false, cx)))
            .on_action(cx.listener(|this, _: &CopyPathWithLine, _, cx| this.copy_path(true, cx)))
            .on_action(cx.listener(|this, copy: &CopyHash, _, cx| this.copy_hash(copy, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.in_project(cx, |project, cx| project.go_to_tab(1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.in_project(cx, |project, cx| project.go_to_tab(-1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                this.in_project(cx, |project, cx| project.go_back(false, window, cx))
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                this.in_project(cx, |project, cx| project.go_back(true, window, cx))
            }))
            .on_action(cx.listener(|this, _: &NextChange, _, cx| {
                this.in_project(cx, |project, cx| project.go_to_change(true, cx))
            }))
            .on_action(cx.listener(|this, _: &PreviousChange, _, cx| {
                this.in_project(cx, |project, cx| project.go_to_change(false, cx))
            }))
            .child(self.top_bar(window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar(window, cx))
                    .child(div().flex_1().min_w_0().h_full().pr_2p5().child(body)),
            )
            .child(
                h_flex()
                    .justify_between()
                    .h(px(30.))
                    .flex_none()
                    .pl(px(76.))
                    .pr(px(18.))
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(div().flex_none().children(summary))
                    .children(notice)
                    .child(self.edit_button(cx)),
            )
    }
}

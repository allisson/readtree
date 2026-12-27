//! The window: the projects in the sidebar, the top bar and the footer.

use crate::go_to::GoTo;
use crate::project::{ProjectView, after_drawing, message};
use crate::settings::{FONTS, TypedFonts};
use crate::{picker, settings, text};
use gpui::prelude::*;
use gpui::{
    Action, App, Context, Entity, FocusHandle, Focusable as _, Menu, MenuItem, Role, Subscription,
    Window, actions, deferred, div, px, rgb,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::TypographyTokens;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::resizable::ResizableState;
use gpui_kit::component::setting::SettingsState;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Placement, Selectable as _, Sizable as _, Theme, ThemeMode,
    WindowExt as _, h_flex, v_flex,
};
use readtree_core::{
    Core, Error, Given, Language, Opened, ProjectId, RelPath, Session, Settings, TEXT_SIZES,
    Theme as Choice,
};
use std::sync::Arc;
use std::time::Duration;

actions!(
    readtree,
    [
        Quit,
        OpenProject,
        CloseProject,
        GoToFile,
        FindInFile,
        SearchProject,
        ToggleSide,
        CloseTab,
        NextTab,
        PreviousTab,
        NextChange,
        PreviousChange,
        NextPanel,
        PreviousPanel,
        ToggleSettings
    ]
);

/// White is readable on all of them, in both themes.
pub const COLORS: [u32; 6] = [0x1d5c8a, 0x8a3a5e, 0x59651c, 0x8f3f12, 0x2f6660, 0x5b4a8a];

/// Goes to a project by its place in the sidebar, from zero.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = readtree, no_json)]
pub struct GoToProject(pub usize);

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
    settings: Entity<SettingsState>,
    typed_fonts: TypedFonts,
    panels: Entity<ResizableState>,
    /// Why the last change of the settings or of the session was not saved.
    not_saved: Option<Error>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3 + FONTS.len()],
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
                cx.new(|cx| InputState::new(window, cx).default_value(name))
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
            let this = cx.weak_entity();
            let mut main = Self {
                go_to: cx.new(|cx| GoTo::new(this, core.clone(), window, cx)),
                core,
                projects: vec![],
                active: None,
                problem: None,
                in_settings: false,
                settings: cx.new(|cx| SettingsState::new(window, cx)),
                typed_fonts,
                panels: cx.new(|_| ResizableState::default()),
                not_saved: None,
                focus: cx.focus_handle(),
                _subscriptions: [active, appearance, lost, code, document],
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
                    if let Some(file) = file {
                        self.open_file(&self.projects[ix].clone(), file, window, cx);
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

    fn active(&self) -> Option<&Entity<ProjectView>> {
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
        let (core, panels) = (self.core.clone(), self.panels.clone());
        let project = cx.new(|cx| ProjectView::new(core, opened, color, panels, window, cx));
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
        self.focus.focus(window, cx);
        let this = cx.weak_entity();
        // The list of sections takes the keyboard only after it is drawn once.
        after_drawing(window, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                if this.in_settings && this.focus.is_focused(window) {
                    this.settings.focus_handle(cx).focus(window, cx);
                }
            });
        });
        cx.notify();
    }

    /// A dialog takes the keyboard from a click while it goes away, and then no shortcut would work.
    fn on_focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // GPUI Kit gives it back to an open dialog.
        if window.has_active_dialog(cx) {
            return;
        }
        match self.active().cloned() {
            _ if self.in_settings => self.settings.focus_handle(cx).focus(window, cx),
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
        if self.core.set_session(session) {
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
        window.open_dialog(cx, move |dialog, _, _| {
            let item = |&id: &ProjectId| {
                let (name, folder) = (core.name(id), core.folder(id));
                let item = CommandItem::new().label(name.clone());
                item.keywords([folder.clone()])
                    .child(move |_, cx| name_and_folder(name.clone(), folder.clone(), cx))
            };
            let (this, ids) = (this.clone(), recent.clone());
            let command = Command::new(&list)
                .bordered(false)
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

    fn on_go_to_file(&mut self, _: &GoToFile, window: &mut Window, cx: &mut Context<Self>) {
        let mut projects = self.projects.clone();
        if let Some(ix) = self.active {
            projects[..=ix].rotate_right(1);
        }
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.projects.iter().position(|p| p == project) {
            self.show(Ok(ix), window, cx);
            project.update(cx, |p, cx| p.open_file(path, None, true, window, cx));
        }
    }

    /// Closes the project on the screen, with everything it was doing. The next one takes its place.
    fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.active else { return };
        self.go_to.update(cx, |go_to, _| go_to.stop());
        self.projects.remove(ix);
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
            Choice::System => text::use_system(),
            Choice::Light => text::use_light(),
            Choice::Dark => text::use_dark(),
        };
        let resize =
            |by| cx.listener(move |this, _, window, cx| this.change_text_size(by, window, cx));
        let name = match self.in_settings {
            true => Some(text::settings().into()),
            false => self.active().map(|p| p.read(cx).name()),
        };
        let has_project = self.shown().is_some();
        h_flex()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(has_project, |bar| {
                bar.child(
                    button("toggle-side", IconName::PanelLeft)
                        .tooltip_with_action(text::toggle_side(), &ToggleSide, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSide), cx)),
                )
            })
            .child(div().min_w_0().truncate().text_sm().children(name))
            .when(has_project, |bar| {
                bar.child(
                    button("close-project", IconName::Close)
                        .tooltip(text::close_project())
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_project(window, cx)),
                        ),
                )
            })
            .when(self.in_settings, |bar| {
                bar.child(
                    button("close-settings", IconName::Close)
                        .tooltip_with_action(text::close_settings(), &ToggleSettings, None)
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(ToggleSettings), cx)
                        }),
                )
            })
            .child(div().flex_1())
            .when(has_project, |bar| {
                bar.child(
                    Button::new("go-to-file")
                        .outline()
                        .small()
                        .label(text::go_to_file())
                        .tooltip_with_action(text::go_to_file(), &GoToFile, None)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(GoToFile), cx)),
                )
            })
            .child(
                Button::new("smaller-text")
                    .ghost()
                    .small()
                    .label(text::SMALLER_TEXT_LABEL)
                    .tooltip(text::smaller_text())
                    .on_click(resize(-1)),
            )
            .child(
                Button::new("larger-text")
                    .ghost()
                    .small()
                    .label(text::LARGER_TEXT_LABEL)
                    .tooltip(text::larger_text())
                    .on_click(resize(1)),
            )
            .child(
                button("theme", theme_icon)
                    .tooltip(next)
                    .on_click(cx.listener(|this, _, window, cx| this.switch_theme(window, cx))),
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
            let active = self.active == Some(ix) && !self.in_settings;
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
                .with_size(px(44.))
                .selected(active)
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
                .child(
                    h_flex()
                        .size(px(34.))
                        .justify_center()
                        .rounded(cx.theme().radius)
                        .map(|tile| match missing {
                            true => tile
                                .bg(cx.theme().muted)
                                .text_color(cx.theme().muted_foreground),
                            false => tile
                                .bg(rgb(COLORS[project.color % COLORS.len()]))
                                .text_color(gpui::white()),
                        })
                        .when(active, |tile| {
                            tile.border_2().border_color(cx.theme().foreground)
                        })
                        .child(letter),
                )
                .children(name_on_focus);
            // Out of the button, which would cut what does not fit in it.
            div()
                .relative()
                .child(button)
                .children(mark.map(|mark: String| {
                    h_flex()
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-2.))
                        .h_4()
                        .min_w_4()
                        .px_1()
                        .justify_center()
                        .rounded_full()
                        .text_size(px(10.))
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
            .py_2()
            .gap_1()
            .items_center()
            .overflow_y_scroll()
            .children(self.projects.iter().enumerate().map(project))
            .child(
                Button::new("add-project")
                    .ghost()
                    .with_size(px(44.))
                    .icon(Icon::new(IconName::Plus).size_5())
                    .tooltip_placement(Placement::Right)
                    .tooltip_with_action(text::open_project(), &OpenProject, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
            );
        let settings = Button::new("settings")
            .ghost()
            .with_size(px(44.))
            .icon(Icon::new(IconName::Settings).size_5())
            .selected(self.in_settings)
            .toggled(self.in_settings)
            .tooltip_placement(Placement::Right)
            .tooltip_with_action(text::settings(), &ToggleSettings, None)
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSettings), cx));
        v_flex()
            .flex_none()
            .w(px(64.))
            .h_full()
            .items_center()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(projects)
            .child(div().flex_none().py_2().child(settings))
    }

    /// What shows without a project.
    fn welcome(&self, cx: &Context<Self>) -> gpui::Div {
        let message = match &self.problem {
            Some(e) => message(text::cannot_open(None), text::error(e), cx),
            None => message(text::no_project(), text::no_project_hint(), cx),
        };
        let recent = self.core.recent();
        let row = |(ix, id): (usize, ProjectId)| {
            let (name, folder) = (self.core.name(id), self.core.folder(id));
            Button::new(("recent", ix))
                .ghost()
                .w_full()
                .tooltip(name.clone())
                .child(name_and_folder(name, folder, cx))
                .on_click(cx.listener(move |this, _, window, cx| this.open_recent(id, window, cx)))
        };
        message
            .child(
                Button::new("open-project")
                    .primary()
                    .label(text::open_project())
                    // The recent ones are below.
                    .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))),
            )
            .when(!recent.is_empty(), |welcome| {
                let muted = cx.theme().muted_foreground;
                let title = div()
                    .px_3()
                    .text_sm()
                    .text_color(muted)
                    .child(text::recent());
                welcome.child(
                    v_flex()
                        .mt_4()
                        .w(px(640.))
                        .max_w_full()
                        .text_left()
                        .child(title)
                        .children(recent.into_iter().enumerate().map(row)),
                )
            })
    }
}

/// A project in a list. The folder tells apart two with the same name.
fn name_and_folder(name: String, folder: String, cx: &App) -> gpui::Div {
    let muted = cx.theme().muted_foreground;
    h_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(div().flex_none().child(name))
        .child(div().min_w_0().truncate().text_color(muted).child(folder))
}

fn initial(name: &str) -> String {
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
        let border = cx.theme().border;
        let body = match self.active() {
            _ if self.in_settings => {
                let (state, main) = (&self.settings, cx.weak_entity());
                settings::screen(state, &self.typed_fonts, &self.core, main, window, cx)
                    .into_any_element()
            }
            Some(project) => project.clone().into_any_element(),
            None => self.welcome(cx).into_any_element(),
        };
        let partial = self.shown().is_some_and(|p| p.read(cx).is_partial());
        let notice = match &self.not_saved {
            Some(e) => Some(format!("{} {}", text::not_saved(), text::error(e)).into()),
            None => partial.then(|| gpui::SharedString::from(text::not_watched())),
        };
        let name = self.shown().map(|p| p.read(cx).name());
        let head = self.shown().and_then(|p| p.read(cx).head.as_ref());
        let head = head.map(|head| {
            let text = text::head(head);
            div()
                .id("branch")
                .test_support()
                .role(Role::Status)
                .aria_label(text.clone())
                .min_w_0()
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
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            // Around the bars too, so that Esc closes the settings from any button.
            .when(self.in_settings, |window| window.key_context("Settings"))
            .on_action(cx.listener(Self::on_open_project))
            .on_action(
                cx.listener(|this, _: &CloseProject, window, cx| this.close_project(window, cx)),
            )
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
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.in_project(cx, |project, cx| project.go_to_tab(1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| {
                this.in_project(cx, |project, cx| project.go_to_tab(-1, window, cx))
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
                    .child(div().flex_1().min_w_0().h_full().child(body)),
            )
            .child(
                h_flex()
                    .justify_between()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .border_t_1()
                    .border_color(border)
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_3()
                            .child(div().flex_none().child(name.unwrap_or_default()))
                            .children(head)
                            .children(summary),
                    )
                    .children(notice.map(|n| div().px_3().truncate().child(n)))
                    .child(div().flex_none().child(text::read_only())),
            )
    }
}

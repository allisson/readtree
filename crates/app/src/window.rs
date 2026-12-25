//! The window: the projects in the sidebar, the top bar and the footer.

use crate::go_to::GoTo;
use crate::project::{ProjectView, message};
use crate::{picker, text};
use gpui::prelude::*;
use gpui::{
    Action, App, Context, Entity, FocusHandle, Subscription, Window, actions, deferred, div, px,
    rgb,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::resizable::ResizableState;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Placement, Selectable as _, Sizable as _, Theme, ThemeMode,
    WindowExt as _, h_flex, v_flex,
};
use readtree_core::{
    Core, Error, Given, Opened, ProjectId, RelPath, Session, Settings, TEXT_SIZES, Theme as Choice,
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
        NextPanel,
        PreviousPanel
    ]
);

/// White is readable on all of them, in both themes.
const COLORS: [u32; 6] = [0x1d5c8a, 0x8a3a5e, 0x59651c, 0x8f3f12, 0x2f6660, 0x5b4a8a];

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
    panels: Entity<ResizableState>,
    /// Why the last change of the settings or of the session was not saved.
    not_saved: Option<Error>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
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
                        project.read(cx).on_window_active();
                    }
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
            let this = cx.weak_entity();
            let mut main = Self {
                go_to: cx.new(|cx| GoTo::new(this, core.clone(), window, cx)),
                core,
                projects: vec![],
                active: None,
                problem: None,
                panels: cx.new(|_| ResizableState::default()),
                not_saved: None,
                focus: cx.focus_handle(),
                _subscriptions: [active, appearance],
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
        if self.active.is_some() && self.active == what.as_ref().ok().copied() {
            return;
        }
        if let Some(old) = self.active() {
            old.clone().update(cx, |old, cx| old.leave(window, cx));
        }
        self.active = what.as_ref().ok().copied();
        self.problem = what.err();
        self.enter(window, cx);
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
                .placeholder(text::FIND_RECENT)
                .empty(|_, _, _| div().p_4().child(text::NO_RECENT_FOUND))
                .group(CommandGroup::new().item(CommandItem::new().label(text::CHOOSE_FOLDER)))
                .group(
                    CommandGroup::new()
                        .label(text::RECENT)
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

    /// Runs `f` in the project on the screen.
    fn in_project(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut ProjectView, &mut Context<ProjectView>),
    ) {
        if let Some(project) = self.active().filter(|p| !p.read(cx).is_missing()) {
            project.clone().update(cx, f);
        }
    }

    /// Uses the settings from now on, and saves them.
    fn change_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.core.set_settings(settings);
        self.save(cx);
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
        let mut settings = self.core.settings();
        let size = settings.text_size.saturating_add_signed(by);
        if !TEXT_SIZES.contains(&size) {
            return;
        }
        settings.text_size = size;
        self.change_settings(settings, cx);
        Theme::update(cx, |theme| theme.mono_font_size = px(size.into()));
        self.in_project(cx, |project, cx| project.fit_text_size(window, cx));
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
        let name = self.active().map(|p| p.read(cx).name());
        let has_project = self.active.is_some();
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
            .child(div().min_w_0().truncate().text_sm().children(name))
            .when(has_project, |bar| {
                bar.child(
                    button("close-project", IconName::Close)
                        .tooltip(text::CLOSE_PROJECT)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_project(window, cx)),
                        ),
                )
            })
            .child(div().flex_1())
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

    /// One button for each project, and one to open another.
    fn sidebar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let project = |(ix, project): (usize, &Entity<ProjectView>)| {
            let project = project.read(cx);
            let missing = project.is_missing();
            let letter = initial(&project.name());
            let name = match missing {
                true => text::unavailable(&project.name()).into(),
                false => project.name(),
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
            button
                .child(
                    h_flex()
                        .size(px(34.))
                        .justify_center()
                        .rounded(cx.theme().radius)
                        .bg(rgb(COLORS[project.color % COLORS.len()]))
                        .text_color(gpui::white())
                        .when(active, |tile| {
                            tile.border_2().border_color(cx.theme().foreground)
                        })
                        .when(missing, |tile| tile.opacity(0.5))
                        .child(letter),
                )
                .when(missing, |button| {
                    let mark = div().absolute().top_0().right_0().size_4().rounded_full();
                    let mark = mark.flex().items_center().justify_center().text_xs();
                    let (back, front) = (cx.theme().foreground, cx.theme().background);
                    button.child(mark.bg(back).text_color(front).child("!"))
                })
                .children(name_on_focus)
        };
        v_flex()
            .id("projects")
            .flex_none()
            .w(px(64.))
            .h_full()
            .py_2()
            .gap_1()
            .items_center()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(cx.theme().border)
            .children(self.projects.iter().enumerate().map(project))
            .child(
                Button::new("add-project")
                    .ghost()
                    .with_size(px(44.))
                    .icon(Icon::new(IconName::Plus).size_5())
                    .tooltip_placement(Placement::Right)
                    .tooltip_with_action(text::OPEN_PROJECT, &OpenProject, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
            )
    }

    /// What shows without a project.
    fn welcome(&self, cx: &Context<Self>) -> gpui::Div {
        let message = match &self.problem {
            Some(e) => message(text::cannot_open(None), text::error(e), cx),
            None => message(text::NO_PROJECT, text::NO_PROJECT_HINT, cx),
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
                    .label(text::OPEN_PROJECT)
                    // The recent ones are below.
                    .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))),
            )
            .when(!recent.is_empty(), |welcome| {
                let muted = cx.theme().muted_foreground;
                let title = div().px_3().text_sm().text_color(muted).child(text::RECENT);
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
            Some(project) => project.clone().into_any_element(),
            None => self.welcome(cx).into_any_element(),
        };
        let partial = self.active().is_some_and(|p| p.read(cx).is_partial());
        let notice = match &self.not_saved {
            Some(e) => Some(format!("{} {}", text::NOT_SAVED, text::error(e)).into()),
            None => partial.then(|| gpui::SharedString::from(text::NOT_WATCHED)),
        };
        let name = self.active().map(|p| p.read(cx).name());
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_open_project))
            .on_action(
                cx.listener(|this, _: &CloseProject, window, cx| this.close_project(window, cx)),
            )
            .on_action(cx.listener(Self::on_go_to_project))
            .on_action(cx.listener(Self::on_go_to_file))
            .on_action(cx.listener(|this, _: &FindInFile, _, cx| {
                this.in_project(cx, |project, cx| project.find_in_file(cx))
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
                    .child(name.unwrap_or_default())
                    .children(notice.map(|n| div().px_3().truncate().child(n)))
                    .child(text::READ_ONLY),
            )
    }
}

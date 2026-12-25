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
use gpui_kit::component::resizable::ResizableState;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Placement, Selectable as _, Sizable as _, Theme, ThemeMode,
    h_flex, v_flex,
};
use readtree_core::{Core, Error, ProjectId, RelPath, Settings, TEXT_SIZES, Theme as Choice};
use std::sync::Arc;

actions!(
    readtree,
    [
        Quit,
        OpenProject,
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
    /// Why the last change of the settings was not saved.
    not_saved: Option<Error>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl Main {
    pub fn new(
        core: Arc<Core>,
        opened: Vec<Result<ProjectId, Error>>,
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
            // The last folder shows, unless one did not open.
            let (mut last, mut problem) = (None, None);
            for folder in opened {
                match folder {
                    Ok(id) => last = Some(main.add(id, window, cx)),
                    Err(e) => problem = Some(e),
                }
            }
            match (problem, last) {
                (Some(e), _) => main.show(Err(e), window, cx),
                (None, Some(ix)) => main.show(Ok(ix), window, cx),
                (None, None) => {}
            }
            main
        })
    }

    fn active(&self) -> Option<&Entity<ProjectView>> {
        self.active.map(|ix| &self.projects[ix])
    }

    /// The place of the project in the sidebar. One that is already open keeps its own.
    fn add(&mut self, id: ProjectId, window: &mut Window, cx: &mut Context<Self>) -> usize {
        if let Some(ix) = self.projects.iter().position(|p| p.read(cx).id() == id) {
            return ix;
        }
        let taken = |color| self.projects.iter().any(|p| p.read(cx).color == color);
        let color = (0..).find(|&color| !taken(color)).unwrap();
        let (core, panels) = (self.core.clone(), self.panels.clone());
        let project = cx.new(|cx| ProjectView::new(core, id, color, panels, window, cx));
        // The footer shows if its watch is partial.
        cx.observe(&project, |_, _, cx| cx.notify()).detach();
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
        cx.notify();
    }

    fn on_open_project(&mut self, _: &OpenProject, window: &mut Window, cx: &mut Context<Self>) {
        let opened = picker::open_project(self.core.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(opened) = opened.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let what = opened.map(|id| this.add(id, window, cx));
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
        if let Some(project) = self.active() {
            project.clone().update(cx, f);
        }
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
            let (name, active) = (project.name(), self.active == Some(ix));
            // The tooltip shows only with the mouse.
            let focused = project.button.is_focused(window) && window.last_input_was_keyboard();
            let name_on_focus = focused.then(|| {
                let name = div()
                    .absolute()
                    .top_2()
                    .left(px(52.))
                    .px_2()
                    .py_1()
                    .text_sm();
                let name = name
                    .whitespace_nowrap()
                    .border_1()
                    .rounded(cx.theme().radius);
                let (background, border) = (cx.theme().popover, cx.theme().border);
                deferred(
                    name.bg(background)
                        .border_color(border)
                        .child(project.name()),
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
                        .child(initial(&name)),
                )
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
    fn welcome(&self, cx: &App) -> gpui::Div {
        let message = match &self.problem {
            Some(e) => message(text::cannot_open(None), text::error(e), cx),
            None => message(text::NO_PROJECT, text::NO_PROJECT_HINT, cx),
        };
        message.child(
            Button::new("open-project")
                .primary()
                .label(text::OPEN_PROJECT)
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenProject), cx)),
        )
    }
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

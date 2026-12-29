//! The settings screen (docs/spec.md, section 4.5), and what the settings of the code mean in pixels and fonts.

use crate::icons::IconName;
use crate::look::{MEDIUM, icon_button, key_style, segments};
use crate::text;
use crate::window::{self, Main};
use gpui::prelude::*;
use gpui::{
    Action, AnyElement, App, Context, Entity, FocusHandle, FontFeatures, KeyDownEvent, Pixels,
    Role, ScrollHandle, SharedString, StyledText, Window, div, font, point, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::component::input::{Input, InputState, Rope};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, Theme, h_flex, v_flex,
};
use readtree_core::{Language, LineHeight, Settings, TEXT_SIZES, Theme as Choice};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// No computer has it, so it shows which font the system uses in place of a missing one.
const MISSING_FONT: &str = "readtree-font-that-does-not-exist";

/// The height of a line, in sizes of its text.
pub fn lines(settings: &Settings) -> f32 {
    match settings.line_height {
        LineHeight::Compact => 1.45,
        LineHeight::Normal => 1.65,
        LineHeight::Relaxed => 1.9,
    }
}

pub fn line_height(settings: &Settings) -> Pixels {
    (px(settings.text_size.into()) * lines(settings)).round()
}

pub fn font_features(settings: &Settings) -> FontFeatures {
    match settings.ligatures {
        true => FontFeatures::default(),
        // Some fonts join the signs in one of them, and some in the other.
        false => FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])),
    }
}

type FontName = fn(&mut Settings) -> &mut String;

/// The fonts that the person types, each one with its name on the screen.
pub const FONTS: [(text::Text, FontName); 2] = [
    (text::code_font, |s| &mut s.code_font),
    (text::document_font, |s| &mut s.document_font),
];

/// The fields of [`FONTS`].
pub type TypedFonts = [Entity<InputState>; FONTS.len()];

/// `None` if the name is empty or this computer does not have it.
///
/// shortcut: the system remembers a name that it did not find, so a font installed while the app is open
/// may only work after opening the app again. Look at the list of fonts, slower, if someone needs it.
pub fn installed_font(name: &str, cx: &App) -> Option<SharedString> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let fonts = cx.text_system();
    let id = fonts.resolve_font(&font(name.to_string()));
    // The font used for a missing one also has a name that the person may type.
    let same_name = || {
        let found = fonts.get_font_for_id(id);
        found.is_some_and(|f| f.family.eq_ignore_ascii_case(name))
    };
    let found = id != fonts.resolve_font(&font(MISSING_FONT)) || same_name();
    found.then(|| name.to_string().into())
}

const SECTIONS: [(text::Text, IconName); 5] = [
    (text::general, IconName::SlidersHorizontal),
    (text::appearance, IconName::Palette),
    (text::reading, IconName::BookOpen),
    (text::diff, IconName::GitCompare),
    (text::shortcuts, IconName::Keyboard),
];

/// Where the person is in the screen.
pub struct Place {
    section: usize,
    /// Of the list of sections.
    pub focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Place {
    pub fn new(cx: &App) -> Self {
        Self {
            section: 0,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
        }
    }

    fn go_to(&mut self, section: usize) {
        self.section = section;
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    /// The arrows open another section right away. The shortcuts have nothing for Tab to stop at, so the
    /// other keys are how the keyboard scrolls them.
    fn on_key(&mut self, event: &KeyDownEvent) -> bool {
        if event.keystroke.modifiers.modified() {
            return false;
        }
        let last = SECTIONS.len() - 1;
        let page = self.scroll.bounds().size.height - px(40.);
        let scroll = |by: Pixels| {
            let y = self.scroll.offset().y + by;
            let y = y.min(px(0.)).max(-self.scroll.max_offset().y);
            self.scroll.set_offset(point(px(0.), y));
        };
        match event.keystroke.key.as_str() {
            "up" => self.go_to(self.section.saturating_sub(1)),
            "down" => self.go_to(last.min(self.section + 1)),
            "home" => self.go_to(0),
            "end" => self.go_to(last),
            "pageup" => scroll(page),
            "pagedown" => scroll(-page),
            _ => return false,
        }
        true
    }
}

pub fn screen(
    place: &Place,
    typed_fonts: &TypedFonts,
    settings: &Settings,
    window: &Window,
    cx: &Context<Main>,
) -> impl IntoElement {
    let rows = match place.section {
        0 => general(settings, cx),
        1 => appearance(settings, typed_fonts, cx),
        2 => reading(settings, cx),
        3 => diff(settings, cx),
        _ => shortcuts(window, cx),
    };
    let page = v_flex()
        .id("settings-page")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&place.scroll)
        .child(
            v_flex()
                .flex_none()
                .w_full()
                .max_w(px(704.))
                .mx_auto()
                .px_8()
                .py(px(26.))
                .children(rows),
        );
    h_flex()
        .size_full()
        .items_stretch()
        .child(sections(place, window, cx))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(page)
                .vertical_scrollbar(&place.scroll),
        )
}

/// The list of sections takes the keyboard as one, like the tree.
fn sections(place: &Place, window: &Window, cx: &Context<Main>) -> impl IntoElement {
    let theme = cx.theme();
    let ring = match place.focus.is_focused(window) && window.last_input_was_keyboard() {
        true => theme.ring,
        false => gpui::transparent_black(),
    };
    let row = |(ix, (name, icon)): (usize, (text::Text, IconName))| {
        let open = place.section == ix;
        h_flex()
            .id(ix)
            .test_support()
            .role(Role::TreeItem)
            .aria_label(name())
            .aria_selected(open)
            .h(px(36.))
            .px(px(11.))
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .map(|row| match open {
                true => row
                    .border_color(ring)
                    .bg(theme.sidebar_accent)
                    .text_color(theme.blue)
                    .font_semibold(),
                false => row
                    .text_color(theme.muted_foreground)
                    .hover(|row| row.bg(theme.list_hover)),
            })
            .child(Icon::new(icon).size_4().flex_none())
            .child(div().min_w_0().truncate().child(name()))
            .on_click(cx.listener(move |main, _, _, cx| {
                main.settings.go_to(ix);
                cx.notify();
            }))
    };
    let restore = Button::new("restore")
        .ghost()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(10.))
        .accessibility_label(text::restore_defaults())
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child(text::restore_defaults()),
        )
        .on_click(cx.listener(|main, _, window, cx| {
            main.change_settings(|settings| *settings = Settings::default(), window, cx)
        }));
    v_flex()
        .flex_none()
        .w(px(210.))
        .h_full()
        .py_5()
        .px_3()
        .border_r_1()
        .border_color(theme.border)
        .text_size(px(13.5))
        .child(
            div()
                .mx_3()
                .mb(px(18.))
                .text_size(px(20.))
                .line_height(px(24.))
                .font_bold()
                .child(text::settings()),
        )
        .child(
            v_flex()
                .id("sections")
                .track_focus(&place.focus)
                .gap_1()
                .on_key_down(cx.listener(|main, event, _, cx| {
                    if main.settings.on_key(event) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .children(SECTIONS.into_iter().enumerate().map(row)),
        )
        .child(div().flex_1())
        .child(h_flex().child(restore))
}

/// One setting: its name, what it does and how to change it.
fn row(
    name: &'static str,
    hint: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let hint = hint.into();
    h_flex()
        // In a narrow window the control goes below.
        .flex_wrap()
        .justify_between()
        .gap_x_5()
        .gap_y_2()
        .min_h(px(59.))
        .py_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            v_flex()
                .flex_1()
                .min_w(px(180.))
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(17.))
                        .font_weight(MEDIUM)
                        .child(name),
                )
                .when(!hint.is_empty(), |texts| {
                    texts.child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(16.))
                            .text_color(cx.theme().muted_foreground)
                            .child(hint),
                    )
                }),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

fn choice<T: Copy + PartialEq + 'static, const N: usize>(
    id: &'static str,
    values: [(T, &'static str); N],
    now: T,
    set: fn(&mut Settings, T),
    cx: &Context<Main>,
) -> impl IntoElement {
    let chosen = values.iter().position(|(value, _)| *value == now);
    let choose = cx.listener(move |main, &ix: &usize, window, cx| {
        main.change_settings(|settings| set(settings, values[ix].0), window, cx)
    });
    let names = values.map(|(_, name)| name);
    segments(id, names, chosen, cx.theme().muted, choose, cx)
}

fn switch(
    name: &'static str,
    on: bool,
    set: fn(&mut Settings, bool),
    cx: &Context<Main>,
) -> impl IntoElement {
    Switch::new(name)
        .large()
        .checked(on)
        .accessibility_label(name)
        .on_click(cx.listener(move |main, &on: &bool, window, cx| {
            main.change_settings(|settings| set(settings, on), window, cx)
        }))
}

fn general(settings: &Settings, cx: &Context<Main>) -> Vec<AnyElement> {
    let languages = [
        (Language::System, text::system()),
        (Language::English, text::ENGLISH),
        (Language::Portuguese, text::PORTUGUESE_NAME),
    ];
    let set = |s: &mut Settings, language| s.language = language;
    let language = choice("language", languages, settings.language, set, cx);
    let starts = [(true, text::resume()), (false, text::start_empty())];
    let start = choice(
        "start",
        starts,
        settings.resume,
        |s, resume| s.resume = resume,
        cx,
    );
    let version = div().text_size(px(13.)).child(env!("CARGO_PKG_VERSION"));
    vec![
        row(text::language(), "", language, cx),
        row(text::when_opened(), text::when_opened_hint(), start, cx),
        row(text::version(), text::version_hint(), version, cx),
    ]
}

fn appearance(
    settings: &Settings,
    typed_fonts: &TypedFonts,
    cx: &Context<Main>,
) -> Vec<AnyElement> {
    let heights = [
        (LineHeight::Compact, text::compact()),
        (LineHeight::Normal, text::normal()),
        (LineHeight::Relaxed, text::relaxed()),
    ];
    let set = |s: &mut Settings, height| s.line_height = height;
    let height = choice("line-height", heights, settings.line_height, set, cx);
    let size = |id, icon, name, by| {
        let next = settings.text_size.saturating_add_signed(by);
        icon_button(id, icon, cx)
            .accessibility_label(name)
            .disabled(!TEXT_SIZES.contains(&next))
            .on_click(cx.listener(move |main, _, window, cx| {
                main.change_settings(|settings| settings.text_size = next, window, cx)
            }))
    };
    let size = h_flex()
        .gap_1()
        .p(px(2.))
        .rounded(px(11.))
        .bg(cx.theme().muted)
        .child(size("smaller", IconName::Minus, text::smaller_text(), -1))
        .child(
            div()
                .w(px(48.))
                .text_center()
                .text_size(px(13.))
                .font_semibold()
                .child(text::pixels(settings.text_size)),
        )
        .child(size("larger", IconName::Plus, text::larger_text(), 1));
    let mut now = settings.clone();
    let hints = [text::any_font(), text::document_font_hint()];
    let fonts = std::array::from_fn::<_, { FONTS.len() }, _>(|ix| {
        let ((name, font), typed) = (FONTS[ix], &typed_fonts[ix]);
        let input = Input::new(typed)
            .aria_label(name())
            .w(px(200.))
            .pl_3()
            .rounded(px(10.))
            .bg(gpui::transparent_black())
            .border_color(cx.theme().muted_foreground)
            .text_size(px(13.));
        // `Input` has another `h`, only for one with many lines.
        let input = Styled::h(input, px(34.));
        let typed = font(&mut now).trim();
        let hint = text::typed_font(typed, installed_font(typed, cx).is_some());
        row(name(), hint.unwrap_or(hints[ix].into()), input, cx)
    });
    let ligatures = text::ligatures();
    let join = switch(ligatures, settings.ligatures, |s, on| s.ligatures = on, cx);
    let mut rows = vec![
        themes(settings.theme, cx).into_any_element(),
        preview(settings, cx).into_any_element(),
    ];
    rows.extend(fonts);
    rows.extend([
        row(text::text_size(), text::text_size_hint(), size, cx),
        row(text::line_height(), text::line_height_hint(), height, cx),
        row(ligatures, text::ligatures_hint(), join, cx),
    ]);
    rows
}

/// Each theme as a small window with its colors.
fn themes(now: Choice, cx: &Context<Main>) -> impl IntoElement {
    let [light, dark] = [&cx.theme().light_theme, &cx.theme().dark_theme].map(|config| {
        let mut theme = Theme::default();
        theme.apply_config(config);
        Rc::new(theme)
    });
    let half = |theme: &Theme, corners: Range<bool>| {
        let line = |color| div().h_1().rounded(px(2.)).bg(color);
        h_flex()
            .flex_1()
            .items_stretch()
            .gap_1p5()
            .p(px(9.))
            .bg(theme.sidebar)
            .when(corners.start, |half| half.rounded_l(px(12.)))
            .when(corners.end, |half| half.rounded_r(px(12.)))
            .child(
                v_flex()
                    .w(px(18.))
                    .gap_1()
                    .child(line(theme.blue))
                    .child(line(theme.muted_foreground)),
            )
            .child(div().flex_1().rounded(px(6.)).bg(theme.background))
    };
    let all = [
        (Choice::System, text::system(), vec![&light, &dark]),
        (Choice::Light, text::light(), vec![&light]),
        (Choice::Dark, text::dark(), vec![&dark]),
    ];
    let theme = cx.theme();
    h_flex()
        .mb_5()
        .gap_4()
        .children(all.into_iter().map(|(choice, name, halves)| {
            let chosen = choice == now;
            let last = halves.len() - 1;
            let halves = halves.into_iter().enumerate();
            let halves = halves.map(|(ix, theme)| half(theme, ix == 0..ix == last));
            let (width, color) = match chosen {
                true => (2.5, theme.blue),
                false => (1., theme.border),
            };
            let ring = theme.ring;
            v_flex()
                .id(name)
                .test_support()
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_selected(chosen)
                .tab_index(0)
                .flex_1()
                .gap_2()
                .cursor_pointer()
                .rounded(px(12.))
                .focus_visible(|card| card.text_color(ring).underline())
                .child(
                    h_flex()
                        .h(px(72.))
                        .items_stretch()
                        .rounded(px(12.))
                        .shadow(vec![gpui::BoxShadow {
                            color,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(width),
                            inset: false,
                        }])
                        .children(halves),
                )
                .child(
                    div()
                        .text_center()
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .when(chosen, |name| name.font_semibold())
                        .child(name),
                )
                .on_click(cx.listener(move |main, _, window, cx| {
                    main.change_settings(|settings| settings.theme = choice, window, cx)
                }))
        }))
}

fn preview(settings: &Settings, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    let code = Rope::from(text::PREVIEW_CODE);
    let mut colors = SyntaxHighlighter::new("rust");
    colors.update(None, &code, None);
    let colors = colors.styles(&(0..code.len()), theme.highlight_theme.as_ref());
    v_flex()
        .mb_5()
        .px_5()
        .py_4()
        .gap(px(10.))
        .rounded(px(14.))
        .bg(theme.muted)
        .text_size(px(settings.text_size.into()))
        .line_height(line_height(settings))
        .font_features(font_features(settings))
        .child(
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(theme.mono_font_family.clone())
                .child(StyledText::new(text::PREVIEW_CODE).with_highlights(colors)),
        )
        .child(
            div()
                .text_color(theme.muted_foreground)
                .when_some(installed_font(&settings.document_font, cx), |d, font| {
                    d.font_family(font)
                })
                .child(text::preview_document()),
        )
}

fn reading(settings: &Settings, cx: &Context<Main>) -> Vec<AnyElement> {
    let (wrap, numbers) = (text::wrap_lines(), text::line_numbers());
    let wrap_lines = switch(wrap, settings.wrap_lines, |s, on| s.wrap_lines = on, cx);
    let line_numbers = switch(
        numbers,
        settings.line_numbers,
        |s, on| s.line_numbers = on,
        cx,
    );
    let widths = [(2, "2"), (4, "4"), (8, "8")];
    let set = |s: &mut Settings, width| s.tab_width = width;
    let width = choice("tab-width", widths, settings.tab_width, set, cx);
    let views = [(true, text::reading()), (false, text::source())];
    let set = |s: &mut Settings, reading| s.open_reading = reading;
    let markdown = choice("markdown", views, settings.open_reading, set, cx);
    vec![
        row(wrap, text::wrap_lines_hint(), wrap_lines, cx),
        row(numbers, "", line_numbers, cx),
        row(text::tab_width(), text::tab_width_hint(), width, cx),
        row(
            text::open_markdown(),
            text::open_markdown_hint(),
            markdown,
            cx,
        ),
    ]
}

fn diff(settings: &Settings, cx: &Context<Main>) -> Vec<AnyElement> {
    let formats = [(false, text::unified()), (true, text::side_by_side())];
    let set = |s: &mut Settings, side_by_side| s.side_by_side = side_by_side;
    let format = choice("diff-format", formats, settings.side_by_side, set, cx);
    let around = [(Some(3), "3"), (Some(10), "10"), (None, text::whole_file())];
    let set = |s: &mut Settings, lines| s.diff_lines = lines;
    let lines = choice("diff-lines", around, settings.diff_lines, set, cx);
    vec![
        row(text::diff_format(), text::diff_format_hint(), format, cx),
        row(text::diff_lines(), text::diff_lines_hint(), lines, cx),
    ]
}

/// The keys come from what `main.rs` binds, so the list always tells the truth.
fn shortcuts(window: &Window, cx: &App) -> Vec<AnyElement> {
    let actions: [(&str, &[&dyn Action]); 19] = [
        (text::go_to_file(), &[&window::GoToFile]),
        (text::find_in_file(), &[&window::FindInFile]),
        (text::search_project(), &[&window::SearchProject]),
        (
            text::go_to_project(),
            &[&window::GoToProject(0), &window::GoToProject(8)],
        ),
        (text::next_tab(), &[&window::NextTab]),
        (text::previous_tab(), &[&window::PreviousTab]),
        (text::go_back(), &[&window::GoBack]),
        (text::go_forward(), &[&window::GoForward]),
        (text::next_change(), &[&window::NextChange]),
        (text::previous_change(), &[&window::PreviousChange]),
        (text::copy_path(), &[&window::CopyPath]),
        (text::copy_path_with_line(), &[&window::CopyPathWithLine]),
        (text::close_tab(), &[&window::CloseTab]),
        (text::allow_or_lock(), &[&window::ToggleEdit]),
        (text::save_file(), &[&window::SaveFile]),
        (text::toggle_side(), &[&window::ToggleSide]),
        (text::open_project(), &[&window::OpenProject]),
        (text::settings(), &[&window::ToggleSettings]),
        // Only macOS has it.
        (text::quit(), &[&window::Quit]),
    ];
    let shortcut = |(name, actions): (&'static str, &[&dyn Action])| {
        let find = |action: &&dyn Action| Kbd::global_binding_for_action(*action, window);
        let keys: Vec<_> = actions.iter().filter_map(find).collect();
        (!keys.is_empty()).then(|| {
            let all = keys.into_iter().enumerate().flat_map(|(ix, key)| {
                let to = (ix > 0).then(|| div().text_size(px(13.)).child(text::to()));
                let key = key_style(key, cx);
                [
                    to.map(|to| to.into_any_element()),
                    Some(key.into_any_element()),
                ]
            });
            let keys = h_flex()
                .id(name)
                .test_support()
                .role(Role::Group)
                .aria_label(name)
                .gap_1p5()
                .children(all.flatten());
            row(name, "", keys, cx)
        })
    };
    actions.into_iter().filter_map(shortcut).collect()
}

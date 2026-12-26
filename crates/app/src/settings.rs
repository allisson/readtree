//! The settings screen (docs/spec.md, section 4.5), and what the settings of the code mean in pixels and fonts.

use crate::text;
use crate::window::{self, Main};
use gpui::prelude::*;
use gpui::{
    Action, AnyWindowHandle, App, Entity, Focusable as _, FontFeatures, Pixels, Role, SharedString,
    StyleRefinement, WeakEntity, Window, div, font, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::setting::{
    NumberFieldOptions, SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage,
    Settings as SettingsView, SettingsState,
};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use readtree_core::{Core, Language, LineHeight, Settings, TEXT_SIZES, Theme};
use std::sync::Arc;

/// No computer has it, so it shows which font the system uses in place of a missing one.
const MISSING_FONT: &str = "readtree-font-that-does-not-exist";

/// The height of a line, in sizes of its text.
pub fn lines(settings: &Settings) -> f32 {
    match settings.line_height {
        LineHeight::Compact => 1.3,
        LineHeight::Normal => 1.5,
        LineHeight::Relaxed => 1.75,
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

/// Reads and changes the settings from the fields of the screen.
#[derive(Clone)]
struct Link {
    core: Arc<Core>,
    main: WeakEntity<Main>,
    window: AnyWindowHandle,
}

impl Link {
    fn change(&self, cx: &mut App, change: impl FnOnce(&mut Settings)) {
        if !self.core.change_settings(change) {
            return;
        }
        let (main, window) = (self.main.clone(), self.window);
        // The window is busy with the event of the field until this ends.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                main.update(cx, |main, cx| main.use_settings(window, cx))
            });
        });
    }

    fn choice<T: Copy + PartialEq + 'static, const N: usize>(
        &self,
        values: [(T, &'static str); N],
        get: fn(&Settings) -> T,
        set: fn(&mut Settings, T),
    ) -> SettingField<SharedString> {
        let (read, write) = (self.clone(), self.clone());
        let options = values.map(|(_, label)| (label.into(), label.into()));
        SettingField::dropdown(
            options.into(),
            move |_| {
                let now = get(&read.core.settings());
                let found = values.iter().find(|(value, _)| *value == now);
                found.map(|(_, label)| *label).unwrap_or_default().into()
            },
            move |chosen, cx| {
                if let Some(&(value, _)) = values.iter().find(|(_, label)| chosen == *label) {
                    write.change(cx, move |settings| set(settings, value));
                }
            },
        )
    }

    fn switch(
        &self,
        get: fn(&Settings) -> bool,
        set: fn(&mut Settings, bool),
    ) -> SettingField<bool> {
        let (read, write) = (self.clone(), self.clone());
        SettingField::switch(
            move |_| get(&read.core.settings()),
            move |on, cx| write.change(cx, move |s| set(s, on)),
        )
    }
}

pub fn screen(
    state: &Entity<SettingsState>,
    typed_fonts: &TypedFonts,
    core: &Arc<Core>,
    main: WeakEntity<Main>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let link = Link {
        core: core.clone(),
        main,
        window: window.window_handle(),
    };
    let shortcuts = shortcuts(window);
    let shortcuts_groups = shortcuts.len();
    let pages = [
        page(text::general(), general(&link), &link),
        page(
            text::appearance(),
            appearance(&link, typed_fonts, cx),
            &link,
        ),
        page(text::reading(), reading(&link), &link),
        page(text::diff(), diff(&link), &link),
        SettingPage::new(text::shortcuts())
            .resettable(false)
            .groups(shortcuts),
    ];
    let (last, last_group) = (pages.len() - 1, shortcuts_groups - 1);
    let sections = state.focus_handle(cx);
    let ring = match sections.is_focused(window) && window.last_input_was_keyboard() {
        true => cx.theme().ring,
        false => gpui::transparent_black(),
    };
    let border = StyleRefinement::default().border_1().border_color(ring);
    let view = SettingsView::new("settings")
        .state(state)
        .searchable(false)
        .sidebar_style(&border)
        .pages(pages);
    let state = state.clone();
    div()
        .size_full()
        // GPUI Kit moves the keyboard to a section and waits for Enter, but cuts off the border that
        // shows where it is. So the section opens right away.
        .capture_key_down(move |event, window, cx| {
            let now = state.read(cx).selected_index().page_ix;
            // The shortcuts have nothing for Tab to stop at, so these are how the keyboard scrolls them.
            // shortcut: GPUI Kit then marks no section as the open one, fix it when the page can scroll by itself.
            let group = state.read(cx).selected_index().group_ix.unwrap_or(0);
            let group_ix = match event.keystroke.key.as_str() {
                "pageup" if now == last => Some(group.saturating_sub(1)),
                "pagedown" if now == last => Some(last_group.min(group + 1)),
                _ => None,
            };
            let page_ix = match event.keystroke.key.as_str() {
                _ if !sections.is_focused(window) || event.keystroke.modifiers.modified() => return,
                "up" => now.saturating_sub(1),
                "down" => last.min(now + 1),
                "home" => 0,
                "end" => last,
                _ if group_ix.is_some() => now,
                _ => return,
            };
            let index = SelectIndex { page_ix, group_ix };
            state.update(cx, |state, cx| state.set_selected_index(index, cx));
        })
        .child(view)
}

/// The button of GPUI Kit resets one page. This one resets all of them.
fn page(title: &'static str, items: Vec<SettingItem>, link: &Link) -> SettingPage {
    let main = link.main.clone();
    let restore = SettingItem::render(move |_, _, _| {
        let main = main.clone();
        // Or the button would be as wide as the page.
        h_flex().child(
            Button::new("restore")
                .label(text::restore_defaults())
                .on_click(move |_, window, cx| {
                    let default = |settings: &mut Settings| *settings = Settings::default();
                    let _ = main.update(cx, |main, cx| main.change_settings(default, window, cx));
                }),
        )
    });
    SettingPage::new(title)
        .resettable(false)
        .group(SettingGroup::new().items(items))
        .group(SettingGroup::new().item(restore))
}

fn general(link: &Link) -> Vec<SettingItem> {
    let language = link.choice(
        [
            (Language::System, text::system()),
            (Language::English, text::ENGLISH),
            (Language::Portuguese, text::PORTUGUESE_NAME),
        ],
        |s| s.language,
        |s, language| s.language = language,
    );
    let start = link.choice(
        [(true, text::resume()), (false, text::start_empty())],
        |s| s.resume,
        |s, resume| s.resume = resume,
    );
    let version = SettingField::render(|_, _, _| env!("CARGO_PKG_VERSION"));
    vec![
        SettingItem::new(text::language(), language),
        SettingItem::new(text::when_opened(), start).description(text::when_opened_hint()),
        SettingItem::new(text::version(), version).description(text::version_hint()),
    ]
}

fn appearance(link: &Link, typed_fonts: &TypedFonts, cx: &App) -> Vec<SettingItem> {
    let mut settings = link.core.settings();
    let theme = link.choice(
        [
            (Theme::System, text::system()),
            (Theme::Light, text::light()),
            (Theme::Dark, text::dark()),
        ],
        |s| s.theme,
        |s, theme| s.theme = theme,
    );
    let height = link.choice(
        [
            (LineHeight::Compact, text::compact()),
            (LineHeight::Normal, text::normal()),
            (LineHeight::Relaxed, text::relaxed()),
        ],
        |s| s.line_height,
        |s, height| s.line_height = height,
    );
    // The text field of `SettingField` loses what is typed if it is drawn again before the change arrives.
    let fonts = std::array::from_fn::<_, { FONTS.len() }, _>(|ix| {
        let ((label, font), typed) = (FONTS[ix], typed_fonts[ix].clone());
        let label = label();
        let field = SettingField::render(move |_, _, _| {
            let input = Input::new(&typed).aria_label(label);
            // Wider, it would leave a small window when the text next to it takes two lines.
            input.w(px(180.)).into_any_element()
        });
        let name = font(&mut settings).trim();
        let found = installed_font(name, cx).is_some();
        SettingItem::new(label, field).description(text::typed_font(name, found))
    });
    let (read, write) = (link.clone(), link.clone());
    let sizes = NumberFieldOptions {
        min: (*TEXT_SIZES.start()).into(),
        max: (*TEXT_SIZES.end()).into(),
        step: 1.,
    };
    let size = SettingField::number_input(
        sizes,
        move |_| read.core.settings().text_size.into(),
        move |size, cx| write.change(cx, move |s| s.text_size = size as u8),
    );
    let ligatures = link.switch(|s| s.ligatures, |s, on| s.ligatures = on);
    let sizes_hint = text::text_size_hint(*TEXT_SIZES.start(), *TEXT_SIZES.end());
    let mut items = vec![SettingItem::new(text::theme(), theme)];
    items.extend(fonts);
    items.extend([
        SettingItem::new(text::text_size(), size).description(sizes_hint),
        SettingItem::new(text::line_height(), height),
        SettingItem::new(text::ligatures(), ligatures).description(text::ligatures_hint()),
        SettingItem::render(move |_, _, cx| preview(&settings, cx)),
    ]);
    items
}

fn reading(link: &Link) -> Vec<SettingItem> {
    let wrap = link.switch(|s| s.wrap_lines, |s, on| s.wrap_lines = on);
    let numbers = link.switch(|s| s.line_numbers, |s, on| s.line_numbers = on);
    let width = link.choice(
        [(2, "2"), (4, "4"), (8, "8")],
        |s| s.tab_width,
        |s, width| s.tab_width = width,
    );
    let markdown = link.choice(
        [(true, text::reading()), (false, text::source())],
        |s| s.open_reading,
        |s, reading| s.open_reading = reading,
    );
    vec![
        SettingItem::new(text::wrap_lines(), wrap).description(text::wrap_lines_hint()),
        SettingItem::new(text::line_numbers(), numbers),
        SettingItem::new(text::tab_width(), width).description(text::tab_width_hint()),
        SettingItem::new(text::open_markdown(), markdown).description(text::open_markdown_hint()),
    ]
}

fn diff(link: &Link) -> Vec<SettingItem> {
    let format = link.choice(
        [(false, text::unified()), (true, text::side_by_side())],
        |s| s.side_by_side,
        |s, side_by_side| s.side_by_side = side_by_side,
    );
    let lines = link.choice(
        [(Some(3), "3"), (Some(10), "10"), (None, text::whole_file())],
        |s| s.diff_lines,
        |s, lines| s.diff_lines = lines,
    );
    vec![
        SettingItem::new(text::diff_format(), format).description(text::diff_format_hint()),
        SettingItem::new(text::diff_lines(), lines).description(text::diff_lines_hint()),
    ]
}

/// The keys come from what `main.rs` binds, so the list always tells the truth.
fn shortcuts(window: &Window) -> Vec<SettingGroup> {
    let actions: [(&str, &[&dyn Action]); 13] = [
        (text::go_to_file(), &[&window::GoToFile]),
        (text::find_in_file(), &[&window::FindInFile]),
        (text::search_project(), &[&window::SearchProject]),
        (
            text::go_to_project(),
            &[&window::GoToProject(0), &window::GoToProject(8)],
        ),
        (text::next_tab(), &[&window::NextTab]),
        (text::previous_tab(), &[&window::PreviousTab]),
        (text::next_change(), &[&window::NextChange]),
        (text::previous_change(), &[&window::PreviousChange]),
        (text::close_tab(), &[&window::CloseTab]),
        (text::toggle_side(), &[&window::ToggleSide]),
        (text::open_project(), &[&window::OpenProject]),
        (text::settings(), &[&window::ToggleSettings]),
        // Only macOS has it.
        (text::quit(), &[&window::Quit]),
    ];
    let row = |(name, actions): (&'static str, &[&dyn Action])| {
        let find = |action: &&dyn Action| Kbd::global_binding_for_action(*action, window);
        let keys: Vec<_> = actions.iter().filter_map(find).collect();
        (!keys.is_empty()).then(|| {
            let field = SettingField::render(move |_, _, _| {
                let mut row = h_flex()
                    .id(name)
                    .test_support()
                    .role(Role::Group)
                    .aria_label(name)
                    .gap_1p5();
                for (ix, key) in keys.iter().enumerate() {
                    row = row
                        .when(ix > 0, |r| r.child(div().text_sm().child(text::to())))
                        .child(key.clone());
                }
                row
            });
            SettingItem::new(name, field)
        })
    };
    let mut rows = actions.into_iter().filter_map(row).peekable();
    let mut groups = vec![];
    while rows.peek().is_some() {
        groups.push(SettingGroup::new().items(rows.by_ref().take(4)));
    }
    groups
}

fn preview(settings: &Settings, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    let part = || {
        div()
            .p_3()
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .text_size(theme.mono_font_size)
            .line_height(line_height(settings))
            .font_features(font_features(settings))
    };
    let code = part()
        .overflow_hidden()
        .whitespace_nowrap()
        .font_family(theme.mono_font_family.clone());
    let document = part()
        .when_some(installed_font(&settings.document_font, cx), |d, font| {
            d.font_family(font)
        })
        .child(text::preview_document());
    v_flex()
        .gap_2()
        .child(div().text_sm().child(text::preview()))
        .child(code.children(text::PREVIEW_CODE.map(|line| div().child(line))))
        .child(document)
}

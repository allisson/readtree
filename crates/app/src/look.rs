//! The pieces that every screen shares, with one size and one shape (docs/spec.md, section 8).

use crate::text;
use crate::window::CopyHash;
use gpui::prelude::*;
use gpui::{
    App, Background, BoxShadow, ElementId, FontWeight, Hsla, Pixels, SharedString, Size, Window,
    canvas, div, linear_color_stop, linear_gradient, point, px,
};
use gpui_kit::base::{Tab, Tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, StyledExt as _, Theme, h_flex,
};
use readtree_core::CommitId;
use std::rc::Rc;

/// Between the regular and the semibold.
pub const MEDIUM: FontWeight = FontWeight(550.);

/// Behind everything, from the top of the window to the bottom.
pub fn ground(cx: &App) -> Background {
    let theme = cx.theme();
    let stops = [(theme.sidebar, 0.), (theme.status_bar, 1.)];
    let [top, bottom] = stops.map(|(color, at)| linear_color_stop(color, at));
    linear_gradient(180., top, bottom)
}

fn shadow(color: Hsla, y: f32, blur: f32, spread: f32, inset: bool) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset,
    }
}

/// Where the content is, above the ground of the window.
pub fn sheet(cx: &App) -> gpui::Div {
    let theme = cx.theme();
    let shadows = match theme.is_dark() {
        true => vec![
            shadow(theme.input, 1., 0., 0., true),
            shadow(gpui::black().opacity(0.45), 18., 40., 0., false),
        ],
        false => vec![
            shadow(theme.foreground.opacity(0.06), 0., 0., 1., false),
            shadow(theme.primary.opacity(0.13), 14., 32., 0., false),
        ],
    };
    div()
        .size_full()
        .rounded(px(16.))
        .bg(theme.background)
        .shadow(shadows)
}

/// The ring of a tab with the keyboard, inside it so that nothing cuts it.
pub fn inner_ring(cx: &App) -> Vec<BoxShadow> {
    vec![shadow(cx.theme().ring, 0., 0., 2., true)]
}

/// A choice among a few, all on the screen. `on_choose` gets the place of the new one.
pub fn segments(
    id: impl Into<ElementId>,
    names: impl IntoIterator<Item = &'static str>,
    chosen: Option<usize>,
    behind: Hsla,
    on_choose: impl Fn(&usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Tabs {
    let theme = cx.theme();
    let on_choose = Rc::new(on_choose);
    let names: Vec<_> = names.into_iter().collect();
    let all = names.len();
    let one = |(ix, name): (usize, &'static str)| {
        let on_choose = on_choose.clone();
        let ring = inner_ring(cx);
        let front = theme.tab_active_foreground;
        Tab::new(ix)
            .selected(chosen == Some(ix))
            .accessibility_label(name)
            .set_position(ix + 1, all)
            .on_click(move |_, window, cx| on_choose(&ix, window, cx))
            // Many names have no room for the same width.
            .map(|tab| match all > 3 {
                true => tab
                    .flex_auto()
                    .min_w_0()
                    .justify_center()
                    .px_1()
                    .tooltip(move |window, cx| Tooltip::new(name).build(window, cx)),
                false => tab.flex_1().px_3(),
            })
            .h(px(28.))
            .rounded(px(8.))
            .text_size(px(13.))
            .whitespace_nowrap()
            .cursor_pointer()
            .map(|tab| match chosen == Some(ix) {
                true => tab
                    .bg(theme.tab_active)
                    .text_color(front)
                    .font_semibold()
                    .shadow_sm(),
                false => tab
                    .text_color(theme.muted_foreground)
                    .hover(|tab| tab.text_color(front)),
            })
            .focus_visible(move |tab| tab.shadow(ring))
            .child(div().min_w_0().truncate().line_height(px(20.)).child(name))
    };
    Tabs::new(id)
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(11.))
        .bg(behind)
        .children(names.into_iter().enumerate().map(one))
}

/// A button with only an icon. It needs a tooltip or a label.
pub fn icon_button(id: impl Into<ElementId>, icon: impl Into<Icon>, cx: &App) -> Button {
    let color = cx.theme().muted_foreground;
    Button::new(id)
        .ghost()
        .size(px(32.))
        .p_0()
        .rounded(px(9.))
        .child(icon.into().size(px(17.)).text_color(color))
}

/// A button with a border and a text.
pub fn text_button(id: impl Into<ElementId>, name: &'static str, cx: &App) -> Button {
    text_button_if(true, id, name, cx)
}

/// The same, for one that may have nothing to do now.
pub fn text_button_if(
    is_on: bool,
    id: impl Into<ElementId>,
    name: &'static str,
    cx: &App,
) -> Button {
    let color = match is_on {
        true => cx.theme().foreground,
        false => cx.theme().muted_foreground,
    };
    Button::new(id)
        .ghost()
        .disabled(!is_on)
        .flex_none()
        .h(px(34.))
        .px(px(14.))
        .rounded(px(10.))
        .border_1()
        .border_color(cx.theme().border)
        .accessibility_label(name)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(MEDIUM)
                .text_color(color)
                .child(name),
        )
}

/// The look of a button that stays on until another click.
pub fn toggled(button: Button, is_on: bool, cx: &App) -> Button {
    let theme = cx.theme();
    button.toggled(is_on).when(is_on, |b| {
        b.border_1().bg(theme.muted).border_color(on_border(theme))
    })
}

/// The start of the hash of a commit, which copies all of it.
pub fn hash_button(commit: CommitId, cx: &App) -> Button {
    Button::new("copy-hash")
        .ghost()
        .flex_none()
        .h(px(22.))
        .px_1()
        .rounded(px(6.))
        .accessibility_label(text::copy_hash_of(commit))
        .tooltip(text::copy_hash())
        .on_click(move |_, window, cx| window.dispatch_action(Box::new(CopyHash(commit)), cx))
        .child(
            div()
                .text_size(px(12.))
                .text_color(cx.theme().muted_foreground)
                .child(commit.to_string()),
        )
}

/// How wide `named_button` is.
pub fn named_width(name: &str, window: &Window) -> Pixels {
    text_width(name, px(13.), MEDIUM, window) + px(17. + 6. + 2. * 11.)
}

/// An icon and its name, or only the icon without room for `width`. The name still needs a label.
pub fn named_button(
    id: impl Into<ElementId>,
    icon: impl Into<Icon>,
    name: &'static str,
    width: Option<Pixels>,
    cx: &App,
) -> Button {
    let Some(width) = width else {
        return icon_button(id, icon, cx).flex_none();
    };
    let theme = cx.theme();
    Button::new(id)
        .ghost()
        .flex_none()
        .w(width)
        .h(px(34.))
        .px_0()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .gap_1p5()
                .text_size(px(13.))
                .font_weight(MEDIUM)
                .text_color(theme.foreground)
                .child(
                    icon.into()
                        .size(px(17.))
                        .flex_none()
                        .text_color(theme.muted_foreground),
                )
                .child(name),
        )
}

/// Around a button that is on. Its background alone is almost the one of the page.
pub fn on_border(theme: &Theme) -> Hsla {
    theme.muted_foreground
}

/// In one line, without cutting it.
pub fn text_width(text: &str, size: Pixels, weight: FontWeight, window: &Window) -> Pixels {
    let mut style = window.text_style();
    style.font_weight = weight;
    // The name of a file may have a line break, which GPUI does not accept here.
    let text = text.replace(['\n', '\r'], " ");
    let run = style.to_run(text.len());
    let line = window
        .text_system()
        .shape_line(text.into(), size, &[run], None);
    line.width().ceil()
}

/// Tells the size of the element that it is in, which has to be `relative`, each time it is drawn.
pub fn sized(f: impl FnOnce(Size<Pixels>, &mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| f(bounds.size, window, cx),
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

/// The drawing of a key.
pub fn key(name: impl Into<SharedString>, cx: &App) -> gpui::Div {
    key_style(div(), cx).child(name.into())
}

pub fn key_style<T: Styled>(key: T, cx: &App) -> T {
    let theme = cx.theme();
    key.flex_none()
        .px_1p5()
        .py(px(1.))
        .rounded(px(5.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(theme.muted_foreground)
}

/// The square of a project, with its letter.
pub fn tile(letter: String, color: Hsla, size: Pixels, radius: Pixels) -> gpui::Div {
    h_flex()
        .flex_none()
        .size(size)
        .justify_center()
        .rounded(radius)
        .bg(color)
        .text_color(gpui::white())
        .font_semibold()
        .child(letter)
}

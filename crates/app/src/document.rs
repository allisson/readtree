//! The reading view of a Markdown file (docs/spec.md, section 4.3).

use crate::images::Images;
use crate::project::after_drawing;
use crate::{heading, language, settings, text};
use gpui::FutureExt as _;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, BackgroundExecutor, ClickEvent, ElementId, Entity, FocusHandle,
    HighlightStyle, ImageSource, KeyDownEvent, ListOffset, MouseButton, Role, ScrollEvent,
    SharedString, StyleRefinement, Window, canvas, div, px, relative, rems,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::text::{
    CaretAffinity, MarkdownExtensions, TextView, TextViewState, TextViewStyle,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex};
use readtree_core::{Changes, Core, ProjectId, RelPath, Settings, is_too_complex, web_address};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// A larger one shows only its source. With 1 MB, each new width of the window takes about 0.4 s to lay
/// out, and the document takes 300 MB of memory.
const MAX_BYTES: usize = 1024 * 1024;

/// One that takes longer to check shows only its source.
const CHECK_TIME: Duration = Duration::from_secs(5);

/// Longer lines of text are harder to read.
const MAX_WIDTH: f32 = 728.;

/// A document is easier to read a little larger than the code.
const LARGER_TEXT: f32 = 1.5;

/// Only one, because GPUI Kit takes another one for a change.
static YAML: LazyLock<MarkdownExtensions> =
    LazyLock::new(|| MarkdownExtensions::default().frontmatter());

#[derive(Clone)]
pub struct Document {
    state: Entity<TextViewState>,
    /// Where the page was before the last change of the text, until the new one shows.
    top: Rc<Cell<Option<ListOffset>>>,
    /// The section to go to, when the text shows.
    section: Rc<Cell<Option<String>>>,
    images: Entity<Images>,
    /// The text starts with YAML, which would show as a heading.
    yaml: bool,
}

/// The shapes of the parts of a document. The sizes follow the one of the text.
fn style(settings: &Settings, cx: &App) -> TextViewStyle {
    let theme = cx.theme();
    let none = gpui::transparent_black();
    let part = StyleRefinement::default;
    TextViewStyle::default()
        .paragraph_gap(rems(0.875))
        .heading_font_size(|level, base| {
            base * match level {
                1 => 2.32,
                2 => 1.355,
                3 => 1.16,
                _ => 1.,
            }
        })
        .code_block(
            part()
                .px(px(18.))
                .py(px(14.))
                .rounded(px(12.))
                .bg(theme.muted)
                .border_color(none)
                .text_size(px(settings.text_size.into())),
        )
        .table(part().rounded(px(12.)).text_size(relative_size(settings)))
        .table_head(part().bg(theme.muted).font_semibold())
        .table_cell(part().px_4().py(px(11.)).border_color(none))
        .inline_code(HighlightStyle {
            background_color: Some(theme.muted),
            ..Default::default()
        })
}

fn relative_size(settings: &Settings) -> gpui::Pixels {
    px(f32::from(settings.text_size) + LARGER_TEXT - 1.)
}

pub fn is_markdown(file: &str) -> bool {
    language::of(file) == "markdown"
}

/// Whether `text` can show formatted. A hostile file could end the app.
pub async fn can_show(file: &RelPath, text: &str, background: &BackgroundExecutor) -> bool {
    if !is_markdown(&file.name()) || text.len() > MAX_BYTES {
        return false;
    }
    let text = text.to_string();
    // shortcut: after this time the check goes on for nothing, stop it when the parser lets it.
    let check = background.spawn(async move { !is_too_complex(&text) });
    let check = check.with_timeout(CHECK_TIME, background);
    check.await.unwrap_or(false)
}

impl Document {
    pub fn new(
        text: &str,
        core: Arc<Core>,
        project: ProjectId,
        file: RelPath,
        cx: &mut App,
    ) -> Self {
        // It says where a heading is on the screen.
        let state = cx.new(|cx| TextViewState::markdown(text, cx).hit_testable(true));
        // GPUI Kit leaves it out of the Tab order.
        let _ = state.read(cx).focus_handle().clone().tab_stop(true);
        Self {
            state,
            top: Rc::default(),
            section: Rc::default(),
            images: cx.new(|cx| Images::new(core, project, file, cx)),
            yaml: text.starts_with("---"),
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle().clone()
    }

    pub fn state(&self) -> &Entity<TextViewState> {
        &self.state
    }

    /// Puts the new text without moving the page.
    pub fn set_text(&mut self, text: &str, cx: &mut App) {
        let now = self.state.read(cx).list_state().logical_scroll_top();
        self.yaml = text.starts_with("---");
        self.top.set(self.top.get().or(Some(now)));
        self.state.update(cx, |state, cx| state.set_text(text, cx));
    }

    pub fn top(&self, cx: &App) -> ListOffset {
        self.state.read(cx).list_state().logical_scroll_top()
    }

    /// Puts the page where it was, now or when the text shows.
    pub fn go_back(&self, top: ListOffset, cx: &mut App) {
        self.top.set(Some(top));
        self.section.take();
        self.state.update(cx, |_, cx| cx.notify());
    }

    /// Reads again the images that `changes` reach.
    pub fn refresh_images(&self, changes: &Changes, cx: &mut App) {
        let view = self.state.entity_id();
        self.images
            .update(cx, |images, cx| images.refresh(changes, view, cx));
    }

    /// The sites with images that load only after [`Self::load_images`].
    pub fn blocked_sites<'a>(&self, cx: &'a App) -> &'a [SharedString] {
        self.images.read(cx).blocked()
    }

    pub fn load_images(&self, cx: &mut App) {
        let view = self.state.entity_id();
        self.images
            .update(cx, |images, cx| images.load_remote(view, cx));
    }

    /// Puts the heading that `section` names at the top of the page, now or when the text shows.
    pub fn go_to(&self, section: String, cx: &mut App) {
        self.section.set(Some(section));
        self.state.update(cx, |_, cx| cx.notify());
    }

    fn show_section(&self, section: &str, window: &mut Window, cx: &mut App) {
        let state = self.state.clone();
        let list = state.read(cx).list_state().clone();
        let text = state.read(cx).rendered_text();
        let source = text.source();
        let Some(start) = heading::find(source, section) else {
            // As in a browser, and `#top` is a common name.
            if section.is_empty() || section == "top" {
                list.scroll_to(ListOffset::default());
            }
            return;
        };
        let Some(shown) = text.range_for_source(start..source.len()) else {
            return;
        };
        // This stops when the heading is at the bottom of the page, so the rest comes after it is drawn.
        state.update(cx, |state, cx| {
            let _ = state.reveal_range(shown.start..shown.start, cx);
        });
        self.clone().put_at_top(start, Instant::now(), window);
    }

    /// Puts the text at `start` of the source at the top of the page. GPUI Kit may need more than one frame
    /// to show it, and stops trying after one second.
    fn put_at_top(self, start: usize, since: Instant, window: &mut Window) {
        after_drawing(window, move |window, cx| {
            let state = self.state.read(cx);
            let list = state.list_state().clone();
            if let Some(at) = state.bounds_for_source_offset(start, CaretAffinity::Downstream) {
                list.scroll_by(at.top() - list.viewport_bounds().top() - px(8.));
                // The file may be read again at the same time, and its text would take the page back.
                if self.top.take().is_some() {
                    self.top.set(Some(list.logical_scroll_top()));
                }
                self.state.update(cx, |_, cx| cx.notify());
            } else if since.elapsed() < Duration::from_secs(1) {
                self.put_at_top(start, since, window);
            }
        });
    }

    /// `on_link` gets the address of a link that the person follows.
    pub fn view(
        &self,
        settings: &Settings,
        on_link: impl Fn(&str, &mut Window, &mut App) + Send + Sync + 'static,
        cx: &App,
    ) -> AnyElement {
        let list = self.state.read(cx).list_state().clone();
        let margin = |id: &'static str| {
            let (list, state) = (list.clone(), self.state.clone());
            let wheel = move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
                list.scroll_by(-event.delta.pixel_delta(window.line_height()).y);
                state.update(cx, |_, cx| cx.notify());
            };
            div()
                .id(ElementId::from(id))
                .flex_1()
                .h_full()
                .on_scroll(wheel)
        };
        let text = TextView::new(&self.state)
            // GPUI Kit reads the text again to use it, so the others go without.
            .when(self.yaml, |view| view.markdown_extensions(YAML.clone()))
            .selectable(true)
            .scrollable(true)
            // Without these two, GPUI Kit would load any address and open any link.
            .image_source({
                let (images, view) = (self.images.clone(), self.state.entity_id());
                move |address| {
                    let (images, address) = (images.clone(), SharedString::from(address.to_string()));
                    ImageSource::Custom(Arc::new(move |_, cx| {
                        images.update(cx, |images, cx| images.get(&address, view, cx))
                    }))
                }
            })
            // The text of a link may name another place.
            .link_tooltip(|address, window, cx| {
                let real = web_address(address).unwrap_or_else(|| address.to_string());
                Tooltip::new(text::address(&real))
                    .max_w(px(480.))
                    .build(window, cx)
            })
            .on_link_click(move |address, event, window, cx| {
                if !matches!(event, ClickEvent::Mouse(click) if click.up.button != MouseButton::Left) {
                    on_link(address, window, cx);
                }
            })
            .style(style(settings, cx))
            .inline_code_style(
                StyleRefinement::default()
                    .rounded(px(6.))
                    .px(px(7.))
                    .py(px(2.)),
            )
            .code_block_actions(|code, _, cx| {
                let language = code.lang().unwrap_or_default();
                div()
                    .px_2()
                    .py(px(10.))
                    .font_family(cx.theme().font_family.clone())
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(cx.theme().muted_foreground)
                    .child(language)
            })
            .text_size(px(f32::from(settings.text_size) + LARGER_TEXT))
            .line_height(relative(settings::lines(settings) - 0.05))
            .px_6()
            .pt(px(34.));
        let keep = {
            let (this, list) = (self.clone(), list.clone());
            // The text view goes back to the start when it lays out the new text, right before this.
            let keep = move |_, window: &mut Window, cx: &mut App| {
                if this.state.read(cx).is_parsing() {
                    return;
                }
                if let Some(top) = this.top.take() {
                    list.scroll_to(top);
                }
                if let Some(section) = this.section.take() {
                    this.show_section(&section, window, cx);
                }
            };
            canvas(keep, |_, _, _, _| {}).absolute()
        };
        let on_key = {
            let (list, state) = (list.clone(), self.state.clone());
            move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                if key.modifiers.modified() {
                    return;
                }
                let line = px(40.);
                let page = (list.viewport_bounds().size.height - line).max(line);
                match key.key.as_str() {
                    "up" => list.scroll_by(-line),
                    "down" => list.scroll_by(line),
                    "pageup" => list.scroll_by(-page),
                    "pagedown" | "space" => list.scroll_by(page),
                    "home" => list.scroll_to(ListOffset::default()),
                    "end" => list.scroll_to_end(),
                    _ => return,
                }
                cx.stop_propagation();
                state.update(cx, |_, cx| cx.notify());
            }
        };
        let [now, end] = [
            -list.scroll_px_offset_for_scrollbar().y,
            list.max_offset_for_scrollbar().y,
        ]
        .map(|y| f32::from(y).round());
        h_flex()
            .id("document")
            .test_support()
            .role(Role::Document)
            // GPUI Kit does not say where the page is.
            .aria_value(format!("{now}/{end}"))
            .size_full()
            .items_stretch()
            .on_key_down(on_key)
            .child(keep)
            .child(margin("left-margin"))
            .child(div().w(px(MAX_WIDTH)).min_w_0().h_full().child(text))
            .child(margin("right-margin"))
            .into_any_element()
    }
}

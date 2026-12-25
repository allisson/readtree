//! The reading view of a Markdown file (docs/spec.md, section 4.3).

use crate::{language, settings};
use gpui::prelude::*;
use gpui::{
    App, ElementId, Entity, FocusHandle, ImageCacheError, ImageSource, KeyDownEvent, ListOffset,
    Role, ScrollEvent, Window, canvas, div, px, relative,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::text::{MarkdownExtensions, TextView, TextViewState};
use readtree_core::Settings;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

/// A larger one shows only its source. With 1 MB, each new width of the window takes about 0.4 s to lay
/// out, and the document takes 300 MB of memory.
pub const MAX_BYTES: usize = 1024 * 1024;

/// Longer lines of text are harder to read.
const MAX_WIDTH: f32 = 760.;

/// Only one, because GPUI Kit takes another one for a change.
static YAML: LazyLock<MarkdownExtensions> =
    LazyLock::new(|| MarkdownExtensions::default().frontmatter());

#[derive(Clone)]
pub struct Document {
    state: Entity<TextViewState>,
    /// Where the page was before the last change of the text, until the new one shows.
    top: Rc<Cell<Option<ListOffset>>>,
    /// The text starts with YAML, which would show as a heading.
    yaml: bool,
}

pub fn is_markdown(file: &str) -> bool {
    language::of(file) == "markdown"
}

impl Document {
    pub fn new(text: &str, cx: &mut App) -> Self {
        let state = cx.new(|cx| TextViewState::markdown(text, cx));
        // GPUI Kit leaves it out of the Tab order.
        let _ = state.read(cx).focus_handle().clone().tab_stop(true);
        Self {
            state,
            top: Rc::default(),
            yaml: text.starts_with("---"),
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle().clone()
    }

    /// Puts the new text without moving the page.
    pub fn set_text(&mut self, text: &str, cx: &mut App) {
        let now = self.state.read(cx).list_state().logical_scroll_top();
        self.yaml = text.starts_with("---");
        self.top.set(self.top.get().or(Some(now)));
        self.state.update(cx, |state, cx| state.set_text(text, cx));
    }

    pub fn view(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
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
            .image_source(|_| {
                let error = ImageCacheError::Asset("not loaded".into());
                ImageSource::Custom(Arc::new(move |_, _| Some(Err(error.clone()))))
            })
            .on_link_click(|_, _, _, _| {})
            .text_size(px(settings.text_size.into()))
            .line_height(relative(settings::lines(settings)))
            .px_6()
            .pt_2();
        let keep = {
            let (this, list) = (self.clone(), list.clone());
            // The text view goes back to the start when it lays out the new text, right before this.
            let keep = move |_, _: &mut Window, cx: &mut App| {
                if !this.state.read(cx).is_parsing()
                    && let Some(top) = this.top.take()
                {
                    list.scroll_to(top);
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
    }
}

//! Find in file (docs/spec.md, C4 and D5). One bar for the two views of a file: the editor of GPUI Kit has
//! its own search, and the reading view only knows how to paint what this finds.

use crate::look::icon_button;
use crate::project::after_drawing;
use crate::text;
use gpui::prelude::*;
use gpui::{App, Context, Entity, Hsla, KeyDownEvent, Styled, Subscription, Window, div, px};
use gpui_kit::base::input::SearchMatcher;
use gpui_kit::component::input::{EditorState, Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::text::{RangeHighlight, RenderedText, TextViewState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Rope, Selectable as _, Theme, h_flex,
};
use std::ops::Range;

/// What to look for, and how.
#[derive(Clone, PartialEq)]
struct Query {
    text: String,
    ignore_case: bool,
    whole_word: bool,
}

impl Query {
    fn of_source(source: &EditorState) -> Self {
        let search = source.search_session();
        Self {
            text: search.query.clone(),
            ignore_case: search.case_insensitive,
            whole_word: search.is_whole_word(),
        }
    }
}

pub struct FindBar {
    source: Entity<EditorState>,
    /// While the file shows formatted.
    document: Option<Entity<TextViewState>>,
    input: Entity<InputState>,
    query: Query,
    /// The last one that the editor had. Another one there comes from outside the bar.
    in_source: Query,
    open: bool,
    /// What it found in the document. The editor has its own.
    matcher: SearchMatcher,
    /// What the matches in the document are of.
    found: Option<Query>,
    /// The text of these matches. `None` when they are old.
    searched: Option<RenderedText>,
    /// The first match from the top of the page is still to show.
    show: bool,
    /// The file may change, and a long document is read outside the interface thread.
    _document_changes: Option<Subscription>,
    _subscriptions: [Subscription; 3],
}

impl FindBar {
    pub fn new(source: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.query.text = input.read(cx).value().to_string();
                    this.look(cx);
                }
                InputEvent::PressEnter { shift, .. } => this.go(!shift, cx),
                _ => {}
            }),
            cx.observe_in(&source, window, Self::follow_source),
            // The document keeps the colors.
            cx.observe_global::<Theme>(|this, cx| this.paint(cx)),
        ];
        let query = Query::of_source(source.read(cx));
        input.update(cx, |input, cx| {
            input.set_value(query.text.clone(), window, cx)
        });
        Self {
            source,
            document: None,
            input,
            in_source: query.clone(),
            query,
            open: false,
            matcher: SearchMatcher::new(),
            found: None,
            searched: None,
            show: false,
            _document_changes: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A result of the project search also looks for its term in the source.
    fn follow_source(
        &mut self,
        source: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.document.is_some() {
            return;
        }
        let query = Query::of_source(source.read(cx));
        if query != self.in_source {
            self.in_source = query.clone();
            self.input.update(cx, |input, cx| {
                input.set_value(query.text.clone(), window, cx)
            });
            self.query = query;
        }
        // The text may have changed, and the total with it.
        cx.notify();
    }

    /// Says which view of the file is on the screen. An open bar looks for the same text there.
    pub fn set_document(
        &mut self,
        document: Option<Entity<TextViewState>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if document == self.document {
            return;
        }
        self.clear(cx);
        self._document_changes = document
            .as_ref()
            .map(|document| cx.observe(document, |this, _, cx| this.search(cx)));
        self.document = document;
        // It looks from the top of the page, and only drawing finds where that is.
        let this = cx.weak_entity();
        after_drawing(window, move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                if this.open {
                    this.look_again(cx);
                }
            });
        });
    }

    /// Opens the bar, with the text that is selected. The same text as before goes on from the same match.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        let selected = match &self.document {
            Some(document) => document.read(cx).selected_text(),
            None => self.source.read(cx).selected_text().to_string(),
        };
        let selected = selected.trim_end_matches(['\r', '\n']);
        // The field has only one line.
        if !selected.is_empty() && !selected.contains('\n') {
            self.query.text = selected.into();
        }
        let text = self.query.text.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.look_again(cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.clear(cx);
        self.source.update(cx, |source, cx| source.close_search(cx));
        match &self.document {
            Some(document) => {
                let focus = document.read(cx).focus_handle().clone();
                focus.focus(window, cx);
            }
            None => (self.source).update(cx, |source, cx| source.focus(window, cx)),
        }
        cx.notify();
    }

    /// Takes the paint away from the document.
    fn clear(&mut self, cx: &mut App) {
        self.searched = None;
        if let Some(document) = &self.document {
            document.update(cx, |document, cx| document.clear_range_highlights(cx));
        }
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        match self.document.is_some() && self.found.as_ref() == Some(&self.query) {
            true => self.search(cx),
            false => self.look(cx),
        }
    }

    /// Looks for something new, from the top of the page.
    fn look(&mut self, cx: &mut Context<Self>) {
        let query = self.query.clone();
        if self.document.is_none() {
            self.in_source = query.clone();
            // `show_first_match` goes to the first one, when the query is not the same.
            self.source.update(cx, |source, cx| {
                source.set_search_whole_word(query.whole_word, cx);
                source.set_search_query(query.text, query.ignore_case, cx);
            });
            return;
        }
        self.matcher.set_whole_word(query.whole_word);
        self.matcher.update_query(&query.text, query.ignore_case);
        self.found = Some(query);
        self.searched = None;
        self.show = true;
        self.search(cx);
    }

    /// Finds the matches in the document again, if its text is not the same.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.as_ref().filter(|_| self.open) else {
            return;
        };
        let document = document.read(cx);
        // This comes again when the text is ready.
        if document.is_parsing() {
            return;
        }
        let text = document.rendered_text();
        if self.searched.as_ref() == Some(&text) {
            return;
        }
        let from = match self.show {
            true => first_on_page(document, &text),
            false => self.current().map(|now| now.start),
        };
        self.matcher.update(&Rope::from(text.as_str()));
        self.matcher.update_cursor_by_offset(from.unwrap_or(0));
        self.searched = Some(text);
        if std::mem::take(&mut self.show) {
            self.reveal(cx);
        }
        self.paint(cx);
    }

    /// In the document.
    fn current(&self) -> Option<Range<usize>> {
        let ix = self.matcher.current()?;
        self.matcher.matched_ranges().get(ix).cloned()
    }

    fn go(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.document.is_none() {
            self.source.update(cx, |source, cx| match forward {
                true => source.next_search_match(cx),
                false => source.previous_search_match(cx),
            });
            return;
        }
        match forward {
            true => self.matcher.next(),
            false => self.matcher.next_back(),
        };
        self.reveal(cx);
        self.paint(cx);
    }

    fn reveal(&self, cx: &mut App) {
        if let (Some(document), Some(now)) = (&self.document, self.current()) {
            // It refuses only a range of another text.
            let _ = document.update(cx, |document, cx| document.reveal_range(now, cx));
        }
    }

    /// Paints the matches in the document, with the colors of the editor.
    fn paint(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(document) = self.document.as_ref().filter(|_| self.searched.is_some()) else {
            return;
        };
        let (selection, text) = (cx.theme().selection, cx.theme().foreground);
        let gray = Hsla {
            s: 0.1,
            ..selection
        };
        let all = self.matcher.matched_ranges();
        let all = all.iter().map(|m| RangeHighlight::new(m.clone(), gray));
        // Not every color of a document is readable on this one.
        let now = (self.current()).map(|m| RangeHighlight::new(m, selection).with_foreground(text));
        let all: Vec<_> = all.chain(now).collect();
        let _ = document.update(cx, |document, cx| document.set_range_highlights(all, cx));
    }
}

/// Where the page starts, in the text that shows. `None` before it is drawn.
fn first_on_page(document: &TextViewState, text: &RenderedText) -> Option<usize> {
    let top = document.list_state().viewport_bounds().origin;
    let top = document.source_offset_for_point(top)?.offset();
    let shown = text.range_for_source(top..text.source().len())?;
    Some(shown.start)
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let matcher = match &self.document {
            Some(_) => &self.matcher,
            None => &self.source.read(cx).search_session().matcher,
        };
        let (total, none) = (matcher.label(), matcher.is_empty());
        let Query {
            ignore_case,
            whole_word,
            ..
        } = self.query;
        let theme = cx.theme();
        let option = |id: &'static str, icon, name: &'static str, on| {
            icon_button(id, icon, cx)
                .size(px(26.))
                .rounded(px(7.))
                .accessibility_label(name)
                .tooltip(name)
                .toggled(on)
                .selected(on)
        };
        let button = |id: &'static str, icon, name: &'static str| {
            icon_button(id, icon, cx)
                .flex_none()
                .accessibility_label(name)
                .tooltip(name)
        };
        let case = option(
            "match-case",
            IconName::CaseSensitive,
            text::match_case(),
            !ignore_case,
        );
        let word = option(
            "whole-word",
            IconName::WholeWord,
            text::whole_word(),
            whole_word,
        );
        let options = h_flex()
            .gap(px(1.))
            .child(case.on_click(cx.listener(move |this, _, _, cx| {
                this.query.ignore_case = !ignore_case;
                this.look(cx);
                cx.notify();
            })))
            .child(word.on_click(cx.listener(move |this, _, _, cx| {
                this.query.whole_word = !whole_word;
                this.look(cx);
                cx.notify();
            })));
        // `Input` has another `h`, only for one with many lines.
        let field = Styled::h(Input::new(&self.input), px(34.))
            .aria_label(text::find_in_file())
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(10.))
            .bg(theme.background)
            .text_size(px(13.5))
            .prefix(
                Icon::new(IconName::Search)
                    .size(px(14.))
                    .text_color(theme.muted_foreground),
            )
            .suffix(options);
        h_flex()
            .id("find-bar")
            .flex_none()
            .w_full()
            .gap_1()
            .py_2()
            .px_3()
            .border_b_1()
            .border_color(theme.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close(window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(field))
            .child(
                Label::new(total)
                    .when(none, |label| label.text_color(theme.muted_foreground))
                    .text_size(px(13.))
                    .text_center()
                    .min_w(px(56.)),
            )
            .child(
                button("previous", IconName::ArrowUp, text::previous_match())
                    .disabled(none)
                    .on_click(cx.listener(|this, _, _, cx| this.go(false, cx))),
            )
            .child(
                button("next", IconName::ArrowDown, text::next_match())
                    .disabled(none)
                    .on_click(cx.listener(|this, _, _, cx| this.go(true, cx))),
            )
            .child(
                button("close-find", IconName::Close, text::close_find())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
    }
}

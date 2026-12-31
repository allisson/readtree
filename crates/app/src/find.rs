//! Find in file (docs/spec.md, C4, C10, D5 and G8). One bar for a file, for its reading view and for its changes.
//! The editor of GPUI Kit has its own search for literal text. The app finds everything else, and only asks the
//! others to paint it.

use crate::diff::DiffText;
use crate::look::icon_button;
use crate::project::after_drawing;
use crate::{icons, text};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Focusable as _, HighlightStyle, Hsla, KeyDownEvent, Role, Styled,
    Subscription, Task, Window, div, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::diff::{DiffSpanHighlight, DiffState};
use gpui_kit::component::input::{
    DisplayPoint, EditorState, Input, InputEvent, InputState, RopeExt as _, TextDecoration,
    TextDecorationCollection,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::text::{RangeHighlight, RenderedText, TextViewState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Rope, Selectable as _, Theme, h_flex,
    v_flex,
};
use readtree_core::{Matches, Query as Term};
use std::ops::Range;
use std::sync::Arc;

/// What to look for, and how.
#[derive(Clone, PartialEq)]
struct Query {
    text: String,
    ignore_case: bool,
    whole_word: bool,
    regex: bool,
}

impl Query {
    fn of_source(source: &EditorState) -> Self {
        let search = source.search_session();
        Self {
            text: search.query.clone(),
            ignore_case: search.case_insensitive,
            whole_word: search.is_whole_word(),
            regex: false,
        }
    }
}

/// Where to look.
#[derive(Clone, PartialEq)]
pub enum Place {
    Source(Entity<EditorState>),
    /// The file, while it shows formatted.
    Document(Entity<TextViewState>),
    Diff(Entity<DiffState>, Arc<DiffText>),
}

/// A text where the app looked by itself.
#[derive(Clone, PartialEq)]
enum Searched {
    Source(Rope),
    Document(RenderedText),
    Diff(Arc<DiffText>),
}

impl Searched {
    fn text(&self) -> String {
        match self {
            Self::Source(text) => text.to_string(),
            Self::Document(text) => text.as_str().into(),
            Self::Diff(text) => text.text.clone(),
        }
    }
}

pub struct FindBar {
    place: Place,
    input: Entity<InputState>,
    query: Query,
    /// The last one that the editor had. Another one there comes from outside the bar.
    in_source: Query,
    open: bool,
    /// A result of the project search marks the others of the file, also without the bar.
    of_result: bool,
    /// What the app found by itself. The editor has its own.
    found: Matches,
    /// The one in `found` where the person is.
    now: usize,
    /// Why the expression cannot be used.
    problem: Option<String>,
    /// What `found` is of.
    found_for: Option<Query>,
    /// The text that `found` is of, or will be. `None` when it is old.
    searched: Option<Searched>,
    /// The first match from here is the one where the person will be.
    start: Option<usize>,
    /// The page goes to it.
    show: bool,
    /// How many matches to go, when the person asked before they were found.
    ahead: isize,
    /// Dropping it stops the search.
    wanted: Arc<()>,
    finding: Task<()>,
    /// Paints the source. The editor keeps them.
    marks: Option<TextDecorationCollection>,
    /// Paints the changes.
    diff_marks: Vec<DiffSpanHighlight>,
    /// The text may change, and a long document is read outside the interface thread.
    _changes: Subscription,
    _subscriptions: [Subscription; 2],
}

impl FindBar {
    pub fn new(place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.query.text = input.read(cx).value().to_string();
                    this.look(window, cx);
                }
                InputEvent::PressEnter { shift, .. } => this.go(!shift, window, cx),
                _ => {}
            },
        );
        // The document and the source keep the colors.
        let theme = cx.observe_global::<Theme>(|this, cx| this.paint(cx));
        let query = match &place {
            Place::Source(source) => Query::of_source(source.read(cx)),
            _ => Query {
                text: String::new(),
                ignore_case: true,
                whole_word: false,
                regex: false,
            },
        };
        input.update(cx, |input, cx| {
            input.set_value(query.text.clone(), window, cx)
        });
        Self {
            _changes: Self::follow(&place, window, cx),
            place,
            input,
            in_source: query.clone(),
            query,
            open: false,
            of_result: false,
            found: Matches::default(),
            now: 0,
            problem: None,
            found_for: None,
            searched: None,
            start: None,
            show: false,
            ahead: 0,
            wanted: Arc::new(()),
            finding: Task::ready(()),
            marks: None,
            diff_marks: vec![],
            _subscriptions: [typed, theme],
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// For the changes that are on the screen.
    pub fn diff_marks(&self) -> Vec<DiffSpanHighlight> {
        self.diff_marks.clone()
    }

    fn follow(place: &Place, window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        match place {
            Place::Source(source) => cx.observe_in(source, window, Self::follow_source),
            Place::Document(document) => cx.observe_in(document, window, |this, _, window, cx| {
                this.search(window, cx)
            }),
            // Whoever changes it says so, with `set_place`.
            Place::Diff(..) => Subscription::new(|| {}),
        }
    }

    /// The editor finds literal text by itself.
    fn is_own(&self) -> bool {
        self.query.regex || !matches!(self.place, Place::Source(_))
    }

    /// A result of the project search also looks for its term in the source.
    fn follow_source(
        &mut self,
        source: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = Query::of_source(source.read(cx));
        if query != self.in_source {
            self.clear(cx);
            self.of_result = false;
            self.in_source = query.clone();
            self.input.update(cx, |input, cx| {
                input.set_value(query.text.clone(), window, cx)
            });
            self.query = query;
        }
        // The text may have changed, and the total with it.
        self.search(window, cx);
        cx.notify();
    }

    /// Says what is on the screen. An open bar looks for the same text there.
    pub fn set_place(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if place == self.place {
            return;
        }
        let same = match (&self.place, &place) {
            (Place::Diff(old, _), Place::Diff(new, _)) => old == new,
            _ => false,
        };
        if same {
            // The same changes, with other lines now.
            self.place = place;
            return self.search(window, cx);
        }
        self.clear(cx);
        self._changes = Self::follow(&place, window, cx);
        self.place = place;
        // It looks from the top of the page, and only drawing finds where that is.
        let this = cx.weak_entity();
        after_drawing(window, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                if this.open || this.of_result {
                    this.look_again(window, cx);
                }
            });
        });
    }

    /// Opens the bar, with the text that is selected. The same text as before goes on from the same match.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        let selected = match &self.place {
            Place::Source(source) => source.read(cx).selected_text().to_string(),
            Place::Document(document) => document.read(cx).selected_text(),
            Place::Diff(diff, _) => diff.read(cx).selected_text(cx),
        };
        let selected = selected.trim_end_matches(['\r', '\n']);
        // The field has only one line. With an expression, the selected text is one of its results.
        if !selected.is_empty() && !selected.contains('\n') && !self.query.regex {
            self.query.text = selected.into();
        }
        let text = self.query.text.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.look_again(window, cx);
        cx.notify();
    }

    /// Marks every result of a regular expression of the project search, and starts at the one that opened the file.
    pub fn show_result(
        &mut self,
        term: String,
        match_case: bool,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query = Query {
            text: term,
            ignore_case: !match_case,
            whole_word: false,
            regex: true,
        };
        self.input.update(cx, |input, cx| {
            input.set_value(self.query.text.clone(), window, cx)
        });
        self.of_result = true;
        self.look(window, cx);
        // The page is already there.
        self.start = Some(at);
        self.show = false;
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.of_result = false;
        self.clear(cx);
        match &self.place {
            Place::Source(source) => source.update(cx, |source, cx| {
                source.close_search(cx);
                source.focus(window, cx);
            }),
            Place::Document(document) => {
                let focus = document.read(cx).focus_handle().clone();
                focus.focus(window, cx);
            }
            Place::Diff(diff, _) => diff.focus_handle(cx).focus(window, cx),
        }
        cx.notify();
    }

    /// Stops the search of the app, and takes its paint away.
    fn clear(&mut self, cx: &mut App) {
        self.searched = None;
        self.finding = Task::ready(());
        self.wanted = Arc::new(());
        self.ahead = 0;
        self.diff_marks.clear();
        if let Some(marks) = &self.marks {
            marks.set(vec![], cx);
        }
        if let Place::Document(document) = &self.place {
            document.update(cx, |document, cx| document.clear_range_highlights(cx));
        }
    }

    fn look_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.is_own() && self.found_for.as_ref() == Some(&self.query) {
            true => self.search(window, cx),
            false => self.look(window, cx),
        }
    }

    /// Looks for something new, from the top of the page.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.clone();
        self.clear(cx);
        let own = self.is_own();
        if let Place::Source(source) = &self.place {
            // Without a text, the editor finds nothing. A literal one set there later is another query.
            let text = if own {
                String::new()
            } else {
                query.text.clone()
            };
            // `show_first_match` goes to the first one, when the query is not the same.
            source.update(cx, |source, cx| {
                source.set_search_whole_word(query.whole_word, cx);
                source.set_search_query(text, query.ignore_case, cx);
                if own {
                    source.close_search(cx);
                }
            });
            self.in_source = Query::of_source(source.read(cx));
        }
        if !own {
            self.problem = None;
            return;
        }
        self.found_for = Some(query);
        self.found = Matches::default();
        self.now = 0;
        self.start = first_on_page(&self.place, cx);
        self.show = true;
        self.search(window, cx);
    }

    /// Finds the matches again, if the text is not the same.
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_own() || !(self.open || self.of_result) {
            return;
        }
        let text = match &self.place {
            Place::Source(source) => Searched::Source(source.read(cx).text().clone()),
            // This comes again when the text is ready.
            Place::Document(document) if document.read(cx).is_parsing() => return,
            Place::Document(document) => Searched::Document(document.read(cx).rendered_text()),
            Place::Diff(_, text) => Searched::Diff(text.clone()),
        };
        if self.searched.as_ref() == Some(&text) {
            return;
        }
        let (whole_word, term) = (
            self.query.whole_word,
            Term {
                term: self.query.text.clone(),
                match_case: !self.query.ignore_case,
                regex: self.query.regex,
            },
        );
        self.searched = Some(text.clone());
        self.wanted = Arc::new(());
        let wanted = Arc::downgrade(&self.wanted);
        let find =
            cx.background_spawn(async move { term.find_all(&text.text(), whole_word, &wanted) });
        self.finding = cx.spawn_in(window, async move |this, cx| {
            let found = find.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let start = this.start.take().or(this.current().map(|now| now.start));
                (this.found, this.problem) = match found {
                    Ok(found) => (found, None),
                    Err(e) => (Matches::default(), Some(text::error(&e))),
                };
                let all = &this.found.ranges;
                let next = all.partition_point(|found| found.end <= start.unwrap_or(0));
                this.now = next.min(all.len().saturating_sub(1));
                let ahead = std::mem::take(&mut this.ahead);
                this.step(ahead);
                if std::mem::take(&mut this.show) || ahead != 0 {
                    this.reveal(window, cx);
                }
                this.paint(cx);
            });
        });
        cx.notify();
    }

    /// Around at the end.
    fn step(&mut self, by: isize) {
        let total = self.found.ranges.len() as isize;
        if total > 0 {
            self.now = (self.now as isize + by).rem_euclid(total) as usize;
        }
    }

    fn current(&self) -> Option<Range<usize>> {
        self.found.ranges.get(self.now).cloned()
    }

    fn go(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Place::Source(source) = &self.place
            && !self.query.regex
        {
            source.update(cx, |source, cx| match forward {
                true => source.next_search_match(cx),
                false => source.previous_search_match(cx),
            });
            return;
        }
        let by = if forward { 1 } else { -1 };
        if !self.finding.is_ready() {
            self.ahead += by;
            return;
        }
        self.step(by);
        self.reveal(window, cx);
        self.paint(cx);
    }

    fn reveal(&self, window: &mut Window, cx: &mut App) {
        let Some(now) = self.current() else { return };
        match &self.place {
            Place::Source(source) => {
                let keep = window.focused(cx);
                source.update(cx, |source, cx| {
                    let cursor = source.text().offset_to_position(now.start);
                    // This scrolls, and also takes the keyboard.
                    source.set_cursor_position(cursor, window, cx);
                    source.set_selected_range(now, cx);
                });
                if let Some(keep) = keep {
                    keep.focus(window, cx);
                }
            }
            // It refuses only a range of another text.
            Place::Document(document) => {
                let _ = document.update(cx, |document, cx| document.reveal_range(now, cx));
            }
            Place::Diff(diff, text) => {
                if let Some((line, _)) = text.line_at(now.start) {
                    let line = line.clone();
                    diff.update(cx, |diff, cx| diff.scroll_to_line(line, cx));
                }
            }
        }
    }

    /// Paints the matches of the app, with the colors of the editor.
    fn paint(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !self.is_own() || self.searched.is_none() {
            return;
        }
        let (selection, text) = (cx.theme().selection, cx.theme().foreground);
        let gray = Hsla {
            s: 0.1,
            ..selection
        };
        let now = self.now;
        let all = self.found.ranges.iter().cloned().enumerate();
        // Not every color of a text is readable on the one of the match where the person is.
        match &self.place {
            Place::Source(source) => {
                let marks = all.map(|(ix, at)| {
                    let style = HighlightStyle {
                        background_color: Some(if ix == now { selection } else { gray }),
                        color: (ix == now).then_some(text),
                        ..Default::default()
                    };
                    TextDecoration::new(at, style)
                });
                let marks: Vec<_> = marks.collect();
                match &self.marks {
                    Some(old) => old.set(marks, cx),
                    None => {
                        self.marks = Some(source.update(cx, |source, cx| {
                            source.create_decorations_collection(marks, cx)
                        }))
                    }
                }
            }
            Place::Document(document) => {
                let marks = all.map(|(ix, at)| match ix == now {
                    true => RangeHighlight::new(at, selection).with_foreground(text),
                    false => RangeHighlight::new(at, gray),
                });
                let marks: Vec<_> = marks.collect();
                let _ =
                    document.update(cx, |document, cx| document.set_range_highlights(marks, cx));
            }
            Place::Diff(_, lines) => {
                let marks = all.filter_map(|(ix, at)| {
                    let (line, start) = lines.line_at(at.start)?;
                    let mark =
                        DiffSpanHighlight::new(line.clone(), at.start - start..at.end - start);
                    Some(match ix == now {
                        true => mark.with_background(selection).with_foreground(text),
                        false => mark.with_background(gray),
                    })
                });
                self.diff_marks = marks.collect();
            }
        }
    }

    /// What the bar says besides the total.
    fn note(&self) -> Option<String> {
        if let Some(problem) = &self.problem {
            return Some(problem.clone());
        }
        match &self.place {
            Place::Diff(_, text) if text.is_part => Some(text::find_in_part().into()),
            _ => None,
        }
    }
}

/// Where the page starts, in the text where the app looks. `None` before it is drawn.
fn first_on_page(place: &Place, cx: &App) -> Option<usize> {
    match place {
        Place::Source(source) => {
            let source = source.read(cx);
            let row = DisplayPoint::new(source.visible_row_range()?.start, 0);
            let top = source.display_map().display_pos_to_buffer_pos(row);
            Some(source.text().line_start_offset(top.line))
        }
        Place::Document(document) => {
            let document = document.read(cx);
            let text = document.rendered_text();
            let top = document.list_state().viewport_bounds().origin;
            let top = document.source_offset_for_point(top)?.offset();
            let shown = text.range_for_source(top..text.source().len())?;
            Some(shown.start)
        }
        Place::Diff(diff, text) => text.start_of(&crate::diff::top_line(diff.read(cx))?),
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (total, none) = match &self.place {
            Place::Source(source) if !self.query.regex => {
                let matcher = &source.read(cx).search_session().matcher;
                (matcher.label(), matcher.is_empty())
            }
            _ => {
                let all = self.found.ranges.len();
                let more = if self.found.more { "+" } else { "" };
                let now = if all > 0 { self.now + 1 } else { 0 };
                (format!("{now}/{all}{more}"), all == 0)
            }
        };
        let note = self.note().map(|note| {
            div()
                .id("find-note")
                .test_support()
                .role(Role::Group)
                .aria_label(note.clone())
                .px(px(10.))
                .text_size(px(12.5))
                .text_color(cx.theme().muted_foreground)
                .child(note)
        });
        let Query {
            ignore_case,
            whole_word,
            regex,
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
            icons::IconName::CaseSensitive,
            text::match_case(),
            !ignore_case,
        );
        let word = option(
            "whole-word",
            icons::IconName::WholeWord,
            text::whole_word(),
            whole_word,
        );
        let expression = option("regex", icons::IconName::Regex, text::use_regex(), regex);
        let options = h_flex()
            .gap(px(1.))
            .child(case.on_click(cx.listener(move |this, _, window, cx| {
                this.query.ignore_case = !ignore_case;
                this.look(window, cx);
                cx.notify();
            })))
            .child(word.on_click(cx.listener(move |this, _, window, cx| {
                this.query.whole_word = !whole_word;
                this.look(window, cx);
                cx.notify();
            })))
            .child(expression.on_click(cx.listener(move |this, _, window, cx| {
                this.query.regex = !regex;
                this.look(window, cx);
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
        let border = theme.border;
        let row = h_flex()
            .w_full()
            .gap_1()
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
                    .on_click(cx.listener(|this, _, window, cx| this.go(false, window, cx))),
            )
            .child(
                button("next", IconName::ArrowDown, text::next_match())
                    .disabled(none)
                    .on_click(cx.listener(|this, _, window, cx| this.go(true, window, cx))),
            )
            .child(
                button("close-find", IconName::Close, text::close_find())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        v_flex()
            .id("find-bar")
            .flex_none()
            .w_full()
            .gap_1()
            .py_2()
            .px_3()
            .border_b_1()
            .border_color(border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close(window, cx);
                }
            }))
            .child(row)
            .children(note)
    }
}

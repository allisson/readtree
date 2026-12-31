//! One open project: its tree, its search and its tabs. It keeps its place while another one shows.

use crate::blame::LineCommits;
use crate::diff::{self, Compared, DiffView};
use crate::document::{self, Document};
use crate::edit::{self, Editing, OnDisk};
use crate::find::{self, FindBar};
use crate::images::{self, Picture};
use crate::look::{
    icon_button, inner_ring, named_button, named_width, segments, sheet, sized, text_button,
    text_button_if, text_width, toggled,
};
use crate::steps::{Spot, Step, Steps};
use crate::symbols::Symbol;
use crate::window::{
    CloseProject, CopyPath, GoToFile, Main, NextChange, NextPanel, PreviousChange, PreviousPanel,
    SearchProject, ToggleSide, shortcut,
};
use crate::{
    changes::ChangesPanel, history::HistoryPanel, icons, language, outside, search::SearchPanel,
    settings, text,
};
use gpui::prelude::*;
use gpui::{
    Action, AnyElement, App, AsyncWindowContext, BackgroundExecutor, ClickEvent, Context, Entity,
    FocusHandle, Focusable as _, FontWeight, HighlightStyle, KeyDownEvent, Pixels, Point,
    RenderImage, Role, ScrollHandle, ScrollStrategy, SharedString, Subscription, SvgRenderer, Task,
    WeakEntity, Window, div, px, relative,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::actions::Confirm;
use gpui_kit::base::{ResizeHandleContext, ResizeHandleState, Tab, Tabs};
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    BufferPoint, DisplayPoint, Editor, EditorState, GutterDecoration, GutterDecorationCollection,
    InputEvent, LineDecoration, LineDecorationCollection, LineDecorationProvider, Position,
    RopeExt as _, TabSize, TextDecoration, TextDecorationCollection,
};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEntry, TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Rope, Sizable as _, StyledExt as _, Theme, h_flex, v_flex,
};
use readtree_core::{
    ChangeKind, Changes, CommitId, Core, Draft, Entry, Error, Files, Group, Head, Kind, Line,
    Opened, ProjectId, RelPath, Settings, Versions, Watch, conflict_lines,
};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Over this size a file opens without colors (docs/spec.md, section 6).
pub const MAX_COLORED_BYTES: usize = 5 * 1024 * 1024;

/// The editor shows no colors in a line with more bytes, and a file that has one does not wrap: with
/// 3 MB in one line, resizing the window froze.
const MAX_LINE_BYTES: usize = 10_000;

/// A program often changes many files at once. This waits for the others before it reads again.
const SETTLE: Duration = Duration::from_millis(100);

/// How much one press of an arrow key moves the divider between the panels.
const DIVIDER_STEP: Pixels = px(20.);

/// Of the side panel, until the person changes it.
const SIDE_WIDTH: Pixels = px(296.);

/// A file or folder already listed. Its place in `ProjectView::nodes` is its id in the tree.
struct Node {
    entry: Entry,
    expanded: bool,
    children: Option<Result<Vec<usize>, Error>>,
    /// For each folder above it, from the outside in, if something else comes after in that folder. The
    /// lines of the tree need it. The folder of the project has no line.
    more: Vec<bool>,
}

/// The folder of the project.
enum Folder {
    /// Nobody looked for it yet.
    Unknown,
    Found,
    /// `again` when it was still not there after trying again.
    Missing {
        why: Error,
        again: bool,
    },
}

/// What the side panel shows.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Files,
    Changes,
    Search,
    History,
}

impl Side {
    /// In the order of the tabs.
    const ALL: [(Self, text::Text); 4] = [
        (Self::Files, text::files),
        (Self::Changes, text::changes),
        (Self::Search, text::search),
        (Self::History, text::history),
    ];
}

enum Shown {
    /// Still opening.
    Nothing,
    /// With an error, the file could not be read again and this is its last content.
    File(Entity<EditorState>, Option<Error>),
    /// The same, for a file that is not a text.
    Image(Entity<Picture>, Option<Error>),
    Diff(DiffView),
    Problem(Error),
}

/// What a file has. Its content says which one, and not its name.
enum Content {
    Text(String),
    Image(Arc<RenderImage>),
}

/// An SVG as an image.
struct Drawing {
    /// Empty while it is read for the first time.
    shown: Option<Result<Entity<Picture>, Error>>,
    /// Dropping it cancels that.
    _reading: Task<()>,
}

/// What a tab has of its file.
#[derive(Clone, Copy, PartialEq)]
pub enum Version {
    /// The file, as it is now.
    Disk,
    /// The file as it was in a commit.
    At(CommitId),
    /// The changes between two versions, and not the file.
    Changes(Versions),
}

struct FileTab {
    path: RelPath,
    version: Version,
    /// The old name of the file, as the list of changes says.
    from: Option<RelPath>,
    /// The next file of the side panel takes its place. There is one at most.
    temporary: bool,
    /// It comes from the last session, and is read only when it comes to the screen.
    unread: bool,
    /// It may be a large file or diff: the person agreed to it, or it grew after it opened.
    large: bool,
    /// The person agreed to it.
    agreed: bool,
    shown: Shown,
    /// Only for Markdown. The editor in `shown` has the same text.
    document: Option<Document>,
    /// Only for an SVG, since the first time that the person chose the image.
    drawing: Option<Drawing>,
    /// What the person chose in this tab: the document or the image, and not the source. Without a choice, a
    /// document follows the settings, and an SVG shows its source.
    reading: Option<bool>,
    /// Since the first time that the person looked for something in the file.
    find: Option<Entity<FindBar>>,
    /// Where to go when the file is on the screen.
    place: Option<Place>,
    /// The last one that the side panel asked for. Asking for it again keeps the tab.
    asked: Option<Place>,
    /// The same as `place`, for a tab that the person went back to.
    spot: Option<Spot>,
    /// The same as `place`, in the document.
    section: Option<String>,
    /// The address of the last link, when it did not open.
    not_opened: Option<String>,
    /// The ones that the editor uses. They may have changed since the file was last on the screen.
    settings: Settings,
    /// The file has a line over [`MAX_LINE_BYTES`].
    long_line: bool,
    /// Git says so.
    in_conflict: bool,
    /// The lines of the file that separate the versions of a conflict. Another program may write them too.
    conflict_lines: Rc<[usize]>,
    /// Paints them in the editor.
    marks: Option<LineDecorationCollection>,
    /// The lines that are not in the index of Git. An empty range is where lines went away.
    changed_lines: Vec<Range<usize>>,
    /// Marks them next to the numbers of the editor.
    changed_marks: Option<GutterDecorationCollection>,
    /// Who wrote each line, when the person asked for it in this tab.
    blame: Option<LineCommits>,
    /// The result of the search that opened the file.
    found_mark: Option<TextDecorationCollection>,
    /// Where the page was when another tab came. A change of the text loses it while nothing is drawn.
    scroll: Option<Point<Pixels>>,
    /// Dropping it cancels the file that was still opening.
    opening: Task<()>,
    /// The disk changed and was read again while the file was still opening. A large image takes time, and
    /// the older one would come last.
    read_again: bool,
    /// The two versions may have changed since the app started to compare them.
    diff_old: bool,
    /// While the person may edit the file.
    edit: Option<Editing>,
    /// Why the person cannot edit it, after asking.
    not_allowed: Option<Error>,
}

impl FileTab {
    fn new(path: RelPath, version: Version, settings: Settings) -> Self {
        Self {
            path,
            version,
            from: None,
            temporary: false,
            unread: true,
            large: false,
            agreed: false,
            shown: Shown::Nothing,
            document: None,
            drawing: None,
            reading: None,
            find: None,
            place: None,
            asked: None,
            spot: None,
            section: None,
            not_opened: None,
            settings,
            long_line: false,
            in_conflict: false,
            conflict_lines: Rc::new([]),
            marks: None,
            changed_lines: vec![],
            changed_marks: None,
            blame: None,
            found_mark: None,
            scroll: None,
            opening: Task::ready(()),
            read_again: false,
            diff_old: false,
            edit: None,
            not_allowed: None,
        }
    }

    /// The document that shows in place of its source.
    fn document(&self, settings: &Settings) -> Option<&Document> {
        self.document.as_ref().filter(|_| self.reads(settings))
    }

    /// `settings` are the ones of now, and not the ones that the editor uses.
    fn reads(&self, settings: &Settings) -> bool {
        // The marks of a conflict only make sense in the source.
        self.reading
            .unwrap_or(settings.open_reading && !self.in_conflict)
    }

    /// It can show as an image too. The editor in `shown` has its source.
    fn is_svg(&self) -> bool {
        let named = || self.path.name().to_ascii_lowercase().ends_with(".svg");
        self.version == Version::Disk && matches!(self.shown, Shown::File(..)) && named()
    }

    /// The image of an SVG is in place of its source.
    fn draws(&self) -> bool {
        self.reading == Some(true) && self.is_svg()
    }

    /// Paints the lines of the conflict, or takes the paint away.
    fn mark_conflict(&mut self, cx: &mut App) {
        let Shown::File(state, _) = &self.shown else {
            return;
        };
        let lines = match self.in_conflict {
            true => self.conflict_lines.clone(),
            false => Rc::new([]),
        };
        let lines = Rc::new(ConflictLines(lines));
        match &self.marks {
            Some(marks) => marks.set_provider(lines, cx),
            None => {
                self.marks = Some(state.update(cx, |state, cx| {
                    state.create_line_decorations_collection(lines, cx)
                }));
            }
        }
    }

    /// Marks the changed lines, all in one color: the type of a change never depends on color alone. Where
    /// lines went away, the mark has another shape.
    fn mark_changes(&mut self, cx: &mut App) {
        let Shown::File(state, _) = &self.shown else {
            return;
        };
        let (changed, removed) = (cx.theme().blue, cx.theme().red);
        let text = state.read(cx).text();
        // The file may have changed since it was compared.
        let start = |line| text.line_start_offset(line).min(text.len());
        let mark = |lines: &Range<usize>| {
            let color = if lines.is_empty() { removed } else { changed };
            GutterDecoration::new(start(lines.start)..start(lines.end)).with_color(color)
        };
        let marks = match &self.changed_marks {
            // They moved with their lines since the last save, and only their colors may be old.
            Some(old) if self.is_unsaved() => {
                let mark = |at: Range<usize>| {
                    let color = if at.is_empty() { removed } else { changed };
                    GutterDecoration::new(at).with_color(color)
                };
                old.get_ranges(cx).into_iter().map(mark).collect()
            }
            _ => self.changed_lines.iter().map(mark).collect(),
        };
        match &self.changed_marks {
            Some(old) => old.set(marks, cx),
            // Even with no marks, so that the text does not move when the first one comes.
            None => {
                self.changed_marks = Some(state.update(cx, |state, cx| {
                    state.create_gutter_decorations_collection(marks, cx)
                }));
            }
        }
    }

    /// What a commit has does not follow the disk.
    fn is_of_commit(&self) -> bool {
        matches!(
            self.version,
            Version::At(_) | Version::Changes(Versions::Commit(_) | Versions::Between(..))
        )
    }

    fn wraps(&self) -> bool {
        self.settings.wrap_lines && !self.long_line
    }

    fn is_unsaved(&self) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.unsaved)
    }

    fn tab_size(&self, settings: &Settings) -> TabSize {
        TabSize {
            hard_tabs: self.edit.as_ref().is_some_and(|edit| edit.hard_tabs),
            ..tab_size(settings)
        }
    }

    /// Finds what the editor needs to know about the lines of a new text, and stops wrapping if one is very
    /// long.
    fn look_at_lines(&mut self, text: &str, window: &mut Window, cx: &mut App) {
        let wrapped = self.wraps();
        self.long_line = has_long_line(text);
        self.conflict_lines = conflict_lines(text).into();
        let wrap = self.wraps();
        let Shown::File(state, _) = &self.shown else {
            return;
        };
        if wrap == wrapped {
            return;
        }
        state.update(cx, |state, cx| {
            let mut scroll = self.scroll.unwrap_or_else(|| state.scroll_offset());
            let top = Top::of(state, scroll.y, settings::line_height(&self.settings));
            state.set_soft_wrap(wrap, window, cx);
            scroll.y = px(top.scroll(state, &self.settings) as f32);
            // `settle` goes there.
            self.scroll = Some(scroll);
        });
    }
}

/// In order.
struct ConflictLines(Rc<[usize]>);

impl LineDecorationProvider for ConflictLines {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let color = cx.theme().warning.opacity(0.25);
        let start = self.0.partition_point(|&row| row < rows.start);
        let shown = self.0[start..].iter().take_while(|&&row| row < rows.end);
        shown
            .map(|&row| LineDecoration::new(row).with_background(color))
            .collect()
    }
}

/// Where to go in a file.
#[derive(Clone, PartialEq)]
pub enum Place {
    /// Of the project search.
    Result {
        /// Starts at zero.
        line: usize,
        /// In bytes.
        columns: Range<usize>,
        term: String,
        match_case: bool,
        regex: bool,
    },
    Line(Line),
}

/// What every project has in common.
#[derive(Clone)]
pub struct Shared {
    pub main: WeakEntity<Main>,
    /// They have the same width.
    pub panels: Entity<ResizableState>,
    /// The search in every open project.
    pub wide_search: Entity<SearchPanel>,
}

pub struct ProjectView {
    core: Arc<Core>,
    id: ProjectId,
    /// Its place among the colors of the sidebar.
    pub color: usize,
    /// The one of its button in the sidebar.
    pub button: FocusHandle,
    folder: Folder,
    /// The branch of its repository. `None` without Git, or before it is read.
    pub head: Option<Result<Head, Error>>,
    /// The project folder is the first one.
    nodes: Vec<Node>,
    tree: Entity<TreeState>,
    /// The last tab that came to the screen. Its place in `tabs` may be of another one now.
    came: Option<(RelPath, Version)>,
    /// Its file, until Files is on the screen to show it.
    to_find: Option<RelPath>,
    /// Opens the folders that lead to it. Dropping it cancels that.
    finding: Task<()>,
    tabs: Vec<FileTab>,
    /// The tab on the screen. There is always one while `tabs` has any.
    front: usize,
    tabs_scroll: ScrollHandle,
    steps: Steps,
    /// Looks for a closed file to go back to. Dropping it cancels that.
    going_back: Task<()>,
    /// The tabs and the file. It has the keyboard itself when there is no text to have it.
    content: FocusHandle,
    /// Empty until the watch starts, which takes time in a large project.
    watch: Option<Arc<Watch>>,
    /// Dropping it stops the watch.
    watching: Task<()>,
    /// For go to file. Empty until the first time.
    pub files: Option<Result<Files, Error>>,
    /// The disk may have changed since `files`.
    pub files_old: bool,
    search: Option<Entity<SearchPanel>>,
    /// The side panel shows the search in every open project, and not the one of this project.
    searches_wide: bool,
    changes: Entity<ChangesPanel>,
    history: Option<Entity<HistoryPanel>>,
    /// The files in conflict, as of the last time that the app read the changes.
    conflicts: Vec<RelPath>,
    /// The files that are not the same as in the index, without the ones that Git does not know.
    unstaged: HashMap<RelPath, Option<RelPath>>,
    /// Dropping it cancels the comparison of the file on the screen.
    comparing: Task<()>,
    reading_status: Task<()>,
    is_reading_status: bool,
    /// The disk may have changed since the app started to read the changes.
    status_old: bool,
    side: Side,
    side_hidden: bool,
    /// How wide the path above the file and the buttons with a name may be, all together.
    bar_room: Pixels,
    /// For every diff of the project (G9). It is not saved, so that the app never opens hiding a change.
    ignore_spaces: bool,
    shared: Shared,
    divider: FocusHandle,
    /// The project on the screen. Only this one watches the disk.
    active: bool,
    /// What had the keyboard when another project came to the screen.
    last_focus: Option<FocusHandle>,
    focus: FocusHandle,
    _tree_events: Subscription,
    _theme: Subscription,
}

impl ProjectView {
    pub fn new(
        core: Arc<Core>,
        opened: Opened,
        color: usize,
        shared: Shared,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opened {
            id,
            tabs,
            front,
            temporary,
        } = opened;
        let tree = cx.new(|cx| TreeState::new(cx));
        // GPUI Kit leaves the tree out of the Tab order.
        let _ = tree.focus_handle(cx).tab_stop(true);
        let events = cx.subscribe_in(&tree, window, Self::on_tree_event);
        // The editor keeps the colors of the marks.
        let theme = cx.observe_global::<Theme>(|this, cx| {
            for tab in &mut this.tabs {
                tab.mark_changes(cx);
            }
        });
        let view = cx.weak_entity();
        let changes = cx.new(|cx| ChangesPanel::new(view, window, cx));
        let root = Node {
            entry: Entry {
                name: core.name(id),
                path: RelPath::root(),
                kind: Kind::Folder,
                ignored: false,
            },
            expanded: true,
            children: None,
            more: vec![],
        };
        let settings = core.settings();
        let tab = |(ix, path)| FileTab {
            temporary: temporary == Some(ix),
            ..FileTab::new(path, Version::Disk, settings.clone())
        };
        let mut view = Self {
            core,
            id,
            color,
            button: cx.focus_handle().tab_stop(true),
            folder: Folder::Unknown,
            head: None,
            nodes: vec![root],
            tree,
            came: None,
            to_find: None,
            finding: Task::ready(()),
            tabs: tabs.into_iter().enumerate().map(tab).collect(),
            front,
            tabs_scroll: ScrollHandle::new(),
            steps: Steps::default(),
            going_back: Task::ready(()),
            content: cx.focus_handle(),
            watch: None,
            watching: Task::ready(()),
            files: None,
            files_old: true,
            search: None,
            searches_wide: false,
            changes,
            history: None,
            conflicts: vec![],
            unstaged: HashMap::new(),
            comparing: Task::ready(()),
            reading_status: Task::ready(()),
            is_reading_status: false,
            status_old: false,
            side: Side::Files,
            side_hidden: false,
            bar_room: px(0.),
            ignore_spaces: false,
            shared,
            divider: cx.focus_handle().tab_stop(true),
            active: false,
            last_focus: None,
            focus: cx.focus_handle(),
            _tree_events: events,
            _theme: theme,
        };
        view.tabs_scroll.scroll_to_item(front);
        for draft in view.core.drafts(id) {
            view.recover(draft, window, cx);
        }
        view.front_came();
        view.find_folder(false, window, cx);
        view
    }

    /// What to keep for the next time the app opens.
    ///
    /// shortcut: without the tabs with changes or of a commit, which may not exist by then. Keep them if someone misses them.
    pub fn opened(&self) -> Opened {
        let is_file = |t: &&FileTab| t.version == Version::Disk;
        let files = self.tabs.iter().filter(is_file);
        let tabs: Vec<_> = files.clone().map(|t| t.path.clone()).collect();
        let before = self.tabs.iter().take(self.front).filter(is_file).count();
        Opened {
            id: self.id,
            front: before.min(tabs.len().saturating_sub(1)),
            temporary: files.clone().position(|t| t.temporary),
            tabs,
        }
    }

    pub fn is_missing(&self) -> bool {
        matches!(self.folder, Folder::Missing { .. })
    }

    /// Outside the interface thread, because a disk that is not there may take long to answer.
    /// `again` when the person asks to try again.
    fn find_folder(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (core, id) = (self.core.clone(), self.id);
        let found = cx.background_executor().spawn(async move {
            core.check(id)?;
            Ok((core.list(id, &RelPath::root()), core.head(id)))
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let was_missing = this.is_missing();
                let has_keyboard = this.focus.contains_focused(window, cx)
                    || this.tree.focus_handle(cx).is_focused(window);
                match found {
                    Ok((listed, head)) => {
                        this.folder = Folder::Found;
                        this.head = head.transpose();
                        this.set_children(0, listed);
                        this.refresh_tree(cx);
                        // Once for a project that is not on the screen, for its number in the sidebar.
                        this.read_status(window, cx);
                        // The text of a draft came before the file.
                        for path in this.unsaved() {
                            this.check_disk(&path, window, cx);
                        }
                        if this.active {
                            this.start_watch(window, cx);
                            if was_missing && has_keyboard {
                                this.take_keyboard(window, cx);
                            }
                            this.settle(window, cx);
                        }
                    }
                    Err(why) => {
                        this.folder = Folder::Missing { why, again };
                        // What had it goes away.
                        if has_keyboard && !was_missing {
                            this.focus.focus(window, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn id(&self) -> ProjectId {
        self.id
    }

    pub fn name(&self) -> SharedString {
        self.nodes[0].entry.name.clone().into()
    }

    /// As of the last time that the app read them.
    pub fn changed_files(&self, cx: &App) -> usize {
        self.changes.read(cx).count
    }

    /// The system does not report every change of the disk.
    pub fn is_partial(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| w.is_partial())
    }

    /// The project comes to the screen, as it was, and takes the keyboard.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active = true;
        self.files_old = true;
        match self.folder {
            // The rest comes with the folder.
            Folder::Unknown => self.take_keyboard(window, cx),
            Folder::Found => {
                // It starts by reading again what may have changed meanwhile.
                self.start_watch(window, cx);
                self.read_status(window, cx);
                self.take_keyboard(window, cx);
                self.settle(window, cx);
            }
            Folder::Missing { .. } => {
                self.focus.focus(window, cx);
                self.find_folder(false, window, cx);
            }
        }
        cx.notify();
    }

    pub fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.last_focus.take() {
            _ if self.is_missing() => self.focus.focus(window, cx),
            Some(last) => {
                last.focus(window, cx);
                let this = cx.weak_entity();
                // GPUI Kit makes a tab or a button again when it comes back, so its old place is gone.
                after_drawing(window, move |window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let gone = !this.focus.contains_focused(window, cx);
                        if this.active && gone && last.is_focused(window) {
                            this.take_keyboard(window, cx);
                        }
                    });
                });
            }
            None if self.side_hidden => self.focus_content(window, cx),
            // The tree is not on the screen, and shortcuts do not work from there.
            None if self.side != Side::Files => self.focus.focus(window, cx),
            None => self.tree.update(cx, |tree, cx| tree.focus(window, cx)),
        }
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active = false;
        if !self.is_missing() && self.focus.contains_focused(window, cx) {
            let text = self.content_focus(cx);
            let in_document = self.document().is_some() && text.contains_focused(window, cx);
            // The settings may change the document for its source, or the other way.
            self.last_focus = match in_document || text.is_focused(window) {
                true => Some(self.content.clone()),
                false => window.focused(cx),
            };
        }
        self.watching = Task::ready(());
        self.watch = None;
    }

    /// Lists the changes outside the interface thread. While it does, another call only makes it read again.
    fn read_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.status_old = true;
        if self.is_reading_status {
            return;
        }
        self.is_reading_status = true;
        let (core, id) = (self.core.clone(), self.id);
        self.reading_status = cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            loop {
                let again = this.update(cx, |this, _| {
                    this.is_reading_status = this.status_old;
                    std::mem::take(&mut this.status_old)
                });
                if !matches!(again, Ok(true)) {
                    return;
                }
                let (core, start) = (core.clone(), Instant::now());
                let read = async move {
                    let read = core.status(id);
                    let status = read.as_ref().ok().and_then(Option::as_ref);
                    let unstaged = status.into_iter().flat_map(|s| &s.changes).filter(|c| {
                        let kinds = [
                            ChangeKind::Modified,
                            ChangeKind::Added,
                            ChangeKind::Renamed,
                            ChangeKind::Type,
                        ];
                        c.group == Group::Unstaged && kinds.contains(&c.kind)
                    });
                    let unstaged = unstaged.map(|c| (c.path.clone(), c.from.clone())).collect();
                    (read, unstaged)
                };
                let (read, unstaged) = background.spawn(read).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let changes = this.changes.clone();
                    let status = read.as_ref().ok().and_then(Option::as_ref);
                    let all = status.into_iter().flat_map(|s| &s.changes);
                    // One that is not in the list anymore keeps what it had.
                    for change in all.clone() {
                        let version = Version::Changes(Versions::Local(change.group));
                        if let Some(ix) = this.find_tab(&change.path, version) {
                            this.tabs[ix].from = change.from.clone();
                        }
                    }
                    let conflicts = all.filter(|c| c.group == Group::Conflict);
                    let conflicts = conflicts.map(|c| c.path.clone()).collect();
                    changes.update(cx, |changes, cx| changes.show(read, window, cx));
                    this.set_conflicts(conflicts, window, cx);
                    this.unstaged = unstaged;
                    this.compare_front(window, cx);
                    if this.side == Side::History {
                        let history = this.history_panel(window, cx);
                        history.update(cx, |history, cx| history.refresh(window, cx));
                    }
                });
                // A build may change files all the time, and this leaves most of the computer to it.
                background.timer(start.elapsed() * 2).await;
            }
        });
    }

    /// Tells the open files which ones are in conflict now.
    fn set_conflicts(
        &mut self,
        conflicts: Vec<RelPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.conflicts == conflicts {
            return;
        }
        self.conflicts = conflicts;
        let in_text = self.content_focus(cx).contains_focused(window, cx);
        self.keep_scroll(cx);
        for tab in &mut self.tabs {
            tab.in_conflict = !tab.is_of_commit() && self.conflicts.contains(&tab.path);
            tab.mark_conflict(cx);
        }
        // A document may have changed for its source, or the other way.
        self.settle(window, cx);
        if in_text && self.active {
            self.focus_content(window, cx);
        }
        cx.notify();
    }

    /// Finds the changed lines of the file on the screen, or its changes again when the tab shows them. The
    /// others wait until they come to it.
    fn compare_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comparing = Task::ready(());
        let front = self.tabs.get_mut(self.front);
        let Some(tab) = front.filter(|_| self.active) else {
            return;
        };
        match tab.version {
            Version::Disk => {}
            // Only the first time does this take long.
            Version::At(_) => return self.read_blame(cx),
            Version::Changes(_)
                if tab.is_of_commit()
                    && matches!(&tab.shown, Shown::Diff(diff) if diff.ignores_spaces() == self.ignore_spaces) =>
            {
                return;
            }
            Version::Changes(versions) => return self.compare_versions(versions, window, cx),
        }
        // The disk does not have these lines. Saving compares them.
        if tab.is_unsaved() {
            return;
        }
        cx.notify();
        self.read_blame(cx);
        let tab = &mut self.tabs[self.front];
        if !self.unstaged.contains_key(&tab.path) {
            tab.changed_lines = vec![];
            tab.mark_changes(cx);
            return;
        }
        let (core, id) = (self.core.clone(), self.id);
        let (path, large) = (tab.path.clone(), tab.large);
        self.comparing = cx.spawn(async move |this, cx| {
            let file = path.clone();
            let lines = cx.background_spawn(async move { core.changed_lines(id, &file, large) });
            // View changes says what went wrong.
            let lines = lines.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if let Some(ix) = this.find_tab(&path, Version::Disk) {
                    this.tabs[ix].changed_lines = lines;
                    this.tabs[ix].mark_changes(cx);
                }
            });
        });
    }

    /// Shows or hides who wrote each line of the file on the screen.
    fn toggle_blame(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.front) else {
            return;
        };
        tab.blame = match tab.blame {
            Some(_) => None,
            None => Some(LineCommits::new()),
        };
        self.read_blame(cx);
        cx.notify();
    }

    /// Finds the commit of each line of the file on the screen, if its tab shows them. While it does, another
    /// call only makes it read again, or a program that writes all the time would never let it finish.
    fn read_blame(&mut self, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[self.front];
        let Some(blame) = &mut tab.blame else {
            return;
        };
        blame.is_old = true;
        if !blame.reading.is_ready() {
            return;
        }
        let (core, id, path) = (self.core.clone(), self.id, tab.path.clone());
        let version = tab.version;
        let at = match version {
            Version::At(commit) => Some(commit),
            _ => None,
        };
        blame.reading = cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let ix = this.find_tab(&path, version)?;
                    let tab = &mut this.tabs[ix];
                    Some((tab.blame.as_mut()?.next()?, tab.large))
                });
                let Ok(Some((next, large))) = next else {
                    // The notice may be another one now.
                    let _ = this.update(cx, |_, cx| cx.notify());
                    return;
                };
                let (core, file) = (core.clone(), path.clone());
                let read =
                    cx.background_spawn(async move { next.read(&core, id, &file, at, large) });
                let read = read.await;
                let _ = this.update(cx, |this, cx| {
                    let ix = this.find_tab(&path, version);
                    if let Some(blame) = ix.and_then(|ix| this.tabs[ix].blame.as_mut()) {
                        blame.set(read);
                        cx.notify();
                    }
                });
            }
        });
    }

    pub fn on_window_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watch) = &self.watch else { return };
        if watch.is_partial() {
            return watch.refresh();
        }
        // Nothing watches some of the files outside the project that Git uses, such as the configuration.
        self.read_status(window, cx);
        let (core, id) = (self.core.clone(), self.id);
        let head = cx.background_spawn(async move { core.head(id) });
        cx.spawn(async move |this, cx| {
            let head = head.await;
            let _ = this.update(cx, |this, cx| this.set_head(head, cx));
        })
        .detach();
    }

    fn set_head(&mut self, head: Result<Option<Head>, Error>, cx: &mut Context<Self>) {
        let head = head.transpose();
        if self.head != head {
            self.head = head;
            cx.notify();
        }
    }

    fn start_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (core, project) = (self.core.clone(), self.id);
        self.watching = cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let start = background.spawn({
                let core = core.clone();
                async move { Arc::new(core.watch(project)) }
            });
            let watch = start.await;
            let _ = this.update(cx, |this, cx| {
                this.watch = Some(watch.clone());
                cx.notify();
            });
            loop {
                watch.changed().await;
                background.timer(SETTLE).await;
                let changes = Arc::new(watch.take());
                let Ok((folders, files)) = this.update(cx, |this, cx| {
                    for document in this.tabs.iter().filter_map(|t| t.document.as_ref()) {
                        document.refresh_images(&changes, cx);
                    }
                    // The watch may have found its limit now.
                    cx.notify();
                    let mut folders = vec![];
                    this.changed_folders(0, &changes, &mut folders);
                    // The one on the screen comes first.
                    let (before, after) = this.tabs.split_at(this.front);
                    let tabs = after
                        .iter()
                        .chain(before)
                        .filter(|t| !t.unread && t.version == Version::Disk);
                    let files: Vec<_> = tabs.map(|t| (t.path.clone(), t.large)).collect();
                    (folders, files)
                }) else {
                    return;
                };
                let list = {
                    let core = core.clone();
                    async move {
                        let list = |(ix, path)| (ix, core.list(project, &path));
                        let listed = folders.into_iter().map(list).collect::<Vec<_>>();
                        (listed, core.head(project))
                    }
                };
                let (listed, head) = background.spawn(list).await;
                let updated = this.update_in(cx, |this, window, cx| {
                    this.set_head(head, cx);
                    this.read_status(window, cx);
                    let mut different = false;
                    for (ix, listed) in listed {
                        different |= this.set_children(ix, listed);
                    }
                    if different {
                        this.refresh_tree(cx);
                    }
                });
                if updated.is_err() {
                    return;
                }
                // One at a time, so that a large file in another tab does not delay the first.
                for (file, large) in files {
                    let (reader, changes, path) = (core.clone(), changes.clone(), file.clone());
                    let read = background
                        .spawn(async move { reader.read_changed(project, &changes, &path, large) });
                    let Some(read) = read.await else { continue };
                    let Ok(svg) = this.update(cx, |_, cx| cx.svg_renderer()) else {
                        return;
                    };
                    let (core, path) = (core.clone(), file.clone());
                    let read =
                        background.spawn(async move { content(&core, project, &path, read, svg) });
                    let read = read.await;
                    let formatted = can_show(&file, &read, &background).await;
                    let updated = this.update_in(cx, |this, window, cx| {
                        if let Some(ix) = this.find_tab(&file, Version::Disk) {
                            // Meanwhile the person may have agreed to open a large file.
                            this.tabs[ix].read_again = this.tabs[ix].large == large;
                        }
                        this.show(&file, Version::Disk, read, formatted, window, cx)
                    });
                    if updated.is_err() {
                        return;
                    }
                }
            }
        });
    }

    /// The folders already listed that `changes` reach, from `ix` down.
    fn changed_folders(&self, ix: usize, changes: &Changes, found: &mut Vec<(usize, RelPath)>) {
        let Node {
            entry,
            expanded,
            children,
            ..
        } = &self.nodes[ix];
        // One without children may be loading a list that is already old.
        if (children.is_some() || *expanded) && changes.in_folder(&entry.path) {
            found.push((ix, entry.path.clone()));
        }
        for &child in children.iter().flatten().flatten() {
            self.changed_folders(child, changes, found);
        }
    }

    /// Keeps the list for go to file. While the project is on the screen, it is read again each time.
    pub fn set_files(&mut self, files: Result<Files, Error>) {
        self.files_old = self.active || files.is_err();
        self.files = Some(files);
    }

    pub fn find_in_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.find_bar(window, cx) {
            find.update(cx, |find, cx| find.open(window, cx));
            cx.notify();
        }
    }

    /// The one of the tab on the screen, which may be a new one. `None` when there is no text.
    fn find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<FindBar>> {
        let place = self.find_place()?;
        let tab = &mut self.tabs[self.front];
        if tab.find.is_none() {
            let find = cx.new(|cx| FindBar::new(place, window, cx));
            // The changes show what it finds.
            cx.observe(&find, |_, _, cx| cx.notify()).detach();
            tab.find = Some(find);
        }
        self.settle_find(window, cx);
        self.tabs[self.front].find.clone()
    }

    fn find_place(&self) -> Option<find::Place> {
        if let Some(document) = self.document() {
            return Some(find::Place::Document(document.state().clone()));
        }
        match self.text() {
            Some(source) => Some(find::Place::Source(source.clone())),
            None => self.diff()?.find_place(),
        }
    }

    /// Tells the search what is on the screen.
    fn settle_find(&self, window: &mut Window, cx: &mut App) {
        let find = self.tabs.get(self.front).and_then(|tab| tab.find.as_ref());
        if let (Some(find), Some(place)) = (find, self.find_place()) {
            find.update(cx, |find, cx| find.set_place(place, window, cx));
        }
    }

    pub fn search_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side = Side::Search;
        self.side_hidden = false;
        let panel = self.search_panel(window, cx);
        panel.update(cx, |panel, cx| panel.focus(window, cx));
        cx.notify();
    }

    /// Changes between the search of this project and the one in every open project. Returns the one that
    /// shows now.
    pub fn search_wide(
        &mut self,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SearchPanel> {
        self.side = Side::Search;
        self.side_hidden = false;
        self.searches_wide = wide;
        cx.notify();
        self.search_panel(window, cx)
    }

    pub fn toggle_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side_hidden = !self.side_hidden;
        if self.side_hidden {
            // The keyboard may be in the panel, and shortcuts stop working if its place goes away.
            self.focus_content(window, cx);
        }
        self.show_in_tree(cx);
        cx.notify();
    }

    /// With the mouse, GPUI Kit moves the divider. This is for the keyboard.
    fn on_divider_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = match event.keystroke.key.as_str() {
            "left" => -DIVIDER_STEP,
            "right" => DIVIDER_STEP,
            _ => return,
        };
        cx.stop_propagation();
        self.shared.panels.update(cx, |panels, cx| {
            if let Some(&size) = panels.sizes().first() {
                panels.resize_panel(0, size + step, window, cx);
            }
        });
    }

    /// The document on the screen.
    fn document(&self) -> Option<&Document> {
        let tab = self.tabs.get(self.front)?;
        tab.document(&self.core.settings())
    }

    /// The text on the screen, if it is not a document or an image.
    fn text(&self) -> Option<&Entity<EditorState>> {
        match &self.tabs.get(self.front)?.shown {
            Shown::File(state, _) if self.document().is_none() && !self.draws() => Some(state),
            _ => None,
        }
    }

    /// The image of an SVG is on the screen.
    fn draws(&self) -> bool {
        self.tabs.get(self.front).is_some_and(FileTab::draws)
    }

    /// The file on the screen, also when it shows as a document. Not one as it was in a commit.
    pub fn file(&self) -> Option<&RelPath> {
        let tab = self.tabs.get(self.front)?;
        let here = self.active && !self.is_missing() && matches!(tab.shown, Shown::File(..));
        (here && tab.version == Version::Disk).then_some(&tab.path)
    }

    /// The text to find symbols in, and its language, which is the one of its colors.
    pub fn symbol_source(&self, cx: &App) -> Option<(&'static str, Rope)> {
        let tab = self.tabs.get(self.front).filter(|_| !self.is_missing())?;
        let Shown::File(state, _) = &tab.shown else {
            return None;
        };
        if tab.draws() {
            return None;
        }
        let text = state.read(cx).text();
        let colors = text.len() <= MAX_COLORED_BYTES;
        colors.then(|| (language::of(&tab.path.name()), text.clone()))
    }

    /// Goes to a symbol of the file on the screen: to its section in a document, and to its line in any other text.
    pub fn go_to_symbol(&mut self, symbol: &Symbol, window: &mut Window, cx: &mut Context<Self>) {
        let in_document = self.document().is_some();
        self.leave_place(cx);
        let Some(tab) = self.tabs.get_mut(self.front) else {
            return;
        };
        match &symbol.section {
            Some(section) if in_document => tab.section = Some(section.clone()),
            _ => tab.place = Some(Place::Line(symbol.line)),
        }
        self.settle(window, cx);
        self.focus_content(window, cx);
        cx.notify();
    }

    /// The path of the tab on the screen, as go to file accepts it. The line is the one of the cursor, or the
    /// first of the selection, and only the text has one.
    pub fn front_path(&self, with_line: bool, cx: &App) -> Option<String> {
        let path = self.tabs.get(self.front)?.path.to_string();
        let Some(state) = self.text().filter(|_| with_line) else {
            return Some(path);
        };
        let state = state.read(cx);
        let start = state.selected_range().start;
        let line = state.text().offset_to_position(start).line + 1;
        Some(format!("{path}:{line}"))
    }

    /// The changes on the screen.
    fn diff(&self) -> Option<&DiffView> {
        let tab = self.tabs.get(self.front)?;
        match &tab.shown {
            Shown::Diff(diff) if !tab.in_conflict => Some(diff),
            _ => None,
        }
    }

    pub fn go_to_change(&self, forward: bool, cx: &mut App) {
        if let Some(diff) = self.diff().filter(|_| !self.is_missing()) {
            diff.go_to_change(forward, cx);
        }
    }

    /// How many lines changed, when that is on the screen.
    pub fn summary(&self) -> Option<String> {
        self.diff()
            .filter(|diff| diff.has_lines() && !self.is_missing())
            .map(DiffView::summary)
    }

    fn content_focus(&self, cx: &App) -> FocusHandle {
        let document = self.document().map(|d| d.focus_handle(cx));
        let text = || self.text().map(|t| t.focus_handle(cx));
        let diff = || self.diff().and_then(|d| d.focus_handle(cx));
        let shown = document.or_else(text).or_else(diff);
        shown.unwrap_or_else(|| self.content.clone())
    }

    /// Changes between the document, or the image, and its source, in this tab. Each one keeps its place.
    fn set_reading(&mut self, reading: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_scroll(cx);
        let Some(tab) = self.tabs.get_mut(self.front) else {
            return;
        };
        tab.reading = Some(reading);
        if reading {
            self.preview(self.front, window, cx);
        }
        self.settle(window, cx);
        cx.notify();
    }

    fn keep_scroll(&mut self, cx: &App) {
        // After closing a tab, this one may be another that already kept its own.
        let scroll = self.text().map(|state| state.read(cx).scroll_offset());
        if let Some(tab) = self.tabs.get_mut(self.front) {
            tab.scroll = tab.scroll.or(scroll);
        }
    }

    fn focus_content(&self, window: &mut Window, cx: &mut App) {
        self.content_focus(cx).focus(window, cx);
    }

    pub fn use_language(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(search) = self.search.clone() {
            search.update(cx, |search, cx| search.use_language(window, cx));
        }
        if let Some(history) = self.history.clone() {
            history.update(cx, |history, cx| history.use_language(window, cx));
        }
    }

    /// Applies the settings to the file on the screen, which keeps the same text at the top. They may have
    /// changed here, or with another tab, another project or the settings on the screen.
    pub fn use_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let new = self.core.settings();
        if let Some(diff) = self.diff() {
            diff.use_settings(&new, cx);
        }
        let Some(state) = self.text().cloned() else {
            return;
        };
        let tab = &mut self.tabs[self.front];
        let wrapped = tab.wraps();
        let old = std::mem::replace(&mut tab.settings, new.clone());
        let (wrap, scroll) = (tab.wraps(), tab.scroll.take());
        let tab_size = tab.tab_size(&new);
        if old == new && scroll.is_none() {
            return;
        }
        let top = state.update(cx, |state, cx| {
            let mut scroll = scroll.unwrap_or_else(|| state.scroll_offset());
            let top = Top::of(state, scroll.y, settings::line_height(&old));
            if wrap != wrapped {
                state.set_soft_wrap(wrap, window, cx);
                scroll.x = px(0.);
            }
            state.set_line_number(new.line_numbers, window, cx);
            state.set_tab_size(tab_size, cx);
            scroll.y = px(top.scroll(state, &new) as f32);
            state.set_scroll_offset(scroll, cx);
            top
        });
        let core = self.core.clone();
        // Only drawing finds the new height of the text and where its lines wrap.
        after_drawing(window, move |_, cx| {
            // After another change, only the last one is right.
            if core.settings() == new {
                state.update(cx, |state, cx| {
                    let by = top.scroll(state, &new) - state.scroll_y_f64();
                    state.scroll_by_y_f64(by, cx);
                });
            }
        });
    }

    /// The one that shows.
    fn search_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchPanel> {
        if self.searches_wide {
            return self.shared.wide_search.clone();
        }
        let (main, core, id) = (self.shared.main.clone(), self.core.clone(), self.id);
        self.search
            .get_or_insert_with(|| cx.new(|cx| SearchPanel::new(main, core, Some(id), window, cx)))
            .clone()
    }

    fn history_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<HistoryPanel> {
        let (view, core, id) = (cx.weak_entity(), self.core.clone(), self.id);
        self.history
            .get_or_insert_with(|| cx.new(|cx| HistoryPanel::new(view, core, id, window, cx)))
            .clone()
    }

    /// The commits that changed a file, in the side panel.
    fn show_history(&mut self, file: RelPath, window: &mut Window, cx: &mut Context<Self>) {
        self.side = Side::History;
        self.side_hidden = false;
        let panel = self.history_panel(window, cx);
        panel.update(cx, |panel, cx| panel.show_file(Some(file), window, cx));
        cx.notify();
    }

    fn on_tree_event(
        &mut self,
        _: &Entity<TreeState>,
        event: &TreeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (TreeEvent::Expanded(id) | TreeEvent::Collapsed(id)) = event;
        let Some(ix) = node_index(id) else { return };
        self.nodes[ix].expanded = matches!(event, TreeEvent::Expanded(_));
        // After an error, opening the folder again tries again.
        if self.nodes[ix].expanded && !matches!(self.nodes[ix].children, Some(Ok(_))) {
            self.load(ix, window, cx);
        }
    }

    /// Lists one folder outside the interface thread.
    fn load(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (core, project) = (self.core.clone(), self.id);
        let path = self.nodes[ix].entry.path.clone();
        let listed = cx
            .background_executor()
            .spawn(async move { core.list(project, &path) });
        cx.spawn_in(window, async move |this, cx| {
            let listed = listed.await;
            let _ = this.update(cx, |this, cx| {
                // The same folder may have loaded twice.
                let loaded = matches!(this.nodes[ix].children, Some(Ok(_)));
                if !loaded && this.set_children(ix, listed) {
                    this.refresh_tree(cx);
                }
            });
        })
        .detach();
    }

    /// Keeps the nodes that are still there, with what is open inside them. False if nothing is different.
    ///
    /// shortcut: a node that goes away stays in `nodes`, unused, until the project closes. Reuse its
    /// place if a folder that changes all day ever takes too much memory.
    fn set_children(&mut self, ix: usize, listed: Result<Vec<Entry>, Error>) -> bool {
        let old = self.nodes[ix].children.take();
        let mut different = old.is_none();
        let children = match (listed, old) {
            (Ok(entries), old) => {
                let old = old
                    .and_then(Result::ok)
                    .inspect(|old| different |= old.len() != entries.len());
                different |= old.is_none();
                let old = old.unwrap_or_default();
                let mut by_path: HashMap<_, _> = old
                    .iter()
                    .map(|&ix| (self.nodes[ix].entry.path.clone(), ix))
                    .collect();
                let mut children = Vec::with_capacity(entries.len());
                for entry in entries {
                    let is_folder = |kind| kind == Kind::Folder;
                    let kept = by_path.remove(&entry.path).filter(|&ix| {
                        is_folder(self.nodes[ix].entry.kind) == is_folder(entry.kind)
                    });
                    children.push(match kept {
                        Some(ix) => {
                            different |= self.nodes[ix].entry != entry;
                            self.nodes[ix].entry = entry;
                            ix
                        }
                        None => {
                            self.nodes.push(Node {
                                entry,
                                expanded: false,
                                children: None,
                                more: vec![],
                            });
                            self.nodes.len() - 1
                        }
                    });
                }
                different |= children != old;
                Ok(children)
            }
            (Err(e), old) => {
                different |= !matches!(old, Some(Err(old)) if old == e);
                Err(e)
            }
        };
        self.nodes[ix].children = Some(children);
        different
    }

    fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        self.find_lines(0);
        let items = self.items(0);
        self.tree.update(cx, |tree, cx| {
            let (selected, at) = (tree.selected_item().cloned(), tree.selected_index());
            tree.set_items(items, cx);
            tree.set_selected_item(selected.as_ref(), cx);
            // The selected one went away, so the keyboard goes on from the same place.
            if let Some(at) = at.filter(|_| tree.selected_index().is_none()) {
                let near = (0..=at).rev().find(|&ix| tree.entry(ix).is_some());
                tree.set_selected_index(near, cx);
            }
        });
        cx.notify();
    }

    /// Closing another tab brings the same one again, and that does not count.
    fn front_came(&mut self) {
        let front = self.tabs.get(self.front);
        let front = front.map(|t| (t.path.clone(), t.version));
        if self.came != front {
            self.to_find = front.as_ref().map(|(path, _)| path.clone());
            self.came = front;
            self.finding = Task::ready(());
        }
    }

    /// Selects the file of the tab that came to the screen, once and only if the tree is on it too.
    fn show_in_tree(&mut self, cx: &mut Context<Self>) {
        let has_tree = self.side == Side::Files && !self.side_hidden;
        if !has_tree || !self.active || !matches!(self.folder, Folder::Found) {
            return;
        }
        let Some(file) = self.to_find.take() else {
            return;
        };
        let Some(mut folder) = self.select_in_tree(&file, None, cx) else {
            return;
        };
        let (core, project) = (self.core.clone(), self.id);
        self.finding = cx.spawn(async move |this, cx| {
            loop {
                let (core, path) = (core.clone(), folder.1);
                let listed = cx.background_spawn(async move { core.list(project, &path) });
                let listed = listed.await;
                let next = this.update(cx, |this, cx| {
                    if this.set_children(folder.0, listed) {
                        this.refresh_tree(cx);
                    }
                    this.select_in_tree(&file, Some(folder.0), cx)
                });
                match next {
                    Ok(Some(next)) => folder = next,
                    _ => return,
                }
            }
        });
    }

    /// Opens the folders that lead to a file and selects it, or returns the folder to list before that.
    /// `listed` is the one that was just listed: what it does not have is not on the disk.
    fn select_in_tree(
        &mut self,
        file: &RelPath,
        listed: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Option<(usize, RelPath)> {
        let (mut ix, mut folders) = (0, vec![]);
        loop {
            let node = &self.nodes[ix];
            if node.entry.path == *file {
                break;
            }
            if ix != 0 {
                // The tree does not go inside a link.
                if node.entry.kind != Kind::Folder {
                    return None;
                }
                folders.push(ix);
            }
            let mut children = node.children.iter().flatten().flatten().copied();
            match children.find(|&ix| file.starts_with(&self.nodes[ix].entry.path)) {
                Some(child) => ix = child,
                None if listed != Some(ix) => return Some((ix, node.entry.path.clone())),
                // It shows its error.
                None if matches!(&node.children, Some(Err(e)) if *e != Error::NotFound) => break,
                None => return None,
            }
        }
        let mut opened = false;
        for folder in folders {
            opened |= !std::mem::replace(&mut self.nodes[folder].expanded, true);
        }
        if opened {
            self.refresh_tree(cx);
        }
        self.tree.update(cx, |tree, cx| {
            if let Some(at) = tree.index_of(&ix.to_string().into()) {
                tree.set_selected_index(Some(at), cx);
                // Only if it is not visible.
                tree.scroll_to_item(at, ScrollStrategy::Nearest);
            }
        });
        None
    }

    fn find_lines(&mut self, ix: usize) {
        let Some(Ok(children)) = self.nodes[ix].children.clone() else {
            return;
        };
        for (place, &child) in children.iter().enumerate() {
            let mut more = self.nodes[ix].more.clone();
            if ix != 0 {
                more.push(place + 1 < children.len());
            }
            self.nodes[child].more = more;
            self.find_lines(child);
        }
    }

    fn items(&self, ix: usize) -> Vec<TreeItem> {
        let message =
            |text: String| vec![TreeItem::new(format!("message-{ix}"), text).disabled(true)];
        match &self.nodes[ix].children {
            None => vec![],
            Some(Err(e)) => message(text::error(e)),
            Some(Ok(children)) if children.is_empty() => message(text::empty_folder().into()),
            Some(Ok(children)) => children.iter().map(|&ix| self.item(ix)).collect(),
        }
    }

    fn item(&self, ix: usize) -> TreeItem {
        let node = &self.nodes[ix];
        TreeItem::new(ix.to_string(), node.entry.name.clone())
            .folder(node.entry.kind == Kind::Folder)
            .expanded(node.expanded)
            .children(self.items(ix))
    }

    fn on_confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.tree.read(cx).selected_item().map(|i| i.id.clone());
        if let Some(ix) = selected.and_then(|id| node_index(&id)) {
            self.open_node(ix, window, cx);
        }
    }

    fn open_node(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entry = &self.nodes[ix].entry;
        if entry.kind != Kind::Folder {
            self.open_file(entry.path.clone(), None, false, window, cx);
        }
    }

    /// Shows a tab. The keyboard goes with it if it was in the file, and stays in the side panel if not.
    fn bring(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let reading = self.content.contains_focused(window, cx);
        self.keep_scroll(cx);
        self.front = ix;
        self.tabs_scroll.scroll_to_item(ix);
        self.front_came();
        if reading {
            self.focus_content(window, cx);
        }
        self.settle(window, cx);
        self.compare_front(window, cx);
        cx.notify();
    }

    /// What waits for a file to be on the screen: reading it, its row in the tree, the settings, its place and the keyboard.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        let found = matches!(self.folder, Folder::Found);
        if found && self.tabs.get(self.front).is_some_and(|t| t.unread) {
            self.read_tab(self.front, None, false, window, cx);
        }
        if self.draws() && self.tabs[self.front].drawing.is_none() {
            self.draw(self.front, cx);
        }
        self.show_in_tree(cx);
        self.use_settings(window, cx);
        self.settle_find(window, cx);
        self.settle_spot(window, cx);
        if let Some(state) = self.text().cloned()
            && let Some(place) = self.tabs[self.front].place.take()
        {
            let mark = self.tabs[self.front].found_mark.clone();
            // The editor finds only literal text.
            let find = match place {
                Place::Result { regex: true, .. } => self.find_bar(window, cx),
                _ => None,
            };
            go_to_place(state, mark, find, place, window);
        }
        if let Some(document) = self.document().cloned()
            && let Some(section) = self.tabs[self.front].section.take()
        {
            document.go_to(section, cx);
        }
        if self.content.is_focused(window) {
            self.focus_content(window, cx);
        }
    }

    /// Goes to the place in the tab on the screen that the person went back to, when it is ready.
    fn settle_spot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.front) else {
            return;
        };
        if !matches!(
            tab.shown,
            Shown::File(..) | Shown::Image(..) | Shown::Diff(_)
        ) {
            return;
        }
        match tab.spot.take() {
            Some(Spot::Coming(place)) => tab.place = place.or(tab.place.take()),
            Some(Spot::Text { cursor, top }) => {
                if let Some(state) = self.text().cloned() {
                    self.go_to_text(state, cursor, top, window, cx);
                }
            }
            Some(Spot::Document(top)) => {
                if let Some(document) = self.document() {
                    document.clone().go_back(top, cx);
                }
            }
            Some(Spot::Diff(Some(top))) => {
                if let Some(diff) = self.diff() {
                    diff.go_back(top, cx);
                }
            }
            Some(Spot::Image | Spot::Diff(None)) | None => {}
        }
    }

    fn go_to_text(
        &self,
        state: Entity<EditorState>,
        cursor: Position,
        top: Top,
        window: &mut Window,
        cx: &mut App,
    ) {
        let core = self.core.clone();
        let go = move |cx: &mut App| {
            let settings = core.settings();
            state.update(cx, |state, cx| {
                // The file may have fewer lines now.
                let last = state.text().lines_len().saturating_sub(1);
                let line = cursor.line.min(last as u32);
                let at = Position::new(line, cursor.character);
                let at = state.text().position_to_offset(&at);
                state.set_selected_range(at..at, cx);
                let mut top = top.clone();
                top.at.line = top.at.line.min(last);
                let scroll = Point::new(px(0.), px(top.scroll(state, &settings) as f32));
                state.set_scroll_offset(scroll, cx);
            });
        };
        go(cx);
        // Only drawing finds where the lines of a new text wrap, and a new editor only scrolls after it.
        after_drawing(window, move |_, cx| go(cx));
    }

    /// Where the person is now.
    fn here(&self, cx: &App) -> Option<Step> {
        let tab = self.tabs.get(self.front)?;
        let spot = if let Some(document) = self.document() {
            Spot::Document(document.top(cx))
        } else if let Some(state) = self.text() {
            let state = state.read(cx);
            let scroll = tab.scroll.unwrap_or_else(|| state.scroll_offset());
            Spot::Text {
                cursor: state.cursor_position(),
                top: Top::of(state, scroll.y, settings::line_height(&tab.settings)),
            }
        } else if let Shown::Diff(diff) = &tab.shown {
            Spot::Diff(diff.top(cx))
        } else if tab.draws() || matches!(tab.shown, Shown::Image(..)) {
            Spot::Image
        } else {
            tab.spot
                .clone()
                .unwrap_or_else(|| Spot::Coming(tab.asked.clone()))
        };
        Some(Step {
            path: tab.path.clone(),
            version: tab.version,
            spot,
        })
    }

    /// Keeps the place on the screen before the person goes to another one.
    fn leave_place(&mut self, cx: &App) {
        if let Some(here) = self.here(cx) {
            self.steps.leave(here);
        }
        self.going_back = Task::ready(());
    }

    fn is_front(&self, path: &RelPath, version: Version) -> bool {
        let front = self.tabs.get(self.front);
        front.is_some_and(|t| t.path == *path && t.version == version)
    }

    /// There is somewhere to go back or forward to.
    pub fn can_go(&self, forward: bool) -> bool {
        !self.is_missing() && self.steps.has(forward)
    }

    /// Goes back to the last place that the person left, or forward again.
    pub fn go_back(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        // It is still looking for the file of the last time.
        if self.going_back.is_ready() {
            self.next_step(forward, window, cx);
        }
    }

    fn next_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(step) = self.steps.take(forward) {
            if self.here(cx).as_ref() == Some(&step) {
                continue;
            }
            if self.find_tab(&step.path, step.version).is_some() {
                return self.go_to_step(forward, step, window, cx);
            }
            // The versions may not exist anymore.
            if step.version != Version::Disk {
                continue;
            }
            let (core, id, path) = (self.core.clone(), self.id, step.path.clone());
            let read = cx.background_spawn(async move { core.read(id, &path, false) });
            self.going_back = cx.spawn_in(window, async move |this, cx| {
                let gone = matches!(read.await, Err(Error::NotFound));
                let _ = this.update_in(cx, |this, window, cx| match gone {
                    true => this.next_step(forward, window, cx),
                    false => this.go_to_step(forward, step, window, cx),
                });
            });
            return;
        }
    }

    /// The keyboard goes to the file.
    fn go_to_step(
        &mut self,
        forward: bool,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(here) = self.here(cx) {
            self.steps.pass(forward, here);
        }
        self.keep_scroll(cx);
        let ix = match self.find_tab(&step.path, step.version) {
            Some(ix) => ix,
            None => self.tab_of(step.path, step.version, &None, false),
        };
        let tab = &mut self.tabs[ix];
        let in_document = matches!(step.spot, Spot::Document(_));
        match &step.spot {
            Spot::Text { .. } | Spot::Coming(Some(_)) => tab.reading = Some(false),
            Spot::Document(_) | Spot::Image => tab.reading = Some(true),
            Spot::Coming(None) | Spot::Diff(_) => {}
        }
        tab.place = None;
        tab.section = None;
        tab.spot = Some(step.spot);
        self.bring(ix, window, cx);
        if in_document {
            self.preview(self.front, window, cx);
        }
        self.focus_content(window, cx);
    }

    /// Goes `by` tabs to the right, and around at the end. The keyboard goes to the file.
    pub fn go_to_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let ix = (self.front as isize + by).rem_euclid(self.tabs.len() as isize) as usize;
            if ix != self.front {
                self.leave_place(cx);
            }
            self.bring(ix, window, cx);
            self.focus_content(window, cx);
        }
    }

    pub fn close_front_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.close_tab(self.front, window, cx);
        }
    }

    /// The next tab takes the place of the one on the screen, or the previous one if it was the last.
    fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs[ix].is_unsaved() {
            let path = self.tabs[ix].path.clone();
            return self.ask(path, window, cx, |this, ix, window, cx| {
                this.remove_tab(ix, window, cx)
            });
        }
        self.remove_tab(ix, window, cx);
    }

    fn remove_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix == self.front {
            self.leave_place(cx);
        }
        self.tabs.remove(ix);
        let front = self.front - usize::from(ix < self.front);
        self.bring(front.min(self.tabs.len().saturating_sub(1)), window, cx);
    }

    /// `focus` moves the keyboard to the file, in a tab to keep. Without it, the person is looking at the
    /// files of the side panel: the keyboard stays there, to open the next one, and the tab is temporary.
    pub fn open_file(
        &mut self,
        path: RelPath,
        place: Option<Place>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let jumps = match self.is_front(&path, Version::Disk) {
            // A second click may come while the file opens.
            true => {
                let tab = &self.tabs[self.front];
                place.is_some() && (matches!(tab.shown, Shown::File(..)) || tab.asked != place)
            }
            false => true,
        };
        if jumps {
            self.leave_place(cx);
        }
        let ix = self.tab_of(path, Version::Disk, &place, focus);
        // Or bringing it would read it too.
        self.tabs[ix].unread = false;
        if place.is_some() {
            // It is a line of the source.
            self.tabs[ix].reading = Some(false);
            self.tabs[ix].spot = None;
        }
        self.bring(ix, window, cx);
        self.read_tab(ix, place, focus, window, cx);
    }

    /// The tab of a version of a file. It may be a new one: in the place of the temporary one, or at the end.
    fn tab_of(
        &mut self,
        path: RelPath,
        version: Version,
        place: &Option<Place>,
        keep: bool,
    ) -> usize {
        if let Some(ix) = self.find_tab(&path, version) {
            let tab = &mut self.tabs[ix];
            // The second click of a double one, or Enter again.
            let again = self.front == ix && tab.asked == *place;
            tab.temporary &= !(keep || again);
            tab.asked = place.clone();
            return ix;
        }
        let mut tab = FileTab::new(path, version, self.core.settings());
        tab.in_conflict = !tab.is_of_commit() && self.conflicts.contains(&tab.path);
        tab.temporary = !keep;
        tab.asked = place.clone();
        match self.tabs.iter().position(|t| t.temporary && !keep) {
            Some(ix) => {
                self.tabs[ix] = tab;
                ix
            }
            None => {
                self.tabs.push(tab);
                self.tabs.len() - 1
            }
        }
    }

    fn find_tab(&self, path: &RelPath, version: Version) -> Option<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|t| t.path == *path && t.version == version)
    }

    /// Shows what changed in a file, which was `from` before if it has another name now. If its tab is already
    /// open, it compares the file again. `focus` is the one of `open_file`.
    pub fn open_diff(
        &mut self,
        path: RelPath,
        from: Option<RelPath>,
        versions: Versions,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let version = Version::Changes(versions);
        if !self.is_front(&path, version) {
            self.leave_place(cx);
        }
        let ix = self.tab_of(path, version, &None, focus);
        self.tabs[ix].from = from;
        self.tabs[ix].unread = false;
        // This compares it too.
        self.bring(ix, window, cx);
        if focus {
            self.focus_content(window, cx);
        }
    }

    /// Shows a file as it was in a commit, from the changes on the screen. Their tab stays, and the keyboard goes
    /// to the file.
    fn open_at(
        &mut self,
        path: RelPath,
        commit: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_place(cx);
        self.tabs[self.front].temporary = false;
        let ix = self.tab_of(path, Version::At(commit), &None, false);
        // This reads it too.
        self.bring(ix, window, cx);
        self.focus_content(window, cx);
    }

    /// Shows a file as it was before the commit of a line, with who wrote each line by then. The tab on the screen
    /// stays, so that the person can go back to it.
    pub fn open_before(
        &mut self,
        path: RelPath,
        commit: CommitId,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_place(cx);
        self.tabs[self.front].temporary = false;
        let place = Some(place);
        let ix = self.tab_of(path, Version::At(commit), &place, false);
        let tab = &mut self.tabs[ix];
        tab.blame.get_or_insert_with(LineCommits::new);
        tab.spot = None;
        // Or bringing it would read it too.
        tab.unread = false;
        self.bring(ix, window, cx);
        self.read_tab(ix, place, true, window, cx);
    }

    /// Compares the versions of the file on the screen. While it does, another call only makes it compare
    /// them again, or a program that writes all the time would never let it finish.
    fn compare_versions(
        &mut self,
        versions: Versions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = &mut self.tabs[self.front];
        tab.diff_old = true;
        if !tab.opening.is_ready() {
            return;
        }
        let (core, id, path) = (self.core.clone(), self.id, tab.path.clone());
        tab.opening = cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            loop {
                let next = this.update(cx, |this, _| {
                    let ix = this.find_tab(&path, Version::Changes(versions))?;
                    let tab = &mut this.tabs[ix];
                    let is_old = std::mem::take(&mut tab.diff_old);
                    is_old.then(|| (tab.from.clone(), tab.large, this.ignore_spaces))
                });
                let Ok(Some((from, large, spaces))) = next else {
                    return;
                };
                let (core, file) = (core.clone(), path.clone());
                let file = (file, from);
                let compared =
                    diff::compare(core, id, versions, file, large, spaces, &background).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    // Or it could skip the limit of the lines that show now.
                    if this.ignore_spaces == spaces {
                        this.show_diff(&path, versions, compared, window, cx)
                    }
                });
            }
        });
    }

    /// Shows or hides the changes of spaces, in every diff of the project.
    fn toggle_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ignore_spaces = !self.ignore_spaces;
        for tab in &mut self.tabs {
            // More lines may show now, and nobody agreed to them.
            if matches!(tab.version, Version::Changes(_)) {
                tab.large = tab.agreed;
            }
        }
        self.compare_front(window, cx);
        self.focus_content(window, cx);
        cx.notify();
    }

    fn show_diff(
        &mut self,
        path: &RelPath,
        versions: Versions,
        compared: Result<Compared, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.find_tab(path, Version::Changes(versions)) else {
            return;
        };
        let lines = self.diff().and_then(|diff| diff.focus_handle(cx));
        let in_lines = lines.is_some_and(|lines| lines.contains_focused(window, cx));
        self.tabs[ix].large |= compared.is_ok();
        let settings = self.core.settings();
        match (&mut self.tabs[ix].shown, compared) {
            (Shown::Diff(diff), Ok(compared)) => diff.show(compared, cx),
            (shown, Ok(compared)) => *shown = Shown::Diff(DiffView::new(compared, &settings, cx)),
            (shown, Err(e)) => *shown = Shown::Problem(e),
        }
        // There may be no lines anymore.
        if in_lines {
            self.focus_content(window, cx);
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// The keyboard goes to what `ix` shows, if the person asked for it.
    fn after_reading(&mut self, ix: usize, focus: bool, window: &mut Window, cx: &mut App) {
        // Meanwhile the person may have gone to another tab or project.
        match focus && self.front == ix {
            true if self.active => self.focus_content(window, cx),
            true => self.last_focus = Some(self.content.clone()),
            false => {}
        }
    }

    /// Follows a link of the document on the screen, to a file of the project, a section or the web.
    fn follow(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.front) else {
            return;
        };
        tab.not_opened = None;
        cx.notify();
        let inside = tab.path.follow(address).ok();
        let Some((file, section)) = inside.filter(|(file, _)| *file != RelPath::root()) else {
            if !outside::open(address, cx) {
                tab.not_opened = Some(address.into());
            }
            return;
        };
        if file != tab.path {
            self.open_file(file, None, true, window, cx);
        } else if section.is_some() {
            self.leave_place(cx);
        }
        if section.is_some() {
            self.tabs[self.front].section = section;
            self.set_reading(true, window, cx);
            self.settle(window, cx);
            // The link had the keyboard, and may be off the page now.
            self.focus_content(window, cx);
        }
    }

    fn read_tab(
        &mut self,
        ix: usize,
        place: Option<Place>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs[ix].unread = false;
        self.tabs[ix].read_again = false;
        let (core, project, large) = (self.core.clone(), self.id, self.tabs[ix].large);
        let (path, version) = (self.tabs[ix].path.clone(), self.tabs[ix].version);
        let (file, svg) = (path.clone(), cx.svg_renderer());
        let read = cx.background_spawn(async move {
            match version {
                Version::At(commit) => core
                    .read_at(project, commit, &file, large)
                    .map(Content::Text),
                _ => {
                    let read = core.read(project, &file, large);
                    content(&core, project, &file, read, svg)
                }
            }
        });
        self.tabs[ix].opening = cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            // The images and the links of a document would be the ones of now.
            let formatted =
                version == Version::Disk && can_show(&path, &read, cx.background_executor()).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(ix) = this.find_tab(&path, version) else {
                    return;
                };
                this.tabs[ix].place = place;
                match this.tabs[ix].read_again {
                    true => this.settle(window, cx),
                    false => this.show(&path, version, read, formatted, window, cx),
                }
                this.after_reading(ix, focus, window, cx);
            });
        });
    }

    fn open_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[self.front];
        tab.large = true;
        tab.agreed = true;
        let (path, place) = (tab.path.clone(), tab.place.take());
        match tab.version {
            Version::Changes(versions) => {
                let from = tab.from.clone();
                self.open_diff(path, from, versions, true, window, cx)
            }
            Version::Disk => self.open_file(path, place, true, window, cx),
            Version::At(_) => self.read_tab(self.front, place, true, window, cx),
        }
    }

    fn show(
        &mut self,
        path: &RelPath,
        version: Version,
        read: Result<Content, Error>,
        formatted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ix = self.find_tab(path, version);
        // Also while the person edits it: the image is the one on the disk.
        if let Some(ix) = ix.filter(|&ix| self.tabs[ix].drawing.is_some())
            && read.is_ok()
        {
            self.draw(ix, cx);
        }
        if ix.is_some_and(|ix| self.tabs[ix].edit.is_some()) {
            // What to do depends on the bytes, and the person may have text that is not saved.
            self.check_disk(path, window, cx);
            return self.settle(window, cx);
        }
        self.put(path, version, read, formatted, window, cx);
    }

    /// A file that already shows keeps its place and, after an error, its last content. `formatted` when
    /// it may show as a document.
    fn put(
        &mut self,
        path: &RelPath,
        version: Version,
        read: Result<Content, Error>,
        formatted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The tab may have closed.
        let Some(ix) = self.find_tab(path, version) else {
            return;
        };
        cx.notify();
        let read = match read {
            Ok(Content::Image(image)) => return self.put_image(ix, image, window, cx),
            Ok(Content::Text(text)) => Ok(text),
            Err(e) => Err(e),
        };
        if let Ok(text) = &read {
            self.set_document(ix, text, formatted, cx);
            // Before a long line comes, or it would wrap.
            self.tabs[ix].look_at_lines(text, window, cx);
        }
        let tab = &mut self.tabs[ix];
        tab.large |= read.is_ok();
        match (&mut tab.shown, read) {
            (Shown::File(state, problem), Ok(text)) => {
                state.update(cx, |state, cx| replace_text(state, text, window, cx));
                *problem = None;
                if let Some(edit) = &mut tab.edit {
                    edit.saved = Some(state.read(cx).text().clone());
                    edit.unsaved = false;
                    edit.newer = None;
                    edit.failed = None;
                }
            }
            (Shown::File(_, problem) | Shown::Image(_, problem), Err(e)) => *problem = Some(e),
            (shown, Ok(text)) => {
                tab.settings = self.core.settings();
                let settings = &tab.settings;
                let wrap = settings.wrap_lines && !tab.long_line;
                let state = cx.new(|cx| {
                    let colors = text.len() <= MAX_COLORED_BYTES;
                    let language = match colors {
                        true => language::of(&path.name()),
                        false => "text",
                    };
                    EditorState::new(window, cx)
                        .language(language)
                        .line_number(settings.line_numbers)
                        .soft_wrap(wrap)
                        .tab_size(tab_size(settings))
                        // Only for when the person edits the file.
                        .replaceable(false)
                        .auto_close(false)
                        .default_value(text)
                });
                show_first_match(&state, cx);
                tab.found_mark = Some(state.update(cx, |state, cx| {
                    state.create_decorations_collection(vec![], cx)
                }));
                *shown = Shown::File(state, None);
            }
            (shown, Err(e)) => *shown = Shown::Problem(e),
        }
        tab.mark_conflict(cx);
        tab.mark_changes(cx);
        self.settle(window, cx);
    }

    fn put_image(
        &mut self,
        ix: usize,
        image: Arc<RenderImage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_text = ix == self.front && self.content_focus(cx).contains_focused(window, cx);
        let tab = &mut self.tabs[ix];
        tab.shown = Shown::Image(Picture::new(image, cx), None);
        // The file may have been a text until now. These are of its editor.
        tab.document = None;
        tab.drawing = None;
        tab.marks = None;
        tab.changed_marks = None;
        tab.found_mark = None;
        tab.blame = None;
        tab.scroll = None;
        tab.place = None;
        if in_text && self.active {
            self.focus_content(window, cx);
        }
        self.settle(window, cx);
    }

    /// Reads the image of an SVG. Until it comes, the one on the screen stays.
    fn draw(&mut self, ix: usize, cx: &mut Context<Self>) {
        let (core, id, path) = (self.core.clone(), self.id, self.tabs[ix].path.clone());
        let (file, svg) = (path.clone(), cx.svg_renderer());
        let read = cx.background_spawn(async move { images::read(&core, id, &file, svg) });
        let reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                let ix = this.find_tab(&path, Version::Disk);
                if let Some(drawing) = ix.and_then(|ix| this.tabs[ix].drawing.as_mut()) {
                    drawing.shown = Some(match read {
                        Ok(image) => Ok(Picture::new(image, cx)),
                        // It has a text, and nothing in it to draw.
                        Err(Error::Binary) => Err(Error::DamagedImage),
                        Err(e) => Err(e),
                    });
                    cx.notify();
                }
            });
        });
        let old = self.tabs[ix].drawing.take();
        self.tabs[ix].drawing = Some(Drawing {
            shown: old.and_then(|old| old.shown),
            _reading: reading,
        });
    }

    /// Puts a new text in the reading view.
    fn set_document(&mut self, ix: usize, text: &str, formatted: bool, cx: &mut App) {
        let tab = &mut self.tabs[ix];
        match &mut tab.document {
            _ if !formatted => tab.document = None,
            Some(document) => document.set_text(text, cx),
            None => {
                let (core, path) = (self.core.clone(), tab.path.clone());
                tab.document = Some(Document::new(text, core, self.id, path, cx));
            }
        }
    }

    pub fn main(&self) -> WeakEntity<Main> {
        self.shared.main.clone()
    }

    /// Whether the person may edit the file on the screen. `None` when what shows is not a file.
    pub fn is_editing(&self) -> Option<bool> {
        let tab = self.tabs.get(self.front).filter(|_| !self.is_missing())?;
        let is_file = tab.version == Version::Disk && matches!(tab.shown, Shown::File(..));
        is_file.then_some(tab.edit.is_some())
    }

    pub fn is_unsaved(&self, path: &RelPath) -> bool {
        let ix = self.find_tab(path, Version::Disk);
        ix.is_some_and(|ix| self.tabs[ix].is_unsaved())
    }

    /// The files with text that was not saved.
    pub fn unsaved(&self) -> Vec<RelPath> {
        let tabs = self.tabs.iter().filter(|t| t.is_unsaved());
        tabs.map(|t| t.path.clone()).collect()
    }

    /// Its text comes from the last time that the app was open, and the folder is not there to save it.
    /// Quitting leaves it for the next time.
    pub fn is_waiting(&self, path: &RelPath) -> bool {
        let is_this = |(id, file): &(ProjectId, RelPath)| *id == self.id && file == path;
        self.is_missing() && self.core.draft_files().iter().any(is_this)
    }

    /// The text that was not saved, or only the one of the files that wait for the folder.
    pub fn drafts(&self, only_waiting: bool, cx: &App) -> Vec<Draft> {
        let wanted = |t: &&FileTab| t.is_unsaved() && (!only_waiting || self.is_waiting(&t.path));
        let draft = |tab: &FileTab| match (&tab.shown, &tab.edit) {
            (Shown::File(state, _), Some(edit)) => Some(Draft {
                file: edit.allowed.clone(),
                text: state.read(cx).text().to_string(),
            }),
            _ => None,
        };
        self.tabs.iter().filter(wanted).filter_map(draft).collect()
    }

    /// Opens the file of a draft with its text, as if the person had just typed it. The disk is only looked at
    /// after the folder is found.
    fn recover(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        let path = draft.file.path().clone();
        let ix = self.tab_of(path.clone(), Version::Disk, &None, true);
        self.tabs[ix].unread = false;
        let saved = draft.file.text();
        let incomplete = saved.is_err();
        let disk = OnDisk {
            allowed: draft.file,
            text: saved.unwrap_or_default(),
            formatted: false,
        };
        let text = Ok(Content::Text(disk.text.clone()));
        self.put(&path, Version::Disk, text, false, window, cx);
        self.start_editing(ix, disk, window, cx);
        let tab = &mut self.tabs[ix];
        if let (Shown::File(state, _), Some(edit)) = (&tab.shown, &mut tab.edit) {
            if incomplete {
                edit.saved = None;
            }
            state.update(cx, |state, cx| replace_text(state, draft.text, window, cx));
        }
        self.on_edit(&path, window, cx);
        self.preview(ix, window, cx);
    }

    /// Lets the person edit the file on the screen, or locks it again.
    pub fn toggle_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.is_editing() {
            None => {}
            Some(false) => self.allow(window, cx),
            Some(true) if self.tabs[self.front].is_unsaved() => {
                let path = self.tabs[self.front].path.clone();
                self.ask(path, window, cx, Self::lock)
            }
            Some(true) => self.lock(self.front, window, cx),
        }
    }

    /// Asks what to do with the text of a file that was not saved, before `then`, which gets the place of the
    /// tab.
    fn ask(
        &mut self,
        path: RelPath,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let view = cx.entity();
        edit::ask(
            vec![(view.clone(), path.clone())],
            window,
            cx,
            move |window, cx| {
                view.update(cx, |this, cx| {
                    if let Some(ix) = this.find_tab(&path, Version::Disk) {
                        then(this, ix, window, cx);
                    }
                })
            },
        );
    }

    fn allow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[self.front];
        tab.not_allowed = None;
        cx.notify();
        let (core, id, path) = (self.core.clone(), self.id, tab.path.clone());
        cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let disk = edit::read(core, id, &path, &background).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(ix) = this.find_tab(&path, Version::Disk) else {
                    return;
                };
                match disk {
                    Ok(disk) => this.start_editing(ix, disk, window, cx),
                    Err(e) => this.tabs[ix].not_allowed = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_editing(
        &mut self,
        ix: usize,
        disk: OnDisk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The person may have asked twice.
        if self.tabs[ix].edit.is_some() || !matches!(self.tabs[ix].shown, Shown::File(..)) {
            return;
        }
        if ix == self.front {
            self.keep_scroll(cx);
        }
        let hard_tabs = disk.text.lines().any(|line| line.starts_with('\t'));
        let path = self.tabs[ix].path.clone();
        // The screen may have an older version.
        self.put(
            &path,
            Version::Disk,
            Ok(Content::Text(disk.text)),
            disk.formatted,
            window,
            cx,
        );
        let tab = &mut self.tabs[ix];
        let Shown::File(state, _) = &tab.shown else {
            return;
        };
        let changes = cx.subscribe_in(state, window, move |this, _, event, window, cx| {
            if let InputEvent::Change = event {
                this.on_edit(&path, window, cx);
            }
        });
        tab.edit = Some(Editing {
            allowed: disk.allowed,
            saving: false,
            saved: Some(state.read(cx).text().clone()),
            unsaved: false,
            newer: None,
            failed: None,
            hard_tabs,
            checking: Task::ready(()),
            _changes: changes,
        });
        let tab_size = tab.tab_size(&tab.settings);
        state.update(cx, |state, cx| state.set_tab_size(tab_size, cx));
        // Or the next file of the side panel would take its place.
        tab.temporary = false;
        // Only the source can be edited.
        tab.reading = Some(false);
        if ix == self.front && self.active {
            self.settle(window, cx);
            self.focus_content(window, cx);
        }
    }

    /// The file is only to read again, and shows what the disk has.
    fn lock(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        let edit = tab.edit.take();
        let saved = edit.filter(|edit| edit.unsaved).and_then(|e| e.saved);
        // The disk may not answer.
        if let (Shown::File(state, _), Some(saved)) = (&tab.shown, saved) {
            state.update(cx, |state, cx| {
                replace_text(state, saved.to_string(), window, cx)
            });
        }
        self.read_tab(ix, None, false, window, cx);
        if ix == self.front && self.active {
            self.focus_content(window, cx);
        }
        cx.notify();
    }

    /// After each change that the person makes, and after saving.
    fn on_edit(&mut self, path: &RelPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.find_tab(path, Version::Disk) else {
            return;
        };
        let tab = &mut self.tabs[ix];
        let (Shown::File(state, _), Some(edit)) = (&tab.shown, &mut tab.edit) else {
            return;
        };
        let text = state.read(cx).text().clone();
        let was = edit.unsaved;
        edit.unsaved = edit.saved.as_ref() != Some(&text);
        let (unsaved, waiting) = (edit.unsaved, edit.newer.is_some());
        tab.look_at_lines(&text.to_string(), window, cx);
        tab.mark_conflict(cx);
        if was && !unsaved {
            if waiting {
                // Without text to keep, the tab follows the disk again.
                self.check_disk(path, window, cx);
            }
            if ix == self.front {
                self.compare_front(window, cx);
            }
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// Looks again at a file that the person may edit.
    fn check_disk(&mut self, path: &RelPath, window: &mut Window, cx: &mut Context<Self>) {
        let (core, id, file) = (self.core.clone(), self.id, path.clone());
        let Some(ix) = self.find_tab(path, Version::Disk) else {
            return;
        };
        let Some(edit) = &mut self.tabs[ix].edit else {
            return;
        };
        // Saving looks at the disk when it ends. Until then, the file may be half written.
        if edit.saving {
            return;
        }
        edit.checking = cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let disk = edit::read(core, id, &file, &background).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.follow_disk(&file, disk, window, cx)
            });
        });
    }

    fn follow_disk(
        &mut self,
        path: &RelPath,
        disk: Result<OnDisk, Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.find_tab(path, Version::Disk) else {
            return;
        };
        let tab = &mut self.tabs[ix];
        let (Shown::File(_, problem), Some(edit)) = (&mut tab.shown, &mut tab.edit) else {
            return;
        };
        cx.notify();
        *problem = None;
        match disk {
            Err(e) => {
                edit.failed = None;
                *problem = Some(e);
            }
            Ok(disk) => {
                if edit.allowed.is_same_version(&disk.allowed) {
                    edit.newer = None;
                } else if edit.unsaved {
                    edit.failed = None;
                    edit.newer = Some(disk);
                } else {
                    self.use_disk(ix, disk, window, cx);
                }
            }
        }
    }

    /// The text of the disk takes the place of the one on the screen.
    fn use_disk(&mut self, ix: usize, disk: OnDisk, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.tabs[ix].edit {
            edit.allowed = disk.allowed;
        }
        let path = self.tabs[ix].path.clone();
        self.put(
            &path,
            Version::Disk,
            Ok(Content::Text(disk.text)),
            disk.formatted,
            window,
            cx,
        );
        if ix == self.front {
            self.compare_front(window, cx);
        }
    }

    /// Discards the text of the person for the version of the notice, or saves over it.
    fn choose_version(&mut self, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.front;
        let Some(edit) = self.tabs.get_mut(front).and_then(|t| t.edit.as_mut()) else {
            return;
        };
        // While it saves, the notice is about to change.
        if edit.saving {
            return;
        }
        let Some(disk) = edit.newer.take() else {
            return;
        };
        match over {
            true => {
                edit.allowed = disk.allowed;
                self.save_front(window, cx);
            }
            false => self.use_disk(front, disk, window, cx),
        }
        // The buttons go away.
        self.focus_content(window, cx);
        cx.notify();
    }

    pub fn save_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.front) else {
            return;
        };
        let path = tab.path.clone();
        if self.is_editing() == Some(true) {
            cx.spawn_in(window, async move |this, cx| {
                Self::save(&this, &path, cx).await
            })
            .detach();
        }
    }

    /// Saves a file, if it has text that was not. If it fails, the text stays like that, with the reason.
    pub async fn save(this: &WeakEntity<Self>, path: &RelPath, cx: &mut AsyncWindowContext) {
        let background = cx.background_executor().clone();
        let (core, mut allowed, text) = loop {
            let start = this.update(cx, |this, cx| {
                let ix = this.find_tab(path, Version::Disk)?;
                let tab = &mut this.tabs[ix];
                let (Shown::File(state, _), Some(edit)) = (&tab.shown, &mut tab.edit) else {
                    return None;
                };
                if !edit.unsaved {
                    return None;
                }
                if std::mem::replace(&mut edit.saving, true) {
                    return Some(None);
                }
                // What it read may be from before this.
                edit.checking = Task::ready(());
                let text = state.read(cx).text().clone();
                Some(Some((this.core.clone(), edit.allowed.clone(), text)))
            });
            match start {
                Ok(Some(Some(start))) => break start,
                // Another save did not end yet.
                Ok(Some(None)) => background.timer(SETTLE).await,
                _ => return,
            }
        };
        let saving = background.spawn(async move {
            let saved = core.save_file(&mut allowed, &text.to_string());
            (allowed, text, saved)
        });
        let (allowed, text, saved) = saving.await;
        let _ = this.update_in(cx, |this, window, cx| {
            let ix = this.find_tab(path, Version::Disk);
            let Some(edit) = ix.and_then(|ix| this.tabs[ix].edit.as_mut()) else {
                return;
            };
            edit.allowed = allowed;
            edit.saving = false;
            edit.failed = saved.err();
            match &edit.failed {
                None => {
                    edit.saved = Some(text);
                    edit.newer = None;
                }
                Some(Error::Incomplete(_)) => edit.saved = None,
                Some(_) => {}
            }
            this.on_edit(path, window, cx);
            // It says what is there now, if that is why the save failed.
            this.check_disk(path, window, cx);
            this.read_status(window, cx);
        });
    }

    /// Shows in the reading view the text that was not saved.
    fn preview(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix).filter(|t| t.edit.is_some()) else {
            return;
        };
        let Shown::File(state, _) = &tab.shown else {
            return;
        };
        let (path, text) = (tab.path.clone(), state.read(cx).text().to_string());
        cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let formatted = document::can_show(&path, &text, &background).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(ix) = this.find_tab(&path, Version::Disk)
                    && this.tabs[ix].edit.is_some()
                {
                    this.set_document(ix, &text, formatted, cx);
                    this.settle(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn row(
        &self,
        ix: usize,
        entry: &TreeEntry,
        selected: bool,
        view: Entity<Self>,
        focused: bool,
        cx: &App,
    ) -> ListItem {
        let muted = cx.theme().muted_foreground;
        let indent = px(tree_icon(entry.depth()));
        let row = ListItem::new(ix)
            .selected(selected)
            .when(selected && focused, |row| row.shadow(inner_ring(cx)))
            .py_0()
            .px_0()
            .rounded(px(9.));
        // The lines go from the top to the bottom of the row, to meet the ones of the next.
        let line = h_flex().relative().h(px(32.)).pl(indent).pr_2().gap_2();
        let label = div()
            .min_w_0()
            .truncate()
            .text_size(px(13.5))
            .child(entry.item().label.clone());
        let Some(node_ix) = node_index(&entry.item().id) else {
            return row.child(line.child(label.italic().text_color(muted)));
        };
        let node = &self.nodes[node_ix];
        let line = line.children(branches(&node.more, cx));
        let entry_shown = &node.entry;
        let (file_icon, file_color) = icons::of(&entry_shown.name, cx.theme());
        let (icon, note) = match entry_shown.kind {
            Kind::Folder if entry.is_expanded() => (Icon::new(IconName::FolderOpen), None),
            Kind::Folder => (Icon::new(IconName::Folder), None),
            Kind::File | Kind::Special => (Icon::new(file_icon), None),
            Kind::LinkToFile => (Icon::new(file_icon), Some(text::link())),
            Kind::LinkToFolder => (Icon::new(IconName::Folder), Some(text::link())),
            Kind::LinkOutside => (
                Icon::new(IconName::ExternalLink),
                Some(text::link_outside()),
            ),
            Kind::LinkBroken => (
                Icon::new(IconName::TriangleAlert),
                Some(text::link_broken()),
            ),
        };
        let note = note.map(|n| div().flex_none().text_xs().text_color(muted).child(n));
        let color = match entry_shown.kind {
            _ if entry_shown.ignored => muted,
            Kind::Folder | Kind::LinkToFolder => cx.theme().blue,
            Kind::LinkOutside | Kind::LinkBroken => cx.theme().foreground,
            _ => file_color,
        };
        row.child(
            line.when(entry_shown.ignored, |row| row.text_color(muted))
                .child(icon.size_4().flex_none().text_color(color))
                .child(label.when(selected, |label| label.font_semibold()))
                .children(note),
        )
        .on_click(move |_, window, cx| {
            view.update(cx, |view, cx| view.open_node(node_ix, window, cx))
        })
    }

    fn tab_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let names: Vec<_> = self.tabs.iter().map(|t| t.path.name()).collect();
        let muted = cx.theme().muted_foreground;
        let tab = |(ix, tab): (usize, &FileTab)| {
            let (name, path) = (&names[ix], tab.path.to_string());
            // Not the changes of the same file.
            let mut others = self
                .tabs
                .iter()
                .zip(&names)
                .filter(|(t, _)| t.path != tab.path);
            let repeated = others.any(|(_, n)| n == name);
            let label = match path.rsplit('/').nth(1).filter(|_| repeated) {
                Some(folder) => text::file_in(name, folder),
                None => name.clone(),
            };
            let label = match tab.version {
                Version::Disk => label,
                Version::At(commit) => text::at_commit(&label, commit),
                Version::Changes(versions) => text::changes_of(&label, versions),
            };
            let (front, temporary) = (self.front == ix, tab.temporary);
            // Ctrl+W is the one for the keyboard, so Tab does not stop at each of these.
            let close = Button::new(("close", ix))
                .ghost()
                .size(px(20.))
                .p_0()
                .rounded(px(6.))
                .tab_stop(false)
                .child(Icon::new(IconName::Close).size(px(13.)).text_color(muted))
                .tooltip(text::close_file(&label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Or the click would also go to the tab under the button.
                    cx.stop_propagation();
                    this.close_tab(ix, window, cx)
                }));
            let rest = label.strip_prefix(&**name).unwrap_or("").to_string();
            let ring = inner_ring(cx);
            let state = tab.edit.as_ref().map(|edit| match edit.unsaved {
                true => (text::unsaved(), icons::IconName::CircleDot),
                false => (text::editing(), icons::IconName::Pencil),
            });
            let (label, path) = match state {
                Some((state, _)) => (format!("{label}, {state}"), format!("{path}\n{state}")),
                None => (label, path),
            };
            Tab::new(ix)
                .selected(front)
                .accessibility_label(label)
                .set_position(ix + 1, self.tabs.len())
                .flex_none()
                .max_w(px(240.))
                .h(px(34.))
                .pl_3()
                .pr_1p5()
                .gap_2()
                .rounded(px(10.))
                .text_size(px(13.))
                .line_height(px(18.))
                .map(|tab| match front {
                    true => tab.bg(cx.theme().muted),
                    false => tab
                        .text_color(muted)
                        .hover(|tab| tab.text_color(cx.theme().foreground)),
                })
                .focus_visible(move |tab| tab.shadow(ring))
                .child(icons::file(name, cx.theme()))
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .when(front, |name| name.font_semibold())
                                .when(temporary, |name| name.italic())
                                .child(name.clone()),
                        )
                        .when(!rest.is_empty(), |tab| {
                            let rest = rest.trim_start().to_string();
                            tab.child(div().flex_none().text_color(muted).child(rest))
                        }),
                )
                .children(state.map(|(_, icon)| Icon::new(icon).size(px(13.)).flex_none()))
                .child(close)
                .tooltip(move |window, cx| {
                    let text = match temporary {
                        true => text::temporary_tab(&path),
                        false => path.clone(),
                    };
                    Tooltip::new(text).build(window, cx)
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.tabs[ix].temporary &= event.click_count() < 2;
                    if ix != this.front {
                        this.leave_place(cx);
                    }
                    this.bring(ix, window, cx);
                    this.focus_content(window, cx);
                }))
        };
        Tabs::new("tabs")
            .flex()
            .flex_none()
            .gap_1()
            .px_2()
            .pt_2()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children(self.tabs.iter().enumerate().map(tab))
    }

    /// What shows without the folder.
    fn missing(&self, why: &Error, again: bool, cx: &Context<Self>) -> gpui::Div {
        let name = self.name();
        let (title, body) = match why {
            Error::NotFound => {
                let folder = self.core.folder(self.id);
                (
                    text::folder_not_found().into(),
                    text::folder_was_at(&name, &folder, again),
                )
            }
            e => (text::cannot_open(Some(&name)), text::error(e)),
        };
        let buttons = h_flex()
            .gap_2()
            .child(
                Button::new("try-again")
                    .primary()
                    .label(text::try_again())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.find_folder(true, window, cx)),
                    ),
            )
            .child(
                Button::new("remove")
                    .label(text::remove_project())
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(CloseProject), cx)),
            );
        message(title, body, cx).child(buttons)
    }

    /// What to do without an open file.
    fn no_file(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let offer = |id: &'static str, name: &'static str, action: &dyn Action| {
            let run = action.boxed_clone();
            Button::new(id)
                .ghost()
                .w(px(300.))
                .h(px(40.))
                .px_3()
                .rounded(px(10.))
                .border_1()
                .border_color(cx.theme().border)
                .accessibility_label(name)
                .on_click(move |_, window, cx| window.dispatch_action(run.boxed_clone(), cx))
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .text_size(px(13.5))
                        .child(name)
                        .children(shortcut(action, window, cx)),
                )
        };
        let has_tree = self.side == Side::Files && !self.side_hidden;
        let hint = if has_tree { text::no_file_hint() } else { "" };
        message(text::no_file(), hint, cx).child(
            v_flex()
                .pt_3()
                .gap_2()
                .child(offer("offer-file", text::go_to_file(), &GoToFile))
                .child(offer(
                    "offer-search",
                    text::search_project(),
                    &SearchProject,
                ))
                .when(self.side_hidden, |offers| {
                    offers.child(offer("offer-side", text::show_side(), &ToggleSide))
                }),
        )
    }

    /// `roomy` when there is room for more than the text.
    fn content(&self, roomy: bool, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let Some(tab) = self.tabs.get(self.front) else {
            return self.no_file(window, cx);
        };
        let (name, settings) = (tab.path.name(), self.core.settings());
        let view = cx.weak_entity();
        let on_link = move |address: &str, window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| view.follow(address, window, cx));
        };
        let last_content = |e: &Error| {
            let text = match tab.is_unsaved() {
                true => format!("{} {}", text::error(e), text::text_kept()),
                false => format!("{} {}", text::last_content(), text::error(e)),
            };
            banner(Alert::warning("last-content", text), cx)
        };
        match &tab.shown {
            _ if tab.in_conflict && matches!(tab.version, Version::Changes(_)) => {
                let path = tab.path.clone();
                let open = cx.listener(move |this, _, window, cx| {
                    this.open_file(path.clone(), None, true, window, cx)
                });
                message(
                    text::diff_in_conflict(&name),
                    text::diff_in_conflict_hint(),
                    cx,
                )
                .child(
                    Button::new("view-file")
                        .label(text::view_file())
                        .on_click(open),
                )
            }
            Shown::Nothing => div(),
            Shown::Problem(e @ (Error::Large(_) | Error::ManyChanges { .. })) => {
                let (title, open) = match e {
                    Error::Large(_) => (text::large_file(&name), text::open_anyway()),
                    _ => (text::large_diff(&name), text::show_diff()),
                };
                message(title, text::error(e), cx).child(
                    Button::new("open-anyway")
                        .label(open)
                        .on_click(cx.listener(|this, _, window, cx| this.open_anyway(window, cx))),
                )
            }
            Shown::Problem(e) => message(text::cannot_open(Some(&name)), text::error(e), cx),
            Shown::Diff(diff) => {
                let find = tab.find.as_ref().map(|find| find.read(cx));
                let found = find.map_or(vec![], |find| find.diff_marks());
                let show = cx.listener(|this, _, window, cx| this.toggle_spaces(window, cx));
                let show = Button::new("show-spaces").on_click(show);
                diff.view(&name, &settings, found, show, cx)
            }
            Shown::Image(picture, problem) => v_flex()
                .size_full()
                .children(problem.as_ref().map(last_content))
                .child(picture.read(cx).view(name)),
            Shown::File(_, problem) if tab.draws() => v_flex()
                .size_full()
                .children(problem.as_ref().map(last_content))
                .children(self.edit_notice(tab, cx))
                .children(tab.drawing.as_ref().and_then(|drawing| {
                    Some(match drawing.shown.as_ref()? {
                        Ok(picture) => picture.read(cx).view(name).into_any_element(),
                        Err(e) => message(text::cannot_open(Some(&name)), text::error(e), cx)
                            .into_any_element(),
                    })
                })),
            Shown::File(state, problem) => v_flex()
                .size_full()
                .children(problem.as_ref().map(last_content))
                .children(self.edit_notice(tab, cx))
                .map(|file| match tab.document(&settings) {
                    Some(document) => file
                        .children(tab.not_opened.as_ref().map(|address| {
                            let close = cx.listener(|this, _, window, cx| {
                                this.tabs[this.front].not_opened = None;
                                this.focus_content(window, cx);
                                cx.notify();
                            });
                            let text = text::not_opened(address);
                            warning("not-opened", text, |alert| alert.on_close(close), cx)
                        }))
                        .children(blocked_images(document, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .font_features(settings::font_features(&settings))
                                .when_some(
                                    settings::installed_font(&settings.document_font, cx),
                                    |document, font| document.font_family(font),
                                )
                                .child(document.view(&settings, on_link, cx)),
                        ),
                    None => file
                        .when(
                            tab.version == Version::Disk
                                && tab.document.is_none()
                                && document::is_markdown(&name),
                            |file| {
                                file.child(banner(
                                    Alert::info("only-source", text::only_source()),
                                    cx,
                                ))
                            },
                        )
                        .when(tab.in_conflict, |file| {
                            let text = match tab.conflict_lines.is_empty() {
                                true => text::conflict_without_lines(),
                                false => text::conflict(),
                            };
                            file.child(warning("conflict", text.into(), |alert| alert, cx))
                        })
                        .when(settings.wrap_lines && tab.long_line, |file| {
                            file.child(banner(Alert::info("not-wrapped", text::not_wrapped()), cx))
                        })
                        .children(
                            (tab.blame.as_ref().filter(|_| !tab.is_unsaved()))
                                .map(|blame| blame.bar(state.read(cx), cx)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .pt(px(2.))
                                .px_2()
                                .flex()
                                // The commits are on the left, and are drawn after the text.
                                .flex_row_reverse()
                                .child(
                                    div().flex_1().min_w_0().h_full().child(
                                        Editor::new(state)
                                            .readonly(tab.edit.is_none())
                                            .appearance(false)
                                            .line_height(settings::line_height(&settings))
                                            .font_features(settings::font_features(&settings))
                                            .h(relative(1.)),
                                    ),
                                )
                                .children(
                                    (tab.blame.as_ref().filter(|_| roomy && !tab.is_unsaved()))
                                        .map(|blame| blame.column(state, cx)),
                                ),
                        ),
                }),
        }
    }

    /// What the person has to know, or to choose, about the editing of the file.
    fn edit_notice(&self, tab: &FileTab, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some(e) = &tab.not_allowed {
            let close = cx.listener(|this, _, window, cx| {
                this.tabs[this.front].not_allowed = None;
                this.focus_content(window, cx);
                cx.notify();
            });
            let notice = warning(
                "not-allowed",
                text::cannot_edit(e),
                |alert| alert.on_close(close),
                cx,
            );
            return Some(notice);
        }
        let edit = tab.edit.as_ref()?;
        if edit.newer.is_some() {
            let button = |id: &'static str, name, over| {
                let choose =
                    cx.listener(move |this, _, window, cx| this.choose_version(over, window, cx));
                Button::new(id).small().label(name).on_click(choose)
            };
            let buttons = [
                button("reload", text::reload(), false),
                button("save-over", text::save_over(), true),
            ];
            let notice = notice("newer", text::changed_on_disk().into(), buttons, cx);
            return Some(notice);
        }
        let text = text::not_saved_file(edit.failed.as_ref()?);
        Some(warning("not-saved", text, |alert| alert, cx))
    }
}

pub fn has_long_line(text: &str) -> bool {
    text.split('\n').any(|line| line.len() > MAX_LINE_BYTES)
}

/// Looks for an image in a file that is not a text.
fn content(
    core: &Core,
    project: ProjectId,
    file: &RelPath,
    read: Result<String, Error>,
    svg: SvgRenderer,
) -> Result<Content, Error> {
    match read {
        Ok(text) => Ok(Content::Text(text)),
        Err(e @ (Error::Binary | Error::UnsupportedEncoding)) => {
            match images::read(core, project, file, svg) {
                Err(Error::Binary) => Err(e),
                image => image.map(Content::Image),
            }
        }
        Err(e) => Err(e),
    }
}

async fn can_show(
    file: &RelPath,
    read: &Result<Content, Error>,
    background: &BackgroundExecutor,
) -> bool {
    match read {
        Ok(Content::Text(text)) => document::can_show(file, text, background).await,
        _ => false,
    }
}

/// A notice above the file. The yellow of GPUI Kit is hard to read on white.
pub fn banner(alert: Alert, cx: &App) -> Alert {
    alert.banner().text_color(cx.theme().foreground)
}

/// `more` adds to the banner. The driver of the tests does not see the alert, only what is around it.
fn warning(
    id: &'static str,
    text: String,
    more: impl FnOnce(Alert) -> Alert,
    cx: &App,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(text.clone())
        .child(more(banner(Alert::warning("alert", text), cx)))
        .into_any_element()
}

/// A notice above the file, with something to choose.
fn notice(
    id: &'static str,
    text: String,
    buttons: impl IntoIterator<Item = Button>,
    cx: &App,
) -> AnyElement {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Group)
        .aria_label(text.clone())
        .flex_none()
        .gap_3()
        .px_4()
        .py_2()
        .text_sm()
        .bg(cx.theme().muted)
        .child(div().flex_1().min_w_0().child(text))
        .children(buttons)
        .into_any_element()
}

/// Offers to load the images of other sites.
fn blocked_images(document: &Document, cx: &Context<ProjectView>) -> Option<impl IntoElement> {
    let sites = document.blocked_sites(cx);
    if sites.is_empty() {
        return None;
    }
    let text = text::blocked_images(sites);
    let load = cx.listener(|this, _, window, cx| {
        if let Some(document) = this.document() {
            document.load_images(cx);
        }
        // The button goes away.
        this.focus_content(window, cx);
    });
    let button = Button::new("load-images")
        .small()
        .label(text::load_images())
        .on_click(load);
    Some(notice("blocked-images", text, [button], cx))
}

pub fn message(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    cx: &App,
) -> gpui::Div {
    let body = body.into();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .px_6()
        .text_center()
        .child(div().text_lg().child(title.into()))
        .when(!body.is_empty(), |message| {
            message.child(div().text_color(cx.theme().muted_foreground).child(body))
        })
}

fn tab_size(settings: &Settings) -> TabSize {
    TabSize {
        tab_size: settings.tab_width.into(),
        hard_tabs: false,
    }
}

/// The text at the top of the page. It stays there when a line takes another height or more rows.
#[derive(Clone, PartialEq)]
pub struct Top {
    at: BufferPoint,
    /// How much of its row is above the page, from 0 to 1.
    hidden: f64,
}

impl Default for Top {
    fn default() -> Self {
        Self {
            at: BufferPoint::new(0, 0),
            hidden: 0.,
        }
    }
}

impl Top {
    fn of(state: &EditorState, scroll: Pixels, line_height: Pixels) -> Self {
        let rows = f64::from(-scroll / line_height).max(0.);
        let row = DisplayPoint::new(rows as usize, 0);
        Self {
            at: state.display_map().display_pos_to_buffer_pos(row),
            hidden: rows.fract(),
        }
    }

    fn scroll(&self, state: &EditorState, settings: &Settings) -> f64 {
        let row = state.display_map().buffer_pos_to_display_pos(self.at).row;
        let line_height = f64::from(settings::line_height(settings));
        -(row as f64 + self.hidden) * line_height
    }
}

/// Puts the new text without moving the page, and leaves the cursor in the same line and column.
fn replace_text(
    state: &mut EditorState,
    text: String,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    if state.value() == text {
        return;
    }
    let (scroll, cursor) = (state.scroll_offset(), state.cursor_position());
    state.set_value(text, window, cx);
    // `set_cursor_position` would also take the keyboard from the tree.
    let cursor = state.text().position_to_offset(&cursor);
    state.set_selected_range(cursor..cursor, cx);
    state.set_scroll_offset(scroll, cx);
}

/// Scrolls to a line, or to a result and highlights it. The file may have changed after the search.
fn go_to_place(
    state: Entity<EditorState>,
    mark: Option<TextDecorationCollection>,
    find: Option<Entity<FindBar>>,
    place: Place,
    window: &mut Window,
) {
    // The editor only scrolls after it is drawn once.
    after_drawing(window, move |window, cx| {
        let keep = window.focused(cx);
        let (line, columns, term, match_case) = match place {
            Place::Result {
                line,
                columns,
                term,
                match_case,
                ..
            } => (line, columns, term, match_case),
            Place::Line(Line { line, column }) => {
                state.update(cx, |state, cx| {
                    let text = state.text().slice_line(line as usize).to_string();
                    let end = text.trim_end_matches('\r').chars().count();
                    let column = column.min(end as u32);
                    state.set_cursor_position(Position::new(line, column), window, cx);
                });
                if let Some(keep) = keep {
                    keep.focus(window, cx);
                }
                return;
            }
        };
        let (start, found) = state.update(cx, |state, cx| {
            let size = state.text().len();
            let line = state.text().line_start_offset(line).min(size);
            let [start, end] = [columns.start, columns.end].map(|c| line + c);
            // This scrolls, and also takes the keyboard.
            let cursor = state.text().offset_to_position(start.min(size));
            state.set_cursor_position(cursor, window, cx);
            let found = start.min(size)..end.min(size);
            state.set_selected_range(found.clone(), cx);
            (start, found)
        });
        if let Some(mark) = mark {
            let style = HighlightStyle {
                background_color: Some(cx.theme().warning.opacity(0.4)),
                ..Default::default()
            };
            mark.set(vec![TextDecoration::new(found, style)], cx);
        }
        if let Some(keep) = keep {
            keep.focus(window, cx);
        }
        // Highlights every match. The current one starts as the first on the screen, so by now this one
        // is only a few away, even in a file with many.
        after_drawing(window, move |window, cx| {
            if let Some(find) = find {
                return find.update(cx, |find, cx| {
                    find.show_result(term, match_case, start, window, cx)
                });
            }
            state.update(cx, |state, cx| {
                state.set_search_query("", !match_case, cx);
                state.set_search_query(term, !match_case, cx);
                let matcher = &state.search_session().matcher;
                let (now, all) = (matcher.current_match_index(), matcher.matched_ranges());
                // Its search ignores the case only in ASCII, so it may miss this one.
                if let Ok(this) = all.binary_search_by_key(&start, |m| m.start) {
                    for _ in now..this {
                        state.next_search_match(cx);
                    }
                    for _ in this..now {
                        state.previous_search_match(cx);
                    }
                }
            });
        });
    });
}

pub fn after_drawing(window: &mut Window, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    // A function for the next frame runs before it is drawn.
    window.on_next_frame(|window, _| {
        window.on_next_frame(f);
        window.refresh();
    });
}

/// The editor counts and highlights the matches while someone types, but only scrolls to one with Enter,
/// and Enter goes to the second.
fn show_first_match(state: &Entity<EditorState>, cx: &mut App) {
    let mut last = (String::new(), true);
    cx.observe(state, move |state, cx| {
        let search = state.read(cx).search_session();
        let now = (search.query.clone(), search.case_insensitive);
        if !search.is_active() || now == last {
            return;
        }
        last = now;
        state.update(cx, |state, cx| {
            // There is no call to scroll to the current match, so this leaves it and comes back.
            state.next_search_match(cx);
            state.previous_search_match(cx);
        });
    })
    .detach();
}

/// The one of GPUI Kit is always there, next to the edge of the sheet. This comes only with the mouse.
fn divider(handle: &ResizeHandleContext, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let color = match handle.state() {
        ResizeHandleState::Idle => gpui::transparent_black(),
        _ => cx.theme().ring,
    };
    let line = div().flex_none().w(px(1.)).h_full().bg(color);
    Some(line.into_any_element())
}

/// Where the icon of a row of the tree starts. The first folder gives more room to its lines than the
/// ones in it, or a deep project would leave none for the names.
fn tree_icon(depth: usize) -> f32 {
    match depth {
        0 => 10.,
        _ => 47. + 24. * (depth - 1) as f32,
    }
}

/// The lines from the folders above to a row, like the ones in the icon of the app.
fn branches(more: &[bool], cx: &App) -> impl Iterator<Item = gpui::Div> {
    let color = cx.theme().sidebar_border;
    // From the middle of the icon of the folder.
    let line = move |level: usize| {
        let line = div().absolute().top_0().border_color(color).border_l_2();
        line.left(px(tree_icon(level) + 7.))
    };
    let last = more.len().checked_sub(1);
    let down = more.iter().enumerate().filter(|(_, more)| **more);
    let down = down.map(move |(level, _)| line(level).h_full());
    let turn = last.map(|level| {
        let width = tree_icon(level + 1) - tree_icon(level) - 13.;
        line(level).h(relative(0.5)).w(px(width.min(14.)))
    });
    down.chain(turn.map(|turn| turn.border_b_2().rounded_bl(px(9.))))
}

/// Rows that only show a message have no node.
fn node_index(id: &SharedString) -> Option<usize> {
    id.parse().ok()
}

impl Render for ProjectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Folder::Missing { why, again } = &self.folder {
            let missing = self.missing(why, *again, cx);
            let missing = sheet(cx).child(missing);
            return div().size_full().track_focus(&self.focus).child(missing);
        }
        let view = cx.entity();
        let border = cx.theme().border;
        // Shows which panel has the keyboard, only for who is using it.
        let ring = |focused: bool| match focused && window.last_input_was_keyboard() {
            true => cx.theme().ring,
            false => gpui::transparent_black(),
        };
        let tree_focused =
            self.tree.focus_handle(cx).is_focused(window) && window.last_input_was_keyboard();
        let nothing_selected = self.tree.read(cx).selected_index().is_none();
        let content_focus = self.content_focus(cx);
        let file_ring = ring(content_focus != self.content && content_focus.is_focused(window));
        let divider_ring = ring(self.divider.is_focused(window));
        // Without room for everything, the name of the file and the other buttons stay.
        let side = match self.side_hidden {
            true => px(0.),
            false => self
                .shared
                .panels
                .read(cx)
                .sizes()
                .first()
                .copied()
                .unwrap_or(SIDE_WIDTH),
        };
        let content_width = window.viewport_size().width - side;
        let roomy = content_width >= px(700.);
        let bar = self.tabs.get(self.front).map(|tab| {
            let is_file = tab.version == Version::Disk;
            let has_blame = self.head.is_some() && self.text().is_some();
            let (name, full) = (tab.path.name(), tab.path.to_string());
            let folder = full.strip_suffix(&name).unwrap_or("");
            let folder = folder.trim_end_matches('/').to_string();
            let muted = cx.theme().muted_foreground;
            let commit = self.diff().and_then(DiffView::commit);
            // The names of the buttons go away before the path is cut.
            let mut path_width =
                text_width(&name, px(13.5), FontWeight::SEMIBOLD, window) + px(16.);
            if roomy && !folder.is_empty() {
                path_width +=
                    text_width(&folder, px(13.5), FontWeight::NORMAL, window) + px(13. + 2. * 6.);
            }
            let history_width = named_width(text::history(), window);
            let version_width = named_width(text::view_version(), window);
            let spaces_width = named_width(text::ignore_spaces(), window);
            let has_spaces = matches!(tab.version, Version::Changes(_)) && !tab.in_conflict;
            let mut wanted = path_width + px(6.) + history_width;
            if commit.is_some() {
                wanted += version_width;
            }
            let icon_width = px(32.);
            // This one loses its name before the others.
            let mut spaces_named = false;
            if has_spaces {
                spaces_named = roomy && wanted + spaces_width <= self.bar_room;
                wanted += icon_width;
            }
            let named = roomy && wanted <= self.bar_room;
            let version_now = match (commit, named) {
                (None, _) => px(0.),
                (Some(_), true) => version_width,
                (Some(_), false) => icon_width,
            };
            let spaces_now = match (has_spaces, spaces_named) {
                (false, _) => px(0.),
                (true, true) => spaces_width,
                (true, false) => icon_width,
            };
            let this = view.clone();
            let measure = sized(move |size, window, cx| {
                let room = size.width + version_now + spaces_now;
                if this.read(cx).bar_room != room {
                    window.on_next_frame(move |_, cx| {
                        this.update(cx, |this, cx| {
                            this.bar_room = room;
                            cx.notify();
                        })
                    });
                }
            });
            let path = h_flex()
                .min_w_0()
                .gap_1p5()
                .when(roomy && !folder.is_empty(), |path| {
                    path.child(div().min_w_0().truncate().text_color(muted).child(folder))
                        .child(
                            Icon::new(IconName::ChevronRight)
                                .size(px(13.))
                                .flex_none()
                                .text_color(muted),
                        )
                })
                .child(div().min_w_0().truncate().font_semibold().child(name));
            let copy = Button::new("copy-path")
                .ghost()
                .flex_shrink(1.)
                .min_w_0()
                .h(px(32.))
                .px_2()
                .rounded(px(9.))
                .accessibility_label(full.clone())
                .tooltip_with_action(text::copy_path(), &CopyPath, None)
                .on_click(|_, window, cx| window.dispatch_action(Box::new(CopyPath), cx))
                .child(path);
            let path = h_flex()
                .relative()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .child(measure)
                .child(copy)
                // Without Git there are no commits.
                .children(self.head.is_some().then(|| {
                    let file = tab.path.clone();
                    let show = cx.listener(move |this, _, window, cx| {
                        this.show_history(file.clone(), window, cx)
                    });
                    let icon = icons::IconName::FileClock;
                    let width = named.then_some(history_width);
                    named_button("file-history", icon, text::history(), width, cx)
                        .accessibility_label(text::file_history())
                        .tooltip(text::file_history())
                        .on_click(show)
                }));
            h_flex()
                .flex_none()
                .pl_3()
                .pr_3()
                .h(px(52.))
                .gap(px(10.))
                .text_size(px(13.5))
                .border_b_1()
                .border_color(border)
                .child(path)
                .children(
                    self.diff()
                        .filter(|diff| content_width >= px(800.) && diff.has_lines())
                        .map(|diff| {
                            // F7 is the one for the keyboard, so Tab does not stop here.
                            let go =
                                |id: &'static str, icon| icon_button(id, icon, cx).tab_stop(false);
                            h_flex()
                                .flex_none()
                                .child(div().pr(px(10.)).child(diff.amount(cx)))
                                .child(
                                    go("previous-change", IconName::ArrowUp)
                                        .tooltip_with_action(
                                            text::previous_change(),
                                            &PreviousChange,
                                            None,
                                        )
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(Box::new(PreviousChange), cx)
                                        }),
                                )
                                .child(
                                    go("next-change", IconName::ArrowDown)
                                        .tooltip_with_action(text::next_change(), &NextChange, None)
                                        .on_click(|_, window, cx| {
                                            window.dispatch_action(Box::new(NextChange), cx)
                                        }),
                                )
                        }),
                )
                .children((tab.document.is_some() || tab.is_svg()).then(|| {
                    let is_svg = tab.is_svg();
                    let source = match is_svg {
                        true => !tab.draws(),
                        false => !tab.reads(&self.core.settings()),
                    };
                    let choose = cx.listener(|this, ix: &usize, window, cx| {
                        this.set_reading(*ix == 0, window, cx);
                        this.focus_content(window, cx);
                    });
                    let formatted = match is_svg {
                        true => text::image(),
                        false => text::reading(),
                    };
                    let names = [formatted, text::source()];
                    let behind = cx.theme().muted;
                    segments("reading", names, Some(source.into()), behind, choose, cx)
                }))
                .children(self.diff().filter(|diff| diff.has_lines()).map(|diff| {
                    let split = diff.is_split(cx);
                    let choose = cx.listener(|this, ix: &usize, window, cx| {
                        let settings = this.core.settings();
                        let tab = this.tabs.get_mut(this.front);
                        if let Some(Shown::Diff(diff)) = tab.map(|tab| &mut tab.shown) {
                            diff.set_split(*ix == 1, &settings, cx);
                        }
                        this.focus_content(window, cx);
                    });
                    let names = [text::unified(), text::side_by_side()];
                    let behind = cx.theme().muted;
                    segments("format", names, Some(split.into()), behind, choose, cx)
                }))
                .when(has_spaces, |bar| {
                    let toggle = cx.listener(|this, _, window, cx| this.toggle_spaces(window, cx));
                    let (icon, name) = (icons::IconName::Space, text::ignore_spaces());
                    let width = spaces_named.then_some(spaces_width);
                    let button = named_button("ignore-spaces", icon, name, width, cx)
                        .accessibility_label(name)
                        .tooltip(text::ignore_spaces_hint())
                        .on_click(toggle);
                    bar.child(toggled(button, self.ignore_spaces, cx))
                })
                .children(self.diff().filter(|diff| diff.has_file()).map(|_| {
                    let path = tab.path.clone();
                    let open = cx.listener(move |this, _, window, cx| {
                        this.open_file(path.clone(), None, true, window, cx)
                    });
                    text_button("view-file", text::view_file(), cx).on_click(open)
                }))
                .children(commit.map(|commit| {
                    let path = tab.path.clone();
                    let open = cx.listener(move |this, _, window, cx| {
                        this.open_at(path.clone(), commit, window, cx)
                    });
                    let icon = icons::IconName::GitCommitHorizontal;
                    let width = named.then_some(version_width);
                    named_button("view-version", icon, text::view_version(), width, cx)
                        .accessibility_label(text::view_version())
                        .tooltip(text::view_version_hint(commit))
                        .on_click(open)
                }))
                // The document has no lines, and without Git nobody knows who wrote them.
                .when(has_blame, |bar| {
                    let is_on = tab.blame.is_some();
                    let toggle = cx.listener(|this, _, window, cx| {
                        this.toggle_blame(cx);
                        // The arrows go through the lines.
                        this.focus_content(window, cx);
                    });
                    let can = !tab.is_unsaved();
                    let button = text_button_if(can, "blame", text::blame(), cx).on_click(toggle);
                    bar.child(toggled(button, is_on, cx))
                })
                .when_some(
                    (self.unstaged.get(&tab.path)).filter(|_| is_file),
                    |bar, from| {
                        let (path, from) = (tab.path.clone(), from.clone());
                        let open = cx.listener(move |this, _, window, cx| {
                            this.open_diff(
                                path.clone(),
                                from.clone(),
                                Versions::Local(Group::Unstaged),
                                true,
                                window,
                                cx,
                            )
                        });
                        bar.child(
                            text_button("view-changes", text::view_changes(), cx).on_click(open),
                        )
                    },
                )
        });
        let content = v_flex()
            .size_full()
            .track_focus(&self.content)
            .when(!self.tabs.is_empty(), |c| c.child(self.tab_bar(cx)))
            .children(bar)
            .children(
                (self.tabs.get(self.front))
                    .and_then(|tab| tab.find.clone())
                    .filter(|find| find.read(cx).is_open() && self.find_place().is_some()),
            )
            .child(
                div()
                    // In both, but Tab stays in the text that the person may edit.
                    .key_context(
                        match self.is_editing() == Some(true) && self.text().is_some() {
                            true => "Editing",
                            false => "Reading",
                        },
                    )
                    .on_action(|_: &NextPanel, window, cx| window.focus_next(cx))
                    .on_action(|_: &PreviousPanel, window, cx| window.focus_prev(cx))
                    .flex_1()
                    .min_h_0()
                    // The corners of the sheet do not cut what is inside it.
                    .mb_1p5()
                    .border_1()
                    .border_color(file_ring)
                    .child(self.content(roomy, window, cx)),
            );
        let content = sheet(cx).child(content);
        let side = match self.side {
            Side::Search => div()
                .size_full()
                .font_features(settings::font_features(&self.core.settings()))
                .child(self.search_panel(window, cx))
                .into_any_element(),
            Side::History => self.history_panel(window, cx).into_any_element(),
            Side::Changes => self.changes.clone().into_any_element(),
            Side::Files => div()
                .id("files")
                .aria_label(text::files())
                .size_full()
                .rounded(px(9.))
                .when(tree_focused && nothing_selected, |list| {
                    list.shadow(inner_ring(cx))
                })
                .capture_action(cx.listener(Self::on_confirm))
                .child(
                    tree(&self.tree, move |ix, entry, selected, _, cx| {
                        view.read(cx)
                            .row(ix, entry, selected, view.clone(), tree_focused, cx)
                    })
                    .size_full(),
                )
                .into_any_element(),
        };
        let choose = cx.listener(|this, ix: &usize, window, cx| {
            this.side = Side::ALL[*ix].0;
            this.show_in_tree(cx);
            if this.side == Side::History {
                let history = this.history_panel(window, cx);
                history.update(cx, |history, cx| history.refresh(window, cx));
            }
            cx.notify();
        });
        let names = Side::ALL.map(|(_, name)| name());
        let behind = cx.theme().tab_bar_segmented;
        let tabs = segments("side", names, Some(self.side as usize), behind, choose, cx);
        div().size_full().track_focus(&self.focus).child(
            h_resizable("panels")
                .with_state(&self.shared.panels)
                .with_handle_appearance(Rc::new(divider))
                .child(
                    resizable_panel()
                        .visible(!self.side_hidden)
                        .size(SIDE_WIDTH)
                        .size_range(px(160.)..px(600.))
                        .child(
                            v_flex()
                                .size_full()
                                .relative()
                                // It comes first so that Tab goes from the tree straight to the tabs of the files.
                                .child(
                                    div()
                                        .id("divider")
                                        .aria_label(text::divider())
                                        .track_focus(&self.divider)
                                        .on_key_down(cx.listener(Self::on_divider_key))
                                        .absolute()
                                        .top_0()
                                        .right_0()
                                        .h_full()
                                        .w(px(3.))
                                        .bg(divider_ring),
                                )
                                .child(div().pt_1().pb_3().pl_1().pr_3().child(tabs.w_full()))
                                .child(div().flex_1().min_h_0().pl_1().pr_3().child(side)),
                        ),
                )
                .child(resizable_panel().child(content)),
        )
    }
}

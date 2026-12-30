//! The editing of a file that the person allowed, and the question before losing text that was not saved
//! (docs/spec.md, section 4.10).

use crate::project::ProjectView;
use crate::{document, text};
use gpui::prelude::*;
use gpui::{App, BackgroundExecutor, Entity, Subscription, Task, Window};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::Rope;
use readtree_core::{Allowed, Core, Error, ProjectId, RelPath};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// Of one tab, while the person may edit its file.
pub struct Editing {
    pub allowed: Allowed,
    /// The app is saving the file now, with a copy of `allowed`.
    pub saving: bool,
    /// The text of the last save. `None` after one that stopped in the middle: no text is the one of the disk.
    pub saved: Option<Rope>,
    pub unsaved: bool,
    /// What another program left on the disk, which the notice offers. Saving over is only for this version.
    pub newer: Option<OnDisk>,
    /// Why the last save failed.
    pub failed: Option<Error>,
    /// The lines of the file start with tabs, so the Tab key adds one too.
    pub hard_tabs: bool,
    /// Dropping it stops looking at the disk.
    pub checking: Task<()>,
    pub _changes: Subscription,
}

/// A file as it is now, with the permission to save over it.
pub struct OnDisk {
    pub allowed: Allowed,
    pub text: String,
    /// It may show as a document.
    pub formatted: bool,
}

pub async fn read(
    core: Arc<Core>,
    id: ProjectId,
    file: &RelPath,
    background: &BackgroundExecutor,
) -> Result<OnDisk, Error> {
    let path = file.clone();
    let read = background.spawn(async move { core.allow(id, &path) });
    let (allowed, text) = read.await?;
    let formatted = document::can_show(file, &text, background).await;
    Ok(OnDisk {
        allowed,
        text,
        formatted,
    })
}

pub type OpenFile = (Entity<ProjectView>, RelPath);

/// Asks what to do with the text of `files`, which was not saved, before `then` takes them from the screen. If
/// one cannot be saved, it comes to the screen with the reason, and `then` does not run.
pub fn ask(
    files: Vec<OpenFile>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    // Such as this same question, when the person closes the window again.
    window.close_all_dialogs(cx);
    let names: Vec<_> = files.iter().map(|(_, path)| path.name()).collect();
    let (files, then) = (Rc::new(files), Rc::new(Cell::new(Some(then))));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let cancel = Button::new("cancel")
            .label(text::cancel())
            .on_click(|_, window, cx| window.close_dialog(cx));
        let discard = Button::new("discard").label(text::discard()).on_click({
            let then = then.clone();
            move |_, window, cx| {
                window.close_dialog(cx);
                if let Some(then) = then.take() {
                    then(window, cx);
                }
            }
        });
        let button = Button::new("save").primary().label(text::save()).on_click({
            let (files, then) = (files.clone(), then.clone());
            move |_, window, cx| {
                window.close_dialog(cx);
                if let Some(then) = then.take() {
                    save_all(files.clone(), window, cx, then);
                }
            }
        });
        dialog
            .title(text::save_first(&names))
            .description(text::discard_is_final())
            .footer(
                DialogFooter::new()
                    .child(cancel)
                    .child(discard)
                    .child(button),
            )
    });
}

fn save_all(
    files: Rc<Vec<OpenFile>>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let save = async move |cx: &mut gpui::AsyncWindowContext| {
        for (project, path) in files.iter() {
            ProjectView::save(&project.downgrade(), path, cx).await;
        }
        let _ = cx.update(|window, cx| {
            let mut files = files.iter();
            match files.find(|(project, path)| project.read(cx).is_unsaved(path)) {
                None => then(window, cx),
                Some((project, path)) => {
                    let main = project.read(cx).main();
                    let _ = main.update(cx, |main, cx| {
                        main.open_file(project, path.clone(), None, window, cx)
                    });
                }
            }
        });
    };
    window.spawn(cx, save).detach();
}

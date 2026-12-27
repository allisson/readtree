//! The only file of the interface that holds an absolute path: the one the person chose in the system
//! folder picker, which goes straight to the core. `tests/boundary.rs` checks that.

use gpui::{App, PathPromptOptions, Task};
use readtree_core::{Core, Error, ProjectId};
use std::sync::Arc;

/// `None` when the person cancels.
pub fn open_project(core: Arc<Core>, cx: &App) -> Task<Option<Result<ProjectId, Error>>> {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(crate::text::open_project().into()),
    });
    cx.background_executor().spawn(async move {
        match chosen.await {
            Ok(Ok(paths)) => Some(core.open_picked(paths?.first()?)),
            Ok(Err(e)) => Some(Err(Error::Other(e.to_string()))),
            Err(_) => None,
        }
    })
}

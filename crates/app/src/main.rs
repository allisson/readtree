// Without this, Windows opens a console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod go_to;
mod language;
mod picker;
mod search;
mod text;
mod window;

use gpui::{App, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::Theme;
use readtree_core::Core;
use std::sync::Arc;

fn main() {
    let core = Arc::new(Core::default());
    let opened = core.open_from_command_line();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        let [open, go_to, find, search] = if cfg!(target_os = "macos") {
            ["cmd-o", "cmd-p", "cmd-f", "cmd-shift-f"]
        } else {
            ["ctrl-o", "ctrl-p", "ctrl-f", "ctrl-shift-f"]
        };
        cx.bind_keys([
            KeyBinding::new(open, window::OpenProject, None),
            KeyBinding::new(go_to, window::GoToFile, None),
            // The editor has the same key for itself. This one works from anywhere in the window.
            KeyBinding::new(find, window::FindInFile, None),
            KeyBinding::new(search, window::SearchProject, None),
            // The tree handles this action, but GPUI Kit binds no key to it.
            KeyBinding::new("enter", Confirm { secondary: false }, Some("Tree")),
            // The editor would keep both to indent, and the keyboard could not leave it.
            KeyBinding::new("tab", window::NextPanel, Some("Reading > Input")),
            KeyBinding::new("shift-tab", window::PreviousPanel, Some("Reading > Input")),
        ]);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(text::APP.into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
            window
                .observe_window_appearance(|w, cx| Theme::sync_system_appearance(Some(w), cx))
                .detach();
            window::Main::new(core, opened, window, cx)
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opening.await {
                eprintln!("readtree: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}

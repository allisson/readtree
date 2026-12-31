// Without this, Windows opens a console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod blame;
mod changes;
mod colors;
mod diff;
mod document;
mod edit;
mod find;
mod go_to;
mod heading;
mod history;
mod icons;
mod images;
mod language;
mod look;
mod outside;
mod picker;
mod project;
mod search;
mod settings;
mod steps;
mod symbols;
mod text;
mod window;

use gpui::{
    App, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions,
    point, px, size,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::input::SelectAll;
use readtree_core::Core;
use std::sync::Arc;

/// A shortcut with Cmd on macOS and with Ctrl on the others.
macro_rules! main_key {
    ($key:literal) => {
        match cfg!(target_os = "macos") {
            true => concat!("cmd-", $key),
            false => concat!("ctrl-", $key),
        }
    };
}

fn main() {
    let core = Arc::new(Core::default());
    if core.hand_over() {
        return;
    }
    core.load_settings();
    let session = core.load_session();
    let opened = core.open_from_command_line();
    let app = gpui_kit::application().with_assets(icons::Icons);
    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        colors::install(cx);
        let projects = [
            main_key!("1"),
            main_key!("2"),
            main_key!("3"),
            main_key!("4"),
            main_key!("5"),
            main_key!("6"),
            main_key!("7"),
            main_key!("8"),
            main_key!("9"),
        ];
        let project = |(ix, key)| KeyBinding::new(key, window::GoToProject(ix), None);
        cx.bind_keys(projects.into_iter().enumerate().map(project));
        cx.bind_keys([
            KeyBinding::new(main_key!("o"), window::OpenProject, None),
            KeyBinding::new(main_key!("p"), window::GoToFile, None),
            // The editor has the same key for itself. This one works from anywhere in the window.
            KeyBinding::new(main_key!("f"), window::FindInFile, None),
            KeyBinding::new(main_key!("shift-f"), window::SearchProject, None),
            KeyBinding::new(main_key!("b"), window::ToggleSide, None),
            KeyBinding::new(main_key!("w"), window::CloseTab, None),
            KeyBinding::new(main_key!("e"), window::ToggleEdit, None),
            KeyBinding::new(main_key!("s"), window::SaveFile, None),
            KeyBinding::new(main_key!("shift-c"), window::CopyPath, None),
            KeyBinding::new(main_key!("shift-l"), window::CopyPathWithLine, None),
            KeyBinding::new(main_key!(","), window::ToggleSettings, None),
            KeyBinding::new("escape", window::ToggleSettings, Some("Settings")),
            // On macOS too, where Cmd+Tab goes to another app.
            KeyBinding::new("ctrl-tab", window::NextTab, None),
            KeyBinding::new("ctrl-shift-tab", window::PreviousTab, None),
            KeyBinding::new("f7", window::NextChange, None),
            KeyBinding::new("shift-f7", window::PreviousChange, None),
            // The tree handles this action, but GPUI Kit binds no key to it.
            KeyBinding::new("enter", Confirm { secondary: false }, Some("Tree")),
            // GPUI Kit has the action but no key for it here.
            KeyBinding::new(main_key!("a"), SelectAll, Some("TextView")),
            // The editor would keep both to indent, and the keyboard could not leave it.
            KeyBinding::new("tab", window::NextPanel, Some("Reading > Input")),
            KeyBinding::new("shift-tab", window::PreviousPanel, Some("Reading > Input")),
            // In a file that the person edits, Tab indents, so this is the way out.
            KeyBinding::new("escape", window::NextPanel, Some("Editing")),
        ]);
        let [back, forward] = match cfg!(target_os = "macos") {
            // Alt and an arrow go to the next word there. With Shift, macOS gives the other character of the key.
            true => ["ctrl--", "ctrl-_"],
            false => ["alt-left", "alt-right"],
        };
        cx.bind_keys([
            KeyBinding::new(back, window::GoBack, None),
            KeyBinding::new(forward, window::GoForward, None),
        ]);
        // The other systems close the window with their own keys. Here a menu has to offer it, in `window.rs`.
        if cfg!(target_os = "macos") {
            cx.bind_keys([KeyBinding::new("cmd-q", window::Quit, None)]);
        }
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        // The last change may still be waiting to be saved.
        cx.on_app_quit({
            let core = core.clone();
            move |_| {
                let _ = core.save();
                async {}
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(text::APP.into()),
                // The top bar of the app takes its place.
                appears_transparent: true,
                traffic_light_position: Some(point(px(20.), px(20.))),
            }),
            app_owns_titlebar_drag: true,
            // Only Linux has the choice. The system may still draw its own bar, above the one of the app.
            window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
            // Without it, Wayland does not bring the window to the front.
            app_id: Some("readtree".into()),
            ..Default::default()
        };
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window::Main::new(core, session, opened, window, cx)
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

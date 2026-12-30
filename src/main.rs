#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod artwork;
mod audio;
mod browser_session;
mod config;
mod lyrics;
mod media_controls;
mod models;
mod oauth;
mod soundcloud;
mod theme;
mod tray;
mod ui;

use gpui::{
    App, Bounds, Entity, Global, QuitMode, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, prelude::*, px, size,
};
use std::sync::Arc;
use ui::SoundrustApp;

const APP_ID: &str = "soundrust";

#[cfg(any(target_os = "linux", target_os = "windows"))]
const WINDOW_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/soundrust-icon-128.png");

struct PersistentApp(Entity<SoundrustApp>);

impl Global for PersistentApp {}

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let decoded = image::load_from_memory(WINDOW_ICON_BYTES).ok()?;
        Some(Arc::new(decoded.to_rgba8()))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

fn default_window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(980.0), px(640.0))),
        window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
        app_id: Some(APP_ID.to_string()),
        icon: load_window_icon(),
        titlebar: Some(TitlebarOptions {
            title: Some("Soundrust".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub(crate) fn handle_window_close_button(window: &mut Window, cx: &mut App) {
    let should_close = if cx.has_global::<PersistentApp>() {
        let entity = cx.global::<PersistentApp>().0.clone();
        entity.update(cx, |view, cx| view.request_close_window(window, cx))
    } else {
        true
    };
    if should_close {
        window.remove_window();
    }
}

pub(crate) fn hide_main_window(cx: &mut App) {
    if !cx.has_global::<PersistentApp>() {
        return;
    }
    let entity = cx.global::<PersistentApp>().0.clone();
    let handle = entity.read(cx).window_handle;
    let hid = handle.downcast::<SoundrustApp>().is_some_and(|wh| {
        wh.update(cx, |view, window, _| {
            view.saved_window_bounds = Some(window.window_bounds());
            view.set_window_visible(false);
            #[cfg(target_os = "windows")]
            crate::tray::hide_window(window);
            #[cfg(not(target_os = "windows"))]
            window.remove_window();
        })
        .is_ok()
    });
    if !hid {
        entity.update(cx, |view, _| {
            view.set_window_visible(false);
        });
    }
}

pub(crate) fn restore_main_window(cx: &mut App) {
    if !cx.has_global::<PersistentApp>() {
        return;
    }
    let entity = cx.global::<PersistentApp>().0.clone();
    let handle = entity.read(cx).window_handle;

    let restored_existing = handle
        .downcast::<SoundrustApp>()
        .is_some_and(|wh| {
            wh.update(cx, |view, window, cx| {
                #[cfg(target_os = "windows")]
                crate::tray::show_window(window);
                window.activate_window();
                view.set_window_visible(true);
                view.focus_handle.focus(window, cx);
            })
            .is_ok()
        });

    if restored_existing {
        cx.activate(true);
        return;
    }

    let bounds = entity
        .read(cx)
        .saved_window_bounds
        .unwrap_or_else(|| {
            WindowBounds::Windowed(Bounds::centered(None, size(px(1360.0), px(840.0)), cx))
        });
    let for_open = entity.clone();
    cx.open_window(default_window_options(bounds), move |window, cx| {
        for_open.update(cx, |view, cx| {
            view.attach_window(window, cx);
        });
        for_open.clone()
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

fn main() {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, "Soundrust");

        let bounds = WindowBounds::Windowed(Bounds::centered(None, size(px(1360.0), px(840.0)), cx));
        let rt = runtime.clone();

        cx.open_window(default_window_options(bounds), move |window, cx| {
            let entity = cx.new(|cx| SoundrustApp::new(rt, window, cx));
            entity.update(cx, |view, cx| {
                view.attach_window(window, cx);
            });
            cx.set_global(PersistentApp(entity.clone()));
            entity
        })
        .detach_and_log_err(cx);

        cx.on_app_quit(|cx| {
            if cx.has_global::<PersistentApp>() {
                let entity = cx.global::<PersistentApp>().0.clone();
                entity.update(cx, |view, _| {
                    view.shutdown_tray();
                });
            }
            async {}
        })
        .detach();

        cx.activate(true);
    });
}

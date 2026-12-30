mod artwork;
mod audio;
mod browser_session;
mod config;
mod models;
mod oauth;
mod soundcloud;
mod theme;
mod ui;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};
use std::sync::Arc;
use ui::SoundrustApp;

fn main() {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
        let rt = runtime.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(980.0), px(640.0))),
                window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some("Soundrust".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| SoundrustApp::new(rt, window, cx)),
        )
        .expect("failed to open Soundrust window");

        cx.activate(true);
    });
}

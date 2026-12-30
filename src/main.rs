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
mod ui;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};
use std::sync::Arc;
use ui::SoundrustApp;

const APP_ID: &str = "soundrust";

#[cfg(target_os = "linux")]
const WINDOW_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/soundrust-icon-128.png");

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    #[cfg(target_os = "linux")]
    {
        let decoded = image::load_from_memory(WINDOW_ICON_BYTES).ok()?;
        Some(Arc::new(decoded.to_rgba8()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn main() {
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime"),
    );

    gpui_platform::application().run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, "Soundrust");

        let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
        let rt = runtime.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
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
            },
            move |window, cx| cx.new(|cx| SoundrustApp::new(rt, window, cx)),
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}

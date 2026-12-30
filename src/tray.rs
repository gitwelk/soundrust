use std::sync::Arc;
use tokio::runtime::Runtime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    ToggleWindow,
    PlayPause,
    Next,
    Previous,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub window_visible: bool,
    pub is_playing: bool,
    pub has_track: bool,
    pub tooltip: String,
}

impl Default for TrayState {
    fn default() -> Self {
        Self {
            window_visible: true,
            is_playing: false,
            has_track: false,
            tooltip: "Soundrust".to_string(),
        }
    }
}

#[cfg(target_os = "linux")]
const TRAY_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/soundrust-icon-128.png");

#[cfg(target_os = "windows")]
const TRAY_ICON_BYTES: &[u8] = include_bytes!("../assets/icons/soundrust-icon-128.png");

#[cfg(target_os = "linux")]
mod platform {
    use super::{TRAY_ICON_BYTES, TrayEvent, TrayState};
    use ksni::TrayMethods;
    use parking_lot::Mutex;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::runtime::Runtime;

    fn load_tray_icon() -> Vec<ksni::Icon> {
        let Ok(decoded) = image::load_from_memory(TRAY_ICON_BYTES) else {
            return Vec::new();
        };
        let resized = decoded.resize_exact(64, 64, image::imageops::FilterType::Lanczos3);
        let (width, height) = (resized.width() as i32, resized.height() as i32);
        let mut data = resized.to_rgba8().into_vec();
        for pixel in data.chunks_exact_mut(4) {
            pixel.rotate_right(1);
        }
        vec![ksni::Icon {
            width,
            height,
            data,
        }]
    }

    struct LinuxTray {
        state: TrayState,
        icons: Vec<ksni::Icon>,
        tx: flume::Sender<TrayEvent>,
    }

    impl ksni::Tray for LinuxTray {
        fn id(&self) -> String {
            "soundrust".to_string()
        }

        fn category(&self) -> ksni::Category {
            ksni::Category::ApplicationStatus
        }

        fn title(&self) -> String {
            "Soundrust".to_string()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icons.clone()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: self.state.tooltip.clone(),
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayEvent::ToggleWindow);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::{MenuItem, StandardItem};

            let toggle_label = if self.state.window_visible {
                "Hide to tray"
            } else {
                "Show Soundrust"
            };
            let play_label = if self.state.is_playing {
                "Pause"
            } else {
                "Play"
            };

            vec![
                StandardItem {
                    label: toggle_label.to_string(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayEvent::ToggleWindow);
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: play_label.to_string(),
                    enabled: self.state.has_track,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayEvent::PlayPause);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Previous".to_string(),
                    enabled: self.state.has_track,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayEvent::Previous);
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Next".to_string(),
                    enabled: self.state.has_track,
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayEvent::Next);
                    }),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "Quit".to_string(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.tx.send(TrayEvent::Quit);
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub struct TrayService {
        rt: Arc<Runtime>,
        handle: Arc<Mutex<Option<ksni::Handle<LinuxTray>>>>,
        available: Arc<AtomicBool>,
        latest_state: Arc<Mutex<TrayState>>,
        last_state: TrayState,
    }

    impl TrayService {
        pub fn new(
            rt: Arc<Runtime>,
            initial_state: TrayState,
            tx: flume::Sender<TrayEvent>,
        ) -> Self {
            let handle_slot: Arc<Mutex<Option<ksni::Handle<LinuxTray>>>> =
                Arc::new(Mutex::new(None));
            let available = Arc::new(AtomicBool::new(false));
            let latest_state = Arc::new(Mutex::new(initial_state.clone()));
            let handle_out = handle_slot.clone();
            let avail_out = available.clone();
            let latest_out = latest_state.clone();
            let state_clone = initial_state.clone();

            rt.spawn(async move {
                let tray = LinuxTray {
                    state: state_clone.clone(),
                    icons: load_tray_icon(),
                    tx,
                };
                match tray.assume_sni_available(true).spawn().await {
                    Ok(handle) => {
                        *handle_out.lock() = Some(handle.clone());
                        avail_out.store(true, Ordering::Release);
                        let current = latest_out.lock().clone();
                        if current != state_clone {
                            let _ = handle
                                .update(move |tray: &mut LinuxTray| {
                                    tray.state = current;
                                })
                                .await;
                        }
                    }
                    Err(err) => {
                        eprintln!("failed to start system tray: {err}");
                    }
                }
            });

            Self {
                rt,
                handle: handle_slot,
                available,
                latest_state,
                last_state: initial_state,
            }
        }

        pub fn is_available(&self) -> bool {
            self.available.load(Ordering::Acquire)
        }

        pub fn update(&mut self, state: TrayState) {
            if state == self.last_state {
                return;
            }
            self.last_state = state.clone();
            *self.latest_state.lock() = state.clone();
            let Some(handle) = self.handle.lock().clone() else {
                return;
            };
            self.rt.spawn(async move {
                let _ = handle
                    .update(move |tray: &mut LinuxTray| {
                        tray.state = state;
                    })
                    .await;
            });
        }

        pub fn shutdown(&mut self) {
            let handle = self.handle.lock().take();
            self.available.store(false, Ordering::Release);
            if let Some(handle) = handle {
                self.rt.spawn(async move {
                    handle.shutdown().await;
                });
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{TRAY_ICON_BYTES, TrayEvent, TrayState};
    use std::sync::Arc;
    use tokio::runtime::Runtime;
    use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    fn load_tray_icon() -> Option<Icon> {
        let decoded = image::load_from_memory(TRAY_ICON_BYTES).ok()?;
        let resized = decoded.resize_exact(64, 64, image::imageops::FilterType::Lanczos3);
        let rgba = resized.to_rgba8();
        let (width, height) = rgba.dimensions();
        Icon::from_rgba(rgba.into_vec(), width, height).ok()
    }

    pub struct TrayService {
        tray: Option<TrayIcon>,
        toggle_item: MenuItem,
        play_pause_item: MenuItem,
        prev_item: MenuItem,
        next_item: MenuItem,
        last_state: TrayState,
    }

    impl TrayService {
        pub fn new(
            _rt: Arc<Runtime>,
            initial_state: TrayState,
            tx: flume::Sender<TrayEvent>,
        ) -> Self {
            let menu = Menu::new();
            let toggle_text = if initial_state.window_visible {
                "Hide to tray"
            } else {
                "Show Soundrust"
            };
            let play_text = if initial_state.is_playing {
                "Pause"
            } else {
                "Play"
            };

            let toggle_item = MenuItem::new(toggle_text, true, None);
            let play_pause_item = MenuItem::new(play_text, initial_state.has_track, None);
            let prev_item = MenuItem::new("Previous", initial_state.has_track, None);
            let next_item = MenuItem::new("Next", initial_state.has_track, None);
            let quit_item = MenuItem::new("Quit", true, None);

            let _ = menu.append(&toggle_item);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&play_pause_item);
            let _ = menu.append(&prev_item);
            let _ = menu.append(&next_item);
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&quit_item);

            let toggle_id: MenuId = toggle_item.id().clone();
            let play_id: MenuId = play_pause_item.id().clone();
            let prev_id: MenuId = prev_item.id().clone();
            let next_id: MenuId = next_item.id().clone();
            let quit_id: MenuId = quit_item.id().clone();

            let menu_tx = tx.clone();
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let mapped = if event.id == toggle_id {
                    Some(TrayEvent::ToggleWindow)
                } else if event.id == play_id {
                    Some(TrayEvent::PlayPause)
                } else if event.id == prev_id {
                    Some(TrayEvent::Previous)
                } else if event.id == next_id {
                    Some(TrayEvent::Next)
                } else if event.id == quit_id {
                    Some(TrayEvent::Quit)
                } else {
                    None
                };
                if let Some(ev) = mapped {
                    let _ = menu_tx.send(ev);
                }
            }));

            let click_tx = tx;
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let _ = click_tx.send(TrayEvent::ToggleWindow);
                }
            }));

            let mut builder = TrayIconBuilder::new()
                .with_id("soundrust")
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip(&initial_state.tooltip);
            if let Some(icon) = load_tray_icon() {
                builder = builder.with_icon(icon);
            }
            let tray = builder.build().ok();

            Self {
                tray,
                toggle_item,
                play_pause_item,
                prev_item,
                next_item,
                last_state: initial_state,
            }
        }

        pub fn is_available(&self) -> bool {
            self.tray.is_some()
        }

        pub fn update(&mut self, state: TrayState) {
            if state == self.last_state {
                return;
            }
            if state.window_visible != self.last_state.window_visible {
                self.toggle_item.set_text(if state.window_visible {
                    "Hide to tray"
                } else {
                    "Show Soundrust"
                });
            }
            if state.is_playing != self.last_state.is_playing {
                self.play_pause_item.set_text(if state.is_playing {
                    "Pause"
                } else {
                    "Play"
                });
            }
            if state.has_track != self.last_state.has_track {
                self.play_pause_item.set_enabled(state.has_track);
                self.prev_item.set_enabled(state.has_track);
                self.next_item.set_enabled(state.has_track);
            }
            if state.tooltip != self.last_state.tooltip {
                if let Some(tray) = self.tray.as_ref() {
                    let _ = tray.set_tooltip(Some(&state.tooltip));
                }
            }
            self.last_state = state;
        }

        pub fn shutdown(&mut self) {
            TrayIconEvent::set_event_handler::<fn(TrayIconEvent)>(None);
            MenuEvent::set_event_handler::<fn(MenuEvent)>(None);
            self.tray.take();
        }
    }

    pub fn hide_window(window: &gpui::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindowAsync};

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
            unsafe {
                ShowWindowAsync(hwnd, SW_HIDE);
            }
        }
    }

    pub fn show_window(window: &gpui::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
        };

        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
            unsafe {
                let cmd = if IsIconic(hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                ShowWindowAsync(hwnd, cmd);
                SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use super::{TrayEvent, TrayState};
    use std::sync::Arc;
    use tokio::runtime::Runtime;

    pub struct TrayService;

    impl TrayService {
        pub fn new(_rt: Arc<Runtime>, _state: TrayState, _tx: flume::Sender<TrayEvent>) -> Self {
            Self
        }

        pub fn is_available(&self) -> bool {
            false
        }

        pub fn update(&mut self, _state: TrayState) {}

        pub fn shutdown(&mut self) {}
    }
}

pub struct TrayService(platform::TrayService);

impl TrayService {
    pub fn new(rt: Arc<Runtime>, initial_state: TrayState, tx: flume::Sender<TrayEvent>) -> Self {
        Self(platform::TrayService::new(rt, initial_state, tx))
    }

    pub fn is_available(&self) -> bool {
        self.0.is_available()
    }

    pub fn update(&mut self, state: TrayState) {
        self.0.update(state);
    }

    pub fn shutdown(&mut self) {
        self.0.shutdown();
    }
}

#[cfg(target_os = "windows")]
pub use platform::{hide_window, show_window};

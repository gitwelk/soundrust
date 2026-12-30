use crate::models::{PlaybackStatus, Track};
use gpui::Window;
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::time::{Duration, Instant};

const DISPLAY_NAME: &str = "Soundrust";
const DBUS_NAME: &str = "soundrust";

#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
const POSITION_REFRESH_INTERVAL: Duration = Duration::from_secs(1);

pub struct MediaControlsService {
    controls: MediaControls,
    last_metadata: Option<(u64, u64)>,
    last_status: Option<PlaybackStatus>,
    last_pos_sec: f64,
    last_sync_at: Option<Instant>,
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    last_volume: Option<f64>,
}

impl MediaControlsService {
    pub fn new<F>(window: &Window, on_event: F) -> Option<Self>
    where
        F: Fn(MediaControlEvent) + Send + 'static,
    {
        #[cfg(target_os = "windows")]
        let hwnd = Some(extract_hwnd(window)?);
        #[cfg(not(target_os = "windows"))]
        let hwnd = {
            let _ = window;
            None
        };

        let config = PlatformConfig {
            display_name: DISPLAY_NAME,
            dbus_name: DBUS_NAME,
            hwnd,
        };

        let mut controls = MediaControls::new(config).ok()?;
        controls.attach(on_event).ok()?;

        Some(Self {
            controls,
            last_metadata: None,
            last_status: None,
            last_pos_sec: 0.0,
            last_sync_at: None,
            #[cfg(all(
                unix,
                not(any(target_os = "macos", target_os = "ios", target_os = "android"))
            ))]
            last_volume: None,
        })
    }

    pub fn sync_metadata(&mut self, track: Option<&Track>, duration_sec: f64) {
        let Some(track) = track else {
            if self.last_metadata.is_some() {
                self.last_metadata = None;
                let _ = self.controls.set_metadata(MediaMetadata::default());
            }
            return;
        };

        let effective_duration = if duration_sec > 1.0 {
            duration_sec
        } else {
            (track.duration_ms / 1000) as f64
        };
        let duration_key = effective_duration.max(0.0).round() as u64;
        let key = (track.id, duration_key);
        if self.last_metadata == Some(key) {
            return;
        }

        let cover_url = track.display_artwork();
        let duration = (effective_duration > 0.0).then(|| Duration::from_secs_f64(effective_duration));
        let metadata = MediaMetadata {
            title: Some(track.title.as_str()),
            artist: Some(track.user.username.as_str()),
            album: None,
            cover_url: cover_url.as_deref(),
            duration,
        };
        if self.controls.set_metadata(metadata).is_ok() {
            self.last_metadata = Some(key);
        }
    }

    pub fn sync_playback(
        &mut self,
        status: PlaybackStatus,
        position_sec: f64,
        volume: f32,
        muted: bool,
        force: bool,
    ) {
        let pos = position_sec.max(0.0);
        let effective_status = match status {
            PlaybackStatus::Loading => PlaybackStatus::Playing,
            other => other,
        };

        let now = Instant::now();
        let status_changed = self.last_status != Some(effective_status);
        let drifted = match (effective_status, self.last_sync_at) {
            (PlaybackStatus::Playing, Some(last_at)) => {
                let expected = self.last_pos_sec + last_at.elapsed().as_secs_f64();
                (pos - expected).abs() > 1.5
            }
            (PlaybackStatus::Paused, _) => (pos - self.last_pos_sec).abs() > 0.5,
            _ => false,
        };

        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        let periodic_due = effective_status == PlaybackStatus::Playing
            && self
                .last_sync_at
                .is_none_or(|last_at| last_at.elapsed() >= POSITION_REFRESH_INTERVAL);
        #[cfg(not(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        )))]
        let periodic_due = false;

        if force || status_changed || drifted || periodic_due {
            let playback = match effective_status {
                PlaybackStatus::Playing | PlaybackStatus::Loading => MediaPlayback::Playing {
                    progress: Some(MediaPosition(Duration::from_secs_f64(pos))),
                },
                PlaybackStatus::Paused => MediaPlayback::Paused {
                    progress: Some(MediaPosition(Duration::from_secs_f64(pos))),
                },
                PlaybackStatus::Stopped => MediaPlayback::Stopped,
            };
            if self.controls.set_playback(playback).is_ok() {
                self.last_status = Some(effective_status);
                self.last_pos_sec = pos;
                self.last_sync_at = Some(now);
            }
        }

        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        {
            let effective_vol = if muted { 0.0 } else { volume.clamp(0.0, 1.0) as f64 };
            let vol_changed = self
                .last_volume
                .is_none_or(|prev| (prev - effective_vol).abs() > 0.005);
            if (force || vol_changed) && self.controls.set_volume(effective_vol).is_ok() {
                self.last_volume = Some(effective_vol);
            }
        }
        #[cfg(not(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        )))]
        let _ = (volume, muted);
    }
}

#[cfg(target_os = "windows")]
fn extract_hwnd(window: &Window) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

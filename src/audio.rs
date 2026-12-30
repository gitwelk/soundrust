use crate::models::{EQ_FREQUENCIES, EqualizerConfig, PlaybackStatus, PlayerSnapshot};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug)]
pub enum AudioCommand {
    LoadUrl { url: String, title: String, duration_sec: f64 },
    TogglePause,
    SetPaused(bool),
    Stop,
    SeekTo(f64),
    SetVolume(f32),
    SetMuted(bool),
    SetEqualizer(EqualizerConfig),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum AudioEvent {
    Snapshot(PlayerSnapshot),
    TrackEnded,
}

pub struct AudioEngine {
    cmd_tx: mpsc::UnboundedSender<AudioCommand>,
    pub event_rx: flume::Receiver<AudioEvent>,
}

pub fn check_mpv_installed() -> bool {
    let mut cmd = std::process::Command::new("mpv");
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

pub fn build_mpv_eq_filter(config: &EqualizerConfig) -> String {
    let clamped = config.clamped();
    if !clamped.enabled || clamped.is_flat() {
        return String::new();
    }
    let mut parts = Vec::with_capacity(EQ_FREQUENCIES.len() + 2);
    if clamped.preamp_db.abs() >= 0.05 {
        parts.push(format!("volume=volume={:.1}dB", clamped.preamp_db));
    }
    for (freq, gain) in EQ_FREQUENCIES.iter().zip(clamped.gains.iter()) {
        if gain.abs() >= 0.05 {
            parts.push(format!("equalizer=f={freq}:t=o:w=1:g={gain:.1}"));
        }
    }
    if clamped.has_boost() {
        parts.push("alimiter=limit=0.98:attack=5:release=50:level=disabled".to_string());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("lavfi=[{}]", parts.join(","))
    }
}

impl AudioEngine {
    pub fn spawn(initial_volume: f32, initial_eq: EqualizerConfig) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = flume::unbounded();

        tokio::spawn(async move {
            run_audio_actor(cmd_rx, event_tx, initial_volume, initial_eq).await;
        });

        Self { cmd_tx, event_rx }
    }

    pub fn load(&self, url: String, title: String, duration_sec: f64) {
        let _ = self.cmd_tx.send(AudioCommand::LoadUrl {
            url,
            title,
            duration_sec,
        });
    }

    pub fn toggle_pause(&self) {
        let _ = self.cmd_tx.send(AudioCommand::TogglePause);
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetPaused(paused));
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(AudioCommand::Stop);
    }

    pub fn seek_to(&self, seconds: f64) {
        let _ = self.cmd_tx.send(AudioCommand::SeekTo(seconds));
    }

    pub fn set_volume(&self, volume: f32) {
        let _ = self.cmd_tx.send(AudioCommand::SetVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetMuted(muted));
    }

    pub fn set_equalizer(&self, config: EqualizerConfig) {
        let _ = self.cmd_tx.send(AudioCommand::SetEqualizer(config));
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(AudioCommand::Shutdown);
    }
}

struct MpvSession {
    child: Child,
    socket_path: PathBuf,
    writer: Box<dyn AsyncWrite + Unpin + Send>,
    lines: Lines<BufReader<Box<dyn AsyncRead + Unpin + Send>>>,
    next_req_id: u64,
}

impl MpvSession {
    async fn start() -> Result<Self, String> {
        let id = Uuid::new_v4().simple().to_string();
        #[cfg(unix)]
        let (ipc_target, socket_path) = {
            let path = std::env::temp_dir().join(format!("soundrust-mpv-{id}.sock"));
            (path.to_string_lossy().to_string(), path)
        };
        #[cfg(windows)]
        let (ipc_target, socket_path) = {
            let pipe = format!(r"\\.\pipe\soundrust-mpv-{id}");
            (pipe.clone(), PathBuf::from(pipe))
        };

        let mut cmd = Command::new("mpv");
        cmd.arg("--no-video")
            .arg("--idle=yes")
            .arg("--no-terminal")
            .arg("--audio-display=no")
            .arg("--load-scripts=no")
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=16MiB")
            .arg(format!("--input-ipc-server={ipc_target}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }

        let child = cmd
            .spawn()
            .map_err(|e| format!("mpv is not installed or unavailable ({e})"))?;

        for _ in 0..50 {
            if let Ok((reader, writer)) = connect_ipc(&ipc_target).await {
                let mut session = Self {
                    child,
                    socket_path,
                    writer,
                    lines: BufReader::new(reader).lines(),
                    next_req_id: 1,
                };
                session.setup_observers().await;
                return Ok(session);
            }
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }

        Err("Timed out waiting for mpv IPC socket".to_string())
    }

    async fn setup_observers(&mut self) {
        let _ = self.send_command(json!(["observe_property", 1, "time-pos"])).await;
        let _ = self.send_command(json!(["observe_property", 2, "duration"])).await;
        let _ = self.send_command(json!(["observe_property", 3, "pause"])).await;
        let _ = self.send_command(json!(["observe_property", 4, "paused-for-cache"])).await;
    }

    async fn send_command(&mut self, args: Value) -> Result<(), String> {
        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1);
        let payload = format!("{}\n", json!({ "command": args, "request_id": req_id }));
        self.writer
            .write_all(payload.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        self.writer.flush().await.map_err(|e| e.to_string())
    }

    async fn next_line(&mut self) -> Option<String> {
        self.lines.next_line().await.ok().flatten()
    }
}

impl Drop for MpvSession {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

#[cfg(unix)]
async fn connect_ipc(
    target: &str,
) -> Result<(Box<dyn AsyncRead + Unpin + Send>, Box<dyn AsyncWrite + Unpin + Send>), String> {
    let stream = tokio::net::UnixStream::connect(target)
        .await
        .map_err(|e| e.to_string())?;
    let (r, w) = stream.into_split();
    Ok((Box::new(r), Box::new(w)))
}

#[cfg(windows)]
async fn connect_ipc(
    target: &str,
) -> Result<(Box<dyn AsyncRead + Unpin + Send>, Box<dyn AsyncWrite + Unpin + Send>), String> {
    let pipe = tokio::net::windows::named_pipe::ClientOptions::new()
        .open(target)
        .map_err(|e| e.to_string())?;
    let (r, w) = tokio::io::split(pipe);
    Ok((Box::new(r), Box::new(w)))
}

fn handle_mpv_event(
    line: &str,
    snap: &mut PlayerSnapshot,
    event_tx: &flume::Sender<AudioEvent>,
    pending_load: &mut bool,
    paused_for_cache: &mut bool,
    last_emit: &mut std::time::Instant,
) {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let Some(event) = val.get("event").and_then(Value::as_str) else {
        return;
    };

    match event {
        "property-change" => {
            let Some(name) = val.get("name").and_then(Value::as_str) else {
                return;
            };
            let data = val.get("data");
            let mut emit_now = false;
            match name {
                "time-pos" => {
                    if let Some(pos) = data.and_then(Value::as_f64) {
                        if (pos - snap.position_sec).abs() > 0.35 {
                            emit_now = true;
                        }
                        snap.position_sec = pos;
                    }
                }
                "duration" => {
                    if let Some(dur) = data.and_then(Value::as_f64)
                        && dur > 1.0
                    {
                        snap.duration_sec = dur;
                        emit_now = true;
                    }
                }
                "pause" => {
                    if let Some(paused) = data.and_then(Value::as_bool)
                        && !*pending_load
                    {
                        let next = if paused {
                            PlaybackStatus::Paused
                        } else if *paused_for_cache {
                            PlaybackStatus::Loading
                        } else if snap.status != PlaybackStatus::Stopped {
                            PlaybackStatus::Playing
                        } else {
                            snap.status
                        };
                        if next != snap.status {
                            snap.status = next;
                            emit_now = true;
                        }
                    }
                }
                "paused-for-cache" => {
                    if let Some(buffering) = data.and_then(Value::as_bool) {
                        *paused_for_cache = buffering;
                        if !*pending_load && snap.status != PlaybackStatus::Stopped && snap.status != PlaybackStatus::Paused {
                            let next = if buffering {
                                PlaybackStatus::Loading
                            } else {
                                PlaybackStatus::Playing
                            };
                            if next != snap.status {
                                snap.status = next;
                                emit_now = true;
                            }
                        }
                    }
                }
                _ => {}
            }

            if emit_now || last_emit.elapsed() >= std::time::Duration::from_millis(80) {
                *last_emit = std::time::Instant::now();
                let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
            }
        }
        "file-loaded" => {
            *pending_load = false;
            *paused_for_cache = false;
            snap.error = None;
            snap.status = PlaybackStatus::Playing;
            *last_emit = std::time::Instant::now();
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
        }
        "end-file" => {
            let reason = val.get("reason").and_then(Value::as_str).unwrap_or("");
            match reason {
                "eof" => {
                    *pending_load = false;
                    *paused_for_cache = false;
                    snap.status = PlaybackStatus::Stopped;
                    snap.position_sec = 0.0;
                    *last_emit = std::time::Instant::now();
                    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                    let _ = event_tx.send(AudioEvent::TrackEnded);
                }
                "error" => {
                    *pending_load = false;
                    *paused_for_cache = false;
                    let file_err = val
                        .get("file_error")
                        .and_then(Value::as_str)
                        .unwrap_or("stream playback error");
                    snap.status = PlaybackStatus::Stopped;
                    snap.error = Some(format!("mpv failed to play stream: {file_err}"));
                    *last_emit = std::time::Instant::now();
                    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                }
                _ => {}
            }
        }
        _ => {}
    }
}

async fn run_audio_actor(
    mut cmd_rx: mpsc::UnboundedReceiver<AudioCommand>,
    event_tx: flume::Sender<AudioEvent>,
    initial_volume: f32,
    initial_eq: EqualizerConfig,
) {
    let mpv_installed = tokio::task::spawn_blocking(check_mpv_installed)
        .await
        .unwrap_or(false);

    let mut snap = PlayerSnapshot {
        volume: initial_volume.clamp(0.0, 1.0),
        mpv_available: mpv_installed,
        ..Default::default()
    };
    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));

    let mut session: Option<MpvSession> = None;
    let mut pending_load = false;
    let mut paused_for_cache = false;
    let mut current_eq = initial_eq.clamped();
    let mut last_applied_af = String::new();
    let mut last_emit = std::time::Instant::now();

    loop {
        if let Some(sess) = session.as_mut() {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    let Some(cmd) = cmd else { break };
                    if handle_command(cmd, &mut session, &mut snap, &event_tx, &mut pending_load, &mut paused_for_cache, &mut current_eq, &mut last_applied_af).await {
                        break;
                    }
                    last_emit = std::time::Instant::now();
                }
                line = sess.next_line() => {
                    match line {
                        Some(l) => handle_mpv_event(&l, &mut snap, &event_tx, &mut pending_load, &mut paused_for_cache, &mut last_emit),
                        None => {
                            session = None;
                            paused_for_cache = false;
                            last_applied_af.clear();
                            if snap.status == PlaybackStatus::Playing || snap.status == PlaybackStatus::Loading {
                                snap.status = PlaybackStatus::Stopped;
                                snap.error = Some("mpv process exited unexpectedly".to_string());
                                let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                            }
                        }
                    }
                }
            }
        } else {
            let Some(cmd) = cmd_rx.recv().await else {
                break;
            };
            if handle_command(cmd, &mut session, &mut snap, &event_tx, &mut pending_load, &mut paused_for_cache, &mut current_eq, &mut last_applied_af).await {
                break;
            }
            last_emit = std::time::Instant::now();
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_command(
    cmd: AudioCommand,
    session: &mut Option<MpvSession>,
    snap: &mut PlayerSnapshot,
    event_tx: &flume::Sender<AudioEvent>,
    pending_load: &mut bool,
    paused_for_cache: &mut bool,
    current_eq: &mut EqualizerConfig,
    last_applied_af: &mut String,
) -> bool {
    match cmd {
        AudioCommand::LoadUrl { url, title, duration_sec } => {
            snap.error = None;
            snap.status = PlaybackStatus::Loading;
            snap.position_sec = 0.0;
            snap.duration_sec = duration_sec;
            *pending_load = true;
            *paused_for_cache = false;
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));

            if session.is_none() {
                match MpvSession::start().await {
                    Ok(proc) => {
                        snap.mpv_available = true;
                        last_applied_af.clear();
                        *session = Some(proc);
                    }
                    Err(err) => {
                        snap.mpv_available = false;
                        snap.status = PlaybackStatus::Stopped;
                        snap.error = Some(err);
                        *pending_load = false;
                        let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                        return false;
                    }
                }
            }

            if let Some(sess) = session.as_mut() {
                let af = build_mpv_eq_filter(current_eq);
                if af != *last_applied_af {
                    let _ = sess.send_command(json!(["set_property", "af", af])).await;
                    *last_applied_af = af;
                }
                let _ = sess.send_command(json!(["set_property", "volume", snap.volume * 100.0])).await;
                let _ = sess.send_command(json!(["set_property", "mute", snap.muted])).await;
                let _ = sess.send_command(json!(["set_property", "force-media-title", title])).await;
                let _ = sess.send_command(json!(["set_property", "pause", false])).await;
                if let Err(err) = sess.send_command(json!(["loadfile", url, "replace"])).await {
                    *pending_load = false;
                    snap.status = PlaybackStatus::Stopped;
                    snap.error = Some(err);
                    *session = None;
                    last_applied_af.clear();
                    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                }
            }
        }
        AudioCommand::TogglePause => {
            let next_paused = snap.status == PlaybackStatus::Playing;
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["set_property", "pause", next_paused])).await;
                snap.status = if next_paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                };
                let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
            }
        }
        AudioCommand::SetPaused(paused) => {
            if let Some(sess) = session.as_mut()
                && snap.status != PlaybackStatus::Stopped
            {
                let _ = sess.send_command(json!(["set_property", "pause", paused])).await;
                if !*pending_load {
                    snap.status = if paused {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    };
                }
                let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
            }
        }
        AudioCommand::Stop => {
            *pending_load = false;
            *paused_for_cache = false;
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["stop"])).await;
            }
            snap.status = PlaybackStatus::Stopped;
            snap.position_sec = 0.0;
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
        }
        AudioCommand::SeekTo(seconds) => {
            let target = seconds.max(0.0);
            snap.position_sec = target;
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["seek", target, "absolute"])).await;
            }
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
        }
        AudioCommand::SetVolume(vol) => {
            snap.volume = vol.clamp(0.0, 1.0);
            if snap.volume > 0.01 && snap.muted {
                snap.muted = false;
            }
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["set_property", "volume", snap.volume * 100.0])).await;
                let _ = sess.send_command(json!(["set_property", "mute", snap.muted])).await;
            }
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
        }
        AudioCommand::SetMuted(muted) => {
            snap.muted = muted;
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["set_property", "mute", muted])).await;
            }
            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
        }
        AudioCommand::SetEqualizer(eq) => {
            *current_eq = eq.clamped();
            let af = build_mpv_eq_filter(current_eq);
            if let Some(sess) = session.as_mut()
                && af != *last_applied_af
            {
                let _ = sess.send_command(json!(["set_property", "af", af])).await;
                *last_applied_af = af;
            }
        }
        AudioCommand::Shutdown => {
            if let Some(sess) = session.as_mut() {
                let _ = sess.send_command(json!(["quit"])).await;
            }
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_mpv_eq_filter_handles_disabled_and_flat() {
        let mut cfg = EqualizerConfig::default();
        assert_eq!(build_mpv_eq_filter(&cfg), "");

        cfg.enabled = true;
        assert_eq!(build_mpv_eq_filter(&cfg), "");
    }

    #[test]
    fn build_mpv_eq_filter_includes_preamp_bands_and_limiter_when_boosted() {
        let mut cfg = EqualizerConfig {
            enabled: true,
            preamp_db: -2.5,
            ..Default::default()
        };
        cfg.gains[0] = 5.5;
        cfg.gains[4] = -2.0;
        let af = build_mpv_eq_filter(&cfg);
        assert_eq!(
            af,
            "lavfi=[volume=volume=-2.5dB,equalizer=f=32:t=o:w=1:g=5.5,equalizer=f=500:t=o:w=1:g=-2.0,alimiter=limit=0.98:attack=5:release=50:level=disabled]"
        );
    }

    #[test]
    fn build_mpv_eq_filter_omits_limiter_for_cut_only() {
        let mut cfg = EqualizerConfig {
            enabled: true,
            preamp_db: -1.0,
            ..Default::default()
        };
        cfg.gains[2] = -3.0;
        let af = build_mpv_eq_filter(&cfg);
        assert_eq!(
            af,
            "lavfi=[volume=volume=-1.0dB,equalizer=f=125:t=o:w=1:g=-3.0]"
        );
    }
}

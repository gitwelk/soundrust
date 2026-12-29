use crate::models::{PlaybackStatus, PlayerSnapshot};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};
use uuid::Uuid;

#[derive(Debug)]
pub enum AudioCommand {
    LoadUrl { url: String, title: String, duration_sec: f64 },
    TogglePause,
    SeekTo(f64),
    SetVolume(f32),
    SetMuted(bool),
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

impl AudioEngine {
    pub fn spawn(initial_volume: f32) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = flume::unbounded();

        tokio::spawn(async move {
            run_audio_actor(cmd_rx, event_tx, initial_volume).await;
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

    pub fn seek_to(&self, seconds: f64) {
        let _ = self.cmd_tx.send(AudioCommand::SeekTo(seconds));
    }

    pub fn set_volume(&self, volume: f32) {
        let _ = self.cmd_tx.send(AudioCommand::SetVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(AudioCommand::SetMuted(muted));
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(AudioCommand::Shutdown);
    }
}

struct MpvProcess {
    child: Child,
    socket_path: PathBuf,
    ipc_target: String,
}

impl MpvProcess {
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
            .arg("--cache=yes")
            .arg("--demuxer-max-bytes=16MiB")
            .arg(format!("--input-ipc-server={ipc_target}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let child = cmd
            .spawn()
            .map_err(|e| format!("mpv is not installed or unavailable ({e})"))?;

        for _ in 0..40 {
            if can_connect(&ipc_target).await {
                return Ok(Self {
                    child,
                    socket_path,
                    ipc_target,
                });
            }
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }

        Err("Timed out waiting for mpv IPC socket".to_string())
    }

    async fn send_command(&self, args: Value) -> Result<Value, String> {
        let payload = format!(
            "{}\n",
            json!({ "command": args })
        );
        send_ipc_line(&self.ipc_target, payload.as_bytes()).await
    }

    async fn get_property(&self, name: &str) -> Option<Value> {
        let resp = self
            .send_command(json!(["get_property", name]))
            .await
            .ok()?;
        if resp.get("error").and_then(Value::as_str) == Some("success") {
            resp.get("data").cloned()
        } else {
            None
        }
    }
}

impl Drop for MpvProcess {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

#[cfg(unix)]
async fn can_connect(target: &str) -> bool {
    tokio::net::UnixStream::connect(target).await.is_ok()
}

#[cfg(unix)]
async fn send_ipc_line(target: &str, bytes: &[u8]) -> Result<Value, String> {
    let stream = tokio::net::UnixStream::connect(target)
        .await
        .map_err(|e| e.to_string())?;
    let (read_half, mut write_half) = stream.into_split();
    write_half.write_all(bytes).await.map_err(|e| e.to_string())?;
    write_half.flush().await.map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    for _ in 0..8 {
        line.clear();
        let n = reader.read_line(&mut line).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if let Ok(val) = serde_json::from_str::<Value>(&line)
            && val.get("error").is_some()
        {
            return Ok(val);
        }
    }
    Err("No reply from mpv IPC".to_string())
}

#[cfg(windows)]
async fn can_connect(target: &str) -> bool {
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(target)
        .is_ok()
}

#[cfg(windows)]
async fn send_ipc_line(target: &str, bytes: &[u8]) -> Result<Value, String> {
    let mut pipe = tokio::net::windows::named_pipe::ClientOptions::new()
        .open(target)
        .map_err(|e| e.to_string())?;
    pipe.write_all(bytes).await.map_err(|e| e.to_string())?;
    pipe.flush().await.map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(pipe);
    let mut line = String::new();
    for _ in 0..8 {
        line.clear();
        let n = reader.read_line(&mut line).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if let Ok(val) = serde_json::from_str::<Value>(&line)
            && val.get("error").is_some()
        {
            return Ok(val);
        }
    }
    Err("No reply from mpv named pipe".to_string())
}

async fn run_audio_actor(
    mut cmd_rx: mpsc::UnboundedReceiver<AudioCommand>,
    event_tx: flume::Sender<AudioEvent>,
    initial_volume: f32,
) {
    let mut snap = PlayerSnapshot {
        volume: initial_volume.clamp(0.0, 1.0),
        ..Default::default()
    };
    let mpv: Arc<Mutex<Option<MpvProcess>>> = Arc::new(Mutex::new(None));
    let mut loaded_once = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(220));

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { break };
                match cmd {
                    AudioCommand::LoadUrl { url, title, duration_sec } => {
                        snap.error = None;
                        snap.status = PlaybackStatus::Loading;
                        snap.position_sec = 0.0;
                        snap.duration_sec = duration_sec;
                        let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));

                        let mut guard = mpv.lock().await;
                        if guard.is_none() {
                            match MpvProcess::start().await {
                                Ok(proc) => {
                                    snap.mpv_available = true;
                                    *guard = Some(proc);
                                }
                                Err(err) => {
                                    snap.mpv_available = false;
                                    snap.status = PlaybackStatus::Stopped;
                                    snap.error = Some(err);
                                    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                                    continue;
                                }
                            }
                        }

                        if let Some(proc) = guard.as_ref() {
                            let _ = proc.send_command(json!(["set_property", "volume", snap.volume * 100.0])).await;
                            let _ = proc.send_command(json!(["set_property", "mute", snap.muted])).await;
                            let _ = proc.send_command(json!(["set_property", "force-media-title", title])).await;
                            match proc.send_command(json!(["loadfile", url, "replace"])).await {
                                Ok(_) => {
                                    let _ = proc.send_command(json!(["set_property", "pause", false])).await;
                                    loaded_once = true;
                                    snap.status = PlaybackStatus::Playing;
                                }
                                Err(err) => {
                                    snap.status = PlaybackStatus::Stopped;
                                    snap.error = Some(err);
                                }
                            }
                            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                        }
                    }
                    AudioCommand::TogglePause => {
                        let next_paused = snap.status == PlaybackStatus::Playing;
                        if let Some(proc) = mpv.lock().await.as_ref() {
                            let _ = proc.send_command(json!(["set_property", "pause", next_paused])).await;
                            snap.status = if next_paused {
                                PlaybackStatus::Paused
                            } else {
                                PlaybackStatus::Playing
                            };
                            let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                        }
                    }
                    AudioCommand::SeekTo(seconds) => {
                        let target = seconds.max(0.0);
                        snap.position_sec = target;
                        if let Some(proc) = mpv.lock().await.as_ref() {
                            let _ = proc.send_command(json!(["seek", target, "absolute"])).await;
                        }
                        let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                    }
                    AudioCommand::SetVolume(vol) => {
                        snap.volume = vol.clamp(0.0, 1.0);
                        if snap.volume > 0.01 && snap.muted {
                            snap.muted = false;
                        }
                        if let Some(proc) = mpv.lock().await.as_ref() {
                            let _ = proc.send_command(json!(["set_property", "volume", snap.volume * 100.0])).await;
                            let _ = proc.send_command(json!(["set_property", "mute", snap.muted])).await;
                        }
                        let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                    }
                    AudioCommand::SetMuted(muted) => {
                        snap.muted = muted;
                        if let Some(proc) = mpv.lock().await.as_ref() {
                            let _ = proc.send_command(json!(["set_property", "mute", muted])).await;
                        }
                        let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                    }
                    AudioCommand::Shutdown => {
                        if let Some(proc) = mpv.lock().await.as_ref() {
                            let _ = proc.send_command(json!(["quit"])).await;
                        }
                        break;
                    }
                }
            }
            _ = tick.tick(), if matches!(snap.status, PlaybackStatus::Playing | PlaybackStatus::Loading) => {
                let guard = mpv.lock().await;
                let Some(proc) = guard.as_ref() else { continue };
                if let Some(pos) = proc.get_property("time-pos").await.and_then(|v| v.as_f64()) {
                    snap.position_sec = pos;
                }
                if let Some(dur) = proc.get_property("duration").await.and_then(|v| v.as_f64())
                    && dur > 1.0
                {
                    snap.duration_sec = dur;
                }
                if let Some(paused) = proc.get_property("pause").await.and_then(|v| v.as_bool()) {
                    snap.status = if paused {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    };
                }
                if loaded_once
                    && let Some(idle) = proc.get_property("idle-active").await.and_then(|v| v.as_bool())
                    && idle
                {
                    loaded_once = false;
                    snap.status = PlaybackStatus::Stopped;
                    snap.position_sec = 0.0;
                    let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
                    let _ = event_tx.send(AudioEvent::TrackEnded);
                    continue;
                }
                let _ = event_tx.send(AudioEvent::Snapshot(snap.clone()));
            }
        }
    }
}

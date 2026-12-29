# Soundrust

Lightweight cross-platform SoundCloud desktop client built with **Rust** and **GPUI**, featuring a translucent Liquid Glass UI with dynamic artwork-tinted ambient lighting.

## Features (v0.1)

- **Liquid Glass UI**: Layered translucent surfaces, crisp specular highlights, rounded floating player dock, and dynamic ambient background tinting driven by the active track's artwork.
- **Low Memory Footprint**: Native GPU-accelerated GPUI rendering (no browser engine or Electron) with a bounded LRU artwork cache (48 resized `192×192` BGRA images).
- **SoundCloud API v2**:
  - Automatic `client_id` discovery from SoundCloud web assets.
  - Charts / Discover feed and live track search (`Ctrl+K` or `/`).
  - Optional `oauth_token` support for synced Likes and Playlists.
  - Real waveform JSON rendering with interactive scrubbing.
  - Offline/unauthenticated Preview mode so the UI can be explored immediately.
- **Cross-Platform Audio**: Headless `mpv` JSON IPC backend (Unix domain socket on Linux, named pipe on Windows) for modern AAC HLS streams.
- **Keyboard Shortcuts**: `Space` (play/pause), `Left`/`Right` (seek ±5s), `Up`/`Down` (volume ±5%), `Ctrl+K` or `/` (focus search), `Ctrl+V` (paste in active input), `Esc` (blur input).

## Requirements

### Runtime
- **`mpv`** installed and available on `PATH` (used for HLS AAC audio streaming).
  - Arch / CachyOS: `sudo pacman -S mpv`
  - Debian / Ubuntu: `sudo apt install mpv`
  - Fedora: `sudo dnf install mpv`
  - Windows: `winget install shinchiro.mpv`

### Build Dependencies
- **Rust** toolchain (`edition = 2024`).
- **Linux**: Vulkan loader/drivers, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `pkg-config`.
- **Windows**: Standard MSVC build tools.

## Build & Run

```bash
cargo run --release
```

## Connecting SoundCloud

1. **Guest mode (charts & search)**: Works automatically once Soundrust reaches `soundcloud.com` and extracts a `client_id` (you can also trigger **Auto-discover Client ID** in **Settings**).
2. **Account mode (Likes & Playlists)**: Open `soundcloud.com` in your browser DevTools → Application/Storage → Cookies, copy the `oauth_token` value, and paste it in **Settings → OAuth Token** (`Ctrl+V`). Press **Save & Connect**.

Configuration is stored in your OS config directory under `soundrust/config.json`:
- Linux: `~/.config/soundrust/config.json`
- Windows: `%APPDATA%\soundrust\config.json`

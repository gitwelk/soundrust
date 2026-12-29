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

1. **Guest mode (charts & search)**: Works automatically once Soundrust reaches `soundcloud.com` and extracts a `client_id` (you can also trigger **Auto-discover client ID** in **Settings**).
2. **Official OAuth 2.1 (SoundCloud / Google / Apple)**: Register an app at `soundcloud.com/you/apps`, set the callback URI to `http://127.0.0.1:42069/callback` (configurable in **Settings**), enter your **OAuth Client ID** (and **OAuth Client Secret** if required), and click **Sign in with SoundCloud / Google**. Soundrust opens your system browser to `secure.soundcloud.com/authorize` with PKCE, captures the callback locally, and refreshes tokens automatically.
3. **Session token mode (`api-v2`, no developer app required)**: Click **Open sign-in** in **Settings**, sign in on `soundcloud.com`, copy the `oauth_token` cookie from DevTools → Application/Storage → Cookies, paste it in **Settings → OAuth token** (`Ctrl+V`), and press **Save and connect**.

Configuration is stored with restricted permissions (`0600` on Unix) in your OS config directory under `soundrust/config.json`:
- Linux: `~/.config/soundrust/config.json`
- Windows: `%APPDATA%\soundrust\config.json`

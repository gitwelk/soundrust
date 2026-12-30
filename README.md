# Soundrust

Lightweight cross-platform SoundCloud desktop client built with **Rust** and **GPUI**, featuring a translucent Liquid Glass UI with dynamic artwork-tinted ambient lighting.

## Features (v0.1)

- **Liquid Glass UI**: Layered translucent surfaces, rounded floating player dock, smooth view transitions, and dynamic ambient background tinting driven by the active track's artwork.
- **Low Memory Footprint**: Native GPU-accelerated GPUI rendering (no browser engine or Electron) with a bounded LRU artwork cache (48 resized `192×192` BGRA images).
- **SoundCloud API v2**:
  - Automatic `client_id` discovery from SoundCloud web assets.
  - Discover feed (Stream, Charts, Sets) and live search (`Ctrl+K` or `/`) with persistent search history.
  - Artist, Track, Album, Playlist, Likes, Following, History, and Comments views.
  - Real waveform JSON rendering with interactive scrubbing and hover preview.
  - Optional browser session import or OAuth 2.1 for synced library features.
- **Playback & Audio**:
  - Headless `mpv` JSON IPC backend (Unix domain socket on Linux, named pipe on Windows) for modern AAC HLS streams.
  - 10-band graphic equalizer with preamp gain and presets (via `mpv` `lavfi`).
  - Fullscreen Now Playing view (`F`) with synchronized lyrics via [LRCLIB](https://lrclib.net).
  - Queue drawer (`Q`), shuffle, and repeat modes.
- **Desktop Integration**:
  - Native OS media controls (MPRIS on Linux, SMTC on Windows).
  - System tray icon with playback controls and close-to-tray option.
  - Custom client-side window decorations and desktop entry on Linux.
- **Keyboard Shortcuts**: `Space` (play/pause), `Left`/`Right` (seek ±5s), `Up`/`Down` (volume ±5%), `Ctrl+K` or `/` (focus search), `Q` (toggle queue/inspector), `L` (like/unlike current track), `F` (toggle fullscreen Now Playing), `F11` (toggle window fullscreen), `Ctrl+A`/`Ctrl+C`/`Ctrl+V` (in active input), `Esc` (close modal/overlay or blur input).

## Requirements

### Runtime
- **`mpv`** installed and available on `PATH` (used for HLS AAC audio streaming and the equalizer).
  - Arch / CachyOS: `sudo pacman -S mpv`
  - Debian / Ubuntu: `sudo apt install mpv`
  - Fedora: `sudo dnf install mpv`
  - Windows: `winget install shinchiro.mpv`
- **Optional — Browser session import**:
  - **`python3`** on `PATH` (used to read SQLite/sessionstore cookies).
  - On **Linux**, decrypting Chromium-based browser cookies (`v11`) also uses **`secret-tool`** and **`openssl`**.
  - If these tools are unavailable, you can still sign in by pasting `oauth_token` manually (**Paste & connect**).

### Build Dependencies
- **Rust** `1.101.0` (`edition = 2024`).
- **Linux**: Vulkan loader/drivers, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `pkg-config`.
- **Windows**: Standard MSVC build tools.

## Build & Run

```bash
cargo run --release
```

### Linux Desktop Entry & Wayland Icon

On Wayland, window icons are resolved from the desktop entry matching the window's `app_id` (`soundrust`). Install the `.desktop` file and icons locally with:

```bash
./scripts/install_desktop.sh
```

## Connecting SoundCloud

1. **Guest mode (charts & search)**: Works automatically once Soundrust reaches `soundcloud.com` and extracts a `client_id` (you can also trigger **Auto-discover client ID** in **Settings → Auth**).
2. **Free Account mode (recommended — SoundCloud, Google, Apple)**: In **Settings → Auth**, click **1. Open sign-in ↗**, log in on `soundcloud.com`, and click **2. Import from browser** (reads `oauth_token` from Firefox-based browsers and, on Linux, Chromium-based browsers). You can also copy `oauth_token` from DevTools and click **Paste & connect**.
3. **Official OAuth 2.1 (requires SoundCloud Artist Pro)**: SoundCloud requires an active Artist Pro subscription to register apps at `soundcloud.com/you/apps`. If you have one, set the callback URI to `http://127.0.0.1:42069/callback`, enter **OAuth Client ID** / **OAuth Client Secret**, and click **Sign in with OAuth 2.1**.

Configuration is stored with restricted permissions (`0600` on Unix) in your OS config directory under `soundrust/config.json`:
- Linux: `~/.config/soundrust/config.json`
- Windows: `%APPDATA%\soundrust\config.json`

## License

Licensed under the [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`).

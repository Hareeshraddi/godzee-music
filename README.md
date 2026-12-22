<div align="center">

# Godzee Music

**All your music, in one place.**

[![Platform Support](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-27272a?labelColor=18181b&style=flat-square&logo=linux&logoColor=white)](#)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-3f3f46?labelColor=18181b&style=flat-square&logo=gnu&logoColor=white)](./LICENSE)

Godzee Music is a music player built with Rust and Iced. It is a rebranded fork
of [Capsule](https://github.com/getcapsule/reimagined), distributed under the
GNU General Public License v3. See [Upstream](#upstream).

[Getting Started](#getting-started) ✦ [Preview](#preview) ✦ [Architecture](#architecture) ✦ [Philosophy](#philosophy) ✦ [Key Highlights](#keypoints) ✦ [Build Yourself](#build) 

</div>



<div align="center">

## Preview 
![preview](./assets/preview.png)

</div>

## Getting started

Build from this checkout (see [Build Yourself](#build)), or download a Windows or
Linux build from this repository's **Releases** or latest successful **Actions**
run. Extract the archive and launch `godzee-music.exe` on Windows or
`./godzee-music` on Linux.

Windows builds embed the Godzee Music icon in the executable. Linux archives include `godzee-music.png` and `godzee-music.desktop`. To add the app and its icon to your Linux application menu, run these commands from the extracted folder (ensure `~/.local/bin` is on your desktop session's PATH):

```sh
install -Dm755 godzee-music "$HOME/.local/bin/godzee-music"
install -Dm644 godzee-music.png "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps/godzee-music.png"
install -Dm644 godzee-music.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/godzee-music.desktop"
```

1. Browse **Discover** for songs from YouTube Music, or tap **Search** (or **Ctrl+K**) for a full-page search across YouTube Music songs and your local library, with cover art and durations. Discover suggests songs across Kannada, Hindi, English, Malayalam, and Telugu; use the language buttons under the title to focus on one. Playing a song from Discover or search queues the whole list so the next songs play automatically.
2. Use **Open files** to play individual files, or choose your music folder in **Library**.
3. Use the playlist-add button beside a track to find an existing playlist or create one without leaving your current screen. YouTube tracks also show a **Download** button beside it, and right-click menus repeat **Download** along with queue and playlist actions; downloads are saved as M4A in `Music/Godzee Music`. Double-click a playlist track to play it.
4. In **Playlists**, choose **Import playlist**, paste a public Apple Music, Spotify, or SoundCloud link, preview the tracks and warnings, then save it. Imported songs retain their source metadata and resolve to matching YouTube Music recordings when played. Private playlists and YouTube Music playlist imports are not supported yet.
5. Open **Settings** to adjust glass opacity and background blur. The sidebar and queue can be shown or hidden from their buttons.
6. Open **Lyrics** beside the volume and queue controls. Choose Automatic, LRCLIB, NetEase, or KuGou; timed lyrics follow playback, with animated word highlighting when exact timestamps are available. Other songs retain line highlighting or plain lyrics. Lyrics requests run only while this panel is open.

Internet access is required for online discovery and playback. Godzee Music sets up yt-dlp and a JavaScript runtime when needed.

## Architecture

`src/main.rs` starts the app. Core modules are exposed through `src/lib.rs`, with the interface in `src/player_ui/`.

| Module | Responsibility |
| --- | --- |
| `src/audio/` | Symphonia/libopus decoding, Rubato resampling, and buffered playback through ringbuf and CPAL. |
| `src/providers/` | YouTube metadata, discovery, and stream resolution through the yt-dlp 1.4.6 crate. |
| `src/library/` | Local file indexing, metadata, and saved playlists in SQLite. |
| `src/imports/` | Public playlist metadata from Apple Music, Spotify, and SoundCloud, with pagination, cancellation, and partial-import warnings. |
| `crates/godzee-lyrics/` | Renderer-independent lyrics engine with LRCLIB, NetEase, KuGou, custom JSON sources, and a bounded SQLite cache. Exported as `godzee_music::lyrics`; see its [integration guide](crates/godzee-lyrics/README.md). |
| `src/queue.rs` | Playback order, queue navigation, and shuffle. |
| `src/player_ui/` | Iced views, iced_glass surfaces, artwork, search, and desktop window controls. |

YouTube audio streams directly into the playback pipeline without saving the audio to disk unless you pick **Download** from a track's context menu. Local files use the same decoding and output pipeline.

## Philosophy

- **Privacy:** No Godzee Music telemetry. Library and playlist data stay on your device; online features connect directly to their providers.
- **Efficiency:** Keep resource use low with native playback, bounded buffers, and work that runs only when needed.
- **Modularity:** Keep playback, providers, library storage, and the interface separate.
- **Extensibility:** Make providers and configuration straightforward to extend without rewriting the player.

<a name="keypoints"></a>

## Key Highlights

- Local playback for MP3, FLAC, WAV, Vorbis, AAC, and Opus.
- Music-only YouTube Music discovery and search, with direct streaming.
- Saved playlists, queue management, shuffle, repeat, seeking, and volume control.
- Ctrl+K search and commands, track context menus, and double-click playlist playback.
- Cover-tinted glass, adjustable opacity and blur, a collapsible sidebar, a toggleable queue, and loading skeletons.

<a name="build"></a>

## Build Yourself

Install Rust, Git, CMake, and a C++ compiler. CI uses Rust **1.94.1**, with the `rustfmt` and `clippy` components.

**Windows:** Install Visual Studio Build Tools with **Desktop development with C++**, the Windows SDK, and CMake tools. Run the build from an x64 developer terminal.

**Linux (Ubuntu 22.04):** Install the native build dependencies:

```bash
sudo apt-get update
sudo apt-get install --no-install-recommends -y \
  build-essential cmake ninja-build pkg-config \
  libasound2-dev libudev-dev libxkbcommon-dev libwayland-dev \
  libegl1-mesa-dev libgl1-mesa-dev fonts-dejavu-core
```

Build:

```sh
cargo build --locked --release --bin godzee-music
```

The executable is `target/release/godzee-music.exe` on Windows or `target/release/godzee-music` on Linux. Keep `vendor/iced_wgpu` in the checkout; Cargo uses it through a path patch.

Run the checks:

```sh
cargo fmt --all --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
```

Tests requiring an audio output device or live YouTube access are ignored by default.

<a name="upstream"></a>

## Upstream

Godzee Music is a fork of [Capsule](https://github.com/getcapsule/reimagined) by
the Capsule authors, licensed under GPL-3.0. The upstream source, issue tracker,
and release history live at <https://github.com/getcapsule/reimagined>. This fork
changes branding and identifiers only; it keeps the upstream license and all
copyright notices intact.

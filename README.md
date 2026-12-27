<div align="center">
  <img src="assets/artwork/fallback.png" width="220" alt="AUDRUNE logo">
</div>

# AUDRUNE

**Your terminal. Your music. Your rules.**

A modern, keyboard-driven music player for Linux and Windows, written in Rust.

AUDRUNE brings local music libraries, playlist management, playback queues, and a responsive terminal interface together in one lightweight application.

Built for users who want control over their music without leaving the terminal.

**Latest version: v1.0.2** · **License: GPLv3** · **Platforms: Linux x86-64 and Windows x64**

[Download AUDRUNE](https://github.com/russticbob/audrune/releases) · [Report a Bug](https://github.com/russticbob/audrune/issues) · [Source Code](https://github.com/russticbob/audrune)

---

## Overview

AUDRUNE is a free and open-source terminal music player designed around three principles: **music ownership, simplicity, and performance**.

Streaming services offer convenience, but locally owned music provides independence, permanence, and control.

AUDRUNE focuses on locally owned music, with no integrated storefronts, streaming service dependencies, or mandatory subscriptions.

Version 1.0.0 was the first stable Linux release, bringing together the finished core player, library management, audio processing, artwork and terminal interface.

## What's new in 1.0.2

- **Velvet Evening:** deep plum and burgundy with antique gold and warm ivory.
- **Rivermont:** iron, sandstone, enamel red, brass and teal.
- **Cleaner playback notices:** audio buffer underrun and overrun warnings now appear within the player status and clear automatically after five quiet seconds, without requiring a restart.
- Updated native Linux packages and Windows x64 MSI.

## What's new in 1.0

- Responsive 48-band spectrum rendering across narrow and ultrawide terminal windows.
- More reliable album-art retrieval with provider-aware scheduling and album-specific retries.
- Loss-aware ZIP importing with preserved bundled artwork and extras, plus optional original-download deletion.
- Live ten-band equalizer with eight presets and persistent settings.
- **GOSTARS**, a Victory Green, black and white theme (15 selectable themes total).
- Complete offline runtime resources, native distribution packages, a portable archive, and a Unix manual page.

## Features

- **Terminal-native interface:** A responsive TUI built with Ratatui.
- **Local library browsing:** Discover music and navigate artists, albums, and tracks.
- **Metadata support:** Read embedded audio metadata and organize tracks accordingly.
- **Audio playback:** Play, pause, resume, stop, skip, and return to previous tracks.
- **Playback queue:** Manage upcoming tracks with automatic advancement.
- **Shuffle and repeat:** Choose how your music plays.
- **Playlists:** Create and manage `.m3u8` playlists.
- **Now Playing:** View the current track, duration, playback progress, and a responsive live audio spectrum visualizer.
- **Ten-band equalizer:** Live controls, eight presets, persistent custom gains and preamp.
- **Linux desktop integration:** MPRIS support exposes playback controls, track metadata, position, and locally available album artwork to desktop media controls.
- **17 selectable themes:** Live previews and persistent preferences.
- **Multiple library locations:** Add or remove directories, including external drives.
- **Downloads importer:** Confirm imports of audio files and music ZIP archives, preserve bundled cover art and extras, and choose whether to delete the original.
- **Keyboard-first controls:** Navigate and control playback without a mouse.
- **Included demo track:** Try AUDRUNE immediately, even without a music library.

### Album artwork

**Provider policy:** Audrune favors open services. Any future proprietary artwork providers will require a separate, disabled-by-default opt-in. If proprietary services conflict with your values, we encourage you to leave them disabled. Playback works without any online provider. MusicBrainz metadata is open, but individual cover images may be copyrighted.


Audrune checks embedded artwork, nearby cover files and its local cache before using its branded fallback. Art discovery is **off by default**. Press **Shift+O** to opt in or out; the choice persists. Artist and album names are sent to MusicBrainz, and matching covers are requested from Cover Art Archive in a background worker. No audio files or local paths are uploaded. These services receive ordinary connection metadata such as your IP address. Disabling retrieval cannot undo a request already in flight.

Downloaded covers are cached in `$XDG_CACHE_HOME/audrune/artwork` (normally `~/.cache/audrune/artwork`). Disable art discovery and press **Shift+K** to clear downloaded covers. Original music files are never modified.

Audrune 1.0 improves reliability with independent MusicBrainz and Cover Art Archive request pacing, a shared HTTP connection pool, deduplicated background artwork jobs, and per-album retry state. Temporary failures retry after 10, 20, 40, 80 and then 160 seconds; provider throttling is handled separately, including numeric Retry-After headers. A successful retrieval resets album retry state. Unmatched albums are retried after an hour. Album-wide artwork retention, punctuation-tolerant matching, and persistent release-ID caching remain in place. Alternate release artwork may differ from the original cover. Optional diagnostics: `AUDRUNE_ART_DEBUG=1 audrune` (stderr).

Kitty is recommended for native image rendering. Compatible terminals may use Kitty, Sixel or iTerm2 graphics; other terminals use Unicode half-block rendering with lower fidelity. No external image overlay is required. Native rendering has been tested in Kitty.

On Linux desktops with a session D-Bus, AUDRUNE also publishes an MPRIS player for desktop media controls. Compatible clients can control playback and read track metadata, position, and the locally available artwork URL. MPRIS support does not require a separate desktop application.

### Supported Audio Formats

AUDRUNE currently recognizes these file extensions:

| Format | Extension |
|---|---|
| MP3 | `.mp3` |
| FLAC | `.flac` |
| Ogg Vorbis | `.ogg` |
| Opus | `.opus` |
| MPEG-4 Audio | `.m4a` |
| WAV | `.wav` |

Playback compatibility depends on the audio backend and supported codecs. Full compatibility testing is ongoing.

## Installation

**Current release: v1.0.2**

AUDRUNE supports **Linux x86-64** and **Windows x64**. Linux and Windows builds are maintained on separate source branches.

Download release packages from the [AUDRUNE GitHub Releases](https://github.com/russticbob/audrune/releases) page.

### Windows x64

Download the [Windows MSI](https://github.com/russticbob/audrune/releases/tag/windows-v1.0.2) and run the installer. It adds Audrune to the Start menu and your user PATH. Open a new PowerShell window to run `audrune`, or launch it from the Start menu.

### Arch Linux and Arch-Based Distributions

For Arch Linux, CachyOS, EndeavourOS, and other compatible distributions, download:

`audrune-1.0.2-1-x86_64.pkg.tar.zst`

Open a terminal in your download directory:

```bash
cd ~/Downloads
sudo pacman -U ./audrune-1.0.2-1-x86_64.pkg.tar.zst
```

Launch AUDRUNE:

```bash
audrune
```

Pacman handles the package's declared runtime dependencies.

### Ubuntu 24.04 (DEB)

Download the DEB from the release page and install it:

```bash
sudo apt install ./audrune_1.0.2_amd64.deb
```

### Fedora 43 (RPM)

```bash
sudo dnf install ./audrune-1.0.2-1.x86_64.rpm
```

Both native package formats are built and installation-tested by CI before publication. Desktop playback on these distributions remains to be tested.

### Portable Linux Archive

For other compatible Linux distributions, use the portable archive or build from source. The portable binary was built on Ubuntu 24.04; older system libraries may be incompatible.

Download:

`audrune-v1.0.2-linux-x86_64.tar.gz`

Extract it:

```bash
cd ~/Downloads
tar -xzf audrune-v1.0.2-linux-x86_64.tar.gz
```

Enter the extracted directory:

```bash
cd audrune-v1.0.2-linux-x86_64
```

Launch:

```bash
./audrune
```

The portable archive includes the application, bundled runtime resources, demo audio, license, and documentation. Read the manual with `man -l man/man1/audrune.1` from the extracted directory.

**Compatibility note:** The portable executable is not fully static. Compatibility depends on your distribution's system libraries and audio configuration. Native packages declare the required system dependencies automatically; prefer those packages where available.

#### Optional: System-Wide Portable Installation

To make the portable version available from any directory, run the following commands from inside the extracted archive directory:

```bash
sudo mkdir -p /opt/audrune
sudo cp -a ./audrune ./assets ./LICENSE ./README.md ./CHANGELOG.md /opt/audrune/
sudo install -Dm644 ./man/man1/audrune.1 /usr/local/share/man/man1/audrune.1
sudo ln -s /opt/audrune/audrune /usr/local/bin/audrune
```

Launch it with:

```bash
audrune
```

This is a manual installation, not managed by your distribution's package manager. Ensure `/usr/local/bin/audrune` does not already exist before creating the symbolic link.

### Build from Source

AUDRUNE can also be compiled directly from its source code.

**Requirements:**

- Linux
- A recent Rust toolchain and Cargo
- A C compiler and standard build tools
- ALSA development libraries
- A working audio output device
- A terminal with Unicode support; true-color support recommended

#### Arch Linux / CachyOS

```bash
sudo pacman -S --needed base-devel rust cargo alsa-lib pkgconf cmake clang
```

#### Ubuntu / Debian / Linux Mint

```bash
sudo apt update
sudo apt install build-essential cargo rustc libasound2-dev pkg-config cmake clang
```

#### Fedora

```bash
sudo dnf install gcc gcc-c++ rust cargo alsa-lib-devel pkgconf-pkg-config cmake clang
```

**Note:** Some distribution-provided Rust versions may be too old for AUDRUNE's dependencies. If necessary, install a newer toolchain using [rustup](https://rustup.rs/).

#### Clone and Compile

```bash
git clone https://github.com/russticbob/audrune.git
cd audrune
cargo build --release --locked
```

Run:

```bash
./target/release/audrune
```

Alternatively:

```bash
cargo run --release --locked
```

### Distribution Packages

| Package | CI build and installation target | Release format |
|---|---|---|
| Pacman (`.pkg.tar.zst`) | Arch Linux | Available on release page |
| DEB (`.deb`) | Ubuntu 24.04 | Available on release page |
| RPM (`.rpm`) | Fedora 43 | Available on release page |
| Portable (`.tar.gz`) | Ubuntu 24.04 build baseline | Available on release page |

All packages target x86-64. CI verifies native installation, runtime resources and removal, as well as the portable archive. Other distribution versions, including Debian, Mint and openSUSE, remain unverified. Native package documentation is installed under `/usr/share/doc/audrune`; the demo notice is under `/usr/share/audrune/demo`. Run `man audrune` for the installed manual.

### Verify Your Download

When a matching checksum file is available, verify your download before extracting it:

```bash
sha256sum -c audrune-v1.0.2-linux-x86_64.tar.gz.sha256
```

A successful verification reports `OK`.

## Getting Started

AUDRUNE scans `~/Music` by default, or your configured library locations.

1. Place your music files inside `~/Music`, organized however you prefer.
2. Launch AUDRUNE.
3. Browse artists, albums, and tracks using the keyboard.
4. Select a track and press `Enter` to begin playback.

If you don't have any local music yet, AUDRUNE includes a demo track you can use to test playback.

### Library locations and importing

Press **Shift+L** to manage locations. Use A to add a folder, arrows and Enter to browse, S to select the current folder, D to remove a location (without deleting music), and I to select the import destination. Offline locations are marked. Restart AUDRUNE to reload the library after changes.

AUDRUNE checks ~/Downloads at startup and every five seconds for supported audio files and ZIP archives containing supported audio extensions. Files must have been unmodified for at least 30 seconds. Press Y to import, N to skip for this session, or I to ignore that full path permanently. Imports run in the background, organize tracks by artist and album metadata, and refresh the library after new tracks are added. Identical decoded audio in the destination album is skipped; distinct recordings are preserved. ZIPs with unsafe paths are rejected. A separate confirmation offers permanent deletion after audio has been imported or recognized as duplicate, including ZIPs containing additional files. Recognized bundled cover art is stored alongside the album tracks without overwriting existing covers; assignable extras are preserved in an extras directory. If any entries cannot be imported, the confirmation warns that deleting the archive will lose them. Press Y to delete or N, Enter or Esc to keep the original. Failed audio imports never offer deletion.

Current limitations: duplicate detection is exact decoded-sample comparison within the destination album, not library-wide or perceptual. Existing libraries are not automatically reorganized. Library rescans are synchronous. Retained downloads may prompt again after restart, and the download age check is heuristic.

Press B to browse themes, use arrows to preview, Enter to save, and Esc to cancel. Themes: Audrune, GOSTARS (Victory Green, black and white), Tokyo Night, Tokyo Afterglow, Crimson Noir, Nebula, Catppuccin Mocha, Nord, Gruvbox, Dracula, Glacier, Amber CRT, Green Phosphor, Whimsigoth, Frutiger Aero, Velvet Evening (plum, burgundy, antique gold and warm ivory) and Rivermont (iron, sandstone, enamel red, brass and teal).

CLI library options: `--add-library DIRECTORY`, `--remove-library DIRECTORY`, `--list-libraries`.

## Included Demo Track

### Yes! It Can Djent!

**Artist:** AUDRUNE  
**Album:** AUDRUNE ORIGINALS  
**Format:** FLAC

Every official v1.0.2 distribution package includes a demo track to demonstrate AUDRUNE's playback capabilities.

Because even a terminal music player deserves some ridiculously heavy guitar riffs.

The track was created using Suno and is distributed as a separate creative asset. It is not automatically covered by the software's GPLv3 license.

See `assets/demo/README.md` for details about the demo recording.

## Keyboard Controls

AUDRUNE is designed for keyboard-first navigation and playback. All controls are available directly from the terminal interface.

### Navigation

| Key | Action |
|---|---|
| `↑` / `k` | Move selection up |
| `↓` / `j` | Move selection down |
| `→` / `l` | Open selected artist or album |
| `←` / `h` / `Backspace` | Return to previous view |
| `Enter` | Open selection or play the selected track |
| `?` | Show keyboard help |
| `q` / `Esc` | Quit AUDRUNE |

### Playback

| Key | Action |
|---|---|
| `Space` | Pause or resume playback |
| `s` | Stop playback |
| `n` | Skip to the next track |
| `f` | Seek forward |
| `r` | Seek backward |
| `t` | Cycle repeat modes |
| `u` | Cycle shuffle modes |
| `x` | Play a random song immediately |

### Queue Management

| Key | Action |
|---|---|
| `a` | Add the highlighted song to the playback queue |
| `n` | Play the next queued track, or advance album playback |
| `c` | Clear the playback queue |

### Playlist Management

| Key | Action |
|---|---|
| `p` | Toggle between the playlist browser and music library |
| `m` | Create a new playlist |
| `Enter` | Open a playlist or play the selected playlist track |
| `g` | Add the highlighted library song to the active playlist |
| `z` | Remove the highlighted track from a saved playlist |
| `e` | Empty a saved playlist |
| `d` | Delete a saved playlist |

Removing a track from a playlist, emptying a playlist, or deleting a playlist **does not delete the underlying music files**.

Destructive playlist operations require confirmation.

### Equalizer

Press **Shift+E** to open the live, theme-aware ten-band equalizer (31 Hz to 16 kHz). Use Up/Down to select the preamp or a band, Left/Right to adjust, P to cycle presets, Space to toggle the EQ, R to reset, and Esc to close. The eight presets include Metal, Rock, Bass Boost, Vocal and more. Custom gains, preamp and enabled state persist between sessions. Automatic headroom and a smooth peak guard help protect against digital clipping. The spectrum responds to the equalized signal. EQ starts disabled for unchanged playback.

### Help and Dialogs

| Key | Action |
|---|---|
| `?` | Open or close keyboard help |
| `Esc` | Close help or cancel playlist naming |
| `Enter` | Confirm a new playlist name |
| `Backspace` | Delete a character while entering a playlist name |

Keyboard shortcuts are lowercase unless a modifier is indicated.

## Development Roadmap

Version 1.0 marks the completion of the original Linux music player. The roadmap records the features that actually shipped and the next areas of investigation; future work is not a promise of support.

### 1.0 — Core Playback

- [x] Responsive, keyboard-driven terminal interface and built-in keyboard help
- [x] Local music discovery and embedded metadata extraction
- [x] Artist, album and track navigation
- [x] Playback, pause/resume, stop, seeking, next/previous and automatic advancement
- [x] Playback progress and duration tracking
- [x] Playback queue, shuffle, repeat and random-song playback
- [x] M3U/M3U8 playlist import, creation and management
- [x] MPRIS desktop media controls, metadata, seeking and artwork

### 1.0 — Audio and Visual Experience

- [x] Dedicated Now Playing information and responsive 48-band logarithmic spectrum
- [x] Live ten-band equalizer with eight presets, custom gain, preamp, persistent settings, headroom and peak guard
- [x] Seventeen selectable themes, including the signature Audrune and GOSTARS themes
- [x] Theme previews and persistent preferences
- [x] In-player audio backend notices that clear automatically (1.0.2)
- [x] Embedded and local cover art, branded fallback and album-wide artwork retention
- [x] Opt-in MusicBrainz / Cover Art Archive discovery with persistent caches, deduplicated background requests, provider-aware scheduling, and consistent retry status
- [x] Native terminal graphics and Unicode fallback for cover art

### 1.0 — Library Management

- [x] Configurable, persistent multiple library directories, including offline locations
- [x] Interactive directory browser and import destination selection
- [x] Detection of downloaded audio and ZIP archives
- [x] Background, confirmation-based import and metadata-based album organization
- [x] Exact decoded-audio duplicate detection within destination albums
- [x] Preservation of bundled artwork and assignable archive extras
- [x] Separate optional deletion of processed downloads, with warnings for unimported entries
- [x] Permanent download-ignore option and library refresh after imports or location changes

### 1.0 — Distribution and Documentation

- [x] Rust release builds and portable Linux x86-64 archive
- [x] Native Arch, Ubuntu DEB and Fedora RPM packages
- [x] Automated package builds, installation and runtime smoke tests
- [x] Bundled runtime resources, notices and demo recording
- [x] SHA-256 release checksums and Unix manual page
- [x] Native Windows x64 MSI with Start menu and user PATH integration (separate build)

### Beyond 1.0 — Maintenance and Platform Exploration

- [ ] Ongoing playback, artwork reliability, accessibility and performance improvements
- [ ] Additional Linux distributions and architectures; expanded real-desktop compatibility testing
- [ ] Arch User Repository publication and update workflow
- [ ] Investigate FreeBSD, macOS and Android Termux compatibility

Integrated music stores and streaming services are outside the project scope.

## Technology Stack

AUDRUNE is written in Rust and uses the following technologies:

| Component | Technology |
|---|---|
| Programming language | Rust |
| Terminal user interface | Ratatui |
| Terminal input and control | Crossterm |
| Audio metadata | Lofty |
| Audio playback | Rodio |
| Linux audio backend | ALSA |
| Desktop media integration | MPRIS / D-Bus |

The project is designed to support future expansion while keeping its core playback functionality straightforward and maintainable.

## Design Philosophy

### Your Music, Your Control

Locally owned music offers independence from subscription services, licensing changes, and disappearing catalogs.

AUDRUNE prioritizes your personal music collection without integrated stores or streaming services.

### Terminal Native

No browser window. No Electron runtime. No unnecessary graphical desktop environment.

Just a responsive terminal interface built for keyboard-driven use.

### Performance

AUDRUNE aims to remain lightweight, fast, and efficient, even as its library and playback capabilities expand.

### Customization

The interface offers seventeen selectable themes with live previews and persistent preferences.

### Open Source

AUDRUNE is developed openly under the GNU General Public License version 3.

The goal is to build software that users can inspect, modify, share, and improve.

## Contributing

Contributions are welcome.

Whether you're a Rust developer, Linux enthusiast, music collector, or terminal customization fanatic, there are ways to help improve AUDRUNE.

You can contribute by reporting bugs, proposing features, testing compatibility across distributions, improving documentation, or submitting code.

Please use [GitHub Issues](https://github.com/russticbob/audrune/issues) for bug reports and feature requests.

Additional contribution guidelines will be introduced as the project matures.

## Project Status

**AUDRUNE v1.0.2 — Stable Linux and Windows Release**

The core local music player, library workflow, artwork discovery, equalizer, visualizer and customization are complete. Supported release targets are Linux x86-64, with native packages for Arch, Ubuntu and Fedora and a portable archive, and Windows x64, with a native MSI. Further development focuses on maintenance, broader compatibility and feedback from real-world use.

## License

AUDRUNE's software source code is licensed under the **GNU General Public License version 3 (GPLv3)**.

See [LICENSE](LICENSE) for the full license text.

The bundled demo recording is a separate creative asset and is not automatically licensed under GPLv3. See [assets/demo/README.md](assets/demo/README.md) for its accompanying notice. Bundled third-party resources retain their respective licenses and attribution notices.

---

**AUDRUNE — Your terminal. Your music. Your rules.**

*Made for Linux. Powered by Rust. Best enjoyed loud.*

<sub>Built on Arch BTW</sub>

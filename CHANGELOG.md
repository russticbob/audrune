# Changelog

All notable changes to AUDRUNE will be documented in this file.

AUDRUNE follows [Semantic Versioning](https://semver.org/). Pre-release versions are marked as beta or release candidates.

## [1.0.2] - 2026-12-27

### Added
- Velvet Evening and Rivermont themes, bringing the theme collection to 17.
- Theme selector sizing adapts to the available themes.

### Fixed
- Audio backend notifications, including buffer underruns and overruns, now appear in the player status instead of corrupting terminal text. Warnings clear after five seconds without another notification; repeated errors are bounded without restarting playback.
- Linux and Windows release packages updated together.

## [1.0.1] - 2026-12-23

- Secret hotfix.

## [1.0.0] - 2026-12-23

### Stable release
- First stable release of the Linux local music player: playback, library management, playlists, queue, themes, album artwork, spectrum and equalizer.
- Added a Unix manual page, including an abbreviated keyboard guide and configuration documentation.
- Improved native terminal rendering and input responsiveness.
- Package complete runtime resources and accompanying licenses in all four distribution formats; verify every bundled runtime file and exercise clean-profile startup during CI.
- Stable release versioning, artifact names, SHA-256 checksums and automatic release publication.

## [0.8.3-rc3.2] - 2026-12-22

### Fixed
- Include all optional runtime resources in native and portable packages.
- Verify optional worker startup with a clean user profile during packaging.

## [0.8.3-rc3.1] - 2026-12-22

### Fixed
- Isolate background process output so it cannot corrupt the terminal interface.
- Correct optional startup command behavior and preserve responsive text wrapping.
- Avoid a redundant music-library scan during startup.

## [0.8.3-rc3] - 2026-12-22

### Added
- Live ten-band equalizer with eight presets, persistent gain and preamp settings, automatic headroom and a smooth peak guard.
- GOSTARS theme in Victory Green, black and white (15 selectable themes).

### Improved
- Responsive spectrum layout that adapts to available player-panel width without wrapping.
- Shared HTTP connections, independent provider request pacing, deduplicated artwork jobs and per-album retry state.
- Shorter bounded retries for transient artwork failures and separate handling of provider throttling.
- Preserve recognized bundled cover art and assignable extras from imported music ZIP archives, without overwriting distinct existing covers.
- Offer a separate confirmation to delete processed downloads, with a warning when archive entries could not be imported.

### Notes
- Online artwork remains opt-in; alternate editions may supply a different cover.
- Installation smoke tests target Arch Linux, Ubuntu 24.04 and Fedora 43 on x86-64. Broader desktop playback compatibility testing remains pending.

## [0.8.2-rc2] - 2026-12-14

### Added
- Signature crimson Audrune theme (14 selectable themes).
- Opt-in artwork diagnostics and consistent attempt/countdown status.

### Fixed
- Retain valid artwork across tracks on the same album.
- Broaden MusicBrainz queries and normalize punctuation and whitespace while validating artist and album.
- Prefer exact matches, try alternate releases, and persist release IDs across temporary cover-service failures.
- Back off temporary provider failures and reset the failure counter after successful responses.
- Avoid regenerating MPRIS artwork on every UI refresh.

### Notes
- Alternate edition artwork may differ from the original cover.
- Live artwork retrieval and album-wide caching tested on CachyOS; broader distro QA remains pending.

## [0.8.1-rc1] - 2026-12-12

### Added
- Automated x86-64 Arch, Ubuntu DEB, Fedora RPM and portable release packages with SHA-256 checksums.

### Fixed
- Replace saturated amplitude bars with a 48-band logarithmic FFT spectrum and decibel scaling.
- Smooth spectrum motion with time-based attack and decay, a 33 ms polling interval, and 32 vertical height increments.
- Preserve spectrum column alignment by disabling whitespace trimming in the player paragraph.
- Delegate seeking through the audio sample wrapper and clear buffered samples after seeking.
- Decay spectrum levels while playback is paused or finished.

### Notes
- All thirteen theme palettes remain unchanged.
- Release candidate: real-world seeking and pause/resume regression checks remain pending.

## [0.8.0-beta] - 2026-12-12

### Added
- Live, theme-aware audio spectrum visualization driven by playback samples.
- MPRIS desktop media integration with play/pause, stop, next/previous, seeking, playback state, track metadata, and local album artwork URLs.
- Local artwork materialization for desktop media clients, including cached and fallback artwork.
- Opt-in Art Discovery using MusicBrainz and Cover Art Archive, with persistent preference and local caching.

### Changed
- Expanded and refined the Now Playing interface while preserving the existing theme system.
- Updated the project roadmap and installation documentation to reflect implemented functionality.

### Notes
- MPRIS integration is Linux desktop functionality and requires a session D-Bus.
- Audio spectrum display is terminal-rendered; visual fidelity depends on terminal font and Unicode support.

## [0.7.5-beta] - 2026-12-02

- Mounted-drive shortcuts and responsive library manager controls.
- Live library refresh after location changes and successful imports.
- Metadata-based artist/album organization for individual audio and ZIP imports.
- Exact decoded-audio duplicate detection within the destination album.
- Background import processing and imported/duplicate counts.
- Optional deletion of fully processed audio-only downloads, including duplicate-only imports.
- Archives with additional entries are retained.

Known limitations: synchronous library rescans, exact rather than perceptual duplicate matching, no automatic reorganization of existing libraries, and permanent rather than Trash deletion.

## [0.7.4-beta] - 2026-12-01

### Added
- Persistent multiple library locations, directory browser and import destination selection.
- Thirteen selectable themes with live previews and saved preferences.
- Downloads monitoring and confirmation-based audio and music ZIP importing.
- Permanent path-based ignore option and optional original ZIP deletion after successful import.
- ZIP path and size checks, non-overwriting copies and matching-name/content duplicate detection.

### Changed
- Recursive library scanning deduplicates canonical paths and avoids directory loops.
- Arch package version updated to 0.7.4-1.

### Known limitations
- Restart required to reload imported tracks or changed library locations.
- Imports copy tracks directly into the destination; metadata-based folder organization is pending.
- Download completion is estimated by modification age; retained successful imports may prompt again after restart.
- ZIP deletion is permanent, not Trash.

## [0.7.3-beta] - 2026-10-26

### Added
- Command-line argument parsing using `clap`.
- `-h`, `--help` to display command-line usage.
- `-V`, `--version` to display the installed application version.
- `-i`, `--import <FILE>` to import local M3U and M3U8 playlists.
- Automatic playlist naming based on the imported filename.
- Playlist importing without launching the interactive player.

### Changed
- Updated the Arch Linux package to version `0.7.3-1`.
- Updated Rust dependencies and lockfile.

### Verified
- Successful CLI help and version output.
- Successful import of an M3U8 playlist containing a local audio file.
- Successful installation using the Arch Linux `PKGBUILD`.

---

## Earlier Releases

Earlier beta releases predate this changelog. Their changes can be reviewed in the Git commit history and release tags.

[0.

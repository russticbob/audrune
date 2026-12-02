# Changelog

All notable changes to AUDRUNE will be documented in this file.

AUDRUNE follows [Semantic Versioning](https://semver.org/). Pre-release versions are marked as beta.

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

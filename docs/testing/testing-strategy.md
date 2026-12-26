# Testing Strategy

> Rust unit and integration tests for core logic, plus the manual UI/installer checklist.

---

## Overview

The workspace tests run without real FFmpeg: a small `fake-ffmpeg` binary stands in for `ffmpeg.exe`
and behaves based on the input file's content. `cargo test --workspace` covers bitrate math, trim
command construction, duration/progress parsing (43 recorded cases), the FFmpeg runner (progress,
cancel, failure cleanup), copy/remux, frame extraction, update manifest/version parsing, WinHTTP
release-check and MSI download (against a local TCP server), the ~19MB target/copy threshold, and
CLI argument parsing.

## Context Snapshot

- **39 tests**: 23 core unit + 8 core integration + 5 GUI unit + 3 CLI argument tests
- Core unit tests: `native/crates/core/src/lib.rs`, `native/crates/core/src/update.rs`
- Core integration tests: `native/crates/core/tests/runner.rs` with `tests/bin/fake_ffmpeg.rs`
- Update tests spin up a `TcpListener` on `127.0.0.1` and exercise WinHTTP check/download/SHA-256
- GUI, MSI and the shell extension are verified manually (screenshots, UI Automation, msiexec)

## When to Read This

- Writing new tests or changing core/FFmpeg/update logic
- Adding GUI features or changing UI copy

### Read With

- `docs/features/compression-workflow.md` [[docs/features/compression-workflow]]
- `docs/reference/constants.md` [[docs/reference/constants]]
- `docs/integrations/ffmpeg.md` [[docs/integrations/ffmpeg]]

## Running Tests

```powershell
cargo test --workspace --manifest-path native\Cargo.toml
cargo test -p borncompress-core --manifest-path native\Cargo.toml -- --nocapture
cargo clippy --workspace --all-targets --manifest-path native\Cargo.toml
```

## Test Layout

```text
native/crates/core/src/lib.rs            # unit tests: bitrate, commands, trim, duration/progress, copy, cleanup
native/crates/core/src/update.rs         # version/manifest parsing, local WinHTTP check + download tests
native/crates/core/tests/cases.jsonl     # 43 recorded parse_ffmpeg_time cases
native/crates/core/tests/runner.rs       # integration tests with fake-ffmpeg
native/crates/core/tests/bin/fake_ffmpeg.rs
native/crates/cli/src/main.rs            # arg parsing + default output names
```

### Fake FFmpeg

Behaviour comes from the input file content (parallel-safe, no env vars):

- Duration probe (`-hide_banner -i <input>`, 3 args): prints `Duration: HH:MM:SS.ss` from
  `DURATION=65.04` in the file, exits 1 like real FFmpeg; unknown file exits 1 with invalid-data stderr
- `-version` → succeeds; `lavfi` NVENC probe → exits 0
- `-frames:v 1` frame extraction → writes `fake-jpeg` (fails with `FAIL`)
- encode → emits `time=…\r` progress (0/25/50/75/100 %), writes fake output
- `SLEEP` → creates partial output early and emits progress for 3 s (cancel test)
- `FAIL` → `Permission denied` on stderr, exit 1
- `-c copy` remux → writes a small file

### What Is Covered

| Area | Tests |
|------|-------|
| Bitrate formula / ranges / formatting | `bitrate_matches_python_examples`, `bitrate_ranges_by_duration`, `formats_durations` |
| Target / output name / settings | `target_and_output_name` (18.2 MB target, 19.5 MiB copy limit, `_compressed_19mb.mp4`), `settings_remember_output_dir_and_fallback` (saved folder, missing folder fallback, bad JSON), `settings_keep_volume_and_output_dir_together`, `trim_volume_levels_and_mute` |
| GUI helpers | `explorer_select_argument_quotes_only_the_path` (`Show in folder` raw argument for spaced and Thai paths) |
| Progress parser (43 cases) | `parses_progress_times`, `string_cases_match_the_python_recording` |
| Duration parsing / ffmpeg-only probe | `parses_ffmpeg_duration_lines`, `video_duration_reads_ffmpeg_output` |
| Command builder incl. trim | `build_command_x264_structure`, `build_command_nvenc_and_fast_mode`, `build_command_rejects_too_long_video`, `build_command_accepts_custom_target_and_audio` (trim `-ss`/`-t` + clip bitrate) |
| Discovery / encoder | `finds_ffmpeg_beside_executable`, `encoder_override_skips_detection`, `nvenc_probe_success_selects_nvenc` |
| Copy/remux/cleanup | `copy_threshold_and_mp4_copy` (19.5 MiB limit), `failed_remux_removes_partial_output`, `remove_partial_handles_missing_and_existing_files`, `remux_uses_fake_ffmpeg_and_cleans_up_on_failure` |
| Runner | `run_ffmpeg_reports_progress_and_output_size`, `run_ffmpeg_cancel_kills_child_and_removes_partial`, `run_ffmpeg_failure_removes_partial_and_keeps_details` |
| Frame extraction | `extract_frame_writes_preview_and_reports_failures` |
| Trim geometry / video fit | `timeline_round_trips_and_clamps`, `timeline_survives_missing_size_and_duration`, `snap_matches_displayed_tenths_and_keeps_exact_end`, `fit_letterboxes_and_pillarboxes` |
| Update | `parses_and_compares_versions`, `parses_manifest_and_rejects_incomplete`, `update_check_reads_release_and_manifest`, `download_verifies_checksum_and_reports_progress` |
| CLI args / names | `parses_positional_and_flags`, `help_and_version_flags`, `default_output_names` (`_compressed_19mb.mp4`) |

## Manual Checks

Run `dist\BornCompress.exe` after `.\native\package.ps1`:

- [ ] Empty state: `Choose video` focused; Enter opens the native picker with the Video filter.
- [ ] Right-click a video in Explorer → BornCompress opens on the Trim screen for that clip and the taskbar and title bar show the BornCompress icon. Use the real menu (or invoke the registered COM command): launching the exe directly does not exercise the package surrogate.
- [ ] Pick a file → `Video`, `Save to` (`{stem}_compressed_19mb.mp4`), `Trim` rows show; button reads `Compress to ~19MB`; tooltips show full path.
- [ ] Save to: choose a folder once and restart the app; a new input defaults to `{stem}_compressed_19mb.mp4` in that folder (`%APPDATA%\BornCompress\settings.json`). Deleting the folder makes the next input fall back next to the source.
- [ ] Change save location normalizes the extension to `.mp4`.
- [ ] Drop a video on the window → selects it.
- [ ] Trim: the video plays with sound; dragging a handle shows that frame and updates the times;
      Play stops at the end handle; arrow keys move a focused handle; resizing keeps the aspect
      ratio; a rotated phone video is upright; an FLV shows stills with Play disabled. Apply shows the range on the main screen; Compress output has
      the selected duration (`ffmpeg -hide_banner -i out.mp4` shows e.g. `Duration: 00:00:04.00`).
- [ ] Trim volume: the slider changes loudness while playing, 0 shows the mute icon, moving it unmutes; level and mute survive closing the app right after a change.
- [ ] Trim > 5 minutes on a long source asks the dialog; a short trim of a long source does not.
- [ ] `Reset` + Apply clears the trim; Cancel keeps the previous trim.
- [ ] Untrimmed file ≤ 19.5 MiB → Done with copy result; trimmed or larger files encode to ~18 MB.
- [ ] CLI: writes `_compressed_19mb.mp4` (~18 MB on a long 1080p clip) and copies an untrimmed 10–19.5 MiB file.
- [ ] Cancel during encode returns to the form with no partial file.
- [ ] Close the window during encode → app exits fast, no `ffmpeg.exe` child, no partial output.
- [ ] Over-5-minute untrimmed video → `ContentDialog`; Cancel returns to form.
- [ ] Invalid/corrupt input → `Couldn't read this video` InfoBar + `Details`.
- [ ] Done: `Open video`, `Show in folder` (opens the output folder with the file selected, including paths with spaces), `Compress another`.
- [ ] Light/dark (`BORNCOMPRESS_THEME=light|dark` QA override) and long Thai/Unicode paths.
- [ ] Update: with `BORNCOMPRESS_UPDATE_FEED` pointing to a mock release, banner shows
      `Version X is available`; `Install update` downloads, verifies SHA-256, launches msiexec and
      closes; a bad checksum shows the update error InfoBar.
- [ ] MSI: run elevated (`msiexec /i installer\out\BornCompress-Setup.msi /passive` and accept UAC)
      installs 47 files to `C:\Program Files\BornCompress`, Public Desktop + All Users Start Menu
      shortcuts, uninstall entry, `HKLM\Software\BornCompress\InstallDir`, signer cert in
      `LocalMachine\TrustedPeople`, sparse shell package `1.5.4.0` registered; Windows 11 main
      right-click menu shows **Compress to ~19MB** and opens Trim. Uninstall removes folder,
      shortcuts, package, cert and registry keys.
- [ ] Normal (non-Fast) compress on FFmpeg 9.1 succeeds; 10-bit/HDR source encodes to 8-bit H.264.
- [ ] MSI with UI: install, open from the last page, repair, uninstall while the app runs, and cancel
      during copying (nothing may remain in `C:\Program Files\BornCompress`).
- [ ] Upgrade from the published 1.4.1 (per-user) MSI: one uninstall entry, one app folder and one set of
      shortcuts remain.
- [ ] Auto-update on a per-machine install shows the UAC prompt, installs the new MSI, and keeps
      desktop shortcut + context menu working.
- [ ] Sparse shell package builds and signs; registration + unregistration leave no package or
      certificate behind.

## CI

`.github/workflows/release.yml` runs `cargo test --workspace --manifest-path native\Cargo.toml` on
every `v*` tag before building the MSI. For per-PR CI, add a workflow running the same command on
`windows-latest` with `dtolnay/rust-toolchain@stable`; GUI/MSI smoke tests need a Windows desktop
session and stay manual.

---

Related: [[docs/features/compression-workflow]] | [[docs/reference/constants]] | [[docs/integrations/ffmpeg]] | [[docs/build/build-and-release]]

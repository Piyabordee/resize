# Coding Style Rules (Stable)

These rules are stable and must not be relaxed by task-level prompts.

1. **Rust workspace layout** - `native/crates/core` holds all rules (bitrate, trim args, FFmpeg commands, runner, duration/progress parsing, frame extraction, update logic). `crates/gui` is the WinUI 3 app (`BornCompress.exe`), `crates/cli` is the console binary (`BornCompress-cli.exe`), `crates/bench` is the benchmark. Do not move compression logic into the GUI or CLI.

2. **English UI strings** - all user-facing text is in English. When adding or modifying UI strings, check `docs/reference/ui-strings.md` for existing wording.

3. **No botsplaining** - no helper paragraphs, no subtitle repeating a label, no `Status:` prefix, no success dialogs, no explanation of internal copy/remux behavior. Errors state cause + next step; raw output stays under `Details`.

4. **UTF-8 encoding** - source files are UTF-8; identifiers, comments, and docs are English.

5. **FFmpeg only** - never hardcode a specific FFmpeg path and do not depend on `ffprobe`. Use `borncompress_core::find_ffmpeg()` and handle `None` (GUI InfoBar, CLI message + exit 1).

6. **Windows target** - child processes use `CREATE_NO_WINDOW`; paths are `PathBuf`/`OsString` passed directly to `Command` (no lossy conversions for real arguments).

7. **Threading** - worker threads never touch UI objects. They send `Message` values through `ComponentCompletion` (or return once from `spawn_background`). UI updates happen in `update`/`view`; `CompressApp::drop` cancels and joins the compression worker and removes trim temp files.

8. **windows-reactor is pinned preview** - keep `=0.101.0` unless deliberately upgrading (no `MediaPlayerElement`; trim plays through `MediaPlayer` into a `SwapChainPanel`, FFmpeg stills as fallback).

9. **Version + release stay in sync** - workspace version in `native/Cargo.toml` is the single source; release tags are `vX.Y.Z` and the workflow uploads `BornCompress-Setup.msi` + `latest.json` for the in-app updater.

10. **No speculative features** - no configuration systems for single-use code, no abstractions for one-off operations, no error handling for impossible scenarios.

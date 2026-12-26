# BornCompress — Design System

This document records the UI design of **BornCompress** (v1.5.0), a native Windows 11 WinUI 3 app.
The brand kit in `assets/brand/` supplies the logo, icons and banner; this file covers how the brand
is applied inside the app and installer.

Source of truth in code:

| What | Where |
| --- | --- |
| Design tokens | WinUI theme resources via `ThemeBrush`, `FontWeight`; brand colour lives in brand art |
| Shared row/feedback helpers | `native/crates/gui/src/main.rs` (`file_row`, `error_view`, `update_banner`) |
| App icon / window icon | `assets/brand/borncompress.ico` (embedded by `native/crates/gui/build.rs`) |
| Main window | `native/crates/gui/src/main.rs` (`CompressApp`) |
| Trim screen | `native/crates/gui/src/trim.rs` (`TrimState::view`), playback in `player.rs` |
| Confirmation dialog | `ContentDialog` in `CompressApp::view` |
| Installer screens | `installer/Ui.wxs`; artwork `installer/assets/hero.bmp`, made by `installer/make-art.ps1` |
| Context menu | `shell_extension/CompressVideoExtension.cpp`, `AppxManifest.xml` |

---

## 1. Direction

A small, single-purpose Windows 11 utility that looks like it shipped with the OS: one window,
Fluent controls, Mica surface, Windows light/dark theme. The BornCompress identity lives in the
app icon, the installer art and the brand mark/wordmark, not in painted cards or decorative chrome.

Rules that keep it out of the "generated template" look:

- No painted surfaces or cards around groups; the Mica surface is the background.
- One accent (the system Accent button style) used only for the current primary action.
- No taglines, helper paragraphs, or subtitles repeating the control labels.
- No decorative icons, status dots, badges, or entrance animations.
- Every state lives in the same window and replaces the content in place.
- Real product data only (trim range, duration, version availability, download percent).

---

## 2. Colour and Theme

| Role | Token / mechanism |
| --- | --- |
| Window surface | `WindowVisuals::backdrop(SystemBackdrop::Mica)` with a transparent root border |
| Drag-over feedback | Root `Border.background(ThemeBrush::CardBackground)` |
| Primary text | `ThemeBrush::PrimaryText` (WinUI default foreground) |
| Secondary text | Primary text at `opacity(0.72)`; adapts to light/dark |
| Primary action | `ButtonStyle::Accent` (follows the Windows accent and theme states) |
| Secondary action | Default WinUI `Button` |
| Quiet action (`Later`, `Reset`, `Compress another`) | `ButtonStyle::Subtle` |
| Errors | WinUI `InfoBar`, `InfoBarSeverity::Error` |
| Progress | WinUI `ProgressBar` default accent, determinate or indeterminate |
| Trim bar | `CardBackground` + `CardStroke`, 8 px radius; track is `PrimaryText` at 12% |
| Trim selection | `Accent` fill at 30%, 2 px `Accent` top/bottom edges, Accent handles; playhead `PrimaryText` |
| Brand colours (`#182232` / `#245281` / light-blue mark) | Brand assets, installer BMPs and window/installer icons only; never hardcoded in app controls |

`BORNCOMPRESS_THEME=light|dark` is a hidden QA override for screenshots; normal runs use
`WindowTheme::System`. Legacy `BORNCODE_THEME` still works.

---

## 3. Typography

| Role | Style |
| --- | --- |
| UI text | System font (Segoe UI Variable, Windows Thai fallback) |
| Section labels (`Video`, `Save to`, `Trim`) | 12 px, 72% opacity |
| File names / row titles | 16 px semibold, character-ellipsis + full-path tooltip |
| Working / done / empty / trim headings | 18–34 px semibold |
| Trim times (`0:39.5`, `10.0 s`, `0:49.5`) | 14 px; selected duration semibold |
| Details text | 12 px, 72% opacity, selectable, wrapped |

The BornCompress wordmark stays inside the brand PNG/SVG assets.

---

## 4. Layout and States

- **Window**: `460 × 448` for the selected state, `460 × 384` for the empty/working/done states, `800 × 640` for Trim
  (minimum `520 × 420`); height grows for an error InfoBar (+132), an update banner (+88 / +108 while downloading)
  and an applied trim (+20); resizable, minimum `380 × 300`.
- **Root**: 24 px side padding, 20 px top/bottom padding, wrapped in a vertical `ScrollViewer`
  (`Auto` scrollbar, horizontal disabled) for large text/DPI safety.
- **Empty**: centered with 44 px top margin: `Drop a video here` (18 px semibold) and Accent
  `Choose video`. No card. Dropping a file anywhere on the window selects it.
- **Selected (idle)**: rows for `Video`, `Output size` radio group (`~9MB` default / `~19MB`), `Save to`, `Trim`
  (`Full video` or `0:02.0 to 0:06.0` + `4.0 s`, button `Trim`), checkbox `Fast mode (720p, 30 fps)`, full-width
  Accent `Compress to ~9MB` or `Compress to ~19MB`. Each row has a semibold title, secondary size/folder line,
  right-aligned `Change` / `Trim` button with distinct automation names.
- **Trim**: command row (`Cancel` left, `Trim` centred, `Reset` Subtle + `Apply` Accent right), the
  video letterboxed on Mica and filling the window, one bar with Play/Pause, the track and
  Mute/Unmute, then start time, selected duration and end time. Handles (16 px) sit outside the
  selection and snap to 0.1 s; pressing the track moves the playhead inside the selection. Playback
  stops at the end handle and returns to the start handle. A `ProgressRing` covers the video while
  it opens. Videos Windows can't play show FFmpeg still frames with Play and Mute disabled.
- **Working**: `Compressing` (20 px semibold), output file name, percent (32 px semibold),
  `ProgressBar` (indeterminate until the first timestamp), right-aligned `Cancel` / `Cancelling…`.
- **Done**: output file name, size (34 px semibold), `Open video` (Accent) + `Show in folder`,
  and `Compress another` (Subtle).
- **Long-video confirmation**: `ContentDialog` over the selected state:
  `Compress a {duration} video?` / `Output may look softer.` / `Compress` + `Cancel` (default
  `Cancel`).
- **Error**: InfoBar at the top of the current state; raw stderr in a collapsed `Details`
  Expander (selectable). Closing the InfoBar dismisses it.
- **Update banner** (launch check only, shown in idle/done): `Version X.Y.Z is available` with
  `Install update` + `Later`; while downloading `Downloading update… NN%` + progress bar; failures
  show an InfoBar `Couldn't install the update` with `Details`.

---

### Installer

Every page is the navy hero with the logo (`#182232` to `#245281`), one title, at most one short line,
and its buttons at the bottom right. There is no license, folder or feature page. The hero ends where
the text begins, so text never sits on artwork.

---

## 5. Copy Rules (No Botsplaining)

- Labels name controls or actions; no subtitles repeating them.
- No idle status line; no success dialogs; the Done state is the result.
- No explanation of internals the user did not ask for (copy vs re-encode, bitrate formulas).
- Errors state what happened + one next step; raw output stays under `Details`.
- Trim copy is data only (`0:39.5`, `10.0 s`).
- Update copy is status + action (`Version 2.0.0 is available`, `Install update`, `Later`).

Removed from the earlier builds: the old tagline, `Status: Ready`, prefix `Status:`, `BornCode •`
dialog titles, success/`Copied without re-encoding.` message boxes, the missing-file dialog, raw
stderr modals, and middle-dot punctuation.

See `docs/reference/ui-strings.md` for the full string table.

---

## 6. Motion and Accessibility

- Motion is limited to built-in `ProgressBar` animation and XAML control states.
- Keyboard: `Choose video` takes initial focus; Tab reaches `Change`, `Trim`, fast mode and the
  primary action; on a trim handle Left/Right move 0.1 s (Shift: 1 s), Home/End jump to the limits and Space plays; `ContentDialog` traps focus and
  closes on Escape.
- Accessible names: `Change` buttons carry distinct automation names (`Change video`,
  `Change save location`, `Trim video`); progress exposes busy state/percent; trim handles are named
  `Trim start, 0:39.5` / `Trim end, 0:49.5`; file names have full-path tooltips.
- Drop is never the only path; `Choose video` is always available.
- Light and dark both use WinUI theme brushes for contrast.

---

## 7. Screenshots

| Shot | File |
| --- | --- |
| Installer: install, progress, done | `docs/demo/installer-welcome.png`, `installer-progress.png`, `installer-done.png` |
| Installer: maintenance, app in use, removed | `docs/demo/installer-maintenance.png`, `installer-in-use.png`, `installer-removed.png` |
| Installer: confirm cancel, cancelled, failed | `docs/demo/installer-cancel-confirm.png`, `installer-cancelled.png`, `installer-failed.png` |
| App: empty, selected, trimmed | `docs/demo/app-empty.png`, `app-selected.png`, `app-trimmed.png` |
| Trim | `docs/demo/app-trim.png` |
| Compressing, done | `docs/demo/app-progress.png`, `app-done.png` |
| Long video, too long, unreadable | `docs/demo/app-long.png`, `app-too-long.png`, `app-error.png` |
| Update available, downloading | `docs/demo/app-update.png`, `app-update-download.png` |
| Light theme | `docs/demo/app-trim-light.png`, `app-trimmed-light.png` |
| Context menu (video) | `docs/demo/context-menu-video.png` |
| Context menu (text file) | `docs/demo/context-menu-non-video.png` |

Design QA (unslop pass): no cards, no icon tiles, no tracked caps, no middle-dot meta, no filler
captions, no status dots. A single accent action per state.

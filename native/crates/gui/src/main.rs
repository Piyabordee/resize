#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod player;
mod trim;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use borncompress_core::{
    CancelFlag, CoreError, EncodeOptions, MAX_WARN_DURATION_SECONDS, RunOutcome, TrimRange,
    TrimVolume, UpdateInfo, build_ffmpeg_command, check_for_update, copy_or_remux,
    default_output_path, detect_h264_encoder, download_update, env_flag, extract_frame,
    find_ffmpeg, format_duration, get_video_duration, install_update, load_default_output_dir,
    load_trim_volume, remember_output_dir, remember_trim_volume, remove_partial_output, run_ffmpeg,
    same_file_path, should_copy_source,
};
use windows_pickers::{OpenFilePicker, SaveFilePicker};
use windows_reactor::*;

use player::Player;
use trim::{DragTarget, Handle, MIN_TRIM_SPAN, Metrics, TrimState};

// ---------------------------------------------------------------------------
// Constants / copy
// ---------------------------------------------------------------------------

const APP_NAME: &str = "BornCompress";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const VIDEO_EXTENSIONS: [&str; 15] = [
    "mp4", "mkv", "avi", "mov", "webm", "m4v", "wmv", "flv", "ts", "mts", "m2ts", "mpg", "mpeg",
    "3gp", "ogv",
];
const PREVIEW_FILTER: &str = "scale=960:540:force_original_aspect_ratio=decrease";
const TRIM_TICK: Duration = Duration::from_millis(33);
const VOLUME_SAVE_DELAY: Duration = Duration::from_millis(400);

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
struct Startup {
    path: Option<PathBuf>,
    fast: bool,
}

#[derive(Clone)]
struct Pending {
    duration: f64,
    command: Vec<OsString>,
    output: PathBuf,
}

enum Screen {
    Idle,
    Trim(Box<TrimState>),
    Working {
        output: PathBuf,
        percent: Option<u32>,
        cancelling: bool,
    },
    Done {
        output: PathBuf,
        size_mb: f64,
    },
}

#[derive(Clone)]
enum UpdateState {
    Available(UpdateInfo),
    Downloading { percent: u32 },
    Failed(String),
}

#[derive(Clone)]
struct UiError {
    title: String,
    message: String,
    details: String,
}

impl UiError {
    fn ffmpeg_missing() -> Self {
        Self {
            title: "FFmpeg is missing".to_string(),
            message: "Reinstall BornCompress to restore it.".to_string(),
            details: String::new(),
        }
    }

    fn picker(error: String) -> Self {
        Self {
            title: "Couldn't open the file picker".to_string(),
            message: "Try again.".to_string(),
            details: error,
        }
    }

    fn from_failure(kind: FailKind, details: String) -> Self {
        match kind {
            FailKind::ReadVideo => Self {
                title: "Couldn't read this video".to_string(),
                message: "Choose a different file.".to_string(),
                details,
            },
            FailKind::TooLong => Self {
                title: "Video is too long for 19 MB".to_string(),
                message: "Compress a shorter clip.".to_string(),
                details,
            },
            FailKind::SaveOutput => Self {
                title: "Couldn't save the output".to_string(),
                message: "Choose another save location.".to_string(),
                details,
            },
            FailKind::EncodeFailed => Self {
                title: "Compression failed".to_string(),
                message: "Try another video, or check Details.".to_string(),
                details,
            },
            FailKind::Internal => Self {
                title: "Couldn't start compression".to_string(),
                message: "Reinstall BornCompress if this keeps happening.".to_string(),
                details,
            },
        }
    }
}

#[derive(Clone, Copy)]
enum FailKind {
    ReadVideo,
    TooLong,
    SaveOutput,
    EncodeFailed,
    Internal,
}

#[derive(Clone)]
enum WorkerEvent {
    Progress(u32),
    Done {
        output: PathBuf,
        size_mb: f64,
    },
    NeedsConfirm {
        duration: f64,
        command: Vec<OsString>,
        output: PathBuf,
    },
    Cancelled,
    Failed {
        kind: FailKind,
        details: String,
    },
}

enum Message {
    ChooseVideo,
    VideoPicked(Result<Option<PathBuf>, String>),
    ChooseOutput,
    OutputPicked(Result<Option<PathBuf>, String>),
    Dropped(Option<PathBuf>),
    DragActive(bool),
    FastChanged(bool),
    Compress,
    Cancel,
    ConfirmClosed(ContentDialogResult),
    Worker(WorkerEvent),
    OpenVideo,
    ShowInFolder,
    CompressAnother,
    DismissError,
    // Trim
    OpenTrim,
    TrimSurface(Metrics),
    TrimDragStart {
        target: DragTarget,
        x: f64,
        window_x: f64,
    },
    TrimDragMove(f64),
    TrimDragEnd,
    TrimNudge(Handle, f64),
    TrimPlayPause,
    TrimMute,
    TrimVolume(f64),
    SaveVolume,
    TrimTick,
    TrimReset,
    TrimPreviewReady {
        session: u64,
        generation: u64,
        path: PathBuf,
    },
    TrimReady {
        session: u64,
        duration: f64,
        start: f64,
        end: f64,
        player: Option<Player>,
    },
    TrimFailed {
        session: u64,
        kind: FailKind,
        details: String,
    },
    TrimApply,
    TrimCancel,
    // Update
    UpdateFound(UpdateInfo),
    InstallUpdate,
    DismissUpdate,
    UpdateProgress(u32),
    UpdateDownloaded(Result<PathBuf, String>),
}

struct CompressApp {
    tools: Option<PathBuf>,
    input: Option<PathBuf>,
    input_size: Option<u64>,
    output: Option<PathBuf>,
    trim: Option<TrimRange>,
    trim_dir: Option<PathBuf>,
    trim_session: u64,
    fast_mode: bool,
    default_output_dir: Option<PathBuf>,
    volume: TrimVolume,
    /// Set while a volume change waits to be saved.
    volume_save: Option<ComponentTimer>,
    screen: Screen,
    error: Option<UiError>,
    pending: Option<Pending>,
    cancel_flag: Option<CancelFlag>,
    worker: Option<thread::JoinHandle<()>>,
    update: Option<UpdateState>,
    drag_active: bool,
}

impl Component for CompressApp {
    type Input = Startup;
    type Message = Message;

    fn create(input: &Startup, context: &ComponentContext<Self>) -> Self {
        let tools = find_ffmpeg();
        let mut app = Self {
            error: tools.is_none().then(UiError::ffmpeg_missing),
            tools,
            input: None,
            input_size: None,
            output: None,
            trim: None,
            trim_dir: None,
            trim_session: 0,
            fast_mode: input.fast,
            default_output_dir: load_default_output_dir(),
            volume: load_trim_volume(),
            volume_save: None,
            screen: Screen::Idle,
            pending: None,
            cancel_flag: None,
            worker: None,
            update: None,
            drag_active: false,
        };
        if let Some(path) = &input.path {
            app.set_input(path.clone());
            app.open_trim(context);
        }

        // Update check runs once when the app opens, off the UI thread.
        let completion = context.completion();
        let current = APP_VERSION.to_string();
        thread::spawn(move || {
            if let Some(info) = check_for_update(&current) {
                let _ = completion.complete(Message::UpdateFound(info));
            }
        });
        app
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::ChooseVideo => {
                let accepted = OpenFilePicker::new()
                    .title("Choose video")
                    .filter_extensions("Video", VIDEO_EXTENSIONS)
                    .filter_all()
                    .request(context, |result| {
                        Message::VideoPicked(result.map_err(|error| error.to_string()))
                    });
                if !accepted {
                    self.error = Some(UiError::picker(
                        "The picker is busy. Try again.".to_string(),
                    ));
                }
            }
            Message::VideoPicked(Ok(Some(path))) => self.set_input(path),
            Message::VideoPicked(Ok(None)) => {}
            Message::VideoPicked(Err(error)) => self.error = Some(UiError::picker(error)),
            Message::ChooseOutput => {
                let current_name = self
                    .output
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| {
                        default_output_path(Path::new("video"), None)
                            .to_string_lossy()
                            .into_owned()
                    });
                let parent = self
                    .output
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf);
                let mut picker = SaveFilePicker::new()
                    .title("Save output")
                    .filter_extensions("MP4 video", ["mp4"])
                    .filter_all()
                    .suggested_name(current_name)
                    .default_extension("mp4");
                if let Some(parent) = parent {
                    picker = picker.default_folder(parent);
                }
                let accepted = picker.request(context, |result| {
                    Message::OutputPicked(result.map_err(|error| error.to_string()))
                });
                if !accepted {
                    self.error = Some(UiError::picker(
                        "The picker is busy. Try again.".to_string(),
                    ));
                }
            }
            Message::OutputPicked(Ok(Some(path))) => {
                let path = normalize_output(path);
                if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
                    let _ = remember_output_dir(&path);
                    self.default_output_dir = Some(parent.to_path_buf());
                }
                self.output = Some(path);
                self.error = None;
            }
            Message::OutputPicked(Ok(None)) => {}
            Message::OutputPicked(Err(error)) => self.error = Some(UiError::picker(error)),
            Message::Dropped(Some(path)) if matches!(self.screen, Screen::Idle) => {
                self.drag_active = false;
                if path.is_file() {
                    self.set_input(path);
                }
            }
            Message::Dropped(_) => self.drag_active = false,
            Message::DragActive(active) => self.drag_active = active,
            Message::FastChanged(checked) => self.fast_mode = checked,
            Message::Compress => {
                if matches!(self.screen, Screen::Idle) {
                    self.begin_job(context.completion());
                }
            }
            Message::Cancel => {
                if let Screen::Working { cancelling, .. } = &mut self.screen
                    && !*cancelling
                {
                    *cancelling = true;
                    if let Some(flag) = &self.cancel_flag {
                        flag.cancel();
                    }
                }
            }
            Message::ConfirmClosed(result) => {
                let Some(pending) = self.pending.take() else {
                    return;
                };
                if matches!(result, ContentDialogResult::Primary) {
                    let cancel = CancelFlag::new();
                    self.cancel_flag = Some(cancel.clone());
                    self.error = None;
                    self.screen = Screen::Working {
                        output: pending.output.clone(),
                        percent: None,
                        cancelling: false,
                    };
                    let completion = context.completion();
                    self.worker = Some(thread::spawn(move || {
                        run_encoding_worker(
                            pending.command,
                            pending.output,
                            pending.duration,
                            cancel,
                            completion,
                        );
                    }));
                }
            }
            Message::Worker(event) => self.on_worker_event(event),
            Message::OpenVideo => {
                if let Screen::Done { output, .. } = &self.screen
                    && let Err(error) = open_with_shell(output)
                {
                    self.error = Some(UiError {
                        title: "Couldn't open the video".to_string(),
                        message: "Use Show in folder instead.".to_string(),
                        details: error,
                    });
                }
            }
            Message::ShowInFolder => {
                if let Screen::Done { output, .. } = &self.screen
                    && let Err(error) = show_in_folder(output)
                {
                    self.error = Some(UiError {
                        title: "Couldn't open the folder".to_string(),
                        message: "Open Explorer and find the file there.".to_string(),
                        details: error,
                    });
                }
            }
            Message::CompressAnother => {
                self.input = None;
                self.input_size = None;
                self.output = None;
                self.trim = None;
                self.error = None;
                self.pending = None;
                self.cancel_flag = None;
                self.drag_active = false;
                self.screen = Screen::Idle;
            }
            Message::DismissError => self.error = None,

            // ---- Trim -------------------------------------------------------
            Message::OpenTrim => self.open_trim(context),
            Message::TrimSurface(metrics) => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.set_metrics(metrics);
                }
            }
            Message::TrimDragStart {
                target,
                x,
                window_x,
            } => self.edit_trim(context, |state| state.begin_drag(target, x, window_x)),
            Message::TrimDragMove(window_x) => {
                let dragged = match &mut self.screen {
                    Screen::Trim(state) => state.drag_to(window_x),
                    _ => false,
                };
                if dragged {
                    self.refresh_frame(context);
                }
            }
            Message::TrimDragEnd => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.end_drag();
                }
            }
            Message::TrimNudge(handle, delta) => {
                self.edit_trim(context, |state| state.nudge(handle, delta));
            }
            Message::TrimReset => self.edit_trim(context, TrimState::reset),
            Message::TrimPlayPause => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.toggle_play();
                    state.timer = state
                        .playing
                        .then(|| context.set_timeout(TRIM_TICK, Message::TrimTick));
                }
            }
            Message::TrimTick => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.tick();
                    state.timer = state
                        .playing
                        .then(|| context.set_timeout(TRIM_TICK, Message::TrimTick));
                }
            }
            Message::TrimMute => self.set_volume(self.volume.toggled(), context),
            Message::TrimVolume(percent) => {
                // The slider also reports values set by the view; those must not unmute.
                if self.volume.with_level(percent).percent != self.volume.percent {
                    self.set_volume(self.volume.with_level(percent), context);
                }
            }
            Message::SaveVolume => self.save_volume(),
            Message::TrimPreviewReady {
                session,
                generation,
                path,
            } => {
                if let Screen::Trim(state) = &mut self.screen
                    && state.session == session
                    && state.frame_generation.load(Ordering::SeqCst) == generation
                {
                    state.frame = Some(path);
                }
            }
            Message::TrimReady {
                session,
                duration,
                start,
                end,
                player,
            } => {
                let mut ready = false;
                if let Screen::Trim(state) = &mut self.screen
                    && state.session == session
                    && state.preparing
                {
                    state.preparing = false;
                    state.duration = duration;
                    state.start = start;
                    state.end = end;
                    state.playhead = start;
                    state.set_player(player);
                    ready = true;
                }
                if ready {
                    self.refresh_frame(context);
                }
            }
            Message::TrimFailed {
                session,
                kind,
                details,
            } => {
                let matches_session =
                    matches!(&self.screen, Screen::Trim(state) if state.session == session);
                if matches_session {
                    self.screen = Screen::Idle;
                    self.error = Some(UiError::from_failure(kind, details));
                    self.cleanup_trim_dir();
                }
            }
            Message::TrimApply => {
                let apply = match &self.screen {
                    Screen::Trim(state) if !state.preparing => Some(state.range()),
                    _ => None,
                };
                if let Some(trim) = apply {
                    self.trim = trim;
                    self.screen = Screen::Idle;
                    self.error = None;
                    self.cleanup_trim_dir();
                }
            }
            Message::TrimCancel => {
                if matches!(self.screen, Screen::Trim(_)) {
                    self.screen = Screen::Idle;
                    self.cleanup_trim_dir();
                }
            }

            // ---- Update -----------------------------------------------------
            Message::UpdateFound(info) => {
                if self.update.is_none() {
                    self.update = Some(UpdateState::Available(info));
                }
            }
            Message::DismissUpdate => self.update = None,
            Message::InstallUpdate => {
                if let Some(UpdateState::Available(info)) = &self.update {
                    let info = info.clone();
                    self.update = Some(UpdateState::Downloading { percent: 0 });
                    let completion = context.completion();
                    thread::spawn(move || {
                        let dest = update_dest_path();
                        let progress_completion = completion.clone();
                        let result = download_update(&info, &dest, |percent| {
                            let _ = progress_completion
                                .clone()
                                .complete(Message::UpdateProgress(percent));
                        });
                        let _ =
                            completion.complete(Message::UpdateDownloaded(result.map(|()| dest)));
                    });
                }
            }
            Message::UpdateProgress(percent) => {
                if let Some(UpdateState::Downloading { percent: current }) = &mut self.update {
                    *current = percent;
                }
            }
            Message::UpdateDownloaded(result) => match result {
                Ok(path) => match install_update(&path) {
                    Ok(()) => {
                        self.update = None;
                        let _ = context.close_window();
                    }
                    Err(error) => self.update = Some(UpdateState::Failed(error)),
                },
                Err(error) => self.update = Some(UpdateState::Failed(error)),
            },
        }
    }

    fn view(&self, _input: &Startup, context: &mut ViewContext<Self>) -> View {
        let theme = match env_flag("BORNCOMPRESS_THEME", "BORNCODE_THEME").as_deref() {
            Some("light") => WindowTheme::Light,
            Some("dark") => WindowTheme::Dark,
            _ => WindowTheme::System,
        };
        let (width, height) = self.window_size();
        let mut visuals = WindowVisuals::new()
            .client_size(width, height)
            .theme(theme)
            .backdrop(SystemBackdrop::Mica)
            .constraints(WindowConstraints {
                min_width: Some(if matches!(self.screen, Screen::Trim(_)) {
                    520.0
                } else {
                    380.0
                }),
                min_height: Some(if matches!(self.screen, Screen::Trim(_)) {
                    420.0
                } else {
                    300.0
                }),
                max_width: None,
                max_height: None,
            });
        let mut title_bar = TitleBar::new().title(APP_NAME);
        if let Some(icon) = asset_path("borncompress.ico") {
            if let Ok(image) = Icon::image_file(&icon) {
                title_bar = title_bar.icon(image);
            }
            visuals = visuals.icon(icon.to_string_lossy().into_owned());
        }
        context.window_visuals(visuals);
        context.window_title(APP_NAME);

        let content: View = match &self.screen {
            Screen::Idle => self.idle_view(context),
            Screen::Trim(state) => state.view(context),
            Screen::Working {
                output,
                percent,
                cancelling,
            } => self.working_view(output, *percent, *cancelling, context),
            Screen::Done { output, size_mb } => self.done_view(output, *size_mb, context),
        };
        let is_trim = matches!(self.screen, Screen::Trim(_));
        let body: View = if is_trim {
            content
        } else {
            ScrollViewer::new()
                .horizontal_scroll_bar_visibility(ScrollBarVisibility::Disabled)
                .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                .content(content)
                .into()
        };

        let mut root = Border::new()
            .padding(Thickness::new(24.0, 20.0, 24.0, 20.0))
            .drop_policy(DragDropPolicy::new().storage_items(
                DragDropAction::new(DragDropOperation::Copy).caption("Compress video"),
            ))
            .on_drop(context.callback(dropped_path))
            .on_drag_enter(context.callback(drag_active))
            .on_drag_over(context.callback(drag_active))
            .on_drag_leave(context.callback(|()| Message::DragActive(false)))
            .content(body);
        if self.drag_active && matches!(self.screen, Screen::Idle) {
            root = root.background(ThemeBrush::CardBackground);
        }

        let view: View = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .children((title_bar, Border::new().grid_row(1).content(root)))
            .into();
        if let Some(pending) = &self.pending {
            let body = TextBlock::new()
                .text("Output may look softer.")
                .text_wrapping(TextWrapping::Wrap);
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(format!(
                    "Compress a {} video?",
                    format_duration(pending.duration)
                ))
                .content(body)
                .primary_button_text("Compress")
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Close)
                .on_closed(context.callback(Message::ConfirmClosed));
            view.content_dialog(dialog)
        } else {
            view
        }
    }
}

impl Drop for CompressApp {
    fn drop(&mut self) {
        self.save_volume();
        if let Some(flag) = &self.cancel_flag {
            flag.cancel();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(dir) = &self.trim_dir {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

impl CompressApp {
    fn window_size(&self) -> (f64, f64) {
        let is_trim = matches!(self.screen, Screen::Trim(_));
        let width = if is_trim { 800.0 } else { 460.0 };
        let base = if is_trim { 640.0 } else { 384.0 };
        let main_screen =
            matches!(self.screen, Screen::Idle) || matches!(self.screen, Screen::Done { .. });
        let error_extra = if self.error.is_some() && main_screen {
            132.0
        } else {
            0.0
        };
        let update_extra = if self.update.is_some() && main_screen {
            match &self.update {
                Some(UpdateState::Downloading { .. }) => 108.0,
                _ => 88.0,
            }
        } else {
            0.0
        };
        // The trim row gains a second line once a range is set.
        let trim_extra = if self.trim.is_some() && matches!(self.screen, Screen::Idle) {
            20.0
        } else {
            0.0
        };
        (width, base + error_extra + update_extra + trim_extra)
    }

    fn set_input(&mut self, path: PathBuf) {
        self.input_size = fs::metadata(&path).ok().map(|meta| meta.len());
        self.output = Some(default_output_path(
            &path,
            self.default_output_dir.as_deref(),
        ));
        self.input = Some(path);
        self.trim = None;
        self.error = None;
        self.pending = None;
        self.screen = Screen::Idle;
    }

    fn begin_job(&mut self, completion: ComponentCompletion<Message>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(output) = self.output.clone() else {
            return;
        };
        let Some(ffmpeg) = self.tools.clone() else {
            self.error = Some(UiError::ffmpeg_missing());
            return;
        };
        let cancel = CancelFlag::new();
        let fast_mode = self.fast_mode;
        let trim = self.trim;
        self.cancel_flag = Some(cancel.clone());
        self.error = None;
        self.pending = None;
        self.screen = Screen::Working {
            output: output.clone(),
            percent: None,
            cancelling: false,
        };
        self.worker = Some(thread::spawn(move || {
            worker_job(ffmpeg, input, output, fast_mode, trim, cancel, completion);
        }));
    }

    fn on_worker_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::Progress(percent) => {
                if let Screen::Working {
                    percent: current, ..
                } = &mut self.screen
                {
                    *current = Some(percent);
                }
            }
            WorkerEvent::NeedsConfirm {
                duration,
                command,
                output,
            } => {
                if matches!(self.screen, Screen::Working { .. }) {
                    self.pending = Some(Pending {
                        duration,
                        command,
                        output,
                    });
                    self.cancel_flag = None;
                    self.screen = Screen::Idle;
                }
            }
            WorkerEvent::Done { output, size_mb } => {
                self.cancel_flag = None;
                self.pending = None;
                self.error = None;
                self.screen = Screen::Done { output, size_mb };
            }
            WorkerEvent::Cancelled => {
                self.cancel_flag = None;
                self.screen = Screen::Idle;
            }
            WorkerEvent::Failed { kind, details } => {
                self.cancel_flag = None;
                self.screen = Screen::Idle;
                self.error = Some(UiError::from_failure(kind, details));
            }
        }
    }

    fn set_volume(&mut self, volume: TrimVolume, context: &ComponentContext<Self>) {
        self.volume = volume;
        if let Screen::Trim(state) = &mut self.screen {
            state.set_volume(volume);
        }
        self.volume_save = Some(context.set_timeout(VOLUME_SAVE_DELAY, Message::SaveVolume));
    }

    fn save_volume(&mut self) {
        if self.volume_save.take().is_some() {
            let _ = remember_trim_volume(self.volume);
        }
    }

    fn cleanup_trim_dir(&mut self) {
        if let Some(dir) = self.trim_dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn open_trim(&mut self, context: &ComponentContext<Self>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(ffmpeg) = self.tools.clone() else {
            self.error = Some(UiError::ffmpeg_missing());
            return;
        };
        self.cleanup_trim_dir();
        self.trim_session = self.trim_session.wrapping_add(1);
        let session = self.trim_session;
        let dir = std::env::temp_dir().join(format!(
            "borncompress-trim-{}-{session}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        self.trim_dir = Some(dir.clone());
        self.error = None;
        self.screen = Screen::Trim(Box::new(TrimState::new(session, self.volume, context)));
        let existing = self.trim;
        let completion = context.completion();
        thread::spawn(move || {
            trim_prepare_worker(session, ffmpeg, input, existing, completion);
        });
    }

    fn edit_trim(&mut self, context: &ComponentContext<Self>, edit: impl FnOnce(&mut TrimState)) {
        if let Screen::Trim(state) = &mut self.screen
            && !state.preparing
        {
            edit(state);
            self.refresh_frame(context);
        }
    }

    /// Renders a still frame with FFmpeg for videos Windows can't play.
    fn refresh_frame(&mut self, context: &ComponentContext<Self>) {
        let time = match &self.screen {
            Screen::Trim(state) if state.player.is_none() => state.frame_time(),
            _ => return,
        };
        let Some(ffmpeg) = self.tools.clone() else {
            return;
        };
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(dir) = self.trim_dir.clone() else {
            return;
        };
        let Screen::Trim(state) = &self.screen else {
            return;
        };
        let generation = state
            .frame_generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let flag = Arc::clone(&state.frame_generation);
        let session = state.session;
        let completion = context.completion();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(160));
            if flag.load(Ordering::SeqCst) != generation {
                return;
            }
            let path = dir.join(format!("preview-{generation}.jpg"));
            if extract_frame(&ffmpeg, &input, time, &path, PREVIEW_FILTER).is_ok() {
                let _ = completion.complete(Message::TrimPreviewReady {
                    session,
                    generation,
                    path,
                });
            }
        });
    }

    fn update_banner(&self, context: &mut ViewContext<Self>) -> Option<View> {
        match self.update.as_ref()? {
            UpdateState::Available(info) => {
                let text = TextBlock::new()
                    .text(format!("Version {} is available", info.version))
                    .font_size(14.0)
                    .text_wrapping(TextWrapping::Wrap)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0);
                let actions = StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .grid_column(1)
                    .children((
                        Button::new()
                            .content("Install update")
                            .on_click(context.callback(|()| Message::InstallUpdate)),
                        Button::new()
                            .style(ButtonStyle::Subtle)
                            .content("Later")
                            .on_click(context.callback(|()| Message::DismissUpdate)),
                    ));
                Some(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .column_spacing(12.0)
                        .children((text, actions))
                        .into(),
                )
            }
            UpdateState::Downloading { percent } => {
                let label = TextBlock::new()
                    .text(format!("Downloading update… {percent}%"))
                    .font_size(14.0);
                let bar = ProgressBar::new()
                    .minimum(0.0)
                    .maximum(100.0)
                    .value(f64::from(*percent));
                Some(StackPanel::new().spacing(6.0).children((label, bar)).into())
            }
            UpdateState::Failed(message) => {
                let bar = InfoBar::new()
                    .is_open(true)
                    .severity(InfoBarSeverity::Error)
                    .title("Couldn't install the update")
                    .message("Check your connection, or download the installer from GitHub.")
                    .is_closable(true)
                    .on_closed(context.callback(|()| Message::DismissUpdate));
                if message.is_empty() {
                    Some(bar.into())
                } else {
                    let details = Expander::new()
                        .header("Details")
                        .is_expanded(false)
                        .content(
                            TextBlock::new()
                                .text(message.clone())
                                .font_size(12.0)
                                .opacity(0.78)
                                .text_wrapping(TextWrapping::Wrap)
                                .is_text_selection_enabled(true),
                        );
                    Some(
                        StackPanel::new()
                            .spacing(8.0)
                            .children((bar, details))
                            .into(),
                    )
                }
            }
        }
    }

    fn idle_view(&self, context: &mut ViewContext<Self>) -> View {
        let mut items: Vec<View> = Vec::new();
        if let Some(banner) = self.update_banner(context) {
            items.push(banner);
        }
        if let Some(error) = &self.error {
            items.push(error_view(error, context));
        }
        match &self.input {
            None => {
                items.push(
                    StackPanel::new()
                        .spacing(14.0)
                        .margin(Thickness::new(0.0, 44.0, 0.0, 0.0))
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .children((
                            TextBlock::new()
                                .text("Drop a video here")
                                .font_size(18.0)
                                .font_weight(FontWeight::SEMI_BOLD),
                            Button::new()
                                .style(ButtonStyle::Accent)
                                .content("Choose video")
                                .horizontal_content_alignment(HorizontalAlignment::Center)
                                .on_click(context.callback(|()| Message::ChooseVideo)),
                        ))
                        .into(),
                );
            }
            Some(input) => {
                let input_title = file_name(input);
                let input_subtitle = self
                    .input_size
                    .map(format_size_mb)
                    .unwrap_or_else(|| "Unknown size".to_string());
                items.push(file_row(
                    "Video",
                    input_title,
                    input_subtitle,
                    "Change",
                    "Change video",
                    Some(input.display().to_string()),
                    context.callback(|()| Message::ChooseVideo),
                ));
                let output = self.output.clone().unwrap_or_default();
                let output_title = file_name(&output);
                let output_subtitle = output
                    .parent()
                    .map(|parent| parent.display().to_string())
                    .unwrap_or_default();
                items.push(file_row(
                    "Save to",
                    output_title,
                    output_subtitle,
                    "Change",
                    "Change save location",
                    Some(output.display().to_string()),
                    context.callback(|()| Message::ChooseOutput),
                ));
                let (trim_title, trim_subtitle) = match self.trim {
                    Some(range) => (
                        format!(
                            "{} to {}",
                            format_trim_time(range.start),
                            format_trim_time(range.end)
                        ),
                        format!("{:.1} s", range.duration()),
                    ),
                    None => ("Full video".to_string(), String::new()),
                };
                items.push(file_row(
                    "Trim",
                    trim_title,
                    trim_subtitle,
                    "Trim",
                    "Trim video",
                    None,
                    context.callback(|()| Message::OpenTrim),
                ));
                items.push(
                    CheckBox::new()
                        .content("Fast mode (720p, 30 fps)")
                        .is_checked(self.fast_mode)
                        .on_is_checked_changed(context.callback(|checked: Option<bool>| {
                            Message::FastChanged(checked.unwrap_or(false))
                        }))
                        .into(),
                );
                items.push(
                    Button::new()
                        .style(ButtonStyle::Accent)
                        .content("Compress to ~19MB")
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .is_enabled(self.output.is_some())
                        .on_click(context.callback(|()| Message::Compress))
                        .into(),
                );
            }
        }
        StackPanel::new().spacing(16.0).children(items).into()
    }

    fn working_view(
        &self,
        output: &Path,
        percent: Option<u32>,
        cancelling: bool,
        context: &mut ViewContext<Self>,
    ) -> View {
        let mut items: Vec<View> = Vec::new();
        items.push(
            TextBlock::new()
                .text("Compressing")
                .font_size(20.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        items.push(
            TextBlock::new()
                .text(file_name(output))
                .opacity(0.72)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .into(),
        );
        let percent_text = percent.map(|value| format!("{value}%")).unwrap_or_default();
        items.push(
            TextBlock::new()
                .text(percent_text)
                .font_size(32.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        items.push(
            ProgressBar::new()
                .minimum(0.0)
                .maximum(100.0)
                .value(percent.map_or(0.0, f64::from))
                .is_indeterminate(percent.is_none())
                .into(),
        );
        items.push(
            Button::new()
                .content(if cancelling {
                    "Cancelling…"
                } else {
                    "Cancel"
                })
                .is_enabled(!cancelling)
                .horizontal_alignment(HorizontalAlignment::Right)
                .on_click(context.callback(|()| Message::Cancel))
                .into(),
        );
        StackPanel::new().spacing(14.0).children(items).into()
    }

    fn done_view(&self, output: &Path, size_mb: f64, context: &mut ViewContext<Self>) -> View {
        let mut items: Vec<View> = Vec::new();
        if let Some(banner) = self.update_banner(context) {
            items.push(banner);
        }
        if let Some(error) = &self.error {
            items.push(error_view(error, context));
        }
        items.push(
            TextBlock::new()
                .text(file_name(output))
                .font_size(16.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .tooltip(output.display().to_string()),
        );
        items.push(
            TextBlock::new()
                .text(format!("{size_mb:.2} MB"))
                .font_size(34.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        let actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                Button::new()
                    .style(ButtonStyle::Accent)
                    .content("Open video")
                    .on_click(context.callback(|()| Message::OpenVideo)),
                Button::new()
                    .content("Show in folder")
                    .on_click(context.callback(|()| Message::ShowInFolder)),
            ));
        items.push(actions.into());
        items.push(
            Button::new()
                .style(ButtonStyle::Subtle)
                .content("Compress another")
                .padding(Thickness::xy(8.0, 4.0))
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_click(context.callback(|()| Message::CompressAnother))
                .into(),
        );
        StackPanel::new().spacing(14.0).children(items).into()
    }
}

fn error_view(error: &UiError, context: &mut ViewContext<CompressApp>) -> View {
    let bar = InfoBar::new()
        .is_open(true)
        .severity(InfoBarSeverity::Error)
        .title(error.title.clone())
        .message(error.message.clone())
        .is_closable(true)
        .on_closed(context.callback(|()| Message::DismissError));
    if error.details.is_empty() {
        return bar.into();
    }
    let details = Expander::new()
        .header("Details")
        .is_expanded(false)
        .content(
            TextBlock::new()
                .text(error.details.clone())
                .font_size(12.0)
                .opacity(0.78)
                .text_wrapping(TextWrapping::Wrap)
                .is_text_selection_enabled(true),
        );
    StackPanel::new()
        .spacing(8.0)
        .children((bar, details))
        .into()
}

fn file_row(
    label: &str,
    title: String,
    subtitle: String,
    button_text: &str,
    automation_name: &str,
    tooltip: Option<String>,
    on_click: Callback<()>,
) -> View {
    let label_view = TextBlock::new().text(label).font_size(12.0).opacity(0.72);
    let mut title_view: View = TextBlock::new()
        .text(title)
        .font_size(16.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .into();
    let mut subtitle_view: View = TextBlock::new()
        .text(subtitle)
        .font_size(12.0)
        .opacity(0.72)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .into();
    if let Some(tooltip) = tooltip {
        title_view = title_view.tooltip(tooltip.clone());
        subtitle_view = subtitle_view.tooltip(tooltip);
    }
    let text_block = StackPanel::new().spacing(2.0).grid_column(0).children((
        label_view,
        title_view,
        subtitle_view,
    ));
    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((
            text_block,
            Button::new()
                .content(button_text)
                .automation_name(automation_name)
                .grid_column(1)
                .vertical_alignment(VerticalAlignment::Center)
                .on_click(on_click),
        ))
        .into()
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

fn worker_job(
    ffmpeg: PathBuf,
    input: PathBuf,
    output: PathBuf,
    fast_mode: bool,
    trim: Option<TrimRange>,
    cancel: CancelFlag,
    completion: ComponentCompletion<Message>,
) {
    let emit = |event: WorkerEvent| {
        let _ = completion.clone().complete(Message::Worker(event));
    };
    if !input.is_file() {
        emit(WorkerEvent::Failed {
            kind: FailKind::ReadVideo,
            details: format!("Input file not found: {}", input.display()),
        });
        return;
    }
    if same_file_path(&input, &output) {
        emit(WorkerEvent::Failed {
            kind: FailKind::SaveOutput,
            details: "Choose a save location different from the source file.".to_string(),
        });
        return;
    }
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    if trim.is_none()
        && should_copy_source(&input)
        && get_video_duration(&ffmpeg, &input).is_ok()
        && copy_or_remux(&ffmpeg, &input, &output)
    {
        if cancel.is_cancelled() {
            remove_partial_output(&output);
            emit(WorkerEvent::Cancelled);
            return;
        }
        match fs::metadata(&output) {
            Ok(meta) => emit(WorkerEvent::Done {
                output,
                size_mb: meta.len() as f64 / (1024.0 * 1024.0),
            }),
            Err(error) => emit(WorkerEvent::Failed {
                kind: FailKind::SaveOutput,
                details: error.to_string(),
            }),
        }
        return;
    }
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    let source_duration = match get_video_duration(&ffmpeg, &input) {
        Ok(duration) if duration > 0.0 && duration.is_finite() => duration,
        Ok(_) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::ReadVideo,
                details: "Reported duration is zero.".to_string(),
            });
            return;
        }
        Err(error) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::ReadVideo,
                details: error.to_string(),
            });
            return;
        }
    };
    let (clip_duration, effective_trim) = match trim {
        Some(range) => {
            let start = range.start.clamp(0.0, source_duration);
            let end = range.end.clamp(start, source_duration);
            let duration = end - start;
            if duration < 0.05 {
                emit(WorkerEvent::Failed {
                    kind: FailKind::Internal,
                    details: "Trim range is empty.".to_string(),
                });
                return;
            }
            (duration, Some(TrimRange { start, end }))
        }
        None => (source_duration, None),
    };
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    let encoder = detect_h264_encoder(&ffmpeg);
    let options = EncodeOptions {
        encoder,
        fast_mode,
        ..EncodeOptions::default()
    };
    let plan = match build_ffmpeg_command(
        &ffmpeg,
        &input,
        &output,
        clip_duration,
        &options,
        effective_trim,
    ) {
        Ok(plan) => plan,
        Err(CoreError::TooLong) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::TooLong,
                details: String::new(),
            });
            return;
        }
        Err(error) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::Internal,
                details: error.to_string(),
            });
            return;
        }
    };
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }
    if clip_duration > MAX_WARN_DURATION_SECONDS {
        emit(WorkerEvent::NeedsConfirm {
            duration: clip_duration,
            command: plan.command,
            output,
        });
        return;
    }
    run_encoding_worker(plan.command, output, clip_duration, cancel, completion);
}

fn run_encoding_worker(
    command: Vec<OsString>,
    output: PathBuf,
    duration: f64,
    cancel: CancelFlag,
    completion: ComponentCompletion<Message>,
) {
    let outcome = run_ffmpeg(&command, &output, duration, &cancel, |percent| {
        let _ = completion
            .clone()
            .complete(Message::Worker(WorkerEvent::Progress(percent)));
    });
    let event = match outcome {
        RunOutcome::Done { size_mb } => WorkerEvent::Done { output, size_mb },
        RunOutcome::Cancelled => WorkerEvent::Cancelled,
        RunOutcome::Failed { code, details } => {
            let kind = classify_failure(&details);
            let details = if details.is_empty() {
                match code {
                    Some(code) => format!("FFmpeg exited with code {code}."),
                    None => "FFmpeg exited without an error message.".to_string(),
                }
            } else {
                details
            };
            WorkerEvent::Failed { kind, details }
        }
    };
    let _ = completion.complete(Message::Worker(event));
}

fn trim_prepare_worker(
    session: u64,
    ffmpeg: PathBuf,
    input: PathBuf,
    existing: Option<TrimRange>,
    completion: ComponentCompletion<Message>,
) {
    let emit = |message: Message| {
        let _ = completion.clone().complete(message);
    };
    if !input.is_file() {
        emit(Message::TrimFailed {
            session,
            kind: FailKind::ReadVideo,
            details: format!("Input file not found: {}", input.display()),
        });
        return;
    }
    let duration = match get_video_duration(&ffmpeg, &input) {
        Ok(duration) if duration > 0.0 && duration.is_finite() => duration,
        Ok(_) => {
            emit(Message::TrimFailed {
                session,
                kind: FailKind::ReadVideo,
                details: "Reported duration is zero.".to_string(),
            });
            return;
        }
        Err(error) => {
            emit(Message::TrimFailed {
                session,
                kind: FailKind::ReadVideo,
                details: error.to_string(),
            });
            return;
        }
    };
    let (start, end) = match existing {
        Some(range) => {
            let start = range.start.clamp(0.0, (duration - MIN_TRIM_SPAN).max(0.0));
            let end = range
                .end
                .clamp((start + MIN_TRIM_SPAN).min(duration), duration);
            (start, end)
        }
        None => (0.0, duration),
    };

    let player = Player::open(&input, start).ok();
    emit(Message::TrimReady {
        session,
        duration,
        start,
        end,
        player,
    });
}

fn classify_failure(details: &str) -> FailKind {
    let lower = details.to_ascii_lowercase();
    if lower.contains("permission denied")
        || lower.contains("error opening output")
        || lower.contains("could not open file")
        || lower.contains("no space left")
    {
        FailKind::SaveOutput
    } else {
        FailKind::EncodeFailed
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn dropped_path(data: DroppedData) -> Message {
    match data {
        DroppedData::StorageItems(items) => items
            .into_iter()
            .find_map(|item| {
                let path = PathBuf::from(item.path);
                path.is_file().then_some(path)
            })
            .map_or(Message::Dropped(None), |path| Message::Dropped(Some(path))),
        _ => Message::Dropped(None),
    }
}

fn drag_active(kind: DragKind) -> Message {
    Message::DragActive(matches!(kind, DragKind::StorageItems))
}

fn normalize_output(mut path: PathBuf) -> PathBuf {
    let is_mp4 = path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    if !is_mp4 {
        path.set_extension("mp4");
    }
    path
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn format_size_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn format_trim_time(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let minutes = tenths / 600;
    let secs = (tenths % 600) as f64 / 10.0;
    format!("{minutes}:{secs:04.1}")
}

fn update_dest_path() -> PathBuf {
    std::env::temp_dir()
        .join("BornCompressUpdate")
        .join("BornCompress-Setup.msi")
}

fn asset_path(file: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("assets").join("brand").join(file));
        candidates.push(dir.join("../../../assets/brand").join(file));
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../assets/brand")
            .join(file),
    );
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .and_then(|path| std::path::absolute(path).ok())
}

fn open_with_shell(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW returned {}.", result as isize))
    }
}

fn explorer_select_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    arg
}

fn show_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    Command::new("explorer.exe")
        .raw_arg(explorer_select_arg(path))
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn parse_startup() -> Startup {
    let mut path = None;
    let mut fast = env_flag("BORNCOMPRESS_FAST", "BORNCODE_FAST").is_some_and(|value| value == "1");
    for arg in std::env::args_os().skip(1) {
        if arg == "--fast" {
            fast = true;
        } else if path.is_none() && !arg.to_string_lossy().starts_with("--") {
            path = Some(PathBuf::from(arg));
        }
    }
    Startup { path, fast }
}

fn main() {
    let startup = parse_startup();
    windows_reactor::App::run_component::<CompressApp>(startup).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn explorer_select_argument_quotes_only_the_path() {
        let spaced = explorer_select_arg(Path::new(
            r"C:\Users\test\My Videos\clip_compressed_19mb.mp4",
        ));
        assert_eq!(
            spaced,
            OsString::from(r#"/select,"C:\Users\test\My Videos\clip_compressed_19mb.mp4""#)
        );
        let thai = explorer_select_arg(Path::new(r"C:\คลิป\clip.mp4"));
        assert_eq!(thai.to_string_lossy(), r#"/select,"C:\คลิป\clip.mp4""#);
    }
}

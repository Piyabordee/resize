//! Trim screen state, timeline geometry and view.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use borncompress_core::{TrimRange, TrimVolume};
use windows_reactor::*;

use crate::player::Player;
use crate::{CompressApp, Message, format_trim_time};

pub const MIN_TRIM_SPAN: f64 = 0.1;
const FULL_TOLERANCE: f64 = 0.05;

const BUTTON_SIZE: f64 = 40.0;
const BAR_PADDING: f64 = 8.0;
const BAR_SPACING: f64 = 8.0;
const VOLUME_WIDTH: f64 = 100.0;
const TRACK_HEIGHT: f64 = 40.0;
const HANDLE_WIDTH: f64 = 16.0;
const PLAYHEAD_WIDTH: f64 = 2.0;

/// Play button before the track; mute button and volume slider after it.
const TRACK_INSET_LEFT: f64 = BAR_PADDING + BUTTON_SIZE + BAR_SPACING;
const TRACK_INSET_RIGHT: f64 = TRACK_INSET_LEFT + VOLUME_WIDTH + BAR_SPACING;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragTarget {
    Handle(Handle),
    Playhead,
}

#[derive(Clone, Copy)]
pub struct Drag {
    target: DragTarget,
    /// Pointer window position minus the dragged time's track position.
    offset: f64,
}

/// Maps between seconds and positions on the track. Handles sit outside the selected range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    duration: f64,
    usable: f64,
}

impl Timeline {
    fn new(duration: f64, panel_width: f64) -> Self {
        Self {
            duration,
            usable: (track_width(panel_width) - 2.0 * HANDLE_WIDTH).max(1.0),
        }
    }

    fn x(self, time: f64) -> f64 {
        if self.duration <= 0.0 {
            return HANDLE_WIDTH;
        }
        HANDLE_WIDTH + (time / self.duration).clamp(0.0, 1.0) * self.usable
    }

    fn time(self, x: f64) -> f64 {
        ((x - HANDLE_WIDTH) / self.usable).clamp(0.0, 1.0) * self.duration
    }
}

/// Rounds to the displayed 0.1 s, keeping the exact end of the video reachable.
fn snap(time: f64, duration: f64) -> f64 {
    if time >= duration {
        duration
    } else {
        (time * 10.0).round() / 10.0
    }
}

fn track_width(panel_width: f64) -> f64 {
    (panel_width - TRACK_INSET_LEFT - TRACK_INSET_RIGHT).max(3.0 * HANDLE_WIDTH)
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub binding: SwapChainPanelBinding,
    pub width: f64,
    pub height: f64,
    pub scale_x: f32,
    pub scale_y: f32,
}

pub struct TrimState {
    pub session: u64,
    pub preparing: bool,
    pub duration: f64,
    pub start: f64,
    pub end: f64,
    pub playhead: f64,
    pub playing: bool,
    pub volume: TrimVolume,
    /// `None` when Windows can't play the file; still frames are shown instead.
    pub player: Option<Player>,
    pub frame: Option<PathBuf>,
    pub frame_generation: Arc<AtomicU64>,
    pub timer: Option<ComponentTimer>,
    drag: Option<Drag>,
    panel: ElementRef<SwapChainPanel>,
    metrics: Option<Metrics>,
    attached: Option<SwapChainPanelBinding>,
    _observation: ElementObservation,
    start_keys: RoutedCallback<KeyEventInfo>,
    end_keys: RoutedCallback<KeyEventInfo>,
}

impl TrimState {
    pub fn new(session: u64, volume: TrimVolume, context: &ComponentContext<CompressApp>) -> Self {
        let panel = ElementRef::new();
        let send = context.forward();
        let observation = panel.observe_surface_metrics(move |event| {
            if let SwapChainPanelEvent::Metrics {
                binding,
                width,
                height,
                scale_x,
                scale_y,
            } = event
            {
                send.call(Message::TrimSurface(Metrics {
                    binding,
                    width,
                    height,
                    scale_x,
                    scale_y,
                }));
            }
        });
        Self {
            session,
            preparing: true,
            duration: 0.0,
            start: 0.0,
            end: 0.0,
            playhead: 0.0,
            playing: false,
            volume,
            player: None,
            frame: None,
            frame_generation: Arc::new(AtomicU64::new(0)),
            timer: None,
            drag: None,
            panel,
            metrics: None,
            attached: None,
            _observation: observation,
            start_keys: handle_keys(Handle::Start, context.forward()),
            end_keys: handle_keys(Handle::End, context.forward()),
        }
    }

    pub fn set_metrics(&mut self, metrics: Metrics) {
        self.metrics = Some(metrics);
        self.attach_player();
    }

    /// Sizes the video to the panel and connects it once both exist.
    pub fn attach_player(&mut self) {
        let (Some(player), Some(metrics)) = (&self.player, self.metrics) else {
            return;
        };
        player.resize(
            metrics.width,
            metrics.height,
            metrics.scale_x,
            metrics.scale_y,
        );
        if self.attached != Some(metrics.binding)
            && let Some(swap_chain) = player.swap_chain()
            && self.panel.request_set_swap_chain(swap_chain, |_| {})
        {
            self.attached = Some(metrics.binding);
        }
    }

    /// The selection, or `None` when it covers the whole video.
    pub fn range(&self) -> Option<TrimRange> {
        let full = self.start <= FULL_TOLERANCE && self.end >= self.duration - FULL_TOLERANCE;
        (!full).then_some(TrimRange {
            start: self.start,
            end: self.end,
        })
    }

    fn timeline(&self) -> Timeline {
        Timeline::new(
            self.duration,
            self.metrics.map_or(0.0, |metrics| metrics.width),
        )
    }

    fn handle_time(&self, handle: Handle) -> f64 {
        match handle {
            Handle::Start => self.start,
            Handle::End => self.end,
        }
    }

    /// Moves one end of the selection and shows the frame there.
    fn move_handle(&mut self, handle: Handle, time: f64) {
        let time = snap(time, self.duration);
        match handle {
            Handle::Start => {
                self.start = time.clamp(0.0, (self.end - MIN_TRIM_SPAN).max(0.0));
                self.playhead = self.start;
            }
            Handle::End => {
                let earliest = (self.start + MIN_TRIM_SPAN).min(self.duration);
                self.end = time.clamp(earliest, self.duration);
                self.playhead = self.end;
            }
        }
        self.show_playhead();
    }

    pub fn nudge(&mut self, handle: Handle, delta: f64) {
        self.pause();
        self.move_handle(handle, self.handle_time(handle) + delta);
    }

    pub fn begin_drag(&mut self, target: DragTarget, x: f64, window_x: f64) {
        self.pause();
        let timeline = self.timeline();
        let anchor = match target {
            DragTarget::Handle(handle) => timeline.x(self.handle_time(handle)),
            DragTarget::Playhead => x,
        };
        self.drag = Some(Drag {
            target,
            offset: window_x - anchor,
        });
        if target == DragTarget::Playhead {
            self.drag_to(window_x);
        }
    }

    pub fn drag_to(&mut self, window_x: f64) -> bool {
        let Some(drag) = self.drag else {
            return false;
        };
        let time = self.timeline().time(window_x - drag.offset);
        match drag.target {
            DragTarget::Handle(handle) => self.move_handle(handle, time),
            DragTarget::Playhead => {
                self.playhead = time.clamp(self.start, self.end);
                self.show_playhead();
            }
        }
        true
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    pub fn reset(&mut self) {
        self.pause();
        self.start = 0.0;
        self.end = self.duration;
        self.playhead = 0.0;
        self.show_playhead();
    }

    /// Time to display: the last frame lies just before the end of the video.
    pub fn frame_time(&self) -> f64 {
        self.playhead.min((self.duration - 0.05).max(0.0))
    }

    fn show_playhead(&self) {
        if let Some(player) = &self.player {
            player.seek(self.frame_time());
        }
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.pause();
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        if self.playhead < self.start || self.playhead >= self.end - FULL_TOLERANCE {
            self.playhead = self.start;
            player.seek(self.start);
        }
        player.play();
        self.playing = true;
    }

    fn pause(&mut self) {
        if self.playing {
            self.playing = false;
            if let Some(player) = &self.player {
                player.pause();
            }
        }
    }

    /// Follows playback and returns to the start of the selection when it ends.
    pub fn tick(&mut self) {
        if !self.playing {
            return;
        }
        let Some(player) = &self.player else {
            return;
        };
        let position = player.position();
        if player.ended() || position.is_some_and(|position| position >= self.end) {
            self.pause();
            self.playhead = self.start;
            self.show_playhead();
        } else if let Some(position) = position {
            self.playhead = position.clamp(self.start, self.end);
        }
    }

    pub fn set_player(&mut self, player: Option<Player>) {
        self.player = player;
        self.set_volume(self.volume);
        self.attach_player();
    }

    pub fn set_volume(&mut self, volume: TrimVolume) {
        self.volume = volume;
        if let Some(player) = &self.player {
            player.set_volume(volume);
        }
    }

    pub fn view(&self, context: &mut ViewContext<CompressApp>) -> View {
        Grid::new()
            .rows([
                GridLength::Auto,
                GridLength::STAR,
                GridLength::Auto,
                GridLength::Auto,
            ])
            .row_spacing(12.0)
            .children((
                self.command_row(context),
                self.video(),
                self.bar(context),
                self.times(),
            ))
            .into()
    }

    fn command_row(&self, context: &mut ViewContext<CompressApp>) -> View {
        let actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .horizontal_alignment(HorizontalAlignment::Right)
            .grid_column(2)
            .children((
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .content("Reset")
                    .is_enabled(!self.preparing && self.range().is_some())
                    .on_click(context.callback(|()| Message::TrimReset)),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .content("Apply")
                    .is_enabled(!self.preparing)
                    .on_click(context.callback(|()| Message::TrimApply)),
            ));
        Grid::new()
            .grid_row(0)
            .columns([GridLength::STAR, GridLength::Auto, GridLength::STAR])
            .children((
                Button::new()
                    .content("Cancel")
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .on_click(context.callback(|()| Message::TrimCancel)),
                TextBlock::new()
                    .text("Trim")
                    .font_size(16.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1),
                actions,
            ))
            .into()
    }

    fn video(&self) -> View {
        let mut layers: Vec<View> = vec![SwapChainPanel::new().element_ref(&self.panel).into()];
        if self.preparing {
            layers.push(
                ProgressRing::new()
                    .is_active(true)
                    .width(32.0)
                    .height(32.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center)
                    .into(),
            );
        } else if self.player.is_none()
            && let Some(image) = self
                .frame
                .as_deref()
                .and_then(|path| Image::new().source_file(path).ok())
        {
            layers.push(image.stretch(Stretch::Uniform).into());
        }
        Grid::new().grid_row(1).children(layers).into()
    }

    fn bar(&self, context: &mut ViewContext<CompressApp>) -> View {
        let can_play = self.player.is_some();
        let play = icon_button(
            if self.playing {
                Symbol::Pause
            } else {
                Symbol::Play
            },
            if self.playing { "Pause" } else { "Play" },
        )
        .is_enabled(can_play)
        .grid_column(0)
        .on_click(context.callback(|()| Message::TrimPlayPause));
        let mute = icon_button(
            if self.volume.is_silent() {
                Symbol::Mute
            } else {
                Symbol::Volume
            },
            if self.volume.is_silent() {
                "Unmute"
            } else {
                "Mute"
            },
        )
        .is_enabled(can_play)
        .grid_column(2)
        .on_click(context.callback(|()| Message::TrimMute));
        let volume = Slider::new()
            .automation_name("Volume")
            .minimum(0.0)
            .maximum(100.0)
            .step_frequency(1.0)
            .value(f64::from(self.volume.percent))
            .is_enabled(can_play)
            .grid_column(3)
            .vertical_alignment(VerticalAlignment::Center)
            .on_value_changed(context.callback(Message::TrimVolume));
        let bar = Grid::new()
            .columns([
                GridLength::Pixel(BUTTON_SIZE),
                GridLength::STAR,
                GridLength::Pixel(BUTTON_SIZE),
                GridLength::Pixel(VOLUME_WIDTH),
            ])
            .column_spacing(BAR_SPACING)
            .children((play, self.track(context), mute, volume));
        Border::new()
            .grid_row(2)
            .padding(Thickness::uniform(BAR_PADDING))
            .corner_radius(CornerRadius::uniform(8.0))
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(Thickness::xy(0.0, 1.0))
            .content(bar)
            .into()
    }

    fn track(&self, context: &mut ViewContext<CompressApp>) -> View {
        let timeline = self.timeline();
        let width = track_width(self.metrics.map_or(0.0, |metrics| metrics.width));
        let (start, end) = (timeline.x(self.start), timeline.x(self.end));

        let base = Border::new()
            .width(width)
            .height(TRACK_HEIGHT)
            .corner_radius(CornerRadius::uniform(4.0))
            .background(ThemeBrush::PrimaryText)
            .opacity(0.12)
            .capture_pointer_on_press(true)
            .on_pointer_pressed(
                context.callback(|event: PointerEventInfo| press(DragTarget::Playhead, event)),
            )
            .on_pointer_moved(context.callback(moved))
            .on_pointer_released(context.callback(|_: PointerEventInfo| Message::TrimDragEnd))
            .on_pointer_capture_lost(context.callback(|()| Message::TrimDragEnd));
        let mut layers: Vec<View> = vec![base.into()];
        if !self.preparing {
            layers.push(
                Rectangle::new()
                    .fill(ThemeBrush::Accent)
                    .opacity(0.3)
                    .width((end - start).max(0.0))
                    .height(TRACK_HEIGHT)
                    .canvas_left(start)
                    .is_hit_test_visible(false)
                    .into(),
            );
            layers.push(
                Border::new()
                    .border_brush(ThemeBrush::Accent)
                    .border_thickness(Thickness::xy(0.0, 2.0))
                    .width((end - start).max(0.0))
                    .height(TRACK_HEIGHT)
                    .canvas_left(start)
                    .is_hit_test_visible(false)
                    .into(),
            );
            let playhead = timeline
                .x(self.playhead)
                .clamp(start, (end - PLAYHEAD_WIDTH).max(start));
            layers.push(
                Rectangle::new()
                    .fill(ThemeBrush::PrimaryText)
                    .width(PLAYHEAD_WIDTH)
                    .height(TRACK_HEIGHT)
                    .canvas_left(playhead)
                    .is_hit_test_visible(false)
                    .into(),
            );
            layers.push(self.handle(Handle::Start, start - HANDLE_WIDTH, context));
            layers.push(self.handle(Handle::End, end, context));
        }
        Canvas::new()
            .grid_column(1)
            .width(width)
            .height(TRACK_HEIGHT)
            .children(layers)
            .into()
    }

    /// The outer border takes the pointer; the button inside gives the handle focus, a focus
    /// ring and a name for assistive technology.
    fn handle(&self, handle: Handle, left: f64, context: &mut ViewContext<CompressApp>) -> View {
        let (label, keys) = match handle {
            Handle::Start => ("Trim start", &self.start_keys),
            Handle::End => ("Trim end", &self.end_keys),
        };
        let button = Button::new()
            .style(ButtonStyle::Accent)
            .automation_name(format!(
                "{label}, {}",
                format_trim_time(self.handle_time(handle))
            ))
            .width(HANDLE_WIDTH)
            .height(TRACK_HEIGHT)
            .padding(Thickness::uniform(0.0))
            .horizontal_content_alignment(HorizontalAlignment::Center)
            .is_hit_test_visible(false)
            .content(
                Rectangle::new()
                    .fill(ThemeBrush::SolidBackground)
                    .width(2.0)
                    .height(16.0),
            );
        Border::new()
            .canvas_left(left)
            .width(HANDLE_WIDTH)
            .height(TRACK_HEIGHT)
            .background(Color::transparent())
            .pointer_cursor(InputSystemCursorShape::SizeWestEast)
            .capture_pointer_on_press(true)
            .on_pointer_pressed(
                context.callback(move |event: PointerEventInfo| {
                    press(DragTarget::Handle(handle), event)
                }),
            )
            .on_pointer_moved(context.callback(moved))
            .on_pointer_released(context.callback(|_: PointerEventInfo| Message::TrimDragEnd))
            .on_pointer_capture_lost(context.callback(|()| Message::TrimDragEnd))
            .on_preview_key_down(keys.clone())
            .content(button)
            .into()
    }

    fn times(&self) -> View {
        let label = |text: String| {
            TextBlock::new()
                .text(if self.preparing { String::new() } else { text })
                .font_size(14.0)
        };
        Grid::new()
            .grid_row(3)
            .margin(Thickness::new(
                TRACK_INSET_LEFT,
                0.0,
                TRACK_INSET_RIGHT,
                0.0,
            ))
            .columns([GridLength::STAR, GridLength::Auto, GridLength::STAR])
            .children((
                label(format_trim_time(self.start)),
                label(format!("{:.1} s", self.end - self.start))
                    .font_weight(FontWeight::SEMI_BOLD)
                    .grid_column(1),
                label(format_trim_time(self.end))
                    .horizontal_alignment(HorizontalAlignment::Right)
                    .grid_column(2),
            ))
            .into()
    }
}

fn icon_button(symbol: Symbol, name: &str) -> Button {
    Button::new()
        .style(ButtonStyle::Subtle)
        .automation_name(name)
        .width(BUTTON_SIZE)
        .height(BUTTON_SIZE)
        .padding(Thickness::uniform(0.0))
        .content(SymbolIcon::new().symbol(symbol))
}

fn press(target: DragTarget, event: PointerEventInfo) -> Message {
    if event.is_left_button_pressed {
        Message::TrimDragStart {
            target,
            x: event.x,
            window_x: event.window_x,
        }
    } else {
        Message::TrimDragEnd
    }
}

fn moved(event: PointerEventInfo) -> Message {
    Message::TrimDragMove(event.window_x)
}

fn handle_keys(handle: Handle, send: Callback<Message>) -> RoutedCallback<KeyEventInfo> {
    RoutedCallback::new(move |event: KeyEventInfo| {
        let step = if event.modifiers.contains(InputModifiers::SHIFT) {
            1.0
        } else {
            0.1
        };
        let message = match event.key {
            VirtualKey::LEFT => Message::TrimNudge(handle, -step),
            VirtualKey::RIGHT => Message::TrimNudge(handle, step),
            VirtualKey::HOME => Message::TrimNudge(handle, f64::NEG_INFINITY),
            VirtualKey::END => Message::TrimNudge(handle, f64::INFINITY),
            VirtualKey::SPACE => Message::TrimPlayPause,
            _ => return false,
        };
        send.call(message);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_round_trips_and_clamps() {
        let timeline = Timeline::new(120.0, 712.0);
        for time in [0.0, 12.5, 60.0, 120.0] {
            assert!((timeline.time(timeline.x(time)) - time).abs() < 1e-6);
        }
        assert_eq!(timeline.x(0.0), HANDLE_WIDTH);
        assert_eq!(timeline.x(120.0), track_width(712.0) - HANDLE_WIDTH);
        assert_eq!(timeline.time(-50.0), 0.0);
        assert_eq!(timeline.time(5000.0), 120.0);
    }

    #[test]
    fn snap_matches_displayed_tenths_and_keeps_exact_end() {
        assert_eq!(snap(39.46, 120.04), 39.5);
        assert_eq!(snap(120.2, 120.04), 120.04);
        assert_eq!(snap(f64::INFINITY, 120.04), 120.04);
        assert_eq!(snap(f64::NEG_INFINITY, 120.04), f64::NEG_INFINITY);
    }

    #[test]
    fn timeline_survives_missing_size_and_duration() {
        let timeline = Timeline::new(0.0, 0.0);
        assert_eq!(timeline.x(3.0), HANDLE_WIDTH);
        assert_eq!(timeline.time(40.0), 0.0);
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! What the application holds in memory: the files that are open and what was worked out from them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use flight_replay_core::cancel::CancelToken;
use flight_replay_core::ffmpeg::install::Progress;
use flight_replay_core::font::{BundledFont, OsdFont};
use flight_replay_core::footage::VideoPart;
use flight_replay_core::osd::{JoinPart, OsdFile};
use flight_replay_core::paths::file_name;
use flight_replay_core::render::{Outcome, RenderPlan, Stage, Window};
use flight_replay_core::srt::{SrtField, SrtFile};
use flight_replay_core::synth::SignalSet;
use flight_replay_core::telemetry::{Profile, Recording, Summary};
use flight_replay_core::timeline::{ScaleMode, SyncOptions};
use iced::widget::image::Handle;
use serde::{Deserialize, Serialize};

use crate::wizard::PreviewLayers;

/// One video of the flight and the files chosen for it. A flight is one video, or several that follow one another,
/// each with the `.osd` and the `.srt` the goggles recorded with it.
#[derive(Debug, Clone)]
pub struct Clip {
    /// The file, and what is known about it.
    pub video: VideoPart,
    /// The `.osd` files of this video, in the order they play. None when it has none. More than one only when this is
    /// the only video of the flight and it is made of several recordings.
    pub osd: Vec<PathBuf>,
    /// The `.srt` file of this video.
    pub srt: Option<PathBuf>,
}

/// How videos that were opened go into the flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placing {
    /// They are the flight: what was open is closed.
    Replace,
    /// They follow the videos that are open.
    Append,
}

/// The `.osd` files of the flight that are open.
#[derive(Debug)]
pub struct LoadedOsd {
    /// Every file, in the order they play: those of the first video, then those of the second, and so on. There is
    /// always at least one.
    pub paths: Vec<PathBuf>,
    /// The screens of all the files, on one timeline.
    pub file: Arc<OsdFile>,
    /// Where each file sits on that timeline.
    pub parts: Vec<JoinPart>,
    pub profile: Profile,
}

impl LoadedOsd {
    /// The first file, which names the recording.
    pub fn path(&self) -> &Path {
        &self.paths[0]
    }
}

/// The `.srt` files of the flight that are open.
#[derive(Debug)]
pub struct LoadedSrt {
    /// Every file, in the order of the videos. There is always at least one.
    pub paths: Vec<PathBuf>,
    /// The subtitles of all the files, on the timeline of the whole video.
    pub file: Arc<SrtFile>,
    /// The fields the subtitles hold: the others cannot be drawn.
    pub fields: Vec<SrtField>,
}

/// Where an OSD font comes from.
#[derive(Debug, Clone)]
pub enum FontSource {
    /// A file the user chose.
    File(PathBuf),
    /// A font that comes with the program.
    Bundled(&'static BundledFont),
}

/// An OSD font that is open.
#[derive(Debug)]
pub struct LoadedFont {
    pub source: FontSource,
    /// The sheet of a file, or the sheets of a font that comes with the program.
    pub font: OsdFont,
}

/// The kinds of file the user picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Video,
    Osd,
    Srt,
    Font,
}

impl FileKind {
    pub const ALL: [FileKind; 4] = [Self::Video, Self::Osd, Self::Srt, Self::Font];

    /// The kind of a file, by its extension, whatever its case.
    pub fn of_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        Self::ALL.into_iter().find(|kind| {
            kind.extensions()
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
    }

    /// What the file is called to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Osd => ".osd file",
            Self::Srt => ".srt file",
            Self::Font => "OSD font file",
        }
    }

    /// The extensions of the file dialog. Both cases are there because the dialog of some systems tells them apart.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Video => &["mp4", "MP4", "mov", "MOV", "mkv", "MKV"],
            Self::Osd => &["osd", "OSD"],
            Self::Srt => &["srt", "SRT"],
            Self::Font => &["png", "PNG"],
        }
    }
}

/// The preview picture of steps 3, 4 and 5.
#[derive(Default)]
pub struct Preview {
    /// The video time that is shown, in seconds.
    pub time_s: f64,
    /// The picture shown.
    pub handle: Option<Handle>,
    /// The size of the picture shown, in pixels.
    pub shown: (u32, u32),
    /// The decoded frame without anything drawn on it, and the time it is from.
    pub base: Option<(f64, Arc<image::RgbaImage>)>,
    /// The number of the last request. Older answers are ignored.
    pub sequence: u64,
    /// A picture is being made.
    pub busy: bool,
    /// Why the preview could not be made.
    pub error: Option<String>,
    /// Clicking the picture hides or shows the OSD cell under the pointer.
    pub mask_mode: bool,
    /// The pointer, relative to the picture shown.
    pub hover: Option<iced::Point>,
    /// What was drawn on the last picture that was asked for.
    pub layers: PreviewLayers,
}

impl Preview {
    /// Shows a picture: `pixels` are its RGBA bytes.
    pub fn set_picture(&mut self, width: u32, height: u32, pixels: Vec<u8>) {
        self.shown = (width, height);
        self.handle = Some(Handle::from_rgba(width, height, pixels));
    }
}

/// Whether a dialog of the system for choosing a file or a folder is open. It is a window of its own, so the window of
/// the program is not frozen under it: this is what keeps a second click from opening a second dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    Closed,
    Open,
}

impl Dialog {
    pub fn is_open(self) -> bool {
        self == Self::Open
    }
}

/// The settings screen.
#[derive(Debug, Default)]
pub struct SettingsScreen {
    /// It is open, over the step.
    pub open: bool,
    /// It was opened by itself once because FFmpeg was missing. It is not opened that way again, so that closing it
    /// without fixing the problem is not met with it coming back.
    pub offered: bool,
}

/// The install of FFmpeg that the user asked for.
pub enum InstallState {
    /// None is going on.
    Idle,
    /// One is going on.
    Running(InstallRun),
    /// The last one failed, for this reason.
    Failed(String),
}

/// An install that is going on.
pub struct InstallRun {
    /// Tells it from an earlier one that was cancelled and may still be winding down.
    pub id: u64,
    pub cancel: CancelToken,
    /// How far it has come. `None` until the first report.
    pub progress: Option<Progress>,
}

/// The free space of the disk where the output will go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSpace {
    /// The folder that was measured.
    pub folder: PathBuf,
    pub free_bytes: u64,
}

/// The state of a render.
pub enum RenderState {
    /// Nothing has been started.
    Idle,
    /// A render is running.
    Running(Running),
    /// The render ended.
    Finished(Result<Box<Outcome>, String>),
}

/// A render that is running.
pub struct Running {
    pub cancel: CancelToken,
    pub stage: Stage,
    pub audio: (u64, u64),
    pub video: (u64, u64),
    pub started: Instant,
    pub warnings: Vec<String>,
    pub cancelling: bool,
}

impl Running {
    pub fn new(cancel: CancelToken) -> Self {
        Self {
            cancel,
            stage: Stage::Preparing,
            audio: (0, 0),
            video: (0, 0),
            started: Instant::now(),
            warnings: Vec::new(),
            cancelling: false,
        }
    }
}

/// What the screen of the flight data holds.
#[derive(Debug, Default)]
pub struct DataScreen {
    /// It is drawn over the current step, which keeps its state.
    pub open: bool,
    /// The statistics of the telemetry, worked out when the screen is opened.
    pub summary: Option<Arc<Summary>>,
    /// The signal whose graph is shown.
    pub signal: Option<String>,
    /// Leave the GPS positions out of the CSV.
    pub without_gps: bool,
    /// Where the CSV was written, or why it could not be.
    pub exported: Option<Result<PathBuf, String>>,
}

/// What the telemetry gives the sound.
pub struct Telemetry {
    pub recording: Arc<Recording>,
    /// The signals the sound can use, or why it cannot be made.
    pub signals: Result<Arc<SignalSet>, String>,
}

/// What happened to one video of the queue.
#[derive(Debug, Clone, PartialEq)]
pub enum QueueStatus {
    /// Not started.
    Waiting,
    /// Being rendered.
    Running,
    /// Rendered; what to tell the user.
    Done(String),
    /// Did not render; why.
    Failed(String),
    /// Stopped by the user.
    Cancelled,
}

/// One video in the queue, with everything its render needs.
#[derive(Clone)]
pub struct QueueItem {
    /// What the video is called.
    pub title: String,
    /// The plan, made with the settings of the wizard when the video was added.
    pub plan: Arc<RenderPlan>,
    /// Where it stands.
    pub status: QueueStatus,
}

impl std::fmt::Debug for QueueItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueItem")
            .field("title", &self.title)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// The videos of a folder that were made ready for the queue, and why the others were left out.
#[derive(Debug)]
pub struct FolderQueue {
    pub items: Vec<QueueItem>,
    /// One line for each video that is in the queue without some of what the settings ask for, and why.
    pub left_out: Vec<String>,
    /// One line for each video that was left out.
    pub skipped: Vec<String>,
}

impl QueueItem {
    /// An item for a plan that was just made.
    pub fn new(plan: RenderPlan) -> Self {
        let videos = plan.footage.parts();
        let title = match videos.len() {
            1 => file_name(&videos[0].path),
            more => format!("{} and {} more", file_name(&videos[0].path), more - 1),
        };
        Self {
            title,
            plan: Arc::new(plan),
            status: QueueStatus::Waiting,
        }
    }
}

/// The videos waiting to be rendered one after the other with the same settings.
#[derive(Default)]
pub struct Queue {
    pub items: Vec<QueueItem>,
    /// The queue is being worked through.
    pub running: bool,
    /// The item that is being rendered.
    pub current: Option<usize>,
    /// The videos of a folder are being prepared.
    pub preparing: bool,
}

impl Queue {
    /// How many items have not started.
    pub fn waiting(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == QueueStatus::Waiting)
            .count()
    }
}

/// A question the window asks before it does what cannot be undone. While it is open it covers the window, and
/// nothing else can be clicked until it is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// The window was asked to close while a render or an install runs.
    CloseWhileWorking,
    /// The user asked to stop the render (and the queue, if one is being worked through).
    StopRender,
    /// The user asked to stop the install of FFmpeg.
    StopInstall,
    /// The user asked to delete the profile of the marks on the picture that is in use.
    DeleteProfile,
    /// The user asked to bring every setting back to the default.
    ResetAll,
}

/// A number the user typed: spaces around it are ignored, and a comma is taken as the decimal point. Infinity and
/// "not a number" are not numbers here.
pub fn parse_number(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())
}

/// How the scale between the video and the OSD is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScaleChoice {
    Auto,
    Off,
    Manual,
}

impl ScaleChoice {
    pub const ALL: [ScaleChoice; 3] = [Self::Auto, Self::Off, Self::Manual];
}

impl std::fmt::Display for ScaleChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Auto => "Automatic (from the durations)",
            Self::Off => "None (same speed)",
            Self::Manual => "Manual",
        })
    }
}

/// The timing of the OSD as the user typed it. What it means is worked out when it is needed, so there is one copy
/// of the choice and not a text and a number that could disagree. The window remembers it as typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncInput {
    pub choice: ScaleChoice,
    pub manual_scale: String,
    /// Seconds of video before the telemetry starts.
    pub offset: String,
}

impl Default for SyncInput {
    fn default() -> Self {
        Self {
            choice: ScaleChoice::Auto,
            manual_scale: "1.000".to_owned(),
            offset: "0".to_owned(),
        }
    }
}

impl SyncInput {
    /// The options the text stands for. A number that cannot be read counts as no correction.
    pub fn options(&self) -> SyncOptions {
        let scale = match self.choice {
            ScaleChoice::Auto => ScaleMode::Auto,
            ScaleChoice::Off => ScaleMode::Off,
            ScaleChoice::Manual => ScaleMode::Manual {
                scale: parse_number(&self.manual_scale).unwrap_or(1.0),
            },
        };
        SyncOptions {
            scale,
            offset_s: parse_number(&self.offset).unwrap_or(0.0),
        }
    }
}

/// The start and the length of the stretch of the video to render, as the user typed them. The window remembers them.
/// Whether a stretch is asked for is not part of this, and is not remembered: see `FlightReplay::stretch_on`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StretchInput {
    pub start: String,
    pub duration: String,
}

impl Default for StretchInput {
    fn default() -> Self {
        Self {
            start: "0".to_owned(),
            duration: "30".to_owned(),
        }
    }
}

impl StretchInput {
    /// The stretch the text stands for. A start that cannot be read is the beginning, and a length that cannot be
    /// read is the rest of the video.
    pub fn window(&self) -> Window {
        Window {
            start_s: parse_number(&self.start).unwrap_or(0.0),
            duration_s: parse_number(&self.duration),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_extension_in_either_case() {
        let kind = |name: &str| FileKind::of_path(Path::new(name));
        assert_eq!(kind("/flights/a.MP4"), Some(FileKind::Video));
        assert_eq!(kind("b.mkv"), Some(FileKind::Video));
        assert_eq!(kind("b.Mov"), Some(FileKind::Video));
        assert_eq!(kind("a.OSD"), Some(FileKind::Osd));
        assert_eq!(kind("a.srt"), Some(FileKind::Srt));
        assert_eq!(kind("font.png"), Some(FileKind::Font));
        assert_eq!(kind("notes.txt"), None);
        assert_eq!(kind("no_extension"), None);
    }

    #[test]
    fn a_typed_number_may_have_spaces_and_a_decimal_comma() {
        assert_eq!(parse_number(" 1,25 "), Some(1.25));
        assert_eq!(parse_number("30"), Some(30.0));
        assert_eq!(parse_number("-0.5"), Some(-0.5));
        assert_eq!(parse_number(""), None);
        assert_eq!(parse_number("abc"), None);
        // Rust reads these words as numbers, but no time or scale is one.
        for word in ["inf", "-infinity", "NaN", "1e999"] {
            assert_eq!(parse_number(word), None, "{word}");
        }
    }

    #[test]
    fn the_timing_follows_what_was_typed() {
        let mut input = SyncInput::default();
        assert_eq!(input.options(), SyncOptions::default());

        input.choice = ScaleChoice::Manual;
        input.manual_scale = "1,02".into();
        input.offset = "2,5".into();
        let options = input.options();
        assert_eq!(options.scale, ScaleMode::Manual { scale: 1.02 });
        assert_eq!(options.offset_s, 2.5);

        input.manual_scale = "nonsense".into();
        input.offset = String::new();
        let options = input.options();
        assert_eq!(
            options.scale,
            ScaleMode::Manual { scale: 1.0 },
            "no correction"
        );
        assert_eq!(options.offset_s, 0.0);

        input.choice = ScaleChoice::Off;
        assert_eq!(input.options().scale, ScaleMode::Off);
    }

    #[test]
    fn a_stretch_is_read_from_what_was_typed() {
        let mut input = StretchInput {
            start: "12,5".into(),
            duration: "30".into(),
        };
        assert_eq!(
            input.window(),
            Window {
                start_s: 12.5,
                duration_s: Some(30.0)
            }
        );

        input.start = "x".into();
        input.duration = String::new();
        assert_eq!(
            input.window(),
            Window {
                start_s: 0.0,
                duration_s: None
            },
            "an unreadable start is the beginning and an unreadable length is the rest"
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The messages of the application.

use std::path::PathBuf;
use std::sync::Arc;

use flight_replay_core::screen::{PixelRect, Reading};

use flight_replay_core::ffmpeg::install::Progress;
use flight_replay_core::ffmpeg::{EncoderInfo, Tools};
use flight_replay_core::font::BundledFont;
use flight_replay_core::footage::VideoPart;
use flight_replay_core::render::{Event, Outcome};
use flight_replay_core::srt::SrtField;
use flight_replay_core::synth::{AircraftKind, AmbientSound};
use flight_replay_core::telemetry::Recording;
use iced::Point;

use crate::preferences::ThemeChoice;
use crate::reading::{Choice, Shot};
use crate::sound_params::Param;
use crate::state::{
    Confirmation, FileKind, FolderQueue, LoadedFont, LoadedOsd, LoadedSrt, Placing, ScaleChoice,
};
use crate::wizard::{OsdPlace, Step};

/// An edit of the OSD placement.
#[derive(Debug, Clone, Copy)]
pub enum OsdEdit {
    X(i32),
    Y(i32),
    Center,
    Reset,
    MaskMode(bool),
    ClearMasks,
}

/// An edit of the SRT fields.
#[derive(Debug, Clone, Copy)]
pub enum SrtEdit {
    Field(SrtField, bool),
    PositionX(f32),
    PositionY(f32),
    Scale(f32),
}

/// An edit of the synchronisation.
#[derive(Debug, Clone)]
pub enum SyncEdit {
    Scale(ScaleChoice),
    ManualScale(String),
    Offset(String),
}

/// An edit of the sound.
#[derive(Debug, Clone)]
pub enum SoundEdit {
    Param(Param, f64),
    SampleRate(u32),
    Stereo(bool),
    /// Choose what is heard before takeoff.
    Ambient(AmbientSound),
    /// Choose the kind of aircraft: it sets what belongs to the aircraft and the first sound of the kind.
    Aircraft(AircraftKind),
    /// Take the sound of a kind of motor and propeller: the place in `MOTOR_PRESETS`.
    MotorPreset(usize),
    Preset(String),
    PresetName(String),
    SavePreset,
    DeletePreset,
    ResetToDefaults,
}

/// An edit of the output.
#[derive(Debug, Clone)]
pub enum OutputEdit {
    Encoder(String),
    Bitrate(u32),
    Upscale(bool),
    ChromaKey(bool),
    AudioBitrate(u32),
    Faststart(bool),
    ShowUndetected(bool),
    Path(String),
    Overwrite(bool),
    ReplaceAudio(bool),
    Stretch(bool),
    StretchStart(String),
    StretchDuration(String),
}

/// What a render reports.
#[derive(Debug, Clone)]
pub enum RenderMessage {
    Event(Event),
    Done(Result<Arc<Outcome>, RenderFailure>),
}

/// Why a render did not end with a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderFailure {
    /// The user stopped it.
    Cancelled,
    /// It failed, for this reason.
    Failed(String),
}

impl std::fmt::Display for RenderFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => {
                f.write_str(&flight_replay_core::render::RenderError::Cancelled.to_string())
            }
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

/// What an install of FFmpeg reports.
#[derive(Debug, Clone)]
pub enum InstallMessage {
    Progress(Progress),
    /// It ended: the error is the reason, in words for the user.
    Done(Result<(), String>),
}

/// What happens on the screen of the flight data.
#[derive(Debug, Clone)]
pub enum DataMessage {
    Open,
    Close,
    Signal(String),
    WithoutGps(bool),
    Export,
    ExportTo(Option<PathBuf>),
    Exported(Result<PathBuf, String>),
}

/// What happens on the step that reads the picture. A number says which request an answer is for.
#[derive(Debug, Clone)]
pub enum ReadingMessage {
    /// Go to the step, from anywhere: the OSD is in the picture.
    Open,
    Time(f64),
    TimeReleased,
    Shot(u64, Result<Shot, String>),
    /// A click or a drag on the picture, in pixels of the video.
    Selected(PixelRect),
    /// Cells more (or fewer) on the left and on the right of the selection.
    Resize(i32, i32),
    Choice(Choice),
    CustomName(String),
    Typed(String),
    Add,
    Remove(String),
    NewLayout,
    RemoveLayout,
    Forget,
    /// Use the profile with this name, or the default one.
    Profile(Option<String>),
    ProfileName(String),
    /// Make a profile with the name typed, with the marks of the one in use or with none.
    NewProfile {
        copy: bool,
    },
    Rate(u32),
    Start,
    Cancel,
    /// Go on without reading the video, and so without the sound.
    Skip,
    Progress(u64, f32),
    Done(u64, Result<Arc<Reading>, String>),
}

/// A message of the application.
#[derive(Debug, Clone)]
pub enum Message {
    // navigation
    Next,
    Back,
    GoTo(Step),
    // environment
    ToolsLocated(Result<Arc<Tools>, String>),
    EncodersDetected(Arc<Vec<EncoderInfo>>),
    ChooseFfmpegFolder,
    FfmpegFolderChosen(Option<PathBuf>),
    Theme(ThemeChoice),
    // the settings screen
    /// What a dialog of the system answered: it is closed now. It holds the message that says what was chosen, which is
    /// handled as if it had arrived by itself. Every dialog is asked for through `tasks`, which wraps the answer.
    Dialog(Box<Message>),
    /// The screen of the flight data.
    Data(DataMessage),
    /// The step that reads the picture, and the reading.
    Reading(ReadingMessage),
    OpenSettings,
    CloseSettings,
    /// Download and install FFmpeg, because the user asked for it.
    InstallFfmpeg,
    /// What the install with this number reports. What an install that was cancelled says is ignored.
    Install(u64, InstallMessage),
    /// Delete the copy of FFmpeg that the application installed.
    RemoveInstalledFfmpeg,
    /// Look for FFmpeg again.
    RecheckFfmpeg,
    OpenSettingsFolder,
    OpenProjectPage,
    // files
    /// Where the OSD is, when no video has an `.osd` file.
    OsdIs(OsdPlace),
    /// Choose a file of this kind. For the videos, the ones chosen are the flight. For the `.osd` and the `.srt`, it is
    /// the file of the first video: another video has its own messages.
    Browse(FileKind),
    FileChosen(FileKind, Option<PathBuf>),
    FileDropped(PathBuf),
    /// The videos dropped together have all arrived: they are opened as one flight.
    DropsSettled,
    Clear(FileKind),
    /// A font that comes with the program was chosen from the list.
    UseBundledFont(&'static BundledFont),
    /// Choose the videos that follow the ones that are open.
    AddVideos,
    /// The videos that the user chose, or none when the dialog was closed. They are the flight.
    VideosChosen(Vec<PathBuf>),
    /// The videos that the user chose to follow the ones that are open, or none.
    VideosAdded(Vec<PathBuf>),
    /// Take the video at this place out of the flight.
    RemoveVideo(usize),
    /// Play the video at this place before the one in front of it.
    MoveVideoUp(usize),
    VideosLoaded(Placing, Result<Vec<VideoPart>, String>),
    /// Choose the `.osd` or the `.srt` of the video at this place.
    BrowseClipFile(FileKind, usize),
    ClipFileChosen(FileKind, usize, Option<PathBuf>),
    /// Take the `.osd` or the `.srt` of the video at this place out.
    ClearClipFile(FileKind, usize),
    /// The `.osd` files that the load with this number read.
    OsdLoaded(u64, Result<Arc<LoadedOsd>, String>),
    /// Choose another `.osd` file for a video made of several recordings.
    AddOsd,
    OsdAdded(Option<PathBuf>),
    /// Take the `.osd` file at this place out of the list.
    RemoveOsdFile(usize),
    /// Play the `.osd` file at this place before the one in front of it.
    MoveOsdFileUp(usize),
    /// The `.srt` files that the load with this number read.
    SrtLoaded(u64, Result<Arc<LoadedSrt>, String>),
    /// The font that the load with this number read.
    FontLoaded(u64, Result<Arc<LoadedFont>, String>),
    /// The telemetry of the `.osd` files that the load with this number read.
    TelemetryReady(u64, Result<Arc<Recording>, String>),
    // layers
    DrawOsd(bool),
    DrawSrt(bool),
    MakeSound(bool),
    Osd(OsdEdit),
    Srt(SrtEdit),
    Sync(SyncEdit),
    Sound(SoundEdit),
    Output(OutputEdit),
    // preview
    /// Show the layers of the other steps in the preview, or only the layer of the step.
    ShowOtherLayers(bool),
    PreviewTime(f64),
    PreviewTimeReleased,
    PreviewReady(u64, Result<Arc<crate::preview::PreviewResult>, String>),
    PreviewHover(Point),
    PreviewExited,
    PreviewPressed,
    // the preview in motion
    /// Make the motor sound from the time of the preview, and play it with the picture.
    PlayAudio,
    /// The sound that the `PlayAudio` with this number asked for.
    AudioRendered(u64, Result<Arc<Vec<i16>>, String>),
    /// Play the picture alone from the time of the preview.
    PlayPicture,
    StopPlay,
    /// Time to look at whether the play with this number is over.
    PlayTick(u64),
    /// The picture of the play with this number starts again, unless there was another edit after the one with this
    /// number.
    RestartPlayback {
        play: u64,
        edit: u64,
    },
    /// A picture of the preview that plays, from the stream with this number.
    PlayFrame(u64, Result<Arc<crate::playback::PlayFrame>, String>),
    // output
    BrowseOutput,
    OutputChosen(Option<PathBuf>),
    // queue
    QueueAdd,
    QueueAddFolder,
    QueueFolderChosen(Option<PathBuf>),
    QueueFolderPlanned(Result<Arc<FolderQueue>, String>),
    QueueRemove(usize),
    QueueClearFinished,
    QueueStart,
    // render
    StartRender,
    Render(RenderMessage),
    OpenOutputFolder,
    /// Show or hide the FFmpeg command before the render.
    ShowCommand(bool),
    CopyCommand,
    DismissNotice(usize),
    // application
    SystemTheme(iced::theme::Mode),
    CloseRequested,
    /// The window was asked to close, and the work it waits for did not end in time.
    CloseTimedOut,
    /// The user asked for something that cannot be undone: the window asks the question before it does it.
    Ask(Confirmation),
    /// The open question was answered with a yes.
    Confirmed,
    /// The open question was answered with a no.
    Declined,
    /// Escape, which no widget took: answers no to a question, or closes the settings screen.
    EscapePressed,
    /// Enter, which no widget took: answers yes to a question.
    EnterPressed,
    /// The time has come to write the settings that changed in a burst of edits.
    SaveSettings,
}

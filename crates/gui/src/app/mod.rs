// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The application: its state, and how it reacts to each message.
//!
//! [`FlightReplay::update`] is one flat table from message to handler, so the compiler checks that every message is
//! handled. The handlers are in the modules of this folder, one for each part of the work:
//!
//! - `files`: opening, replacing and clearing the videos of the flight and the files that go with each
//! - `options`: what to draw, how to encode, and the other choices of the steps
//! - `picture`: the preview picture
//! - `persist`: writing the settings file whenever a choice changes
//! - `play`: the preview in motion, with the sound or without it
//! - `rendering`: the plan of the render, and running it
//! - `queue`: several videos, one after the other
//! - `settings`: the settings screen, and installing FFmpeg

mod confirm;
mod data;
mod files;
mod options;
mod persist;
mod picture;
mod play;
mod queue;
mod reading;
mod rendering;
mod settings;

use std::path::PathBuf;
use std::sync::Arc;

use flight_replay_core::config::{self, Settings};
use flight_replay_core::ffmpeg::{EncoderInfo, Tools};
use flight_replay_core::font::{BundledFont, ScaledFont};
use flight_replay_core::footage::Footage;
use flight_replay_core::paths::file_name;
use flight_replay_core::render::{Availability, Omission};
use flight_replay_core::screen::PICTURE_SOURCE;
use flight_replay_core::synth::SignalSet;
use flight_replay_core::telemetry::Recording;
use flight_replay_core::timeline::Timeline;
use iced::{Subscription, Task, Theme};

use crate::message::Message;
use crate::preferences::{self, Preferences, ThemeChoice};
use crate::reading::{PictureReport, ReadingScreen};
use crate::state::{
    Clip, Confirmation, DataScreen, Dialog, DiskSpace, FileKind, InstallState, LoadedFont,
    LoadedOsd, LoadedSrt, Placing, Preview, Queue, RenderState, SettingsScreen, Telemetry,
};
use crate::tasks;
use crate::wizard::{self, Context, OsdPlace, Step};
use persist::SettingsFile;
use play::{Playing, SoundRequest};

/// How long, in milliseconds, a window that was asked to close waits for a render or an install to stop and clean up.
const CLOSE_WAIT_MS: u64 = 10_000;

/// The state of the search for FFmpeg.
pub enum ToolsState {
    Searching,
    Found(Arc<Tools>),
    Missing(String),
}

/// Where the FFmpeg that is in use came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsOrigin {
    /// The copy that Flight Replay installed.
    Installed,
    /// The folder the user chose.
    ChosenFolder,
    /// Somewhere on the system: `PATH`, the usual folders or the folder of the program.
    System,
}

impl ToolsOrigin {
    /// The origin in words, to follow "FFmpeg 7.1 ·" or "Origin:".
    pub fn label(self) -> &'static str {
        match self {
            Self::Installed => "installed by Flight Replay",
            Self::ChosenFolder => "from the folder you chose",
            Self::System => "found on this system",
        }
    }
}

/// Whether what the program opens by itself when it starts has been opened: the video given on the command line, and
/// the font used last. Looking for FFmpeg again later (the user chose a folder, an install ended) must not open them
/// again over what the user has done since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Startup {
    Pending,
    Done,
}

/// What is being loaded right now.
#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per file that can be loading at the same time"
)]
pub struct Busy {
    pub video: bool,
    pub osd: bool,
    pub srt: bool,
    pub font: bool,
    pub telemetry: bool,
    pub audio: bool,
}

impl Busy {
    /// Whether a file of this kind is being loaded.
    pub fn of(&self, kind: FileKind) -> bool {
        match kind {
            FileKind::Video => self.video,
            FileKind::Osd => self.osd,
            FileKind::Srt => self.srt,
            FileKind::Font => self.font,
        }
    }
}

/// The application.
pub struct FlightReplay {
    /// What a render needs.
    pub settings: Settings,
    /// What the window remembers.
    pub preferences: Preferences,
    system_mode: iced::theme::Mode,
    file: SettingsFile,
    pub notices: Vec<String>,
    /// The question that waits for an answer, over the whole window. It is never remembered.
    confirming: Option<Confirmation>,
    /// The window was asked to close, and closes when the work that is running has stopped.
    closing: bool,
    /// The settings screen.
    pub settings_screen: SettingsScreen,
    startup: Startup,

    pub tools: ToolsState,
    pub encoders: Option<Arc<Vec<EncoderInfo>>>,
    /// A dialog of the system for choosing a file or a folder.
    pub dialog: Dialog,
    /// The install of FFmpeg that the user asked for.
    pub install: InstallState,
    /// How many installs have been started, to tell one from the one before it.
    install_runs: u64,
    /// The free space where the output will go, read whenever the screens that show it open.
    pub disk: Option<DiskSpace>,
    /// Flight Replay keeps a copy of FFmpeg that it installed.
    pub managed_installed: bool,

    pub step: Step,
    /// The videos of the flight, in the order they play, each with the files chosen for it. This is what the user
    /// chose: the rest of what is about the videos and their files is worked out from it.
    pub clips: Vec<Clip>,
    /// The videos on one timeline. `None` without a video.
    pub footage: Option<Arc<Footage>>,
    /// The `.osd` files of all the videos, on one timeline. `None` until every video has one and they are read.
    pub osd: Option<Arc<LoadedOsd>>,
    /// The `.srt` files of all the videos, on the timeline of the whole video. `None` until every video has one and
    /// they are read.
    pub srt: Option<Arc<LoadedSrt>>,
    /// How many times the `.osd` files, the `.srt` files and the font were asked for. An answer that is not for the
    /// last time was overtaken by a change of the files, and is ignored.
    osd_load: u64,
    srt_load: u64,
    font_load: u64,
    /// Videos dropped on the window that wait for the others dropped with them.
    dropped_videos: Vec<PathBuf>,
    pub font: Option<Arc<LoadedFont>>,
    /// The font at the size of the video, made when the font and the video are both open.
    scaled_font: Option<Arc<ScaledFont>>,
    pub telemetry: Option<Telemetry>,
    /// What reading the picture gave, when the telemetry comes from it.
    pub picture: Option<PictureReport>,
    pub data: DataScreen,
    pub reading: ReadingScreen,
    pub busy: Busy,
    pub file_errors: Vec<(FileKind, String)>,

    pub preview: Preview,

    /// The name typed to save the sound under.
    pub preset_name: String,
    /// The preview that is playing: the clock, the picture, and the sound if the step has one.
    playing: Option<Playing>,
    /// The sound of the preview that is being made, to play when it is ready.
    sound_request: Option<SoundRequest>,
    /// Why the preview could not play.
    pub play_error: Option<String>,

    pub output_path: String,
    /// Render only a stretch of the video, a quick test of the whole render. It is not remembered: it is off whenever
    /// the program or a video is opened, so that nothing is rendered short by mistake. The start and the length of the
    /// stretch are remembered, in the preferences.
    pub stretch_on: bool,

    pub render: RenderState,
    pub queue: Queue,
    pub command_lines: Vec<String>,
}

impl FlightReplay {
    /// Starts the application: reads the settings and looks for FFmpeg.
    pub fn boot() -> (Self, Task<Message>) {
        let app = Self::new(config::default_path());
        let preferred = app.settings.ffmpeg_dir.clone();
        (
            app,
            Task::batch([
                tasks::locate_tools(preferred),
                iced::system::theme().map(Message::SystemTheme),
            ]),
        )
    }

    /// The application at the first step, with the settings read from `settings_path`.
    pub fn new(settings_path: Option<PathBuf>) -> Self {
        let (settings, preferences, notice) = settings_path.as_deref().map_or_else(
            || (Settings::default(), Preferences::default(), None),
            preferences::load,
        );
        let file = SettingsFile::new(settings_path, &settings, &preferences);
        let mut app = Self {
            preset_name: preferences.selected_preset.clone().unwrap_or_default(),
            settings,
            preferences,
            system_mode: iced::theme::Mode::None,
            file,
            notices: notice.into_iter().collect(),
            confirming: None,
            closing: false,
            settings_screen: SettingsScreen::default(),
            startup: Startup::Pending,
            tools: ToolsState::Searching,
            encoders: None,
            dialog: Dialog::Closed,
            install: InstallState::Idle,
            install_runs: 0,
            disk: None,
            managed_installed: false,
            step: Step::Welcome,
            clips: Vec::new(),
            footage: None,
            osd: None,
            srt: None,
            osd_load: 0,
            srt_load: 0,
            font_load: 0,
            dropped_videos: Vec::new(),
            font: None,
            scaled_font: None,
            telemetry: None,
            picture: None,
            data: DataScreen::default(),
            reading: ReadingScreen::default(),
            busy: Busy::default(),
            file_errors: Vec::new(),
            preview: Preview::default(),
            playing: None,
            sound_request: None,
            play_error: None,
            output_path: String::new(),
            stretch_on: false,
            render: RenderState::Idle,
            queue: Queue::default(),
            command_lines: Vec::new(),
        };
        app.refresh_environment();
        app
    }

    /// A file given on the command line, such as the video that the system opens with this application.
    fn path_from_arguments() -> Option<PathBuf> {
        std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            // The settings and the output name keep this path, so it must not depend on the folder we run from.
            .map(|p| std::path::absolute(&p).unwrap_or(p))
    }

    /// The colour scheme.
    pub fn theme(&self) -> Theme {
        match self.preferences.theme {
            ThemeChoice::System => <Theme as iced::theme::Base>::default(self.system_mode),
            ThemeChoice::Light => Theme::Light,
            ThemeChoice::Dark => Theme::Dark,
        }
    }

    /// Drag and drop, closing the window, the Escape and Enter keys that no widget took (they answer a question, and
    /// Escape closes the settings screen), and changes of the system colour scheme.
    pub fn subscription() -> Subscription<Message> {
        let events = iced::event::listen_with(|event, status, _window| match event {
            iced::Event::Window(iced::window::Event::FileDropped(path)) => {
                Some(Message::FileDropped(path))
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(key),
                ..
            }) if status == iced::event::Status::Ignored => match key {
                iced::keyboard::key::Named::Escape => Some(Message::EscapePressed),
                iced::keyboard::key::Named::Enter => Some(Message::EnterPressed),
                _ => None,
            },
            iced::Event::Window(iced::window::Event::CloseRequested) => {
                Some(Message::CloseRequested)
            }
            _ => None,
        });
        Subscription::batch([
            events,
            iced::system::theme_changes().map(Message::SystemTheme),
        ])
    }

    // ----- what the views and the wizard need to know

    /// The tools, if they were found.
    pub fn tools(&self) -> Option<Arc<Tools>> {
        match &self.tools {
            ToolsState::Found(tools) => Some(Arc::clone(tools)),
            _ => None,
        }
    }

    /// Where these tools came from.
    pub fn origin_of(&self, tools: &Tools) -> ToolsOrigin {
        if tools.is_managed() {
            ToolsOrigin::Installed
        } else if self
            .settings
            .ffmpeg_dir
            .as_deref()
            .is_some_and(|dir| tools.ffmpeg().starts_with(dir))
        {
            ToolsOrigin::ChosenFolder
        } else {
            ToolsOrigin::System
        }
    }

    /// The video encoders that work, as names with their kind. `None` while it is not known.
    pub fn working_encoders(&self) -> Option<Vec<String>> {
        self.encoders.as_ref().map(|list| {
            list.iter()
                .filter(|encoder| encoder.works)
                .map(|encoder| format!("{} ({})", encoder.name, encoder.kind()))
                .collect()
        })
    }

    /// The facts the wizard rules work from.
    pub fn context(&self) -> Context {
        Context {
            osd: self.osd_place(),
            osd_unknown: self.lacks_every_osd() && self.preferences.missing_osd.is_none(),
            reading: self.osd_reading(),
            reading_skipped: self.reading.skipped,
            srt: self.clips.iter().any(|clip| clip.srt.is_some()),
            tools_found: self.tools().is_some(),
            video: self.footage.is_some(),
            draw_osd: self.draw_osd_on(),
            draw_srt: self.draw_srt_on(),
            make_sound: self.sound_on(),
            output_path: !self.output_path.trim().is_empty(),
            encoder: !self.settings.output.encoder.is_empty(),
        }
    }

    /// Whether there are videos and none of them has an `.osd` file: only the user knows where the OSD is.
    pub fn lacks_every_osd(&self) -> bool {
        !self.clips.is_empty() && self.clips.iter().all(|clip| clip.osd.is_empty())
    }

    /// Where the OSD of the flight is: what the user said when no video has an `.osd` file, and otherwise a file.
    pub fn osd_place(&self) -> OsdPlace {
        if self.lacks_every_osd() {
            self.preferences.missing_osd.unwrap_or_default()
        } else {
            OsdPlace::File
        }
    }

    /// The user says where the OSD is. What was read from the picture goes when it is not there.
    fn set_osd_place(&mut self, place: OsdPlace) -> Task<Message> {
        self.preferences.missing_osd = Some(place);
        if place != OsdPlace::Picture {
            self.forget_picture();
        }
        Task::none()
    }

    /// What the files at hand allow, apart from what the telemetry says: why the OSD, the SRT data and the sound
    /// cannot be made, if they cannot.
    ///
    /// With several videos the reasons name the ones that lack a file, because what is drawn or made follows the
    /// whole flight and needs the file of every video.
    pub fn files_allow(&self) -> Availability {
        let several = self.clips.len() > 1;
        let named = |kind| {
            if several {
                self.videos_without(kind)
            } else {
                Vec::new()
            }
        };
        Availability::new(
            self.osd.as_ref().map(|o| &*o.file),
            self.font.is_some(),
            self.srt.is_some(),
        )
        .naming(&named(FileKind::Osd), &named(FileKind::Srt))
    }

    /// The names of the videos that have no file of this kind chosen (`.osd` or `.srt`).
    pub fn videos_without(&self, kind: FileKind) -> Vec<String> {
        self.clips
            .iter()
            .filter(|clip| match kind {
                FileKind::Osd => clip.osd.is_empty(),
                FileKind::Srt => clip.srt.is_none(),
                FileKind::Video | FileKind::Font => false,
            })
            .map(|clip| file_name(&clip.video.path))
            .collect()
    }

    /// What the files and the telemetry allow. What is not allowed is left out of the render, and the steps say why.
    pub fn availability(&self) -> Availability {
        let mut files = self.files_allow();
        if self.osd_place() == OsdPlace::Picture {
            files = files.with_osd_in_picture(self.telemetry_from_picture());
        }
        files.with_telemetry(self.telemetry_problem())
    }

    /// What the user asked for that is left out of the render, with the reasons. Only what has a step in this flight
    /// counts: nobody expects an OSD to be drawn on a video that has it in the picture.
    pub fn omissions(&self) -> Vec<Omission> {
        let steps = self.context().steps();
        let settings = &self.settings;
        let asked = Settings {
            draw_osd: settings.draw_osd && steps.contains(&Step::Overlay),
            draw_srt: settings.draw_srt && steps.contains(&Step::Srt),
            make_sound: settings.make_sound && steps.contains(&Step::Sound),
            ..settings.clone()
        };
        self.availability().omissions(&asked)
    }

    /// Why the telemetry cannot drive the sound yet, if it cannot: it is being read, it could not be read, or it
    /// lacks what the sound needs.
    fn telemetry_problem(&self) -> Option<String> {
        if !self.telemetry_from_picture() {
            self.osd.as_ref()?;
        }
        match &self.telemetry {
            Some(Telemetry {
                signals: Err(error),
                ..
            }) if !error.is_empty() => Some(error.clone()),
            Some(Telemetry { signals: Ok(_), .. }) => None,
            _ if self.busy.telemetry => Some("The telemetry is being read.".to_owned()),
            _ => Some("The telemetry of the .osd file could not be read.".to_owned()),
        }
    }

    /// Whether the OSD is drawn: it is wanted, and there are an `.osd` file and a font.
    pub fn draw_osd_on(&self) -> bool {
        self.settings.draw_osd && self.availability().osd.is_none()
    }

    /// Whether the SRT data are drawn: they are wanted, and there is an `.srt` file.
    pub fn draw_srt_on(&self) -> bool {
        self.settings.draw_srt && self.availability().srt.is_none()
    }

    /// Whether the sound is made: it is wanted, and the `.osd` file gives what it needs.
    pub fn sound_on(&self) -> bool {
        self.settings.make_sound && self.availability().sound.is_none()
    }

    /// The mapping between video time and telemetry time.
    pub fn timeline(&self) -> Option<Timeline> {
        let footage = self.footage.as_ref()?;
        if self.telemetry_from_picture() {
            let sync = self.preferences.sync.options();
            return Some(Timeline::of_picture(sync, footage.info().duration_s));
        }
        footage.timeline(self.preferences.sync.options(), &self.osd.as_ref()?.parts)
    }

    /// The signals of the sound, if the telemetry has been read and has what the sound needs.
    pub fn signals(&self) -> Option<Arc<SignalSet>> {
        match &self.telemetry {
            Some(Telemetry {
                signals: Ok(signals),
                ..
            }) => Some(Arc::clone(signals)),
            _ => None,
        }
    }

    /// What went wrong when the file of this kind was opened.
    pub fn file_error(&self, kind: FileKind) -> Option<&str> {
        self.file_errors
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, e)| e.as_str())
    }

    fn set_file_error(&mut self, kind: FileKind, error: Option<String>) {
        self.file_errors.retain(|(k, _)| *k != kind);
        if let Some(error) = error {
            self.file_errors.push((kind, error));
        }
    }

    /// Whether a render is running.
    pub fn is_rendering(&self) -> bool {
        matches!(self.render, RenderState::Running(_))
    }

    /// Whether an install of FFmpeg is running.
    pub fn is_installing(&self) -> bool {
        matches!(self.install, InstallState::Running(_))
    }

    // ----- what is remembered and what is derived

    fn rebuild_scaled_font(&mut self) {
        self.scaled_font = match (&self.font, &self.footage) {
            (Some(font), Some(footage)) => {
                Some(Arc::new(font.font.scaled_for(footage.info().height)))
            }
            _ => None,
        };
    }

    /// Takes a recording as the telemetry in use, and works out from it what the sound needs.
    fn use_recording(&mut self, recording: Arc<Recording>) {
        self.telemetry = Some(Telemetry {
            recording,
            signals: Err(String::new()),
        });
        self.recompute_signals();
    }

    /// Works out again what the sound can follow, after the telemetry or the sound settings changed.
    fn recompute_signals(&mut self) {
        let from_picture = self.telemetry_from_picture();
        let Some(telemetry) = &mut self.telemetry else {
            return;
        };
        let name = match &self.osd {
            Some(osd) => file_name(osd.path()),
            None if from_picture => PICTURE_SOURCE.to_owned(),
            None => return,
        };
        telemetry.signals = SignalSet::collect(
            &telemetry.recording.table,
            &self.settings.sound,
            &name,
            telemetry.recording.frames,
        )
        .map(Arc::new)
        .map_err(|e| e.to_string());
    }

    // ----- the messages

    /// Reacts to a message, and writes the settings if the message changed them.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let mut task = self.react(message);
        self.drop_stale_question();
        // The files or an answer may have taken away the step the user is on, or a video may have come that the user has
        // to say something about: the Input step is where to look.
        let ctx = self.context();
        if !ctx.steps().contains(&self.step) || (ctx.osd_unknown && self.step > Step::Input) {
            task = Task::batch([task, self.go_to(Some(Step::Input))]);
        } else if self.step > Step::Reading
            && ctx.osd == OsdPlace::Picture
            && !wizard::problems(Step::Reading, &ctx).is_empty()
        {
            // Another video with the OSD in the picture: it has to be read too.
            task = Task::batch([task, self.go_to(Some(Step::Reading))]);
        }
        match self.save_when_changed() {
            Some(save) => Task::batch([task, save]),
            None => task,
        }
    }

    /// What each message does.
    #[allow(
        clippy::too_many_lines,
        reason = "one short arm for each message: a flat table is what lets the compiler check that all are handled"
    )]
    fn react(&mut self, message: Message) -> Task<Message> {
        match message {
            // moving between the steps
            Message::Next => self.go_to(self.context().next(self.step)),
            Message::Back => self.go_to(self.context().previous(self.step)),
            Message::GoTo(step) => self.go_to(Some(step)),

            // the environment
            Message::ToolsLocated(result) => self.tools_located(result),
            Message::EncodersDetected(list) => self.encoders_detected(list),
            Message::Dialog(answer) => {
                self.dialog = Dialog::Closed;
                self.react(*answer)
            }
            Message::ChooseFfmpegFolder => self.ask(|| {
                tasks::pick_folder(
                    "Choose the folder of ffmpeg and ffprobe",
                    Message::FfmpegFolderChosen,
                )
            }),
            Message::FfmpegFolderChosen(dir) => {
                dir.map_or_else(Task::none, |dir| self.ffmpeg_folder_chosen(dir))
            }
            Message::Theme(theme) => self.choose_theme(theme),
            Message::Data(message) => self.data_message(message),
            Message::Reading(message) => self.reading_message(message),
            Message::OpenSettings => self.open_settings(),
            Message::CloseSettings => self.close_settings(),
            Message::InstallFfmpeg => self.install_ffmpeg(),
            Message::Install(id, message) => self.install_message(id, message),
            Message::RemoveInstalledFfmpeg => self.remove_installed_ffmpeg(),
            Message::RecheckFfmpeg => self.recheck_ffmpeg(),
            Message::OpenSettingsFolder => self.open_settings_folder(),
            Message::OpenProjectPage => Self::open_project_page(),
            Message::SystemTheme(mode) => {
                self.system_mode = mode;
                Task::none()
            }
            Message::DismissNotice(index) => {
                if index < self.notices.len() {
                    self.notices.remove(index);
                }
                Task::none()
            }
            Message::CloseRequested => self.close_requested(),
            Message::CloseTimedOut => iced::exit(),
            Message::Ask(question) => self.ask_first(question),
            Message::Confirmed => self.confirmed(),
            Message::Declined => self.declined(),
            Message::EscapePressed => self.escape_pressed(),
            Message::EnterPressed => self.enter_pressed(),
            Message::SaveSettings => {
                self.settings_save_due();
                Task::none()
            }

            // the files
            Message::OsdIs(place) => self.set_osd_place(place),
            Message::Browse(kind) => self.browse(kind),
            Message::FileChosen(kind, path) => {
                path.map_or_else(Task::none, |path| self.open_file(kind, path))
            }
            Message::FileDropped(path) => self.open_dropped(path),
            Message::DropsSettled => self.drops_settled(),
            Message::Clear(kind) => self.clear_file(kind),
            Message::UseBundledFont(font) => self.use_bundled_font(font),
            Message::AddVideos => self.browse_more_videos(),
            Message::VideosChosen(paths) => self.open_videos(paths, Placing::Replace),
            Message::VideosAdded(paths) => self.open_videos(paths, Placing::Append),
            Message::RemoveVideo(index) => self.remove_video(index),
            Message::MoveVideoUp(index) => self.move_video_up(index),
            Message::VideosLoaded(placing, result) => self.videos_loaded(placing, result),
            Message::BrowseClipFile(kind, clip) => self.browse_clip_file(kind, clip),
            Message::ClipFileChosen(kind, clip, path) => {
                path.map_or_else(Task::none, |path| self.set_clip_file(kind, clip, path))
            }
            Message::ClearClipFile(kind, clip) => self.clear_clip_file(kind, clip),
            Message::OsdLoaded(load, result) => self.osd_loaded(load, result),
            Message::SrtLoaded(load, result) => self.srt_loaded(load, result),
            Message::FontLoaded(load, result) => self.font_loaded(load, result),
            Message::TelemetryReady(load, result) => self.telemetry_ready(load, result),
            Message::AddOsd => self.browse_more_osd(),
            Message::OsdAdded(path) => path.map_or_else(Task::none, |path| self.add_osd(path)),
            Message::RemoveOsdFile(index) => self.remove_osd(index),
            Message::MoveOsdFileUp(index) => self.move_osd_up(index),

            // what to draw and how
            Message::DrawOsd(on) => self.set_draw_osd(on),
            Message::DrawSrt(on) => self.set_draw_srt(on),
            Message::MakeSound(on) => {
                self.settings.make_sound = on;
                Task::none()
            }
            Message::Osd(edit) => self.edit_osd(edit),
            Message::Srt(edit) => self.edit_srt(edit),
            Message::Sync(edit) => self.edit_sync(edit),
            Message::Sound(edit) => self.edit_sound(edit),
            Message::Output(edit) => self.edit_output(edit),
            Message::BrowseOutput => self.browse_output(),
            Message::OutputChosen(path) => {
                if let Some(path) = path {
                    self.output_path = path.display().to_string();
                }
                Task::none()
            }

            // the preview picture
            Message::ShowOtherLayers(on) => self.set_show_other_layers(on),
            Message::PreviewTime(seconds) => self.set_preview_time(seconds),
            Message::PreviewTimeReleased => self.refresh_preview_if_open(),
            Message::PreviewReady(sequence, result) => self.preview_ready(sequence, result),
            Message::PreviewHover(point) => {
                self.preview.hover = Some(point);
                Task::none()
            }
            Message::PreviewExited => {
                self.preview.hover = None;
                Task::none()
            }
            Message::PreviewPressed => self.preview_pressed(),

            // the preview in motion
            Message::PlayAudio => self.play_audio(),
            Message::AudioRendered(id, result) => self.audio_rendered(id, result),
            Message::PlayPicture => self.play_picture(),
            Message::StopPlay => self.stop_play(),
            Message::PlayTick(play) => self.play_tick(play),
            Message::PlayFrame(stream, result) => self.play_frame(stream, result),
            Message::RestartPlayback { play, edit } => self.playback_restart_due(play, edit),

            // the queue
            Message::QueueAdd => self.queue_add(),
            Message::QueueAddFolder => self.ask(|| {
                tasks::pick_folder(
                    "Choose the folder with the videos",
                    Message::QueueFolderChosen,
                )
            }),
            Message::QueueFolderChosen(folder) => {
                folder.map_or_else(Task::none, |folder| self.queue_plan_folder(folder))
            }
            Message::QueueFolderPlanned(result) => {
                self.queue_folder_planned(result);
                Task::none()
            }
            Message::QueueRemove(index) => {
                self.queue_remove(index);
                Task::none()
            }
            Message::QueueClearFinished => {
                self.queue_clear_finished();
                Task::none()
            }
            Message::QueueStart => self.queue_start(),

            // the render
            Message::StartRender => self.start_render(),
            Message::Render(message) => self.render_message(message),
            Message::OpenOutputFolder => {
                self.open_output_folder();
                Task::none()
            }
            Message::ShowCommand(on) => self.set_show_command(on),
            Message::CopyCommand => iced::clipboard::write(self.command_lines.join("\n")),
        }
    }

    /// Opens a dialog of the system with the task that `open` makes, unless one is open already. The dialog is a window
    /// of its own and the window of the program stays alive under it, so without this a second click would open a
    /// second dialog. The answer closes it (see [`Message::Dialog`]).
    pub(super) fn ask(&mut self, open: impl FnOnce() -> Task<Message>) -> Task<Message> {
        if self.dialog.is_open() {
            return Task::none();
        }
        self.dialog = Dialog::Open;
        open()
    }

    /// Moves to a step, if the wizard allows it.
    fn go_to(&mut self, target: Option<Step>) -> Task<Message> {
        let Some(target) = target else {
            return Task::none();
        };
        if self.is_rendering() || !wizard::can_go_to(self.step, target, &self.context()) {
            return Task::none();
        }
        let leaving = target != self.step;
        self.step = target;
        if leaving && target == Step::Welcome {
            self.refresh_environment();
        }
        // What plays belongs to the step it was started in.
        let stopped = if leaving {
            self.play_error = None;
            self.stop_play()
        } else {
            Task::none()
        };
        // The picture is made again when there is none, or when this step draws other layers than the last one did.
        if target.has_preview()
            && (self.preview.handle.is_none() || self.preview.layers != self.layers_wanted())
        {
            return Task::batch([stopped, self.refresh_preview_if_open()]);
        }
        if leaving && target == Step::Reading {
            return Task::batch([stopped, self.open_reading()]);
        }
        if target == Step::Render {
            self.refresh_command_lines();
        }
        stopped
    }

    fn tools_located(&mut self, result: Result<Arc<Tools>, String>) -> Task<Message> {
        match result {
            Ok(tools) => {
                self.tools = ToolsState::Found(Arc::clone(&tools));
                // A failed install is no longer the news once FFmpeg has been found, by whatever means.
                if matches!(self.install, InstallState::Failed(_)) {
                    self.install = InstallState::Idle;
                }
                let mut tasks = vec![tasks::detect_encoders(tools)];
                // They need FFmpeg, so they wait for the first time it is found, which is not always at the start.
                if std::mem::replace(&mut self.startup, Startup::Done) == Startup::Pending {
                    tasks.extend(self.open_startup_files());
                }
                Task::batch(tasks)
            }
            Err(error) => {
                self.tools = ToolsState::Missing(error);
                // Offered once: the user can close it, and the welcome step says what is wrong.
                if !std::mem::replace(&mut self.settings_screen.offered, true) {
                    self.settings_screen.open = true;
                }
                Task::none()
            }
        }
    }

    /// Opens the video given on the command line and the font used last.
    fn open_startup_files(&mut self) -> Vec<Task<Message>> {
        let mut tasks = Vec::new();
        if let Some(path) = Self::path_from_arguments() {
            tasks.push(self.open_dropped(path));
        }
        // The font used last: one of the program's, or a file that is still there.
        if let Some(font) = self
            .settings
            .bundled_font
            .as_deref()
            .and_then(BundledFont::find)
        {
            tasks.push(self.use_bundled_font(font));
        } else if let Some(path) = self.settings.font_path.clone()
            && path.is_file()
        {
            tasks.push(self.open_file(FileKind::Font, path));
        }
        tasks
    }

    /// Keeps the encoder that was chosen if it works. Otherwise takes the first one that does.
    fn encoders_detected(&mut self, list: Arc<Vec<EncoderInfo>>) -> Task<Message> {
        let works = |name: &str| list.iter().any(|e| e.name == name && e.works);
        if !works(&self.settings.output.encoder)
            && let Some(first) = list.iter().find(|e| e.works)
        {
            self.settings.output.encoder.clone_from(&first.name);
        }
        self.encoders = Some(list);
        Task::none()
    }

    fn ffmpeg_folder_chosen(&mut self, dir: PathBuf) -> Task<Message> {
        self.settings.ffmpeg_dir = Some(dir.clone());
        self.tools = ToolsState::Searching;
        tasks::locate_tools(Some(dir))
    }

    fn choose_theme(&mut self, theme: ThemeChoice) -> Task<Message> {
        self.preferences.theme = theme;
        Task::none()
    }

    fn set_show_other_layers(&mut self, on: bool) -> Task<Message> {
        self.preferences.show_other_layers = on;
        self.refresh_preview_if_open()
    }

    fn set_show_command(&mut self, on: bool) -> Task<Message> {
        self.preferences.show_command = on;
        Task::none()
    }

    /// Writes what is remembered and closes the window. While a render or an install runs, it asks first: closing
    /// stops it.
    fn close_requested(&mut self) -> Task<Message> {
        self.flush_settings();
        if self.closing {
            // The user asked again while the window waits for the work to clean up: it does not wait.
            return iced::exit();
        }
        if self.work_is_running() {
            return self.ask_first(Confirmation::CloseWhileWorking);
        }
        iced::exit()
    }

    /// Stops the render or the install that is running, and closes the window when it has cleaned up after itself:
    /// closing at once would leave its files behind (the `.partial` video, the sound, the folder of the download) and
    /// FFmpeg or curl still running. The window waits at most [`CLOSE_WAIT_MS`], and not at all if asked to close
    /// again.
    fn close_when_work_stops(&mut self) -> Task<Message> {
        self.closing = true;
        self.cancel_play();
        self.cancel_render();
        self.cancel_reading();
        if let InstallState::Running(run) = &self.install {
            // The install stays running, so that its end is heard.
            run.cancel.cancel();
        }
        if self.work_is_running() {
            tasks::after(CLOSE_WAIT_MS, Message::CloseTimedOut)
        } else {
            iced::exit()
        }
    }

    /// Whether a render or an install is running: work that leaves files behind if the window closes before it ends.
    fn work_is_running(&self) -> bool {
        self.is_rendering() || self.is_installing() || self.reading.run.is_some()
    }

    /// Closes the window if it was asked to close and waits for nothing more.
    pub(super) fn close_if_closing(&mut self) -> Task<Message> {
        if self.closing && !self.work_is_running() {
            iced::exit()
        } else {
            Task::none()
        }
    }
}

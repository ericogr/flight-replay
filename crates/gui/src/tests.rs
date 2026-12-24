// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Headless tests of the wizard.
//!
//! They run the real `update` and `view` of the application: the messages that the views produce are found with
//! iced's simulator (no window and no desktop are needed), and the tasks that `update` returns are run to the end.
//! The tests that need FFmpeg skip themselves, with a message, when it is not installed.
//!
//! `FLIGHT_REPLAY_SNAPSHOTS=<folder>` saves a picture of every step the tests go through, to look at the layout.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use flight_replay_core::cancel::CancelToken;
use flight_replay_core::display;
use flight_replay_core::ffmpeg::install::{Build, Progress, Stage};
use flight_replay_core::ffmpeg::{DecodeOptions, FrameReader, Tools, probe};
use flight_replay_core::font::{BundledFont, CharacterSize};
use flight_replay_core::osd::Coverage;
use flight_replay_core::screen::PixelRect;
use flight_replay_core::srt::SrtField;
use flight_replay_core::synth::{
    AircraftKind, MOTOR_PRESETS, SoundSettings, Stopped, motor_preset_in_use,
};
use iced::Task;
use iced::futures::StreamExt;
use iced_runtime::Action;
use image::{Rgba, RgbaImage};
use tempfile::TempDir;

use crate::app::{FlightReplay, ToolsState};
use crate::message::{
    DataMessage, InstallMessage, Message, OsdEdit, OutputEdit, ReadingMessage, RenderFailure,
    RenderMessage, SoundEdit, SrtEdit, SyncEdit,
};
use crate::preferences::ThemeChoice;
use crate::reading::Choice;
use crate::sound_params::Param;
use crate::state::{
    Confirmation, FileKind, FontSource, InstallRun, InstallState, QueueStatus, RenderState,
    ScaleChoice,
};
use crate::tasks;
use crate::view;
use crate::view::input::NO_FONT_HINT;
use crate::view::sound::CUSTOM_SOUND_HINT;
use crate::wizard::{OsdPlace, PreviewLayers, Step};

/// The application, driven the way the user would.
struct Harness {
    app: FlightReplay,
    dir: TempDir,
}

impl Harness {
    /// A new application with its settings in a folder of its own, after the search for FFmpeg. `None` when FFmpeg
    /// is not installed.
    fn start() -> Option<Self> {
        if let Err(error) = Tools::locate(None) {
            eprintln!("skipping the GUI test: {error}");
            return None;
        }
        let dir = TempDir::new().expect("a temporary folder");
        let app = FlightReplay::new(Some(dir.path().join("settings.toml")));
        let mut harness = Self { app, dir };
        harness.run(tasks::locate_tools(None));
        assert!(
            matches!(harness.app.tools, ToolsState::Found(_)),
            "the tools are found"
        );
        Some(harness)
    }

    /// A new application whose search for FFmpeg found nothing: the state of a machine that has none. It needs no
    /// FFmpeg itself, so the tests of that state run everywhere.
    fn without_ffmpeg() -> Self {
        let dir = TempDir::new().expect("a temporary folder");
        let app = FlightReplay::new(Some(dir.path().join("settings.toml")));
        let mut harness = Self { app, dir };
        harness.send(Message::ToolsLocated(Err(
            "ffmpeg was not found: install FFmpeg, or set its folder in the settings".to_owned(),
        )));
        harness
    }

    /// Closes the application and starts it again, which reads the settings it saved.
    fn restart(&mut self) {
        self.app = FlightReplay::new(Some(self.dir.path().join("settings.toml")));
        self.run(tasks::locate_tools(None));
    }

    /// Runs a task to its end, feeding what it produces back into the application. Gives the number of pictures of
    /// a play that it handled on the way.
    fn run(&mut self, task: Task<Message>) -> usize {
        let mut pictures = 0;
        let mut pending = vec![task];
        while let Some(task) = pending.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            while let Some(action) = iced::futures::executor::block_on(stream.next()) {
                if let Action::Output(message) = action {
                    pictures += usize::from(matches!(message, Message::PlayFrame(..)));
                    pending.push(self.app.update(message));
                }
            }
        }
        pictures
    }

    /// Sends a message and runs what it starts. Gives the number of pictures of a play that it handled.
    fn send(&mut self, message: Message) -> usize {
        let task = self.app.update(message);
        self.run(task)
    }

    /// The window as a simulator sees it. It is taller than the real one, so that a step that scrolls is all in view:
    /// the simulator finds only what is in view.
    fn tall_window(&self) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1100.0, 3000.0),
            view::view(&self.app),
        )
    }

    /// The messages that clicking the widget with this text produces. Empty for a button that is switched off.
    fn clicks(&self, label: &str) -> Vec<Message> {
        let mut ui = self.tall_window();
        ui.click(label)
            .unwrap_or_else(|_| panic!("a widget with the text {label:?} on {:?}", self.app.step));
        ui.into_messages().collect()
    }

    /// Clicks the widget with this text, and runs what the click starts.
    fn click(&mut self, label: &str) {
        for message in self.clicks(label) {
            self.send(message);
        }
    }

    /// Whether some widget shows this text.
    fn shows(&self, text: &str) -> bool {
        self.tall_window().find(text).is_ok()
    }

    /// Saves a picture of the window when `FLIGHT_REPLAY_SNAPSHOTS` names a folder.
    fn snapshot(&self, name: &str) {
        let Some(folder) = std::env::var_os("FLIGHT_REPLAY_SNAPSHOTS") else {
            return;
        };
        let folder = PathBuf::from(folder);
        std::fs::create_dir_all(&folder).expect("the snapshot folder");
        for entry in std::fs::read_dir(&folder).expect("the snapshot folder") {
            let path = entry.expect("an entry").path();
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&format!("{name}-")))
            {
                std::fs::remove_file(path).expect("the old snapshot");
            }
        }
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1100.0, 820.0),
            view::view(&self.app),
        );
        let snapshot = ui.snapshot(&self.app.theme()).expect("a snapshot");
        snapshot
            .matches_image(folder.join(format!("{name}.png")))
            .expect("the snapshot is saved");
    }

    /// A path inside the temporary folder.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

/// A file of the fixtures folder of the repository.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// A font sheet for the tests: 512 glyphs of 24x36 pixels, each one different.
fn write_font(path: &Path) {
    let (width, height) = (24, 36);
    let mut sheet = RgbaImage::new(width, height * 512);
    for code in 0..512u32 {
        for y in 0..height {
            for x in 0..width {
                let border = x < 2 || y < 2 || x + 2 >= width || y + 2 >= height;
                let pixel = if border {
                    Rgba([255, 255, 255, 255])
                } else {
                    let bit = (code >> ((y / 4) % 9)) & 1;
                    Rgba([255, (bit * 255) as u8, (code % 256) as u8, 210])
                };
                sheet.put_pixel(x, code * height + y, pixel);
            }
        }
    }
    sheet.save(path).expect("the font file");
}

/// A harness at the sound step. That step is refused until a video and a font are loaded, so it drops them first.
fn at_the_sound_step() -> Option<Harness> {
    let mut app = Harness::start()?;
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::FileDropped(font));
    app.send(Message::GoTo(Step::Sound));
    assert_eq!(app.app.step, Step::Sound);
    Some(app)
}

#[test]
fn the_wizard_cannot_leave_the_input_step_without_a_video() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.click("Next");
    assert_eq!(app.app.step, Step::Input);
    app.snapshot("input-empty");

    assert!(app.shows("Open a video."), "the reason is on the screen");
    assert!(
        app.clicks("Next").is_empty(),
        "the Next button is switched off"
    );
    assert!(
        app.clicks("5  Motor sound").is_empty(),
        "so are the steps beyond"
    );
}

#[test]
fn the_colour_scheme_is_saved_with_the_settings() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.click("Settings");
    app.click("Light");
    assert_eq!(app.app.preferences.theme, ThemeChoice::Light);
    app.snapshot("settings-light");

    let saved = std::fs::read_to_string(app.path("settings.toml")).expect("the settings are saved");
    assert!(saved.contains("light"), "{saved}");
}

#[test]
fn dropping_a_video_loads_the_files_that_go_with_it() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    assert!(app.app.footage.is_some(), "the video is loaded");
    assert!(app.app.osd.is_some(), "the .osd next to it is loaded");
    assert!(app.app.srt.is_some(), "the .srt next to it is loaded");
    assert!(app.app.file_errors.is_empty(), "{:?}", app.app.file_errors);

    app.send(Message::FileDropped(app.path("notes.txt")));
    assert!(
        app.app.notices.iter().any(|n| n.contains("notes.txt")),
        "a file of another kind is refused with a notice"
    );

    app.send(Message::Clear(FileKind::Video));
    assert!(app.app.footage.is_none() && app.app.osd.is_none());
}

#[test]
fn every_step_is_walked_and_the_video_is_rendered() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);

    app.snapshot("1-welcome");
    app.click("Next");
    assert_eq!(app.app.step, Step::Input);

    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::FileDropped(font));
    assert!(app.app.font.is_some(), "the font is loaded");
    assert!(app.app.telemetry.is_some(), "the telemetry is decoded");
    app.snapshot("2-input");
    app.click("Next");
    assert_eq!(app.app.step, Step::Overlay);
    app.snapshot("3-osd");
    app.click("Next");
    assert_eq!(app.app.step, Step::Srt);
    app.snapshot("4-srt");
    app.click("Draw the SRT data on the video");
    assert!(app.app.settings.draw_srt, "the SRT data is switched on");
    app.snapshot("4-srt-on");
    app.click("Next");
    assert_eq!(app.app.step, Step::Sound);
    app.snapshot("5-sound");
    app.click("Next");
    assert_eq!(app.app.step, Step::Output);

    let output = app.path("out.mp4");
    app.send(Message::Output(OutputEdit::Path(
        output.display().to_string(),
    )));
    app.snapshot("6-output");
    app.click("Next");
    assert_eq!(app.app.step, Step::Render);
    app.snapshot("7-render");
    assert!(!app.shows("Close"), "nothing to close the program for yet");

    app.click("Start the render");
    let RenderState::Finished(result) = &app.app.render else {
        panic!("the render is over");
    };
    let outcome = result.as_ref().expect("the render succeeded");
    assert_eq!(outcome.output, output);
    app.snapshot("8-done");
    // Where Next would be, the render is over, so the program can be closed. The click is only looked at, not sent:
    // sending it would end the program that runs the test.
    assert!(
        matches!(app.clicks("Close").as_slice(), [Message::CloseRequested]),
        "Close closes the window"
    );

    let tools = Tools::locate(None).expect("the tools");
    let info = probe(&tools, &output).expect("the output is a video");
    let source = probe(&tools, &fixture("clip-3s.mp4")).expect("the clip");
    assert_eq!(
        (info.width, info.height),
        (source.width, source.height),
        "the size is kept"
    );
    assert!(info.audio_streams > 0, "the sound is in the output");

    // The picture has something drawn on it.
    let mut reader = FrameReader::open(
        &tools,
        &output,
        &DecodeOptions {
            start_s: 1.0,
            duration_s: Some(0.1),
            ..DecodeOptions::whole(info.width, info.height)
        },
    )
    .expect("the frames of the output");
    let mut frame = Vec::new();
    assert!(reader.read_frame(&mut frame).expect("a frame"));
    reader.cancel();
    let original = {
        let mut reader = FrameReader::open(
            &tools,
            &fixture("clip-3s.mp4"),
            &DecodeOptions {
                start_s: 1.0,
                duration_s: Some(0.1),
                ..DecodeOptions::whole(info.width, info.height)
            },
        )
        .expect("the frames of the clip");
        let mut original = Vec::new();
        assert!(reader.read_frame(&mut original).expect("a frame"));
        reader.cancel();
        original
    };
    let changed = frame
        .as_chunks::<4>()
        .0
        .iter()
        .zip(original.as_chunks::<4>().0)
        .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 40))
        .count();
    assert!(changed > 2_000, "the OSD is drawn: {changed} pixels differ");
}

#[test]
fn the_ffmpeg_command_is_shown_only_when_the_user_asks_for_it() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::FileDropped(font));
    let output = app.path("out.mp4");
    app.send(Message::Output(OutputEdit::Path(
        output.display().to_string(),
    )));
    app.send(Message::GoTo(Step::Render));
    assert_eq!(app.app.step, Step::Render);

    let option = "Show the FFmpeg command before rendering";
    assert!(app.shows(option), "the option is on the last step");
    assert!(!app.app.preferences.show_command, "it is off at first");
    let line = app
        .app
        .command_lines
        .first()
        .expect("the command is ready")
        .clone();
    assert!(!app.shows(&line), "so the command is not on the screen");
    assert!(!app.shows("Copy"), "nor the button to copy it");
    app.snapshot("7-render-command-hidden");

    app.click(option);
    assert!(app.app.preferences.show_command);
    assert!(app.shows(&line), "the command is on the screen");
    assert!(app.shows("Copy"), "with the button to copy it");
    app.snapshot("7-render-command-shown");
    let saved = std::fs::read_to_string(app.path("settings.toml")).expect("the settings are saved");
    assert!(saved.contains("show_command = true"), "{saved}");

    app.click(option);
    assert!(!app.app.preferences.show_command);
    assert!(!app.shows(&line), "the command is hidden again");
}

#[test]
fn a_motor_preset_changes_the_sound_and_every_value_can_still_be_changed() {
    let Some(mut app) = at_the_sound_step() else {
        return;
    };
    assert_eq!(motor_preset_in_use(&app.app.settings.sound), Some(0));
    assert!(
        app.shows(MOTOR_PRESETS[0].description),
        "the default is the one chosen"
    );

    app.send(Message::Sound(SoundEdit::SampleRate(44_100)));
    let slow = MOTOR_PRESETS
        .iter()
        .position(|p| p.name == "Large slow propeller")
        .expect("a preset of a large propeller");
    app.send(Message::Sound(SoundEdit::MotorPreset(slow)));
    let sound = &app.app.settings.sound;
    assert_eq!(motor_preset_in_use(sound), Some(slow));
    assert_eq!(sound, &{
        let mut expected = SoundSettings::default();
        expected.audio.sample_rate = 44_100;
        MOTOR_PRESETS[slow].apply(&mut expected);
        expected
    });
    assert_eq!(sound.audio.sample_rate, 44_100, "the format is kept");
    assert!(
        app.shows(MOTOR_PRESETS[slow].description),
        "the kind of motor is described"
    );
    app.snapshot("5-sound-preset");

    // A value changed by hand is accepted, and the preset is no longer the one in use.
    app.send(Message::Sound(SoundEdit::Param(Param::FMaxHz, 300.0)));
    assert!((app.app.settings.sound.motor.f_max_hz - 300.0).abs() < 1e-9);
    assert_eq!(motor_preset_in_use(&app.app.settings.sound), None);
    assert!(app.shows(CUSTOM_SOUND_HINT), "the screen says so");

    app.send(Message::Sound(SoundEdit::MotorPreset(0)));
    assert_eq!(motor_preset_in_use(&app.app.settings.sound), Some(0));
}

#[test]
fn choosing_a_drone_sets_what_belongs_to_a_drone_and_choosing_a_fixed_wing_brings_the_default_back()
{
    let Some(mut app) = at_the_sound_step() else {
        return;
    };
    assert_eq!(app.app.settings.sound.aircraft, AircraftKind::FixedWing);
    assert!(
        !app.shows("Several motors"),
        "a fixed wing has one motor, so there is nothing to set about several"
    );

    // what belongs to the recording is kept
    app.send(Message::Sound(SoundEdit::SampleRate(44_100)));
    app.send(Message::Sound(SoundEdit::Aircraft(
        AircraftKind::Multirotor,
    )));
    let sound = &app.app.settings.sound;
    let (first, _) = AircraftKind::Multirotor.presets().next().unwrap();
    assert_eq!(sound.aircraft, AircraftKind::Multirotor);
    assert_eq!(sound.rotors.count, 4);
    assert_eq!(sound.motor.stopped, Stopped::Spinning);
    assert_eq!(motor_preset_in_use(sound), Some(first));
    assert_eq!(sound.audio.sample_rate, 44_100, "the format is kept");
    assert!(
        app.shows(MOTOR_PRESETS[first].description),
        "the first sound of the drones is described"
    );
    assert!(app.shows("Several motors"), "the section about the motors");
    app.snapshot("5-sound-drone");
    let saved = std::fs::read_to_string(app.path("settings.toml")).expect("the settings are saved");
    assert!(saved.contains("aircraft = \"multirotor\""), "{saved}");

    // a value changed by hand is not thrown away by choosing the same kind again
    app.send(Message::Sound(SoundEdit::Param(Param::FMaxHz, 1500.0)));
    app.send(Message::Sound(SoundEdit::Aircraft(
        AircraftKind::Multirotor,
    )));
    assert!((app.app.settings.sound.motor.f_max_hz - 1500.0).abs() < 1e-9);
    assert_eq!(motor_preset_in_use(&app.app.settings.sound), None);

    // another sound of the drones, and a number of motors
    let (second, _) = AircraftKind::Multirotor.presets().nth(1).unwrap();
    app.send(Message::Sound(SoundEdit::MotorPreset(second)));
    assert_eq!(motor_preset_in_use(&app.app.settings.sound), Some(second));
    app.send(Message::Sound(SoundEdit::Param(Param::Rotors, 6.0)));
    assert_eq!(app.app.settings.sound.rotors.count, 6);
    assert_eq!(app.app.settings.sound.validate(), Ok(()));

    // back to a fixed wing: the default sound, with the format the user chose
    app.send(Message::Sound(SoundEdit::Aircraft(AircraftKind::FixedWing)));
    let mut expected = SoundSettings::default();
    expected.audio.sample_rate = 44_100;
    assert_eq!(app.app.settings.sound, expected);
    assert!(!app.shows("Several motors"));
}

/// A copy of the clip in the folder of the harness, with the files that go with it that `with` names (`osd`, `srt`).
fn clip_with(harness: &Harness, name: &str, with: &[&str]) -> PathBuf {
    let video = harness.path(&format!("{name}.mp4"));
    std::fs::copy(fixture("clip-3s.mp4"), &video).expect("the clip");
    for extension in with {
        std::fs::copy(
            fixture(&format!("clip-3s.{extension}")),
            harness.path(&format!("{name}.{extension}")),
        )
        .expect("a file that goes with the clip");
    }
    video
}

#[test]
fn a_video_with_only_an_srt_file_is_rendered_with_the_srt_data() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(clip_with(&app, "solo", &["srt"])));
    assert!(app.app.osd.is_none() && app.app.srt.is_some());
    assert!(
        app.app.settings.draw_osd && app.app.settings.make_sound,
        "what the user asked for is not changed by a missing file"
    );
    app.send(Message::OsdIs(OsdPlace::File));
    app.send(Message::GoTo(Step::Overlay));
    assert!(
        app.shows("There is no .osd file. Go back to the Input step to choose one, or go on: the video is then rendered without the OSD."),
        "the OSD step says what happens"
    );
    assert!(app.clicks("Draw the OSD on the video").is_empty());

    app.send(Message::GoTo(Step::Srt));
    app.click("Draw the SRT data on the video");
    assert!(app.app.settings.draw_srt);

    // The sound cannot be switched on, and the step says so without holding the user back.
    app.send(Message::GoTo(Step::Sound));
    assert!(app.clicks("Make the motor sound").is_empty());
    assert!(app.shows("There is no .osd file. The sound follows the telemetry stored in it."));
    assert!(app.shows(
        "The video will be rendered without the motor sound. You can go on to the next step."
    ));
    app.snapshot("9a-sound-no-osd");
    app.click("Next");
    assert_eq!(app.app.step, Step::Output);

    let output = app.path("solo-out.mp4");
    app.send(Message::Output(OutputEdit::Path(
        output.display().to_string(),
    )));
    app.click("Next");
    assert_eq!(app.app.step, Step::Render);
    assert!(app.shows("Adds: the SRT data"));
    assert!(app.shows("Left out: the OSD. There is no .osd file."));
    assert!(app.shows(
        "Left out: the motor sound. There is no .osd file: the sound follows the telemetry stored in it."
    ));
    app.snapshot("9b-render-no-osd");

    app.click("Start the render");
    let RenderState::Finished(result) = &app.app.render else {
        panic!("the render is over");
    };
    let outcome = result.as_ref().expect("the render succeeded");
    assert_eq!(outcome.output, output);
    assert!(outcome.audio_stats.is_none(), "no sound was made");
}

/// Two files of one flight in the folder of the harness: copies of the clip, with the files that `with` names.
fn two_files_of_a_flight(harness: &Harness, with: [&[&str]; 2]) -> [PathBuf; 2] {
    [
        clip_with(harness, "AvatarG0001", with[0]),
        clip_with(harness, "AvatarG0002", with[1]),
    ]
}

/// Drops the files together, as the system does when several are dragged at once: every drop arrives before the
/// program has had time to act on the first.
fn drop_together(harness: &mut Harness, files: &[PathBuf]) {
    let tasks: Vec<_> = files
        .iter()
        .map(|file| harness.app.update(Message::FileDropped(file.clone())))
        .collect();
    for task in tasks {
        harness.run(task);
    }
}

#[test]
fn videos_dropped_together_are_one_flight_with_the_files_of_each() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let [first, second] = two_files_of_a_flight(&app, [&["osd", "srt"], &["osd", "srt"]]);
    // Dropped out of order: the flight follows the names.
    drop_together(&mut app, &[second.clone(), first.clone()]);

    let paths: Vec<_> = app.app.clips.iter().map(|c| c.video.path.clone()).collect();
    assert_eq!(
        paths,
        [first, second],
        "one flight, in the order of the names"
    );
    assert!(app.app.file_errors.is_empty(), "{:?}", app.app.file_errors);

    let footage = app
        .app
        .footage
        .as_ref()
        .expect("the videos on one timeline");
    assert!(
        (footage.info().duration_s - 6.0).abs() < 0.1,
        "{}",
        footage.info().duration_s
    );
    assert!((footage.start_s(1) - 3.0).abs() < 0.1);

    let osd = app.app.osd.as_ref().expect("the recordings of both videos");
    assert_eq!(osd.paths.len(), 2);
    assert_eq!(osd.parts.len(), 2);
    let srt = app.app.srt.as_ref().expect("the subtitles of both videos");
    assert_eq!(srt.paths.len(), 2);
    assert!(
        srt.file.duration_s() > footage.start_s(1) + 2.5,
        "the subtitles of the second video follow those of the first: {}",
        srt.file.duration_s()
    );
    let timeline = app.app.timeline().expect("the recordings fit the videos");
    assert_eq!(timeline.scales().count(), 2, "a scale for each video");
    assert!(app.app.telemetry.is_some(), "the telemetry of both is read");

    // The screen lists them in order, each with its files.
    app.send(Message::GoTo(Step::Input));
    assert!(app.shows("AvatarG0001.mp4") && app.shows("AvatarG0002.mp4"));
    assert!(app.shows("AvatarG0001.osd") && app.shows("AvatarG0002.srt"));
    app.snapshot("10a-two-videos");

    // The output is named after the first video.
    assert!(
        app.app
            .output_path
            .ends_with("AvatarG0001_flight-replay.mp4"),
        "{}",
        app.app.output_path
    );
}

#[test]
fn a_video_dropped_by_itself_replaces_the_flight_as_it_always_did() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let [first, second] = two_files_of_a_flight(&app, [&["osd"], &["osd"]]);
    drop_together(&mut app, &[first, second.clone()]);
    assert_eq!(app.app.clips.len(), 2);

    app.send(Message::FileDropped(second.clone()));
    assert_eq!(
        app.app.clips.len(),
        1,
        "a video of its own is a flight of its own"
    );
    assert_eq!(app.app.clips[0].video.path, second);
}

#[test]
fn videos_are_added_taken_out_and_put_in_order() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let [first, second] = two_files_of_a_flight(&app, [&["osd"], &["osd"]]);
    app.send(Message::FileDropped(first.clone()));
    assert_eq!(app.app.clips.len(), 1);

    app.send(Message::VideosAdded(vec![second.clone()]));
    assert_eq!(app.app.clips.len(), 2);
    assert!(app.app.osd.is_some() && app.app.osd.as_ref().unwrap().parts.len() == 2);

    // The same video is not added twice.
    app.send(Message::VideosAdded(vec![second.clone()]));
    assert_eq!(app.app.clips.len(), 2);
    assert!(
        app.app
            .notices
            .iter()
            .any(|n| n.contains("in the flight already"))
    );

    app.send(Message::MoveVideoUp(1));
    assert_eq!(app.app.clips[0].video.path, second);
    assert!(
        app.app
            .output_path
            .ends_with("AvatarG0002_flight-replay.mp4"),
        "the output follows the first video"
    );

    app.send(Message::RemoveVideo(0));
    assert_eq!(app.app.clips.len(), 1);
    assert_eq!(app.app.clips[0].video.path, first);
    assert_eq!(app.app.osd.as_ref().unwrap().parts.len(), 1);
}

#[test]
fn videos_of_another_size_are_not_joined() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let tools = Tools::locate(None).expect("the tools");
    let big = app.path("big.mp4");
    let status = std::process::Command::new(tools.ffmpeg())
        .args(["-v", "error", "-y", "-i"])
        .arg(fixture("clip-3s.mp4"))
        .args(["-vf", "scale=640:360", "-t", "0.5"])
        .arg(&big)
        .status()
        .expect("FFmpeg ran");
    assert!(status.success(), "a smaller video was made");

    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::VideosAdded(vec![big]));
    assert_eq!(app.app.clips.len(), 1, "the flight is as it was");
    app.send(Message::GoTo(Step::Input));
    assert!(
        app.app
            .file_error(FileKind::Video)
            .is_some_and(|e| e.contains("1280x720") && e.contains("640x360")),
        "{:?}",
        app.app.file_errors
    );
    assert!(app.shows(
        "clip-3s.mp4 is 1280x720, but big.mp4 is 640x360: they do not belong to the same flight"
    ));
}

#[test]
fn a_video_without_an_srt_is_flagged_where_the_files_are_chosen_and_in_every_step() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(font));
    let [first, second] = two_files_of_a_flight(&app, [&["osd", "srt"], &["osd"]]);
    drop_together(&mut app, &[first, second]);
    app.app.settings.draw_srt = true;

    // The Input step names the video and says what is lost.
    app.send(Message::GoTo(Step::Input));
    assert!(app.shows(
        "There is no .srt file for AvatarG0002.mp4: the SRT data will be left out of the render. Choose the file here, or go on without it."
    ));
    assert!(app.shows("None found next to AvatarG0002.mp4."));
    assert!(
        app.app.srt.is_none(),
        "the subtitles are read when every video has them"
    );
    app.snapshot("10b-one-srt-missing");

    // The step of the SRT data says it too, and the switch cannot be turned on.
    app.send(Message::GoTo(Step::Srt));
    assert!(app.shows(
        "There is no .srt file for AvatarG0002.mp4. Go back to the Input step to choose one, or go on: the video is then rendered without the SRT data."
    ));
    assert!(!app.app.draw_srt_on());

    // The summary of the render leaves it out with the reason.
    app.send(Message::GoTo(Step::Render));
    assert!(app.shows("Left out: the SRT data. There is no .srt file for AvatarG0002.mp4."));
    assert!(
        app.app
            .build_plan()
            .is_ok_and(|plan| plan.srt_layer.is_none())
    );

    // Choosing the file puts it back.
    app.send(Message::GoTo(Step::Input));
    app.send(Message::ClipFileChosen(
        FileKind::Srt,
        1,
        Some(fixture("clip-3s.srt")),
    ));
    assert!(app.app.srt.is_some());
    assert!(app.app.draw_srt_on(), "the SRT data are drawn again");
}

#[test]
fn a_video_without_an_osd_leaves_out_the_osd_and_the_sound_and_says_which_video() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(font));
    let [first, second] = two_files_of_a_flight(&app, [&["osd", "srt"], &["srt"]]);
    drop_together(&mut app, &[first, second]);

    app.send(Message::GoTo(Step::Input));
    assert!(app.shows(
        "There is no .osd file for AvatarG0002.mp4: the OSD and the motor sound will be left out of the render. Choose the file here, or go on without it."
    ));
    assert!(
        app.app.osd.is_none(),
        "the recordings are read when every video has one"
    );
    assert!(app.app.srt.is_some(), "the subtitles are there for both");

    app.send(Message::GoTo(Step::Overlay));
    assert!(app.shows(
        "There is no .osd file for AvatarG0002.mp4. Go back to the Input step to choose one, or go on: the video is then rendered without the OSD."
    ));
    assert!(app.clicks("Draw the OSD on the video").is_empty());

    app.send(Message::GoTo(Step::Sound));
    assert!(app.shows(
        "There is no .osd file for AvatarG0002.mp4: the sound follows the telemetry stored in it."
    ));
    assert!(app.clicks("Make the motor sound").is_empty());
    assert!(!app.app.sound_on());

    app.send(Message::GoTo(Step::Render));
    assert!(app.shows("Left out: the OSD. There is no .osd file for AvatarG0002.mp4."));
    assert!(app.shows(
        "Left out: the motor sound. There is no .osd file for AvatarG0002.mp4: the sound follows the telemetry stored in it."
    ));
}

/// What a task answers, without handing it to the application: what the answers would start is not run.
fn answers(task: Task<Message>) -> Vec<Message> {
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let mut messages = Vec::new();
    while let Some(action) = iced::futures::executor::block_on(stream.next()) {
        if let Action::Output(message) = action {
            messages.push(message);
        }
    }
    messages
}

#[test]
fn a_file_that_cannot_be_read_takes_the_place_of_the_one_before() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = clip_with(&app, "flight", &["osd", "srt"]);
    app.send(Message::FileDropped(video));
    assert!(app.app.osd.is_some() && app.app.srt.is_some());

    let broken_osd = app.path("broken.osd");
    let broken_srt = app.path("broken.srt");
    std::fs::write(&broken_osd, b"not an osd file").expect("a file");
    std::fs::write(&broken_srt, b"not\nsubtitles").expect("a file");
    app.send(Message::FileChosen(FileKind::Osd, Some(broken_osd)));
    app.send(Message::FileChosen(FileKind::Srt, Some(broken_srt)));

    // The files that were read before are not the ones chosen now: drawing them would draw another flight.
    assert!(app.app.file_error(FileKind::Osd).is_some());
    assert!(app.app.file_error(FileKind::Srt).is_some());
    assert!(app.app.osd.is_none(), "the old .osd is not kept");
    assert!(app.app.telemetry.is_none());
    assert!(app.app.srt.is_none(), "the old .srt is not kept");
}

#[test]
fn an_srt_file_with_no_readable_line_is_flagged_on_the_input_step() {
    const UNREADABLE_SRT: &str =
        "This SRT file has no line Flight Replay can read, so no SRT data will be drawn from it.";
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = clip_with(&app, "flight", &["srt"]);
    app.send(Message::FileDropped(video));
    app.send(Message::GoTo(Step::Input));
    assert!(app.app.srt.as_ref().is_some_and(|srt| srt.file.has_data()));
    assert!(!app.shows(UNREADABLE_SRT));

    // A file with timed subtitles of text the goggles do not write: it loads, but there is nothing to draw.
    let unreadable = app.path("unreadable.srt");
    std::fs::write(&unreadable, "1\n00:00:00,000 --> 00:00:00,150\nHello\n").expect("a file");
    app.send(Message::FileChosen(FileKind::Srt, Some(unreadable)));
    assert!(app.app.srt.as_ref().is_some_and(|srt| !srt.file.has_data()));
    app.snapshot("11-srt-unreadable");
    assert!(app.shows(UNREADABLE_SRT));
}

#[test]
fn a_field_the_srt_file_does_not_hold_cannot_be_ticked() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = clip_with(&app, "flight", &["srt"]);
    app.send(Message::FileDropped(video));
    app.send(Message::OsdIs(OsdPlace::File));
    app.send(Message::GoTo(Step::Srt));
    // The plain format has the distance and no temperature.
    assert!(app.shows("Distance"));
    assert!(app.shows("VTX temperature (not in this SRT file)"));
    assert!(!app.shows("Distance (not in this SRT file)"));

    // The diagnostic format is the other way round, and the choice made before is kept.
    app.send(Message::Srt(SrtEdit::Field(SrtField::Distance, true)));
    app.send(Message::FileChosen(
        FileKind::Srt,
        Some(fixture("clip-3s-diagnostic.srt")),
    ));
    assert!(app.shows("Distance (not in this SRT file)"));
    assert!(app.shows("VTX temperature"));
    assert!(!app.shows("VTX temperature (not in this SRT file)"));
    assert!(app.app.settings.srt.show_distance, "the choice is kept");
    app.snapshot("4b-srt-diagnostic-fields");
}

#[test]
fn the_telemetry_of_a_file_that_was_taken_out_is_not_awaited() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = clip_with(&app, "flight", &["srt"]);
    app.send(Message::FileDropped(video));
    // The .osd is read, but the reading of its telemetry is never run: it is still going when the file is taken out.
    let osd = app.path("chosen.osd");
    std::fs::copy(fixture("clip-3s.osd"), &osd).expect("a copy");
    for answer in answers(
        app.app
            .update(Message::FileChosen(FileKind::Osd, Some(osd))),
    ) {
        let _not_run = app.app.update(answer);
    }
    assert!(app.app.busy.telemetry);

    app.send(Message::Clear(FileKind::Osd));
    assert!(!app.app.busy.telemetry, "nothing is being read any more");
}

#[test]
fn a_video_with_no_files_is_flagged_too() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(clip_with(&app, "bare", &[])));
    app.send(Message::OsdIs(OsdPlace::File));
    app.app.settings.draw_srt = true;
    app.send(Message::GoTo(Step::Input));
    assert!(app.shows(
        "There is no .osd file for bare.mp4: the OSD and the motor sound will be left out of the render. Choose the file here, or go on without it."
    ));
    assert!(app.shows(
        "There is no .srt file for bare.mp4: the SRT data will be left out of the render. Choose the file here, or go on without it."
    ));
}

#[test]
fn a_flight_of_two_videos_is_rendered_as_one_video() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(font));
    let [first, second] = two_files_of_a_flight(&app, [&["osd", "srt"], &["osd", "srt"]]);
    drop_together(&mut app, &[first, second]);
    app.app.settings.draw_srt = true;
    app.send(Message::GoTo(Step::Render));
    let total = app.app.footage.as_ref().unwrap().info().duration_s;
    assert!(app.shows(&format!(
        "Videos: AvatarG0001.mp4, AvatarG0002.mp4 ({}), joined into one",
        display::clock_tenths(total)
    )));
    assert!(app.shows("Adds: the OSD, the SRT data, the motor sound"));
    let output = app.path("flight.mp4");
    app.send(Message::Output(OutputEdit::Path(
        output.display().to_string(),
    )));
    app.snapshot("10c-render-two-videos");

    app.click("Start the render");
    let RenderState::Finished(result) = &app.app.render else {
        panic!("the render is over");
    };
    let outcome = result.as_ref().expect("the render succeeded");
    assert_eq!(outcome.output, output);
    let check = outcome.check.as_ref().expect("the output was checked");
    assert_eq!(check.frames, 360, "the frames of both videos");

    let tools = Tools::locate(None).expect("the tools");
    let info = probe(&tools, &output).expect("the output is a video");
    assert!((info.duration_s - 6.0).abs() < 0.1, "{}", info.duration_s);
    assert!(info.audio_streams > 0);
    assert!((info.audio_duration_s.unwrap() - info.duration_s).abs() < 0.1);

    // The flight can be queued too, and is named after its videos.
    app.send(Message::QueueAdd);
    assert_eq!(app.app.queue.items[0].title, "AvatarG0001.mp4 and 1 more");
}

#[test]
fn the_picture_and_the_playing_of_the_second_video_come_from_the_second_file() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    app.send(Message::FileDropped(font));
    let [first, second] = two_files_of_a_flight(&app, [&["osd", "srt"], &["osd", "srt"]]);
    drop_together(&mut app, &[first, second]);
    app.send(Message::GoTo(Step::Overlay));

    // At the start of the second video the picture is the first of that file, with the first screen of its recording.
    app.send(Message::PreviewTime(3.5));
    app.send(Message::PreviewTimeReleased);
    assert!(
        app.app.preview.error.is_none(),
        "{:?}",
        app.app.preview.error
    );
    assert!(
        app.app.preview.handle.is_some(),
        "a picture of the second video"
    );

    // A play that starts before the join goes through it and ends by itself.
    app.send(Message::PreviewTime(2.5));
    // How many pictures arrive depends on the speed of the machine, so they are not counted (see the test of a play
    // that ends by itself). Opening the second video and ending well is what shows the join was gone through.
    app.send(Message::PlayPicture);
    assert!(!app.app.is_playing());
    assert!(app.app.play_error.is_none() && app.app.preview.error.is_none());
}

#[test]
fn a_firmware_without_telemetry_gets_the_osd_and_no_sound() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    let video = clip_with(&app, "btfl", &["srt"]);
    let mut osd = std::fs::read(fixture("clip-3s.osd")).expect("the OSD of the clip");
    osd[..4].copy_from_slice(b"BTFL");
    std::fs::write(app.path("btfl.osd"), osd).expect("a Betaflight OSD");

    app.send(Message::FileDropped(video));
    app.send(Message::FileDropped(font));
    assert!(
        app.app.telemetry.is_some(),
        "the telemetry is read all the same"
    );
    assert!(
        app.app.draw_osd_on(),
        "the OSD can be drawn for any firmware"
    );
    assert!(!app.app.sound_on());

    app.send(Message::GoTo(Step::Sound));
    assert!(app.clicks("Make the motor sound").is_empty());
    let reason = flight_replay_core::telemetry::Profile::Betaflight.explanation();
    assert!(app.shows(reason), "the step says why there is no sound");
    app.click("Next");
    assert_eq!(app.app.step, Step::Output, "and the user goes on");

    let plan = app.app.build_plan().expect("a plan without the sound");
    assert!(plan.osd_layer.is_some() && plan.sound.is_none());
}

#[test]
fn an_osd_without_the_throttle_says_what_to_turn_on_and_goes_on_without_the_sound() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let font = app.path("font.png");
    write_font(&font);
    // A column that the recording does not have stands for an OSD that does not show the throttle.
    app.app.settings.sound.columns.throttle = "osd_not_shown".into();
    app.send(Message::FileDropped(clip_with(
        &app,
        "nothrottle",
        &["osd", "srt"],
    )));
    app.send(Message::FileDropped(font));

    let error = match &app.app.telemetry.as_ref().expect("the telemetry").signals {
        Err(error) => error.clone(),
        Ok(_) => panic!("the sound cannot follow a throttle that is not there"),
    };
    assert!(error.contains("\"Throttle Position\""), "{error}");
    assert!(!app.app.sound_on());

    app.send(Message::GoTo(Step::Sound));
    assert!(app.shows(&error), "the step tells what to turn on");
    assert!(app.clicks("Make the motor sound").is_empty());
    app.snapshot("9c-sound-no-throttle");
    app.click("Next");
    assert_eq!(app.app.step, Step::Output);

    let plan = app.app.build_plan().expect("a plan without the sound");
    assert!(plan.osd_layer.is_some() && plan.sound.is_none());
    assert!(
        app.app.settings.make_sound,
        "the choice is kept for the next video"
    );
}

#[test]
fn the_sound_turns_on_again_with_a_video_that_has_an_osd() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(clip_with(&app, "solo", &[])));
    assert!(!app.app.sound_on(), "no .osd, no sound");
    app.send(Message::FileDropped(clip_with(
        &app,
        "full",
        &["osd", "srt"],
    )));
    assert!(
        app.app.sound_on(),
        "the choice was kept, and the files allow it now"
    );
    app.send(Message::GoTo(Step::Sound));
    app.click("Make the motor sound");
    assert!(
        !app.app.settings.make_sound,
        "and the user can still turn it off"
    );
    assert!(!app.app.sound_on());
}

/// The clip played twice, as one video of about six seconds, in the folder of the harness.
fn joined_video(harness: &Harness) -> PathBuf {
    let tools = Tools::locate(None).expect("the tools");
    let clip = std::fs::canonicalize(fixture("clip-3s.mp4")).expect("the clip");
    let list = harness.path("list.txt");
    std::fs::write(&list, format!("file '{0}'\nfile '{0}'\n", clip.display())).expect("the list");
    let output = harness.path("joined.mp4");
    let status = std::process::Command::new(tools.ffmpeg())
        .args(["-v", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy"])
        .arg(&output)
        .status()
        .expect("FFmpeg runs");
    assert!(status.success(), "FFmpeg joined the clip");
    output
}

#[test]
fn a_video_made_of_two_recordings_takes_two_osd_files() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = joined_video(&app);
    let first = app.path("first.osd");
    let second = app.path("second.osd");
    std::fs::copy(fixture("clip-3s.osd"), &first).expect("a copy");
    std::fs::copy(fixture("clip-3s.osd"), &second).expect("a copy");

    app.send(Message::FileDropped(video));
    assert!(
        app.app.osd.is_none(),
        "there is no .osd next to the joined video"
    );
    app.send(Message::FileChosen(FileKind::Osd, Some(first.clone())));
    assert_eq!(app.app.osd.as_ref().expect("the first .osd").paths.len(), 1);

    app.send(Message::Next);
    app.send(Message::OsdAdded(Some(second.clone())));
    let joined = app.app.osd.as_ref().expect("the joined .osd");
    assert_eq!(joined.paths, [first.clone(), second.clone()]);
    let single = flight_replay_core::osd::OsdFile::open(&first).expect("the first .osd");
    assert!(
        (joined.file.duration_s() - 2.0 * single.duration_s()).abs() < 0.002,
        "the durations add up"
    );
    let video_s = app
        .app
        .footage
        .as_ref()
        .expect("the video")
        .info()
        .duration_s;
    assert_eq!(Coverage::new(&joined.parts, video_s).warning(), None);
    app.snapshot("2-input-two-osd");

    app.send(Message::OsdAdded(Some(second.clone())));
    assert!(
        app.app.notices.iter().any(|n| n.contains("already")),
        "the same file is not added twice"
    );

    app.send(Message::MoveOsdFileUp(1));
    assert_eq!(
        app.app.osd.as_ref().expect("the .osd").paths,
        [second, first.clone()]
    );
    app.send(Message::RemoveOsdFile(0));
    assert_eq!(app.app.osd.as_ref().expect("the .osd").paths, [first]);
}

#[test]
fn the_screen_says_when_the_osd_files_do_not_cover_the_video() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    // The clip is three seconds long, and two files of three seconds are six.
    let second = app.path("second.osd");
    std::fs::copy(fixture("clip-3s.osd"), &second).expect("a copy");
    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::Next);
    app.send(Message::OsdAdded(Some(second)));

    let osd = app.app.osd.as_ref().expect("the joined .osd");
    let video_s = app
        .app
        .footage
        .as_ref()
        .expect("the video")
        .info()
        .duration_s;
    let warning = Coverage::new(&osd.parts, video_s)
        .warning()
        .expect("the files run past the video");
    assert!(
        app.shows(&warning),
        "the warning is on the screen: {warning}"
    );
    app.snapshot("2-input-too-many-osd");
}

#[test]
fn a_queue_renders_the_videos_of_a_folder_one_after_the_other() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let folder = app.path("flights");
    std::fs::create_dir(&folder).expect("the folder");
    for name in ["a", "b"] {
        for extension in ["mp4", "osd", "srt"] {
            std::fs::copy(
                fixture(&format!("clip-3s.{extension}")),
                folder.join(format!("{name}.{extension}")),
            )
            .expect("a copy");
        }
    }
    // A video without its .osd cannot be rendered with the OSD and the sound.
    std::fs::copy(fixture("clip-3s.mp4"), folder.join("c.mp4")).expect("a copy");
    let font = app.path("font.png");
    write_font(&font);

    app.send(Message::FileDropped(folder.join("a.mp4")));
    app.send(Message::FileDropped(font));
    app.send(Message::GoTo(Step::Render));
    assert_eq!(app.app.step, Step::Render);
    assert!(!app.shows("Start the queue"), "there is nothing to start");

    app.click("Add this video to the queue");
    assert_eq!(app.app.queue.items.len(), 1);
    app.send(Message::QueueFolderChosen(Some(folder.clone())));
    assert_eq!(
        app.app
            .queue
            .items
            .iter()
            .map(|i| i.title.as_str())
            .collect::<Vec<_>>(),
        ["a.mp4", "b.mp4"],
        "a is in the queue already, and c has no .osd"
    );
    let left_out: Vec<_> = app
        .app
        .notices
        .iter()
        .filter(|n| n.starts_with("Left out"))
        .collect();
    assert_eq!(left_out.len(), 2, "{left_out:?}");
    assert!(
        left_out
            .iter()
            .any(|n| n.contains("a.mp4") && n.contains("already planned"))
    );
    assert!(
        left_out
            .iter()
            .any(|n| n.contains("c.mp4") && n.contains(".osd"))
    );
    app.snapshot("7-queue");

    app.click("Start the queue");
    assert!(!app.app.queue.running, "the queue is over");
    for item in &app.app.queue.items {
        assert!(
            matches!(item.status, QueueStatus::Done(_)),
            "{}: {:?}",
            item.title,
            item.status
        );
    }
    for name in ["a_flight-replay.mp4", "b_flight-replay.mp4"] {
        assert!(folder.join(name).is_file(), "{name} was rendered");
    }
    app.snapshot("8-queue-done");

    app.click("Clear the finished");
    assert!(app.app.queue.items.is_empty());
}

#[test]
fn a_font_that_was_still_being_read_does_not_come_back_after_it_was_taken_out_or_replaced() {
    let mut app = Harness::without_ffmpeg();
    let inav = BundledFont::find("inav-default").expect("the INAV font");
    let betaflight = BundledFont::find("betaflight-material").expect("the Betaflight font");

    // The font is still being read when the user takes it out: what the read gives is too late.
    let late = answers(app.app.update(Message::UseBundledFont(inav)));
    app.send(Message::Clear(FileKind::Font));
    assert!(!app.app.busy.font, "nothing is being read any more");
    for answer in late {
        app.send(answer);
    }
    assert!(
        app.app.font.is_none(),
        "the font that was taken out stays out"
    );
    assert_eq!(app.app.settings.bundled_font, None);

    // Two fonts chosen one after the other: the one chosen last stays, whichever is read first.
    let late = answers(app.app.update(Message::UseBundledFont(inav)));
    app.send(Message::UseBundledFont(betaflight));
    for answer in late {
        app.send(answer);
    }
    assert_eq!(
        app.app.settings.bundled_font.as_deref(),
        Some("betaflight-material")
    );
}

#[test]
fn a_font_of_the_program_is_chosen_from_the_list_and_remembered() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(clip_with(
        &app,
        "flight",
        &["osd", "srt"],
    )));
    assert!(app.app.font.is_none());
    assert!(!app.app.draw_osd_on(), "the OSD needs a font");

    let inav = BundledFont::find("inav-default").expect("the INAV font");
    app.send(Message::UseBundledFont(inav));
    let font = app.app.font.as_ref().expect("the font is loaded");
    assert!(
        matches!(font.source, FontSource::Bundled(b) if b.id == "inav-default"),
        "{:?}",
        font.source
    );
    assert!(app.app.file_errors.is_empty(), "{:?}", app.app.file_errors);
    assert_eq!(
        app.app.settings.bundled_font.as_deref(),
        Some("inav-default")
    );
    assert_eq!(app.app.settings.font_path, None);
    assert!(app.app.draw_osd_on(), "the OSD can be drawn with it");

    // The clip is 720p, so the plan takes the sheet drawn for 720p.
    let plan = app.app.build_plan().expect("a plan");
    let layer = plan.osd_layer.expect("the OSD is drawn");
    assert_eq!(layer.font.layout().size, CharacterSize::Small);
    assert_eq!(layer.font.layout().glyph_count(), 512);

    // A file of the user takes its place, and only one of the two is remembered.
    let file = app.path("font.png");
    write_font(&file);
    app.send(Message::FileDropped(file.clone()));
    let font = app.app.font.as_ref().expect("the font is loaded");
    assert!(matches!(&font.source, FontSource::File(path) if path == &file));
    assert_eq!(app.app.settings.font_path, Some(file));
    assert_eq!(app.app.settings.bundled_font, None);

    // And so does a font of the program, over the file.
    let betaflight = BundledFont::find("betaflight-material").expect("the Betaflight font");
    app.send(Message::UseBundledFont(betaflight));
    assert_eq!(
        app.app.settings.bundled_font.as_deref(),
        Some("betaflight-material")
    );
    assert_eq!(app.app.settings.font_path, None);

    // It is read again when the program starts.
    app.send(Message::GoTo(Step::Input));
    app.restart();
    let font = app.app.font.as_ref().expect("the font comes back");
    assert!(
        matches!(font.source, FontSource::Bundled(b) if b.id == "betaflight-material"),
        "{:?}",
        font.source
    );

    app.send(Message::Clear(FileKind::Font));
    assert!(app.app.font.is_none());
    assert_eq!(app.app.settings.bundled_font, None);
    assert_eq!(app.app.settings.font_path, None);
}

#[test]
fn the_font_step_describes_the_font_and_flags_one_for_another_firmware() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.click("Next");
    assert_eq!(app.app.step, Step::Input);
    app.send(Message::FileDropped(clip_with(
        &app,
        "flight",
        &["osd", "srt"],
    )));
    assert!(app.shows("OSD font"));
    assert!(
        app.shows(NO_FONT_HINT),
        "the step offers the fonts of the program before a font is chosen"
    );

    let inav = BundledFont::find("inav-default").expect("the INAV font");
    app.send(Message::UseBundledFont(inav));
    assert!(app.shows("Cells 720p (24x36) and 1080p (36x54), standard, 512 glyphs"));
    assert!(app.shows(inav.credit), "the credit is on the screen");
    let mismatch =
        "This font is for Betaflight, and the .osd file is from INAV: the symbols would not match.";
    assert!(!app.shows(mismatch), "the clip is from INAV");
    app.snapshot("2-input-bundled-font");

    // The preview draws the OSD with it.
    app.send(Message::GoTo(Step::Overlay));
    assert_eq!(app.app.step, Step::Overlay);
    assert!(
        app.app.preview.handle.is_some() && app.app.preview.error.is_none(),
        "the picture is made: {:?}",
        app.app.preview.error
    );
    app.snapshot("3-osd-bundled-font");
    app.send(Message::GoTo(Step::Input));
    assert_eq!(app.app.step, Step::Input);

    let betaflight = BundledFont::find("betaflight-material").expect("the Betaflight font");
    app.send(Message::UseBundledFont(betaflight));
    assert!(app.shows(betaflight.credit));
    assert!(app.shows(mismatch), "the clip is not from Betaflight");
    app.snapshot("2-input-font-mismatch");

    // The fonts of the program are not a way to pass a wrong sheet silently: the user can still go on.
    assert!(!app.clicks("Next").is_empty());
}

#[test]
fn the_button_opens_the_folder_the_video_was_written_in() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::FileDropped(clip_with(&app, "solo", &["srt"])));
    assert_eq!(app.app.output_folder(), None, "nothing has been rendered");

    app.send(Message::OsdIs(OsdPlace::File));
    app.send(Message::GoTo(Step::Srt));
    app.click("Draw the SRT data on the video");
    // A folder inside a folder: the parent of the right folder is a different place.
    let folder = app.path("renders").join("deep");
    std::fs::create_dir_all(&folder).expect("the output folder");
    let output = folder.join("solo-out.mp4");
    app.send(Message::Output(OutputEdit::Path(
        output.display().to_string(),
    )));
    app.send(Message::GoTo(Step::Render));
    app.click("Start the render");
    assert!(output.is_file(), "the video was written");

    assert_eq!(app.app.output_folder(), Some(folder));
}

/// The application with the clip open, the INAV font, and the SRT data switched on, so that both layers can be drawn.
fn with_both_layers() -> Option<Harness> {
    let mut app = Harness::start()?;
    app.send(Message::FileDropped(fixture("clip-3s.mp4")));
    app.send(Message::UseBundledFont(
        BundledFont::find("inav-default").expect("the INAV font"),
    ));
    app.send(Message::DrawSrt(true));
    assert!(app.app.draw_osd_on() && app.app.draw_srt_on());
    Some(app)
}

#[test]
fn the_previews_show_every_layer_until_the_user_asks_for_only_the_layer_of_the_step() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    let both = PreviewLayers {
        osd: true,
        srt: true,
        grid: false,
    };
    for step in [Step::Overlay, Step::Srt, Step::Sound] {
        app.send(Message::GoTo(step));
        assert_eq!(app.app.preview.layers, both, "{step:?}");
    }

    // The option names what it adds in each step. Switched off, each step keeps its own layer.
    app.send(Message::GoTo(Step::Overlay));
    app.click("Also show the SRT data in the preview");
    assert!(!app.app.preferences.show_other_layers);
    assert_eq!(app.app.preview.layers, PreviewLayers { srt: false, ..both });
    let saved = std::fs::read_to_string(app.path("settings.toml")).expect("the settings are saved");
    assert!(saved.contains("show_other_layers = false"), "{saved}");

    app.send(Message::GoTo(Step::Srt));
    assert!(app.shows("Also show the OSD in the preview"));
    assert_eq!(
        app.app.preview.layers,
        PreviewLayers { osd: false, ..both },
        "the picture is made again for the step"
    );

    app.send(Message::GoTo(Step::Sound));
    assert!(app.shows("Also show the SRT and OSD data in the preview"));
    assert_eq!(
        app.app.preview.layers,
        PreviewLayers::default(),
        "the step of the sound has no layer of its own"
    );

    app.click("Also show the SRT and OSD data in the preview");
    assert_eq!(app.app.preview.layers, both);
}

#[test]
fn the_choice_of_the_layers_is_remembered() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    assert!(app.app.preferences.show_other_layers, "on at first");
    app.send(Message::ShowOtherLayers(false));
    app.restart();
    assert!(!app.app.preferences.show_other_layers);
}

#[test]
fn the_grid_of_the_masks_is_only_on_the_picture_of_the_osd_step() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    app.send(Message::GoTo(Step::Overlay));
    app.send(Message::Osd(OsdEdit::MaskMode(true)));
    assert!(app.app.preview.layers.grid, "the OSD step shows it");
    for step in [Step::Srt, Step::Sound] {
        app.send(Message::GoTo(step));
        assert!(!app.app.preview.layers.grid, "{step:?}");
    }
    app.send(Message::GoTo(Step::Overlay));
    assert!(app.app.preview.layers.grid, "and shows it again");
}

#[test]
fn a_preview_that_plays_ends_by_itself_and_goes_back_to_where_it_started() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    app.send(Message::GoTo(Step::Overlay));
    // Half a second is left of the clip, which is all that plays.
    app.app.preview.time_s = 2.5;
    // A frame that comes more than one frame late is skipped on purpose (see `playback::should_skip`), and the clock
    // starts when the play is asked for, not when FFmpeg is running. On a loaded runner every frame of half a second
    // can be late, so no number of pictures can be asked for (one was, and it failed with none). What must hold is
    // that the stream ended well and the picture went back.
    app.send(Message::PlayPicture);
    assert!(!app.app.is_playing(), "it ended");
    assert_eq!(app.app.preview.time_s, 2.5, "back where it started");
    assert!(app.app.preview.handle.is_some());
    assert_eq!(app.app.preview.error, None);
    assert_eq!(app.app.play_error, None);
}

#[test]
fn there_is_nothing_to_play_at_the_end_of_the_video() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    app.send(Message::GoTo(Step::Overlay));
    app.app.preview.time_s = 2.95;
    app.send(Message::PlayPicture);
    assert!(!app.app.is_playing());
    assert_eq!(
        app.app.play_error.as_deref(),
        Some("There is no video left to play from here.")
    );
    assert!(app.shows("There is no video left to play from here."));
}

#[test]
fn leaving_the_step_stops_what_plays() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    app.send(Message::GoTo(Step::Overlay));
    // The play starts with the message; its task is not run, so it is still going when the user moves on.
    let _task = app.app.update(Message::PlayPicture);
    assert!(app.app.is_playing());
    app.send(Message::GoTo(Step::Srt));
    assert!(!app.app.is_playing(), "the play stopped with the step");
    assert_eq!(
        app.app.preview.time_s, 0.0,
        "the picture is back at its time"
    );
}

#[test]
fn a_sound_that_is_ready_after_the_user_left_its_step_is_not_played() {
    let Some(mut app) = with_both_layers() else {
        return;
    };
    app.send(Message::GoTo(Step::Overlay));
    // The step of the OSD has no sound to play, and nothing here needs an audio device.
    app.send(Message::AudioRendered(1, Ok(Arc::new(vec![0i16; 4800]))));
    assert!(!app.app.is_playing());
    assert_eq!(app.app.play_error, None);
}

#[test]
fn a_sound_asked_for_before_the_user_left_and_came_back_is_not_played() {
    let Some(mut app) = at_the_sound_step() else {
        return;
    };
    assert!(app.app.signals().is_some(), "the clip has the telemetry");
    let made = answers(app.app.update(Message::PlayAudio));
    assert!(app.app.busy.audio);
    app.send(Message::GoTo(Step::Overlay));
    app.send(Message::GoTo(Step::Sound));
    // The sound that was asked for comes now. Nothing here needs an audio device: it is not played. What the answer
    // starts is not run, so that a play it started would still be going.
    for message in made {
        let _not_run = app.app.update(message);
    }
    assert!(!app.app.busy.audio);
    assert!(!app.app.is_playing());
    assert_eq!(app.app.play_error, None);
}

#[test]
fn everything_the_user_chooses_on_the_screens_is_remembered_the_next_time() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let messages = [
        Message::Theme(ThemeChoice::Dark),
        Message::ShowCommand(true),
        Message::ShowOtherLayers(false),
        Message::Sync(SyncEdit::Scale(ScaleChoice::Manual)),
        Message::Sync(SyncEdit::ManualScale("1,02".to_owned())),
        Message::Sync(SyncEdit::Offset("2,5".to_owned())),
        Message::DrawOsd(false),
        Message::DrawSrt(true),
        Message::MakeSound(false),
        Message::Osd(OsdEdit::X(15)),
        Message::Srt(SrtEdit::Scale(50.0)),
        Message::Sound(SoundEdit::Stereo(false)),
        Message::Sound(SoundEdit::SampleRate(44_100)),
        Message::Sound(SoundEdit::PresetName("Loud".to_owned())),
        Message::Sound(SoundEdit::SavePreset),
        Message::Output(OutputEdit::Bitrate(22)),
        Message::Output(OutputEdit::AudioBitrate(128)),
        Message::Output(OutputEdit::Upscale(true)),
        Message::Output(OutputEdit::ChromaKey(true)),
        Message::Output(OutputEdit::Faststart(false)),
        Message::Output(OutputEdit::ShowUndetected(true)),
        Message::Output(OutputEdit::Overwrite(true)),
        Message::Output(OutputEdit::ReplaceAudio(true)),
        Message::Output(OutputEdit::StretchStart("12".to_owned())),
        Message::Output(OutputEdit::StretchDuration("45".to_owned())),
        Message::Output(OutputEdit::Stretch(true)),
    ];
    // No step is left and the program is not closed: a choice must be on disk as soon as it is made.
    for message in messages {
        app.send(message);
    }

    app.restart();
    let (settings, preferences) = (&app.app.settings, &app.app.preferences);
    assert_eq!(preferences.theme, ThemeChoice::Dark);
    assert!(preferences.show_command);
    assert!(!preferences.show_other_layers);
    assert_eq!(preferences.sync.choice, ScaleChoice::Manual);
    assert_eq!(preferences.sync.manual_scale, "1,02");
    assert_eq!(preferences.sync.offset, "2,5");
    assert!(!settings.draw_osd && settings.draw_srt && !settings.make_sound);
    assert_eq!(settings.osd.x_offset, 15);
    assert!((settings.srt.scale - 50.0).abs() < f32::EPSILON);
    assert_eq!(settings.sound.audio.channels, 1);
    assert_eq!(settings.sound.audio.sample_rate, 44_100);
    assert!(settings.presets.contains_key("Loud"));
    assert_eq!(preferences.selected_preset.as_deref(), Some("Loud"));
    assert_eq!(app.app.preset_name, "Loud", "the name of the chosen sound");
    let output = &settings.output;
    assert_eq!((output.bitrate_mbps, output.audio_bitrate_kbps), (22, 128));
    assert!(output.upscale_1440p && output.chroma_key && !output.faststart);
    assert!(output.show_undetected_encoders);
    assert!(preferences.overwrite && preferences.replace_audio);
    assert_eq!(preferences.stretch.start, "12");
    assert_eq!(preferences.stretch.duration, "45");
    assert!(
        !app.app.stretch_on,
        "a stretch is a quick test, and is not left on"
    );
}

#[test]
fn the_folder_of_ffmpeg_that_the_user_chose_is_remembered() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let folder = app.path("my-ffmpeg");
    std::fs::create_dir_all(&folder).expect("a folder");
    // The task that looks for FFmpeg in the folder is not run: the choice is what is kept.
    let _search = app
        .app
        .update(Message::FfmpegFolderChosen(Some(folder.clone())));
    assert_eq!(
        app.app.settings.ffmpeg_dir.as_deref(),
        Some(folder.as_path())
    );
    let saved = std::fs::read_to_string(app.path("settings.toml")).expect("the settings are saved");
    assert!(saved.contains("ffmpeg_dir"), "{saved}");
    assert!(saved.contains("my-ffmpeg"), "{saved}");
}

// ----- the settings screen

#[test]
fn the_settings_screen_opens_over_the_step_and_closes_back_to_it() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::Next);
    assert_eq!(app.app.step, Step::Input);

    app.click("Settings");
    assert!(app.app.settings_screen.open);
    assert!(app.shows("Appearance") && app.shows("Reset all settings…"));
    assert!(
        !app.shows("Next"),
        "the steps wait while the settings are open"
    );
    assert!(
        app.clicks("2  Input").is_empty(),
        "so does the bar of steps"
    );
    app.snapshot("settings-screen");

    app.click("Close");
    assert!(!app.app.settings_screen.open);
    assert_eq!(
        app.app.step,
        Step::Input,
        "the user is back where they were"
    );
    assert!(app.shows("Next"));

    // The button of the title bar closes it as well, and Escape does the same.
    app.click("Settings");
    app.click("Settings");
    assert!(!app.app.settings_screen.open);
    app.send(Message::OpenSettings);
    app.send(Message::CloseSettings);
    assert!(!app.app.settings_screen.open);
}

#[test]
fn the_welcome_step_summarises_the_machine() {
    let Some(app) = Harness::start() else {
        return;
    };
    for label in [
        "Summary",
        "Flight Replay",
        "FFmpeg",
        "Video encoders",
        "Colour scheme",
        "Free disk space",
        "Settings file",
    ] {
        assert!(app.shows(label), "the summary has {label:?}");
    }
    let version = env!("CARGO_PKG_VERSION");
    assert!(app.shows(&format!("version {version}")));
    let tools = app.app.tools().expect("FFmpeg was found");
    let expected = format!(
        "{} · found on this system",
        tools.ffmpeg_version().unwrap_or("version unknown")
    );
    assert!(
        app.shows(&expected),
        "the version and where it came from: {expected:?}"
    );
    assert!(app.app.disk.is_some(), "the free space was read");
    assert!(
        !app.shows("Open settings"),
        "nothing is wrong, so nothing is offered"
    );
    app.snapshot("welcome-summary");
}

#[test]
fn without_ffmpeg_the_settings_open_by_themselves_once() {
    let mut app = Harness::without_ffmpeg();
    assert!(
        app.app.settings_screen.open,
        "FFmpeg is missing, so the settings are offered"
    );
    assert!(matches!(app.app.tools, ToolsState::Missing(_)));
    app.snapshot("settings-missing");

    app.click("Close");
    assert!(!app.app.settings_screen.open);
    // Looking again and failing again does not bring the screen back over the user's work.
    app.send(Message::ToolsLocated(Err("still missing".to_owned())));
    assert!(!app.app.settings_screen.open);

    // The welcome step says what is wrong and offers the way, and Next waits.
    assert!(app.shows("Open settings"));
    assert!(app.clicks("Next").is_empty(), "Next is switched off");
    app.click("Open settings");
    assert!(app.app.settings_screen.open);
}

#[test]
fn a_reset_offers_the_settings_again_when_ffmpeg_is_still_missing() {
    let mut app = Harness::without_ffmpeg();
    app.send(Message::CloseSettings);
    app.send(Message::OpenSettings);
    app.click("Reset all settings…");
    assert_eq!(app.app.question(), Some(Confirmation::ResetAll));
    assert!(app.shows("Yes, reset everything"));
    app.snapshot("confirm-reset");
    app.click("Keep the settings");
    assert_eq!(app.app.question(), None);

    app.click("Reset all settings…");
    app.click("Yes, reset everything");
    app.send(Message::CloseSettings);
    app.send(Message::ToolsLocated(Err("still missing".to_owned())));
    assert!(
        app.app.settings_screen.open,
        "after a reset the offer is made again"
    );
}

#[test]
fn the_settings_offer_to_install_ffmpeg_with_its_size_and_where_it_comes_from() {
    let app = Harness::without_ffmpeg();
    let Some(build) = Build::for_this_system() else {
        assert!(
            app.shows("Check again"),
            "no build for this system, so only the other ways"
        );
        return;
    };
    let label = format!("Install FFmpeg ({})", display::size(build.download_bytes()));
    assert!(app.shows(&label), "{label:?}");
    // The click is only looked at, not sent: sending it would start a real download.
    assert!(
        matches!(app.clicks(&label).as_slice(), [Message::InstallFfmpeg]),
        "the button asks for the install"
    );
}

fn running(id: u64) -> (InstallRun, CancelToken) {
    let cancel = CancelToken::new();
    (
        InstallRun {
            id,
            cancel: cancel.clone(),
            progress: None,
        },
        cancel,
    )
}

/// Whether a task closes the window.
fn exits(task: Task<Message>) -> bool {
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return false;
    };
    let mut exit = false;
    while let Some(action) = iced::futures::executor::block_on(stream.next()) {
        exit |= matches!(action, Action::Exit);
    }
    exit
}

#[test]
fn the_window_closes_at_once_when_nothing_is_running() {
    let mut app = Harness::without_ffmpeg();
    assert!(exits(app.app.update(Message::CloseRequested)));
}

/// A harness with a render and an install running, and the tokens that stop them. Nothing really runs.
fn with_work_running() -> (Harness, CancelToken, CancelToken) {
    let mut app = Harness::without_ffmpeg();
    let render = CancelToken::new();
    app.app.render = RenderState::Running(crate::state::Running::new(render.clone()));
    let (run, install) = running(4);
    app.app.install = InstallState::Running(run);
    (app, render, install)
}

#[test]
fn closing_while_work_runs_asks_first_and_no_changes_nothing() {
    let (mut app, render, install) = with_work_running();
    assert!(!exits(app.app.update(Message::CloseRequested)));
    assert_eq!(app.app.question(), Some(Confirmation::CloseWhileWorking));
    assert!(app.shows("Close Flight Replay?"));
    assert!(
        app.shows(
            "A render is running. Closing stops it, and the video it was writing is deleted."
        )
    );
    assert!(app.shows(
        "FFmpeg is being installed. Closing stops the install, and what was downloaded is deleted."
    ));
    app.snapshot("confirm-close");

    app.click("Keep working");
    assert_eq!(app.app.question(), None);
    assert!(!render.is_cancelled() && !install.is_cancelled());

    // Escape is a no too, and closing the window again while it asks does not answer for the user.
    app.send(Message::CloseRequested);
    app.send(Message::CloseRequested);
    assert_eq!(app.app.question(), Some(Confirmation::CloseWhileWorking));
    app.send(Message::EscapePressed);
    assert_eq!(app.app.question(), None);
    assert!(!render.is_cancelled() && !install.is_cancelled());
}

#[test]
fn the_window_waits_for_a_render_and_an_install_to_clean_up_before_it_closes() {
    let (mut app, render, install) = with_work_running();
    app.send(Message::CloseRequested);
    assert!(matches!(
        app.clicks("Stop and close").as_slice(),
        [Message::Confirmed]
    ));
    // The task that waits for them, at most for a while, is not run here.
    let _waiting = app.app.update(Message::Confirmed);
    assert!(
        render.is_cancelled() && install.is_cancelled(),
        "both are told to stop"
    );

    let render_done = Message::Render(RenderMessage::Done(Err(RenderFailure::Cancelled)));
    assert!(
        !exits(app.app.update(render_done)),
        "the install is still cleaning up"
    );
    let install_done = Message::Install(4, InstallMessage::Done(Err("cancelled".to_owned())));
    assert!(
        exits(app.app.update(install_done)),
        "nothing is left to wait for"
    );
}

#[test]
fn asking_to_close_again_while_the_window_waits_closes_it_at_once() {
    let (mut app, _render, _install) = with_work_running();
    app.send(Message::CloseRequested);
    let _waiting = app.app.update(Message::EnterPressed);
    assert!(app.app.question().is_none(), "Enter answered yes");
    assert!(exits(app.app.update(Message::CloseRequested)));
}

#[test]
fn stopping_a_render_asks_first_and_the_question_goes_when_the_render_ends() {
    let (mut app, render, _install) = with_work_running();
    app.send(Message::Ask(Confirmation::StopRender));
    assert!(app.shows("Stop the render?"));
    app.snapshot("confirm-stop-render");
    app.click("Keep rendering");
    assert!(!render.is_cancelled());

    app.send(Message::Ask(Confirmation::StopRender));
    app.click("Stop the render");
    assert!(render.is_cancelled());
    assert_eq!(app.app.question(), None);

    // A question left open about a render that has ended would later be taken for one about another render.
    app.app.render = RenderState::Running(crate::state::Running::new(CancelToken::new()));
    app.send(Message::Ask(Confirmation::StopRender));
    app.send(Message::Render(RenderMessage::Done(Err(
        RenderFailure::Cancelled,
    ))));
    assert_eq!(app.app.question(), None);
}

#[test]
fn an_install_shows_how_far_it_has_come_and_ignores_what_is_not_its_own() {
    let mut app = Harness::without_ffmpeg();
    let (run, _cancel) = running(7);
    app.app.install = InstallState::Running(run);
    assert!(app.shows("Starting…"));

    let progress = |stage, done| {
        InstallMessage::Progress(Progress {
            stage,
            done,
            total: 115_000_000,
        })
    };
    app.send(Message::Install(
        7,
        progress(Stage::Downloading, 62_000_000),
    ));
    assert!(app.shows("Downloading FFmpeg… 62 MB of 115 MB"));
    app.snapshot("settings-installing");
    for (stage, text) in [
        (Stage::Checking, "Checking the download…"),
        (Stage::Unpacking, "Unpacking…"),
        (Stage::Testing, "Testing FFmpeg…"),
    ] {
        app.send(Message::Install(7, progress(stage, 115_000_000)));
        assert!(app.shows(text), "{text}");
    }

    // What another install says, one that was cancelled, changes nothing.
    app.send(Message::Install(
        6,
        InstallMessage::Done(Err("old news".to_owned())),
    ));
    assert!(matches!(app.app.install, InstallState::Running(_)));
}

#[test]
fn cancelling_an_install_stops_it_at_once_and_what_it_says_later_is_ignored() {
    let mut app = Harness::without_ffmpeg();
    let (run, cancel) = running(3);
    app.app.install = InstallState::Running(run);

    app.click("Cancel");
    assert_eq!(app.app.question(), Some(Confirmation::StopInstall));
    assert!(
        !cancel.is_cancelled(),
        "nothing stops before the user says so"
    );
    app.click("Stop the install");

    assert!(cancel.is_cancelled(), "the work is told to stop");
    assert!(
        matches!(app.app.install, InstallState::Idle),
        "and the screen is free again"
    );
    app.send(Message::Install(
        3,
        InstallMessage::Done(Err("the install was cancelled".to_owned())),
    ));
    assert!(
        matches!(app.app.install, InstallState::Idle),
        "its last words are not shown"
    );
}

#[test]
fn a_failed_install_says_why_and_can_be_tried_again() {
    let mut app = Harness::without_ffmpeg();
    let (run, _cancel) = running(1);
    app.app.install = InstallState::Running(run);

    app.send(Message::Install(
        1,
        InstallMessage::Done(Err("the download failed: Could not resolve host".to_owned())),
    ));

    assert!(matches!(app.app.install, InstallState::Failed(_)));
    assert!(app.shows("the download failed: Could not resolve host"));
    if Build::for_this_system().is_some() {
        assert!(app.shows("Try again"));
    }
    // The ways that do not need the network are still there.
    assert!(app.shows("Check again"));
    assert!(app.shows("Choose the folder of ffmpeg…"));
}

#[test]
fn an_install_that_worked_makes_the_application_look_for_ffmpeg_again() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    // The state of a machine without FFmpeg, in the middle of an install.
    app.send(Message::ToolsLocated(Err("missing".to_owned())));
    let (run, _cancel) = running(2);
    app.app.install = InstallState::Running(run);

    app.send(Message::Install(2, InstallMessage::Done(Ok(()))));

    assert!(matches!(app.app.install, InstallState::Idle));
    assert!(
        matches!(app.app.tools, ToolsState::Found(_)),
        "the search ran again and found it"
    );
    assert!(app.app.notices.iter().any(|n| n == "FFmpeg was installed."));
}

#[test]
fn no_install_starts_while_a_render_runs() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.app.render = RenderState::Running(crate::state::Running {
        cancel: CancelToken::new(),
        stage: flight_replay_core::render::Stage::Video,
        audio: (0, 0),
        video: (0, 0),
        started: std::time::Instant::now(),
        warnings: Vec::new(),
        cancelling: false,
    });

    app.send(Message::InstallFfmpeg);
    app.send(Message::RemoveInstalledFfmpeg);

    assert!(
        matches!(app.app.install, InstallState::Idle),
        "nothing was started"
    );
}

/// Clicks the real button and lets the real download run, as the user would. It needs the network, takes a while and
/// writes in the data folder of the user, so it is run by hand, with that folder pointed somewhere else:
///
/// `FLIGHT_REPLAY_REAL_INSTALL=1 XDG_DATA_HOME=/tmp/fr-data cargo test -p flight-replay -- --ignored the_real_button`
///
/// (`XDG_DATA_HOME` is for Linux; the other systems have their own variable for the data folder.)
#[test]
#[ignore = "downloads FFmpeg: see the comment above"]
fn the_real_button_installs_ffmpeg() {
    if std::env::var_os("FLIGHT_REPLAY_REAL_INSTALL").is_none() {
        eprintln!(
            "skipping: set FLIGHT_REPLAY_REAL_INSTALL=1, and point the data folder somewhere else"
        );
        return;
    }
    let Some(build) = Build::for_this_system() else {
        eprintln!("skipping: there is no build for this system");
        return;
    };
    let mut app = Harness::without_ffmpeg();

    app.click(&format!(
        "Install FFmpeg ({})",
        display::size(build.download_bytes())
    ));

    assert!(
        matches!(app.app.install, InstallState::Idle),
        "the install ended"
    );
    assert!(
        app.app.managed_installed,
        "there is a copy that the application installed"
    );
    let managed = Tools::managed_dir().expect("the data folder");
    let suffix = std::env::consts::EXE_SUFFIX;
    assert!(managed.join(format!("ffmpeg{suffix}")).is_file());
    assert!(managed.join(format!("ffprobe{suffix}")).is_file());
    assert!(managed.join("ABOUT.txt").is_file());
    assert!(app.app.notices.iter().any(|n| n == "FFmpeg was installed."));
    assert!(
        matches!(app.app.tools, ToolsState::Found(_)),
        "FFmpeg was looked for again and found"
    );
    // The screen offers to take the copy away.
    app.send(Message::OpenSettings);
    assert!(app.shows("Remove the FFmpeg that Flight Replay installed"));
    app.click("Remove the FFmpeg that Flight Replay installed");
    assert!(!app.app.managed_installed);
    assert!(!managed.exists(), "the copy was removed");
}

#[test]
fn looking_for_ffmpeg_again_does_not_open_again_what_was_opened_at_the_start() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    // The font used last is only taken up when the program starts. The user has none open now, and asking to look
    // for FFmpeg again (as "Check again" and the end of an install do) must not bring it back.
    app.app.settings.bundled_font = Some("inav-default".to_owned());
    assert!(app.app.font.is_none());

    app.send(Message::RecheckFfmpeg);

    assert!(matches!(app.app.tools, ToolsState::Found(_)));
    assert!(
        app.app.font.is_none(),
        "nothing was opened over the user's work"
    );
}

#[test]
fn what_is_opened_at_the_start_waits_for_the_first_time_ffmpeg_is_found() {
    let Some(tools) = Tools::locate(None).ok().map(Arc::new) else {
        eprintln!("skipping the GUI test: FFmpeg is not installed");
        return;
    };
    let mut app = Harness::without_ffmpeg();
    app.app.settings.bundled_font = Some("inav-default".to_owned());
    assert!(app.app.font.is_none(), "without FFmpeg nothing was opened");

    // FFmpeg turns up later, as when an install ends: now the font used last is taken up.
    app.send(Message::ToolsLocated(Ok(tools)));

    assert!(app.app.font.is_some());
}

// ----- the dialogs of the system

#[test]
fn only_one_dialog_of_the_system_is_open_at_a_time() {
    let mut app = Harness::without_ffmpeg();
    // The tasks that `update` gives back are not run: running one would open a real dialog.
    let first = app.app.update(Message::Browse(FileKind::Video));
    assert_eq!(first.units(), 1, "the first click opens the dialog");
    assert!(app.app.dialog.is_open());

    // The window is not frozen under the dialog, so the user can click again. Nothing more is opened, whichever
    // button it is.
    for other in [
        Message::Browse(FileKind::Video),
        Message::Browse(FileKind::Osd),
        Message::AddOsd,
        Message::BrowseOutput,
        Message::ChooseFfmpegFolder,
        Message::QueueAddFolder,
    ] {
        let name = format!("{other:?}");
        assert_eq!(app.app.update(other).units(), 0, "{name} while one is open");
    }

    // The answer frees it, and what was chosen is taken in as if it had arrived by itself.
    let folder = app.path("my-ffmpeg");
    std::fs::create_dir_all(&folder).expect("a folder");
    let _search = app
        .app
        .update(Message::Dialog(Box::new(Message::FfmpegFolderChosen(
            Some(folder.clone()),
        ))));
    assert!(!app.app.dialog.is_open());
    assert_eq!(
        app.app.settings.ffmpeg_dir.as_deref(),
        Some(folder.as_path())
    );
    assert_eq!(app.app.update(Message::BrowseOutput).units(), 1);
}

#[test]
fn a_dialog_that_is_closed_without_a_choice_frees_the_buttons_too() {
    let mut app = Harness::without_ffmpeg();
    let _dialog = app.app.update(Message::BrowseOutput);
    assert!(app.app.dialog.is_open());

    let _ = app
        .app
        .update(Message::Dialog(Box::new(Message::OutputChosen(None))));

    assert!(!app.app.dialog.is_open());
    assert_eq!(app.app.update(Message::BrowseOutput).units(), 1);
}

#[test]
fn the_buttons_that_open_a_dialog_wait_while_one_is_open() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::Next);
    assert_eq!(app.app.step, Step::Input);
    assert!(!app.clicks("Choose…").is_empty(), "free to click");

    let _dialog = app.app.update(Message::Browse(FileKind::Video));
    assert!(app.clicks("Choose…").is_empty(), "the button waits");

    // The settings screen has its own button for a folder.
    app.send(Message::OpenSettings);
    assert!(app.clicks("Choose another folder…").is_empty());

    let _ = app.app.update(Message::Dialog(Box::new(Message::FileChosen(
        FileKind::Video,
        None,
    ))));
    assert!(!app.clicks("Choose another folder…").is_empty());
    app.send(Message::CloseSettings);
    assert!(!app.clicks("Choose…").is_empty(), "free again");
}

/// A render that ended well, with nothing in it but what the screen needs.
fn a_render_that_ended_well() -> RenderState {
    RenderState::Finished(Ok(Box::new(flight_replay_core::render::Outcome {
        output: PathBuf::from("out.mp4"),
        window: flight_replay_core::render::ResolvedWindow {
            start_s: 0.0,
            duration_s: 3.0,
            partial: false,
        },
        mode: flight_replay_core::render::Mode::Overlay,
        audio_stats: None,
        warnings: Vec::new(),
        check: None,
        elapsed: std::time::Duration::from_secs(1),
    })))
}

#[test]
fn close_is_offered_only_when_all_the_work_is_done() {
    let mut app = Harness::without_ffmpeg();
    // FFmpeg is missing here, so the settings opened by themselves; the last step is looked at directly.
    app.send(Message::CloseSettings);
    app.app.step = Step::Render;

    for (state, why) in [
        (RenderState::Idle, "before a render"),
        (
            RenderState::Finished(Err("it failed".to_owned())),
            "after a render that failed, where the way on is to try again",
        ),
    ] {
        app.app.render = state;
        assert!(!app.shows("Close"), "no Close {why}");
    }
    // What a render that failed offers instead, in the same place.
    assert!(matches!(
        app.clicks("Try again").as_slice(),
        [Message::StartRender]
    ));

    app.app.render = a_render_that_ended_well();
    assert!(
        matches!(app.clicks("Close").as_slice(), [Message::CloseRequested]),
        "a render that ended well, with the queue idle"
    );

    // Between two videos of a queue the last render has ended, but the work has not.
    app.app.queue.running = true;
    assert!(
        !app.shows("Close"),
        "no Close while a queue is being worked through"
    );

    // The steps before the last one have Next, not Close.
    app.app.queue.running = false;
    app.app.step = Step::Output;
    assert!(!app.shows("Close"));
}

// ----- the flight data and the reading of the picture

#[test]
fn the_flight_data_of_an_osd_file_is_shown_and_exported() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![fixture("clip-3s.mp4")]));
    app.click("Flight data");
    assert!(app.app.data.open);
    assert!(app.shows("Distance flown"));
    app.snapshot("data");

    let csv = app.dir.path().join("flight.csv");
    app.send(Message::Data(DataMessage::ExportTo(Some(csv.clone()))));
    let written = std::fs::read_to_string(&csv).expect("the CSV is written");
    assert!(written.starts_with("time_s,"));
    assert!(written.lines().count() > 1);
    assert!(app.shows(&format!("Saved to {}.", csv.display())));

    app.click("Close");
    assert_eq!((app.app.data.open, app.app.step), (false, Step::Input));
}

/// A video with no `.osd` file, whose picture always shows a "1": a light bar with a dark outline.
fn picture_of_a_one(dir: &Path) -> Option<PathBuf> {
    let path = dir.join("one.mp4");
    let draw = "drawbox=x=104:y=108:w=8:h=26:color=black:t=fill,drawbox=x=106:y=110:w=4:h=22:color=white:t=fill";
    let tools = Tools::locate(None).ok()?;
    let status = std::process::Command::new(tools.ffmpeg())
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=gray:s=320x720:r=10:d=2",
        ])
        .args(["-vf", draw, "-c:v", "mpeg4", "-q:v", "2"])
        .arg(&path)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "the video is made");
    Some(path)
}

/// Shows the program the "1" of [`picture_of_a_one`] as the throttle, starting from the list of what the sound needs.
fn mark_the_throttle(app: &mut Harness) {
    app.click("Mark it");
    assert_eq!(
        app.app.reading.choice,
        Some(Choice::column("osd_throttle_pct"))
    );
    let on = |message| Message::Reading(message);
    app.send(on(ReadingMessage::Selected(PixelRect {
        x: 100,
        y: 106,
        width: 16,
        height: 28,
    })));
    app.send(on(ReadingMessage::Typed("1".into())));
    app.click("Add this value");
    assert_eq!(app.app.reading.error, None);
}

#[test]
fn a_flight_with_the_osd_in_the_picture_goes_from_the_video_to_the_render() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video]));

    // The user is asked, and is not told of files that such a video never has.
    assert!(app.shows("Where is the OSD?"));
    assert!(!app.shows("OSD font"));
    assert!(app.shows("Say where the OSD is."));
    assert!(app.clicks("Next").is_empty(), "the steps depend on it");
    app.snapshot("picture-1-question");
    app.click("Already in the picture");
    for step in ["3  Read the OSD", "4  Motor sound", "6  Render"] {
        assert!(app.shows(step), "{step}");
    }
    assert!(!app.shows("OSD font"));
    app.snapshot("picture-2-answered");

    // The steps beyond wait for the reading, or for the user to say that no sound is wanted.
    assert!(app.clicks("4  Motor sound").is_empty());
    app.click("Next");
    assert_eq!(app.app.step, Step::Reading);
    assert!(app.shows("Mark the throttle."));
    assert!(app.clicks("Next").is_empty());
    app.click("Skip, no motor sound");
    assert_eq!(app.app.step, Step::Sound);
    assert!(!app.shows("Make the motor sound"));
    app.snapshot("picture-3-sound-unread");
    app.click("Read the OSD");
    assert_eq!(app.app.step, Step::Reading);
    app.snapshot("picture-4-reading-new");

    mark_the_throttle(&mut app);
    app.snapshot("picture-5-marked");
    app.click("Read the video and continue");
    assert!(
        app.app.telemetry_from_picture(),
        "{:?}",
        app.app.reading.failure
    );
    assert_eq!(app.app.step, Step::Sound, "the end of the reading goes on");

    app.click("Change what is read from the picture…");
    app.snapshot("picture-6-read");
    app.click("See the flight data");
    app.snapshot("picture-data");
    app.click("Close");
    app.click("Next");
    assert_eq!(app.app.step, Step::Sound);
    assert!(app.app.sound_on());
    assert!(!app.shows("Also show the SRT and OSD data in the preview"));
    app.snapshot("picture-7-sound-ready");

    app.click("Next");
    app.click("Next");
    assert_eq!(app.app.step, Step::Render);
    assert!(app.shows("Adds: the motor sound"));
    assert!(app.shows("Video: copied as it is"));
    assert!(app.app.omissions().is_empty(), "nothing is missed");
    app.snapshot("picture-8-render");
    app.click("Start the render");
    let RenderState::Finished(result) = &app.app.render else {
        panic!("the render is over");
    };
    let outcome = result.as_ref().expect("the render succeeded");
    assert!(outcome.audio_stats.is_some(), "the sound was made");
}

#[test]
fn what_was_marked_and_answered_is_there_for_the_next_flight() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video.clone()]));
    app.send(Message::Reading(ReadingMessage::Open));
    mark_the_throttle(&mut app);
    assert!(!app.app.reading.kept, "it was marked now");

    app.restart();
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video.clone()]));
    app.click("Next");
    assert_eq!(app.app.step, Step::Reading, "the answer is remembered");
    assert!(app.app.reading.kept);
    app.snapshot("picture-9-kept");
    app.click("Read the video and continue");
    assert!(app.app.telemetry_from_picture());

    // Another video has to be read too: the user is taken back, and the step has a picture of its own.
    assert_eq!(app.app.step, Step::Sound);
    let second = app.path("two.mp4");
    std::fs::copy(video, &second).expect("a copy");
    app.send(Message::VideosChosen(vec![second]));
    assert_eq!(app.app.step, Step::Reading);
    assert!(!app.app.telemetry_from_picture());
    assert!(app.app.reading.shot.is_some());
}

#[test]
fn files_that_arrive_or_another_answer_take_the_place_of_what_was_read() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video]));
    app.send(Message::Reading(ReadingMessage::Open));
    mark_the_throttle(&mut app);
    app.click("Read the video and continue");
    assert!(app.app.telemetry_from_picture());

    app.click("Back");
    // With an .osd file there is nothing to read from the picture: the step goes, and the file is shown.
    let osd = Some(fixture("clip-3s.osd"));
    app.send(Message::ClipFileChosen(FileKind::Osd, 0, osd));
    assert_eq!(app.app.step, Step::Input);
    assert!(app.shows("3  OSD") && !app.shows("Where is the OSD?"));
    assert!(app.app.picture.is_none() && !app.app.telemetry_from_picture());

    app.send(Message::ClearClipFile(FileKind::Osd, 0));
    assert!(app.shows("3  Read the OSD"));
    assert!(app.app.availability().sound.is_some());

    app.send(Message::Reading(ReadingMessage::Open));
    app.click("Read the video and continue");
    app.send(Message::GoTo(Step::Input));
    app.click("There is no OSD");
    assert!(app.app.telemetry.is_none());
    assert!(app.shows("3  Output") && !app.shows("Motor sound"));
}

#[test]
fn an_srt_file_brings_its_step_to_a_flight_with_the_osd_in_the_picture() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    app.send(Message::Next);
    app.send(Message::FileDropped(clip_with(&app, "solo", &["srt"])));
    app.click("Already in the picture");
    assert!(app.shows("4  SRT data") && app.shows("5  Motor sound"));
    app.send(Message::Clear(FileKind::Srt));
    assert!(app.shows("4  Motor sound"));
    assert!(!app.clicks("Add an .srt file…").is_empty());
}

#[test]
fn an_osd_file_that_cannot_be_read_can_be_taken_out() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = clip_with(&app, "broken", &[]);
    std::fs::write(app.path("broken.osd"), b"no").expect("the file");
    app.send(Message::Next);
    app.send(Message::FileDropped(video));
    assert!(app.app.file_error(FileKind::Osd).is_some());
    app.click("Remove");
    assert!(app.shows("Where is the OSD?"));
}

#[test]
fn a_reading_that_fails_says_so_beside_the_button_that_starts_it() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video.clone()]));
    app.send(Message::Reading(ReadingMessage::Open));
    mark_the_throttle(&mut app);
    std::fs::remove_file(video).expect("the video goes away");
    app.click("Read the video and continue");
    let failure = app.app.reading.failure.clone().expect("the reason");
    assert!(app.shows(&failure));
    assert!(!app.app.telemetry_from_picture());
    assert!(
        !app.clicks("Read the video and continue").is_empty(),
        "and it can be tried again"
    );
}

#[test]
fn marks_that_change_after_the_reading_are_read_again_before_going_on() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video]));
    app.send(Message::Reading(ReadingMessage::Open));
    mark_the_throttle(&mut app);
    app.click("Read the video and continue");
    app.click("Back");
    assert!(!app.clicks("Next").is_empty(), "nothing changed");

    app.send(Message::Reading(ReadingMessage::Rate(5)));
    assert!(app.clicks("4  Motor sound").is_empty());
    app.click("Read the video and continue");
    assert_eq!(app.app.step, Step::Sound);

    // Skipping leaves no sound of the marks before.
    app.click("Back");
    app.send(Message::Reading(ReadingMessage::Rate(1)));
    app.click("Skip, no motor sound");
    assert_eq!(app.app.step, Step::Sound);
    assert!(!app.app.sound_on());

    // Without the throttle the rest can be read, and the step does not go on by itself.
    app.click("Read the OSD");
    app.send(Message::Reading(ReadingMessage::Forget));
    app.send(Message::Reading(ReadingMessage::Choice(Choice::column(
        "osd_altitude_m",
    ))));
    app.send(Message::Reading(ReadingMessage::Selected(PixelRect {
        x: 100,
        y: 106,
        width: 16,
        height: 28,
    })));
    app.send(Message::Reading(ReadingMessage::Typed("1".into())));
    app.click("Add this value");
    app.click("Read only for the flight data");
    assert_eq!(app.app.step, Step::Reading);
    assert!(app.shows("The throttle was not found. Mark it again."));
    app.click("Skip, no motor sound");
    assert!(app.app.telemetry.is_some(), "the flight data stay");
}

#[test]
fn a_render_shows_how_far_it_is_and_can_be_stopped_where_it_was_started() {
    let (mut app, _render, _install) = with_work_running();
    app.send(Message::CloseSettings);
    app.app.step = Step::Render;
    assert!(app.shows("Rendering: 0 %"));
    app.snapshot("7b-rendering");
    assert!(matches!(
        app.clicks("Cancel").as_slice(),
        [Message::Ask(Confirmation::StopRender)]
    ));
}

#[test]
fn each_profile_keeps_its_own_marks_and_the_last_one_is_offered_again() {
    let Some(mut app) = Harness::start() else {
        return;
    };
    let video = picture_of_a_one(app.dir.path()).expect("the tools are there");
    let on = |message| Message::Reading(message);
    let marks = |app: &Harness| -> usize {
        let setup = app.app.reading.setup.as_ref().expect("a setup");
        setup.segments[0].fields.len()
    };
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video.clone()]));
    app.send(on(ReadingMessage::Open));
    mark_the_throttle(&mut app);
    assert!(app.clicks("New, empty").is_empty(), "it needs a name");

    // An empty one has no marks, and knows the characters that the other learned.
    app.send(on(ReadingMessage::ProfileName("Wing".into())));
    app.click("New, empty");
    assert_eq!(app.app.reading.profile.as_deref(), Some("Wing"));
    assert_eq!(marks(&app), 0);
    let setup = app.app.reading.setup.as_ref().expect("a setup");
    assert!(!setup.osd_models.is_empty());
    app.send(on(ReadingMessage::ProfileName("wing".into())));
    assert!(app.shows("There is a profile with this name already."));

    // What is marked in one does not touch the other, and a copy starts with the marks of its original.
    app.send(on(ReadingMessage::Profile(None)));
    assert_eq!(marks(&app), 1);
    app.send(on(ReadingMessage::ProfileName("Drone".into())));
    app.click("Copy this one");
    assert_eq!(marks(&app), 1);
    app.send(on(ReadingMessage::Forget));
    app.send(on(ReadingMessage::Profile(None)));
    assert_eq!(marks(&app), 1);
    assert_eq!(app.app.reading.profiles, ["Drone", "Wing"]);

    // A video read with one profile is read again with another.
    app.click("Read the video and continue");
    assert_eq!(app.app.step, Step::Sound);
    app.click("Back");
    app.send(on(ReadingMessage::Profile(Some("Wing".into()))));
    assert!(app.clicks("4  Motor sound").is_empty());
    mark_the_throttle(&mut app);
    app.snapshot("picture-profiles");

    app.restart();
    app.send(Message::Next);
    app.send(Message::VideosChosen(vec![video]));
    app.click("Next");
    assert_eq!(app.app.reading.profile.as_deref(), Some("Wing"));
    assert_eq!(marks(&app), 1);

    // Deleting asks first, and goes back to the default one.
    app.click("Delete…");
    assert!(app.shows("Delete the profile \"Wing\"?"));
    app.click("Delete it");
    assert_eq!(app.app.reading.profile, None);
    assert_eq!(app.app.reading.profiles, ["Drone"]);
    assert_eq!(marks(&app), 1);
    assert!(!app.shows("Delete…"));
}

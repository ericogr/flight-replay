// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

use flight_replay_core::synth::{AircraftKind, AmbientSound, MOTOR_PRESETS, motor_preset_in_use};
use flight_replay_core::telemetry::{DEFAULT_PROBE_COLUMNS, probe_at};
use iced::Element;
use iced::Length;
use iced::widget::{checkbox, column, pick_list, row, text, text_input};

use super::preview_view::{play_controls, play_quality_note, preview_block, sync_block};
use super::widgets::{
    action, bullet, good, hint, labeled, offer_to_read, page, problem, secondary, section,
    slider_row,
};
use crate::app::FlightReplay;
use crate::message::{Message, ReadingMessage, SoundEdit};
use crate::sound_params::{self, Group};
use crate::wizard::OsdPlace;
use flight_replay_core::display::clock_tenths;

pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let from_picture = app.telemetry_from_picture();
    if app.osd_place() == OsdPlace::Picture && !from_picture {
        return not_read_yet();
    }
    let can_make = app.availability().sound.is_none();
    let toggle = checkbox(app.sound_on())
        .label("Make the motor sound")
        .on_toggle_maybe(can_make.then_some(Message::MakeSound));

    let mut items = vec![toggle.into()];
    match (&app.osd, app.files_allow().sound) {
        (None, _) if from_picture => items.push(hint(
            "The sound follows the telemetry read from the picture.",
        )),
        // With several videos the reason names the ones that have no .osd file.
        (None, Some(reason)) if app.clips.len() > 1 => items.push(problem(reason)),
        (None, _) => items.push(hint(
            "There is no .osd file. The sound follows the telemetry stored in it.",
        )),
        (Some(_), Some(reason)) => items.push(problem(reason)),
        (Some(_), None) => {}
    }
    if from_picture {
        items.push(secondary(
            "Change what is read from the picture…",
            Some(Message::Reading(ReadingMessage::Open)),
        ));
    } else if app.lacks_every_osd() {
        items.push(offer_to_read(app));
    }
    if !can_make && !app.busy.telemetry {
        items.push(hint(
            "The video will be rendered without the motor sound. You can go on to the next step.",
        ));
    }
    if app.osd.is_some() || from_picture {
        items.push(section("What the recording gives the sound", coverage(app)));
        items.push(section("Preview of the sound", listen(app)));
        items.push(section("Presets", presets(app)));
        items.push(section("Audio format", format(app)));
        for group in Group::ALL
            .into_iter()
            .filter(|group| group.applies_to(app.settings.sound.aircraft))
        {
            items.push(section(group.title(), parameters(app, group)));
        }
        items.push(sync_block(app));
    }
    page(items).into()
}

/// The OSD is in the picture and the user went on without reading it: there is one thing to do, so only that is shown.
fn not_read_yet<'a>() -> Element<'a, Message> {
    let items = column![
        text(
            "The motor sound follows the values of your OSD, above all the throttle. They are in the picture, and the program has to read them first."
        ),
        action("Read the OSD", Some(Message::Reading(ReadingMessage::Open))),
    ]
    .spacing(10);
    page(vec![
        section("The sound needs the OSD", items),
        hint("Or go on to the next step: the video is then rendered without the motor sound."),
    ])
    .into()
}

fn coverage(app: &FlightReplay) -> Element<'_, Message> {
    if app.busy.telemetry {
        return text("Reading the telemetry…").into();
    }
    let Some(telemetry) = &app.telemetry else {
        return hint("No telemetry has been read.");
    };
    match &telemetry.signals {
        Ok(signals) => {
            let mut lines = column![good(signals.describe())].spacing(4);
            for warning in &signals.warnings {
                lines = lines.push(bullet(warning));
            }
            if !signals.turn_on.is_empty() {
                lines = lines.push(turn_on_hint(&signals.turn_on, app.telemetry_from_picture()));
            }
            lines.into()
        }
        Err(error) if error.is_empty() => text("Checking the signals…").into(),
        Err(error) => problem(error.clone()),
    }
}

/// Tells which elements of the INAV OSD give the sound what it lacks, and what to do to have them: with the OSD in
/// the picture, one may be there and not marked.
fn turn_on_hint<'a>(elements: &[&str], from_picture: bool) -> Element<'a, Message> {
    let mut names: Vec<String> = Vec::new();
    for element in elements {
        let name = format!("\"{element}\"");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let how = if from_picture {
        "mark these values on the picture, or turn them on in the INAV Configurator (OSD tab) for the next flight"
    } else {
        "turn on these elements in the INAV Configurator (OSD tab) and record again"
    };
    hint(format!(
        "To give the sound more to follow, {how}: {}.",
        names.join(", ")
    ))
}

fn listen(app: &FlightReplay) -> Element<'_, Message> {
    let can_play = app.signals().is_some() && !app.busy.audio && !app.is_playing();
    let mut items = column![
        hint(format!(
            "Choose the moment on the slider, then listen. While the sound plays, the picture follows it, with the OSD and the SRT data if they are shown. {}",
            play_quality_note()
        )),
        preview_block(app, false),
        play_controls(app, can_play.then_some(Message::PlayAudio)),
    ]
    .spacing(10);
    if let (Some(telemetry), Some(timeline)) = (&app.telemetry, app.timeline()) {
        let report = probe_at(
            &telemetry.recording.table,
            &timeline,
            app.preview.time_s,
            &DEFAULT_PROBE_COLUMNS,
        );
        items = items.push(hint(format!(
            "The OSD at {} says: {}. Compare it with the picture to check the timing.",
            clock_tenths(app.preview.time_s),
            report.values_text()
        )));
    }
    items.into()
}

/// A kind of motor and propeller in the list, by its place in [`MOTOR_PRESETS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MotorChoice(usize);

impl std::fmt::Display for MotorChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(MOTOR_PRESETS[self.0].name)
    }
}

fn presets(app: &FlightReplay) -> Element<'_, Message> {
    column![motor_presets(app), saved_presets(app)]
        .spacing(16)
        .into()
}

/// What the sound step says when the values no longer are those of a kind of motor.
pub const CUSTOM_SOUND_HINT: &str = "Custom: some values were changed by hand. Choosing a kind of motor sets the pitch, the inertia, the tone, the propeller noise and, on a drone, how much the motors differ, and keeps the rest.";

/// The sounds that come with the program: first the kind of aircraft, which sets what belongs to it, then one sound
/// for each kind of motor and propeller of that aircraft. What is chosen is read back from the settings, so it is right
/// after a restart, and it says "Custom" as soon as a value is changed by hand.
fn motor_presets(app: &FlightReplay) -> Element<'_, Message> {
    let kind = app.settings.sound.aircraft;
    let in_use = motor_preset_in_use(&app.settings.sound);
    let choices: Vec<MotorChoice> = kind
        .presets()
        .map(|(index, _)| MotorChoice(index))
        .collect();
    let explanation = match in_use {
        Some(index) => MOTOR_PRESETS[index].description,
        None => CUSTOM_SOUND_HINT,
    };
    column![
        labeled(
            "Aircraft",
            pick_list(AircraftKind::ALL, Some(kind), |kind| {
                Message::Sound(SoundEdit::Aircraft(kind))
            }),
        ),
        hint(kind.description()),
        labeled(
            "Motor and propeller",
            pick_list(choices, in_use.map(MotorChoice), |choice| {
                Message::Sound(SoundEdit::MotorPreset(choice.0))
            })
            .placeholder("Custom"),
        ),
        hint(explanation),
    ]
    .spacing(6)
    .into()
}

/// The settings the user saved under a name.
fn saved_presets(app: &FlightReplay) -> Element<'_, Message> {
    let names: Vec<String> = app.settings.presets.keys().cloned().collect();
    let has_saved = !names.is_empty();
    column![
        labeled(
            "Saved presets",
            pick_list(names, app.preferences.selected_preset.clone(), |name| {
                Message::Sound(SoundEdit::Preset(name))
            })
            .placeholder(if has_saved {
                "Choose a preset"
            } else {
                "No preset saved yet"
            }),
        ),
        labeled(
            "Name",
            row![
                text_input("A name for these settings", &app.preset_name)
                    .on_input(|t| Message::Sound(SoundEdit::PresetName(t)))
                    .width(Length::Fixed(260.0)),
                action(
                    "Save",
                    (!app.preset_name.trim().is_empty())
                        .then_some(Message::Sound(SoundEdit::SavePreset))
                ),
                action(
                    "Delete",
                    app.preferences
                        .selected_preset
                        .is_some()
                        .then_some(Message::Sound(SoundEdit::DeletePreset))
                ),
            ]
            .spacing(8),
        ),
        action(
            "Back to the default settings",
            Some(Message::Sound(SoundEdit::ResetToDefaults))
        ),
    ]
    .spacing(8)
    .into()
}

fn format(app: &FlightReplay) -> Element<'_, Message> {
    let audio = &app.settings.sound.audio;
    column![
        labeled(
            "Sample rate",
            pick_list([44_100u32, 48_000], Some(audio.sample_rate), |r| {
                Message::Sound(SoundEdit::SampleRate(r))
            }),
        ),
        checkbox(audio.channels == 2)
            .label("Stereo")
            .on_toggle(|on| Message::Sound(SoundEdit::Stereo(on))),
    ]
    .spacing(8)
    .into()
}

/// The list of what is heard before takeoff, above its volume.
fn ambient_choice(app: &FlightReplay) -> Element<'_, Message> {
    column![
        labeled(
            "Sound",
            pick_list(
                AmbientSound::ALL,
                Some(app.settings.sound.ambient.sound),
                |sound| Message::Sound(SoundEdit::Ambient(sound)),
            ),
        ),
        hint(
            "Heard from the start of the video until the motor first runs, then it fades out. A video that starts in flight has none."
        ),
    ]
    .spacing(6)
    .into()
}

fn parameters(app: &FlightReplay, group: Group) -> Element<'_, Message> {
    let mut lines = column![].spacing(6);
    let kind = app.settings.sound.aircraft;
    if group == Group::Ambient {
        lines = lines.push(ambient_choice(app));
    }
    for spec in sound_params::SPECS.iter().filter(|s| s.group == group) {
        let param = spec.param;
        let (min, max) = spec.range(kind);
        lines = lines.push(slider_row(
            spec.label,
            spec.unit,
            sound_params::get(&app.settings.sound, param),
            min..=max,
            spec.step,
            spec.help,
            move |v| Message::Sound(SoundEdit::Param(param, v)),
        ));
    }
    lines.into()
}

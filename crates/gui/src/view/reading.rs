// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The step that reads the picture: the frame with what was found and marked on it, the form that says what the
//! selection is, the layouts, and the reading of the whole video.

use flight_replay_core::display::{clock, clock_tenths};
use flight_replay_core::screen::{DEFAULT_PROFILE, FieldValue, PixelRect, ReadOptions, Setup};
use flight_replay_core::telemetry::format_reading;
use iced::widget::canvas::Canvas;
use iced::widget::{column, container, pick_list, row, slider, space, stack, text, text_input};
use iced::{Alignment, Element, Length};

use super::marks::{Backdrop, Marks};
use super::widgets::{
    action, bullet, good, hint, labeled, page, problem, progress, secondary, section,
};
use crate::app::FlightReplay;
use crate::message::{DataMessage, Message, ReadingMessage};
use crate::reading::{Choice, ReadingScreen, SoundValue, choices, label_of, sound_values};
use crate::state::{Confirmation, Telemetry};
use crate::wizard::{Context, OsdReading};

/// The widest the frame is shown, in pixels of the window.
const SHOWN_WIDTH: f32 = 1040.0;

fn send(message: ReadingMessage) -> Message {
    Message::Reading(message)
}

pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let screen = &app.reading;
    let values = read_now(screen);
    let mut items = vec![if screen.kept {
        good(
            "What you marked before is still here. Check that the values on the picture are right.",
        )
    } else {
        hint(
            "Show the program where the values are: choose one below, click it on the picture (or drag over it) and type what it shows. The program learns the characters and remembers them for the next flight.",
        )
    }];
    if let Some(failure) = &screen.failure {
        items.push(problem(failure.clone()));
    }
    items.push(section("Profile", profile(screen)));
    if let Some(setup) = &screen.setup {
        items.push(section("What the motor sound follows", reading(app, setup)));
    }
    items.push(section("Picture", picture(app, &values)));
    items.push(section("Selected value", form(screen)));
    items.push(section("Values of this layout", marked(screen, values)));
    page(items).into()
}

/// A profile in the list, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProfileChoice(Option<String>);

impl std::fmt::Display for ProfileChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or(DEFAULT_PROFILE))
    }
}

/// The profile in use, and making another. The marks are saved in it as they are made, so there is no Save.
fn profile(screen: &ReadingScreen) -> Element<'_, Message> {
    let choices: Vec<ProfileChoice> = std::iter::once(None)
        .chain(screen.profiles.iter().cloned().map(Some))
        .map(ProfileChoice)
        .collect();
    let mut line = row![pick_list(
        choices,
        Some(ProfileChoice(screen.profile.clone())),
        |choice| send(ReadingMessage::Profile(choice.0))
    )]
    .spacing(8)
    .align_y(Alignment::Center);
    // The default one is always there: what is marked in it can be forgotten, below.
    if screen.profile.is_some() {
        line = line.push(secondary(
            "Delete…",
            Some(Message::Ask(Confirmation::DeleteProfile)),
        ));
    }
    let can_make = screen.new_profile().is_some() && screen.setup.is_some();
    let make = |copy| can_make.then_some(send(ReadingMessage::NewProfile { copy }));
    line = line
        .push(space::horizontal())
        .push(
            text_input("Name of a new profile", &screen.profile_name)
                .on_input(|name| send(ReadingMessage::ProfileName(name)))
                .width(Length::Fixed(220.0)),
        )
        .push(secondary("New, empty", make(false)))
        .push(secondary("Copy this one", make(true)));
    let mut items = column![line].spacing(6);
    if !screen.profile_name.trim().is_empty() && !can_make {
        items = items.push(hint(if screen.profile_is_taken() {
            "There is a profile with this name already."
        } else {
            "A name has up to 40 letters, digits, spaces, hyphens, underscores or parentheses."
        }));
    }
    items.into()
}

/// A marked value on the frame shown: where it is, its column, and what it reads.
type Value = (PixelRect, String, String);

fn read_now(screen: &ReadingScreen) -> Vec<Value> {
    let (Some(setup), Some(shot)) = (&screen.setup, &screen.shot) else {
        return Vec::new();
    };
    setup.segments[setup.segment_at(shot.time_s)]
        .fields
        .iter()
        .map(|field| {
            let value = field
                .read(&shot.gray, &setup.grid, setup.models(field))
                .map_or_else(
                    || "not readable here".to_owned(),
                    |reading| match reading.value {
                        FieldValue::Number(n) => format_reading(&field.key, n),
                        FieldValue::Text(t) => t,
                    },
                );
            (field.area.pixels(&setup.grid), field.key.clone(), value)
        })
        .collect()
}

fn picture<'a>(app: &'a FlightReplay, values: &[Value]) -> Element<'a, Message> {
    let screen = &app.reading;
    let Some(footage) = &app.footage else {
        return hint("Open a video.");
    };
    let time = row![
        text(clock_tenths(screen.time_s)).width(Length::Fixed(60.0)),
        slider(0.0..=footage.last_frame_s().max(0.1), screen.time_s, |t| {
            send(ReadingMessage::Time(t))
        })
        .step(0.1)
        .on_release(send(ReadingMessage::TimeReleased)),
        text(clock_tenths(footage.info().duration_s)).width(Length::Fixed(60.0)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let (Some(shot), Some(setup)) = (&screen.shot, &screen.setup) else {
        return column![hint("Making the picture…"), time].spacing(8).into();
    };
    let size = (shot.gray.width, shot.gray.height);
    let scale = (SHOWN_WIDTH / size.0 as f32).min(1.0);
    let marks = Marks {
        size,
        found: setup
            .grid
            .elements(&shot.gray)
            .into_iter()
            .map(|e| setup.grid.pixels(e))
            .collect(),
        marked: values
            .iter()
            .map(|(area, _, value)| (*area, value.clone()))
            .collect(),
        selection: screen.selection,
    };
    let (width, height) = (
        Length::Fixed(size.0 as f32 * scale),
        Length::Fixed(size.1 as f32 * scale),
    );
    let backdrop = Backdrop {
        picture: shot.handle.clone(),
        size,
    };
    let frame = stack![
        Canvas::new(backdrop).width(width).height(height),
        Canvas::new(marks).width(width).height(height),
    ];
    column![frame, time].spacing(8).into()
}

fn form(screen: &ReadingScreen) -> Element<'_, Message> {
    let selected = screen.selection.is_some();
    let resize = |label: &'static str, left, right| {
        action(
            label,
            selected.then_some(send(ReadingMessage::Resize(left, right))),
        )
    };
    let mut items = column![
        hint(if selected {
            "The pink box is selected. It must cover the value: its digits, not the icon beside it. Leave room for more digits where the number can grow."
        } else {
            "Nothing is selected. Click a yellow box on the picture, or drag over a value."
        }),
        row![
            resize("Wider to the left", 1, 0),
            resize("Narrower from the left", -1, 0),
            resize("Narrower from the right", 0, -1),
            resize("Wider to the right", 0, 1),
        ]
        .spacing(8),
        labeled(
            "This is",
            pick_list(choices(), screen.choice.clone(), |c| {
                send(ReadingMessage::Choice(c))
            })
            .placeholder("Choose…")
        ),
    ]
    .spacing(8);
    if screen.choice == Some(Choice::Custom) {
        items = items.push(labeled(
            "Name",
            text_input("motor temperature", &screen.custom_name)
                .on_input(|s| send(ReadingMessage::CustomName(s))),
        ));
    }
    items = items.push(labeled(
        "It shows",
        text_input(
            "exactly what is in the box, with its unit, such as 3.78 or 7.6V",
            &screen.typed,
        )
        .on_input(|s| send(ReadingMessage::Typed(s)))
        .on_submit(send(ReadingMessage::Add)),
    ));
    items = items.push(action(
        "Add this value",
        (selected && screen.key().is_some()).then_some(send(ReadingMessage::Add)),
    ));
    if let Some(error) = &screen.error {
        items = items.push(problem(error.clone()));
    }
    items.into()
}

fn marked(screen: &ReadingScreen, values: Vec<Value>) -> Element<'_, Message> {
    let Some(setup) = &screen.setup else {
        return hint("Waiting for the picture.");
    };
    let mut items = column![].spacing(6);
    let current = setup.segment_at(screen.time_s);
    for (index, segment) in setup.segments.iter().enumerate() {
        let here = if index == current { " (shown)" } else { "" };
        items = items.push(hint(format!(
            "Layout {} from {}, values marked: {}{here}",
            index + 1,
            clock(segment.start_s),
            segment.fields.len()
        )));
    }
    items = items.push(
        row![
            action(
                "New layout from this time",
                Some(send(ReadingMessage::NewLayout))
            ),
            action(
                "Remove the layout shown",
                (current > 0).then_some(send(ReadingMessage::RemoveLayout))
            ),
        ]
        .spacing(8),
    );
    for (_, key, value) in values {
        items = items.push(
            row![
                text(label_of(&key)).width(Length::Fixed(360.0)),
                text(value).width(Length::Fixed(140.0)),
                action("Remove", Some(send(ReadingMessage::Remove(key)))),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    items
        .push(bullet(
            "Add a value again to teach it more: a value of the same kind replaces the box and keeps what was learned.",
        ))
        .push(action(
            "Forget everything marked",
            Some(send(ReadingMessage::Forget)),
        ))
        .into()
}

/// What takes the place of Next on this step: the button that is pressed anyway is the one that reads the video, so
/// that it cannot be forgotten. Going on without the sound has a button of its own.
pub fn way_on<'a>(app: &'a FlightReplay, ctx: &Context) -> Element<'a, Message> {
    let skip = secondary("Skip, no motor sound", Some(send(ReadingMessage::Skip)));
    let why = hint(ctx.reading.left_to_do().unwrap_or_default());
    let line = match (&app.reading.run, ctx.reading) {
        (Some(run), _) => progress(
            "Reading the video",
            run.share,
            Some(send(ReadingMessage::Cancel)),
        ),
        (None, OsdReading::Marked) => row![
            skip,
            action(
                "Read the video and continue",
                Some(send(ReadingMessage::Start))
            ),
        ],
        (None, OsdReading::Done) => row![action("Next", Some(Message::Next))],
        (None, _) => row![why, skip, action("Next", None)],
    };
    line.spacing(12).align_y(Alignment::Center).into()
}

/// What the sound asks for, what is still to be learned, and what came of reading the video. It
/// is at the top, so that a user with the marks of another flight finds all there is to do without scrolling.
fn reading<'a>(app: &'a FlightReplay, setup: &'a Setup) -> Element<'a, Message> {
    let screen = &app.reading;
    let mut items = column![].spacing(8);
    let values = sound_values(&app.settings.sound.columns, setup);
    let no_throttle = values.iter().any(|value| value.needed && !value.marked);
    for value in &values {
        items = items.push(sound_value(screen, value));
    }
    items = items.push(hint(
        "Any other value can be marked too, for the flight data: altitude, distance, position…",
    ));
    let missing = setup.missing_digits();
    for (font, digits) in [("the OSD", missing.osd), ("the goggles", missing.goggles)] {
        if digits.is_empty() {
            continue;
        }
        let list: String = digits.iter().collect();
        items = items.push(problem(format!(
            "Digits of {font} not learned yet: {list}. Values that show them are left out or may be read wrong. Go to a time where a value shows them, and add that value again."
        )));
    }
    if app.telemetry_from_picture() {
        items = items.push(what_was_read(app));
    }
    let rate = pick_list(
        ReadOptions::RATES,
        Some(app.preferences.reading_rate),
        |rate| send(ReadingMessage::Rate(rate)),
    );
    let mut options = row![rate, hint("readings a second")]
        .spacing(10)
        .align_y(Alignment::Center);
    // Without the throttle there is no sound to go on to, but the rest can still be read.
    if setup.has_fields() && no_throttle && screen.run.is_none() {
        options = options.push(secondary(
            "Read only for the flight data",
            Some(send(ReadingMessage::Start)),
        ));
    }
    items.push(options).into()
}

/// One value the sound follows: whether it is marked, and the button that starts marking it.
fn sound_value<'a>(screen: &ReadingScreen, value: &SoundValue) -> Element<'a, Message> {
    let choice = Choice::column(&value.key);
    let chosen = screen.choice.as_ref() == Some(&choice);
    let status = if chosen {
        text(if screen.selection.is_some() {
            "Now type what it shows"
        } else {
            "Now click it on the picture"
        })
        .into()
    } else if value.marked {
        good("Marked")
    } else if value.needed {
        problem("Needed")
    } else {
        hint("Optional")
    };
    row![
        text(label_of(&value.key)).width(Length::Fixed(340.0)),
        container(hint(format!("for {}", value.gives))).width(Length::Fixed(320.0)),
        container(status).width(Length::Fixed(200.0)),
        secondary(
            if value.marked {
                "Mark again"
            } else {
                "Mark it"
            },
            Some(send(ReadingMessage::Choice(choice)))
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

/// The video was read: what that gives.
fn what_was_read(app: &FlightReplay) -> Element<'_, Message> {
    let mut items = column![if app.reading.changed {
        hint("The video was read, but not with what you changed since.")
    } else {
        good("The video was read.")
    }]
    .spacing(8);
    if let Some(Telemetry {
        signals: Err(error),
        ..
    }) = &app.telemetry
    {
        items = items.push(problem(error.clone()));
    }
    items
        .push(secondary(
            "See the flight data",
            Some(Message::Data(DataMessage::Open)),
        ))
        .into()
}

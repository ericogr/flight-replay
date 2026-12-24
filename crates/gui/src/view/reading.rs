// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The screen that reads the picture: the frame with what was found and marked on it, the form that says what the
//! selection is, the layouts, and the reading of the whole video.

use flight_replay_core::display::{clock, clock_tenths};
use flight_replay_core::screen::{FieldValue, PixelRect, ReadOptions, Setup};
use flight_replay_core::telemetry::format_reading;
use iced::widget::canvas::Canvas;
use iced::widget::{column, pick_list, progress_bar, row, slider, stack, text, text_input};
use iced::{Alignment, Element, Length};

use super::marks::{Backdrop, Marks};
use super::widgets::{action, bullet, hint, labeled, page, problem, section};
use crate::app::FlightReplay;
use crate::message::{Message, ReadingMessage};
use crate::reading::{Choice, ReadingScreen, choices, label_of};

/// The widest the frame is shown, in pixels of the window.
const SHOWN_WIDTH: f32 = 1040.0;

fn send(message: ReadingMessage) -> Message {
    Message::Reading(message)
}

pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let screen = &app.reading;
    let values = read_now(screen);
    page(vec![
        hint(
            "Say what each value on the picture is, and type what it shows. Click a yellow box, or drag over the value. The program learns the characters from what you type, then reads the whole video.",
        ),
        section("Picture", picture(app, &values)),
        section("Selected value", form(screen)),
        section("Values of this layout", marked(screen, values)),
        section("Read the video", run(screen)),
    ])
    .into()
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
            "Nothing is selected."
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

fn run(screen: &ReadingScreen) -> Element<'_, Message> {
    if let Some(run) = &screen.run {
        return column![
            progress_bar(0.0..=1.0, run.share),
            action("Cancel", Some(send(ReadingMessage::Cancel))),
        ]
        .spacing(8)
        .into();
    }
    let rate = screen.options.rate as u32;
    let marked = screen.setup.as_ref().is_some_and(Setup::has_fields);
    column![
        labeled(
            "Readings a second",
            pick_list(ReadOptions::RATES, Some(rate), |r| {
                send(ReadingMessage::Rate(r))
            })
        ),
        action(
            "Read the whole video",
            marked.then_some(send(ReadingMessage::Start))
        ),
    ]
    .spacing(8)
    .into()
}

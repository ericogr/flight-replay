// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Small pieces shared by the views.

use std::path::Path;

use iced::widget::{
    Column, Row, button, column, container, progress_bar, row, slider, text, text_input, tooltip,
};
use iced::{Alignment, Element, Length, Theme};

use flight_replay_core::paths::file_name;

use crate::app::FlightReplay;
use crate::message::{Message, ReadingMessage};

/// The width of the label of a control, so that the controls of a section line up.
const LABEL_WIDTH: f32 = 190.0;

/// The width of a box where a number is typed.
const NUMBER_WIDTH: f32 = 120.0;

/// The width of the bar that shows how far some work has come, beside its Cancel button.
const PROGRESS_WIDTH: f32 = 260.0;

/// What the screens say while the video encoders are being tried.
pub const CHECKING_ENCODERS: &str = "Checking which video encoders work…";

/// What the screens say when no video encoder works.
pub const NO_ENCODER: &str = "No video encoder works. FFmpeg needs libx264 or a hardware encoder.";

/// A titled block of controls.
pub fn section<'a>(
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(column![text(title).size(18), content.into()].spacing(10))
        .padding(14)
        .width(Length::Fill)
        .style(container::rounded_box)
        .into()
}

/// A line of secondary text.
pub fn hint<'a>(content: impl Into<String>) -> Element<'a, Message> {
    text(content.into()).size(13).style(text::secondary).into()
}

/// A line of secondary text with a bullet: one item of a list of warnings.
pub fn bullet<'a>(content: impl std::fmt::Display) -> Element<'a, Message> {
    hint(format!("• {content}"))
}

/// A line of text that reports a problem.
pub fn problem<'a>(content: impl Into<String>) -> Element<'a, Message> {
    text(content.into())
        .style(|theme: &Theme| text::Style {
            color: Some(theme.extended_palette().danger.strong.color),
        })
        .into()
}

/// A line of text that reports success.
pub fn good<'a>(content: impl Into<String>) -> Element<'a, Message> {
    text(content.into())
        .style(|theme: &Theme| text::Style {
            color: Some(theme.extended_palette().success.strong.color),
        })
        .into()
}

/// A label on the left and a control on the right.
pub fn labeled<'a>(label: &'a str, control: impl Into<Element<'a, Message>>) -> Row<'a, Message> {
    row![
        text(label).width(Length::Fixed(LABEL_WIDTH)),
        control.into()
    ]
    .spacing(10)
    .align_y(Alignment::Center)
}

/// A slider with its label, the value and a tooltip.
pub fn slider_row<'a>(
    label: &'a str,
    unit: &'a str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    help: &'a str,
    on_change: impl Fn(f64) -> Message + 'a,
) -> Element<'a, Message> {
    let decimals = if step >= 1.0 {
        0
    } else if step >= 0.1 {
        1
    } else if step >= 0.01 {
        2
    } else {
        3
    };
    let line = row![
        text(label).width(Length::Fixed(LABEL_WIDTH)),
        slider(range, value, on_change)
            .step(step)
            .width(Length::Fill),
        text(format!("{value:.decimals$} {unit}")).width(Length::Fixed(90.0)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    tooltip(line, tip(help), tooltip::Position::Top).into()
}

/// The box of a tooltip.
fn tip<'a>(content: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    container(text(content).size(13))
        .padding(6)
        .style(container::rounded_box)
        .into()
}

/// A box where a number is typed, with `placeholder` shown while it is empty.
pub fn number_input<'a>(
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .on_input(on_input)
        .width(Length::Fixed(NUMBER_WIDTH))
        .into()
}

/// A button, or the same button greyed out.
pub fn action<'a>(
    label: impl text::IntoFragment<'a>,
    message: Option<Message>,
) -> Element<'a, Message> {
    button(text(label)).on_press_maybe(message).into()
}

/// A button that stands back beside the main one of its place, or the same button greyed out.
pub fn secondary<'a>(
    label: impl text::IntoFragment<'a>,
    message: Option<Message>,
) -> Element<'a, Message> {
    button(text(label))
        .on_press_maybe(message)
        .style(button::secondary)
        .into()
}

/// One of several answers, of which the one in use stands out.
pub fn answer<'a>(
    label: impl text::IntoFragment<'a>,
    in_use: bool,
    message: Message,
) -> Element<'a, Message> {
    if in_use {
        action(label, Some(message))
    } else {
        secondary(label, Some(message))
    }
}

/// How far some work has come and the way to stop it, in the place of the button that started it. `cancel` is `None`
/// while it is stopping.
pub fn progress<'a>(what: &str, share: f32, cancel: Option<Message>) -> Row<'a, Message> {
    row![
        text(format!("{what}: {:.0} %", f64::from(share) * 100.0)),
        progress_bar(0.0..=1.0, share).length(PROGRESS_WIDTH),
        secondary("Cancel", cancel),
    ]
}

/// A path for showing: its name, with the folder in the tooltip.
pub fn path_text<'a>(path: &Path) -> Element<'a, Message> {
    tooltip(
        text(file_name(path)),
        tip(path.display().to_string()),
        tooltip::Position::Bottom,
    )
    .into()
}

/// The way out for a user with no `.osd` file who has the OSD in the picture, and did not say so on the Input step.
pub fn offer_to_read<'a>(app: &FlightReplay) -> Element<'a, Message> {
    column![
        hint("Is the OSD already in the picture, as a Caddx Ascent records it? Then the program can read its values from there."),
        action(
            "Read the OSD from the picture",
            app.tools()
                .is_some()
                .then_some(Message::Reading(ReadingMessage::Open)),
        ),
    ]
    .spacing(6)
    .into()
}

/// A column with the usual spacing of a step.
pub fn page(items: Vec<Element<'_, Message>>) -> Column<'_, Message> {
    Column::with_children(items).spacing(14).width(Length::Fill)
}

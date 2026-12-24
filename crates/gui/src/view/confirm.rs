// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The question the window asks before it does what cannot be undone, drawn over the whole window. The rest is
//! dimmed and cannot be clicked until the question is answered; a click on the dimmed part, or Escape, answers no,
//! and Enter answers yes.

use flight_replay_core::screen::DEFAULT_PROFILE;
use iced::widget::{
    button, center, column, container, mouse_area, opaque, row, space, stack, text,
};
use iced::{Border, Color, Element, Length, Theme};

use super::widgets::hint;
use crate::app::FlightReplay;
use crate::message::Message;
use crate::state::Confirmation;

/// The widest the box of the question is, in pixels.
const WIDTH: f32 = 480.0;

/// What a question says: its title, what it explains, and the words of its two buttons (no, then yes).
struct Wording {
    title: String,
    lines: Vec<&'static str>,
    keep: &'static str,
    go: &'static str,
}

/// `page` with the question over it.
pub fn over<'a>(
    app: &'a FlightReplay,
    page: Element<'a, Message>,
    question: Confirmation,
) -> Element<'a, Message> {
    let wording = wording(app, question);
    let mut body = column![text(wording.title).size(20)].spacing(10);
    for line in wording.lines {
        body = body.push(hint(line));
    }
    let buttons = row![
        space::horizontal(),
        button(text(wording.keep))
            .on_press(Message::Declined)
            .style(button::secondary),
        button(text(wording.go))
            .on_press(Message::Confirmed)
            .style(button::danger),
    ]
    .spacing(8);
    let dialog = container(body.push(buttons))
        .padding(20)
        .max_width(WIDTH)
        .style(dialog_style);
    let backdrop = mouse_area(
        center(opaque(dialog))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(backdrop_style),
    )
    .on_press(Message::Declined);
    stack![page, opaque(backdrop)].into()
}

/// The words of each question. They say what is lost, so that the user knows what the yes does.
fn wording(app: &FlightReplay, question: Confirmation) -> Wording {
    let queue = app.queue.running;
    match question {
        Confirmation::CloseWhileWorking => {
            let mut lines = Vec::new();
            if app.is_rendering() {
                lines.push("A render is running. Closing stops it, and the video it was writing is deleted.");
                if queue {
                    lines.push("The videos of the queue that are left are not rendered.");
                }
            }
            if app.is_installing() {
                lines.push("FFmpeg is being installed. Closing stops the install, and what was downloaded is deleted.");
            }
            if app.reading.run.is_some() {
                lines.push("The video is being read from the picture. Closing stops it.");
            }
            Wording {
                title: "Close Flight Replay?".to_owned(),
                lines,
                keep: "Keep working",
                go: "Stop and close",
            }
        }
        Confirmation::StopRender => Wording {
            title: "Stop the render?".to_owned(),
            lines: if queue {
                vec![
                    "The video it was writing is deleted.",
                    "The queue stops too: the videos after this one are not rendered. Those already saved stay.",
                ]
            } else {
                vec!["The video it was writing is deleted."]
            },
            keep: "Keep rendering",
            go: "Stop the render",
        },
        Confirmation::StopInstall => Wording {
            title: "Stop the install of FFmpeg?".to_owned(),
            lines: vec![
                "What was downloaded is deleted, and an install started later downloads it all again.",
            ],
            keep: "Keep installing",
            go: "Stop the install",
        },
        Confirmation::DeleteProfile => Wording {
            title: format!(
                "Delete the profile \"{}\"?",
                app.reading.profile.as_deref().unwrap_or(DEFAULT_PROFILE)
            ),
            lines: vec![
                "The values marked in it, and the characters it learned, are forgotten. This cannot be undone.",
            ],
            keep: "Keep the profile",
            go: "Delete it",
        },
        Confirmation::ResetAll => Wording {
            title: "Reset all settings?".to_owned(),
            lines: vec![
                "The FFmpeg folder, the font, the colour scheme, the saved sounds and every choice of the steps are forgotten. This cannot be undone.",
                "The video and the files that are open stay as they are.",
            ],
            keep: "Keep the settings",
            go: "Yes, reset everything",
        },
    }
}

/// The box of the question: the colour of the window, with a border, so that it stands out of the dimmed page.
fn dialog_style(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style {
        background: Some(palette.background.base.color.into()),
        text_color: Some(palette.background.base.text),
        border: Border {
            width: 1.0,
            radius: 8.0.into(),
            color: palette.background.strong.color,
        },
        ..container::Style::default()
    }
}

/// The veil over the page while a question is open.
fn backdrop_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(
            Color {
                a: 0.6,
                ..Color::BLACK
            }
            .into(),
        ),
        ..container::Style::default()
    }
}

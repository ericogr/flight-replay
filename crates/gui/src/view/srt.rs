// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

use flight_replay_core::srt::SrtField;
use iced::Element;
use iced::widget::{checkbox, column};

use super::preview_view::{picture_controls, preview_block};
use super::widgets::{hint, page, section, slider_row};
use crate::app::FlightReplay;
use crate::message::{Message, SrtEdit};

pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let reason = app.availability().srt;
    let toggle = checkbox(app.draw_srt_on())
        .label("Draw the SRT data on the video")
        .on_toggle_maybe(reason.is_none().then_some(Message::DrawSrt));
    let s = &app.settings.srt;

    let fields = column(SrtField::ALL.map(|field| field_checkbox(app, field))).spacing(6);

    let layout = column![
        slider_row(
            "Horizontal position",
            "%",
            f64::from(s.position_percent.0),
            0.0..=100.0,
            0.5,
            "Percent of the width of the video.",
            |v| { Message::Srt(SrtEdit::PositionX(v as f32)) }
        ),
        slider_row(
            "Vertical position",
            "%",
            f64::from(s.position_percent.1),
            0.0..=100.0,
            0.5,
            "Percent of the height of the video.",
            |v| { Message::Srt(SrtEdit::PositionY(v as f32)) }
        ),
        slider_row(
            "Text size",
            "px",
            f64::from(s.scale),
            10.0..=100.0,
            1.0,
            "Height of the text on a 1080p video. It scales with the video.",
            |v| { Message::Srt(SrtEdit::Scale(v as f32)) }
        ),
    ]
    .spacing(8);

    let mut items = vec![toggle.into()];
    if let Some(reason) = reason {
        items.push(hint(format!(
            "{reason} Go back to the Input step to choose one, or go on: the video is then rendered without the SRT data."
        )));
    }
    items.push(section(
        "Preview",
        column![
            preview_block(app, false),
            picture_controls(app, "the SRT data")
        ]
        .spacing(10),
    ));
    items.push(section(
        "Fields",
        column![
            hint(
                "The goggles write two kinds of SRT line. The temperatures and the signal to noise ratio are only in \
                 the newer, diagnostic one; the signal, bitrate, distance and batteries only in the other. A field \
                 the file does not hold is left out."
            ),
            fields
        ]
        .spacing(8),
    ));
    items.push(section("Position and size", layout));
    page(items).into()
}

/// The checkbox of one field. A field the `.srt` file does not hold is greyed out, unticked and says so, since drawing
/// it would show nothing and a tick would look as if it were fixed on; the choice is kept in the settings, for the
/// next file.
fn field_checkbox(app: &FlightReplay, field: SrtField) -> Element<'_, Message> {
    let present = app
        .srt
        .as_ref()
        .is_none_or(|srt| srt.fields.contains(&field));
    let label = if present {
        field.label().to_owned()
    } else {
        format!("{} (not in this SRT file)", field.label())
    };
    checkbox(present && app.settings.srt.is_on(field))
        .label(label)
        .on_toggle_maybe(present.then_some(move |on| Message::Srt(SrtEdit::Field(field, on))))
        .into()
}

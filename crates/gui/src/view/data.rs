// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The screen of the flight data.

use flight_replay_core::display::clock;
use flight_replay_core::telemetry::catalog::KEY_ALTITUDE_M;
use flight_replay_core::telemetry::{
    Highlight, LOW_COVERAGE_PCT, Summary, format_reading, format_value,
};
use iced::widget::{checkbox, column, pick_list, row, text};
use iced::{Element, Length};

use super::plot;
use super::widgets::{action, bullet, good, hint, page, problem, section};
use crate::app::FlightReplay;
use crate::message::{DataMessage, Message, ReadingMessage};
use crate::reading::label_of;

pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let Some(summary) = &app.data.summary else {
        return hint("There is no telemetry.");
    };
    let mut blocks = vec![
        section("Flight", highlights(summary)),
        section("Graphs", graphs(app, summary)),
        section("Track", plot::track(&summary.track)),
    ];
    if app.telemetry_from_picture() {
        blocks.push(section("Reading of the picture", reading(app)));
    }
    blocks.push(section("Export", export(app)));
    page(blocks).into()
}

fn line<'a>(label: impl text::IntoFragment<'a>, value: String) -> Element<'a, Message> {
    row![text(label).width(Length::Fixed(220.0)), text(value)]
        .spacing(10)
        .into()
}

fn highlight(h: &Highlight) -> Element<'_, Message> {
    let value = match h.value {
        Some(value) => format!(
            "{} {}",
            format_value((value * 100.0).round() / 100.0),
            h.unit
        ),
        None => "not in the recording".to_owned(),
    };
    let value = if h.is_doubtful() {
        format!("{value} (read in only {:.0} % of the time)", h.coverage_pct)
    } else {
        value
    };
    line(h.label, value)
}

fn highlights(summary: &Summary) -> Element<'_, Message> {
    let mut items = column![line("Length of the telemetry", clock(summary.duration_s))].spacing(4);
    for h in &summary.highlights {
        items = items.push(highlight(h));
    }
    for (mode, seconds) in &summary.flight_modes {
        items = items.push(line(format!("Time in {mode}"), clock(*seconds)));
    }
    items.into()
}

/// A signal as it is offered in the list of graphs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Offered(String);

impl std::fmt::Display for Offered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&label_of(&self.0))
    }
}

fn graphs<'a>(app: &'a FlightReplay, summary: &'a Summary) -> Element<'a, Message> {
    let offered: Vec<Offered> = summary
        .signals
        .iter()
        .map(|s| Offered(s.key.clone()))
        .collect();
    // The altitude is shown until another signal is chosen.
    let shown = app
        .data
        .signal
        .as_ref()
        .map_or(KEY_ALTITUDE_M, String::as_str);
    let shown = summary
        .signals
        .iter()
        .find(|s| s.key == shown)
        .or_else(|| summary.signals.first());
    let Some(shown) = shown else {
        return hint("No numbers to draw.");
    };
    let stats = shown.series.stats;
    column![
        pick_list(offered, Some(Offered(shown.key.clone())), |o| {
            Message::Data(DataMessage::Signal(o.0))
        }),
        plot::graph(&shown.series),
        hint(format!(
            "From {} to {}, mean {}. Read in {:.0} % of the time.",
            format_reading(&shown.key, stats.min),
            format_reading(&shown.key, stats.max),
            format_reading(&shown.key, stats.mean),
            stats.coverage_pct()
        )),
    ]
    .spacing(6)
    .into()
}

fn reading(app: &FlightReplay) -> Element<'_, Message> {
    let mut items = column![].spacing(4);
    if let Some(report) = &app.picture {
        for field in &report.coverage {
            let share = 100.0 * field.read as f64 / field.total.max(1) as f64;
            let what = format!(
                "{}: read in {share:.0} % of the frames",
                label_of(&field.key)
            );
            items = items.push(if share < LOW_COVERAGE_PCT {
                problem(what)
            } else {
                hint(what)
            });
        }
        for lost in &report.lost {
            items = items.push(bullet(format!(
                "From {} to {} most values were not where they were marked: a new layout may start there.",
                clock(lost.start_s),
                clock(lost.end_s)
            )));
        }
    }
    column![
        items,
        action(
            "Change what is read…",
            Some(Message::Reading(ReadingMessage::Open))
        )
    ]
    .spacing(8)
    .into()
}

fn export(app: &FlightReplay) -> Element<'_, Message> {
    let mut items = column![
        hint("A row for each instant, a column for each value. What was not read is left empty."),
        checkbox(app.data.without_gps)
            .label("Leave out the GPS positions, which show where you fly")
            .on_toggle(|on| Message::Data(DataMessage::WithoutGps(on))),
        action(
            "Export as CSV…",
            (!app.dialog.is_open()).then_some(Message::Data(DataMessage::Export))
        ),
    ]
    .spacing(8);
    match &app.data.exported {
        Some(Ok(path)) => items = items.push(good(format!("Saved to {}.", path.display()))),
        Some(Err(error)) => {
            items = items.push(problem(format!("The CSV could not be saved: {error}")));
        }
        None => {}
    }
    items.into()
}

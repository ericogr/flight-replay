// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The graph of a signal over time and the track flown.

use flight_replay_core::telemetry::Series;
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke};
use iced::{Element, Length, Point, Rectangle, Renderer, Theme, mouse};

use crate::message::Message;

/// Room around a drawing, so that its line is not cut at the edge.
const MARGIN: f32 = 6.0;

/// A line through points given from 0 to 1, with `y` upwards.
struct Line {
    points: Vec<(f32, f32)>,
    /// Keep the same scale both ways, as a map needs.
    square: bool,
}

impl canvas::Program<Message> for Line {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (mut width, mut height) = (bounds.width - 2.0 * MARGIN, bounds.height - 2.0 * MARGIN);
        if self.square {
            (width, height) = (width.min(height), width.min(height));
        }
        let path = Path::new(|path| {
            for (i, &(x, y)) in self.points.iter().enumerate() {
                let point = Point::new(MARGIN + x * width, MARGIN + (1.0 - y) * height);
                if i == 0 {
                    path.move_to(point);
                } else {
                    path.line_to(point);
                }
            }
        });
        let color = theme.palette().primary;
        frame.stroke(&path, Stroke::default().with_color(color).with_width(1.5));
        vec![frame.into_geometry()]
    }
}

/// Places a value from `low` to `high` on 0 to 1.
fn share(value: f64, low: f64, high: f64) -> f32 {
    if high > low {
        ((value - low) / (high - low)) as f32
    } else {
        0.5
    }
}

/// The most points drawn: more than the pixels across add nothing.
const MAX_POINTS: usize = 2000;

/// The graph of a series.
pub fn graph<'a>(series: &Series) -> Element<'a, Message> {
    let step = series.times.len().div_ceil(MAX_POINTS).max(1);
    let end = series.times.last().copied().unwrap_or(0.0);
    let (low, high) = (series.stats.min, series.stats.max);
    let points = series
        .times
        .iter()
        .zip(&series.values)
        .step_by(step)
        .map(|(&t, &v)| (share(t, 0.0, end), share(v, low, high)))
        .collect();
    Canvas::new(Line {
        points,
        square: false,
    })
    .width(Length::Fill)
    .height(Length::Fixed(180.0))
    .into()
}

/// The track of GPS positions, north up, with the same scale across and up.
pub fn track<'a>(positions: &[(f64, f64)]) -> Element<'a, Message> {
    let Some(&(first_lat, _)) = positions.first() else {
        return iced::widget::text("No GPS positions.").into();
    };
    // A degree of longitude is shorter than one of latitude, away from the equator.
    let narrowing = first_lat.to_radians().cos();
    let flat: Vec<(f64, f64)> = positions
        .iter()
        .map(|&(lat, lon)| (lon * narrowing, lat))
        .collect();
    let low = flat
        .iter()
        .fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let high = flat
        .iter()
        .fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    let span = (high.0 - low.0).max(high.1 - low.1);
    let step = flat.len().div_ceil(MAX_POINTS).max(1);
    let points = flat
        .iter()
        .step_by(step)
        .map(|p| {
            (
                share(p.0, low.0, low.0 + span),
                share(p.1, low.1, low.1 + span),
            )
        })
        .collect();
    Canvas::new(Line {
        points,
        square: true,
    })
    .width(Length::Fixed(360.0))
    .height(Length::Fixed(360.0))
    .into()
}

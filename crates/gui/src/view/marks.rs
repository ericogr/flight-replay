// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The frame on the screen that reads the picture, what is marked on it, and the mouse on it.
//!
//! The frame is drawn by a canvas too rather than by an image widget: the window may give it less room than asked
//! for, and the picture, the boxes and the mouse must then shrink by the same amount. It has a layer of its own under
//! the boxes, because a layer paints its images over its lines.

use flight_replay_core::screen::PixelRect;
use iced::widget::canvas::{self, Action, Frame, Geometry, Stroke};
use iced::widget::image::Handle;
use iced::{Color, Event, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::message::{Message, ReadingMessage};

const FOUND: Color = Color::from_rgb(1.0, 0.85, 0.2);
const MARKED: Color = Color::from_rgb(0.2, 1.0, 0.4);
const SELECTED: Color = Color::from_rgb(1.0, 0.3, 0.9);

/// The frame itself.
pub struct Backdrop {
    pub picture: Handle,
    /// The size of the video, in pixels.
    pub size: (u32, u32),
}

impl canvas::Program<Message> for Backdrop {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let whole = PixelRect {
            x: 0,
            y: 0,
            width: self.size.0,
            height: self.size.1,
        };
        let (at, size) = shown(whole, scale(self.size, bounds.size()));
        frame.draw_image(Rectangle::new(at, size), &self.picture);
        vec![frame.into_geometry()]
    }
}

/// The boxes over the frame.
pub struct Marks {
    /// The size of the video, in pixels.
    pub size: (u32, u32),
    /// What the program found: what a click selects.
    pub found: Vec<PixelRect>,
    /// What the user has marked, with what each reads now.
    pub marked: Vec<(PixelRect, String)>,
    pub selection: Option<PixelRect>,
}

/// How many times its size a video of `size` is drawn in a room of `room`: whole, and no bigger than it is.
fn scale(size: (u32, u32), room: Size) -> f32 {
    (room.width / size.0 as f32)
        .min(room.height / size.1 as f32)
        .min(1.0)
}

fn shown(area: PixelRect, scale: f32) -> (Point, Size) {
    (
        Point::new(area.x as f32 * scale, area.y as f32 * scale),
        Size::new(area.width as f32 * scale, area.height as f32 * scale),
    )
}

/// The rectangle of a drag, in pixels of the video.
fn dragged(from: Point, to: Point, scale: f32) -> PixelRect {
    let at = |v: f32| (v.max(0.0) / scale).round() as u32;
    PixelRect {
        x: at(from.x.min(to.x)),
        y: at(from.y.min(to.y)),
        width: at((from.x - to.x).abs()),
        height: at((from.y - to.y).abs()),
    }
}

/// Where the button was pressed, while it is held.
#[derive(Debug, Default)]
pub struct Drag(Option<Point>);

impl canvas::Program<Message> for Marks {
    type State = Drag;

    fn update(
        &self,
        drag: &mut Drag,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                drag.0 = cursor.position_in(bounds);
                drag.0.map(|_| Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                drag.0.map(|_| Action::request_redraw())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let from = drag.0.take()?;
                let to = cursor.position_from(bounds.position())?;
                let area = dragged(from, to, scale(self.size, bounds.size()));
                Some(
                    Action::publish(Message::Reading(ReadingMessage::Selected(area))).and_capture(),
                )
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        drag: &Drag,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let scale = scale(self.size, bounds.size());
        let mut boxed = |area: PixelRect, color: Color, width: f32| {
            let (at, size) = shown(area, scale);
            frame.stroke_rectangle(
                at,
                size,
                Stroke::default().with_color(color).with_width(width),
            );
        };
        for &area in &self.found {
            boxed(area, FOUND, 1.0);
        }
        for (area, _) in &self.marked {
            boxed(*area, MARKED, 2.0);
        }
        if let Some(area) = self.selection {
            boxed(area, SELECTED, 2.0);
        }
        if let (Some(from), Some(to)) = (drag.0, cursor.position_from(bounds.position())) {
            boxed(dragged(from, to, scale), SELECTED, 1.0);
        }
        for (area, label) in &self.marked {
            let (at, _) = shown(*area, scale);
            frame.fill_text(canvas::Text {
                content: label.clone(),
                position: Point::new(at.x, at.y - 13.0),
                color: MARKED,
                size: 12.0.into(),
                ..canvas::Text::default()
            });
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _drag: &Drag,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_given_less_room_keeps_the_mouse_on_the_picture() {
        let shrunk = scale((1280, 720), Size::new(640.0, 585.0));
        assert!((shrunk - 0.5).abs() < f32::EPSILON);
        assert_eq!(
            dragged(Point::new(50.0, 40.0), Point::new(10.0, 20.0), shrunk),
            PixelRect {
                x: 20,
                y: 40,
                width: 80,
                height: 40
            }
        );
        assert!((scale((640, 360), Size::new(1000.0, 1000.0)) - 1.0).abs() < f32::EPSILON);
    }
}

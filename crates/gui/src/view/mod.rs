// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The views: the frame of the wizard and one module per step.

mod confirm;
mod data;
pub mod input;
mod marks;
mod output;
mod overlay;
mod plot;
mod preview_view;
mod reading;
mod render;
mod settings;
pub mod sound;
mod srt;
mod welcome;
pub mod widgets;

use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Element, Length};

use crate::app::FlightReplay;
use crate::message::{DataMessage, Message};
use crate::wizard::{self, Context, Step};

/// The whole window.
pub fn view(app: &FlightReplay) -> Element<'_, Message> {
    let ctx = app.context();
    let header = column![title_bar(app), step_bar(app, &ctx)].spacing(10);

    let mut notices = column![].spacing(6);
    for (index, notice) in app.notices.iter().enumerate() {
        notices = notices.push(
            row![
                widgets::hint(notice.clone()),
                space::horizontal(),
                button(text("Dismiss").size(12))
                    .on_press(Message::DismissNotice(index))
                    .style(button::text),
            ]
            .spacing(8),
        );
    }

    let body: Element<'_, Message> = if app.settings_screen.open {
        settings::view(app)
    } else if app.data.open {
        data::view(app)
    } else {
        match app.step {
            Step::Welcome => welcome::view(app),
            Step::Input => input::view(app),
            Step::Overlay => overlay::view(app),
            Step::Reading => reading::view(app),
            Step::Srt => srt::view(app),
            Step::Sound => sound::view(app),
            Step::Output => output::view(app),
            Step::Render => render::view(app),
        }
    };

    let column = column![
        header,
        notices,
        scrollable(container(body).padding(iced::Padding::from([0.0, 14.0]))).height(Length::Fill),
        footer(app, &ctx),
    ]
    .spacing(12)
    .padding(16);
    let page = container(column)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    match app.question() {
        Some(question) => confirm::over(app, page, question),
        None => page,
    }
}

/// The name of the program, and the button of the settings screen at the right, where it is in reach from every step.
fn title_bar(app: &FlightReplay) -> Element<'_, Message> {
    let settings = button(text("Settings").size(14))
        .on_press(if app.settings_screen.open {
            Message::CloseSettings
        } else {
            Message::OpenSettings
        })
        .style(if app.settings_screen.open {
            button::primary
        } else {
            button::secondary
        });
    let data = button(text("Flight data").size(14))
        .on_press_maybe(
            (app.telemetry.is_some() && !app.settings_screen.open && !app.is_rendering())
                .then_some(Message::Data(DataMessage::Open)),
        )
        .style(if app.data.open {
            button::primary
        } else {
            button::secondary
        });
    row![
        text(flight_replay_core::APP_NAME).size(26),
        space::horizontal(),
        data,
        settings
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .into()
}

fn step_bar<'a>(app: &'a FlightReplay, ctx: &Context) -> Element<'a, Message> {
    let mut bar = row![].spacing(6);
    for (index, step) in ctx.steps().into_iter().enumerate() {
        // The steps wait while the settings are open: the way back is the Close button.
        let reachable = !app.settings_screen.open
            && !app.data.open
            && !app.is_rendering()
            && wizard::can_go_to(app.step, step, ctx);
        let label = text(format!("{}  {}", index + 1, step.title())).size(14);
        bar = bar.push(
            button(label)
                .on_press_maybe(reachable.then_some(Message::GoTo(step)))
                .style(if step == app.step {
                    button::primary
                } else {
                    button::secondary
                }),
        );
    }
    bar.into()
}

fn footer<'a>(app: &'a FlightReplay, ctx: &Context) -> Element<'a, Message> {
    if app.settings_screen.open {
        return row![
            space::horizontal(),
            button(text("Close")).on_press(Message::CloseSettings)
        ]
        .into();
    }
    if app.data.open {
        return row![
            space::horizontal(),
            button(text("Close")).on_press(Message::Data(DataMessage::Close))
        ]
        .into();
    }
    let busy = app.is_rendering();
    let back = button(text("Back"))
        .on_press_maybe((ctx.previous(app.step).is_some() && !busy).then_some(Message::Back));
    // Where the user has clicked Next so far is where the main button of a step with work to do goes. These steps say
    // what stops them themselves, so that a long reason does not push the progress and its Cancel out of the window.
    let way_on = match app.step {
        Step::Reading => reading::way_on(app, ctx),
        Step::Render => render::way_on(app),
        _ => next(app, ctx),
    };
    row![back, space::horizontal(), way_on]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .into()
}

/// Next, with what stops the user from going on.
fn next<'a>(app: &FlightReplay, ctx: &Context) -> Element<'a, Message> {
    let problems = wizard::problems(app.step, ctx);
    let ready = problems.is_empty() && !app.is_rendering();
    let mut what = column![].spacing(2);
    for problem in problems.into_iter().take(2) {
        what = what.push(widgets::hint(problem));
    }
    row![
        what,
        widgets::action("Next", ready.then_some(Message::Next))
    ]
    .spacing(12)
    .align_y(iced::Alignment::Center)
    .into()
}

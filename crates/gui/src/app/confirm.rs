// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The questions the window asks before it does what cannot be undone: closing while a render or an install runs,
//! stopping one, deleting a profile, resetting the settings. One is open at a time; it covers the window until it is answered, and goes
//! away by itself when what it is about is over (the render ended while the user read the question).

use iced::Task;

use super::FlightReplay;
use crate::message::Message;
use crate::state::{Confirmation, RenderState};

impl FlightReplay {
    /// Asks the question, if what it is about is there to be done.
    pub(super) fn ask_first(&mut self, question: Confirmation) -> Task<Message> {
        if self.applies(question) {
            self.confirming = Some(question);
        }
        Task::none()
    }

    /// The question that is open.
    pub fn question(&self) -> Option<Confirmation> {
        self.confirming
    }

    /// Whether the question still has something to answer for.
    fn applies(&self, question: Confirmation) -> bool {
        match question {
            Confirmation::CloseWhileWorking => self.work_is_running(),
            Confirmation::StopRender => {
                matches!(&self.render, RenderState::Running(running) if !running.cancelling)
            }
            Confirmation::StopInstall => self.is_installing(),
            Confirmation::DeleteProfile => self.reading.profile.is_some(),
            Confirmation::ResetAll => !self.is_rendering(),
        }
    }

    /// Closes a question whose subject is gone, so that it is not shown later about something else.
    pub(super) fn drop_stale_question(&mut self) {
        if self
            .confirming
            .is_some_and(|question| !self.applies(question))
        {
            self.confirming = None;
        }
    }

    /// The user said yes: does what the question asked about.
    pub(super) fn confirmed(&mut self) -> Task<Message> {
        let Some(question) = self.confirming.take().filter(|&q| self.applies(q)) else {
            return Task::none();
        };
        match question {
            Confirmation::CloseWhileWorking => self.close_when_work_stops(),
            Confirmation::StopRender => {
                self.cancel_render();
                Task::none()
            }
            Confirmation::StopInstall => self.cancel_install(),
            Confirmation::DeleteProfile => self.delete_profile(),
            Confirmation::ResetAll => self.reset_all(),
        }
    }

    /// The user said no: nothing changes.
    pub(super) fn declined(&mut self) -> Task<Message> {
        self.confirming = None;
        Task::none()
    }

    /// Escape answers no to a question, and otherwise closes the settings screen.
    pub(super) fn escape_pressed(&mut self) -> Task<Message> {
        if self.confirming.is_some() {
            self.declined()
        } else if self.settings_screen.open {
            self.close_settings()
        } else {
            self.data.open = false;
            Task::none()
        }
    }

    /// Enter answers yes to a question, and does nothing otherwise.
    pub(super) fn enter_pressed(&mut self) -> Task<Message> {
        if self.confirming.is_some() {
            self.confirmed()
        } else {
            Task::none()
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The screen of the flight data: its statistics, and the export as CSV.

use std::path::PathBuf;
use std::sync::Arc;

use flight_replay_core::telemetry::{CsvOptions, Summary};
use iced::Task;

use super::FlightReplay;
use crate::message::{DataMessage, Message};
use crate::tasks;

impl FlightReplay {
    pub(super) fn data_message(&mut self, message: DataMessage) -> Task<Message> {
        match message {
            DataMessage::Open => {
                if self.telemetry.is_some() {
                    self.open_data();
                    return self.stop_play();
                }
            }
            DataMessage::Close => self.data.open = false,
            DataMessage::Signal(key) => self.data.signal = Some(key),
            DataMessage::WithoutGps(without) => self.data.without_gps = without,
            DataMessage::Export => return self.export_csv(),
            DataMessage::ExportTo(path) => return path.map_or_else(Task::none, |p| self.write(p)),
            DataMessage::Exported(result) => {
                self.data.exported = Some(result);
            }
        }
        Task::none()
    }

    /// Shows the statistics of the telemetry in use.
    pub(super) fn open_data(&mut self) {
        let Some(telemetry) = &self.telemetry else {
            return;
        };
        self.data.summary = Some(Arc::new(Summary::of(&telemetry.recording.table)));
        self.data.exported = None;
        self.data.open = true;
    }

    fn export_csv(&mut self) -> Task<Message> {
        let Some(footage) = &self.footage else {
            return Task::none();
        };
        let suggested = footage.first().path.with_extension("csv");
        self.ask(move || tasks::pick_csv(suggested))
    }

    fn write(&mut self, path: PathBuf) -> Task<Message> {
        let Some(telemetry) = &self.telemetry else {
            return Task::none();
        };
        let options = CsvOptions {
            without_gps: self.data.without_gps,
        };
        tasks::export_csv(Arc::clone(&telemetry.recording), options, path)
    }
}

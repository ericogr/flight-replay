// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Reading the telemetry from the picture: the screen where the user says what is on it, and the reading of the whole
//! video.

use std::path::PathBuf;
use std::sync::Arc;

use flight_replay_core::cancel::CancelToken;
use flight_replay_core::screen::{Field, Grid, PixelRect, Reading, Setup, cache_file};
use iced::Task;

use super::{FlightReplay, Panel};
use crate::message::{Message, ReadingMessage};
use crate::reading::{PictureReport, ReadingRun, Shot};
use crate::tasks;

/// How far along the video the first frame shown is: in the middle of the flight, where the layout of the flight is,
/// rather than at its start, where it may still be another.
const FIRST_SHOT_SHARE: f64 = 0.4;

impl FlightReplay {
    /// The folder where what is kept besides the settings goes.
    fn data_folder(&self) -> Option<PathBuf> {
        Some(self.file.path()?.parent()?.to_path_buf())
    }

    fn setup_path(&self, width: u32, height: u32) -> Option<PathBuf> {
        Some(
            self.data_folder()?
                .join(format!("reading-{width}x{height}.toml")),
        )
    }

    /// Whether the picture can be read: there is a video, and no `.osd` file that says it all.
    pub fn can_read_picture(&self) -> bool {
        self.footage.is_some() && self.osd.is_none() && !self.busy.osd
    }

    /// Whether the telemetry in use was read from the picture.
    pub fn telemetry_from_picture(&self) -> bool {
        self.osd.is_none() && self.picture.is_some() && self.telemetry.is_some()
    }

    pub(super) fn reading_message(&mut self, message: ReadingMessage) -> Task<Message> {
        match message {
            ReadingMessage::Open => return self.open_reading(),
            ReadingMessage::Time(time) => self.reading.time_s = time,
            ReadingMessage::TimeReleased => return self.load_shot(),
            ReadingMessage::Shot(number, result) => self.shot_ready(number, result),
            ReadingMessage::Selected(area) => self.select(area),
            ReadingMessage::Resize(left, right) => self.resize_selection(left, right),
            ReadingMessage::Choice(choice) => {
                self.reading.choice = Some(choice);
                self.reading.error = None;
            }
            ReadingMessage::CustomName(name) => self.reading.custom_name = name,
            ReadingMessage::Typed(text) => self.reading.typed = text,
            ReadingMessage::Add => self.add_field(),
            ReadingMessage::Remove(key) => self.edit_setup(|setup, segment| {
                setup.segments[segment].fields.retain(|f| f.key != key);
            }),
            ReadingMessage::NewLayout => {
                let time = self.reading.time_s;
                self.edit_setup(|setup, _| {
                    setup.split_at(time);
                });
            }
            ReadingMessage::RemoveLayout => {
                self.edit_setup(Setup::remove_segment);
            }
            ReadingMessage::Forget => self.forget_setup(),
            ReadingMessage::Rate(rate) => self.reading.options.rate = f64::from(rate),
            ReadingMessage::Start => return self.start_reading(),
            ReadingMessage::Cancel => self.cancel_reading(),
            ReadingMessage::Progress(number, share) => {
                if let Some(run) = &mut self.reading.run
                    && number == self.reading.run_number
                {
                    run.share = share;
                }
            }
            ReadingMessage::Done(number, result) => return self.reading_done(number, result),
        }
        Task::none()
    }

    fn open_reading(&mut self) -> Task<Message> {
        if !self.can_read_picture() {
            return Task::none();
        }
        let Some(footage) = &self.footage else {
            return Task::none();
        };
        let info = footage.info();
        let (width, height) = (info.width, info.height);
        let start = info.duration_s * FIRST_SHOT_SHARE;
        let fits = |s: &Setup| (s.width, s.height) == (width, height);
        let mut load_error = None;
        if !self.reading.setup.as_ref().is_some_and(fits) {
            let kept = self.setup_path(width, height).filter(|path| path.exists());
            self.reading.setup = match kept.map(|path| Setup::load(&path)) {
                Some(Ok(setup)) => Some(setup).filter(fits),
                Some(Err(error)) => {
                    load_error = Some(format!(
                        "What was marked before could not be read, and is replaced by what you mark now: {error}"
                    ));
                    None
                }
                None => None,
            };
        }
        if self.reading.shot.is_none() {
            self.reading.time_s = start;
        }
        self.panel = Some(Panel::Reading);
        self.reading.error = load_error;
        let stopped = self.stop_play();
        Task::batch([stopped, self.load_shot()])
    }

    /// Asks for the frame at the time of the slider.
    fn load_shot(&mut self) -> Task<Message> {
        let (Some(tools), Some(footage)) = (self.tools(), &self.footage) else {
            return Task::none();
        };
        self.reading.frame_load += 1;
        let time = self.reading.time_s.clamp(0.0, footage.last_frame_s());
        self.reading.time_s = time;
        tasks::load_shot(tools, Arc::clone(footage), time, self.reading.frame_load)
    }

    fn shot_ready(&mut self, number: u64, result: Result<Shot, String>) {
        if number != self.reading.frame_load {
            return;
        }
        match result {
            Ok(shot) => {
                // Until a value is marked, the grid follows the frame being looked at.
                let marked = self.reading.setup.as_ref().is_some_and(Setup::has_fields);
                if !marked {
                    let grid = Grid::calibrated(&shot.gray);
                    let (width, height) = (shot.gray.width, shot.gray.height);
                    match &mut self.reading.setup {
                        Some(setup) => setup.grid = grid,
                        None => self.reading.setup = Some(Setup::new(width, height, grid)),
                    }
                }
                self.reading.shot = Some(shot);
            }
            Err(error) => self.reading.error = Some(error),
        }
    }

    /// Takes what the user dragged over, or the element under a click.
    fn select(&mut self, area: PixelRect) {
        let (Some(setup), Some(shot)) = (&self.reading.setup, &self.reading.shot) else {
            return;
        };
        let click = area.width < 4 && area.height < 4;
        let selection = if click {
            let grid = setup.grid;
            let (column, row) = grid.cell_at(area.x, area.y);
            grid.elements(&shot.gray)
                .into_iter()
                .find(|e| e.row == row && (e.column..e.column + e.cells).contains(&column))
                .map(|e| grid.pixels(e))
        } else {
            Some(area)
        };
        self.reading.selection = selection;
        self.reading.typed.clear();
        self.reading.error = None;
    }

    /// Moves the edges of the selection by whole cells: negative takes cells in, positive lets them out.
    fn resize_selection(&mut self, left: i32, right: i32) {
        let (Some(setup), Some(area)) = (&self.reading.setup, &mut self.reading.selection) else {
            return;
        };
        let cell = i64::from(setup.grid.cell_width);
        let x = i64::from(area.x) - i64::from(left) * cell;
        let width = i64::from(area.width) + i64::from(left + right) * cell;
        if x >= 0 && width >= cell / 2 {
            area.x = x as u32;
            area.width = width as u32;
        }
    }

    /// Adds the selection to the layout shown, and learns its characters from what was typed.
    fn add_field(&mut self) {
        let key = self.reading.key();
        let typed = self.reading.typed.clone();
        let time = self.reading.time_s;
        let (Some(setup), Some(shot), Some(selection), Some(key)) = (
            &mut self.reading.setup,
            &self.reading.shot,
            self.reading.selection,
            key,
        ) else {
            self.reading.error =
                Some("Select a value on the picture and say what it is.".to_owned());
            return;
        };
        // What was typed is what the frame on screen shows, which may not be the one the slider was moved to.
        if (shot.time_s - time).abs() > f64::EPSILON {
            self.reading.error = Some("Wait for the picture of this time.".to_owned());
            return;
        }
        let field = Field::selected(key, &setup.grid, selection);
        let segment = setup.segment_at(time);
        match setup.teach(segment, field, &shot.gray, &typed) {
            Ok(()) => {
                self.reading.error = None;
                self.reading.selection = None;
                self.reading.typed.clear();
                self.reading.choice = None;
                self.reading.custom_name.clear();
                self.save_setup();
            }
            Err(error) => self.reading.error = Some(error.to_string()),
        }
    }

    /// Changes the layout shown, and keeps it.
    fn edit_setup(&mut self, edit: impl FnOnce(&mut Setup, usize)) {
        if let Some(setup) = &mut self.reading.setup {
            let segment = setup.segment_at(self.reading.time_s);
            edit(setup, segment);
            self.save_setup();
        }
    }

    fn save_setup(&mut self) {
        let Some(setup) = &self.reading.setup else {
            return;
        };
        if let Some(path) = self.setup_path(setup.width, setup.height)
            && let Err(error) = setup.save(&path)
        {
            self.reading.error = Some(format!("The setup could not be saved: {error}"));
        }
    }

    /// Forgets every value marked and every character learned.
    fn forget_setup(&mut self) {
        let Some(setup) = &self.reading.setup else {
            return;
        };
        let grid = self
            .reading
            .shot
            .as_ref()
            .map_or(setup.grid, |s| Grid::calibrated(&s.gray));
        self.reading.setup = Some(Setup::new(setup.width, setup.height, grid));
        self.save_setup();
    }

    fn start_reading(&mut self) -> Task<Message> {
        let (Some(tools), Some(footage), Some(setup)) = (
            self.tools(),
            self.footage.clone(),
            self.reading.setup.clone(),
        ) else {
            return Task::none();
        };
        if self.reading.run.is_some() {
            return Task::none();
        }
        let options = self.reading.options;
        let cache = self
            .data_folder()
            .map(|folder| cache_file(&folder.join("readings"), &footage, &setup, options));
        let cancel = CancelToken::new();
        self.reading.run_number += 1;
        self.reading.run = Some(ReadingRun {
            share: 0.0,
            cancel: cancel.clone(),
        });
        self.reading.error = None;
        tasks::read_picture(
            self.reading.run_number,
            tools,
            footage,
            setup,
            options,
            cache,
            cancel,
        )
    }

    /// Forgets what was read from the picture, and what is being read: it belongs to the videos that were there,
    /// and an `.osd` file says it better.
    pub(super) fn forget_picture(&mut self) {
        if self.telemetry_from_picture() {
            self.telemetry = None;
        }
        self.picture = None;
        self.data.summary = None;
        self.cancel_reading();
        self.reading.run = None;
        self.reading.shot = None;
        self.reading.selection = None;
        self.reading.frame_load += 1;
        self.panel = None;
    }

    pub(super) fn cancel_reading(&mut self) {
        if let Some(run) = &self.reading.run {
            run.cancel.cancel();
        }
    }

    fn reading_done(&mut self, number: u64, result: Result<Arc<Reading>, String>) -> Task<Message> {
        if number != self.reading.run_number || self.reading.run.take().is_none() {
            return self.close_if_closing();
        }
        match result {
            Ok(reading) => {
                let reading = Arc::unwrap_or_clone(reading);
                self.picture = Some(PictureReport {
                    coverage: reading.coverage,
                    lost: reading.lost,
                });
                self.use_recording(Arc::new(reading.recording));
                if self.panel == Some(Panel::Reading) {
                    self.open_data();
                }
            }
            Err(error) => self.reading.error = Some(error),
        }
        self.close_if_closing()
    }
}

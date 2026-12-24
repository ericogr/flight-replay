// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Reading the telemetry from the picture: the step where the user says what is on it, and the reading of the whole
//! video.

use std::path::PathBuf;
use std::sync::Arc;

use flight_replay_core::cancel::CancelToken;
use flight_replay_core::screen::ReadOptions;
use flight_replay_core::screen::{Field, Grid, PixelRect, Profiles, Reading, Setup, cache_file};
use iced::Task;

use super::FlightReplay;
use crate::message::{Message, ReadingMessage};
use crate::reading::{PictureReport, ReadingRun, Shot, sound_values};
use crate::tasks;
use crate::wizard::{OsdPlace, OsdReading, Step};

/// How far along the video the first frame shown is: in the middle of the flight, where the layout of the flight is,
/// rather than at its start, where it may still be another.
const FIRST_SHOT_SHARE: f64 = 0.4;

impl FlightReplay {
    /// The folder where what is kept besides the settings goes.
    fn data_folder(&self) -> Option<PathBuf> {
        Some(self.file.path()?.parent()?.to_path_buf())
    }

    /// The profiles of the marks, for videos of this size.
    fn profiles(&self, width: u32, height: u32) -> Option<Profiles> {
        Some(Profiles::new(&self.data_folder()?, width, height))
    }

    /// Whether the telemetry in use was read from the picture.
    pub fn telemetry_from_picture(&self) -> bool {
        self.osd.is_none() && self.picture.is_some() && self.telemetry.is_some()
    }

    /// How far reading the OSD from the picture has come.
    pub(super) fn osd_reading(&self) -> OsdReading {
        if self.reading.run.is_some() {
            return OsdReading::Running;
        }
        if self.telemetry_from_picture() && !self.reading.changed {
            return if self.signals().is_some() {
                OsdReading::Done
            } else {
                OsdReading::NoThrottle
            };
        }
        let marked = self.reading.setup.as_ref().is_some_and(|setup| {
            sound_values(&self.settings.sound.columns, setup)
                .iter()
                .all(|value| value.marked || !value.needed)
        });
        if marked {
            OsdReading::Marked
        } else {
            OsdReading::Unmarked
        }
    }

    pub(super) fn reading_message(&mut self, message: ReadingMessage) -> Task<Message> {
        match message {
            ReadingMessage::Open => {
                if !self.lacks_every_osd() {
                    return Task::none();
                }
                self.data.open = false;
                self.preferences.missing_osd = Some(OsdPlace::Picture);
                return self.go_to(Some(Step::Reading));
            }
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
            ReadingMessage::Profile(profile) => {
                if profile != self.reading.profile {
                    return self.use_profile(profile);
                }
            }
            ReadingMessage::ProfileName(name) => self.reading.profile_name = name,
            ReadingMessage::NewProfile { copy } => self.new_profile(copy),
            ReadingMessage::Rate(rate) => {
                self.preferences.reading_rate = rate;
                self.reading.changed = true;
            }
            ReadingMessage::Start => return self.start_reading(),
            ReadingMessage::Cancel => self.cancel_reading(),
            ReadingMessage::Skip => return self.skip_reading(),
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

    /// The videos changed. If the user is on the step that reads the picture, and the flight still has it, the step
    /// starts again with the picture of the new ones.
    pub(super) fn reopen_reading(&mut self) -> Task<Message> {
        if self.step == Step::Reading && self.osd_place() == OsdPlace::Picture {
            self.open_reading()
        } else {
            Task::none()
        }
    }

    /// The user arrives at the step: what was marked before for a video of this size is taken up again, and a frame is
    /// asked for.
    pub(super) fn open_reading(&mut self) -> Task<Message> {
        let Some(footage) = &self.footage else {
            return Task::none();
        };
        let info = footage.info();
        let (width, height) = (info.width, info.height);
        let start = info.duration_s * FIRST_SHOT_SHARE;
        let fits = |s: &Setup| (s.width, s.height) == (width, height);
        self.reading.failure = None;
        self.list_profiles(width, height);
        if !self.reading.setup.as_ref().is_some_and(fits) {
            let last = self.preferences.reading_profile.clone();
            self.reading.profile = last.filter(|name| self.reading.profiles.contains(name));
            self.load_setup(width, height);
        }
        if self.reading.shot.is_none() {
            // The first time with this video: what is marked already comes from another one.
            self.reading.time_s = start;
            self.reading.kept = self.reading.setup.as_ref().is_some_and(Setup::has_fields);
        }
        self.load_shot()
    }

    fn list_profiles(&mut self, width: u32, height: u32) {
        self.reading.profiles = self
            .profiles(width, height)
            .map(|profiles| profiles.names())
            .unwrap_or_default();
    }

    /// Reads the setup of the profile in use. A profile with no file has nothing marked, and gets its setup with the
    /// next frame.
    fn load_setup(&mut self, width: u32, height: u32) {
        let kept = self
            .profiles(width, height)
            .map(|profiles| profiles.path(self.reading.profile.as_deref()))
            .filter(|path| path.exists());
        self.reading.setup = match kept.map(|path| Setup::load(&path)) {
            Some(Ok(setup)) => Some(setup).filter(|s| (s.width, s.height) == (width, height)),
            Some(Err(error)) => {
                self.reading.failure = Some(format!(
                    "What was marked before could not be read, and is replaced by what you mark now: {error}"
                ));
                None
            }
            None => None,
        };
    }

    /// Changes to another profile. The one in use is on the disk already: every change is written as it is made.
    fn use_profile(&mut self, profile: Option<String>) -> Task<Message> {
        let Some(footage) = &self.footage else {
            return Task::none();
        };
        let (width, height) = (footage.info().width, footage.info().height);
        self.reading.failure = None;
        self.take_profile(profile);
        self.load_setup(width, height);
        self.reading.kept = self.reading.setup.as_ref().is_some_and(Setup::has_fields);
        self.reading.changed = true;
        self.load_shot()
    }

    /// Makes a profile with the name typed, and uses it.
    fn new_profile(&mut self, copy: bool) {
        let (Some(name), Some(setup)) = (self.reading.new_profile(), &mut self.reading.setup)
        else {
            return;
        };
        if !copy {
            setup.clear_marks();
        }
        let (width, height) = (setup.width, setup.height);
        self.take_profile(Some(name));
        self.reading.profile_name.clear();
        self.save_setup();
        self.list_profiles(width, height);
    }

    /// Deletes the profile in use, and goes back to the default one.
    pub(super) fn delete_profile(&mut self) -> Task<Message> {
        let (Some(name), Some(setup)) = (&self.reading.profile, &self.reading.setup) else {
            return Task::none();
        };
        let (width, height) = (setup.width, setup.height);
        let Some(path) = self
            .profiles(width, height)
            .map(|profiles| profiles.path(Some(name)))
        else {
            return Task::none();
        };
        if let Err(error) = std::fs::remove_file(path) {
            self.reading.failure = Some(format!("The profile could not be deleted: {error}"));
            return Task::none();
        }
        self.list_profiles(width, height);
        self.use_profile(None)
    }

    /// The profile in use is this one from now on, and is offered the next time. What was selected was for the other.
    fn take_profile(&mut self, profile: Option<String>) {
        self.preferences.reading_profile.clone_from(&profile);
        self.reading.profile = profile;
        self.reading.selection = None;
        self.reading.error = None;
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
            Err(error) => self.reading.failure = Some(error),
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
        // The user has worked on it: it is no longer only what another video left.
        self.reading.kept = false;
        self.reading.changed = true;
        let Some(setup) = &self.reading.setup else {
            return;
        };
        if let Some(profiles) = self.profiles(setup.width, setup.height)
            && let Err(error) = setup.save(&profiles.path(self.reading.profile.as_deref()))
        {
            self.reading.failure = Some(format!("The setup could not be saved: {error}"));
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
        let options = ReadOptions {
            rate: f64::from(self.preferences.reading_rate),
        };
        let cache = self
            .data_folder()
            .map(|folder| cache_file(&folder.join("readings"), &footage, &setup, options));
        let cancel = CancelToken::new();
        self.reading.run_number += 1;
        self.reading.run = Some(ReadingRun {
            share: 0.0,
            cancel: cancel.clone(),
        });
        self.reading.failure = None;
        self.reading.changed = false;
        self.reading.skipped = false;
        // What is selected from now on is work that the end of the reading must not take from under the user.
        self.reading.selection = None;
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

    /// Goes on without the sound. What was read with other marks would still give one, so it goes; a reading that has no
    /// throttle gives none, and stays for the flight data.
    fn skip_reading(&mut self) -> Task<Message> {
        if self.signals().is_some() {
            self.drop_reading();
        }
        self.reading.skipped = true;
        self.go_to(self.context().next(self.step))
    }

    /// Drops the telemetry that was read from the picture.
    fn drop_reading(&mut self) {
        if self.telemetry_from_picture() {
            self.telemetry = None;
        }
        self.picture = None;
        self.data.summary = None;
    }

    /// Forgets what was read from the picture, and what is being read: it belongs to the videos that were there,
    /// and an `.osd` file says it better.
    pub(super) fn forget_picture(&mut self) {
        self.drop_reading();
        self.cancel_reading();
        self.reading.skipped = false;
        self.reading.run = None;
        self.reading.shot = None;
        self.reading.selection = None;
        self.reading.frame_load += 1;
        self.data.open = false;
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
                if self.data.open {
                    // The statistics on the screen are those of the reading before.
                    self.open_data();
                } else if self.step == Step::Reading
                    && self.osd_reading() == OsdReading::Done
                    && self.reading.selection.is_none()
                    && !self.closing
                {
                    return self.go_to(self.context().next(self.step));
                }
            }
            Err(error) => {
                self.reading.failure = Some(error);
                self.reading.changed = true;
            }
        }
        self.close_if_closing()
    }
}

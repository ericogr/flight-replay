// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Reads a whole video with a setup, into the same kind of recording an `.osd` file gives.

use std::collections::BTreeMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::field::{FieldKind, FieldValue};
use super::picture::Gray;
use super::setup::Setup;
use crate::cancel::CancelToken;
use crate::ffmpeg::{DecodeOptions, FfmpegError, FrameReader, Tools};
use crate::footage::Footage;
use crate::telemetry::catalog::{
    KEY_FLIGHT_TIME_S, KEY_GPS_LAT, KEY_GPS_LON, KEY_MAH_USED, KEY_THROTTLE_PCT, KEY_TRIP_DIST_M,
};
use crate::telemetry::{Recording, Row, Table, TableError};

/// What the telemetry read from the picture is called where a file name would be.
pub const PICTURE_SOURCE: &str = "the reading of the picture";
/// The layouts are taken to be lost when most of their values cannot be read for this long, in seconds.
const LOST_AFTER_S: f64 = 10.0;

/// Changes when the same video and setup can give another reading, so that a stored one is not used.
const READING_REVISION: u32 = 3;

/// How to read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadOptions {
    /// Frames read for each second of video.
    pub rate: f64,
}

impl ReadOptions {
    /// The rates offered, in frames a second. An OSD changes some 6 or 7 times a second, so more is of little use.
    pub const RATES: [u32; 5] = [1, 2, 3, 5, 8];
    /// The rate used until another is chosen: enough to catch a short burst of throttle.
    pub const DEFAULT_RATE: u32 = 5;
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            rate: f64::from(Self::DEFAULT_RATE),
        }
    }
}

/// How much of the video a value was read in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldCoverage {
    /// The column.
    pub key: String,
    /// Frames it was read in.
    pub read: usize,
    /// Frames of the layouts that have it.
    pub total: usize,
}

/// A stretch where the values were not where the layout says.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Lost {
    /// Start, in seconds.
    pub start_s: f64,
    /// End, in seconds.
    pub end_s: f64,
}

/// What reading a video gave.
#[derive(Debug, Clone)]
pub struct Reading {
    /// The telemetry.
    pub recording: Recording,
    /// How often each value was read.
    pub coverage: Vec<FieldCoverage>,
    /// Stretches where most values could not be read: a layout may start there.
    pub lost: Vec<Lost>,
}

/// Errors when reading a video.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// FFmpeg failed.
    #[error(transparent)]
    Ffmpeg(#[from] FfmpegError),
    /// The setup marks no value.
    #[error("no value has been marked on the picture")]
    NothingMarked,
    /// The setup was made on pictures of another size.
    #[error(
        "the setup is for {setup_width}x{setup_height} pictures, but the video is {width}x{height}"
    )]
    Size {
        /// Width of the setup.
        setup_width: u32,
        /// Height of the setup.
        setup_height: u32,
        /// Width of the video.
        width: u32,
        /// Height of the video.
        height: u32,
    },
    /// No frame gave a value.
    #[error("nothing could be read from the video: check the boxes and what was typed for them")]
    NothingRead,
    /// The user stopped it.
    #[error("the reading was cancelled")]
    Cancelled,
    /// The readings could not be put on a timeline.
    #[error(transparent)]
    Table(#[from] TableError),
}

/// Reads every video of `footage`. `progress` is given the share done, from 0 to 1.
pub fn read_video(
    tools: &Tools,
    footage: &Footage,
    setup: &Setup,
    options: ReadOptions,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(f32),
) -> Result<Reading, ReadError> {
    let info = footage.info();
    if (info.width, info.height) != (setup.width, setup.height) {
        return Err(ReadError::Size {
            setup_width: setup.width,
            setup_height: setup.height,
            width: info.width,
            height: info.height,
        });
    }
    if !setup.has_fields() {
        return Err(ReadError::NothingMarked);
    }
    let mut rows = Vec::new();
    let mut tally = Tally::default();
    for (index, part) in footage.parts().iter().enumerate() {
        let decode = DecodeOptions {
            constant_rate: Some(options.rate),
            ..DecodeOptions::whole(info.width, info.height)
        };
        let mut reader = FrameReader::open(tools, &part.path, &decode)?;
        let mut buffer = Vec::new();
        let mut frame = 0u64;
        while reader.read_frame(&mut buffer)? {
            if cancel.is_cancelled() {
                reader.cancel();
                return Err(ReadError::Cancelled);
            }
            // FFmpeg gives for each step the last frame before its middle, not the one at its start.
            let time = footage.start_s(index) + (frame as f64 + 0.5) / options.rate;
            frame += 1;
            let picture = Gray::from_rgba(info.width, info.height, &buffer);
            rows.push(read_frame(setup, &picture, time, &mut tally));
            progress((time / info.duration_s).clamp(0.0, 1.0) as f32);
        }
        reader.finish()?;
    }
    finish(setup, rows, tally)
}

#[derive(Default)]
struct Tally {
    fields: BTreeMap<String, (usize, usize)>,
    lost_since: Option<f64>,
    lost: Vec<Lost>,
    last_time: f64,
}

impl Tally {
    fn found_again(&mut self, time: f64) {
        if let Some(start_s) = self.lost_since.take()
            && time - start_s >= LOST_AFTER_S
        {
            self.lost.push(Lost {
                start_s,
                end_s: time,
            });
        }
    }
}

fn read_frame(setup: &Setup, picture: &Gray, time: f64, tally: &mut Tally) -> Row {
    let segment = &setup.segments[setup.segment_at(time)];
    let mut row = Row {
        time,
        ..Row::default()
    };
    let mut read = 0;
    for field in &segment.fields {
        let counts = tally.fields.entry(field.key.clone()).or_default();
        counts.1 += 1;
        let Some(reading) = field.read(picture, &setup.grid, setup.models(field)) else {
            continue;
        };
        counts.0 += 1;
        read += 1;
        match reading.value {
            FieldValue::Number(value) => {
                row.numbers.insert(field.key.clone(), value);
            }
            FieldValue::Text(text) => {
                row.texts.insert(field.key.clone(), text);
            }
        }
    }
    tally.last_time = time;
    if read * 2 < segment.fields.len() {
        tally.lost_since.get_or_insert(time);
    } else {
        tally.found_again(time);
    }
    row
}

fn finish(setup: &Setup, mut rows: Vec<Row>, mut tally: Tally) -> Result<Reading, ReadError> {
    tally.found_again(tally.last_time);
    let numbers = setup
        .segments
        .iter()
        .flat_map(|s| &s.fields)
        .filter(|f| f.kind != FieldKind::Text);
    let mut keys: Vec<&str> = numbers.map(|f| f.key.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    for key in keys {
        if let Some(limit) = growth(key) {
            keep_growing(&mut rows, key, limit);
        }
        drop_spikes(&mut rows, key);
    }
    if rows
        .iter()
        .all(|r| r.numbers.is_empty() && r.texts.is_empty())
    {
        return Err(ReadError::NothingRead);
    }
    let frames = rows.len();
    Ok(Reading {
        recording: Recording {
            table: Table::new(rows)?,
            columns: setup.width / setup.grid.cell_width,
            rows: setup.height / setup.grid.cell_height,
            frames,
        },
        coverage: tally
            .fields
            .into_iter()
            .map(|(key, (read, total))| FieldCoverage { key, read, total })
            .collect(),
        lost: tally.lost,
    })
}

/// The smallest jump that can be a misreading, for values where small changes are ordinary.
fn least_spike(key: &str) -> f64 {
    match key {
        KEY_GPS_LAT | KEY_GPS_LON => 0.005,
        KEY_MAH_USED => 20.0,
        KEY_TRIP_DIST_M => 200.0,
        _ => 10.0,
    }
}

/// Removes a reading far from the readings before and after it, when those two agree: a value does not leave and
/// come back in the time between two frames, a misread character does. The throttle is left as read: the stick does
/// go up and back between two readings, and that burst is what the motor sound is made of.
fn drop_spikes(rows: &mut [Row], key: &str) {
    if key == KEY_THROTTLE_PCT {
        return;
    }
    let seen: Vec<(usize, f64)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.numbers.get(key).map(|&v| (i, v)))
        .collect();
    let limit = least_spike(key);
    for window in seen.windows(3) {
        let [(_, before), (row, value), (_, after)] = [window[0], window[1], window[2]];
        let jump = (value - before).abs().min((value - after).abs());
        if jump > limit && (before - after).abs() * 2.0 < jump {
            rows[row].numbers.remove(key);
        }
    }
}

/// The most a value that only grows can grow in a second, and the error of its last digit.
fn growth(key: &str) -> Option<(f64, f64)> {
    match key {
        // 100 A.
        KEY_MAH_USED => Some((30.0, 2.0)),
        // 540 km/h; the distance in kilometres has two decimals.
        KEY_TRIP_DIST_M => Some((150.0, 20.0)),
        KEY_FLIGHT_TIME_S => Some((1.0, 2.0)),
        _ => None,
    }
}

/// How many readings back the run a reading continues is looked for.
const RUN_REACH: usize = 300;

/// Of a value that only grows in a flight, keeps the longest run of readings that never goes down nor grows faster
/// than it can, and removes the rest: a misread character makes a reading that the ones around it contradict.
fn keep_growing(rows: &mut [Row], key: &str, (rate, slack): (f64, f64)) {
    let seen: Vec<(usize, f64, f64)> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.numbers.get(key).map(|&v| (i, r.time, v)))
        .collect();
    // For each reading, the length of the best run that ends on it and the reading before it in that run.
    let mut runs: Vec<(usize, Option<usize>)> = Vec::with_capacity(seen.len());
    for (index, &(_, time, value)) in seen.iter().enumerate() {
        let best = (index.saturating_sub(RUN_REACH)..index)
            .filter(|&p| {
                let (_, then, before) = seen[p];
                value >= before && value - before <= (time - then) * rate + slack
            })
            .max_by_key(|&p| runs[p].0);
        runs.push((best.map_or(1, |p| runs[p].0 + 1), best));
    }
    let mut kept = vec![false; seen.len()];
    let mut next = (0..seen.len()).max_by_key(|&i| runs[i].0);
    while let Some(index) = next {
        kept[index] = true;
        next = runs[index].1;
    }
    for (&(row, ..), keep) in seen.iter().zip(kept) {
        if !keep {
            rows[row].numbers.remove(key);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Cache {
    rows: Vec<Row>,
    columns: u32,
    grid_rows: u32,
    coverage: Vec<FieldCoverage>,
    lost: Vec<Lost>,
}

/// The file in `folder` that holds the reading of these videos with this setup at this rate. It changes when any of
/// them does, so an old reading is never taken for a new one.
#[must_use]
pub fn cache_file(
    folder: &Path,
    footage: &Footage,
    setup: &Setup,
    options: ReadOptions,
) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    // Another version of the program may read the same video better.
    env!("CARGO_PKG_VERSION").hash(&mut hasher);
    READING_REVISION.hash(&mut hasher);
    for part in footage.parts() {
        part.path.hash(&mut hasher);
        if let Ok(meta) = fs::metadata(&part.path) {
            meta.len().hash(&mut hasher);
            if let Ok(age) = meta.modified().map(|m| m.duration_since(UNIX_EPOCH)) {
                age.unwrap_or_default().as_nanos().hash(&mut hasher);
            }
        }
    }
    toml::to_string(setup).unwrap_or_default().hash(&mut hasher);
    options.rate.to_bits().hash(&mut hasher);
    folder.join(format!("{:016x}.json", hasher.finish()))
}

/// Stores a reading.
pub fn save_cache(path: &Path, reading: &Reading) -> std::io::Result<()> {
    let cache = Cache {
        rows: reading.recording.table.to_rows(),
        columns: reading.recording.columns,
        grid_rows: reading.recording.rows,
        coverage: reading.coverage.clone(),
        lost: reading.lost.clone(),
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, serde_json::to_vec(&cache)?)
}

/// A stored reading, or `None` when there is none that can be used.
#[must_use]
pub fn load_cache(path: &Path) -> Option<Reading> {
    let cache: Cache = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let frames = cache.rows.len();
    Some(Reading {
        recording: Recording {
            table: Table::new(cache.rows).ok()?,
            columns: cache.columns,
            rows: cache.grid_rows,
            frames,
        },
        coverage: cache.coverage,
        lost: cache.lost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(values: &[f64]) -> Vec<Row> {
        values
            .iter()
            .enumerate()
            .map(|(i, &v)| Row {
                time: i as f64,
                numbers: [("k".to_owned(), v)].into(),
                ..Row::default()
            })
            .collect()
    }

    fn kept(rows: &[Row]) -> Vec<f64> {
        rows.iter()
            .filter_map(|r| r.numbers.get("k").copied())
            .collect()
    }

    #[test]
    fn a_reading_that_leaves_and_comes_back_is_dropped() {
        let mut read = rows(&[50.0, 51.0, 91.0, 52.0, 52.0]);
        drop_spikes(&mut read, "k");
        assert_eq!(kept(&read), [50.0, 51.0, 52.0, 52.0]);
    }

    #[test]
    fn a_short_burst_of_throttle_is_kept() {
        let values = [30.0, 30.0, 100.0, 31.0, 30.0];
        let mut read: Vec<Row> = rows(&values);
        for row in &mut read {
            row.numbers = row
                .numbers
                .values()
                .map(|&v| (KEY_THROTTLE_PCT.to_owned(), v))
                .collect();
        }
        drop_spikes(&mut read, KEY_THROTTLE_PCT);
        let throttle: Vec<f64> = read
            .iter()
            .filter_map(|r| r.numbers.get(KEY_THROTTLE_PCT).copied())
            .collect();
        assert_eq!(throttle, values);
    }

    #[test]
    fn a_real_change_is_kept() {
        let mut read = rows(&[50.0, 90.0, 91.0, 92.0]);
        drop_spikes(&mut read, "k");
        assert_eq!(kept(&read).len(), 4);
    }

    #[test]
    fn a_growing_value_loses_what_goes_down_or_grows_too_fast() {
        let mut read = rows(&[100.0, 101.0, 8298.0, 103.0, 10.0, 104.0, 9104.0]);
        keep_growing(&mut read, "k", (30.0, 2.0));
        assert_eq!(kept(&read), [100.0, 101.0, 103.0, 104.0]);
    }
}

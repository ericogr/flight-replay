// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Flight telemetry, read from the OSD screens.
//!
//! The decoder recognizes each field of the INAV OSD by its icon and unit ([`decoder`]). The readings are laid out
//! as gap-free, interpolable time series ([`Table`], [`Series`]). The glyph codes of the font are in [`inav`].

pub mod catalog;
pub mod decoder;
mod export;
pub mod inav;
mod probe;
mod profile;
mod recording;
mod series;
mod summary;
mod table;

pub use export::{CsvOptions, TIME_COLUMN, save_csv, write_csv};
pub use probe::{
    CARRY_MAX_AGE_S, DEFAULT_PROBE_COLUMNS, ProbePosition, ProbeReport, ProbeValue, probe_at,
};
pub use profile::{Profile, TelemetrySupport};
pub use recording::{Recording, RecordingError};
pub use series::{Cursor, Series, SeriesError, Stats, at_or, fill_forward};
pub use summary::{Highlight, LOW_COVERAGE_PCT, Signal, Summary};
pub use table::{Row, Table, TableError, format_reading, format_value};

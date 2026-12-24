// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Reads the telemetry from an OSD that is burned into the picture, for video that comes without an `.osd` file.
//!
//! The program does not know the font of such a picture, so it cannot tell what a number means by itself. The user
//! says what each value is, and types what it shows on one frame ([`Setup::teach`]); the characters learned that way
//! ([`Models`]) then read the whole video ([`read_video`]). See `docs/spec-burned-in-osd.md`.

mod field;
mod grid;
mod models;
mod picture;
mod profiles;
mod reader;
mod setup;

pub use field::{
    Area, Field, FieldKind, FieldReading, FieldValue, GOGGLE_FIELDS, KEY_LINK_BITRATE_MBPS,
    KEY_LINK_DIST_M, KEY_LINK_LATENCY_MS, KEY_VRX_VOLTAGE_V, KEY_VTX_VOLTAGE_V, parse_value,
};
pub use grid::{CellRect, Grid, PixelRect};
pub use models::{Models, TeachError};
pub use picture::Gray;
pub use profiles::{DEFAULT_PROFILE, Profiles, profile_name, same_profile};
pub use reader::{
    FieldCoverage, Lost, PICTURE_SOURCE, ReadError, ReadOptions, Reading, cache_file, load_cache,
    read_video, save_cache,
};
pub use setup::{MissingDigits, Segment, Setup, SetupError};

#[cfg(test)]
mod tests;

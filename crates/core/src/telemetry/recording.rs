// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR
//
// Ported from fpv-motorsound, internal/osdsource/osdsource.go (Apache-2.0, Copyright 2026 EricoGR).

//! Reads the telemetry straight from the `.osd` recording of the flight, so no CSV is needed.

use std::path::Path;

use super::decoder::{Decoder, Options, Value, detect_flight_modes, detect_message_row};
use super::table::{Row, Table, TableError};
use crate::osd::{OsdError, OsdFile};
use crate::paths::file_name;

/// Decoded `.osd` telemetry, on one timeline. A video made of several recordings is decoded from the joined file
/// (see [`crate::osd::join`]), so it is one recording like any other.
#[derive(Debug, Clone)]
pub struct Recording {
    /// The readings.
    pub table: Table,
    /// Columns of the OSD grid.
    pub columns: u32,
    /// Rows of the OSD grid.
    pub rows: u32,
    /// OSD frames in the file.
    pub frames: usize,
}

/// Errors when loading a recording.
#[derive(Debug, thiserror::Error)]
pub enum RecordingError {
    /// An `.osd` file could not be read.
    #[error("{path}: {source}")]
    Osd {
        /// The file.
        path: String,
        /// What went wrong.
        #[source]
        source: OsdError,
    },
    /// The readings could not be put on a timeline.
    #[error(transparent)]
    Table(#[from] TableError),
}

impl Recording {
    /// Reads and decodes an `.osd` file.
    pub fn load(path: &Path) -> Result<Self, RecordingError> {
        let file = OsdFile::open(path).map_err(|source| RecordingError::Osd {
            path: file_name(path),
            source,
        })?;
        Self::decode(&file)
    }

    /// Turns a parsed `.osd` file into a recording, one row per frame. A reading that is not legible in a frame
    /// (blinking element, splash or statistics screen) is absent from its row, never zero.
    pub fn decode(file: &OsdFile) -> Result<Self, RecordingError> {
        Ok(Self {
            table: Table::new(decode_rows(file))?,
            columns: file.columns,
            rows: file.rows,
            frames: file.frames.len(),
        })
    }
}

/// Reads every frame of an `.osd` file into one telemetry row each.
fn decode_rows(file: &OsdFile) -> Vec<Row> {
    // The flight mode and the status messages are text with no icon to anchor them: where they are is found by
    // scanning the whole recording first.
    let flight_modes = detect_flight_modes(file);
    let message_row = detect_message_row(file, &flight_modes);
    let decoder = Decoder::new(Options {
        flight_modes,
        message_row,
    });
    file.frames
        .iter()
        .map(|frame| {
            let sample = decoder.decode(file, frame);
            let mut row = Row {
                time: f64::from(frame.time_ms) / 1000.0,
                ..Row::default()
            };
            for (key, value) in sample {
                match value {
                    Value::Text(text) if !text.is_empty() => {
                        row.texts.insert(key, text);
                    }
                    Value::Text(_) => {}
                    Value::Num(number) => {
                        row.numbers.insert(key, number);
                    }
                }
            }
            row
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osd::{Firmware, Frame};
    use crate::telemetry::catalog::KEY_FLIGHT_MODE;

    #[test]
    fn reads_the_flight_mode_which_has_no_icon_to_be_found_by() {
        let (columns, rows) = (53, 20);
        let mut cells = vec![0u16; (columns * rows) as usize];
        let at = 16 * columns as usize + 45;
        for (cell, byte) in cells[at..].iter_mut().zip(b"ACRO") {
            *cell = u16::from(*byte);
        }
        let file = OsdFile {
            firmware: Firmware::Inav,
            columns,
            rows,
            frames: vec![Frame {
                time_ms: 0,
                columns,
                cells,
            }],
            trailing_bytes: 0,
        };
        let table = Recording::decode(&file).unwrap().table;
        assert_eq!(
            table.cell(0, KEY_FLIGHT_MODE, 0.0),
            Some(("ACRO".to_owned(), false))
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Writes the telemetry of a flight as CSV: a row for each instant read, a column for each signal. A value that was
//! not read is empty, never zero or the previous one.

use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use super::Table;
use super::catalog::{KEY_GPS_LAT, KEY_GPS_LON};
use super::table::format_decimals;

/// The name of the time column, in seconds from the start of the flight.
pub const TIME_COLUMN: &str = "time_s";

/// The most decimals written: enough for a GPS position.
const MAX_DECIMALS: usize = 7;

/// What goes into the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CsvOptions {
    /// Leaves out the GPS positions, which show where the pilot flies.
    pub without_gps: bool,
}

/// Writes `table` to `out`.
pub fn write_csv(table: &Table, options: CsvOptions, mut out: impl Write) -> io::Result<()> {
    let columns: Vec<&String> = table
        .header
        .iter()
        .filter(|key| !(options.without_gps && (*key == KEY_GPS_LAT || *key == KEY_GPS_LON)))
        .collect();
    write!(out, "{TIME_COLUMN}")?;
    for key in &columns {
        write!(out, ",{}", quoted(key))?;
    }
    writeln!(out)?;

    // A column of text has no numbers: its cells are read one by one.
    let numbers: Vec<Option<Vec<f64>>> = columns.iter().map(|k| table.numeric(k).ok()).collect();
    for row in 0..table.rows() {
        write!(out, "{}", number(table.times[row]))?;
        for (key, values) in columns.iter().zip(&numbers) {
            let cell = match values {
                Some(values) if values[row].is_nan() => String::new(),
                Some(values) => number(values[row]),
                None => table.text(row, key).map_or_else(String::new, quoted),
            };
            write!(out, ",{cell}")?;
        }
        writeln!(out)?;
    }
    out.flush()
}

/// Writes `table` to the file at `path`.
pub fn save_csv(table: &Table, options: CsvOptions, path: &Path) -> io::Result<()> {
    write_csv(table, options, BufWriter::new(fs::File::create(path)?))
}

fn number(value: f64) -> String {
    format_decimals(value, MAX_DECIMALS)
}

fn quoted(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Row;
    use super::*;

    fn table() -> Table {
        let first = Row {
            time: 0.0,
            numbers: [(KEY_GPS_LAT.to_owned(), -12.345_678)].into(),
            texts: [("osd_message".to_owned(), "A, \"B\"".to_owned())].into(),
        };
        let second = Row {
            time: 0.5,
            ..Row::default()
        };
        Table::new(vec![first, second]).unwrap()
    }

    fn text(options: CsvOptions) -> String {
        let mut out = Vec::new();
        write_csv(&table(), options, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn leaves_unread_values_empty_and_quotes_text() {
        assert_eq!(
            text(CsvOptions::default()),
            "time_s,osd_gps_lat,osd_message\n0,-12.345678,\"A, \"\"B\"\"\"\n0.5,,\n"
        );
    }

    #[test]
    fn can_leave_the_positions_out() {
        let csv = text(CsvOptions { without_gps: true });
        assert!(!csv.contains("gps") && !csv.contains("23.7"), "{csv}");
    }
}

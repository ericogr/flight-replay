// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The statistics of a flight, from its telemetry table. They are the same whether the table came from an `.osd`
//! file or was read from the picture.

use std::collections::BTreeMap;

use super::catalog::{
    KEY_AIR_SPEED_KMH, KEY_ALTITUDE_M, KEY_BATT_CELL_V, KEY_BATT_V, KEY_CURRENT_A, KEY_FLIGHT_MODE,
    KEY_GFORCE, KEY_GPS_LAT, KEY_GPS_LON, KEY_GPS_SPEED_KMH, KEY_HOME_DIST_M, KEY_LQ_PCT,
    KEY_MAH_USED, KEY_TRIP_DIST_M,
};
use super::{Series, Table};

/// Below this share of rows with a reading, in percent, a statistic is marked as doubtful.
pub const LOW_COVERAGE_PCT: f64 = 50.0;

/// The longest step between two rows that still counts as time spent in a flight mode, in seconds.
const MAX_MODE_STEP_S: f64 = 5.0;

/// One number about the flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    /// What it is.
    pub label: &'static str,
    /// The number, or `None` when the recording lacks what it is made from.
    pub value: Option<f64>,
    /// Its unit.
    pub unit: &'static str,
    /// Share of rows with a reading of the signal it comes from, in percent.
    pub coverage_pct: f64,
}

impl Highlight {
    /// Whether the signal was read so rarely that the number may be wrong.
    #[must_use]
    pub fn is_doubtful(&self) -> bool {
        self.value.is_some() && self.coverage_pct < LOW_COVERAGE_PCT
    }
}

/// The statistics of one signal.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// Column name.
    pub key: String,
    /// The readings, filled, with their statistics.
    pub series: Series,
}

/// The statistics of a flight.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// Length of the telemetry, in seconds.
    pub duration_s: f64,
    /// The numbers about the flight.
    pub highlights: Vec<Highlight>,
    /// Every numeric signal, sorted by name.
    pub signals: Vec<Signal>,
    /// Seconds spent in each flight mode.
    pub flight_modes: BTreeMap<String, f64>,
    /// GPS positions (latitude, longitude), in the order flown.
    pub track: Vec<(f64, f64)>,
}

#[derive(Clone, Copy)]
enum Pick {
    Min,
    Max,
}

impl Summary {
    /// Works out the statistics of `table`.
    #[must_use]
    pub fn of(table: &Table) -> Self {
        let signals: Vec<Signal> = table
            .header
            .iter()
            .filter_map(|key| {
                let series = table.series(key).ok()?;
                Some(Signal {
                    key: key.clone(),
                    series,
                })
            })
            .collect();
        let pick = |label, key: &str, unit, pick: Pick| {
            let stats = signals
                .iter()
                .find(|s| s.key == key)
                .map(|s| s.series.stats);
            Highlight {
                label,
                value: stats.map(|s| match pick {
                    Pick::Min => s.min,
                    Pick::Max => s.max,
                }),
                unit,
                coverage_pct: stats.map_or(0.0, |s| s.coverage_pct()),
            }
        };
        let distance = pick("Distance flown", KEY_TRIP_DIST_M, "m", Pick::Max);
        let used = pick("Capacity used", KEY_MAH_USED, "mAh", Pick::Max);
        let per_km = Highlight {
            label: "Consumption",
            value: match (used.value, distance.value) {
                (Some(mah), Some(metres)) if metres > 0.0 => Some(mah * 1000.0 / metres),
                _ => None,
            },
            unit: "mAh/km",
            coverage_pct: used.coverage_pct.min(distance.coverage_pct),
        };
        let highlights = vec![
            distance,
            pick("Farthest from home", KEY_HOME_DIST_M, "m", Pick::Max),
            pick("Highest altitude", KEY_ALTITUDE_M, "m", Pick::Max),
            pick("Top ground speed", KEY_GPS_SPEED_KMH, "km/h", Pick::Max),
            pick("Top air speed", KEY_AIR_SPEED_KMH, "km/h", Pick::Max),
            used,
            per_km,
            pick("Peak current", KEY_CURRENT_A, "A", Pick::Max),
            pick("Lowest cell voltage", KEY_BATT_CELL_V, "V", Pick::Min),
            pick("Lowest battery voltage", KEY_BATT_V, "V", Pick::Min),
            pick("Peak G-force", KEY_GFORCE, "G", Pick::Max),
            pick("Worst link quality", KEY_LQ_PCT, "%", Pick::Min),
        ];
        Self {
            duration_s: table.duration(),
            highlights,
            flight_modes: flight_modes(table),
            track: track(table),
            signals,
        }
    }
}

/// The time spent in each flight mode: the step to the next row counts for the mode of a row, unless it is so long
/// that the recording has a hole there.
fn flight_modes(table: &Table) -> BTreeMap<String, f64> {
    let mut modes = BTreeMap::new();
    for row in 0..table.rows().saturating_sub(1) {
        let step = table.times[row + 1] - table.times[row];
        if step > MAX_MODE_STEP_S {
            continue;
        }
        if let Some(mode) = table.text(row, KEY_FLIGHT_MODE) {
            *modes.entry(mode.trim().to_owned()).or_insert(0.0) += step;
        }
    }
    modes
}

fn track(table: &Table) -> Vec<(f64, f64)> {
    let (Ok(lat), Ok(lon)) = (table.numeric(KEY_GPS_LAT), table.numeric(KEY_GPS_LON)) else {
        return Vec::new();
    };
    lat.into_iter()
        .zip(lon)
        .filter(|(a, b)| a.is_finite() && b.is_finite() && (*a != 0.0 || *b != 0.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::Row;
    use super::*;

    fn row(time: f64, numbers: &[(&str, f64)], mode: Option<&str>) -> Row {
        Row {
            time,
            numbers: numbers.iter().map(|&(k, v)| (k.to_owned(), v)).collect(),
            texts: mode
                .map(|m| (KEY_FLIGHT_MODE.to_owned(), m.to_owned()))
                .into_iter()
                .collect(),
        }
    }

    fn highlight<'a>(summary: &'a Summary, label: &str) -> &'a Highlight {
        summary
            .highlights
            .iter()
            .find(|h| h.label == label)
            .expect("the highlight exists")
    }

    #[test]
    fn a_missing_signal_has_no_value_rather_than_zero() {
        let table = Table::new(vec![row(0.0, &[(KEY_CURRENT_A, 4.0)], None)]).unwrap();
        let summary = Summary::of(&table);
        assert_eq!(highlight(&summary, "Peak current").value, Some(4.0));
        assert_eq!(highlight(&summary, "Highest altitude").value, None);
        assert_eq!(summary.track, [] as [(f64, f64); 0]);
    }

    #[test]
    fn consumption_needs_the_capacity_and_the_distance() {
        let table = Table::new(vec![row(
            0.0,
            &[(KEY_MAH_USED, 500.0), (KEY_TRIP_DIST_M, 2000.0)],
            None,
        )])
        .unwrap();
        assert_eq!(
            highlight(&Summary::of(&table), "Consumption").value,
            Some(250.0)
        );
    }

    #[test]
    fn a_rarely_read_signal_is_doubtful() {
        let table = Table::new(vec![
            row(0.0, &[(KEY_ALTITUDE_M, 10.0)], None),
            row(1.0, &[], None),
            row(2.0, &[], None),
        ])
        .unwrap();
        assert!(highlight(&Summary::of(&table), "Highest altitude").is_doubtful());
    }

    #[test]
    fn counts_the_time_in_each_mode_and_skips_holes() {
        let table = Table::new(vec![
            row(0.0, &[], Some("ACRO")),
            row(1.0, &[], Some("RTH ")),
            row(3.0, &[], Some("RTH ")),
            row(100.0, &[], Some("RTH ")),
        ])
        .unwrap();
        let modes = Summary::of(&table).flight_modes;
        assert_eq!(modes.get("ACRO"), Some(&1.0));
        assert_eq!(modes.get("RTH"), Some(&2.0));
    }
}

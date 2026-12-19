// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

use super::{SrtData, SrtOptions};

/// A piece of SRT data that can be drawn on the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SrtField {
    /// Flight time.
    Time,
    /// Aircraft battery voltage.
    SkyBattery,
    /// Goggles battery voltage.
    GroundBattery,
    /// Signal level.
    Signal,
    /// Video latency.
    Latency,
    /// Video bitrate.
    Bitrate,
    /// Distance from the goggles.
    Distance,
    /// Temperature of the video transmitter.
    SkyTemp,
    /// Temperature of the goggles.
    GroundTemp,
    /// Signal to noise ratio, at the goggles and at the aircraft.
    Snr,
}

impl SrtField {
    /// Every field, in the order they are drawn and listed.
    pub const ALL: [Self; 10] = [
        Self::Time,
        Self::SkyBattery,
        Self::GroundBattery,
        Self::Signal,
        Self::Latency,
        Self::Bitrate,
        Self::Distance,
        Self::SkyTemp,
        Self::GroundTemp,
        Self::Snr,
    ];

    /// What the list of fields calls it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Time => "Flight time",
            Self::SkyBattery => "Aircraft battery",
            Self::GroundBattery => "Goggles battery",
            Self::Signal => "Signal",
            Self::Latency => "Latency",
            Self::Bitrate => "Bitrate",
            Self::Distance => "Distance",
            Self::SkyTemp => "VTX temperature",
            Self::GroundTemp => "Goggles temperature",
            Self::Snr => "Signal to noise ratio (goggles / aircraft)",
        }
    }
}

impl SrtData {
    /// Whether the line holds this field. The signal to noise ratio needs both of its numbers.
    #[must_use]
    pub fn has(&self, field: SrtField) -> bool {
        match field {
            SrtField::Time => self.flight_time_s.is_some(),
            SrtField::SkyBattery => self.sky_battery_v.is_some(),
            SrtField::GroundBattery => self.ground_battery_v.is_some(),
            SrtField::Signal => self.signal.is_some(),
            SrtField::Latency => self.latency_ms.is_some(),
            SrtField::Bitrate => self.bitrate_mbps.is_some(),
            SrtField::Distance => self.distance_m.is_some(),
            SrtField::SkyTemp => self.sky_temp_c.is_some(),
            SrtField::GroundTemp => self.ground_temp_c.is_some(),
            SrtField::Snr => self.ground_snr_db.is_some() && self.sky_snr_db.is_some(),
        }
    }
}

impl SrtOptions {
    /// Whether this field is switched on.
    #[must_use]
    pub fn is_on(&self, field: SrtField) -> bool {
        match field {
            SrtField::Time => self.show_time,
            SrtField::SkyBattery => self.show_sky_battery,
            SrtField::GroundBattery => self.show_ground_battery,
            SrtField::Signal => self.show_signal,
            SrtField::Latency => self.show_latency,
            SrtField::Bitrate => self.show_bitrate,
            SrtField::Distance => self.show_distance,
            SrtField::SkyTemp => self.show_sky_temp,
            SrtField::GroundTemp => self.show_ground_temp,
            SrtField::Snr => self.show_snr,
        }
    }

    /// Switches this field on or off.
    pub fn set(&mut self, field: SrtField, on: bool) {
        match field {
            SrtField::Time => self.show_time = on,
            SrtField::SkyBattery => self.show_sky_battery = on,
            SrtField::GroundBattery => self.show_ground_battery = on,
            SrtField::Signal => self.show_signal = on,
            SrtField::Latency => self.show_latency = on,
            SrtField::Bitrate => self.show_bitrate = on,
            SrtField::Distance => self.show_distance = on,
            SrtField::SkyTemp => self.show_sky_temp = on,
            SrtField::GroundTemp => self.show_ground_temp = on,
            SrtField::Snr => self.show_snr = on,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_set_and_read_back_and_touches_no_other() {
        for field in SrtField::ALL {
            let mut options = SrtOptions::default();
            let before: Vec<bool> = SrtField::ALL.iter().map(|f| options.is_on(*f)).collect();
            options.set(field, !options.is_on(field));
            for (other, was) in SrtField::ALL.iter().zip(before) {
                assert_eq!(options.is_on(*other) != was, *other == field, "{field:?}");
            }
        }
    }

    #[test]
    fn the_ratio_needs_both_numbers() {
        assert!(
            SrtData::parse("GSNR:22.0 SSNR:10.0")
                .unwrap()
                .has(SrtField::Snr)
        );
        assert!(
            !SrtData::parse("GSNR:22.0 Delay:30ms")
                .unwrap()
                .has(SrtField::Snr)
        );
    }
}

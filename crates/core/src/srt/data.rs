// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR
//
// Adapted from walksnail-osd-tool, backend/src/srt/frame.rs (GPL-3.0-only), Copyright (C) Alexander van Saase.
// Modified for Flight Replay: the fields are read one by one, so a missing field does not reject the line.

/// The data a Walksnail SRT line holds for one moment of the video.
///
/// There are two kinds of line. The plain one carries the link and battery data (`Signal`, `SBat`, `Bitrate`,
/// `Distance`...). The diagnostic one of newer firmware carries the latency, the signal to noise ratio and the
/// temperatures instead. A field the line does not hold is `None`, so it is left out of the picture and not drawn as
/// zero.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SrtData {
    /// Signal level reported by the goggles.
    pub signal: Option<u8>,
    /// Flight time, in seconds.
    pub flight_time_s: Option<u32>,
    /// Battery voltage of the aircraft, in volts.
    pub sky_battery_v: Option<f32>,
    /// Battery voltage of the goggles, in volts.
    pub ground_battery_v: Option<f32>,
    /// Video latency, in milliseconds.
    pub latency_ms: Option<u32>,
    /// Video bitrate, in megabits per second.
    pub bitrate_mbps: Option<f32>,
    /// Distance from the goggles to the aircraft, in metres.
    pub distance_m: Option<u32>,
    /// Signal to noise ratio at the goggles, in decibels (diagnostic lines only).
    pub ground_snr_db: Option<f32>,
    /// Signal to noise ratio at the aircraft, in decibels (diagnostic lines only).
    pub sky_snr_db: Option<f32>,
    /// Temperature of the goggles, in degrees Celsius (diagnostic lines only).
    pub ground_temp_c: Option<i16>,
    /// Temperature of the video transmitter, in degrees Celsius (diagnostic lines only).
    pub sky_temp_c: Option<i16>,
}

impl SrtData {
    /// Reads a data line of either kind, such as `Signal:4 CH:7 FlightTime:0 SBat:15.9V GBat:7.8V Delay:37ms
    /// Bitrate:25.0Mbps Distance:2m` or `CH:3 MCS:4 GSNR:22.0 SSNR:10.0 Gtemp:71 Stemp:53 Delay:37ms`.
    ///
    /// Fields are told apart by name, so a line may hold some of them or both kinds. Returns `None` if the line has
    /// none of the fields Flight Replay reads, which marks lines that are not data. A field that cannot be read is
    /// left out.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut data = Self::default();
        let mut found = false;
        for field in text.split_whitespace() {
            let Some((key, value)) = field.split_once(':') else {
                continue;
            };
            let known = match key {
                "Signal" => set(&mut data.signal, value.parse().ok()),
                "FlightTime" => set(&mut data.flight_time_s, value.parse().ok()),
                "SBat" => set(&mut data.sky_battery_v, number(value, "V")),
                "GBat" => set(&mut data.ground_battery_v, number(value, "V")),
                "Delay" => set(
                    &mut data.latency_ms,
                    number::<f32>(value, "ms").map(|v| v as u32),
                ),
                "Bitrate" => set(&mut data.bitrate_mbps, number(value, "Mbps")),
                "Distance" => set(
                    &mut data.distance_m,
                    number::<f32>(value, "m").map(|v| v as u32),
                ),
                "GSNR" => set(&mut data.ground_snr_db, value.parse().ok()),
                "SSNR" => set(&mut data.sky_snr_db, value.parse().ok()),
                "Gtemp" => set(&mut data.ground_temp_c, value.parse().ok()),
                "Stemp" => set(&mut data.sky_temp_c, value.parse().ok()),
                _ => false,
            };
            found |= known;
        }
        found.then_some(data)
    }
}

/// Stores a field that was read. Returns whether the name was one of the fields, which is when `value` is `Some`.
fn set<T>(field: &mut Option<T>, value: Option<T>) -> bool {
    *field = value;
    field.is_some()
}

/// Reads a number with its unit, such as `15.9V`. Returns `None` if it cannot be read.
fn number<T: std::str::FromStr>(value: &str, unit: &str) -> Option<T> {
    value.strip_suffix(unit).unwrap_or(value).parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_older_data_line() {
        let line =
            "Signal:4 CH:8 FlightTime:0 SBat:4.7V GBat:7.2V Delay:32ms Bitrate:25Mbps Distance:7m";
        let data = SrtData::parse(line).unwrap();
        assert_eq!(data.signal, Some(4));
        assert_eq!(data.sky_battery_v, Some(4.7));
        assert_eq!(data.ground_battery_v, Some(7.2));
        assert_eq!(data.latency_ms, Some(32));
        assert_eq!(data.bitrate_mbps, Some(25.0));
        assert_eq!(data.distance_m, Some(7));
        assert_eq!(data.ground_temp_c, None);
    }

    #[test]
    fn parses_the_newer_data_line() {
        let line = "Signal:4 CH:7 FlightTime:0 SBat:16.7V GBat:12.5V Delay:25ms Bitrate:25.0Mbps Distance:1m";
        let data = SrtData::parse(line).unwrap();
        assert_eq!(data.latency_ms, Some(25));
        assert_eq!(data.distance_m, Some(1));
    }

    #[test]
    fn parses_the_diagnostic_line_and_leaves_out_what_it_lacks() {
        let line = "CH:3 MCS:4 SP[ 38 152  37 145] GP[ 51  49  62  49] GTP:29 GTP0:00 STP:29 STP0:00 GSNR:22.0 \
            SSNR:10.0 Gtemp:71 Stemp:53 Delay:37ms Frame:58  Gerr:0 SErr:0 10, [iso:0,mode=max, exp:0] \
            SKY:[brF:5662.5, slot0F:5735, freq:5660,5695, s-avrp:-95,-95]";
        let data = SrtData::parse(line).unwrap();
        assert_eq!(data.latency_ms, Some(37));
        assert_eq!(data.ground_snr_db, Some(22.0));
        assert_eq!(data.sky_snr_db, Some(10.0));
        assert_eq!(data.ground_temp_c, Some(71));
        assert_eq!(data.sky_temp_c, Some(53));
        assert_eq!(data.signal, None);
        assert_eq!(data.distance_m, None);
        assert_eq!(data.bitrate_mbps, None);
    }

    #[test]
    fn a_negative_temperature_is_read() {
        let data = SrtData::parse("Stemp:-5 Gtemp:3").unwrap();
        assert_eq!(data.sky_temp_c, Some(-5));
    }

    #[test]
    fn a_field_that_cannot_be_read_is_left_out() {
        let data = SrtData::parse("Signal:4 Delay:fast Distance:").unwrap();
        assert_eq!(data.signal, Some(4));
        assert_eq!(data.latency_ms, None);
        assert_eq!(data.distance_m, None);
    }

    #[test]
    fn a_line_without_any_known_field_is_not_data() {
        assert_eq!(SrtData::parse("broken line without data"), None);
        assert_eq!(SrtData::parse("MCS:4 Frame:60 Gerr:0"), None);
        assert_eq!(SrtData::parse("Delay:fast"), None);
    }
}

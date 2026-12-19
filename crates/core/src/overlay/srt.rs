// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR
//
// Adapted from walksnail-osd-tool, backend/src/overlay/srt.rs (GPL-3.0-only), Copyright (C) Alexander van Saase.
// Modified for Flight Replay: the text is built by a function that can be tested, and the font is passed in.

use ab_glyph::FontRef;
use image::{Rgba, RgbaImage};

use super::text::draw_text;
use crate::srt::{SrtData, SrtField, SrtOptions};

/// Colour of the SRT text.
pub const SRT_TEXT_COLOR: Rgba<u8> = Rgba([240, 240, 240, 255]);

/// Space between two fields of the text.
const FIELD_GAP: &str = "  ";

/// The text of the enabled SRT fields, with two spaces between fields, as drawn on the picture.
///
/// A field the data does not hold (the diagnostic lines have no distance, the plain ones no temperature) is left
/// out, whatever the options say.
#[must_use]
pub fn srt_text(data: &SrtData, options: &SrtOptions) -> String {
    let fields: Vec<String> = SrtField::ALL
        .into_iter()
        .filter(|field| options.is_on(*field))
        .filter_map(|field| field_text(field, data))
        .collect();
    fields.join(FIELD_GAP)
}

/// The text of one field, or `None` if the data does not hold it.
fn field_text(field: SrtField, data: &SrtData) -> Option<String> {
    match field {
        SrtField::Time => time(data),
        SrtField::SkyBattery => volts("SBat", data.sky_battery_v),
        SrtField::GroundBattery => volts("GBat", data.ground_battery_v),
        SrtField::Signal => data.signal.map(|v| format!("Signal:{v}")),
        SrtField::Latency => data.latency_ms.map(|v| format!("Latency:{v:>3}ms")),
        SrtField::Bitrate => data.bitrate_mbps.map(|v| format!("Bitrate:{v:>4.1}Mbps")),
        SrtField::Distance => data.distance_m.map(distance),
        SrtField::SkyTemp => data.sky_temp_c.map(|v| format!("VTX:{v}\u{b0}C")),
        SrtField::GroundTemp => data.ground_temp_c.map(|v| format!("Goggles:{v}\u{b0}C")),
        SrtField::Snr => snr(data),
    }
}

fn time(data: &SrtData) -> Option<String> {
    data.flight_time_s
        .map(|s| format!("Time:{}:{:0>2}", s / 60, s % 60))
}

fn volts(name: &str, value: Option<f32>) -> Option<String> {
    value.map(|v| format!("{name}:{v:>4.1}V"))
}

fn distance(metres: u32) -> String {
    if metres > 999 {
        format!("Distance:{:.2}km", f64::from(metres) / 1000.0)
    } else {
        format!("Distance:{metres:>3}m")
    }
}

/// The ratios of the goggles and of the aircraft, in that order. Both are read together, so one without the other
/// is left out.
fn snr(data: &SrtData) -> Option<String> {
    let (ground, sky) = (data.ground_snr_db?, data.sky_snr_db?);
    Some(format!("SNR:{ground:.1}/{sky:.1}dB"))
}

/// Draws the enabled SRT fields on `canvas`.
///
/// The position and the text height follow the options: the position is a percentage of the picture, and the
/// height is `scale` pixels for a 1080p picture.
pub fn draw_srt(canvas: &mut RgbaImage, data: &SrtData, font: &FontRef<'_>, options: &SrtOptions) {
    let text = srt_text(data, options);
    if text.is_empty() {
        return;
    }
    let (width, height) = canvas.dimensions();
    let x = options.position_percent.0 / 100.0 * width as f32;
    let y = options.position_percent.1 / 100.0 * height as f32;
    let px_height = options.scale / 1080.0 * height as f32;
    draw_text(canvas, font, px_height, x, y, &text, SRT_TEXT_COLOR);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> SrtData {
        SrtData {
            signal: Some(4),
            flight_time_s: Some(125),
            sky_battery_v: Some(15.9),
            ground_battery_v: Some(7.8),
            latency_ms: Some(37),
            bitrate_mbps: Some(25.0),
            distance_m: Some(2),
            ..SrtData::default()
        }
    }

    #[test]
    fn default_fields_match_the_recording_layout() {
        let text = srt_text(&data(), &SrtOptions::default());
        assert_eq!(
            text,
            "Signal:4  Latency: 37ms  Bitrate:25.0Mbps  Distance:  2m"
        );
    }

    #[test]
    fn all_fields_and_long_distances() {
        let options = SrtOptions {
            show_time: true,
            show_sky_battery: true,
            show_ground_battery: true,
            ..SrtOptions::default()
        };
        let mut far = data();
        far.distance_m = Some(1234);
        assert_eq!(
            srt_text(&far, &options),
            "Time:2:05  SBat:15.9V  GBat: 7.8V  Signal:4  Latency: 37ms  Bitrate:25.0Mbps  Distance:1.23km"
        );
    }

    #[test]
    fn nothing_enabled_gives_no_text() {
        let options = SrtOptions {
            show_signal: false,
            show_latency: false,
            show_bitrate: false,
            show_distance: false,
            ..SrtOptions::default()
        };
        assert_eq!(srt_text(&data(), &options), "");
    }

    fn diagnostic() -> SrtData {
        SrtData::parse("CH:3 GSNR:22.0 SSNR:10.0 Gtemp:71 Stemp:53 Delay:37ms").unwrap()
    }

    #[test]
    fn the_diagnostic_fields_are_drawn_when_enabled() {
        let options = SrtOptions {
            show_sky_temp: true,
            show_ground_temp: true,
            show_snr: true,
            ..SrtOptions::default()
        };
        assert_eq!(
            srt_text(&diagnostic(), &options),
            "Latency: 37ms  VTX:53\u{b0}C  Goggles:71\u{b0}C  SNR:22.0/10.0dB"
        );
    }

    #[test]
    fn a_field_the_line_lacks_is_left_out_and_not_drawn_as_zero() {
        // The default options ask for signal, bitrate and distance, which a diagnostic line does not hold.
        assert_eq!(
            srt_text(&diagnostic(), &SrtOptions::default()),
            "Latency: 37ms"
        );
        // And the plain line has no temperature.
        let options = SrtOptions {
            show_sky_temp: true,
            ..SrtOptions::default()
        };
        assert!(!srt_text(&data(), &options).contains("VTX"));
    }

    #[test]
    fn the_srt_font_has_the_degree_sign() {
        use ab_glyph::Font;
        assert_ne!(crate::overlay::srt_font().glyph_id('\u{b0}').0, 0);
    }
}

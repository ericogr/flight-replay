// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! What is drawn on the frame at a time of the video: the OSD screen that is current then, and the SRT data of then.
//!
//! The render and the previews of an application draw with this, so that a preview shows what the render will draw.

use ab_glyph::FontRef;
use image::RgbaImage;

use super::{draw_osd, draw_srt};
use crate::assets::SRT_FONT;
use crate::font::ScaledFont;
use crate::osd::{OsdFile, OsdOptions};
use crate::srt::{SrtFile, SrtOptions};
use crate::timeline::Timeline;

/// The font of the SRT text, which is compiled into the program.
#[must_use]
pub fn srt_font() -> FontRef<'static> {
    FontRef::try_from_slice(SRT_FONT).expect("the font compiled into the program is valid")
}

/// The OSD of a video, ready to be drawn on its frames.
#[derive(Debug, Clone, Copy)]
pub struct OsdOverlay<'a> {
    /// The recording.
    pub file: &'a OsdFile,
    /// The glyphs, at the size of the frames.
    pub font: &'a ScaledFont,
    /// Position and masks, in pixels of the frames.
    pub options: &'a OsdOptions,
    /// Which screen of the recording is current at a time of the video.
    pub timeline: &'a Timeline,
}

/// The SRT data of a video, ready to be drawn on its frames.
#[derive(Debug, Clone, Copy)]
pub struct SrtOverlay<'a> {
    /// The subtitles, on the timeline of the video.
    pub file: &'a SrtFile,
    /// Which fields are drawn, and where.
    pub options: &'a SrtOptions,
    /// The font of the text (see [`srt_font`]).
    pub font: &'a FontRef<'static>,
}

/// Draws the OSD and the SRT data of video time `time_s` on `canvas`. Either may be left out.
pub fn draw_frame(
    canvas: &mut RgbaImage,
    time_s: f64,
    osd: Option<&OsdOverlay<'_>>,
    srt: Option<&SrtOverlay<'_>>,
) {
    if let Some(osd) = osd {
        draw_osd(
            canvas,
            osd.timeline.osd_frame(osd.file, time_s),
            osd.font,
            osd.options,
        );
    }
    if let Some(srt) = srt
        && let Some(data) = srt.file.cue_at(time_s).and_then(|cue| cue.data.as_ref())
    {
        draw_srt(canvas, data, srt.font, srt.options);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_srt_font_is_valid() {
        let _ = srt_font();
    }
}

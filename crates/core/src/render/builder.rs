// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Making a [`RenderPlan`] from what the user chose.
//!
//! The wizard, the queue and a future command-line tool all choose the same things (the files, the settings and the
//! output), so this is the one place where they become a plan.

use std::path::PathBuf;

use super::{
    EncoderChoice, OsdLayer, OutputPlan, Overwrite, RenderPlan, SrtLayer, VideoOutput, Window,
};
use crate::config::{OutputSettings, Settings};
use crate::ffmpeg::EncoderInfo;
use crate::font::OsdFont;
use crate::footage::Footage;
use crate::osd::{JoinPart, OsdFile};
use crate::srt::SrtFile;
use crate::telemetry::Recording;
use crate::timeline::SyncOptions;

/// What a plan is made from.
pub struct PlanInputs<'a> {
    /// The video: one file, or several that follow one another.
    pub footage: Footage,
    /// The OSD recording (the joined one, when there are several files).
    pub osd: Option<&'a OsdFile>,
    /// Where each `.osd` file sits in the recording, and what it is called. Empty without a recording.
    pub osd_parts: &'a [JoinPart],
    /// The telemetry read from the picture, used for the sound when there is no `.osd` file.
    pub picture_telemetry: Option<&'a Recording>,
    /// The subtitles, on the timeline of the whole video (see [`crate::srt::SrtFile::join`] for several files).
    pub srt: Option<&'a SrtFile>,
    /// The OSD font.
    pub font: Option<&'a OsdFont>,
    /// What to draw, and how.
    pub settings: &'a Settings,
    /// The encoders FFmpeg has, to find the options of the chosen one.
    pub encoders: &'a [EncoderInfo],
    /// Synchronisation of the video and the OSD.
    pub sync: SyncOptions,
    /// Render only a stretch of the video.
    pub window: Option<Window>,
    /// The output file.
    pub output: PathBuf,
    /// Replace the output if it exists.
    pub overwrite: bool,
    /// Replace the sound of a video that already has some.
    pub replace_audio: bool,
}

/// The encoder the settings name, with the options FFmpeg needs for it. `None` when none is chosen.
#[must_use]
pub fn encoder_choice(output: &OutputSettings, encoders: &[EncoderInfo]) -> Option<EncoderChoice> {
    if output.encoder.is_empty() {
        return None;
    }
    let extra_args = encoders
        .iter()
        .find(|e| e.name == output.encoder)
        .map(|e| e.extra_args.clone())
        .unwrap_or_default();
    Some(EncoderChoice {
        name: output.encoder.clone(),
        extra_args,
        bitrate_mbps: output.bitrate_mbps,
        upscale_1440p: output.upscale_1440p,
    })
}

/// Builds the plan, or says everything that is wrong with it, in words for the user.
pub fn build_plan(inputs: &PlanInputs<'_>) -> Result<RenderPlan, Vec<String>> {
    let settings = inputs.settings;
    let output = &settings.output;
    let mut problems = Vec::new();
    let draws = settings.draw_osd || settings.draw_srt;

    let video_output = if draws {
        if let Some(choice) = encoder_choice(output, inputs.encoders) {
            VideoOutput::Encode(choice)
        } else {
            problems.push("Choose a video encoder.".to_owned());
            VideoOutput::Copy
        }
    } else {
        VideoOutput::Copy
    };

    let osd_layer = match (inputs.font, settings.draw_osd) {
        (Some(font), true) => Some(OsdLayer {
            font: font.sheet_for(inputs.footage.info().height).clone(),
            options: settings.osd.clone(),
        }),
        (None, true) => {
            problems.push("Choose the OSD font file.".to_owned());
            None
        }
        _ => None,
    };
    let srt_layer = match (inputs.srt, settings.draw_srt) {
        (Some(file), true) => Some(SrtLayer {
            file: file.clone(),
            options: settings.srt.clone(),
        }),
        (None, true) => {
            problems.push("The SRT data cannot be drawn without an .srt file.".to_owned());
            None
        }
        _ => None,
    };

    let needs_osd = settings.draw_osd || settings.make_sound;
    let osd = needs_osd.then(|| inputs.osd.cloned()).flatten();
    let plan = RenderPlan {
        footage: inputs.footage.clone(),
        osd_parts: if osd.is_some() {
            inputs.osd_parts.to_vec()
        } else {
            Vec::new()
        },
        osd,
        picture_telemetry: (settings.make_sound && inputs.osd.is_none())
            .then(|| inputs.picture_telemetry.cloned())
            .flatten(),
        osd_layer,
        srt_layer,
        chroma_key: (output.chroma_key && draws).then_some(output.chroma_key_color),
        sound: settings.make_sound.then(|| settings.sound.clone()),
        sync: inputs.sync,
        window: inputs.window,
        output: OutputPlan {
            path: inputs.output.clone(),
            video: video_output,
            audio_bitrate_kbps: output.audio_bitrate_kbps,
            faststart: output.faststart,
            overwrite: if inputs.overwrite {
                Overwrite::Replace
            } else {
                Overwrite::Refuse
            },
            replace_audio: inputs.replace_audio,
        },
    };
    match plan.validate() {
        Ok(()) if problems.is_empty() => Ok(plan),
        Ok(()) => Err(problems),
        Err(more) => {
            problems.extend(more);
            Err(problems)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::{Codec, VideoInfo};

    fn info() -> VideoInfo {
        VideoInfo {
            codec: "h264".into(),
            width: 1280,
            height: 720,
            frame_rate: 60.0,
            nominal_frame_rate: 60.0,
            duration_s: 3.0,
            frame_count: 180,
            audio_streams: 0,
            audio_duration_s: None,
        }
    }

    fn encoders() -> Vec<EncoderInfo> {
        vec![EncoderInfo {
            name: "libx264".into(),
            codec: Codec::H264,
            hardware: false,
            extra_args: vec!["-preset".into(), "fast".into()],
            works: true,
        }]
    }

    fn inputs<'a>(settings: &'a Settings, encoders: &'a [EncoderInfo]) -> PlanInputs<'a> {
        PlanInputs {
            footage: Footage::single("a.mp4".into(), info()),
            osd: None,
            osd_parts: &[],
            picture_telemetry: None,
            srt: None,
            font: None,
            settings,
            encoders,
            sync: SyncOptions::default(),
            window: None,
            output: "out.mp4".into(),
            overwrite: false,
            replace_audio: false,
        }
    }

    #[test]
    fn the_encoder_comes_with_its_own_options() {
        let settings = Settings::default();
        let choice = encoder_choice(&settings.output, &encoders()).unwrap();
        assert_eq!(choice.name, "libx264");
        assert_eq!(choice.extra_args, ["-preset", "fast"]);

        let mut none = settings.output;
        none.encoder.clear();
        assert_eq!(encoder_choice(&none, &encoders()), None);
    }

    #[test]
    fn a_plan_that_draws_needs_a_font_and_the_files_it_draws() {
        let encoders = encoders();
        let settings = Settings {
            draw_osd: true,
            draw_srt: true,
            make_sound: false,
            ..Settings::default()
        };
        let Err(problems) = build_plan(&inputs(&settings, &encoders)) else {
            panic!("nothing to draw with");
        };
        assert!(problems.iter().any(|p| p.contains("font")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains(".srt")), "{problems:?}");
    }

    /// A font with a sheet for 720p and one for 1080p.
    fn two_sizes() -> OsdFont {
        let sheet = |size: crate::font::CharacterSize| {
            crate::font::FontSheet::from_image(&image::RgbaImage::new(
                size.width(),
                size.height() * 256,
            ))
            .unwrap()
        };
        OsdFont::new(
            sheet(crate::font::CharacterSize::Small),
            vec![sheet(crate::font::CharacterSize::Large)],
        )
    }

    #[test]
    fn the_plan_takes_the_sheet_that_suits_the_video() {
        use crate::font::CharacterSize;
        use crate::osd::Firmware;

        let encoders = encoders();
        let settings = Settings {
            draw_osd: true,
            draw_srt: false,
            make_sound: false,
            ..Settings::default()
        };
        let osd = OsdFile {
            firmware: Firmware::Inav,
            columns: 1,
            rows: 1,
            frames: Vec::new(),
            trailing_bytes: 0,
        };
        let font = two_sizes();
        let parts = [JoinPart {
            name: "a.osd".into(),
            start_s: 0.0,
            end_s: 3.0,
            frames: 0,
        }];
        let sheet_of = |height: u32| {
            let mut inputs = inputs(&settings, &encoders);
            inputs.osd = Some(&osd);
            inputs.osd_parts = &parts;
            inputs.font = Some(&font);
            let mut video = info();
            video.height = height;
            inputs.footage = Footage::single("a.mp4".into(), video);
            build_plan(&inputs)
                .expect("a plan")
                .osd_layer
                .expect("the OSD is drawn")
                .font
                .layout()
                .size
        };
        assert_eq!(sheet_of(720), CharacterSize::Small);
        assert_eq!(sheet_of(1080), CharacterSize::Large);
    }

    #[test]
    fn a_plan_that_draws_needs_an_encoder() {
        let mut settings = Settings {
            draw_srt: true,
            draw_osd: false,
            make_sound: false,
            ..Settings::default()
        };
        settings.output.encoder.clear();
        let problems = build_plan(&inputs(&settings, &[])).expect_err("no encoder");
        assert!(
            problems.iter().any(|p| p.contains("encoder")),
            "{problems:?}"
        );
    }
}

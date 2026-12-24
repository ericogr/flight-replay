// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR
//
// The overlay pipeline is based on walksnail-osd-tool, backend/src/ffmpeg/render.rs (GPL-3.0-only), Copyright (C)
// Alexander van Saase, and the sound pipeline on fpv-motorsound, internal/pipeline/render.go (Apache-2.0, Copyright
// 2026 EricoGR). Modified for Flight Replay: one pipeline for both, with progress events, cancellation and checks.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ab_glyph::FontRef;
use image::RgbaImage;

use super::events::{Event, Stage};
use super::plan::{Mode, Overwrite, RenderPlan, ResolvedWindow, VideoOutput};
use crate::audio::{pcm16le, write_wav_header};
use crate::cancel::CancelToken;
use crate::display;
use crate::ffmpeg::{
    AudioInput, EncodeJob, EncodeProcess, FfmpegError, FrameReader, Tools, VideoEncoding,
    VideoInput, probe,
};
use crate::font::{CharacterSize, ScaledFont};
use crate::footage::Slice;
use crate::osd::OsdFile;
use crate::overlay::{self, OsdOverlay, SrtOverlay, chroma_background};
use crate::paths::{file_name, folder_or_current, free_space, has_room, parent_folder};
use crate::screen::PICTURE_SOURCE;
use crate::synth::{
    Engine, EngineError, RenderStats, SignalError, SignalSet, SoundSettings, frames_for,
};
use crate::telemetry::{Recording, RecordingError};
use crate::timeline::{SyncTolerance, Timeline};

/// Frames of sound made at a time.
const BLOCK_FRAMES: u64 = 8192;
/// A progress event is sent every this many video frames.
const PROGRESS_EVERY: u64 = 15;
/// How far the sound and the picture of the output may differ in length before the check warns, in seconds. AAC adds
/// a little padding, so a few tens of milliseconds are normal.
const DURATION_TOLERANCE_S: f64 = 0.05;

/// Why a render did not finish.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// The plan cannot run.
    #[error("the render cannot start:\n  - {}", .0.join("\n  - "))]
    InvalidPlan(Vec<String>),
    /// The output exists and the plan does not allow replacing it.
    #[error("{} already exists", .0.display())]
    OutputExists(PathBuf),
    /// The video has sound and the plan does not allow replacing it.
    #[error("the video already has sound. Allow replacing it to add the new sound")]
    SourceHasAudio,
    /// There is not enough free space for the temporary sound file.
    #[error(
        "the sound of this render needs about {} of free space in {}, and only {} are free",
        display::size(*.needed), .dir.display(), display::size(*.available)
    )]
    NotEnoughSpace {
        /// Bytes the sound file needs.
        needed: u64,
        /// Bytes that are free.
        available: u64,
        /// The folder the file goes in.
        dir: PathBuf,
    },
    /// The render was cancelled. Nothing is left behind.
    #[error("the render was cancelled")]
    Cancelled,
    /// FFmpeg failed.
    #[error(transparent)]
    Ffmpeg(#[from] FfmpegError),
    /// The telemetry could not be read.
    #[error(transparent)]
    Recording(#[from] RecordingError),
    /// The recording lacks what the sound needs.
    #[error(transparent)]
    Signals(#[from] SignalError),
    /// The sound settings are not valid.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// A file could not be written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// What the output file turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputCheck {
    /// Codec of the video stream.
    pub codec: String,
    /// Duration of the video stream, in seconds.
    pub video_duration_s: f64,
    /// Duration of the sound, in seconds, if there is any.
    pub audio_duration_s: Option<f64>,
    /// Number of video frames.
    pub frames: u64,
}

/// What a finished render produced.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// The output file.
    pub output: PathBuf,
    /// The stretch of the video that was rendered.
    pub window: ResolvedWindow,
    /// How the render was done.
    pub mode: Mode,
    /// Peak and level of the sound, if there is one.
    pub audio_stats: Option<RenderStats>,
    /// Everything worth telling the user.
    pub warnings: Vec<String>,
    /// What the output file holds.
    pub check: Option<OutputCheck>,
    /// How long the render took.
    pub elapsed: Duration,
}

/// Collects the events and the warnings of a render.
struct Reporter<'a> {
    on_event: &'a mut dyn FnMut(Event),
    warnings: Vec<String>,
}

impl Reporter<'_> {
    fn stage(&mut self, stage: Stage) {
        (self.on_event)(Event::Stage(stage));
    }

    fn progress(&mut self, stage: Stage, done: u64, total: u64) {
        (self.on_event)(Event::Progress { stage, done, total });
    }

    fn warn(&mut self, text: impl Into<String>) {
        let text = text.into();
        (self.on_event)(Event::Warning(text.clone()));
        self.warnings.push(text);
    }
}

/// Renders the plan: the sound alone with the video copied, or the picture drawn and encoded again, with or without
/// sound.
///
/// `on_event` is called with the progress. When `cancel` is cancelled, the render stops and removes the files it
/// wrote.
pub fn render(
    tools: &Tools,
    plan: &RenderPlan,
    cancel: &CancelToken,
    on_event: &mut dyn FnMut(Event),
) -> Result<Outcome, RenderError> {
    let started = Instant::now();
    plan.validate().map_err(RenderError::InvalidPlan)?;
    if plan.output.path.exists() && plan.output.overwrite == Overwrite::Refuse {
        return Err(RenderError::OutputExists(plan.output.path.clone()));
    }
    if plan.sound.is_some() && plan.footage.info().audio_streams > 0 && !plan.output.replace_audio {
        return Err(RenderError::SourceHasAudio);
    }
    let mut reporter = Reporter {
        on_event,
        warnings: Vec::new(),
    };
    reporter.stage(Stage::Preparing);
    let window = plan.resolved_window();
    let mode = plan.mode();

    let timeline = plan
        .osd
        .as_ref()
        .map(|osd| check_sync(plan, osd, &mut reporter))
        .or_else(|| {
            plan.picture_telemetry
                .is_some()
                .then(|| Timeline::of_picture(plan.sync, plan.footage.info().duration_s))
        });
    let sound = prepare_sound(plan, &mut reporter)?;
    if mode == Mode::Overlay && plan.sound.is_none() && plan.footage.info().audio_streams > 0 {
        reporter.warn("the sound of the input video is not kept in the output");
    }
    if mode == Mode::Overlay {
        // Another codec does not matter when the pictures are decoded, but another rate is put on the first one's.
        for difference in plan.footage.rate_differences() {
            reporter.warn(format!(
                "the videos run at different rates ({difference}): all are put at the rate of the first"
            ));
        }
    }
    if let Some(parent) = parent_folder(&plan.output.path) {
        fs::create_dir_all(parent)?;
    }

    let (output, audio_stats) = match mode {
        Mode::SoundOnly => {
            let sound = sound
                .as_ref()
                .expect("a plan without drawing has sound: validate checked");
            let timeline = timeline.expect("the sound has telemetry");
            let stats = sound_only(tools, plan, window, timeline, sound, cancel, &mut reporter)?;
            (plan.output.path.clone(), Some(stats))
        }
        Mode::Overlay => overlay(
            tools,
            plan,
            window,
            timeline,
            sound.as_ref(),
            cancel,
            &mut reporter,
        )?,
    };

    reporter.stage(Stage::Checking);
    let check = match check_output(tools, &output, window) {
        Ok((check, warnings)) => {
            for warning in warnings {
                reporter.warn(warning);
            }
            Some(check)
        }
        Err(error) => {
            reporter.warn(format!(
                "the output could not be opened to check it: {error}"
            ));
            None
        }
    };
    Ok(Outcome {
        output,
        window,
        mode,
        audio_stats,
        warnings: reporter.warnings,
        check,
        elapsed: started.elapsed(),
    })
}

/// Maps video time to telemetry time, and warns if the telemetry does not span the video. With several videos each is
/// checked against its own recording, and a warning names the video.
fn check_sync(plan: &RenderPlan, osd: &OsdFile, reporter: &mut Reporter<'_>) -> Timeline {
    let legs = plan
        .footage
        .legs(&plan.osd_parts)
        .expect("validate checked that the recordings fit the videos");
    let timeline = Timeline::joined(plan.sync, &legs);
    let tolerance = SyncTolerance::default();
    if legs.len() == 1 {
        let end_s = osd
            .frames
            .last()
            .map_or(0.0, |f| f64::from(f.time_ms) / 1000.0);
        let video_s = plan.footage.info().duration_s;
        for warning in timeline.check(video_s, end_s, tolerance) {
            reporter.warn(warning.to_string());
        }
        return timeline;
    }
    for (part, leg) in plan.footage.parts().iter().zip(&legs) {
        let video_s = part.info.duration_s;
        let own = Timeline::new(plan.sync, video_s, leg.osd_duration_s);
        for warning in own.check(video_s, leg.osd_duration_s, tolerance) {
            reporter.warn(format!("{}: {warning}", file_name(&part.path)));
        }
    }
    timeline
}

/// The sound of a plan: how it is made, and the signals it follows.
struct Sound<'a> {
    settings: &'a SoundSettings,
    signals: SignalSet,
}

impl Sound<'_> {
    /// How many audio frames (one sample for each channel) the window takes.
    fn frames(&self, window: ResolvedWindow) -> u64 {
        frames_for(window.duration_s, self.settings.audio.sample_rate) as u64
    }

    /// How many bytes of 16-bit samples the window takes.
    fn bytes(&self, window: ResolvedWindow) -> u64 {
        self.frames(window) * u64::from(self.settings.audio.channels) * 2
    }
}

/// Reads the telemetry for the sound, if the plan has sound, and warns about what is missing.
fn prepare_sound<'a>(
    plan: &'a RenderPlan,
    reporter: &mut Reporter<'_>,
) -> Result<Option<Sound<'a>>, RenderError> {
    let Some(settings) = &plan.sound else {
        return Ok(None);
    };
    let signals = if let Some(osd) = &plan.osd {
        let recording = Recording::decode(osd)?;
        let name = plan
            .osd_parts
            .first()
            .map_or_else(|| "the .osd".to_owned(), |part| part.name.clone());
        SignalSet::collect(&recording.table, settings, &name, recording.frames)?
    } else if let Some(recording) = &plan.picture_telemetry {
        SignalSet::collect(&recording.table, settings, PICTURE_SOURCE, recording.frames)?
    } else {
        return Ok(None);
    };
    for warning in &signals.warnings {
        reporter.warn(warning.clone());
    }
    Ok(Some(Sound { settings, signals }))
}

/// Makes the sound of the window, a block at a time, and hands each block to `write` as 16-bit samples. Stops with
/// [`RenderError::Cancelled`] when asked.
fn make_sound(
    sound: &Sound<'_>,
    timeline: Timeline,
    window: ResolvedWindow,
    cancel: &CancelToken,
    reporter: &mut Reporter<'_>,
    mut write: impl FnMut(&[u8]) -> Result<(), RenderError>,
) -> Result<RenderStats, RenderError> {
    let mut engine = Engine::new(
        sound.settings.clone(),
        sound.signals.controls(),
        timeline,
        window.start_s,
    )?;
    let total = sound.frames(window);
    reporter.stage(Stage::Audio);
    let mut done = 0;
    while done < total {
        if cancel.is_cancelled() {
            return Err(RenderError::Cancelled);
        }
        let block = BLOCK_FRAMES.min(total - done);
        write(&pcm16le(&engine.render_s16(block as usize)))?;
        done += block;
        reporter.progress(Stage::Audio, done, total);
    }
    Ok(engine.stats())
}

/// The video stream is copied and the sound is written to FFmpeg as it is made.
fn sound_only(
    tools: &Tools,
    plan: &RenderPlan,
    window: ResolvedWindow,
    timeline: Timeline,
    sound: &Sound<'_>,
    cancel: &CancelToken,
    reporter: &mut Reporter<'_>,
) -> Result<RenderStats, RenderError> {
    let job = sound_only_job(plan, window, sound.settings);
    let mut process = EncodeProcess::spawn(tools, &job)?;
    let made = make_sound(sound, timeline, window, cancel, reporter, |pcm| {
        process.write(pcm).map_err(RenderError::from)
    });
    let stats = match made {
        Ok(stats) => stats,
        Err(error) => {
            process.abort();
            return Err(error);
        }
    };
    reporter.stage(Stage::Finishing);
    process.finish()?;
    Ok(stats)
}

/// The FFmpeg job of a render that only adds sound: the video is copied and the sound comes on standard input.
fn sound_only_job(
    plan: &RenderPlan,
    window: ResolvedWindow,
    settings: &SoundSettings,
) -> EncodeJob {
    EncodeJob {
        video: VideoInput::Copy {
            paths: plan
                .footage
                .parts()
                .iter()
                .map(|part| part.path.clone())
                .collect(),
            start_s: window.start_s,
        },
        audio: AudioInput::PcmStdin {
            sample_rate: settings.audio.sample_rate,
            channels: settings.audio.channels,
        },
        encoding: None,
        audio_bitrate_kbps: plan.output.audio_bitrate_kbps,
        faststart: plan.output.faststart,
        duration_s: Some(window.duration_s),
        output: plan.output.path.clone(),
    }
}

/// The FFmpeg job of a render that draws on the picture: raw frames on standard input, and the sound from a WAV file.
fn overlay_job(plan: &RenderPlan, window: ResolvedWindow, audio: AudioInput) -> EncodeJob {
    let VideoOutput::Encode(choice) = &plan.output.video else {
        unreachable!("validate: drawing needs an encoder");
    };
    EncodeJob {
        video: VideoInput::Raw {
            width: plan.footage.info().width,
            height: plan.footage.info().height,
            frame_rate: plan.footage.info().nominal_frame_rate,
        },
        audio,
        encoding: Some(VideoEncoding {
            encoder: choice.name.clone(),
            bitrate_mbps: choice.bitrate_mbps,
            extra_args: choice.extra_args.clone(),
            upscale_1440p: choice.upscale_1440p,
        }),
        audio_bitrate_kbps: plan.output.audio_bitrate_kbps,
        faststart: plan.output.faststart,
        duration_s: Some(window.duration_s),
        output: plan.output.path.clone(),
    }
}

/// The FFmpeg command lines a render would run, for showing to the user before it starts. The sound is made by
/// Flight Replay itself and is not a command.
#[must_use]
pub fn command_preview(plan: &RenderPlan, ffmpeg: &Path) -> Vec<String> {
    let window = plan.resolved_window();
    match plan.mode() {
        Mode::SoundOnly => {
            let settings = plan.sound.clone().unwrap_or_default();
            vec![sound_only_job(plan, window, &settings).command_line(ffmpeg)]
        }
        Mode::Overlay => {
            let audio = if plan.sound.is_some() {
                AudioInput::WavFile {
                    path: temp_wav_path(&plan.output.path),
                }
            } else {
                AudioInput::None
            };
            let mut lines = Vec::new();
            if plan.chroma_key.is_none() {
                let footage = &plan.footage;
                let rate = footage.info().nominal_frame_rate;
                lines.extend(
                    footage
                        .slices(window.start_s, Some(window.duration_s))
                        .iter()
                        .map(|slice| {
                            FrameReader::command_line(
                                ffmpeg,
                                footage.path(slice.part),
                                &footage.decode_options(slice, rate),
                            )
                        }),
                );
            }
            lines.push(overlay_job(plan, window, audio).command_line(ffmpeg));
            lines
        }
    }
}

/// A file that is removed when it goes out of scope.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// What is drawn on every frame.
struct Layers<'a> {
    plan: &'a RenderPlan,
    font: Option<ScaledFont>,
    srt_font: FontRef<'static>,
    timeline: Option<Timeline>,
}

impl<'a> Layers<'a> {
    fn new(plan: &'a RenderPlan, timeline: Option<Timeline>) -> Self {
        Self {
            plan,
            font: plan.osd_layer.as_ref().map(|layer| {
                layer
                    .font
                    .scaled(CharacterSize::for_video_height(plan.footage.info().height))
            }),
            srt_font: overlay::srt_font(),
            timeline,
        }
    }

    /// Draws the OSD and the SRT data of video time `time_s` on the picture.
    fn draw(&self, canvas: &mut RgbaImage, time_s: f64) {
        let osd = match (
            &self.plan.osd_layer,
            &self.font,
            &self.plan.osd,
            &self.timeline,
        ) {
            (Some(layer), Some(font), Some(file), Some(timeline)) => Some(OsdOverlay {
                file,
                font,
                options: &layer.options,
                timeline,
            }),
            _ => None,
        };
        let srt = self.plan.srt_layer.as_ref().map(|layer| SrtOverlay {
            file: &layer.file,
            options: &layer.options,
            font: &self.srt_font,
        });
        overlay::draw_frame(canvas, time_s, osd.as_ref(), srt.as_ref());
    }
}

/// The picture is drawn on and encoded again. The sound, if any, is made first, into a temporary WAV file.
fn overlay(
    tools: &Tools,
    plan: &RenderPlan,
    window: ResolvedWindow,
    timeline: Option<Timeline>,
    sound: Option<&Sound<'_>>,
    cancel: &CancelToken,
    reporter: &mut Reporter<'_>,
) -> Result<(PathBuf, Option<RenderStats>), RenderError> {
    let rate = plan.footage.info().nominal_frame_rate;
    let slices = plan.footage.slices(window.start_s, Some(window.duration_s));
    let total = slices.iter().map(|slice| slice.frames(rate)).sum();

    // The sound first, into a file next to the output. The guard removes it on every way out.
    let mut audio_stats = None;
    let (audio, _wav_guard) = match sound {
        Some(sound) => {
            let path = temp_wav_path(&plan.output.path);
            check_free_space(folder_or_current(&path), sound.bytes(window))?;
            let guard = TempFile(path.clone());
            let timeline = timeline.clone().expect("the sound has telemetry");
            audio_stats = Some(write_wav(&path, sound, timeline, window, cancel, reporter)?);
            (AudioInput::WavFile { path }, Some(guard))
        }
        None => (AudioInput::None, None),
    };

    let job = overlay_job(plan, window, audio);
    let mut process = EncodeProcess::spawn(tools, &job)?;
    let mut painter = Painter {
        tools,
        plan,
        layers: Layers::new(plan, timeline),
        done: 0,
        total,
    };
    reporter.stage(Stage::Video);
    for slice in &slices {
        if let Err(error) = painter.paint(slice, &mut process, cancel, reporter) {
            process.abort();
            return Err(error);
        }
    }
    reporter.stage(Stage::Finishing);
    process.finish()?;
    Ok((plan.output.path.clone(), audio_stats))
}

/// Draws on the frames of the videos, a stretch at a time, and hands them to the encoder.
struct Painter<'a> {
    tools: &'a Tools,
    plan: &'a RenderPlan,
    layers: Layers<'a>,
    /// How many frames have gone to the encoder, and how many will in all.
    done: u64,
    total: u64,
}

impl Painter<'_> {
    /// Draws the frames of one stretch of one video and writes them to the encoder. Stops with
    /// [`RenderError::Cancelled`] when asked: the caller then aborts the encoder.
    fn paint(
        &mut self,
        slice: &Slice,
        process: &mut EncodeProcess,
        cancel: &CancelToken,
        reporter: &mut Reporter<'_>,
    ) -> Result<(), RenderError> {
        let plan = self.plan;
        let info = plan.footage.info();
        let rate = info.nominal_frame_rate;
        let expected = slice.frames(rate);
        let mut reader = match plan.chroma_key {
            Some(_) => None,
            None => Some(FrameReader::open(
                self.tools,
                plan.footage.path(slice.part),
                &plan.footage.decode_options(slice, rate),
            )?),
        };
        let mut buffer: Vec<u8> = Vec::new();
        // The frame before the last one, kept clean, for a video that ends one frame early (see below).
        let mut spare: Vec<u8> = Vec::new();
        for index in 0..expected {
            if cancel.is_cancelled() {
                return Err(RenderError::Cancelled);
            }
            let mut canvas = match (&mut reader, plan.chroma_key) {
                (Some(reader), _) => {
                    if !reader.read_frame(&mut buffer)? {
                        // The video ended a frame early. Its last picture is held for the missing frame, so that
                        // what follows (the next video, the sound) keeps its place.
                        if index + 1 != expected || spare.is_empty() {
                            break;
                        }
                        buffer.clone_from(&spare);
                    } else if index + 2 == expected {
                        spare.clone_from(&buffer);
                    }
                    RgbaImage::from_raw(info.width, info.height, std::mem::take(&mut buffer))
                        .expect("the reader gives whole frames")
                }
                (None, Some(color)) => chroma_background(info.width, info.height, color),
                (None, None) => unreachable!("a plan without a chroma key reads the video"),
            };
            self.layers
                .draw(&mut canvas, slice.at_s + index as f64 / rate);

            process.write(canvas.as_raw())?;
            buffer = canvas.into_raw();
            self.done += 1;
            if self.done.is_multiple_of(PROGRESS_EVERY) || self.done == self.total {
                reporter.progress(Stage::Video, self.done, self.total);
            }
        }
        if let Some(reader) = reader {
            reader.cancel(); // the rest of the video is not needed
        }
        Ok(())
    }
}

/// Stops before the sound is made if the folder of the temporary sound file cannot hold it. A folder whose free
/// space cannot be read is not blocked.
fn check_free_space(dir: &Path, needed: u64) -> Result<(), RenderError> {
    match free_space(dir) {
        Some(available) if !has_room(available, needed) => Err(RenderError::NotEnoughSpace {
            needed,
            available,
            dir: dir.to_path_buf(),
        }),
        _ => Ok(()),
    }
}

/// Where the temporary sound file of a render goes: next to the output.
fn temp_wav_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(".audio.tmp.wav");
    PathBuf::from(name)
}

/// Makes the sound of the window and writes it as a WAV file.
fn write_wav(
    path: &Path,
    sound: &Sound<'_>,
    timeline: Timeline,
    window: ResolvedWindow,
    cancel: &CancelToken,
    reporter: &mut Reporter<'_>,
) -> Result<RenderStats, RenderError> {
    let audio = &sound.settings.audio;
    let mut file = BufWriter::new(File::create(path)?);
    write_wav_header(
        &mut file,
        audio.sample_rate,
        audio.channels,
        sound.bytes(window),
    )?;
    let stats = make_sound(sound, timeline, window, cancel, reporter, |pcm| {
        file.write_all(pcm).map_err(RenderError::from)
    })?;
    file.flush()?;
    Ok(stats)
}

/// Opens the output to see what it holds, and compares the sound and the picture.
fn check_output(
    tools: &Tools,
    path: &Path,
    window: ResolvedWindow,
) -> Result<(OutputCheck, Vec<String>), FfmpegError> {
    let info = probe(tools, path)?;
    let mut warnings = Vec::new();
    if let Some(audio) = info.audio_duration_s
        && (audio - info.duration_s).abs() > DURATION_TOLERANCE_S
    {
        warnings.push(format!(
            "the sound lasts {audio:.3} s and the picture {:.3} s in the output",
            info.duration_s
        ));
    }
    if (info.duration_s - window.duration_s).abs() > 0.5 {
        warnings.push(format!(
            "the output lasts {:.1} s, but {:.1} s were expected",
            info.duration_s, window.duration_s
        ));
    }
    let check = OutputCheck {
        codec: info.codec,
        video_duration_s: info.duration_s,
        audio_duration_s: info.audio_duration_s,
        frames: info.frame_count,
    };
    Ok((check, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_space_of_a_real_folder_is_readable() {
        let dir = std::env::temp_dir();
        assert!(check_free_space(&dir, 1).is_ok());
        let error = check_free_space(&dir, u64::MAX / 4).unwrap_err();
        assert!(matches!(error, RenderError::NotEnoughSpace { .. }));
        assert!(error.to_string().contains("of free space"), "{error}");
    }
}

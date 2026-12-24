// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The sound of the field before takeoff: a breeze, and with it birds, crickets or the beeps of the ESC.
//!
//! It plays from the start of the video until the motor first runs, fades out, and does not come back. A video that
//! starts with the motor already running has none.
//!
//! The gusts, the songs and the beeps are functions of the video time and of the noise seed, so a preview of any
//! stretch has the same ones as the whole render. Only the grain of the noise of the breeze depends on where the
//! rendering started.

use std::f64::consts::{PI, TAU};

use super::dsp::{HighPass, Rng, Svf, SvfCoef, clamp01, lerp, stream_seed};
use super::settings::{AmbientSettings, AmbientSound};

/// How long the field takes to leave once the motor runs, in seconds.
const FADE_OUT_S: f64 = 2.0;
/// The fade in at the very start of the video, so that it does not begin with a click.
const FADE_IN_S: f64 = 0.4;

/// The streams of the noise of the breeze (one for each channel) and of everything that is drawn by chance. They are
/// far from those of the motor (see [`stream_seed`]).
const BREEZE_STREAM: u64 = 1 << 21;
const CHANCE_STREAM: u64 = 1 << 22;

/// How often, in samples, the filters of the breeze follow the gusts.
const GUST_INTERVAL: u64 = 32;

/// What is below this is too low to be heard as wind, in Hz.
const RUMBLE_HZ: f64 = 60.0;

/// The volume of the breeze, alone and as the background of something else.
const BREEZE_LEVEL: f64 = 0.30;
const BACKGROUND_BREEZE: f64 = 0.5;
const RUSTLE_LEVEL: f64 = 0.05;
const BIRD_LEVEL: f64 = 0.12;
const CRICKET_LEVEL: f64 = 0.045;
const BEEP_LEVEL: f64 = 0.14;

/// The sound of the field, rendered one sample at a time.
pub(super) struct Ambient {
    sound: AmbientSound,
    gain: f64,
    /// The video time at which the motor first runs; `None` if it never does.
    motor_start_s: Option<f64>,
    sample_rate: f64,
    seed: u64,
    breeze: [Breeze; 2],
    samples: u64,
}

impl Ambient {
    /// The field for these settings, or `None` when there is nothing to hear: it is off, or the motor already runs
    /// when the video begins.
    pub(super) fn new(
        settings: &AmbientSettings,
        motor_start_s: Option<f64>,
        sample_rate: f64,
        seed: u64,
    ) -> Option<Self> {
        let silent = settings.sound == AmbientSound::Off || settings.gain <= 0.0;
        if silent || motor_start_s.is_some_and(|start| start <= FADE_IN_S) {
            return None;
        }
        Some(Self {
            sound: settings.sound,
            gain: settings.gain,
            motor_start_s,
            sample_rate,
            seed,
            breeze: std::array::from_fn(|channel| {
                Breeze::new(
                    stream_seed(seed, BREEZE_STREAM + channel as u64),
                    sample_rate,
                )
            }),
            samples: 0,
        })
    }

    /// How loud the field is at this video time, from 0 to 1.
    fn envelope(&self, time: f64) -> f64 {
        let fade_in = clamp01(time / FADE_IN_S);
        let fade_out = self
            .motor_start_s
            .map_or(1.0, |start| clamp01(1.0 - (time - start) / FADE_OUT_S));
        fade_in * fade_out * fade_out
    }

    /// The left and right samples at this video time. Call it once for each sample, in order.
    pub(super) fn sample(&mut self, time: f64) -> [f64; 2] {
        let envelope = self.envelope(time);
        if envelope <= 0.0 {
            return [0.0; 2];
        }
        if self.samples.is_multiple_of(GUST_INTERVAL) {
            for (channel, breeze) in self.breeze.iter_mut().enumerate() {
                // the gust reaches one ear a little before the other
                let gust = gust(self.seed, time - 0.25 * channel as f64);
                breeze.follow(gust, self.sample_rate);
            }
        }
        self.samples += 1;

        let breeze_level = match self.sound {
            AmbientSound::Breeze => 1.0,
            _ => BACKGROUND_BREEZE,
        };
        let mut out = [0.0; 2];
        for (sample, breeze) in out.iter_mut().zip(self.breeze.iter_mut()) {
            *sample = breeze.next() * breeze_level;
        }
        let events = match self.sound {
            AmbientSound::Birds => birds(self.seed, time),
            AmbientSound::Crickets => crickets(self.seed, time),
            AmbientSound::EscBeeps => [esc_beeps(time); 2],
            AmbientSound::Breeze | AmbientSound::Off => [0.0; 2],
        };
        for (sample, event) in out.iter_mut().zip(events) {
            *sample = (*sample + event) * envelope * self.gain;
        }
        out
    }
}

/// The breeze of one ear: pink noise for the body of the wind, and a high hiss, the leaves, that comes with the gusts.
struct Breeze {
    noise: Rng,
    pink: [f64; 3],
    body: Svf,
    body_coef: SvfCoef,
    leaves: Svf,
    leaves_coef: SvfCoef,
    rumble: HighPass,
    gust: f64,
}

impl Breeze {
    fn new(seed: u64, sample_rate: f64) -> Self {
        Self {
            noise: Rng::new(seed),
            pink: [0.0; 3],
            body: Svf::default(),
            body_coef: SvfCoef::default(),
            leaves: Svf::default(),
            leaves_coef: SvfCoef::default(),
            rumble: HighPass::new(RUMBLE_HZ, sample_rate),
            gust: 0.0,
        }
    }

    fn follow(&mut self, gust: f64, sample_rate: f64) {
        self.gust = gust;
        self.body_coef = SvfCoef::new(lerp(220.0, 750.0, gust), 0.6, sample_rate);
        self.leaves_coef = SvfCoef::new(lerp(3000.0, 4500.0, gust), 0.8, sample_rate);
    }

    fn next(&mut self) -> f64 {
        let white = self.noise.next();
        // Paul Kellet's economy filter: white noise to pink noise
        self.pink[0] = 0.997_65 * self.pink[0] + white * 0.099_046;
        self.pink[1] = 0.963 * self.pink[1] + white * 0.296_516_4;
        self.pink[2] = 0.57 * self.pink[2] + white * 1.052_691_3;
        let pink = self.pink.iter().sum::<f64>() + white * 0.184_8;

        let (body, _) = self.body.run(self.body_coef, pink);
        let (_, leaves) = self.leaves.run(self.leaves_coef, white);
        self.rumble.run(body) * BREEZE_LEVEL * (0.35 + 0.65 * self.gust)
            + leaves * RUSTLE_LEVEL * self.gust.powi(3)
    }
}

/// A number from 0 to 1 that depends only on the seed, on what it is for and on which one it is.
fn chance(seed: u64, what: u64, which: u64) -> f64 {
    let stream = CHANCE_STREAM.wrapping_add(what << 32).wrapping_add(which);
    let mut rng = Rng::new(stream_seed(seed, stream));
    rng.next().mul_add(0.5, 0.5)
}

/// A slow random curve from 0 to 1 that passes smoothly through one value for each `period` seconds.
fn wander(seed: u64, what: u64, time: f64, period: f64) -> f64 {
    let position = (time / period).max(0.0);
    let index = position.floor();
    let t = position - index;
    let smooth = t * t * (3.0 - 2.0 * t);
    let index = index as u64;
    lerp(
        chance(seed, what, index),
        chance(seed, what, index + 1),
        smooth,
    )
}

/// How hard the wind blows: long swells with shorter gusts on top.
fn gust(seed: u64, time: f64) -> f64 {
    0.65 * wander(seed, 0, time, 3.7) + 0.35 * wander(seed, 1, time, 1.1)
}

/// The gains of the two ears for a place from -1 (left) to 1 (right).
fn pan(place: f64) -> [f64; 2] {
    let angle = (place + 1.0) * PI / 4.0;
    [angle.cos(), angle.sin()]
}

/// A short whistled note that glides from one pitch to another, `tau` seconds after it began.
fn note(tau: f64, length: f64, from_hz: f64, to_hz: f64) -> f64 {
    if !(0.0..length).contains(&tau) {
        return 0.0;
    }
    let phase = TAU * (from_hz * tau + (to_hz - from_hz) * tau * tau / (2.0 * length));
    let envelope = (PI * tau / length).sin().powf(1.5);
    // a throat is not a signal generator: a slight flutter, and a little of the octave
    let flutter = 0.35 * (TAU * 38.0 * tau).sin();
    envelope * ((phase + flutter).sin() + 0.12 * (2.0 * phase).sin())
}

/// The kinds of birds heard.
#[derive(Clone, Copy)]
enum Song {
    /// A few quick chirps that fall in pitch.
    Chirps,
    /// Two long notes, the second one lower.
    Whistle,
    /// A fast run of tiny notes.
    Trill,
}

/// Each bird: its song, the seconds between its chances to sing, and how often it takes one.
const BIRDS: [(Song, f64, f64); 4] = [
    (Song::Chirps, 2.3, 0.65),
    (Song::Whistle, 6.1, 0.60),
    (Song::Chirps, 3.7, 0.45),
    (Song::Trill, 8.9, 0.50),
];

/// The longest a song lasts with its echoes, in seconds: it is always over before the next chance.
const SONG_S: f64 = 1.2;

/// One song, `tau` seconds after it began. `pitch` moves the whole song up or down, `count` is from 0 to 1.
fn song(kind: Song, tau: f64, pitch: f64, count: f64) -> f64 {
    match kind {
        Song::Chirps => {
            let notes = 2 + (count * 3.99) as u32;
            (0..notes)
                .map(|i| {
                    let start = 0.14 * f64::from(i);
                    let bend = 1.0 - 0.04 * f64::from(i);
                    note(tau - start, 0.075, 5600.0 * pitch * bend, 3900.0 * pitch)
                })
                .sum()
        }
        Song::Whistle => {
            note(tau, 0.30, 3500.0 * pitch, 3380.0 * pitch)
                + 0.85 * note(tau - 0.40, 0.36, 2800.0 * pitch, 2720.0 * pitch)
        }
        Song::Trill => {
            let notes = 10 + (count * 8.0) as u32;
            (0..notes)
                .map(|i| {
                    let start = 0.045 * f64::from(i);
                    0.6 * note(tau - start, 0.03, 4900.0 * pitch, 3700.0 * pitch)
                })
                .sum()
        }
    }
}

fn birds(seed: u64, time: f64) -> [f64; 2] {
    let mut out = [0.0; 2];
    for (bird, &(kind, period, often)) in (0u64..).zip(BIRDS.iter()) {
        let slot = (time / period).max(0.0).floor() as u64;
        let draw = |n: u64| chance(seed, 16 + bird * 8 + n, slot);
        // the first one sings at once, so that the choice is heard from the start
        if draw(0) > often && !(bird == 0 && slot == 0) {
            continue;
        }
        let tau = time - slot as f64 * period - draw(1) * (period - SONG_S);
        if !(0.0..SONG_S).contains(&tau) {
            continue;
        }
        // the same bird keeps its voice and its perch
        let voice = 0.92 + 0.16 * chance(seed, 2, bird);
        let place = pan(1.6 * chance(seed, 3, bird) - 0.8);
        let near = 0.35 + 0.65 * draw(2);
        let pitch = voice * (0.98 + 0.04 * draw(3));
        let count = draw(4);
        // the voice and two faint echoes, as in the open
        let heard = song(kind, tau, pitch, count)
            + 0.20 * song(kind, tau - 0.063, pitch, count)
            + 0.09 * song(kind, tau - 0.141, pitch, count);
        for (sample, ear) in out.iter_mut().zip(place) {
            *sample += heard * near * ear * BIRD_LEVEL;
        }
    }
    out
}

/// How many crickets sing.
const CRICKETS: u64 = 5;
/// The seconds from one pulse of a chirp to the next, and how long a pulse lasts.
const PULSE_EVERY_S: f64 = 0.033;
const PULSE_S: f64 = 0.019;

fn crickets(seed: u64, time: f64) -> [f64; 2] {
    let mut out = [0.0; 2];
    for cricket in 0..CRICKETS {
        let draw = |n: u64| chance(seed, 64 + n, cricket);
        // each has its own note, pace, number of pulses and place, and stops now and then
        let hz = 4200.0 + 900.0 * draw(0);
        let every = 0.42 + 0.35 * draw(1);
        let pulses = if draw(2) < 0.5 { 3.0 } else { 4.0 };
        let in_chirp = (time + every * draw(3)).rem_euclid(every);
        let pulse = (in_chirp / PULSE_EVERY_S).floor();
        let tau = in_chirp - pulse * PULSE_EVERY_S;
        if pulse >= pulses || tau >= PULSE_S {
            continue;
        }
        let singing = clamp01((wander(seed, 80 + cricket, time, 4.0) - 0.2) * 5.0);
        let envelope = (PI * tau / PULSE_S).sin().powi(2);
        let phase = TAU * hz * tau;
        let heard = singing * envelope * (phase.sin() + 0.08 * (2.0 * phase).sin());
        let near = 0.25 + 0.75 * draw(4);
        for (sample, ear) in out.iter_mut().zip(pan(1.8 * draw(5) - 0.9)) {
            *sample += heard * near * ear * CRICKET_LEVEL;
        }
    }
    out
}

/// The beeps of an ESC as the battery is plugged in: start time, length and pitch. Three rising tones, then the low
/// and the high tone of the arming.
const BEEPS: [(f64, f64, f64); 5] = [
    (0.60, 0.14, 1046.5),
    (0.78, 0.14, 1318.5),
    (0.96, 0.14, 1568.0),
    (1.75, 0.24, 1318.5),
    (2.10, 0.32, 2093.0),
];

/// The motor windings used as a loudspeaker: a hard, buzzy tone that starts and stops at once.
fn esc_beeps(time: f64) -> f64 {
    BEEPS
        .iter()
        .find(|(start, length, _)| (*start..start + length).contains(&time))
        .map_or(0.0, |&(start, length, hz)| {
            let tau = time - start;
            let envelope = clamp01(tau / 0.004) * clamp01((length - tau) / 0.015);
            let phase = TAU * hz * tau;
            let buzz = phase.sin()
                + 0.45 * (2.0 * phase).sin()
                + 0.30 * (3.0 * phase).sin()
                + 0.15 * (4.0 * phase).sin();
            envelope * buzz * BEEP_LEVEL
        })
}

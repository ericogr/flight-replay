// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The pictures of the characters the program has been taught, and how a piece of a picture is compared with them.
//!
//! A sample is compared over the white of the character and the ring around it (its outline), by correlation, so that
//! what is behind the character matters little: the readings hold even where another white thing is behind it.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::picture::{BRIGHT, Gray};

/// How much the white of a character is grown to take in its outline, in pixels.
const OUTLINE_GROWTH: i64 = 2;
/// How far a character is looked for from where it should be, across and down.
pub(super) const SHIFT_X: i64 = 2;
pub(super) const SHIFT_Y: i64 = 1;

/// Errors when teaching the characters of a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TeachError {
    /// The characters typed do not match the characters seen.
    #[error("{typed} characters were typed, but {seen} are seen in the box")]
    Count {
        /// Characters typed.
        typed: usize,
        /// Characters seen.
        seen: usize,
    },
    /// The value has something behind it and cannot be read with what is known.
    #[error(
        "something is drawn behind this value, so it cannot be learned from: mark first values on a clear \
         background until all ten digits are known, or add this one with nothing typed"
    )]
    Covered,
    /// The box, read again, does not give what was typed.
    #[error("the box does not read back as typed: make it cover the value and nothing else")]
    Mismatch,
    /// A character typed is not the one the picture shows, which was learned before.
    #[error("the box shows a {found:?} where {typed:?} was typed: check the value typed")]
    Contradiction {
        /// What the user typed.
        typed: char,
        /// What the picture shows.
        found: char,
    },
    /// The text cannot be read as the kind of value chosen.
    #[error("\"{0}\" is not a value of this kind")]
    Value(String),
}

/// One picture of a character.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    /// The character it shows.
    pub ch: char,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The gray levels, row by row.
    #[serde(serialize_with = "to_hex", deserialize_with = "from_hex")]
    pub pixels: Vec<u8>,
}

/// A sample made ready for comparing.
#[derive(Debug, Clone)]
struct Template {
    ch: char,
    width: u32,
    height: u32,
    /// Offsets inside the character box of the pixels compared, and their levels less their mean, of length one.
    points: Vec<(i64, i64, f32)>,
}

/// The character a box is most like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Match {
    pub ch: char,
    /// How alike, from -1 to 1.
    pub score: f32,
    /// How much more alike than to the next character.
    pub lead: f32,
}

/// The characters learned.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(from = "Vec<Sample>", into = "Vec<Sample>")]
pub struct Models {
    samples: Vec<Sample>,
    templates: Vec<Template>,
}

impl PartialEq for Models {
    fn eq(&self, other: &Self) -> bool {
        self.samples == other.samples
    }
}

impl From<Vec<Sample>> for Models {
    fn from(samples: Vec<Sample>) -> Self {
        let mut models = Self::default();
        for sample in samples {
            models.push(sample);
        }
        models
    }
}

impl From<Models> for Vec<Sample> {
    fn from(models: Models) -> Self {
        models.samples
    }
}

/// The samples kept for one character: more of them make reading slower and add little.
const SAMPLES_PER_CHAR: usize = 4;

impl Models {
    /// Whether nothing has been learned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.templates.is_empty()
    }

    /// The characters learned, sorted, each once.
    #[must_use]
    pub fn characters(&self) -> Vec<char> {
        let mut chars: Vec<char> = self.samples.iter().map(|s| s.ch).collect();
        chars.sort_unstable();
        chars.dedup();
        chars
    }

    /// The digits of which no sample has been learned.
    #[must_use]
    pub(super) fn missing_digits(&self) -> Vec<char> {
        let known = |d| self.samples.iter().any(|s| s.ch == d);
        ('0'..='9').filter(|&d| !known(d)).collect()
    }

    /// Drops the samples that `unfit` says show more than their character.
    pub(super) fn forget(&mut self, unfit: impl Fn(&Sample) -> bool) {
        let samples = std::mem::take(&mut self.samples);
        self.templates.clear();
        for sample in samples {
            if !unfit(&sample) {
                self.push(sample);
            }
        }
    }

    /// Learns a sample. A character that already has enough of them loses its oldest one.
    pub(super) fn push(&mut self, sample: Sample) {
        let Some(template) = template(&sample) else {
            return;
        };
        let same: Vec<usize> = (0..self.samples.len())
            .filter(|&i| self.samples[i].ch == sample.ch)
            .collect();
        if same.len() >= SAMPLES_PER_CHAR {
            self.samples.remove(same[0]);
            self.templates.remove(same[0]);
        }
        self.samples.push(sample);
        self.templates.push(template);
    }

    /// How alike the box at the corner of `picture` is to the samples of `ch`. `None` when `ch` is not known.
    #[must_use]
    pub(super) fn score_as(
        &self,
        ch: char,
        picture: &Gray,
        x: i64,
        y: i64,
        width: u32,
        height: u32,
    ) -> Option<f32> {
        self.templates
            .iter()
            .filter(|t| t.ch == ch && t.width == width && t.height == height)
            .map(|t| correlation(t, picture, x, y))
            .max_by(f32::total_cmp)
    }

    /// The character whose sample is most like the box of this size at `(x, y)`. `None` when no sample of that
    /// size is known.
    #[must_use]
    pub(super) fn best(
        &self,
        picture: &Gray,
        x: i64,
        y: i64,
        width: u32,
        height: u32,
    ) -> Option<Match> {
        let mut scores: BTreeMap<char, f32> = BTreeMap::new();
        for template in &self.templates {
            if template.width != width || template.height != height {
                continue;
            }
            for dy in -SHIFT_Y..=SHIFT_Y {
                for dx in -SHIFT_X..=SHIFT_X {
                    let score = correlation(template, picture, x + dx, y + dy);
                    let best = scores.entry(template.ch).or_insert(score);
                    *best = best.max(score);
                }
            }
        }
        let (&ch, &score) = scores.iter().max_by(|a, b| a.1.total_cmp(b.1))?;
        let next = scores
            .iter()
            .filter(|&(&other, _)| other != ch)
            .map(|(_, &score)| score)
            .max_by(f32::total_cmp);
        Some(Match {
            ch,
            score,
            lead: next.map_or(score, |next| score - next),
        })
    }
}

fn correlation(template: &Template, picture: &Gray, x: i64, y: i64) -> f32 {
    let (mut dot, mut sum, mut squares) = (0.0f32, 0.0f32, 0.0f32);
    for &(dx, dy, weight) in &template.points {
        let level = f32::from(picture.at(x + dx, y + dy));
        dot += level * weight;
        sum += level;
        squares += level * level;
    }
    // The weights add up to zero, so the mean of the picture drops out of the product.
    let spread = squares - sum * sum / template.points.len() as f32;
    if spread <= 1.0 {
        0.0
    } else {
        dot / spread.sqrt()
    }
}

fn template(sample: &Sample) -> Option<Template> {
    let (w, h) = (i64::from(sample.width), i64::from(sample.height));
    if sample.pixels.len() != (w * h) as usize {
        return None;
    }
    let at = |x: i64, y: i64| sample.pixels[(y * w + x) as usize];
    let near_white = |x: i64, y: i64| {
        (-OUTLINE_GROWTH..=OUTLINE_GROWTH).any(|dy| {
            (-OUTLINE_GROWTH..=OUTLINE_GROWTH).any(|dx| {
                let (nx, ny) = (x + dx, y + dy);
                nx >= 0 && ny >= 0 && nx < w && ny < h && at(nx, ny) >= BRIGHT
            })
        })
    };
    let points: Vec<(i64, i64, u8)> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|&(x, y)| near_white(x, y))
        .map(|(x, y)| (x, y, at(x, y)))
        .collect();
    let mean = points.iter().map(|p| f32::from(p.2)).sum::<f32>() / points.len().max(1) as f32;
    let norm = points
        .iter()
        .map(|p| (f32::from(p.2) - mean).powi(2))
        .sum::<f32>()
        .sqrt();
    (norm > 1.0).then(|| Template {
        ch: sample.ch,
        width: sample.width,
        height: sample.height,
        points: points
            .into_iter()
            .map(|(x, y, level)| (x, y, (f32::from(level) - mean) / norm))
            .collect(),
    })
}

fn to_hex<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    serializer.serialize_str(&text)
}

fn from_hex<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .filter(|p| p.len() == 2)
                .and_then(|p| u8::from_str_radix(p, 16).ok())
                .ok_or_else(|| serde::de::Error::custom("not a hexadecimal picture"))
        })
        .collect()
}

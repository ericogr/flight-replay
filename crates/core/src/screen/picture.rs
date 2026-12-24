// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! A grayscale picture, and where the white characters of an OSD are in it.
//!
//! The characters of an OSD are white with a dark outline. Asking for both is what tells them from a white cloud.

use super::grid::PixelRect;

/// A pixel at least this bright can be part of a character.
pub(super) const BRIGHT: u8 = 200;
/// A pixel at most this dark can be part of the outline of a character.
const DARK: u8 = 130;
/// The most of a box of the OSD that is bright when only its character is: a digit is under a fifth of its cell.
const CHARACTER_SHARE: f64 = 0.3;

/// Whether the box of a character of the OSD has something else bright in it, such as a box of the goggles drawn
/// behind the value.
pub(super) fn is_covered(levels: &[u8]) -> bool {
    let bright = levels.iter().filter(|&&level| level >= BRIGHT).count();
    bright as f64 > levels.len() as f64 * CHARACTER_SHARE
}

/// The level of a pixel. Strong red counts as much as white: the goggles write a low voltage in red.
fn level(red: u8, green: u8, blue: u8) -> u8 {
    let luma = (77 * u32::from(red) + 150 * u32::from(green) + 29 * u32::from(blue)) >> 8;
    let warning = red > 150 && red / 2 > green && red / 2 > blue;
    if warning { red } else { luma as u8 }
}

/// How far from a bright pixel the outline is looked for.
const OUTLINE_REACH: u32 = 4;

/// A picture in levels of gray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, row by row.
    pub data: Vec<u8>,
}

impl Gray {
    /// A picture of one level.
    #[must_use]
    pub fn filled(width: u32, height: u32, level: u8) -> Self {
        Self {
            width,
            height,
            data: vec![level; width as usize * height as usize],
        }
    }

    /// The gray of an RGBA picture, `width * height * 4` bytes.
    #[must_use]
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let data = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .take(width as usize * height as usize)
            .map(|&[r, g, b, _]| level(r, g, b))
            .collect();
        Self {
            width,
            height,
            data,
        }
    }

    /// The level at a pixel. Outside the picture it is black.
    #[must_use]
    pub fn at(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            0
        } else {
            self.data[y as usize * self.width as usize + x as usize]
        }
    }

    /// Whether the pixel is white with something dark close by, as the pixels of an OSD character are.
    #[must_use]
    pub fn is_ink(&self, x: i64, y: i64) -> bool {
        if self.at(x, y) < BRIGHT {
            return false;
        }
        let reach = i64::from(OUTLINE_REACH);
        (1..=reach).any(|d| {
            [(d, 0), (-d, 0), (0, d), (0, -d)].iter().any(|&(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                let inside =
                    nx >= 0 && ny >= 0 && nx < i64::from(self.width) && ny < i64::from(self.height);
                inside && self.at(nx, ny) <= DARK
            })
        })
    }

    /// The groups of touching ink pixels inside `area`, as the rectangle that holds each.
    #[must_use]
    pub fn blobs(&self, area: PixelRect) -> Vec<PixelRect> {
        let (w, h) = (area.width as usize, area.height as usize);
        let ink: Vec<bool> = (0..w * h)
            .map(|i| {
                self.is_ink(
                    i64::from(area.x) + (i % w) as i64,
                    i64::from(area.y) + (i / w) as i64,
                )
            })
            .collect();
        let mut seen = vec![false; w * h];
        let mut blobs = Vec::new();
        let mut stack = Vec::new();
        for start in 0..w * h {
            if !ink[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            stack.push(start);
            let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
            while let Some(i) = stack.pop() {
                let (x, y) = (i % w, i / w);
                (left, right) = (left.min(x), right.max(x));
                (top, bottom) = (top.min(y), bottom.max(y));
                for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                        let next = ny * w + nx;
                        if ink[next] && !seen[next] {
                            seen[next] = true;
                            stack.push(next);
                        }
                    }
                }
            }
            blobs.push(PixelRect {
                x: area.x + left as u32,
                y: area.y + top as u32,
                width: (right - left + 1) as u32,
                height: (bottom - top + 1) as u32,
            });
        }
        blobs.sort_by_key(|b| (b.x, b.y));
        blobs
    }
}

// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The grid of character cells the OSD is drawn on: its cell size follows from the height of the picture, and its
//! origin is found from where the characters are.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::picture::Gray;

/// Rows of an HD OSD over the height of the picture.
const ROWS: u32 = 20;
/// Fewer characters than this say nothing about the origin.
const MIN_GLYPHS: usize = 4;
/// A cell with at least this share of ink, in thousandths, holds a character.
const MIN_INK_PER_MILLE: u32 = 25;

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// A run of cells of one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellRect {
    /// First column.
    pub column: u32,
    /// The row.
    pub row: u32,
    /// How many cells.
    pub cells: u32,
}

/// The character grid of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grid {
    /// Width of a cell, in pixels.
    pub cell_width: u32,
    /// Height of a cell, in pixels.
    pub cell_height: u32,
    /// Left edge of the first column.
    pub origin_x: u32,
    /// Top edge of the first row.
    pub origin_y: u32,
}

impl Grid {
    /// The grid of a picture of this height, with its origin at the corner: a cell is 24 by 36 pixels at 720p.
    #[must_use]
    pub fn for_height(height: u32) -> Self {
        let cell_height = ((height + ROWS / 2) / ROWS).max(3);
        Self {
            cell_width: (cell_height * 2 + 1) / 3,
            cell_height,
            origin_x: 0,
            origin_y: 0,
        }
    }

    /// Finds the origin from the characters of a picture, which are centred in their cells. Without enough of them
    /// the origin stays at the corner.
    #[must_use]
    pub fn calibrated(picture: &Gray) -> Self {
        let mut grid = Self::for_height(picture.height);
        let whole = PixelRect {
            x: 0,
            y: 0,
            width: picture.width,
            height: picture.height,
        };
        // The body of a digit or a letter: tall, and no wider than a cell.
        let centres: Vec<(f64, f64)> = picture
            .blobs(whole)
            .into_iter()
            .filter(|b| {
                b.height * 5 >= grid.cell_height * 2
                    && b.height <= grid.cell_height * 4 / 5
                    && b.width <= grid.cell_width
                    && b.width * 4 >= grid.cell_width
            })
            .map(|b| {
                (
                    f64::from(b.x) + f64::from(b.width) / 2.0,
                    f64::from(b.y) + f64::from(b.height) / 2.0,
                )
            })
            .collect();
        if centres.len() >= MIN_GLYPHS {
            grid.origin_x = origin(centres.iter().map(|c| c.0), grid.cell_width);
            grid.origin_y = origin(centres.iter().map(|c| c.1), grid.cell_height);
        }
        grid
    }

    /// The pixels of a run of cells.
    #[must_use]
    pub fn pixels(&self, run: CellRect) -> PixelRect {
        PixelRect {
            x: self.origin_x + run.column * self.cell_width,
            y: self.origin_y + run.row * self.cell_height,
            width: run.cells * self.cell_width,
            height: self.cell_height,
        }
    }

    /// The pixels of one cell.
    #[must_use]
    pub fn cell(&self, column: u32, row: u32) -> PixelRect {
        self.pixels(CellRect {
            column,
            row,
            cells: 1,
        })
    }

    /// The column and row of the cell that holds a pixel.
    #[must_use]
    pub fn cell_at(&self, x: u32, y: u32) -> (u32, u32) {
        (
            x.saturating_sub(self.origin_x) / self.cell_width,
            y.saturating_sub(self.origin_y) / self.cell_height,
        )
    }

    /// Whether a cell holds something drawn in white with an outline.
    #[must_use]
    pub fn has_ink(&self, picture: &Gray, column: u32, row: u32) -> bool {
        let area = self.cell(column, row);
        let mut ink = 0;
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                ink += u32::from(picture.is_ink(i64::from(x), i64::from(y)));
            }
        }
        ink * 1000 >= MIN_INK_PER_MILLE * area.width * area.height
    }

    /// The runs of cells that hold characters: what the user can point at and say what it is.
    #[must_use]
    pub fn elements(&self, picture: &Gray) -> Vec<CellRect> {
        let columns = picture.width.saturating_sub(self.origin_x) / self.cell_width;
        let rows = picture.height.saturating_sub(self.origin_y) / self.cell_height;
        let mut found = Vec::new();
        for row in 0..rows {
            let inked = |column| self.has_ink(picture, column, row);
            found.extend(
                runs(0..columns, inked)
                    .into_iter()
                    .map(|(column, cells)| CellRect { column, row, cells }),
            );
        }
        found
    }
}

/// The stretches of `range` that hold something, as `(start, length)`.
pub(super) fn runs(range: std::ops::Range<u32>, holds: impl Fn(u32) -> bool) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    let mut start = None;
    for at in range.start..=range.end {
        match (start, at < range.end && holds(at)) {
            (None, true) => start = Some(at),
            (Some(first), false) => {
                found.push((first, at - first));
                start = None;
            }
            _ => {}
        }
    }
    found
}

/// The offset that puts the cell centres on the centres given: their positions modulo the cell are averaged as
/// angles, so that values on both sides of the edge of a cell do not cancel out.
fn origin(centres: impl Iterator<Item = f64>, cell: u32) -> u32 {
    let cell_f = f64::from(cell);
    let (sin, cos) = centres.fold((0.0, 0.0), |(sin, cos), c| {
        let angle = (c / cell_f) * TAU;
        (sin + angle.sin(), cos + angle.cos())
    });
    let mean = sin.atan2(cos) / TAU * cell_f;
    (mean - cell_f / 2.0).rem_euclid(cell_f).round() as u32 % cell
}

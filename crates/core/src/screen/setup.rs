// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! What the user said about the picture: the grid, the values on it in each layout, and the characters learned. It is
//! saved, so that the next video of the same equipment needs no marking.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::field::{Area, Field, FieldKind, parse_value};
use super::grid::Grid;
use super::models::{Models, TeachError};
use super::picture::{Gray, is_covered};

/// A stretch of the flight with one layout of the OSD.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// When the layout starts, in seconds of the video.
    pub start_s: f64,
    /// The values on the screen.
    pub fields: Vec<Field>,
}

impl Segment {
    /// The layout the flight starts with, with nothing marked on it yet.
    fn first() -> Self {
        Self {
            start_s: 0.0,
            fields: Vec::new(),
        }
    }
}

/// The digits not yet learned for each font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingDigits {
    /// For the values of the OSD.
    pub osd: Vec<char>,
    /// For the values the goggles draw.
    pub goggles: Vec<char>,
}

/// How to read the pictures of one equipment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    /// Picture width it was made on.
    pub width: u32,
    /// Picture height it was made on.
    pub height: u32,
    /// The character grid of the OSD.
    pub grid: Grid,
    /// The layouts, in order of time. There is at least one, and the first starts at zero.
    pub segments: Vec<Segment>,
    /// The characters of the OSD.
    pub osd_models: Models,
    /// The characters of what the goggles draw.
    pub goggle_models: Models,
}

/// Errors when saving or reading a setup.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// The file could not be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The file does not hold a setup.
    #[error("not a reading setup: {0}")]
    Read(#[from] toml::de::Error),
    /// The file holds a grid whose cells have no size.
    #[error("the grid of the setup has cells with no size")]
    Grid,
    /// The setup could not be written as text.
    #[error(transparent)]
    Write(#[from] toml::ser::Error),
}

impl Setup {
    /// A setup for pictures of this size, with one empty layout.
    #[must_use]
    pub fn new(width: u32, height: u32, grid: Grid) -> Self {
        Self {
            width,
            height,
            grid,
            segments: vec![Segment::first()],
            osd_models: Models::default(),
            goggle_models: Models::default(),
        }
    }

    /// Whether any value is marked, in any layout: there is something to read.
    #[must_use]
    pub fn has_fields(&self) -> bool {
        self.segments.iter().any(|s| !s.fields.is_empty())
    }

    /// Takes every mark out, and keeps the characters learned: another arrangement of the same OSD is written with them.
    pub fn clear_marks(&mut self) {
        self.segments = vec![Segment::first()];
    }

    /// The layout in force at a time of the video.
    #[must_use]
    pub fn segment_at(&self, time_s: f64) -> usize {
        self.segments
            .iter()
            .rposition(|s| s.start_s <= time_s)
            .unwrap_or(0)
    }

    /// Starts a new layout at a time of the video, as a copy of the one in force there, and returns its place. A
    /// layout that starts at that very time is returned as it is.
    pub fn split_at(&mut self, time_s: f64) -> usize {
        let before = self.segment_at(time_s);
        if (self.segments[before].start_s - time_s).abs() < 0.05 {
            return before;
        }
        let fields = self.segments[before].fields.clone();
        self.segments.insert(
            before + 1,
            Segment {
                start_s: time_s,
                fields,
            },
        );
        before + 1
    }

    /// Takes a layout out. The first one stays.
    pub fn remove_segment(&mut self, index: usize) {
        if index > 0 && index < self.segments.len() {
            self.segments.remove(index);
        }
    }

    /// The models that read a field.
    #[must_use]
    pub fn models(&self, field: &Field) -> &Models {
        match field.area {
            Area::Grid(_) => &self.osd_models,
            Area::Free(_) => &self.goggle_models,
        }
    }

    /// Adds a value to a layout, learning its characters from what the user says it shows on this frame. A value of
    /// the same column is replaced. With nothing typed, the value is added with what is already known.
    pub fn teach(
        &mut self,
        segment: usize,
        field: Field,
        picture: &Gray,
        typed: &str,
    ) -> Result<(), TeachError> {
        let typed = typed.trim();
        if !typed.is_empty() {
            let models = match field.area {
                Area::Grid(_) => &mut self.osd_models,
                Area::Free(_) => &mut self.goggle_models,
            };
            let before = models.clone();
            field.teach(picture, &self.grid, models, typed)?;
            let expected = parse_value(&field.key, field.kind, typed);
            let read = field.read(picture, &self.grid, models).map(|r| r.value);
            if read != expected {
                *models = before;
                return Err(if field.is_covered(picture, &self.grid) {
                    TeachError::Covered
                } else {
                    TeachError::Mismatch
                });
            }
        }
        let fields = &mut self.segments[segment].fields;
        fields.retain(|f| f.key != field.key);
        fields.push(field);
        Ok(())
    }

    /// The digits not yet learned, which a number may show later in the flight: for the OSD and for the goggles, each
    /// with a font of its own.
    #[must_use]
    pub fn missing_digits(&self) -> MissingDigits {
        let missing = |on_grid: bool, models: &Models| -> Vec<char> {
            let numbers =
                self.segments.iter().flat_map(|s| &s.fields).any(|f| {
                    f.kind != FieldKind::Text && matches!(f.area, Area::Grid(_)) == on_grid
                });
            if !numbers {
                return Vec::new();
            }
            models.missing_digits()
        };
        MissingDigits {
            osd: missing(true, &self.osd_models),
            goggles: missing(false, &self.goggle_models),
        }
    }

    /// Writes the setup to a file.
    pub fn save(&self, path: &Path) -> Result<(), SetupError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, toml::to_string(self)?)?;
        Ok(())
    }

    /// Reads a setup from a file.
    pub fn load(path: &Path) -> Result<Self, SetupError> {
        let mut setup: Self = toml::from_str(&fs::read_to_string(path)?)?;
        if setup.grid.cell_width == 0 || setup.grid.cell_height == 0 {
            return Err(SetupError::Grid);
        }
        setup
            .segments
            .sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
        if setup.segments.is_empty() {
            setup.segments.push(Segment::first());
        }
        setup.segments[0].start_s = 0.0;
        // Such a sample makes anything in the same place look like its character.
        setup.osd_models.forget(|sample| is_covered(&sample.pixels));
        Ok(setup)
    }
}

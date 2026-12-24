// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! A value the user pointed at: where it is, what it is, and how it is read.
//!
//! A value of the flight controller sits on the character grid. A value the goggles draw does not: it is cut into
//! characters where there are gaps between them. A reading is all or nothing: a number with a character that cannot
//! be told is left out, never shortened.

use serde::{Deserialize, Serialize};

use super::grid::{CellRect, Grid, PixelRect, runs};
use super::models::{Match, Models, SHIFT_X, SHIFT_Y, Sample, TeachError};
use super::picture::{Gray, is_covered};
use crate::telemetry::catalog::{
    CATALOG, KEY_BATT_CELL_V, KEY_BATT_V, KEY_CURRENT_A, KEY_FLIGHT_TIME_S, KEY_GLIDE_TIME_S,
    KEY_GPS_LAT, KEY_GPS_LON, KEY_GPS_SATS, KEY_HEADING_DEG, KEY_MAH_PER_KM, KEY_MAH_USED,
    KEY_ON_TIME_S, KEY_RTH_TIME_LEFT_S, KEY_THROTTLE_PCT,
};

/// The score a character needs to be read. It is high because a character never taught looks a fair amount like
/// another (a 9 of the goggles like a 0, a U like an O): on a real recording a lower one read `11.9` as `11.0`.
const SURE: f32 = 0.8;

/// The score of a character that is the same as one already learned. Typing something else for it is taken for a
/// mistake of the typing, which would spoil what was learned.
const SAME: f32 = 0.9;

/// A score under this means the box holds no character: something else is drawn there, or nothing. Between this and
/// [`SURE`] it may be a character that cannot be told, and the value is left out.
const NOTHING: f32 = 0.5;

/// The same limits for a digit with something bright behind it, which no sample is very alike: only the white of the
/// character and its outline tell it, so it must also be clearly more alike than any other. On real recordings digits
/// scored from 0.55 and an empty box up to 0.45. With a digit not learned, another is taken for it at these scores (a
/// 0 for an 8, a 6 for a 5), so they only hold for a number with all ten known.
const COVERED_SURE: f32 = 0.5;
const COVERED_NOTHING: f32 = 0.47;
const COVERED_LEAD: f32 = 0.02;
/// The size a character of the goggles is brought to before it is compared.
const FREE_WIDTH: u32 = 16;
const FREE_HEIGHT: u32 = 24;
/// How much brighter than the middle level of its rectangle a letter of the goggles is, and at least how bright.
const LETTERS_ABOVE: u8 = 70;
const LETTERS_AT_LEAST: u8 = 170;

/// The column of the voltage the air unit measures, which the goggles show.
pub const KEY_VTX_VOLTAGE_V: &str = "vtx_voltage_v";
/// The column of the voltage of the goggles.
pub const KEY_VRX_VOLTAGE_V: &str = "vrx_voltage_v";
/// The column of the distance to the aircraft, estimated by the goggles from the delay of the link.
pub const KEY_LINK_DIST_M: &str = "link_dist_m";
/// The column of the video bitrate.
pub const KEY_LINK_BITRATE_MBPS: &str = "link_bitrate_mbps";
/// The column of the latency of the link.
pub const KEY_LINK_LATENCY_MS: &str = "link_latency_ms";

/// The columns the goggles show, with what each is.
pub const GOGGLE_FIELDS: [(&str, &str); 5] = [
    (KEY_VTX_VOLTAGE_V, "voltage measured by the air unit (V)"),
    (KEY_VRX_VOLTAGE_V, "voltage of the goggles (V)"),
    (KEY_LINK_DIST_M, "distance estimated by the goggles (m)"),
    (KEY_LINK_BITRATE_MBPS, "video bitrate (Mbps)"),
    (KEY_LINK_LATENCY_MS, "latency of the link (ms)"),
];

/// Whether a value is never written with a decimal point: what looks like one in it is something else.
fn is_whole(key: &str) -> bool {
    [
        KEY_THROTTLE_PCT,
        KEY_MAH_USED,
        KEY_MAH_PER_KM,
        KEY_GPS_SATS,
        KEY_HEADING_DEG,
        KEY_LINK_LATENCY_MS,
    ]
    .contains(&key)
}

/// Whether a value is always written with a decimal point: a reading without one has lost it.
fn has_fraction(key: &str) -> bool {
    [
        KEY_BATT_CELL_V,
        KEY_BATT_V,
        KEY_CURRENT_A,
        KEY_GPS_LAT,
        KEY_GPS_LON,
        KEY_VTX_VOLTAGE_V,
        KEY_VRX_VOLTAGE_V,
        KEY_LINK_BITRATE_MBPS,
    ]
    .contains(&key)
}

/// Whether the column is a value the goggles draw, off the grid of the OSD.
fn is_goggles(key: &str) -> bool {
    GOGGLE_FIELDS.iter().any(|(goggles, _)| *goggles == key)
}

impl FieldKind {
    /// What a value of the column looks like.
    fn of(key: &str) -> Self {
        if CATALOG.iter().any(|f| f.key == key && f.text) {
            Self::Text
        } else if [
            KEY_FLIGHT_TIME_S,
            KEY_ON_TIME_S,
            KEY_RTH_TIME_LEFT_S,
            KEY_GLIDE_TIME_S,
        ]
        .contains(&key)
        {
            Self::Time
        } else {
            Self::Number
        }
    }
}

/// Where a value is on the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "lowercase")]
pub enum Area {
    /// Cells of the OSD grid.
    Grid(CellRect),
    /// Any rectangle: a value the goggles draw.
    Free(PixelRect),
}

/// What a value looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    /// A number, with its unit left out of the column.
    Number,
    /// Minutes and seconds, or hours, minutes and seconds.
    Time,
    /// Words, such as a flight mode.
    Text,
}

impl Area {
    /// The pixels the value covers on the picture.
    #[must_use]
    pub fn pixels(self, grid: &Grid) -> PixelRect {
        match self {
            Self::Grid(run) => grid.pixels(run),
            Self::Free(area) => area,
        }
    }
}

/// A value to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// The column of the telemetry it goes to.
    pub key: String,
    /// What it looks like.
    pub kind: FieldKind,
    /// Where it is.
    pub area: Area,
}

/// A value as read.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    /// A number, in the unit of the column.
    Number(f64),
    /// Words.
    Text(String),
}

/// A value read from one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldReading {
    /// The value.
    pub value: FieldValue,
    /// The characters seen.
    pub text: String,
    /// The score of the character read with the least certainty.
    pub score: f32,
}

/// Where a point is on a character: before it, inside it (a character of its own) or after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dot {
    Before,
    Alone,
    Colon,
    After,
}

/// A character box of an area.
struct Slot {
    x: i64,
    /// The box with a margin around it, as far as a character is looked for.
    picture: Gray,
    dot: Option<Dot>,
    /// Whether something else bright is behind the character.
    covered: bool,
}

/// What a box was told to hold.
enum Seen {
    Character(char, f32),
    /// Something that may be a character that cannot be told.
    Unsure,
    Nothing,
}

impl Slot {
    fn size(&self) -> (u32, u32) {
        (
            self.picture.width - 2 * SHIFT_X as u32,
            self.picture.height - 2 * SHIFT_Y as u32,
        )
    }

    /// What the box holds. `digits` tells that it can only be a digit, and that all of them are known.
    fn see(&self, models: &Models, digits: bool) -> Seen {
        let (sure, lead, nothing) = if self.covered && digits {
            (COVERED_SURE, COVERED_LEAD, COVERED_NOTHING)
        } else {
            (SURE, 0.0, NOTHING)
        };
        match self.best(models) {
            Some(found) if found.score >= sure && found.lead >= lead => {
                Seen::Character(found.ch, found.score)
            }
            Some(found) if found.score >= nothing => Seen::Unsure,
            _ => Seen::Nothing,
        }
    }

    fn best(&self, models: &Models) -> Option<Match> {
        let (width, height) = self.size();
        models.best(&self.picture, SHIFT_X, SHIFT_Y, width, height)
    }

    fn score_as(&self, ch: char, models: &Models) -> Option<f32> {
        let (width, height) = self.size();
        models.score_as(ch, &self.picture, SHIFT_X, SHIFT_Y, width, height)
    }

    fn sample(&self, ch: char) -> Sample {
        let (width, height) = self.size();
        Sample {
            ch,
            width,
            height,
            pixels: crop(&self.picture, SHIFT_X, SHIFT_Y, width, height).data,
        }
    }
}

impl Field {
    /// The value of the column `key` that the user selected on the picture: cells of the grid for the OSD, and for
    /// the goggles a rectangle of one height, so that characters taught in one box are compared alike in another.
    #[must_use]
    pub fn selected(key: String, grid: &Grid, selection: PixelRect) -> Self {
        let middle = selection.y + selection.height / 2;
        let area = if is_goggles(&key) {
            let height = grid.cell_height * 2 / 3;
            Area::Free(PixelRect {
                y: middle.saturating_sub(height / 2),
                height,
                ..selection
            })
        } else {
            let half = grid.cell_width / 2;
            let (first, row) = grid.cell_at(selection.x + half.min(selection.width / 2), middle);
            let right = (selection.x + selection.width).saturating_sub(half);
            let (last, _) = grid.cell_at(right, middle);
            Area::Grid(CellRect {
                column: first,
                row,
                cells: last.saturating_sub(first) + 1,
            })
        };
        Self {
            kind: FieldKind::of(&key),
            key,
            area,
        }
    }

    /// Reads the value from a frame. `None` when a character of it cannot be told.
    #[must_use]
    pub fn read(&self, picture: &Gray, grid: &Grid, models: &Models) -> Option<FieldReading> {
        let mut text = String::new();
        let mut score = 1.0f32;
        let mut ended = false;
        let whole = is_whole(&self.key);
        let digits = self.kind != FieldKind::Text && models.missing_digits().is_empty();
        for slot in self.slots(picture, grid) {
            // The cells of the grid have none already; the boxes of the goggles may.
            let dot = slot.dot.filter(|d| !whole || *d == Dot::Colon);
            if let Some(mark @ (Dot::Alone | Dot::Colon)) = dot {
                text.push(if mark == Dot::Colon { ':' } else { '.' });
                continue;
            }
            match slot.see(models, digits) {
                // The unit after a number: the goggles write it where the number ends, so it cannot be left out
                // of the area. Whatever follows belongs to it.
                Seen::Character(ch, _)
                    if self.kind == FieldKind::Number && ch.is_alphabetic() && !text.is_empty() =>
                {
                    break;
                }
                Seen::Character(ch, value) => {
                    // Characters after a hole belong to something else, or the hole hid a part of the value.
                    if ended {
                        return None;
                    }
                    if dot == Some(Dot::Before) && !text.ends_with('.') {
                        text.push('.');
                    }
                    text.push(ch);
                    if dot == Some(Dot::After) {
                        text.push('.');
                    }
                    score = score.min(value);
                }
                Seen::Unsure => return None,
                // Behind something a character is easily taken for nothing, and the value would be cut short.
                // Words have gaps of their own, so this holds for numbers and times.
                Seen::Nothing
                    if slot.covered && self.kind != FieldKind::Text && !text.is_empty() =>
                {
                    return None;
                }
                Seen::Nothing => ended = !text.is_empty() && self.kind != FieldKind::Text,
            }
        }
        let text = text.trim_end_matches('.').to_owned();
        if has_fraction(&self.key) && !text.contains('.') {
            return None;
        }
        let value = parse_value(&self.key, self.kind, &text)?;
        Some(FieldReading { value, text, score })
    }

    /// Learns the characters of the area from what the user says it shows.
    pub(super) fn teach(
        &self,
        picture: &Gray,
        grid: &Grid,
        models: &mut Models,
        typed: &str,
    ) -> Result<(), TeachError> {
        if parse_value(&self.key, self.kind, typed.trim()).is_none() {
            return Err(TeachError::Value(typed.to_owned()));
        }
        let slots = self.slots(picture, grid);
        let all: Vec<char> = typed.chars().filter(|c| !c.is_whitespace()).collect();
        // A font either gives the point a box of its own, or draws it on the characters beside it.
        let without_point: Vec<char> = all.iter().copied().filter(|&c| c != '.').collect();
        let seen = slots.len();
        let (chars, slots): (Vec<char>, Vec<Slot>) = if seen == all.len() {
            (all.clone(), slots)
        } else {
            let kept: Vec<Slot> = slots
                .into_iter()
                .filter(|s| s.dot != Some(Dot::Alone))
                .collect();
            (without_point, kept)
        };
        // Boxes beside the characters typed hold something else, such as a unit or an icon.
        let Some(spare) = slots.len().checked_sub(chars.len()) else {
            return Err(TeachError::Count {
                typed: all.len(),
                seen,
            });
        };
        // The goggles write from the left, and what is left over is their unit; the OSD is aligned in its own way.
        let start = match self.area {
            Area::Free(_) => 0,
            Area::Grid(_) => alignment(&chars, &slots, spare, models),
        };
        let mut learned = models.clone();
        for (ch, slot) in chars.into_iter().zip(slots.into_iter().skip(start)) {
            if matches!(ch, '.' | ':') {
                continue;
            }
            if let Some(found) = slot.best(&learned)
                && found.ch != ch
                && found.score >= SAME
            {
                return Err(TeachError::Contradiction {
                    typed: ch,
                    found: found.ch,
                });
            }
            // A character already read well needs no new sample: one with something behind it would only blur
            // what the character looks like.
            // Nor is anything learned from a box that shows more than the character.
            if slot.covered
                || slot
                    .best(&learned)
                    .is_some_and(|found| found.ch == ch && found.score >= SURE)
            {
                continue;
            }
            learned.push(slot.sample(ch));
        }
        *models = learned;
        Ok(())
    }

    /// Whether something else is drawn behind any character of the value.
    pub(super) fn is_covered(&self, picture: &Gray, grid: &Grid) -> bool {
        self.slots(picture, grid).iter().any(|slot| slot.covered)
    }

    /// The character boxes of the area that have something in them, from the left.
    fn slots(&self, picture: &Gray, grid: &Grid) -> Vec<Slot> {
        match self.area {
            Area::Grid(run) => grid_slots(picture, grid, run, is_whole(&self.key)),
            Area::Free(area) => free_slots(picture, area),
        }
    }
}

/// Which box the first character typed is in, when there are `spare` boxes more than characters: where the
/// characters already learned fit best. Knowing none of them, the OSD writes numbers to the right of their place.
fn alignment(chars: &[char], slots: &[Slot], spare: usize, models: &Models) -> usize {
    let fit = |start: usize| -> f32 {
        chars
            .iter()
            .zip(&slots[start..])
            .filter_map(|(&ch, slot)| slot.score_as(ch, models))
            .sum()
    };
    (0..=spare)
        .max_by(|&a, &b| fit(a).total_cmp(&fit(b)))
        .unwrap_or(spare)
}

fn crop(picture: &Gray, x: i64, y: i64, width: u32, height: u32) -> Gray {
    let data = (0..i64::from(height))
        .flat_map(|dy| (0..i64::from(width)).map(move |dx| picture.at(x + dx, y + dy)))
        .collect();
    Gray {
        width,
        height,
        data,
    }
}

/// The boxes of a run of cells. In a `whole` value no point is looked for: what looks like one is something else, and
/// taking it out would spoil the character.
fn grid_slots(picture: &Gray, grid: &Grid, run: CellRect, whole: bool) -> Vec<Slot> {
    let mut slots = Vec::new();
    for column in run.column..run.column + run.cells {
        if !grid.has_ink(picture, column, run.row) && !has_point(picture, grid, column, run.row) {
            continue;
        }
        let cell = grid.cell(column, run.row);
        let dot = find_point(picture, cell).filter(|d| !whole || d.0 == Dot::Colon);
        // The point is taken out of the box, so that a digit looks the same with and without it.
        let mut boxed = crop(
            picture,
            i64::from(cell.x) - SHIFT_X,
            i64::from(cell.y) - SHIFT_Y,
            cell.width + 2 * SHIFT_X as u32,
            cell.height + 2 * SHIFT_Y as u32,
        );
        if let Some((side, at)) = dot
            && matches!(side, Dot::Before | Dot::After)
        {
            erase(&mut boxed, cell, at);
        }
        let inside = crop(&boxed, SHIFT_X, SHIFT_Y, cell.width, cell.height);
        slots.push(Slot {
            x: i64::from(cell.x),
            picture: boxed,
            dot: dot.map(|d| d.0),
            covered: is_covered(&inside.data),
        });
    }
    slots.sort_by_key(|s| s.x);
    slots
}

/// Whether a cell too empty to hold a character holds a point.
fn has_point(picture: &Gray, grid: &Grid, column: u32, row: u32) -> bool {
    find_point(picture, grid.cell(column, row)).is_some()
}

/// A point: a small, roughly square blob in the lower part of the box.
fn find_point(picture: &Gray, cell: PixelRect) -> Option<(Dot, PixelRect)> {
    let blobs = picture.blobs(cell);
    let small = |b: &PixelRect| b.width * 3 <= cell.width && b.height * 5 <= cell.height;
    let low = |b: &PixelRect| (b.y - cell.y) * 2 >= cell.height;
    let round = |b: &PixelRect| b.width <= b.height * 2 && b.height <= b.width * 2 && b.width > 1;
    let has_character = blobs.iter().any(|b| !small(b));
    let dots: Vec<&PixelRect> = blobs.iter().filter(|b| small(b) && round(b)).collect();
    if !has_character && dots.iter().any(|b| low(b)) && dots.iter().any(|b| !low(b)) {
        return Some((Dot::Colon, *dots[0]));
    }
    let point = **dots.iter().find(|b| low(b))?;
    let side = if !has_character {
        Dot::Alone
    } else if (point.x - cell.x) * 2 < cell.width {
        Dot::Before
    } else {
        Dot::After
    };
    Some((side, point))
}

/// Paints over the point with the level of what is around the character.
fn erase(boxed: &mut Gray, cell: PixelRect, point: PixelRect) {
    let grow = 2i64;
    let around = boxed.at(SHIFT_X + 1, SHIFT_Y + 1);
    let (left, top) = (
        i64::from(point.x - cell.x) + SHIFT_X,
        i64::from(point.y - cell.y) + SHIFT_Y,
    );
    for y in top - grow..top + i64::from(point.height) + grow {
        for x in left - grow..left + i64::from(point.width) + grow {
            if x >= 0 && y >= 0 && x < i64::from(boxed.width) && y < i64::from(boxed.height) {
                boxed.data[y as usize * boxed.width as usize + x as usize] = around;
            }
        }
    }
}

/// The level that separates the letters of the goggles from what is behind them: they have no outline, so they are
/// told by being much brighter than most of the rectangle.
fn letters_level(picture: &Gray, area: PixelRect) -> u8 {
    let mut levels = crop(
        picture,
        i64::from(area.x),
        i64::from(area.y),
        area.width,
        area.height,
    )
    .data;
    levels.sort_unstable();
    let median = levels.get(levels.len() / 2).copied().unwrap_or(0);
    median.saturating_add(LETTERS_ABOVE).max(LETTERS_AT_LEAST)
}

/// Cuts a rectangle into characters where the columns have nothing bright, and brings each to one size.
fn free_slots(picture: &Gray, area: PixelRect) -> Vec<Slot> {
    let level = letters_level(picture, area);
    let lit = |x: u32, y: u32| picture.at(i64::from(x), i64::from(y)) >= level;
    let inked = |x| (area.y..area.y + area.height).any(|y| lit(x, y));
    runs(area.x..area.x + area.width, inked)
        .into_iter()
        .map(|(x, width)| {
            let rows: Vec<u32> = (area.y..area.y + area.height)
                .filter(|&y| (x..x + width).any(|x| lit(x, y)))
                .collect();
            let tall = rows.last().unwrap_or(&area.y) - rows.first().unwrap_or(&area.y) + 1;
            let is_point = tall * 4 <= area.height
                && width * 4 <= area.height
                && rows
                    .first()
                    .is_some_and(|&y| (y - area.y) * 2 >= area.height);
            Slot {
                x: i64::from(x),
                picture: resize(picture, x, width, area),
                dot: is_point.then_some(Dot::Alone),
                // The goggles draw their letters thick: how much is bright tells nothing about them.
                covered: false,
            }
        })
        .collect()
}

/// The character of `width` columns at `x`, at the height of the area, scaled to the size compared and centred, with
/// the margin of a box. The proportions are kept, so that a narrow character stays narrow.
fn resize(picture: &Gray, x: u32, width: u32, area: PixelRect) -> Gray {
    let scale = f64::from(area.height) / f64::from(FREE_HEIGHT);
    let centring = (f64::from(FREE_WIDTH) - f64::from(width) / scale) / 2.0;
    let (wide, tall) = (
        FREE_WIDTH + 2 * SHIFT_X as u32,
        FREE_HEIGHT + 2 * SHIFT_Y as u32,
    );
    let mut data = Vec::with_capacity((wide * tall) as usize);
    for row in 0..tall {
        for column in 0..wide {
            let across = f64::from(column) - SHIFT_X as f64 - centring;
            let down = f64::from(row) - SHIFT_Y as f64;
            let sx = f64::from(x) + across * scale;
            let sy = f64::from(area.y) + down * scale;
            // A pixel of each side is taken too, which keeps the edge of the character and no neighbour.
            let sx = sx.clamp(f64::from(x) - 1.0, f64::from(x + width));
            data.push(picture.at(sx.round() as i64, sy.round() as i64));
        }
    }
    Gray {
        width: wide,
        height: tall,
        data,
    }
}

/// The value the characters of `text` stand for, in the unit of the column `key`.
///
/// Letters after a number are its unit and are dropped. A distance with a decimal point is in kilometres, as the OSD
/// writes it, and the column is in metres.
#[must_use]
pub fn parse_value(key: &str, kind: FieldKind, text: &str) -> Option<FieldValue> {
    if text.is_empty() {
        return None;
    }
    match kind {
        FieldKind::Text => Some(FieldValue::Text(text.to_owned())),
        FieldKind::Time => {
            let mut seconds = 0u32;
            let parts: Vec<&str> = text.split(':').collect();
            if parts.len() < 2 || parts.len() > 3 {
                return None;
            }
            for part in parts {
                let part = part.trim().parse::<u32>().ok()?;
                // What the user types is not bounded: a number too large is not a time.
                seconds = seconds.checked_mul(60)?.checked_add(part)?;
            }
            Some(FieldValue::Number(f64::from(seconds)))
        }
        FieldKind::Number => {
            let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.');
            let value: f64 = digits.trim().parse().ok().filter(|v: &f64| v.is_finite())?;
            let kilometres = key.ends_with("_dist_m") && digits.contains('.');
            Some(FieldValue::Number(if kilometres {
                value * 1000.0
            } else {
                value
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: Grid = Grid {
        cell_width: 24,
        cell_height: 36,
        origin_x: 6,
        origin_y: 6,
    };

    #[test]
    fn a_selection_covers_the_cells_it_reaches_into() {
        let rough = PixelRect {
            x: 80,
            y: 190,
            width: 64,
            height: 25,
        };
        assert_eq!(
            Field::selected("osd_mah_used".to_owned(), &GRID, rough).area,
            Area::Grid(CellRect {
                column: 3,
                row: 5,
                cells: 3
            })
        );
    }

    #[test]
    fn a_goggles_value_has_a_box_of_one_height() {
        let drawn = PixelRect {
            x: 96,
            y: 670,
            width: 40,
            height: 40,
        };
        assert_eq!(
            Field::selected(KEY_VTX_VOLTAGE_V.to_owned(), &GRID, drawn).area,
            Area::Free(PixelRect {
                x: 96,
                y: 678,
                width: 40,
                height: 24
            })
        );
    }

    #[test]
    fn knows_what_each_column_looks_like() {
        assert_eq!(FieldKind::of("osd_flight_mode"), FieldKind::Text);
        assert_eq!(FieldKind::of("osd_flight_time_s"), FieldKind::Time);
        assert_eq!(FieldKind::of("osd_current_a"), FieldKind::Number);
    }
}

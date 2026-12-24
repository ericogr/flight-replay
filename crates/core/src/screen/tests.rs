// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! Tests of the reading of pictures, on characters drawn here: white, with a dark outline, as an OSD draws them.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use super::*;
use crate::cancel::CancelToken;
use crate::config::Settings;
use crate::ffmpeg::{Tools, probe};
use crate::footage::{Footage, VideoPart};
use crate::render::{PlanInputs, build_plan, render};
use crate::timeline::SyncOptions;

/// Digits, the minus sign and a unit, five dots wide and seven tall.
const GLYPHS: [(char, [u8; 7]); 12] = [
    ('0', [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e]),
    ('1', [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e]),
    ('2', [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f]),
    ('3', [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e]),
    ('4', [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02]),
    ('5', [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e]),
    ('6', [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e]),
    ('7', [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e]),
    ('9', [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c]),
    ('-', [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00]),
    ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04]),
];
const DOT: u32 = 3;
const WIDTH: u32 = 320;
const HEIGHT: u32 = 720;
/// The grid of the pictures drawn: that of a picture 720 rows tall, moved off the corner.
const GRID: Grid = Grid {
    cell_width: 24,
    cell_height: 36,
    origin_x: 6,
    origin_y: 4,
};

fn fill(picture: &mut Gray, x: u32, y: u32, width: u32, height: u32, level: u8) {
    for row in y..(y + height).min(picture.height) {
        for column in x..(x + width).min(picture.width) {
            picture.data[(row * picture.width + column) as usize] = level;
        }
    }
}

/// Draws `text` from the cell at `column`, `row`. A point is drawn in the corner of the cell of the digit before it.
fn write(picture: &mut Gray, column: u32, row: u32, text: &str) {
    let mut at = column;
    for ch in text.chars() {
        if ch == '.' {
            let (x, y) = (
                GRID.origin_x + at * GRID.cell_width - 4,
                GRID.origin_y + row * GRID.cell_height + 25,
            );
            fill(picture, x - 2, y - 2, 7, 7, 20);
            fill(picture, x, y, 3, 3, 250);
            continue;
        }
        let (left, top) = (
            GRID.origin_x + at * GRID.cell_width + (GRID.cell_width - 5 * DOT) / 2,
            GRID.origin_y + row * GRID.cell_height + (GRID.cell_height - 7 * DOT) / 2,
        );
        let rows = GLYPHS.iter().find(|g| g.0 == ch).expect("a known glyph").1;
        for (outline, level) in [(2, 20), (0, 250)] {
            for (y, bits) in rows.iter().enumerate() {
                for x in 0..5 {
                    if bits & (0x10 >> x) != 0 {
                        fill(
                            picture,
                            left + x * DOT - outline,
                            top + y as u32 * DOT - outline,
                            DOT + 2 * outline,
                            DOT + 2 * outline,
                            level,
                        );
                    }
                }
            }
        }
        at += 1;
    }
}

fn picture(texts: &[(u32, u32, &str)]) -> Gray {
    let mut picture = Gray::filled(WIDTH, HEIGHT, 160);
    for &(column, row, text) in texts {
        write(&mut picture, column, row, text);
    }
    picture
}

fn field(key: &str, column: u32, row: u32, cells: u32) -> Field {
    Field {
        key: key.to_owned(),
        kind: FieldKind::Number,
        area: Area::Grid(CellRect { column, row, cells }),
    }
}

/// A setup that has learned every digit from one picture.
fn taught() -> Setup {
    let mut setup = Setup::new(WIDTH, HEIGHT, GRID);
    let lesson = picture(&[(0, 0, "01234"), (0, 1, "56789"), (0, 2, "-1")]);
    setup
        .teach(0, field("osd_mah_used", 0, 0, 5), &lesson, "01234")
        .unwrap();
    setup
        .teach(0, field("osd_heading_deg", 0, 1, 5), &lesson, "56789")
        .unwrap();
    setup
        .teach(0, field("osd_altitude_m", 0, 2, 2), &lesson, "-1")
        .unwrap();
    setup
}

fn read(setup: &Setup, picture: &Gray, field: &Field) -> Option<String> {
    field
        .read(picture, &setup.grid, setup.models(field))
        .map(|r| r.text)
}

/// A picture with `text` at the end of the first three cells of the fourth row, as the OSD aligns a number, over a white box with black letters, as the goggles draw
/// one behind a value of the OSD.
fn covered(text: &str) -> Gray {
    covered_at(3 - text.len() as u32, text)
}

/// As [`covered`], with `text` from the cell at `column`.
fn covered_at(column: u32, text: &str) -> Gray {
    let mut shot = picture(&[]);
    let (left, top) = (GRID.origin_x, GRID.origin_y + 3 * GRID.cell_height);
    fill(&mut shot, left, top + 3, 3 * GRID.cell_width, 27, 245);
    for bar in 0..9 {
        fill(&mut shot, left + 2 + bar * 8, top + 9, 3, 15, 10);
    }
    write(&mut shot, column, 3, text);
    thin_outline(&mut shot, top, GRID.cell_height);
    shot
}

/// Leaves one pixel of outline around the characters of the rows given: over a white box the rest of it is lost.
fn thin_outline(picture: &mut Gray, top: u32, height: u32) {
    let drawn = picture.clone();
    for y in top..top + height {
        for x in 0..picture.width {
            let beside = |dx, dy| drawn.at(i64::from(x) + dx, i64::from(y) + dy) == 250;
            if drawn.at(x.into(), y.into()) == 20
                && !(-1..=1).any(|dy| (-1..=1).any(|dx| beside(dx, dy)))
            {
                picture.data[(y * picture.width + x) as usize] = 245;
            }
        }
    }
}

#[test]
fn reads_a_value_with_something_drawn_behind_it() {
    let setup = taught();
    let throttle = field("osd_throttle_pct", 0, 3, 3);
    for text in ["56", "57", "40", "0"] {
        assert_eq!(
            read(&setup, &covered(text), &throttle).as_deref(),
            Some(text)
        );
    }
    assert_eq!(read(&setup, &covered(""), &throttle), None);
}

#[test]
fn a_box_with_something_behind_it_is_not_taken_for_empty_after_a_digit() {
    let setup = taught();
    let throttle = field("osd_throttle_pct", 0, 3, 3);
    // The third box holds no character that is known: the value may go on in it.
    assert_eq!(read(&setup, &covered_at(0, "56"), &throttle), None);
}

#[test]
fn learns_nothing_from_a_value_with_something_behind_it() {
    let shot = covered("56");
    let throttle = field("osd_throttle_pct", 0, 3, 3);
    let mut new = Setup::new(WIDTH, HEIGHT, GRID);
    assert_eq!(
        new.teach(0, throttle.clone(), &shot, "56"),
        Err(TeachError::Covered)
    );
    assert!(new.osd_models.is_empty());

    let mut setup = taught();
    let learned = setup.osd_models.clone();
    setup.teach(0, throttle, &shot, "56").unwrap();
    assert_eq!(setup.osd_models, learned);
}

#[test]
fn a_saved_sample_with_something_behind_its_character_is_dropped() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("setup.toml");
    let mut setup = taught();
    let clean = setup.osd_models.clone();
    setup.osd_models.push(models::Sample {
        ch: '5',
        width: GRID.cell_width,
        height: GRID.cell_height,
        pixels: (0..GRID.cell_width * GRID.cell_height)
            .map(|i| if i % 2 == 0 { 250 } else { 20 })
            .collect(),
    });
    setup.save(&path).unwrap();
    assert_eq!(Setup::load(&path).unwrap().osd_models, clean);
}

#[test]
fn finds_the_origin_of_the_grid_from_the_characters() {
    let shot = picture(&[(1, 1, "12345"), (4, 3, "6780")]);
    let grid = Grid::calibrated(&shot);
    assert!(grid.origin_x.abs_diff(GRID.origin_x) <= 1, "{grid:?}");
    assert!(grid.origin_y.abs_diff(GRID.origin_y) <= 1, "{grid:?}");
}

#[test]
fn finds_the_elements_and_not_a_bright_cloud() {
    let mut shot = picture(&[(2, 1, "42")]);
    fill(&mut shot, 200, 100, 80, 60, 240);
    let found = GRID.elements(&shot);
    assert_eq!(
        found,
        [CellRect {
            column: 2,
            row: 1,
            cells: 2
        }]
    );
}

#[test]
fn reads_what_it_was_taught_with_points_and_signs() {
    let setup = taught();
    let shot = picture(&[(3, 3, "907"), (0, 4, "3.8"), (6, 4, "-25")]);
    assert_eq!(
        read(&setup, &shot, &field("x", 3, 3, 3)).as_deref(),
        Some("907")
    );
    assert_eq!(
        read(&setup, &shot, &field("osd_current_a", 0, 4, 2)).as_deref(),
        Some("3.8")
    );
    assert_eq!(
        read(&setup, &shot, &field("x", 6, 4, 3)).as_deref(),
        Some("-25")
    );
    assert_eq!(setup.missing_digits().osd, [] as [char; 0]);
}

#[test]
fn leaves_out_a_value_with_an_unreadable_character_instead_of_shortening_it() {
    let setup = taught();
    let mut shot = picture(&[(3, 3, "907")]);
    // Stripes over the middle digit: something is there, and it is no known character.
    for stripe in 0..5 {
        fill(
            &mut shot,
            GRID.origin_x + 4 * 24 + 2,
            GRID.origin_y + 3 * 36 + 6 + stripe * 6,
            20,
            3,
            250,
        );
        fill(
            &mut shot,
            GRID.origin_x + 4 * 24 + 2,
            GRID.origin_y + 3 * 36 + 9 + stripe * 6,
            20,
            3,
            20,
        );
    }
    assert_eq!(read(&setup, &shot, &field("x", 3, 3, 3)), None);
}

#[test]
fn a_box_wider_than_the_value_still_teaches_and_reads() {
    let mut setup = taught();
    let shot = picture(&[(5, 3, "64")]);
    setup
        .teach(0, field("osd_throttle_pct", 4, 3, 3), &shot, "64")
        .unwrap();
    let added = setup.segments[0].fields.last().unwrap().clone();
    assert_eq!(read(&setup, &shot, &added).as_deref(), Some("64"));
}

#[test]
fn refuses_to_learn_what_does_not_match_the_box() {
    let mut setup = Setup::new(WIDTH, HEIGHT, GRID);
    let shot = picture(&[(0, 0, "12")]);
    let error = setup
        .teach(0, field("x", 0, 0, 2), &shot, "123")
        .unwrap_err();
    assert_eq!(error, TeachError::Count { typed: 3, seen: 2 });
    assert!(setup.segments[0].fields.is_empty() && setup.osd_models.is_empty());
}

#[test]
fn a_number_ends_where_its_unit_starts() {
    let mut setup = taught();
    let lesson = picture(&[(0, 0, "12V")]);
    setup
        .teach(0, field("osd_altitude_m", 0, 0, 3), &lesson, "12V")
        .unwrap();
    let shot = picture(&[(0, 0, "34V56")]);
    let wide = field("osd_heading_deg", 0, 0, 5);
    assert_eq!(read(&setup, &shot, &wide).as_deref(), Some("34"));
}

#[test]
fn refuses_a_typing_mistake_and_learns_nothing_from_it() {
    let mut setup = taught();
    let before = setup.osd_models.clone();
    let shot = picture(&[(0, 0, "130")]);
    let error = setup
        .teach(0, field("osd_heading_deg", 0, 0, 3), &shot, "138")
        .unwrap_err();
    assert_eq!(
        error,
        TeachError::Contradiction {
            typed: '8',
            found: '0'
        }
    );
    assert_eq!(setup.osd_models, before);
}

#[test]
fn tells_the_digits_each_font_still_lacks() {
    let mut setup = taught();
    assert_eq!(setup.missing_digits().osd, Vec::<char>::new());
    assert_eq!(setup.missing_digits().goggles, Vec::<char>::new());
    let goggles = Field {
        key: KEY_VRX_VOLTAGE_V.to_owned(),
        kind: FieldKind::Number,
        area: Area::Free(PixelRect {
            x: 0,
            y: 600,
            width: 60,
            height: 24,
        }),
    };
    setup.teach(0, goggles, &picture(&[]), "").unwrap();
    assert_eq!(setup.missing_digits().goggles.len(), 10);
}

#[test]
fn understands_times_units_and_kilometres() {
    let number = |key, text| parse_value(key, FieldKind::Number, text);
    assert_eq!(
        number("vtx_voltage_v", "7.6V"),
        Some(FieldValue::Number(7.6))
    );
    assert_eq!(
        number("osd_home_dist_m", "2.04"),
        Some(FieldValue::Number(2040.0))
    );
    assert_eq!(
        number("osd_home_dist_m", "397"),
        Some(FieldValue::Number(397.0))
    );
    assert_eq!(
        parse_value("osd_flight_time_s", FieldKind::Time, "04:38"),
        Some(FieldValue::Number(278.0))
    );
    assert_eq!(number("x", "V"), None);
}

#[test]
fn a_new_layout_starts_as_a_copy_and_applies_from_its_time() {
    let mut setup = taught();
    let second = setup.split_at(10.0);
    assert_eq!(second, 1);
    assert_eq!(setup.segments[1].fields, setup.segments[0].fields);
    assert_eq!(setup.split_at(10.0), 1);
    assert_eq!((setup.segment_at(9.9), setup.segment_at(10.0)), (0, 1));
    setup.remove_segment(0);
    assert_eq!(setup.segments.len(), 2);
}

#[test]
fn saves_and_loads_the_setup_with_what_it_learned() {
    let setup = taught();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("setups").join("180.toml");
    setup.save(&path).unwrap();
    let loaded = Setup::load(&path).unwrap();
    assert_eq!(loaded, setup);
    let shot = picture(&[(3, 3, "507")]);
    assert_eq!(
        read(&loaded, &shot, &field("x", 3, 3, 3)).as_deref(),
        Some("507")
    );
}

/// Writes the pictures, ten a second, as a video.
fn encode(tools: &Tools, pictures: &[Gray], path: &Path) {
    let size = format!("{WIDTH}x{HEIGHT}");
    let mut child = Command::new(tools.ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-f", "rawvideo"])
        .args(["-pix_fmt", "gray", "-s", &size, "-r", "10", "-i", "-"])
        .args(["-c:v", "mpeg4", "-q:v", "2", "-pix_fmt", "yuv420p"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg starts");
    let mut input = child.stdin.take().expect("piped");
    for picture in pictures {
        input.write_all(&picture.data).expect("ffmpeg reads");
    }
    drop(input);
    assert!(child.wait().expect("ffmpeg ends").success());
}

#[test]
fn reads_a_video_that_changes_layout_and_makes_its_sound() {
    let Ok(tools) = Tools::locate(None) else {
        eprintln!("FFmpeg is not installed: skipped");
        return;
    };
    // Three seconds with the throttle on one row, then three on another.
    let pictures: Vec<Gray> = (0..60u32)
        .map(|i| {
            let value = format!("{}", 40 + i / 5);
            picture(&[(3, if i < 30 { 3 } else { 6 }, value.as_str())])
        })
        .collect();
    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("flight.mp4");
    encode(&tools, &pictures, &video);
    let footage = Footage::single(video.clone(), probe(&tools, &video).unwrap());

    let mut setup = taught();
    for segment in &mut setup.segments {
        segment.fields.clear();
    }
    setup
        .teach(0, field("osd_throttle_pct", 3, 3, 2), &pictures[0], "")
        .unwrap();
    let second = setup.split_at(3.0);
    setup
        .teach(
            second,
            field("osd_throttle_pct", 3, 6, 2),
            &pictures[30],
            "",
        )
        .unwrap();

    let options = ReadOptions { rate: 5.0 };
    let mut done = 0.0;
    let reading = read_video(
        &tools,
        &footage,
        &setup,
        options,
        &CancelToken::new(),
        &mut |share| done = share,
    )
    .unwrap();
    assert!(done > 0.9, "{done}");
    let throttle = reading.recording.table.series("osd_throttle_pct").unwrap();
    assert!(throttle.stats.coverage_pct() > 90.0, "{:?}", throttle.stats);
    assert!((throttle.at(0.0) - 40.0).abs() < 1.5 && (throttle.at(5.8) - 51.0).abs() < 1.5);

    let cache = cache_file(folder.path(), &footage, &setup, options);
    save_cache(&cache, &reading).unwrap();
    let cached = load_cache(&cache).expect("the reading was stored");
    assert_eq!(
        cached.recording.table.rows(),
        reading.recording.table.rows()
    );
    assert_eq!(cached.coverage, reading.coverage);

    let settings = Settings {
        draw_osd: false,
        draw_srt: false,
        make_sound: true,
        ..Settings::default()
    };
    let plan = build_plan(&PlanInputs {
        footage,
        osd: None,
        osd_parts: &[],
        picture_telemetry: Some(&reading.recording),
        srt: None,
        font: None,
        settings: &settings,
        encoders: &[],
        sync: SyncOptions::default(),
        window: None,
        output: folder.path().join("out.mp4"),
        overwrite: false,
        replace_audio: false,
    })
    .unwrap();
    let outcome = render(&tools, &plan, &CancelToken::new(), &mut |_| {}).unwrap();
    assert!(outcome.audio_stats.is_some_and(|s| s.peak > 0.0));
}

#[test]
fn a_reading_has_the_time_of_the_frame_it_read() {
    let Ok(tools) = Tools::locate(None) else {
        eprintln!("FFmpeg is not installed: skipped");
        return;
    };
    // Ten frames a second: the value changes at 1.2 s.
    let pictures: Vec<Gray> = (0..30u32)
        .map(|i| picture(&[(3, 3, if i < 12 { "11" } else { "22" })]))
        .collect();
    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("change.mp4");
    encode(&tools, &pictures, &video);
    let footage = Footage::single(video.clone(), probe(&tools, &video).unwrap());
    let mut setup = taught();
    for segment in &mut setup.segments {
        segment.fields.clear();
    }
    setup
        .teach(0, field("osd_throttle_pct", 3, 3, 2), &pictures[0], "")
        .unwrap();

    let options = ReadOptions { rate: 2.0 };
    let cancel = CancelToken::new();
    let reading = read_video(&tools, &footage, &setup, options, &cancel, &mut |_| {}).unwrap();

    let table = &reading.recording.table;
    let throttle = table.series("osd_throttle_pct").unwrap();
    let changed = throttle
        .times
        .iter()
        .zip(&throttle.values)
        .find(|&(_, &value)| value > 15.0)
        .map(|(&time, _)| time)
        .expect("the change is read");
    assert!(
        changed >= 1.2,
        "read as changed at {changed} s, before it did"
    );
}

#[test]
fn a_cancelled_reading_stops_and_says_so() {
    let Ok(tools) = Tools::locate(None) else {
        eprintln!("FFmpeg is not installed: skipped");
        return;
    };
    let pictures = vec![picture(&[(3, 3, "11")]); 10];
    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("flight.mp4");
    encode(&tools, &pictures, &video);
    let footage = Footage::single(video.clone(), probe(&tools, &video).unwrap());
    let mut setup = taught();
    setup
        .teach(0, field("osd_throttle_pct", 3, 3, 2), &pictures[0], "")
        .unwrap();
    let cancel = CancelToken::new();
    cancel.cancel();
    let options = ReadOptions::default();
    let result = read_video(&tools, &footage, &setup, options, &cancel, &mut |_| {});
    assert!(matches!(result, Err(ReadError::Cancelled)), "{result:?}");
}

#[test]
fn a_flight_of_two_videos_is_read_on_one_timeline() {
    let Ok(tools) = Tools::locate(None) else {
        eprintln!("FFmpeg is not installed: skipped");
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let parts = ["11", "22"].map(|value| {
        let path = folder.path().join(format!("{value}.mp4"));
        let pictures = vec![picture(&[(3, 3, value)]); 20];
        encode(&tools, &pictures, &path);
        VideoPart {
            info: probe(&tools, &path).unwrap(),
            path,
        }
    });
    let footage = Footage::new(parts.into()).unwrap();
    let mut setup = taught();
    for segment in &mut setup.segments {
        segment.fields.clear();
    }
    let lesson = picture(&[(3, 3, "11")]);
    setup
        .teach(0, field("osd_throttle_pct", 3, 3, 2), &lesson, "")
        .unwrap();

    let options = ReadOptions { rate: 2.0 };
    let cancel = CancelToken::new();
    let reading = read_video(&tools, &footage, &setup, options, &cancel, &mut |_| {}).unwrap();

    let table = &reading.recording.table;
    let throttle = table.series("osd_throttle_pct").unwrap();
    assert_eq!(
        throttle.times,
        [0.25, 0.75, 1.25, 1.75, 2.25, 2.75, 3.25, 3.75]
    );
    assert_eq!(throttle.values[3..5], [11.0, 22.0]);
}

#[test]
fn a_time_too_large_to_count_is_not_a_time() {
    assert_eq!(
        parse_value("osd_flight_time_s", FieldKind::Time, "99999999:00"),
        None
    );
}

#[test]
fn a_saved_grid_with_cells_of_no_size_is_refused() {
    let grid = Grid {
        cell_width: 0,
        ..Grid::for_height(720)
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("setup.toml");
    Setup::new(1280, 720, grid).save(&path).unwrap();
    assert!(matches!(Setup::load(&path), Err(SetupError::Grid)));
}

#[test]
fn a_covered_number_is_only_read_when_every_digit_is_known() {
    // Behind something a digit never learned would be taken for another one.
    let mut setup = taught();
    setup.osd_models.forget(|sample| sample.ch == '9');
    let throttle = field("osd_throttle_pct", 0, 3, 3);
    assert_eq!(read(&setup, &covered("56"), &throttle), None);
}

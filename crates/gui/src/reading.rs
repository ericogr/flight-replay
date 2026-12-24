// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! What the step that reads the picture holds, its choices, and what it asks for the sound, with no iced in it.

use std::fmt;
use std::sync::Arc;

use flight_replay_core::cancel::CancelToken;
use flight_replay_core::screen::{
    DEFAULT_PROFILE, FieldCoverage, GOGGLE_FIELDS, Gray, Lost, PixelRect, ReadOptions, Setup,
    profile_name, same_profile,
};
use flight_replay_core::synth::ColumnSettings;
use flight_replay_core::telemetry::catalog::{
    CATALOG, KEY_AIR_SPEED_KMH, KEY_ALTITUDE_M, KEY_BATT_CELL_V, KEY_CURRENT_A, KEY_FLIGHT_MODE,
    KEY_GPS_LAT, KEY_GPS_LON, KEY_GPS_SPEED_KMH, KEY_HOME_DIST_M, KEY_MAH_USED, KEY_THROTTLE_PCT,
    KEY_TRIP_DIST_M,
};
use iced::widget::image::Handle;

/// The values most OSDs show, offered first.
const COMMON: [&str; 12] = [
    KEY_THROTTLE_PCT,
    KEY_BATT_CELL_V,
    KEY_CURRENT_A,
    KEY_MAH_USED,
    KEY_ALTITUDE_M,
    KEY_GPS_SPEED_KMH,
    KEY_AIR_SPEED_KMH,
    KEY_HOME_DIST_M,
    KEY_TRIP_DIST_M,
    KEY_GPS_LAT,
    KEY_GPS_LON,
    KEY_FLIGHT_MODE,
];

/// The column of a value the user names starts with this.
const CUSTOM_PREFIX: &str = "custom_";

/// What a value can be said to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// A column of the program, with what it is.
    Column { key: String, label: String },
    /// A value the user names.
    Custom,
}

impl Choice {
    /// The column with this key, called what the screens call it.
    pub fn column(key: &str) -> Self {
        Self::Column {
            key: key.to_owned(),
            label: label_of(key),
        }
    }
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Column { label, .. } => f.write_str(label),
            Self::Custom => f.write_str("Another value (name it)"),
        }
    }
}

/// Every choice: the common ones, what the goggles show, the rest, and a name of the user's own.
pub fn choices() -> Vec<Choice> {
    let column = |key: &str, label: &str| Choice::Column {
        key: key.to_owned(),
        label: label.to_owned(),
    };
    let catalog = |key: &str| {
        CATALOG
            .iter()
            .find(|f| f.key == key)
            .map(|f| column(key, f.desc))
    };
    let common = COMMON.iter().filter_map(|key| catalog(key));
    let goggles = GOGGLE_FIELDS
        .iter()
        .map(|(key, desc)| column(key, &goggles_label(desc)));
    let rest = CATALOG
        .iter()
        .filter(|f| !COMMON.contains(&f.key.as_ref()))
        .map(|f| column(&f.key, f.desc));
    common
        .chain(goggles)
        .chain(rest)
        .chain([Choice::Custom])
        .collect()
}

/// What a column is called on the screens.
pub fn label_of(key: &str) -> String {
    if let Some(field) = CATALOG.iter().find(|f| f.key == key) {
        return field.desc.to_owned();
    }
    GOGGLE_FIELDS.iter().find(|(k, _)| *k == key).map_or_else(
        || key.trim_start_matches(CUSTOM_PREFIX).replace('_', " "),
        |(_, desc)| goggles_label(desc),
    )
}

fn goggles_label(desc: &str) -> String {
    format!("goggles: {desc}")
}

/// A value of the OSD that the motor sound follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundValue {
    pub key: String,
    /// What it gives the sound.
    pub gives: &'static str,
    /// Without it there is no sound.
    pub needed: bool,
    pub marked: bool,
}

/// The values worth marking for the sound, the needed one first, and whether each is marked in some layout. One speed
/// is enough: with either marked, the other is not asked for. The attitude is left out, because most OSDs show it as a
/// drawing and it changes little.
pub fn sound_values(columns: &ColumnSettings, setup: &Setup) -> Vec<SoundValue> {
    let marked = |key: &str| {
        setup
            .segments
            .iter()
            .flat_map(|segment| &segment.fields)
            .any(|field| field.key == key)
    };
    let value = |key: &str, gives, needed| SoundValue {
        key: key.to_owned(),
        gives,
        needed,
        marked: marked(key),
    };
    let speeds = [&columns.air_speed, &columns.gps_speed];
    let one_speed_marked = speeds.iter().any(|key| marked(key));
    let mut values = vec![
        value(&columns.throttle, "the pitch of the motor", true),
        value(&columns.current, "how hard the motor works", false),
    ];
    values.extend(
        speeds
            .into_iter()
            .filter(|key| marked(key) || !one_speed_marked)
            .map(|key| value(key, "the wind (one speed is enough)", false)),
    );
    values.push(value(
        &columns.cell_voltage,
        "the motor slowing down as the battery drains",
        false,
    ));
    // An empty name turns the signal off in the settings.
    values.retain(|value| !value.key.is_empty());
    values
}

/// The column of a value the user named, or `None` for a name with no letter or digit.
pub fn custom_key(name: &str) -> Option<String> {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    slug.chars()
        .any(|c| c != '_')
        .then(|| format!("{CUSTOM_PREFIX}{slug}"))
}

/// A frame of the video shown on the screen.
#[derive(Debug, Clone)]
pub struct Shot {
    pub time_s: f64,
    pub gray: Arc<Gray>,
    pub handle: Handle,
}

/// What reading the whole video gave, apart from the telemetry.
#[derive(Debug, Clone)]
pub struct PictureReport {
    pub coverage: Vec<FieldCoverage>,
    pub lost: Vec<Lost>,
}

/// The reading of the whole video that is going on.
#[derive(Debug)]
pub struct ReadingRun {
    pub share: f32,
    pub cancel: CancelToken,
}

/// The step where the user says what is on the picture.
#[derive(Debug, Default)]
pub struct ReadingScreen {
    pub setup: Option<Setup>,
    /// The profile that `setup` is, by its name; `None` is the default one. Every change of the setup is written to it.
    pub profile: Option<String>,
    /// The other profiles there are for videos of this size.
    pub profiles: Vec<String>,
    /// The name typed for a new profile.
    pub profile_name: String,
    /// What is marked was marked before this video was opened, and the user has not changed it.
    pub kept: bool,
    /// The time of the video the slider is at.
    pub time_s: f64,
    pub shot: Option<Shot>,
    /// The frame that was asked for last: an answer for another one is ignored.
    pub frame_load: u64,
    /// What is selected on the picture, in pixels of the video.
    pub selection: Option<PixelRect>,
    pub choice: Option<Choice>,
    pub custom_name: String,
    pub typed: String,
    /// The marks or the rate changed after the last reading was started, or it failed: what was read is not what they
    /// would give.
    pub changed: bool,
    /// The user chose to go on without reading the video.
    pub skipped: bool,
    /// Why the selection could not be added.
    pub error: Option<String>,
    /// Why the picture, the marks that were kept or the whole video could not be read. It is shown at the top, where
    /// the reading is started, and not with the selection.
    pub failure: Option<String>,
    pub options: ReadOptions,
    pub run: Option<ReadingRun>,
    /// The number of the reading that is going on: what an earlier one says is ignored.
    pub run_number: u64,
}

impl ReadingScreen {
    /// The name typed for a new profile, if it can be one and is not taken.
    pub fn new_profile(&self) -> Option<String> {
        profile_name(&self.profile_name).filter(|_| !self.profile_is_taken())
    }

    /// Whether there is a profile with the name typed already.
    pub fn profile_is_taken(&self) -> bool {
        let typed = self.profile_name.trim();
        self.profiles
            .iter()
            .map(String::as_str)
            .chain([DEFAULT_PROFILE])
            .any(|name| same_profile(name, typed))
    }

    /// The column chosen for the selection.
    pub fn key(&self) -> Option<String> {
        match self.choice.as_ref()? {
            Choice::Column { key, .. } => Some(key.clone()),
            Choice::Custom => custom_key(&self.custom_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flight_replay_core::screen::{Field, Grid};

    #[test]
    fn names_the_values_of_the_user() {
        assert_eq!(
            custom_key("  Motor temp "),
            Some("custom_motor_temp".into())
        );
        assert_eq!(custom_key(" ! "), None);
        assert_eq!(label_of("custom_motor_temp"), "motor temp");
    }

    #[test]
    fn the_sound_asks_for_the_throttle_and_for_one_speed() {
        let columns = ColumnSettings::default();
        let grid = Grid::for_height(720);
        let mut setup = Setup::new(1280, 720, grid);
        let keys = |setup: &Setup| -> Vec<(String, bool)> {
            sound_values(&columns, setup)
                .into_iter()
                .map(|value| (value.key, value.marked))
                .collect()
        };
        let named = |list: &[(&str, bool)]| -> Vec<(String, bool)> {
            list.iter().map(|(k, m)| ((*k).to_owned(), *m)).collect()
        };
        assert_eq!(
            keys(&setup),
            named(&[
                (KEY_THROTTLE_PCT, false),
                (KEY_CURRENT_A, false),
                (KEY_AIR_SPEED_KMH, false),
                (KEY_GPS_SPEED_KMH, false),
                (KEY_BATT_CELL_V, false),
            ])
        );

        let somewhere = PixelRect {
            x: 100,
            y: 100,
            width: 32,
            height: 36,
        };
        for key in [KEY_THROTTLE_PCT, KEY_GPS_SPEED_KMH] {
            let field = Field::selected(key.to_owned(), &grid, somewhere);
            setup.segments[0].fields.push(field);
        }
        assert_eq!(
            keys(&setup),
            named(&[
                (KEY_THROTTLE_PCT, true),
                (KEY_CURRENT_A, false),
                (KEY_GPS_SPEED_KMH, true),
                (KEY_BATT_CELL_V, false),
            ])
        );
    }

    #[test]
    fn a_column_is_called_the_same_in_the_list_and_on_the_screens() {
        for choice in choices() {
            if let Choice::Column { key, label } = choice {
                assert_eq!(label_of(&key), label);
            }
        }
    }
}

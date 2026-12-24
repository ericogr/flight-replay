// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 EricoGR

//! The setups the user keeps, one file for each: a pilot with several aircraft, or several OSDs, has one for each. The
//! folder is the list, so there is no index to keep in step with it.

use std::fs;
use std::path::{Path, PathBuf};

/// The longest name of a profile, in characters.
const MAX_NAME: usize = 40;

/// The name the default profile goes by on the screens, which no other can take.
pub const DEFAULT_PROFILE: &str = "Default";

/// The profiles for pictures of one size, in a folder. A profile is called by its name, and the default one, which is
/// always there and may have no file yet, by `None`.
#[derive(Debug, Clone)]
pub struct Profiles {
    folder: PathBuf,
    /// What the names of the files start with, before the name of the profile.
    stem: String,
}

impl Profiles {
    /// The profiles for pictures of this size.
    #[must_use]
    pub fn new(folder: &Path, width: u32, height: u32) -> Self {
        Self {
            folder: folder.to_path_buf(),
            stem: format!("reading-{width}x{height}"),
        }
    }

    /// The file of a profile.
    #[must_use]
    pub fn path(&self, profile: Option<&str>) -> PathBuf {
        self.folder.join(match profile {
            Some(name) => format!("{}-{name}.toml", self.stem),
            None => format!("{}.toml", self.stem),
        })
    }

    /// The names of the profiles besides the default one, in alphabetical order. A folder that cannot be read has none.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|entry| {
                let file = entry.ok()?.file_name();
                let name = file
                    .to_str()?
                    .strip_prefix(&self.stem)?
                    .strip_prefix('-')?
                    .strip_suffix(".toml")?;
                (profile_name(name).as_deref() == Some(name)).then(|| name.to_owned())
            })
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }
}

/// What the user typed as the name of a profile, without the spaces around it. `None` if it cannot be one: it is part of
/// the name of a file, on every system, so it takes letters, digits, spaces and `-`, `_`, `(`, `)`.
#[must_use]
pub fn profile_name(typed: &str) -> Option<String> {
    let name = typed.trim();
    let fits = !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_()".contains(c));
    (fits && !same_profile(name, DEFAULT_PROFILE)).then(|| name.to_owned())
}

/// Whether two names are of the same profile. Some systems do not tell capital letters apart in the names of files.
#[must_use]
pub fn same_profile(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_could_not_be_a_file_everywhere_is_refused() {
        assert_eq!(
            profile_name("  Asa 2 (longa) "),
            Some("Asa 2 (longa)".into())
        );
        assert_eq!(profile_name("Avião"), Some("Avião".into()));
        for bad in ["", "  ", "a/b", "..", "a:b", "default", "a\nb"] {
            assert_eq!(profile_name(bad), None, "{bad:?}");
        }
        assert_eq!(profile_name(&"a".repeat(MAX_NAME + 1)), None);
    }

    #[test]
    fn the_folder_is_the_list_and_each_size_has_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let hd = Profiles::new(dir.path(), 1280, 720);
        let full = Profiles::new(dir.path(), 1920, 1080);
        assert_eq!(hd.names(), Vec::<String>::new());
        for path in [
            hd.path(None),
            hd.path(Some("wing-2")),
            hd.path(Some("Drone")),
            full.path(Some("other")),
            dir.path().join("settings.toml"),
        ] {
            fs::write(path, "").unwrap();
        }
        assert_eq!(hd.names(), ["Drone", "wing-2"]);
        assert_eq!(full.names(), ["other"]);
    }
}

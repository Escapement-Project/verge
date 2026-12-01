//! What the window keeps across launches.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::style::FaceChoice;

/// The window's settings, kept as JSON. A field the file lacks takes its default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub face: FaceChoice,
}

impl Settings {
    /// `verge/verge-gui.json` in the user's config directory: `~/.config` on Linux,
    /// `~/Library/Application Support` on macOS, `%APPDATA%` on Windows. `None` where the system
    /// names none.
    #[must_use]
    pub fn user_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("verge").join("verge-gui.json"))
    }

    /// The settings kept at `path`, or the defaults where there are none or they cannot be read.
    #[must_use]
    pub fn load(path: &Path) -> Settings {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Settings::default();
            }
            Err(error) => {
                tracing::warn!(
                    "cannot read {}: {error}. Using the defaults.",
                    path.display()
                );
                return Settings::default();
            }
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(
                "cannot read {}: {error}. Using the defaults.",
                path.display()
            );
            Settings::default()
        })
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)
    }
}

//! User settings stored in `config.toml` next to the executable.
//!
//! Only the Windows event loop reads and writes the file. The rest of the
//! items are still built and tested on every host.

#![cfg_attr(not(windows), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Shortest window edge in logical pixels.
pub const MIN_SIZE: u32 = 120;
/// Longest window edge in logical pixels.
pub const MAX_SIZE: u32 = 480;
/// Most bars the shader can draw.
pub const MAX_BARS: u32 = 32;
/// Default base colour of the bars.
pub const DEFAULT_COLOUR: &str = "#33d9f1";

/// Settings of the widget. Missing keys take the default value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Window edge in logical pixels, 120 to 480.
    pub size: u32,
    /// Overall opacity, 0.0 to 1.0.
    pub opacity: f32,
    /// Base colour of the bars as "#rrggbb".
    pub colour: String,
    /// Number of bars around the ring, 1 to 32.
    pub bars: u32,
    /// Saved left edge of the window in physical pixels.
    pub x: Option<i32>,
    /// Saved top edge of the window in physical pixels.
    pub y: Option<i32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            size: 220,
            opacity: 1.0,
            colour: DEFAULT_COLOUR.to_string(),
            bars: MAX_BARS,
            x: None,
            y: None,
        }
    }
}

impl Config {
    /// Path of `config.toml`, next to the running executable.
    pub fn file_path() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.join("config.toml"))
    }

    /// Read the file, or return the defaults when it is missing or broken.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                log::warn!("could not read {}: {err}", path.display());
                return Self::default();
            }
        };
        match toml::from_str::<Self>(&text) {
            Ok(mut config) => {
                config.clamp();
                config
            }
            Err(err) => {
                log::warn!("{} is not valid: {err}", path.display());
                Self::default()
            }
        }
    }

    /// Write the settings to `path`.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string(self).context("could not encode the settings")?;
        fs::write(path, text).with_context(|| format!("could not write {}", path.display()))
    }

    /// Keep the values inside the ranges the widget can show.
    pub fn clamp(&mut self) {
        self.size = self.size.clamp(MIN_SIZE, MAX_SIZE);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.bars = self.bars.clamp(1, MAX_BARS);
        if parse_colour(&self.colour).is_none() {
            self.colour = DEFAULT_COLOUR.to_string();
        }
    }

    /// Base colour as linear RGB with values 0 to 1, for the shader.
    pub fn colour_rgb(&self) -> [f32; 3] {
        let rgb = parse_colour(&self.colour).unwrap_or([0x33, 0xd9, 0xf1]);
        rgb.map(linear)
    }
}

/// sRGB byte to linear value, as the sRGB target expects linear colour.
fn linear(byte: u8) -> f32 {
    (f32::from(byte) / 255.0).powf(2.2)
}

/// Parse "#rrggbb" into three bytes.
fn parse_colour(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = [
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ];
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip() {
        let config = Config {
            size: 260,
            opacity: 0.8,
            colour: "#ff8800".to_string(),
            bars: 24,
            x: Some(-120),
            y: Some(48),
        };
        let text = toml::to_string(&config).expect("encode");
        let back: Config = toml::from_str(&text).expect("decode");
        assert_eq!(back, config);

        // An empty file gives all defaults.
        let empty: Config = toml::from_str("").expect("empty file");
        assert_eq!(empty, Config::default());
    }

    #[test]
    fn missing_position_stays_none() {
        let config = Config::default();
        let text = toml::to_string(&config).expect("encode");
        let back: Config = toml::from_str(&text).expect("decode");
        assert_eq!(back.x, None);
        assert_eq!(back.y, None);
        assert_eq!(back, config);
    }

    #[test]
    fn clamp_keeps_values_in_range() {
        let mut config = Config {
            size: 5,
            opacity: 4.0,
            colour: "red".to_string(),
            bars: 99,
            x: None,
            y: None,
        };
        config.clamp();
        assert_eq!(config.size, MIN_SIZE);
        assert_eq!(config.opacity, 1.0);
        assert_eq!(config.bars, MAX_BARS);
        assert_eq!(config.colour, DEFAULT_COLOUR);

        let mut small = Config {
            size: 9_999,
            opacity: -1.0,
            colour: "#00ff00".to_string(),
            bars: 0,
            x: None,
            y: None,
        };
        small.clamp();
        assert_eq!(small.size, MAX_SIZE);
        assert_eq!(small.opacity, 0.0);
        assert_eq!(small.bars, 1);
        assert_eq!(small.colour, "#00ff00");
    }

    #[test]
    fn colour_converts_to_linear_rgb() {
        assert_eq!(parse_colour("#33d9f1"), Some([0x33, 0xd9, 0xf1]));
        assert_eq!(parse_colour("33d9f1"), None);
        assert_eq!(parse_colour("#33d9f"), None);
        assert_eq!(parse_colour("#gggggg"), None);

        let config = Config {
            colour: "#ff8000".to_string(),
            ..Config::default()
        };
        let rgb = config.colour_rgb();
        assert!((rgb[0] - 1.0).abs() < 1e-5);
        assert!((rgb[1] - 0.219).abs() < 0.01);
        assert_eq!(rgb[2], 0.0);
    }
}

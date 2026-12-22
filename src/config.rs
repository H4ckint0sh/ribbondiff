//! `config.toml`: every key is optional, command-line flags win over it.
use anyhow::{Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Written by `--generate-config`; the tests check that it matches `Config::default()`.
pub const DEFAULT_TOML: &str = include_str!("../examples/config.toml");

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffMode {
    Unified,
    SideBySide,
}

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

/// How ribbons are drawn.
#[derive(Debug, Clone, Copy, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Connector {
    /// Images when the terminal supports them, else block characters
    Auto,
    /// Always images (Kitty graphics protocol)
    Kitty,
    /// Always block characters
    Cells,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colorspace {
    Auto,
    Srgb,
    DisplayP3,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ribbon {
    pub renderer: Connector,
    /// Curve width in line heights.
    pub divider_width: f64,
    pub max_divider_width: f64,
    /// Insertion line thickness and its gap to the row boundary, in line heights.
    pub line_thickness: f64,
    pub line_offset: f64,
    pub image_colorspace: Colorspace,
    /// Cell size in pixels; measured when unset.
    pub cell_px: Option<(usize, usize)>,
}

impl Default for Ribbon {
    fn default() -> Self {
        Ribbon {
            renderer: Connector::Auto,
            divider_width: 1.45,
            max_divider_width: 4.0,
            line_thickness: 1.0 / 18.0,
            line_offset: 1.0 / 18.0,
            image_colorspace: Colorspace::Auto,
            cell_px: None,
        }
    }
}

/// `#rrggbb`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub u8, pub u8, pub u8);

impl TryFrom<String> for Rgb {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let v = s.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
        let v = v.ok_or_else(|| format!("{s:?} is not a #rrggbb colour"))?;
        Ok(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

impl From<Rgb> for String {
    fn from(c: Rgb) -> String {
        format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
    }
}

/// Overrides for the colours derived from the syntax theme.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub background: Option<Rgb>,
    pub foreground: Option<Rgb>,
    pub line_number: Option<Rgb>,
    pub separator: Option<Rgb>,
    pub header: Option<Rgb>,
    pub add: Option<Rgb>,
    pub delete: Option<Rgb>,
    pub change: Option<Rgb>,
    pub change_emphasis: Option<Rgb>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Language {
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub theme: String,
    pub themes_dir: Option<PathBuf>,
    pub mode: DiffMode,
    pub no_pager: bool,
    pub line_numbers: bool,
    pub word_diff: bool,
    pub ignore_whitespace: bool,
    pub context: usize,
    pub max_width: usize,
    pub color: ColorMode,
    pub file_header: bool,
    pub scroll_lock: bool,
    pub ribbon: Ribbon,
    pub colors: Colors,
    pub languages: BTreeMap<String, Language>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: "Nord".into(),
            themes_dir: None,
            mode: DiffMode::SideBySide,
            no_pager: false,
            line_numbers: true,
            word_diff: true,
            ignore_whitespace: false,
            context: 3,
            max_width: 0,
            color: ColorMode::Auto,
            file_header: true,
            scroll_lock: true,
            ribbon: Ribbon::default(),
            colors: Colors::default(),
            languages: BTreeMap::new(),
        }
    }
}

impl Config {
    /// `$RIBBONDIFF_CONFIG_DIR`, else `$XDG_CONFIG_HOME/ribbondiff`, else `~/.config/ribbondiff`.
    pub fn path() -> PathBuf {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = var("RIBBONDIFF_CONFIG_DIR")
            .or_else(|| var("XDG_CONFIG_HOME").map(|d| d.join("ribbondiff")))
            .unwrap_or_else(|| var("HOME").unwrap_or_default().join(".config/ribbondiff"));
        dir.join("config.toml")
    }

    pub fn load() -> Result<Config> {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).with_context(|| format!("in {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Write the default file; refuses to replace an existing one.
    pub fn generate() -> Result<PathBuf> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().context("no config directory")?)?;
        let mut f = std::fs::File::create_new(&path).with_context(|| format!("creating {}", path.display()))?;
        std::io::Write::write_all(&mut f, DEFAULT_TOML.as_bytes())?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_file_is_the_default_config() {
        assert_eq!(toml::from_str::<Config>(DEFAULT_TOML).unwrap(), Config::default());
    }

    #[test]
    fn colours_parse_and_bad_ones_are_rejected() {
        let c: Config = toml::from_str("[colors]\nadd = \"#0102ff\"").unwrap();
        assert_eq!(c.colors.add, Some(Rgb(1, 2, 255)));
        assert!(toml::from_str::<Config>("[colors]\nadd = \"green\"").is_err());
        assert!(toml::from_str::<Config>("thme = \"Nord\"").is_err());
    }
}

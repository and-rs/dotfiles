use std::{env, fs, path::Path, time::Duration};

use amane::{Color, Service, Text};
use serde::{Deserialize, Deserializer, de::Error};

use crate::design;

const fn default_transition_duration_ms() -> u64 {
    design::transition::DEFAULT_DURATION_MS
}

const fn default_transition_opacity() -> f32 {
    0.3
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    #[serde(deserialize_with = "color")]
    pub bg: Color,
    #[serde(deserialize_with = "color")]
    pub fg: Color,
    #[serde(deserialize_with = "color")]
    pub accent: Color,
    #[serde(deserialize_with = "color")]
    pub success: Color,
    #[serde(deserialize_with = "color")]
    pub destructive: Color,
    #[serde(deserialize_with = "color")]
    pub surface1: Color,
    #[serde(deserialize_with = "color")]
    pub surface2: Color,
    #[serde(deserialize_with = "color")]
    pub surface3: Color,
    #[serde(deserialize_with = "color")]
    pub surface4: Color,
    pub font: String,
    pub radius: Radius,
    #[serde(default)]
    pub transition_effect: TransitionEffect,
    #[serde(default = "default_transition_duration_ms")]
    transition_duration_ms: u64,
    #[serde(default = "default_transition_opacity")]
    pub transition_opacity: f32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TransitionEffect {
    #[serde(alias = "white_noise", alias = "interleaved_gradient", alias = "bayer")]
    Grain = 0,
    SoftValue = 3,
    #[default]
    Underwater = 4,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Radius {
    pub small: f32,
    pub normal: f32,
    pub large: f32,
}

pub fn faded(color: Color, alpha: u8) -> Color {
    let alpha = (u16::from(color.alpha()) * u16::from(alpha) / 255) as u8;
    Color::rgba(color.red(), color.green(), color.blue(), alpha)
}

impl Theme {
    pub fn text(&self, value: impl Into<String>) -> Text {
        Text::new(value)
            .font(&self.font)
            .size(design::typography::BODY_SIZE)
            .color(self.fg)
    }

    pub fn body_text(&self, value: impl Into<String>) -> Text {
        self.text(value).weight(design::typography::BODY_WEIGHT)
    }

    pub fn transition_duration(&self) -> Duration {
        let base = Duration::from_millis(self.transition_duration_ms);
        match self.transition_effect {
            TransitionEffect::Underwater => {
                base * design::transition::UNDERWATER_DURATION_MULTIPLIER
            }
            _ => base,
        }
    }

    fn parse(json: &str) -> Result<Self, String> {
        let theme: Self = serde_json::from_str(json).map_err(|error| error.to_string())?;
        if theme.font.trim().is_empty() {
            return Err("font must not be empty".into());
        }
        if [theme.radius.small, theme.radius.normal, theme.radius.large]
            .iter()
            .any(|radius| !radius.is_finite() || *radius < 0.0)
        {
            return Err("radii must be finite and nonnegative".into());
        }
        if !(0.0..=1.0).contains(&theme.transition_opacity) {
            return Err("transition_opacity must be between 0.0 and 1.0".into());
        }
        Ok(theme)
    }

    fn load(path: &Path) -> Result<Self, String> {
        let json = fs::read_to_string(path).map_err(|error| error.to_string())?;
        Self::parse(&json)
    }
}

fn color<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
    let value = String::deserialize(deserializer)?;
    let digits = value.strip_prefix('#').unwrap_or("");
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(D::Error::custom("expected #RRGGBB or #RRGGBBAA"));
    }
    Ok(Color::from(value.as_str()))
}

pub struct ThemeState {
    path: String,
    pub theme: Theme,
}

impl ThemeState {
    fn reload() {
        let path = Self::read().path.clone();
        // File IO and parsing happen without holding the UI's state lock.
        match Theme::load(Path::new(&path)) {
            Ok(theme) => {
                let changed = Self::read().theme != theme;
                if changed {
                    Self::write().theme = theme;
                    eprintln!("theme reloaded: {path}");
                }
            }
            Err(error) => eprintln!("keeping previous theme: {path}: {error}"),
        }
    }
}

impl Service for ThemeState {
    fn new() -> Self {
        let path = env::var_os("AMANE_THEME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                let config = env::var_os("XDG_CONFIG_HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| {
                        std::path::PathBuf::from(env::var_os("HOME").expect("HOME is not set"))
                            .join(".config")
                    });
                config.join("amane/theme.json")
            });
        let theme = Theme::load(&path)
            .unwrap_or_else(|error| panic!("failed to load theme {}: {error}", path.display()));
        Self {
            path: path
                .into_os_string()
                .into_string()
                .expect("theme path must be UTF-8"),
            theme,
        }
    }

    fn listen() {
        let path = Self::read().path.clone();
        // Amane watches the parent directory, so atomic editor saves work too.
        let changes = amane::watch_file(&path);
        // Close the gap between the initial read and installing the watch.
        Self::reload();
        for () in changes {
            Self::reload();
        }
    }
}

#[cfg(test)]
pub(crate) fn test_theme() -> Theme {
    Theme {
        bg: Color::BLACK,
        fg: Color::WHITE,
        accent: Color::BLUE,
        success: Color::GREEN,
        destructive: Color::RED,
        surface1: Color::rgb(25, 25, 25),
        surface2: Color::rgb(50, 50, 50),
        surface3: Color::rgb(90, 90, 90),
        surface4: Color::rgb(180, 180, 180),
        font: "sans-serif".into(),
        transition_effect: TransitionEffect::default(),
        transition_duration_ms: default_transition_duration_ms(),
        transition_opacity: default_transition_opacity(),
        radius: Radius {
            small: 2.0,
            normal: 6.0,
            large: 10.0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r##"{
        "bg":"#101820","fg":"#ffffff","accent":"#80c0ff",
        "success":"#00ff00","destructive":"#ff0000",
        "surface1":"#182028","surface2":"#202830","surface3":"#303840","surface4":"#404850",
        "font":"Inter","radius":{"small":0,"normal":0,"large":0}
    }"##;

    #[test]
    fn parses_colors_and_typography() {
        let theme = Theme::parse(VALID).unwrap();
        assert_eq!(theme.bg, Color::rgb(16, 24, 32));
        assert_eq!(theme.fg, Color::WHITE);
        assert_eq!(theme.font, "Inter");
        assert_eq!(theme.surface1, Color::rgb(24, 32, 40));
        assert_eq!(theme.surface2, Color::rgb(32, 40, 48));
        assert_eq!(theme.surface3, Color::rgb(48, 56, 64));
        assert_eq!(theme.surface4, Color::rgb(64, 72, 80));
        assert_eq!(theme.success, Color::rgb(0, 255, 0));
        assert_eq!(theme.destructive, Color::rgb(255, 0, 0));
        assert_eq!(theme.radius.small, 0.0);
        assert_eq!(theme.radius.normal, 0.0);
        assert_eq!(theme.radius.large, 0.0);
        let rounded = VALID.replace("\"normal\":0,\"large\":0", "\"normal\":8,\"large\":16");
        let rounded = Theme::parse(&rounded).unwrap();
        assert_eq!(rounded.radius.normal, 8.0);
        assert_eq!(rounded.radius.large, 16.0);
        let transparent = VALID.replace("#101820", "#10182080");
        assert_eq!(Theme::parse(&transparent).unwrap().bg.alpha(), 128);
    }

    #[test]
    fn transition_effect_defaults_to_underwater_and_accepts_only_supported_names() {
        assert_eq!(
            Theme::parse(VALID).unwrap().transition_effect,
            TransitionEffect::Underwater
        );
        let with_effect = |effect| format!("{{\"transition_effect\":\"{effect}\",{}", &VALID[1..]);
        for (name, effect) in [
            ("underwater", TransitionEffect::Underwater),
            ("grain", TransitionEffect::Grain),
            ("white_noise", TransitionEffect::Grain),
            ("interleaved_gradient", TransitionEffect::Grain),
            ("bayer", TransitionEffect::Grain),
            ("soft_value", TransitionEffect::SoftValue),
        ] {
            assert_eq!(
                Theme::parse(&with_effect(name)).unwrap().transition_effect,
                effect
            );
        }
        assert!(Theme::parse(&with_effect("blue_noise")).is_err());
        assert!(Theme::parse(&with_effect("worley")).is_err());
    }

    #[test]
    fn transition_settings_default_and_accept_zero() {
        let theme = Theme::parse(VALID).unwrap();
        assert_eq!(theme.transition_duration(), Duration::from_millis(450));
        assert_eq!(theme.transition_opacity, 0.3);

        let zero = format!(
            "{{\"transition_duration_ms\":0,\"transition_opacity\":0.0,{}",
            &VALID[1..]
        );
        let theme = Theme::parse(&zero).unwrap();
        assert_eq!(theme.transition_duration(), Duration::ZERO);
        assert_eq!(theme.transition_opacity, 0.0);
    }

    #[test]
    fn underwater_triples_the_configured_base_duration() {
        for (effect, expected_ms) in [("underwater", 600), ("soft_value", 200)] {
            let json = format!(
                "{{\"transition_effect\":\"{effect}\",\"transition_duration_ms\":200,{}",
                &VALID[1..]
            );
            let theme = Theme::parse(&json).unwrap();
            assert_eq!(
                theme.transition_duration(),
                Duration::from_millis(expected_ms)
            );
        }
    }

    #[test]
    fn rejects_invalid_edits() {
        for json in [
            VALID.replace("#101820", "oops"),
            VALID.replace("#101820", "#１２３"),
            VALID.replace("\"Inter\"", "\" \""),
            VALID.replace("\"font\"", "\"font_szie\""),
            VALID.replace("\"font\":", "\"font_size\":14,\"font\":"),
            VALID.replace("\"#182028\"", "\"invalid\""),
            VALID.replace("\"normal\":0", "\"normal\":-1"),
            VALID.replace("\"small\":0", "\"small\":-1"),
            VALID.replace("\"large\":0", "\"large\":1e100"),
            format!("{{\"transition_duration_ms\":-1,{}", &VALID[1..]),
            format!("{{\"transition_duration_ms\":0.5,{}", &VALID[1..]),
            format!("{{\"transition_opacity\":-0.1,{}", &VALID[1..]),
            format!("{{\"transition_opacity\":1.1,{}", &VALID[1..]),
            VALID[..VALID.len() - 1].to_string(),
        ] {
            assert!(Theme::parse(&json).is_err(), "accepted {json}");
        }
    }
}

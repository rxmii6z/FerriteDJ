//! User settings, saved as `settings.json` in the data folder.

use std::path::PathBuf;

use ferrite_core::{CrossfaderCurve, EffectKind, OutputMode};
use serde::{Deserialize, Serialize};

use crate::automix::AutomixSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum KeyNotation {
    #[default]
    Camelot,
    Musical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Output {
    #[default]
    MasterOnly,
    MasterAndHeadphones,
    MonoSplit,
}

impl Output {
    pub fn to_core(self) -> OutputMode {
        match self {
            Output::MasterOnly => OutputMode::MasterOnly,
            Output::MasterAndHeadphones => OutputMode::MasterAndHeadphones,
            Output::MonoSplit => OutputMode::MonoSplit,
        }
    }

    pub fn from_core(mode: OutputMode) -> Self {
        match mode {
            OutputMode::MasterOnly => Output::MasterOnly,
            OutputMode::MasterAndHeadphones => Output::MasterAndHeadphones,
            OutputMode::MonoSplit => Output::MonoSplit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Curve {
    #[default]
    Smooth,
    Full,
    Cut,
}

impl Curve {
    pub const ALL: [Curve; 3] = [Curve::Smooth, Curve::Full, Curve::Cut];

    pub fn to_core(self) -> CrossfaderCurve {
        match self {
            Curve::Smooth => CrossfaderCurve::Smooth,
            Curve::Full => CrossfaderCurve::Full,
            Curve::Cut => CrossfaderCurve::Cut,
        }
    }
}

/// Effect names as stored in the settings file.
pub fn effect_from_name(name: &str) -> Option<EffectKind> {
    EffectKind::ALL.into_iter().find(|k| k.name() == name)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // ---- audio
    pub audio_device: Option<String>,
    pub output: Output,
    pub buffer_frames: Option<u32>,
    // ---- decks
    pub keylock_default: bool,
    pub quantize: bool,
    pub vinyl_mode: bool,
    pub slip_default: bool,
    pub brake_secs: f32,
    pub pitch_range: f32,
    pub key_notation: KeyNotation,
    /// Seconds remaining shown instead of elapsed.
    pub show_remaining: bool,
    // ---- mixer
    pub auto_gain: bool,
    pub crossfader_curve: Curve,
    pub hamster: bool,
    /// Effect on the filter knobs (`None` = plain filter).
    pub color_fx: Option<String>,
    // ---- library
    /// Seconds on air before a track counts as played.
    pub history_secs: f64,
    pub favorite_folders: Vec<PathBuf>,
    pub record_dir: Option<PathBuf>,
    /// Custom sampler pads (path per pad, `None` = built-in sound).
    pub sampler_pads: Vec<Option<PathBuf>>,
    // ---- automix
    pub automix: AutomixSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            audio_device: None,
            output: Output::MasterOnly,
            buffer_frames: None,
            keylock_default: false,
            quantize: false,
            vinyl_mode: true,
            slip_default: false,
            brake_secs: ferrite_core::deck::DEFAULT_BRAKE_SECS,
            pitch_range: ferrite_core::DEFAULT_PITCH_RANGE,
            key_notation: KeyNotation::Camelot,
            show_remaining: false,
            auto_gain: true,
            crossfader_curve: Curve::Smooth,
            hamster: false,
            color_fx: None,
            history_secs: 45.0,
            favorite_folders: Vec::new(),
            record_dir: None,
            sampler_pads: Vec::new(),
            automix: AutomixSettings::default(),
        }
    }
}

impl Settings {
    fn file() -> Option<PathBuf> {
        ferrite_library::store::data_dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Self {
        Self::file()
            .map(|f| ferrite_library::store::load_json(&f))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(file) = Self::file()
            && let Err(err) = ferrite_library::store::save_json(&file, self)
        {
            log::warn!("could not save settings: {err}");
        }
    }

    pub fn record_dir(&self) -> PathBuf {
        self.record_dir
            .clone()
            .or_else(ferrite_library::store::default_record_dir)
            .unwrap_or_else(std::env::temp_dir)
    }

    pub fn color_effect(&self) -> Option<EffectKind> {
        self.color_fx.as_deref().and_then(effect_from_name)
    }
}

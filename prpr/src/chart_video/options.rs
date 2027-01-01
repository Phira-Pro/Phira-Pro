//! Export-only configuration. These values never modify gameplay preferences.
use crate::config::{Config, HealthBarColor};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoOptions {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub start: f64,
    pub end: Option<f64>,
    pub hitsound: bool,
    pub show_hud: bool,
    pub sample_count: u32,
    #[serde(skip)]
    pub ffmpeg_path: Option<PathBuf>,
    /// Resolved by the caller. None selects the built-in resource pack.
    pub res_pack_path: Option<String>,
    #[serde(skip)]
    pub pass_rate_path: Option<PathBuf>,
    pub visuals: VisualOptions,
    pub presentation: PresentationOptions,
}

impl Default for VideoOptions {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            start: 0.,
            end: None,
            hitsound: true,
            show_hud: false,
            sample_count: 4,
            ffmpeg_path: None,
            res_pack_path: None,
            pass_rate_path: None,
            visuals: VisualOptions::default(),
            presentation: PresentationOptions::default(),
        }
    }
}

/// Export-only appearance. Missing fields preserve the previous export defaults.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualOptions {
    /// None preserves the legacy rule: the timing bar follows the main HUD.
    pub offset_indicator: Option<bool>,
    pub ap_fc_indicator: bool,
    pub double_hint: bool,
    pub particle: bool,
    pub show_acc: bool,
    pub show_judgement_details: bool,
    pub show_perfect_combo: bool,
    pub show_early_late: bool,
    pub show_pass_rate: bool,
    pub life_color: HealthBarColor,
}

impl Default for VisualOptions {
    fn default() -> Self {
        Self {
            offset_indicator: None,
            ap_fc_indicator: true,
            double_hint: true,
            particle: true,
            show_acc: false,
            show_judgement_details: false,
            show_perfect_combo: false,
            show_early_late: false,
            show_pass_rate: false,
            life_color: HealthBarColor::default(),
        }
    }
}

impl VisualOptions {
    pub fn offset_visible(&self, show_hud: bool) -> bool {
        self.offset_indicator.unwrap_or(show_hud)
    }

    pub(super) fn apply(&self, config: &mut Config, show_hud: bool) {
        config.offset_indicator = self.offset_visible(show_hud);
        config.ap_fc_indicator = self.ap_fc_indicator;
        config.double_hint = self.double_hint;
        config.particle = self.particle;
        config.show_acc = self.show_acc;
        config.show_judgement_details = self.show_judgement_details;
        config.show_perfect_combo = self.show_perfect_combo;
    }
}

impl VideoOptions {
    pub const MIN_DIMENSION: u32 = 16;
    pub const MAX_DIMENSION: u32 = 8192;

    pub fn validate_dimensions(width: u32, height: u32) -> Result<()> {
        let range = Self::MIN_DIMENSION..=Self::MAX_DIMENSION;
        ensure!(
            range.contains(&width) && range.contains(&height),
            "Width and height must be between {} and {} pixels",
            Self::MIN_DIMENSION,
            Self::MAX_DIMENSION
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        ensure!((1..=240).contains(&self.fps), "Frame rate must be between 1 and 240");
        Self::validate_dimensions(self.width, self.height)?;
        ensure!(self.start.is_finite() && self.start >= 0., "Invalid start time");
        ensure!(self.end.is_none_or(|end| end.is_finite() && end > self.start), "End time must be later than start time");
        self.presentation.validate()
    }
    pub fn frame_count(&self, duration: f64) -> u64 {
        (duration.max(0.) * self.fps as f64).round() as u64
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationStyle {
    #[default]
    Phira,
    Phigros,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioOptions {
    pub music_volume: f32,
    pub hitsound_volume: f32,
    pub ending_volume: f32,
    pub ending_delay_seconds: f64,
    pub fade_seconds: f64,
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            music_volume: 1.,
            hitsound_volume: 0.7,
            ending_volume: 0.8,
            ending_delay_seconds: 1.085,
            fade_seconds: 0.15,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayMetadata {
    /// Empty fields inherit the chart's metadata.
    pub title: String,
    pub composer: String,
    pub charter: String,
    pub illustrator: String,
    pub difficulty: String,
    pub level: String,
    pub superscript: String,
    pub subscript: String,
    pub tip: String,
    pub loading_text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultDisplay {
    pub player_name: String,
    pub avatar: Option<PathBuf>,
    pub rks: Option<f32>,
    pub challenge: String,
    /// 0 neutral, 1 green, 2 blue, 3 red, 4 gold, 5 rainbow.
    pub challenge_color: usize,
    pub score_increase: String,
    pub collected_title: String,
    pub collected_text: String,
    /// Display overrides only; no score records or uploads are created.
    pub custom: bool,
    pub score: u32,
    pub accuracy: f64,
    pub max_combo: u32,
    pub counts: [u32; 4],
}

impl Default for ResultDisplay {
    fn default() -> Self {
        Self {
            player_name: "Player".into(),
            avatar: None,
            rks: None,
            challenge: String::new(),
            challenge_color: 4,
            score_increase: String::new(),
            collected_title: "Obtained".into(),
            collected_text: String::new(),
            custom: false,
            score: 1_000_000,
            accuracy: 100.,
            max_combo: 0,
            counts: [0; 4],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PresentationOptions {
    pub style: PresentationStyle,
    pub font: Option<PathBuf>,
    pub opening: bool,
    pub playing: bool,
    pub ending: bool,
    pub opening_seconds: f64,
    pub enter_seconds: f64,
    pub exit_seconds: f64,
    pub ending_seconds: f64,
    pub metadata: DisplayMetadata,
    pub result: ResultDisplay,
    pub audio: AudioOptions,
    /// Namespaced settings retained for future native or script adapters.
    pub effects: Vec<EffectSpec>,
}

impl Default for PresentationOptions {
    fn default() -> Self {
        Self {
            style: PresentationStyle::Phira,
            font: None,
            opening: false,
            playing: true,
            ending: false,
            opening_seconds: 5.8,
            enter_seconds: 0.,
            exit_seconds: 0.,
            ending_seconds: 6.,
            metadata: DisplayMetadata::default(),
            result: ResultDisplay::default(),
            audio: AudioOptions::default(),
            effects: vec![],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectSpec {
    pub id: String,
    pub version: u32,
    pub enabled: bool,
    pub settings: serde_json::Value,
}

impl PresentationOptions {
    pub fn phigros() -> Self {
        Self {
            style: PresentationStyle::Phigros,
            opening: true,
            ending: true,
            enter_seconds: 0.,
            exit_seconds: 0.,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.opening || self.playing || self.ending, "Choose at least one presentation stage");
        for (name, value, minimum, maximum) in [
            ("Opening", self.opening_seconds, 1., 60.),
            ("Intro", self.enter_seconds, 0., 5.),
            ("Outro", self.exit_seconds, 0., 5.),
            ("Ending", self.ending_seconds, 2., 120.),
        ] {
            ensure!(value.is_finite() && (minimum..=maximum).contains(&value), "{name} length is out of range");
        }
        for gain in [self.audio.music_volume, self.audio.hitsound_volume, self.audio.ending_volume] {
            ensure!(gain.is_finite() && (0. ..=2.).contains(&gain), "Volume must be between 0 and 2");
        }
        ensure!(self.audio.fade_seconds.is_finite() && (0. ..=5.).contains(&self.audio.fade_seconds), "Invalid audio fade length");
        ensure!(
            self.audio.ending_delay_seconds.is_finite() && (0. ..=10.).contains(&self.audio.ending_delay_seconds),
            "Ending music delay must be between 0 and 10 s"
        );
        ensure!(self.result.accuracy.is_finite() && (0. ..=100.).contains(&self.result.accuracy), "Accuracy must be between 0 and 100");
        ensure!(self.result.score <= 1_000_000, "Displayed score can't exceed 1000000");
        ensure!(self.result.rks.is_none_or(|v| v.is_finite() && (0. ..=100.).contains(&v)), "Invalid RKS display value");
        ensure!(self.result.challenge_color <= 5, "Invalid course colour");
        for text in [
            &self.metadata.title,
            &self.metadata.composer,
            &self.metadata.charter,
            &self.metadata.illustrator,
            &self.metadata.difficulty,
            &self.metadata.level,
            &self.metadata.superscript,
            &self.metadata.subscript,
            &self.metadata.tip,
            &self.metadata.loading_text,
            &self.result.player_name,
            &self.result.challenge,
            &self.result.score_increase,
            &self.result.collected_title,
            &self.result.collected_text,
        ] {
            ensure!(text.chars().count() <= 256, "Display text can't exceed 256 characters");
        }
        Ok(())
    }
}

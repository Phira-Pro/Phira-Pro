//! A single catalog drives category pages, editing and the complete parameter overview.
use super::{Prefs, FPS_CHOICES};
use anyhow::{bail, Result};
use prpr::chart_video::{PresentationOptions, PresentationStyle};
use prpr::config::HealthBarColor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Output,
    Visuals,
    Flow,
    Opening,
    Ending,
    Audio,
    Overview,
}
pub const CATEGORIES: [Category; 7] = [
    Category::Output,
    Category::Visuals,
    Category::Flow,
    Category::Opening,
    Category::Ending,
    Category::Audio,
    Category::Overview,
];
impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::Output => "Output",
            Self::Visuals => "Visuals",
            Self::Flow => "Flow",
            Self::Opening => "Opening",
            Self::Ending => "Ending",
            Self::Audio => "Audio",
            Self::Overview => "Overview",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toggle,
    Choice,
    Text,
    Number,
    Folder,
    Avatar,
    ResetAvatar,
    Font,
    ResourcePack,
}

macro_rules! fields {
    ($($field:ident => ($category:ident, $kind:ident, $name:literal, $help:literal)),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum Field { $($field),* }
        pub const FIELDS: &[Field] = &[$(Field::$field),*];
        impl Field {
            pub fn info(self) -> (Category, Kind, &'static str, &'static str) {
                match self { $(Self::$field => (Category::$category, Kind::$kind, $name, $help)),* }
            }
        }
    };
}
fields! {
    Resolution => (Output, Choice, "Resolution", "Choose a preset or enter width and height"),
    Fps => (Output, Choice, "Frame rate", "Frame-by-frame offline rendering, independent of the screen refresh rate"),
    Directory => (Output, Folder, "Output folder", "Videos are named after the chart title and difficulty"),
    ResourcePack => (Output, ResourcePack, "Resource pack", "Follows your gameplay settings by default; pick one for the video without changing gameplay"),
    OffsetIndicator => (Visuals, Choice, "Offset indicator", "Follows the main gameplay HUD by default; can be toggled separately, autoplay offset is zero"),
    ApFcIndicator => (Visuals, Toggle, "Judgement line AP/FC indicator", "Coloured by AP or FC status; also applies to autoplay"),
    DoubleHint => (Visuals, Toggle, "Double-note highlight", "Uses the selected resource pack's double-note style"),
    Particle => (Visuals, Toggle, "Hit effects", "Uses the selected resource pack's hit effects"),
    AccuracyDisplay => (Visuals, Toggle, "Show accuracy", "Can be shown even when the main gameplay HUD is off"),
    JudgementDetails => (Visuals, Toggle, "Judgement counts", "Shows the count of each judgement; can be shown even when the main HUD is off"),
    PerfectCombo => (Visuals, Toggle, "Perfect combo", "Replaces the combo counter with Perfect combo; requires the gameplay HUD"),
    EarlyLate => (Visuals, Toggle, "Early/Late stats", "Shows actual early/late counts; can be shown even when the main HUD is off"),
    PassRate => (Visuals, Toggle, "Show segment pass rates", "Shows this chart's local FC and AP pass rates when a .ppr replay is selected"),
    LifeColor => (Visuals, Choice, "Health bar color", "Only applies to replays recorded with the health bar enabled"),
    Preset => (Flow, Choice, "Visual preset", "Switch flow presets while keeping the text you have entered"),
    Font => (Flow, Font, "Presentation font", "Choose a TTF or OTF; used only for the opening and ending"),
    ResetFont => (Flow, Choice, "Default presentation font", "Restore the built-in presentation font"),
    Opening => (Flow, Toggle, "Export opening", "Loading screen and song info"),
    Playing => (Flow, Toggle, "Export chart", "Includes chart music and autoplay"),
    Ending => (Flow, Toggle, "Export ending", "Standalone display; does not write an actual score"),
    Hud => (Flow, Toggle, "Show gameplay HUD", "Score, combo, title, and any chart-bound UI"),
    OpeningDuration => (Flow, Number, "Opening length", "1 to 60 s, including loading and transitions"),
    EnterDuration => (Flow, Number, "Gameplay intro", "0 to 5 s; 0 starts immediately"),
    ExitDuration => (Flow, Number, "Gameplay outro", "0 to 5 s; 0 ends immediately"),
    EndingDuration => (Flow, Number, "Ending length", "2 to 120 s, including the finish and intro"),
    Title => (Opening, Text, "Title", "Leave empty to use the chart; shared by loading and ending"),
    Composer => (Opening, Text, "Composer", "Leave empty to use the chart"),
    Charter => (Opening, Text, "Charter", "Leave empty to use the chart"),
    Illustrator => (Opening, Text, "Illustrator", "Leave empty to use the chart"),
    Difficulty => (Opening, Text, "Difficulty text", "e.g. IN Lv.15; leave empty to use the chart"),
    Level => (Opening, Text, "Level number", "Level shown in the loading screen difficulty block"),
    Superscript => (Opening, Text, "Level superscript", "Optional extra difficulty text"),
    Subscript => (Opening, Text, "Level subscript", "Optional extra difficulty text"),
    Tip => (Opening, Text, "Tip text", "Leave empty to use the chart tip or gameplay loading entry"),
    Loading => (Opening, Text, "Loading text", "Leave empty to show Loading..."),
    Player => (Ending, Text, "Player name", "Only used in the exported video"),
    Avatar => (Ending, Avatar, "Player avatar", "Choose a local image for the ending"),
    ResetAvatar => (Ending, ResetAvatar, "Default avatar", "Restore the built-in avatar"),
    Rks => (Ending, Number, "RKS", "Leave empty to hide; only used in the video"),
    Challenge => (Ending, Text, "Course badge text", "Leave empty to hide"),
    ChallengeColor => (Ending, Choice, "Course badge colour", "Neutral, green, blue, red, gold, rainbow"),
    ScoreIncrease => (Ending, Text, "Score increase text", "Optional, e.g. +0000123"),
    CollectedTitle => (Ending, Text, "Reward title", "The whole panel is hidden when the reward text is empty"),
    CollectedText => (Ending, Text, "Reward", "Optional info to show on the ending"),
    ResultSource => (Ending, Choice, "Stats source", "Auto stats, or set the values shown in the video"),
    Score => (Ending, Number, "Displayed score", "Applies with custom display; max 1000000"),
    Accuracy => (Ending, Number, "Displayed accuracy", "Applies with custom display; 0 to 100%"),
    Combo => (Ending, Number, "Displayed max combo", "Applies with custom display"),
    Perfect => (Ending, Number, "Perfect count", "Applies with custom display"),
    Good => (Ending, Number, "Good count", "Applies with custom display"),
    Bad => (Ending, Number, "Bad count", "Applies with custom display"),
    Miss => (Ending, Number, "Miss count", "Applies with custom display"),
    Hitsound => (Audio, Toggle, "Mix in hitsounds", "Uses the chart's custom hitsounds"),
    MusicVolume => (Audio, Number, "Music volume", "0 to 2; 1 is the original volume"),
    HitsoundVolume => (Audio, Number, "Hitsound volume", "0 to 2, independent of music volume"),
    EndingVolume => (Audio, Number, "Ending volume", "0 to 2; uses the selected resource pack's ending music"),
    EndingDelay => (Audio, Number, "Ending music delay", "0 to 10 s, relative to the ending start"),
    Fade => (Audio, Number, "Audio fade", "0 to 5 s, for music clips and ending music"),
}

pub fn value(p: &Prefs, field: Field) -> String {
    let presentation = &p.presentation;
    let m = &presentation.metadata;
    let r = &presentation.result;
    let a = &presentation.audio;
    fn flag(value: bool) -> String {
        if value { "On" } else { "Off" }.into()
    }
    fn text(value: &str) -> String {
        if value.is_empty() {
            "Follow default".into()
        } else {
            value.replace('\n', " ")
        }
    }
    match field {
        Field::ResourcePack => match &p.resource_pack {
            super::resource_pack::Selection::FollowGame => "Follow gameplay settings".into(),
            super::resource_pack::Selection::Builtin => "Built-in default (Phira)".into(),
            super::resource_pack::Selection::Imported(_) => "Imported resource pack".into(),
        },
        Field::OffsetIndicator => match p.visuals.offset_indicator {
            None => "Follow main gameplay HUD",
            Some(true) => "On",
            Some(false) => "Off",
        }
        .into(),
        Field::ApFcIndicator => flag(p.visuals.ap_fc_indicator),
        Field::DoubleHint => flag(p.visuals.double_hint),
        Field::Particle => flag(p.visuals.particle),
        Field::AccuracyDisplay => flag(p.visuals.show_acc),
        Field::JudgementDetails => flag(p.visuals.show_judgement_details),
        Field::PerfectCombo => flag(p.visuals.show_perfect_combo),
        Field::EarlyLate => flag(p.visuals.show_early_late),
        Field::PassRate => flag(p.visuals.show_pass_rate),
        Field::LifeColor => match p.visuals.life_color {
            HealthBarColor::White => "White",
            HealthBarColor::Green => "Green",
            HealthBarColor::Blue => "Blue",
            HealthBarColor::Red => "Red",
            HealthBarColor::Golden => "Gold",
            HealthBarColor::Rainbow => "Rainbow",
        }
        .into(),
        Field::Font => if presentation.font.is_some() {
            "Font selected"
        } else {
            "Built-in font"
        }
        .into(),
        Field::ResetFont => "Restore default".into(),
        Field::Resolution => p.resolution_text(),
        Field::Fps => format!("{} FPS", FPS_CHOICES[p.fps.min(FPS_CHOICES.len() - 1)]),
        Field::Directory => {
            if p.out_dir.is_empty() {
                "data/render".into()
            } else {
                p.out_dir.clone()
            }
        }
        Field::Preset => if presentation.style == PresentationStyle::Phigros {
            "Phigros full presentation"
        } else if p.hud {
            "Phira gameplay HUD"
        } else {
            "Chart only"
        }
        .into(),
        Field::Opening => flag(presentation.opening),
        Field::Playing => flag(presentation.playing),
        Field::Ending => flag(presentation.ending),
        Field::Hud => flag(p.hud),
        Field::OpeningDuration => format!("{} s", presentation.opening_seconds),
        Field::EnterDuration => format!("{} s", presentation.enter_seconds),
        Field::ExitDuration => format!("{} s", presentation.exit_seconds),
        Field::EndingDuration => format!("{} s", presentation.ending_seconds),
        Field::Title => text(&m.title),
        Field::Composer => text(&m.composer),
        Field::Charter => text(&m.charter),
        Field::Illustrator => text(&m.illustrator),
        Field::Difficulty => text(&m.difficulty),
        Field::Level => text(&m.level),
        Field::Superscript => text(&m.superscript),
        Field::Subscript => text(&m.subscript),
        Field::Tip => text(&m.tip),
        Field::Loading => text(&m.loading_text),
        Field::Player => text(&r.player_name),
        Field::Avatar => if r.avatar.is_some() { "Image selected" } else { "Built-in avatar" }.into(),
        Field::ResetAvatar => "Restore default".into(),
        Field::Rks => r.rks.map(|v| format!("{v:.2}")).unwrap_or_else(|| "Hidden".into()),
        Field::Challenge => text(&r.challenge),
        Field::ChallengeColor => ["Neutral", "Green", "Blue", "Red", "Gold", "Rainbow"][r.challenge_color.min(5)].into(),
        Field::ScoreIncrease => text(&r.score_increase),
        Field::CollectedTitle => text(&r.collected_title),
        Field::CollectedText => text(&r.collected_text),
        Field::ResultSource => if r.custom { "Custom display" } else { "Auto stats" }.into(),
        Field::Score => r.score.to_string(),
        Field::Accuracy => format!("{:.2}%", r.accuracy),
        Field::Combo => r.max_combo.to_string(),
        Field::Perfect => r.counts[0].to_string(),
        Field::Good => r.counts[1].to_string(),
        Field::Bad => r.counts[2].to_string(),
        Field::Miss => r.counts[3].to_string(),
        Field::Hitsound => flag(p.hitsound),
        Field::MusicVolume => format!("{:.2}", a.music_volume),
        Field::HitsoundVolume => format!("{:.2}", a.hitsound_volume),
        Field::EndingVolume => format!("{:.2}", a.ending_volume),
        Field::EndingDelay => format!("{} s", a.ending_delay_seconds),
        Field::Fade => format!("{} s", a.fade_seconds),
    }
}

pub fn input_value(p: &Prefs, field: Field) -> String {
    let text = value(p, field);
    match field {
        Field::Rks if p.presentation.result.rks.is_none() => String::new(),
        _ if text == "Follow default" => String::new(),
        _ => text.trim_end_matches(" s").trim_end_matches('%').to_owned(),
    }
}

pub fn enabled(p: &Prefs, field: Field) -> bool {
    match field {
        Field::PerfectCombo => p.hud,
        Field::Score | Field::Accuracy | Field::Combo | Field::Perfect | Field::Good | Field::Bad | Field::Miss => p.presentation.result.custom,
        _ => true,
    }
}

pub fn change(p: &mut Prefs, field: Field, input: Option<&str>) -> Result<()> {
    let old = p.clone();
    let result = change_inner(p, field, input);
    if result.is_err() {
        *p = old;
    }
    result
}

fn change_inner(p: &mut Prefs, field: Field, input: Option<&str>) -> Result<()> {
    let input = input.unwrap_or("").trim();
    let presentation = &mut p.presentation;
    let m = &mut presentation.metadata;
    let r = &mut presentation.result;
    let a = &mut presentation.audio;
    match field {
        Field::OffsetIndicator => {
            p.visuals.offset_indicator = match p.visuals.offset_indicator {
                None => Some(true),
                Some(true) => Some(false),
                Some(false) => None,
            }
        }
        Field::ApFcIndicator => p.visuals.ap_fc_indicator ^= true,
        Field::DoubleHint => p.visuals.double_hint ^= true,
        Field::Particle => p.visuals.particle ^= true,
        Field::AccuracyDisplay => p.visuals.show_acc ^= true,
        Field::JudgementDetails => p.visuals.show_judgement_details ^= true,
        Field::PerfectCombo => p.visuals.show_perfect_combo ^= true,
        Field::EarlyLate => p.visuals.show_early_late ^= true,
        Field::PassRate => p.visuals.show_pass_rate ^= true,
        Field::LifeColor => p.visuals.life_color = p.visuals.life_color.next(),
        Field::Resolution => p.set_custom_resolution(input)?,
        Field::Fps => p.fps = (p.fps + 1) % FPS_CHOICES.len(),
        Field::Preset => {
            let next = if presentation.style == PresentationStyle::Phigros {
                0
            } else if p.hud {
                2
            } else {
                1
            };
            let recommended = if next == 2 {
                PresentationOptions::phigros()
            } else {
                PresentationOptions::default()
            };
            presentation.style = recommended.style;
            presentation.opening = recommended.opening;
            presentation.playing = true;
            presentation.ending = recommended.ending;
            presentation.enter_seconds = recommended.enter_seconds;
            presentation.exit_seconds = recommended.exit_seconds;
            p.hud = next != 0;
        }
        Field::Opening => presentation.opening ^= true,
        Field::Playing => presentation.playing ^= true,
        Field::Ending => presentation.ending ^= true,
        Field::Hud => p.hud ^= true,
        Field::OpeningDuration => presentation.opening_seconds = input.parse()?,
        Field::EnterDuration => presentation.enter_seconds = input.parse()?,
        Field::ExitDuration => presentation.exit_seconds = input.parse()?,
        Field::EndingDuration => presentation.ending_seconds = input.parse()?,
        Field::Title => m.title = input.into(),
        Field::Composer => m.composer = input.into(),
        Field::Charter => m.charter = input.into(),
        Field::Illustrator => m.illustrator = input.into(),
        Field::Difficulty => m.difficulty = input.into(),
        Field::Level => m.level = input.into(),
        Field::Superscript => m.superscript = input.into(),
        Field::Subscript => m.subscript = input.into(),
        Field::Tip => m.tip = input.into(),
        Field::Loading => m.loading_text = input.into(),
        Field::Player => r.player_name = input.into(),
        Field::ResetAvatar => r.avatar = None,
        Field::Rks => r.rks = if input.is_empty() { None } else { Some(input.parse()?) },
        Field::Challenge => r.challenge = input.into(),
        Field::ChallengeColor => r.challenge_color = (r.challenge_color + 1) % 6,
        Field::ScoreIncrease => r.score_increase = input.into(),
        Field::CollectedTitle => r.collected_title = input.into(),
        Field::CollectedText => r.collected_text = input.into(),
        Field::ResultSource => r.custom ^= true,
        Field::Score => r.score = input.parse()?,
        Field::Accuracy => r.accuracy = input.parse()?,
        Field::Combo => r.max_combo = input.parse()?,
        Field::Perfect => r.counts[0] = input.parse()?,
        Field::Good => r.counts[1] = input.parse()?,
        Field::Bad => r.counts[2] = input.parse()?,
        Field::Miss => r.counts[3] = input.parse()?,
        Field::Hitsound => p.hitsound ^= true,
        Field::MusicVolume => a.music_volume = input.parse()?,
        Field::HitsoundVolume => a.hitsound_volume = input.parse()?,
        Field::EndingVolume => a.ending_volume = input.parse()?,
        Field::EndingDelay => a.ending_delay_seconds = input.parse()?,
        Field::Fade => a.fade_seconds = input.parse()?,
        Field::ResetFont => presentation.font = None,
        Field::Directory | Field::Avatar | Field::Font | Field::ResourcePack => bail!("This setting needs a file, folder, or resource pack"),
    }
    p.presentation.validate()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_resolution_preserves_exact_pixels_and_rejects_invalid_values() {
        let mut prefs: Prefs = serde_yaml::from_str("res: 1\naspect: standard").unwrap();
        assert_eq!(prefs.dimensions(), [1440, 1080]);
        let legacy: Prefs = serde_yaml::from_str("res: 1\naspect: custom\ncustom_aspect: [9, 16]").unwrap();
        assert_eq!(legacy.dimensions(), [608, 1080]);

        change(&mut prefs, Field::Resolution, Some("7891x6767")).unwrap();
        assert_eq!(prefs.dimensions(), [7891, 6767]);
        for invalid in ["4:3", "0x800", "8888x720", "800x-", "800.2x600"] {
            assert!(change(&mut prefs, Field::Resolution, Some(invalid)).is_err());
            assert_eq!(prefs.dimensions(), [7891, 6767]);
        }
        let reloaded: Prefs = serde_yaml::from_str(&serde_yaml::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(reloaded.dimensions(), [7891, 6767]);
    }
    #[test]
    fn catalog_ids_are_unique_and_invalid_edits_are_transactional() {
        let mut p = Prefs::default();
        for (i, &field) in FIELDS.iter().enumerate() {
            assert_eq!(field as usize, i);
            assert!(!field.info().2.is_empty());
        }
        assert!(change(&mut p, Field::OpeningDuration, Some("NaN")).is_err());
        assert_eq!(p.presentation.opening_seconds, 5.8);
        assert!(change(&mut p, Field::MusicVolume, Some("-1")).is_err());
        assert_eq!(p.presentation.audio.music_volume, 1.);
        assert!(change(&mut p, Field::Playing, None).is_err());
        assert!(p.presentation.playing);
        change(&mut p, Field::Preset, None).unwrap();
        change(&mut p, Field::Preset, None).unwrap();
        assert_eq!(p.presentation.style, PresentationStyle::Phigros);
        assert!(p.presentation.opening && p.presentation.ending && p.hud);
    }

    #[test]
    fn life_color_survives_old_render_preferences() {
        let mut p: Prefs = serde_yaml::from_str("visuals: {show_acc: true, show_life_bar: true, life_capacity: 1}").unwrap();
        change(&mut p, Field::LifeColor, None).unwrap();
        let saved = serde_yaml::to_string(&p).unwrap();
        let restored: Prefs = serde_yaml::from_str(&saved).unwrap();
        assert!(restored.visuals.show_acc);
        assert!(!saved.contains("show_life_bar") && !saved.contains("life_capacity"));
        assert_eq!(restored.visuals.life_color, HealthBarColor::Golden);
    }
}

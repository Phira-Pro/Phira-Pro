//! A theme can propose native modifiers for one play button. Never edit the
//! chart or global settings. Native launch still decides scoring and upload.
use prpr::config::Mods;
use rhai::{Array, Dynamic, Engine, EvalAltResult, ImmutableString};
use serde::{Deserialize, Deserializer};

const FLAGS: &[(&str, Mods)] = &[
    ("autoplay", Mods::AUTOPLAY),
    ("flip_x", Mods::FLIP_X),
    ("fade_out", Mods::FADE_OUT),
    ("fade_in", Mods::FADE_IN),
    ("nightcore", Mods::NIGHTCORE),
    ("rainbow", Mods::RAINBOW),
    ("no_shader", Mods::NO_SHADER),
    ("instant_death_ap", Mods::INSTANT_DEATH_AP),
    ("instant_death_fc", Mods::INSTANT_DEATH_FC),
    ("strict_judge", Mods::STRICT_JUDGE),
    ("fullscreen_judge", Mods::FULLSCREEN_JUDGE),
    ("no_fail", Mods::NO_FAIL),
    ("no_combo_score", Mods::NO_COMBO_SCORE),
    ("perfect_sound", Mods::PERFECT_SOUND),
    ("note_tap", Mods::NOTE_TAP),
    ("note_drag", Mods::NOTE_DRAG),
    ("note_flick", Mods::NOTE_FLICK),
    ("milthm", Mods::MILTHM),
];

// Flash has a separate native selection policy and autoplay side effects.
pub(super) const SUPPORTED: bool = !cfg!(flash);

pub(super) fn names(mods: Mods) -> Vec<&'static str> {
    FLAGS.iter().filter_map(|&(name, flag)| mods.contains(flag).then_some(name)).collect()
}

fn flag(name: &str) -> Result<Mods, &'static str> {
    FLAGS.iter().find(|(key, _)| *key == name).map(|(_, v)| *v).ok_or("Unknown chart mod")
}

fn parse(list: &[String]) -> Result<Mods, &'static str> {
    if !SUPPORTED || list.len() > FLAGS.len() {
        return Err("This combination of chart mods isn't supported");
    }
    let mut result = Mods::empty();
    for name in list {
        let old = result;
        let item = flag(name)?;
        result.toggle_mod(item);
        if !result.contains(old | item) || (result & Mods::NOTE_BEHAVIOR).bits().count_ones() > 1 {
            return Err("Chart mods are duplicated or mutually exclusive");
        }
    }
    Ok(result)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Mods>, D::Error> {
    parse(&Vec::<String>::deserialize(d)?).map(Some).map_err(serde::de::Error::custom)
}

pub(super) fn register(engine: &mut Engine) {
    if !SUPPORTED {
        return;
    }
    engine.register_fn("play_mods", |list: Array, action: ImmutableString| -> Result<Dynamic, Box<EvalAltResult>> {
        if list.len() > FLAGS.len() {
            return Err("Too many mods".into());
        }
        let list = list.into_iter().map(|s| s.into_string()).collect::<Result<Vec<_>, _>>()?;
        let mut m = parse(&list)?;
        match action.as_str() {
            "" => {}
            "note_behavior" => m.cycle_note_behavior(),
            name => {
                let target = flag(name)?;
                if target.intersects(Mods::NOTE_BEHAVIOR) && !m.contains(target) {
                    m.remove(Mods::NOTE_BEHAVIOR);
                }
                m.toggle_mod(target);
            }
        }
        let result = serde_json::json!({"active":names(m),"unrated":m.intersects(Mods::UNRATED | Mods::STRICT_JUDGE)});
        rhai::serde::to_dynamic(result).map_err(|e| e.to_string().into())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn play_overrides_accept_only_supported_non_conflicting_mods() {
        let deserialize = |s: &str| parse(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
        for invalid in [
            "autoplay autoplay",
            "fade_in fade_out",
            "no_fail instant_death_ap",
            "note_tap note_drag",
            "unknown",
            "1",
        ] {
            assert!(deserialize(invalid).is_err());
        }
        assert_eq!(deserialize("flip_x no_fail").is_ok(), SUPPORTED);
    }
}

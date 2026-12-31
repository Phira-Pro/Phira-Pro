//! Show the same configuration checks used for a normal score, including a
//! preview of unsaved preset edits. Login and chart eligibility are per run.
use super::{JudgeSettings, L10N_LOCAL};
use macroquad::prelude::*;
use prpr::{
    config::{Config, Mods},
    ui::Ui,
};

mod song {
    prpr_l10n::tl_file!("song" song_tl);

    pub fn label(key: &'static str) -> String {
        song_tl!(key).into_owned()
    }
}

fn blockers(config: &Config, draft: Option<&JudgeSettings>) -> Vec<&'static str> {
    let mut preview;
    let cfg = if let Some(settings) = draft {
        preview = config.clone();
        settings.apply(&mut preview);
        &preview
    } else {
        config
    };
    let mut labels = Vec::new();
    let mut add = |key| {
        if !labels.contains(&key) {
            labels.push(key);
        }
    };
    let windows = ["item-limit-perfect-plus", "item-limit-perfect", "item-limit-good", "item-limit-bad"];
    for item in cfg.non_official_items(Mods::empty()) {
        match item {
            "judge_grading" => add(if cfg.judge_grading.mania { "preset-od" } else { "preset-switch-9" }),
            "judge_algorithm" => add("preset-algorithm"),
            "judge_timing" => {
                let base = [cfg.lim_perfect_plus_ms, cfg.lim_perfect_ms, cfg.lim_good_ms, cfg.lim_bad_ms];
                let [early, late] = cfg.judge_timing.sides(base);
                let mut custom = false;
                for i in 0..4 {
                    if early[i] != base[i] || late[i] != base[i] {
                        add(windows[i]);
                        custom = true;
                    }
                }
                if !custom {
                    add("preset-windows");
                }
            }
            "offline_mode" => add("item-offline"),
            "use_keyboard" => add("item-use-keyboard"),
            "speed" => add("item-speed"),
            "mods" => {
                for (flag, key) in [
                    (Mods::AUTOPLAY, "mods-autoplay"),
                    (Mods::NO_SHADER, "mods-no-shader"),
                    (Mods::FULLSCREEN_JUDGE, "preset-switch-3"),
                    (Mods::NO_FAIL, "mods-no-fail"),
                    (Mods::NO_COMBO_SCORE, "preset-switch-4"),
                    (Mods::PERFECT_SOUND, "mods-perfect-sound"),
                    (Mods::MILTHM, "mods-milthm"),
                    (Mods::NOTE_BEHAVIOR, "mods-note-behavior"),
                ] {
                    if cfg.mods.intersects(flag) {
                        add(key);
                    }
                }
            }
            "strict_judge" => add("preset-switch-2"),
            "lim_perfect_plus" => add(windows[0]),
            "lim_perfect" => add(windows[1]),
            "lim_good" => add(windows[2]),
            "lim_bad" => add(windows[3]),
            "late_leniency" => add("item-late-leniency"),
            "hold_tail_judge" => add("preset-switch-5"),
            _ => add("judgement-settings"),
        }
    }
    labels
}

pub(super) fn render(ui: &mut Ui, rect: Rect, config: &Config, draft: Option<&JudgeSettings>) -> f32 {
    let keys = blockers(config, draft);
    let (color, text) = if keys.is_empty() {
        (Color::new(0.32, 0.91, 0.65, 1.), tl!("upload-allowed").into_owned())
    } else {
        let names = keys
            .into_iter()
            .map(|key| {
                if key.starts_with("mods-") {
                    song::label(key)
                } else {
                    tl!(key).into_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" / ");
        (Color::new(1., 0.42, 0.43, 1.), format!("{}  {names}", tl!("upload-blocked")))
    };
    let width = rect.w - 0.10;
    let mut label = ui.text(&text).size(0.42).multiline().max_width(width).anchor(0., 0.5);
    let height = (label.measure().h + 0.04).max(0.078);
    let y = rect.bottom() - height / 2.;
    label.pos(rect.x + 0.067, y).draw();
    ui.fill_circle(rect.x + 0.035, y, 0.012, color);
    ui.fill_rect(Rect::new(rect.x, rect.bottom() - height, rect.w, 0.002), Color::new(1., 1., 1., 0.14));
    height
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_reports_only_upload_restrictions_and_does_not_apply_edits() {
        let mut cfg = Config::default();
        cfg.flow_speed = 2.;
        assert!(blockers(&cfg, None).is_empty());
        let mut draft = JudgeSettings::capture(&cfg);
        draft.strict = true;
        draft.timing.set(draft.windows_ms, 2, true, 170.);
        assert_eq!(blockers(&cfg, Some(&draft)), ["item-limit-good", "preset-switch-2"]);
        assert!(cfg.is_official_play(Mods::empty()));
        cfg.mods = Mods::NO_FAIL | Mods::FULLSCREEN_JUDGE;
        cfg.speed = 0.8;
        assert_eq!(blockers(&cfg, None), ["item-speed", "preset-switch-3", "mods-no-fail"]);
    }
}

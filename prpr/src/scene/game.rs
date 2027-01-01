#![allow(unused)]

prpr_l10n::tl_file!("game");
#[path = "game/failure.rs"]
mod failure;
#[path = "game/judgement_details.rs"]
mod judgement_details;
#[path = "game/life_bar.rs"]
mod life_bar;
#[path = "game/timing_feedback.rs"]
mod timing_feedback;
#[path = "game/lifecycle.rs"]
mod lifecycle;
#[path = "game/practice.rs"]
mod practice_controls;
#[path = "game/ranges.rs"]
mod practice_ranges;
#[path = "game/render_layers.rs"]
mod render_layers;
#[path = "game/video.rs"]
mod video;
mod pass_rate;

#[cfg(test)]
#[path = "game/chart_loading_tests.rs"]
mod chart_loading_tests;
#[cfg(all(test, not(any(target_os = "android", target_env = "ohos"))))]
#[path = "game/lifecycle_tests.rs"]
pub(super) mod lifecycle_tests;

use super::{
    draw_background,
    ending::{RecordUpdateState, RetryOffset},
    loading::{BasicPlayer, SaveFn, UpdateFn, UploadFn},
    request_input, return_input, show_message, take_input, EndingScene, NextScene, Scene,
};
use crate::practice::{
    self,
    audio::Player as Music,
    panel::{Action as PracticeAction, Panel as PracticePanel},
    Bookmark, OriginalNotes, Round, Statistics,
};
use crate::{
    bin::BinaryReader,
    config::{Config, Mods},
    core::{copy_fbo, BadNote, BpmList, Chart, ChartExtra, Effect, JudgeLineKind, Matrix, NoteKind, Point, Resource, UIElement, Vector, PGR_FONT},
    ext::{parse_time, screen_aspect, semi_white, spawn_task, RectExt, SafeTexture, ScaleType},
    fs::FileSystem,
    info::{ChartFormat, ChartInfo},
    judge::{Judge, Judgement, RecentHit, RewindSnapshot},
    parse::{parse_extra_with_bpm, parse_pec, parse_rpe_with_path, SendChart},
    task::Task,
    time::TimeManager,
    ui::{OffsetAnalysisPanel, OffsetPanelAction, OffsetPanelLabels, RectButton, TextPainter, Ui},
};
use anyhow::{bail, Context, Result};
use concat_string::concat_string;
use inputbox::InputBox;
use macroquad::{prelude::*, window::InternalGlContext};
use sasa::MusicParams;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    any::Any,
    cell::RefCell,
    collections::VecDeque,
    fs::File,
    io::{Cursor, ErrorKind},
    ops::{Deref, DerefMut, Range},
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    sync::Arc,
    thread_local,
    time::Duration,
};
use tracing::{debug, warn};

/// 判定条指针的缓动状态（照搬皮肤里 `pointerMoveDuration = 500ms` 的指针动画）。
#[derive(Default)]
struct OffsetPointer {
    /// 已经缓动到的命中时刻，用来识别「出现新命中」。
    hit_time: f64,
    from: f32,
    to: f32,
    start: f64,
    now: f32,
}

impl OffsetPointer {
    const DURATION: f64 = 0.5;

    /// 缓动到最近一次命中的位置；`target` 为 `None`（本局没有命中，例如重开后）时归零。
    fn update(&mut self, time: f64, target: Option<(f64, f32)>) {
        match target {
            Some((hit_time, to)) => {
                if hit_time != self.hit_time {
                    self.hit_time = hit_time;
                    self.from = self.now;
                    self.to = to;
                    self.start = time;
                }
            }
            None => {
                if self.hit_time != 0. {
                    *self = Self::default();
                }
                return;
            }
        }
        let p = ((time - self.start) / Self::DURATION).clamp(0., 1.);
        let p = 1. - (1. - p).powi(3);
        self.now = self.from + (self.to - self.from) * p as f32;
    }
}

thread_local! {
    static OFFSET_POINTER: RefCell<OffsetPointer> = RefCell::default();
}

/// 局内 early/late 判定条。
///
/// 样式照搬 Malody 皮肤 "6513_Elaina_PC_4K" 的 `OFFSET_INDICATOR`：
/// 一条中线参考线 + 停在最近一次命中位置上的下指箭头 + 每次命中留下的竖条残影。
/// 残影按判定档着色、整体随时间淡出：Perfect+ 用贴图原始的三段渐变，其余档用单色。
/// 配色取自该皮肤的 `info.asm` 与 `shadow0_1.png` 实测值：
/// 渐变 #99D4EF→#F9CBF7→#FDE7BC、shadow1(#99D4EF)、shadow2(#D7A5C3)、shadow3(#EABE93)。
/// 指针用皮肤提供的下指箭头贴图 `assets/offset_indicator.png`。
fn draw_offset_indicator(ui: &mut Ui, res: &Resource, recent: &[RecentHit], top: f32) {
    /// 判定条横向覆盖的毫秒范围（中线两侧各一半）。
    const SPAN_MS: f64 = 100.;
    /// 整体尺寸缩放系数（相对最初版本）。
    const SCALE: f32 = 0.25;
    const BAR_W: f32 = 0.56 * SCALE;
    const BAR_H: f32 = 0.05 * SCALE;
    const LINE_H: f32 = 0.09 * SCALE;
    /// 竖线类元件按比例缩放后会不到一个像素，这里给一个可见性下限。
    const MIN_STROKE: f32 = 0.003;
    const POINTER_W: f32 = 0.1 * SCALE;
    const POINTER_ASPECT: f32 = 198. / 303.;
    const FADE: f64 = 3.;
    const MAX_ALPHA: f32 = 0.7;

    const C_GRAD_TOP: Color = Color {
        r: 0.6,
        g: 0.831,
        b: 0.937,
        a: 1.,
    };
    const C_GRAD_MID: Color = Color {
        r: 0.976,
        g: 0.796,
        b: 0.969,
        a: 1.,
    };
    const C_GRAD_BOTTOM: Color = Color {
        r: 0.992,
        g: 0.906,
        b: 0.737,
        a: 1.,
    };
    const C_PERFECT: Color = Color {
        r: 0.6,
        g: 0.831,
        b: 0.937,
        a: 1.,
    };
    const C_GOOD: Color = Color {
        r: 0.843,
        g: 0.647,
        b: 0.765,
        a: 1.,
    };
    const C_BAD: Color = Color {
        r: 0.918,
        g: 0.745,
        b: 0.576,
        a: 1.,
    };

    let cy = top + BAR_H / 2.;
    let to_x = |offset: f64| ((offset * 1000. / SPAN_MS).clamp(-1., 1.) as f32) * (BAR_W / 2.);
    let fill_v = |ui: &mut Ui, r: Rect, top: Color, bottom: Color, alpha: f32| {
        ui.fill_rect(
            r,
            (
                Color { a: top.a * alpha, ..top },
                (r.x, r.y),
                Color {
                    a: bottom.a * alpha,
                    ..bottom
                },
                (r.x, r.y + r.h),
            ),
        );
    };

    // 只有中线，没有背景板。
    fill_v(ui, Rect::new(-MIN_STROKE / 2., cy - LINE_H / 2., MIN_STROKE, LINE_H), WHITE, WHITE, 0.45);

    for hit in recent {
        let age = res.time - hit.time;
        if !(0. ..=FADE).contains(&age) {
            continue;
        }
        let alpha = (1. - age / FADE) as f32 * MAX_ALPHA;
        let x = to_x(hit.offset);
        let rect = Rect::new(x - MIN_STROKE / 2., cy - BAR_H / 2., MIN_STROKE, BAR_H);
        if matches!(hit.judgement, Judgement::PerfectPlus) && res.config.judge_grading.colors[4].is_none() {
            let mid = rect.y + rect.h * 0.5;
            fill_v(ui, Rect::new(rect.x, rect.y, rect.w, mid - rect.y), C_GRAD_TOP, C_GRAD_MID, alpha);
            fill_v(ui, Rect::new(rect.x, mid, rect.w, rect.y + rect.h - mid), C_GRAD_MID, C_GRAD_BOTTOM, alpha);
        } else {
            let color = match hit.judgement {
                Judgement::Perfect => C_PERFECT,
                Judgement::Good => C_GOOD,
                Judgement::Great => Color::from_hex_rgb(0x80cbc4),
                Judgement::Ok => Color::from_hex_rgb(0xffb74d),
                Judgement::Meh => Color::from_hex_rgb(0xff8a65),
                _ => C_BAD,
            };
            let color = res.config.judge_grading.color(hit.judgement as usize, color);
            fill_v(ui, rect, color, color, alpha);
        }
    }

    let target = recent.last().map(|hit| (hit.time, to_x(hit.offset)));
    let px = OFFSET_POINTER.with(|it| {
        let mut it = it.borrow_mut();
        it.update(res.time, target);
        it.now
    });
    let pw = POINTER_W;
    let ph = pw * POINTER_ASPECT;
    let pr = Rect::new(px - pw / 2., cy - BAR_H / 2. - 0.004 - ph, pw, ph);
    ui.fill_rect(pr, (*res.offset_indicator, pr, ScaleType::Fit));
}

const PAUSE_CLICK_INTERVAL: f32 = 0.7;

/// 谱面调试叠加层：判定线的编号 / 线高 / z-index / 类型，以及音符的时间 / 高度 / 类型
/// 与横向判定范围。移植自上游改版 Phirc Mod++。
fn debug_overlay(res: &Resource, chart: &Chart, ui: &mut Ui) {
    let lines = &chart.lines;
    let camera = if res.config.practice_active {
        let view = res.config.practice.view;
        Matrix::new_translation(&Vector::new(-view.x, -view.y)).append_scaling(view.scale)
    } else {
        Matrix::identity()
    };
    if res.config.chart_debug_line {
        for (id, line) in lines.iter().enumerate() {
            let tr = line.now_transform(res, lines);
            let pos = camera * debug_screen_transform(res.config.flip_x()) * tr;
            let pos = pos.transform_point(&Point::new(0., 0.));
            let h = line.height.now();
            // f32 的 ULP：越大说明这个线高在浮点上越不可靠（速度快到丢精度）。
            let ulp = if h == 0. { 0. } else { f32::from_bits(h.to_bits() + 1) - h };
            let color = if ulp > 0.018518519 {
                RED
            } else if ulp > 0.0018518519 {
                YELLOW
            } else {
                WHITE
            };
            let kind = match &line.kind {
                JudgeLineKind::Normal => "",
                JudgeLineKind::Texture(..) => " img",
                JudgeLineKind::TextureGif(..) => " gif",
                JudgeLineKind::Text(..) => " text",
                JudgeLineKind::Paint(..) => " paint",
            };
            let attach = if line.attach_ui.is_some() { " +ui" } else { "" };
            ui.text(format!("[{id}] h:{h:.2} z:{}{attach}{kind}", line.z_index))
                .pos(pos.x, pos.y - 0.012)
                .anchor(0.5, 1.)
                .size(0.045)
                .color(color)
                .draw_using(&PGR_FONT);
        }
    }
    if res.config.chart_debug_note {
        let x_diff = crate::judge::X_DIFF_MAX as f32;
        let limits = res.windows;
        let tiers = [
            (limits.bad, Color::new(0.55, 0.55, 0.55, 1.)),
            (limits.good, Color::new(0.45, 0.72, 1., 1.)),
            (limits.perfect, res.res_pack.info.fx_perfect()),
            (limits.perfect_plus, Color::new(1., 0.62, 0.12, 1.)),
        ];
        for (id, line) in lines.iter().enumerate() {
            let tr = camera * debug_screen_transform(res.config.flip_x()) * line.now_transform(res, lines);
            let line_height = line.height.now() as f64;
            let incline = line.incline.now_opt().unwrap_or_default().to_radians().sin();
            let mut ctrl = line.ctrl_obj.borrow().clone();
            // Sample the real scrolling track so the bands follow speed events.
            let spans = debug_height_spans_sided(
                &line.height,
                res.time,
                [3, 2, 1, 0].map(|i| limits.early[i]),
                [3, 2, 1, 0].map(|i| limits.late[i]),
                res.config.speed as f64,
            );
            for note in &line.notes {
                if note.fake || matches!(note.judge, crate::judge::JudgeStatus::Judged) || note.object.now_alpha() == 0. {
                    continue;
                }
                let (note_tr, speed) = note.debug_transform(res, &mut ctrl, line_height, incline);
                let phigros = res.config.judge_algorithm == crate::config::JudgeAlgorithm::Phigros;
                let world_scale = crate::ext::get_viewport().2 as f64 / screen_height() as f64 * 5.;
                let rules = &res.config.phigros_rules;
                let special_window = if phigros {
                    match note.kind {
                        NoteKind::Drag => Some(rules.drag_sides().map(|v| {
                            v / 1000.
                                * if res.config.practice_active {
                                    res.config.practice_multiplier
                                } else {
                                    1.
                                }
                        })),
                        NoteKind::Flick => Some([limits.early[1] * rules.flick_sides()[0], limits.late[1] * rules.flick_sides()[1]]),
                        _ => None,
                    }
                } else {
                    None
                };
                let note_tiers = special_window.map_or(tiers, |window| {
                    [
                        (window[0].max(window[1]), res.res_pack.info.fx_perfect()),
                        (0., WHITE),
                        (0., WHITE),
                        (0., WHITE),
                    ]
                });
                let note_spans = if phigros {
                    debug_height_spans_sided(
                        &line.height,
                        res.time,
                        special_window.map_or([3, 2, 1, 0].map(|i| limits.early[i]), |w| [w[0], 0., 0., 0.]),
                        special_window.map_or([3, 2, 1, 0].map(|i| limits.late[i]), |w| [w[1], 0., 0., 0.]),
                        res.config.speed as f64,
                    )
                } else {
                    spans
                };
                let side = Matrix::identity().append_nonuniform_scaling(&Vector::new(1., if note.above { 1. } else { -1. }));
                let mat = tr * side * note_tr;
                let pos = mat.transform_point(&Point::new(0., 0.));
                if !pos.coords.iter().all(|v| v.is_finite()) || pos.x.abs() > 1.3 || pos.y.abs() > 1.3 / res.aspect_ratio {
                    continue;
                }
                let half = if phigros {
                    (if matches!(note.kind, NoteKind::Drag | NoteKind::Flick) {
                        rules.special_width
                    } else {
                        rules.tap_width
                    }) as f32
                        / world_scale as f32
                        * note.judge_area
                } else {
                    x_diff * note.judge_area
                };
                let sy = note_tr.transform_vector(&Vector::new(0., 1.)).norm();
                if !half.is_finite() || half <= 0. || !sy.is_finite() || sy <= f32::EPSILON {
                    continue;
                }
                ui.with(mat, |ui| {
                    // Outer-to-inner tints and outlines show four timing bands.
                    // Rectangles stay local so rotations cannot produce a
                    // negative width or an axis-aligned, stationary box.
                    for ((window, tint), (early, late)) in note_tiers.iter().zip(note_spans) {
                        if *window <= 0. {
                            continue;
                        }
                        let factor = speed / res.aspect_ratio as f64 / sy as f64;
                        let a = (early * factor) as f32;
                        let b = (late * factor) as f32;
                        if !a.is_finite() || !b.is_finite() {
                            continue;
                        }
                        let rect = Rect::new(-half, a.min(b), half * 2., (b - a).abs().max(0.001));
                        ui.fill_rect(rect, Color { a: 0.38, ..*tint });
                        ui.stroke_path(&rect.rounded(0.), 0.0015, Color { a: 0.9, ..*tint });
                    }
                });
                let label = if let Some(window) = special_window {
                    format!(
                        "[{id}] {:.2}s {} -{:.0}/+{:.0}ms",
                        note.time,
                        if matches!(note.kind, NoteKind::Drag) { "Drag" } else { "Flick" },
                        window[0] * 1000.,
                        window[1] * 1000.
                    )
                } else {
                    format!(
                        "[{id}] {:.2}s Perfect+ -{:.0}/+{:.0} P -{:.0}/+{:.0} G -{:.0}/+{:.0} B -{:.0}/+{:.0}ms",
                        note.time,
                        limits.early[0] * 1000.,
                        limits.late[0] * 1000.,
                        limits.early[1] * 1000.,
                        limits.late[1] * 1000.,
                        limits.early[2] * 1000.,
                        limits.late[2] * 1000.,
                        limits.early[3] * 1000.,
                        limits.late[3] * 1000.
                    )
                };
                ui.text(label)
                    .pos(pos.x, pos.y - 0.012)
                    .anchor(0.5, 1.)
                    .size(0.04)
                    .color(WHITE)
                    .draw_using(&PGR_FONT);
            }
        }
    }
}

fn debug_screen_transform(flip_x: bool) -> Matrix {
    Matrix::identity().append_nonuniform_scaling(&Vector::new(if flip_x { -1. } else { 1. }, -1.))
}

#[cfg(test)]
fn debug_height_spans(height: &crate::core::AnimFloat, time: f64, windows: [f64; 4], speed: f64) -> [(f64, f64); 4] {
    debug_height_spans_sided(height, time, windows, windows, speed)
}

fn debug_height_spans_sided(
    height: &crate::core::AnimFloat,
    time: f64,
    early: [f64; 4],
    late_windows: [f64; 4],
    speed: f64,
) -> [(f64, f64); 4] {
    let mut sample = height.clone();
    sample.set_time(time);
    let center = sample.now() as f64;
    std::array::from_fn(|i| {
        let window = early[i];
        sample.set_time(time - window * speed);
        let early = sample.now() as f64 - center;
        sample.set_time(time + late_windows[i] * speed);
        (early, sample.now() as f64 - center)
    })
}

#[cfg(test)]
mod debug_overlay_tests {
    use super::*;
    use crate::core::{AnimFloat, Keyframe};

    #[test]
    fn timing_bands_follow_speed_events_and_do_not_mutate_chart() {
        let mut height = AnimFloat::new(vec![Keyframe::new(0., 0., 2), Keyframe::new(1., 2., 2), Keyframe::new(2., 8., 2)]);
        height.set_time(1.);
        let spans = debug_height_spans(&height, 1., [0.22, 0.16, 0.08, 0.016], 1.5);
        assert!((spans[0].0 + 0.66).abs() < 1e-6);
        assert!((spans[0].1 - 1.98).abs() < 1e-6);
        assert!(spans[0].0 < spans[1].0 && spans[1].0 < spans[2].0 && spans[2].0 < spans[3].0);
        assert!(spans[0].1 > spans[1].1 && spans[1].1 > spans[2].1 && spans[2].1 > spans[3].1);
        assert_eq!(height.time, 1.);
        assert_eq!(height.now(), 2.);
    }

    #[test]
    fn note_debug_uses_chart_flip_below_side_and_rotation() {
        let rotated = nalgebra::Rotation2::new(std::f32::consts::FRAC_PI_2).to_homogeneous();
        let below = Matrix::identity().append_nonuniform_scaling(&Vector::new(1., -1.));
        let moving = Matrix::new_translation(&Vector::new(0.2, 0.4));
        let p = Point::origin();
        let above = (debug_screen_transform(false) * rotated * moving).transform_point(&p);
        let under = (debug_screen_transform(false) * rotated * below * moving).transform_point(&p);
        let mirrored = (debug_screen_transform(true) * rotated * moving).transform_point(&p);
        assert!((above.x + 0.4).abs() < 1e-6 && (above.y + 0.2).abs() < 1e-6);
        assert!((under.x - 0.4).abs() < 1e-6 && (under.y + 0.2).abs() < 1e-6);
        assert!((mirrored.x - 0.4).abs() < 1e-6);
    }
}

/// 连击数下方显示的文字。
///
/// 开启 AUTOPLAY 时**硬编码**为 `AUTOPLAY`：绝不允许被配置改写成 `combo` / `C0MB0`
/// 这类形似「手动游玩」的变体 —— 否则可以用自动演奏录出看起来像手元 / 屏元的视频。
/// 其余情况用配置里的自定义文字，留空则回退到 `COMBO`。
fn combo_label(config: &crate::config::Config) -> &str {
    if config.autoplay() {
        "AUTOPLAY"
    } else if config.show_perfect_combo {
        // The bundled Phigros font draws a box for U+0020. Its NBSP has a
        // positive advance and no outline, preserving the intended word gap.
        "PERFECT\u{a0}COMBO"
    } else if !config.combo_text.is_empty() {
        config.combo_text.as_str()
    } else {
        "COMBO"
    }
}

#[cfg(test)]
mod combo_label_tests {
    use super::*;
    use glyph_brush::ab_glyph::{Font, FontArc, ScaleFont};

    #[test]
    fn perfect_combo_gap_is_blank_in_the_actual_gameplay_font() {
        let font = FontArc::try_from_slice(include_bytes!("../../../assets/phigros.ttf")).unwrap();
        let mut config = Config::default();
        config.show_perfect_combo = true;
        let label = combo_label(&config);
        assert_eq!(label.replace('\u{a0}', " "), "PERFECT COMBO");
        for c in label.chars().filter(|c| c.is_whitespace()) {
            let id = font.glyph_id(c);
            assert_ne!(id.0, 0);
            assert!(font.outline(id).is_none(), "the separator must have no visible outline");
            assert!(font.as_scaled(32.).h_advance(id) > 0.);
        }
        config.mods.insert(Mods::AUTOPLAY);
        assert_eq!(combo_label(&config), "AUTOPLAY");
    }
}

const WAIT_TIME: f64 = 0.5;
const AFTER_TIME: f64 = 0.7;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SimpleRecord {
    pub score: i32,
    pub accuracy: f32,
    pub full_combo: bool,
    /// 最大连击（供本地成绩历史使用）。
    pub max_combo: u32,
    /// 总音符数（供本地成绩历史使用）。
    pub num_of_notes: u32,
    /// Perfect / Good / Bad / Miss（Perfect+ 已并入 Perfect）。
    pub counts: [u32; 4],
    pub grade_counts: Option<[u32; 8]>,
    pub grading: Option<crate::config::JudgeGrading>,
    /// 判定误差分布（早 ← → 晚）。
    pub hist: Vec<u32>,
    /// 本局有效命中的偏差标准差（秒），用于成绩详情页显示「无瑕度」。
    pub std: f32,
}

impl SimpleRecord {
    pub fn update(&mut self, other: &SimpleRecord) -> bool {
        let mut changed = false;
        if other.score > self.score {
            self.score = other.score;
            changed = true;
        }
        if other.accuracy > self.accuracy {
            self.accuracy = other.accuracy;
            changed = true;
        }
        if other.full_combo & !self.full_combo {
            self.full_combo = other.full_combo;
            changed = true;
        }
        changed
    }
}

/// 上传到 Phira Pro 私服（`api.phira.pro`）的一局成绩载荷。
///
/// 字段名与私服契约一致（camelCase）。`notes` 与 `noteCount` 目前都取本局音符总数，
/// 其中 `noteCount` 是服务端计算 `stdScore` 的分母。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadScore {
    pub chart: i32,
    pub perfect: i32,
    pub good: i32,
    pub bad: i32,
    pub miss: i32,
    pub max_combo: i32,
    pub mods: i32,
    pub notes: i32,
    pub speed: f32,
    pub std: f32,
    pub score: i32,
    pub accuracy: f32,
    pub full_combo: bool,
    pub note_count: i32,
}

fn fmt_time(t: f32) -> String {
    let f = t < 0.;
    let t = t.abs();
    let secs = t % 60.;
    let mut t = (t / 60.) as u64;
    let mins = t % 60;
    t /= 60;
    let hrs = t % 100;
    format!("{}{hrs:02}:{mins:02}:{secs:05.2}", if f { "-" } else { "" })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    fn on_game_start();
}

#[derive(PartialEq, Eq)]
pub enum GameMode {
    Normal,
    TweakOffset,
    Exercise,
    PassRate,
    View,
    Course,
}

#[derive(Clone)]
enum State {
    Starting,
    BeforeMusic,
    Playing,
    Ending,
}

/// 一次待落地的失误回溯：落点由 `Starting -> BeforeMusic` 的转场消费。
struct RewindPending {
    snapshot: RewindSnapshot,
    /// 无敌时长（谱面时间口径），从落地后真正开始播放时起算。
    shield: f64,
}

pub struct GameScene {
    pass_rate: pass_rate::Session,
    pass_rate_editor: Option<pass_rate::Editor>,
    life_bar: life_bar::LifeBar,
    should_exit: bool,
    next_scene: Option<NextScene>,
    failure: Option<failure::Failure>,
    /// 本次游玩已经自动重试了几次。
    auto_retry_count: u32,
    /// 断点续练的起始时刻；由 Starting -> BeforeMusic 的转场消费。
    retry_from: Option<f64>,
    /// 失误回溯：最近若干秒内按时间升序排列的判定快照。
    rewind_snapshots: VecDeque<RewindSnapshot>,
    /// 回溯落点快照，由 Starting -> BeforeMusic 的转场消费。
    rewind_pending: Option<RewindPending>,
    /// 本局已经用掉的回溯次数。
    rewind_used: u32,
    /// 延迟回溯：待回溯的失误时刻（谱面时间），到点后再真正回滚。
    rewind_armed: Option<f64>,
    /// 最近一次回溯的真实时刻，用于绘制无敌倒计时。
    rewind_notice: Option<f64>,
    /// 回溯落地的无敌时长，等真正开始播放时才启用（不占用淡入/等待时间）。
    shield_pending: Option<f64>,
    /// 本帧更新判定前 `judge.judgements` 的长度，用来只看本帧新增的判定。
    rewind_mark: usize,
    /// Set when the bounded audio command queue rejected a rate change; retried
    /// each frame until the channel accepts it.
    pending_music_rate: Option<f64>,
    /// 变速练习：已经完成的圈数。
    practice_loops: u32,

    pub mode: GameMode,
    /// 渲染器模式：只画谱面本体，不画分数/连击/暂停按钮等 HUD。
    pub hide_ui: bool,
    /// Only offline export opts into independent HUD indicators.
    pub(crate) video_indicators: Option<bool>,
    pub(crate) video_life_bar: bool,
    pub res: Resource,
    /// Keep the original result-screen backdrop separate from the configurable
    /// gameplay background blur.
    ending_background: SafeTexture,
    pub chart: Chart,
    pub judge: Judge,
    pub gl: InternalGlContext<'static>,
    player: Option<BasicPlayer>,
    chart_format: ChartFormat,
    info_offset: f32,
    effects: Vec<Effect>,
    offset_analysis: OffsetAnalysisPanel,

    first_in: bool,
    entered: bool,
    rendered_first_frame: bool,
    paused_before_background: Option<bool>,
    exercise_range: Range<f64>,
    practice_base: practice::base::Base,
    practice_panel: PracticePanel,
    practice_progress: practice::adaptive::Progress,
    practice_last_events: Vec<practice::tools::Event>,
    practice_tool_touches: Vec<practice::tools::TouchSample>,
    practice_last_touches: Vec<practice::tools::TouchSample>,
    practice_tools_return: bool,
    practice_tools_position: f64,
    practice_key: String,
    practice_bookmarks: Vec<Bookmark>,
    practice_originals: OriginalNotes,
    practice_statistics: Statistics,
    practice_partial: bool,
    practice_target_speed: f32,
    practice_schedule: Vec<(f64, sasa::AudioClip)>,
    practice_original_schedule: Vec<(f64, sasa::AudioClip)>,
    practice_combo: Option<(usize, usize)>,
    practice_notes: Vec<(f64, f64)>,
    practice_auto: bool,
    last_practice_accuracy: Option<f64>,

    pub music: Music,

    state: State,
    pub last_update_time: f64,
    replay_frame_delta: Option<f32>,
    video_entrance: Option<(f32, f32)>,
    video_progress: Option<f32>,
    pause_rewind: Option<f64>,
    pause_first_time: f32,

    pub bad_notes: Vec<BadNote>,

    upload_fn: Option<UploadFn>,
    update_fn: Option<UpdateFn>,
    save_fn: Option<SaveFn>,

    best_record: Option<SimpleRecord>,

    pub touch_points: Vec<(f32, f32)>,
    block_audio: crate::core::BlockAudio,
    fps_frame_count: u32,
    fps_total_time: f64,
    fps_last_frame_time: f64,

}

macro_rules! reset {
    ($self:ident, $res:expr, $tm:ident) => {{
        $self.pass_rate.finish();
        $self.pass_rate.begin();
        $self.bad_notes.clear();
        $self.judge.reset();
        $self.life_bar.reset();
        $self.chart.reset();
        $self.block_audio.reset();
        $res.judge_line_color = $res.res_pack.info.color_perfect();
        $self.music.pause()?;
        $self.music.seek_to(0.)?;
        $tm.speed = $res.config.speed as _;
        // The death fade slows the music together with the clock; every reset
        // (manual retry, auto retry, practice loop) must restore both, otherwise
        // a retried run plays at the last fade rate.
        let rate = if $tm.speed.is_finite() { $tm.speed.max(0.01) } else { 1. };
        $tm.speed = rate;
        // Native audio uses a bounded queue; retry on later frames if it is full.
        $self.pending_music_rate = (! $self.music.try_set_playback_rate(rate)).then_some(rate);
        $tm.reset();
        $self.last_update_time = $tm.real_time();
        $self.state = State::Starting;
        $self.fps_frame_count = 0;
        $self.fps_total_time = 0.0;
        $self.fps_last_frame_time = $tm.real_time();
        $self.failure = None;
        // 回溯快照只属于本次尝试：整局重置后一律丢弃。真正需要落地的那一次
        // 由 `begin_rewind` 在重置之后重新放回 `rewind_pending`。
        $self.rewind_snapshots.clear();
        $self.rewind_pending = None;
        $self.rewind_notice = None;
        $self.rewind_armed = None;
        $self.shield_pending = None;
        $self.rewind_mark = 0;
        // Notify the recorder immediately, including retries triggered while
        // rendering the pause menu. No previous attempt survives this reset.
        // 回溯例外：录像要继续录同一次尝试，只把落点之后的事件截掉，
        // 否则回放会从落点重新开录，前半段手势与得分全部丢失。
        if $self.judge.take_rewind_record_keep() {
            $self.judge.set_recording_active(true);
        } else {
            $self.judge.set_recording_active(false);
            if let Some(update) = &mut $self.update_fn {
                update(0., &mut $res, &mut $self.judge);
            }
        }
    }};
}

impl GameScene {
    pub const BEFORE_TIME: f64 = 0.7;
    pub const FADEOUT_TIME: f64 = WAIT_TIME + AFTER_TIME + 0.3;

    pub async fn load_chart_bytes(fs: &mut dyn FileSystem, info: &ChartInfo) -> Result<Vec<u8>> {
        if let Ok(bytes) = fs.load_file(&info.chart).await {
            return Ok(bytes);
        }
        if let Some(name) = info.chart.strip_suffix(".pec") {
            if let Ok(bytes) = fs.load_file(&concat_string!(name, ".json")).await {
                return Ok(bytes);
            }
        }
        bail!("Cannot find chart file")
    }

    pub fn infer_chart_format(info: &ChartInfo, bytes: &[u8]) -> ChartFormat {
        info.format.clone().unwrap_or_else(|| {
            let bytes = crate::parse::json_bytes(bytes).trim_ascii_start();
            // 只做无损探测：绝不对整份谱面做 `to_vec()` 复制（巨型谱面可达数百 MB）。
            if bytes.first() == Some(&b'{') {
                if bytes.windows(6).any(|w| w == b"\"META\"") || bytes.windows(9).any(|w| w == b"\"BPMList\"") {
                    ChartFormat::Rpe
                } else {
                    ChartFormat::Pgr
                }
            } else if std::str::from_utf8(bytes).is_ok() {
                ChartFormat::Pec
            } else {
                ChartFormat::Pbc
            }
        })
    }

    pub async fn load_chart(fs: &mut dyn FileSystem, info: &ChartInfo) -> Result<(Chart, Vec<u8>, ChartFormat)> {
        Self::load_chart_impl(fs, info, true).await
    }

    pub async fn load_chart_for_analysis(fs: &mut dyn FileSystem, info: &ChartInfo) -> Result<(Chart, Vec<u8>, ChartFormat)> {
        Self::load_chart_impl(fs, info, false).await
    }

    async fn load_chart_impl(fs: &mut dyn FileSystem, info: &ChartInfo, load_textures: bool) -> Result<(Chart, Vec<u8>, ChartFormat)> {
        let extra = if load_textures {
            fs.load_file("extra.json").await.ok().map(String::from_utf8).transpose()?
        } else {
            None
        };
        let mut bytes = Self::load_chart_bytes(fs, info).await.context("Failed to load chart")?;
        let format = Self::infer_chart_format(info, &bytes);
        let chart_extra = ChartExtra::default();
        let mut chart = match format {
            ChartFormat::Rpe => {
                if !load_textures {
                    crate::parse::parse_rpe_for_analysis(
                        &String::from_utf8_lossy(&bytes),
                        fs,
                        info.use_rpe_170_speed.unwrap_or_default(),
                        Some(&info.chart),
                        info.use_rpen.unwrap_or(true),
                    )
                    .await
                } else {
                    crate::parse::parse_rpe_with_sidecar(
                        &String::from_utf8_lossy(&bytes),
                        fs,
                        &info.chart,
                        info.use_rpe_170_speed.unwrap_or_default(),
                        info.use_rpen.unwrap_or(true),
                        extra.as_deref(),
                    )
                    .await
                }
            }
            ChartFormat::Pgr => {
                let (chart, owned) = crate::parse::parse_phigros_loading(std::mem::take(&mut bytes), chart_extra).await?;
                bytes = owned;
                Ok(chart)
            }
            ChartFormat::Pec => {
                // 巨型 PEC 谱（可达数百 MB、物量百万级）逐行解析要 2~3 秒。放到后台线程解析，
                // 主线程只等待结果，加载界面在解析期间保持流畅，不再整帧冻结。
                // `extra` 可能含 effect 等非 Send 内容，留在主线程、拿到结果后再装配。
                let b = std::mem::take(&mut bytes);
                let (c, b) = spawn_task(move || -> Result<(SendChart, Vec<u8>)> {
                    let chart = {
                        let text = String::from_utf8_lossy(&b);
                        parse_pec(&text, ChartExtra::default())?
                    };
                    Ok((SendChart(chart), b))
                })
                .await?;
                bytes = b;
                let mut chart = c.0;
                chart.extra = chart_extra;
                Ok(chart)
            }
            ChartFormat::Pbc => {
                let mut r = BinaryReader::new(Cursor::new(&bytes));
                r.read()
            }
        }?;
        if let Some(extra) = extra.filter(|_| format != ChartFormat::Rpe) {
            let bpms = chart.bpm_list.borrow().elements().iter().map(|&(beat, _, bpm)| (beat, bpm)).collect();
            let mut extra = parse_extra_with_bpm(&extra, fs, Some(BpmList::new(bpms)))
                .await
                .context("Failed to parse extra")?;
            extra.effects.append(&mut chart.extra.effects);
            extra.global_effects.append(&mut chart.extra.global_effects);
            #[cfg(feature = "video")]
            extra.videos.append(&mut chart.extra.videos);
            chart.extra = extra;
        }
        if load_textures {
            chart.load_textures(fs).await?;
        }
        chart.settings.hold_partial_cover = info.hold_partial_cover;
        Ok((chart, bytes, format))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn new(
        mode: GameMode,
        mut info: ChartInfo,
        mut config: Config,
        mut fs: Box<dyn FileSystem>,
        player: Option<BasicPlayer>,
        background: SafeTexture,
        illustration: SafeTexture,
        upload_fn: Option<UploadFn>,
        update_fn: Option<UpdateFn>,
        save_fn: Option<SaveFn>,
    ) -> Result<Self> {
        let ending_background = background.clone();
        let background = if (config.gameplay_background_blur - 0.5).abs() > 0.0001 {
            match fs.load_file(&info.illustration).await {
                Ok(bytes) => {
                    let image = crate::loading_cpu::illustration_with_blur(bytes, config.gameplay_background_blur).await?;
                    Texture2D::from_rgba8(image.width as _, image.height as _, &image.blurred).into()
                }
                Err(_) => background,
            }
        } else {
            background
        };
        if config.fixed_background {
            info.background_dim = config.background_dim.clamp(0., 1.);
        }
        if mode == GameMode::Course {
            config = crate::course::config(&config);
        }
        if config.mods.contains(Mods::MILTHM) {
            // Each sustained Hold has a single result based on its head.
            config.hold_tail_judge = false;
        }
        config.practice_active = mode == GameMode::Exercise;
        match mode {
            GameMode::TweakOffset => {
                config.mods.insert(Mods::AUTOPLAY);
            }
            GameMode::PassRate => {
                config.speed = 1.;
                config.mods.remove(Mods::NIGHTCORE);
            }
            GameMode::Exercise => practice::reset_session(&mut config),
            _ => {}
        }

        config.practice.sanitize();
        config.practice_multiplier = 1.;

        tracing::info!("game loading: parse chart begins");
        let (mut chart, chart_bytes, chart_format) = Self::load_chart(fs.deref_mut(), &info).await?;
        info.format = Some(chart_format.clone());
        crate::extensions::chart_loaded(&chart, &info, &config, &chart_bytes);
        tracing::info!("game loading: chart parsed; preparing shaders and resources");
        if chart.has_block_areas() && (!config.block_area_simple || !chart.next_block_areas.is_empty()) {
            let prepared = crate::core::prepare_block_effects();
            if !chart.next_block_areas.is_empty() && !prepared {
                anyhow::bail!("Unable to prepare official noise-area materials for this rpe-next chart");
            }
        }
        if config.mods.contains(Mods::NO_SHADER) {
            chart.extra.effects.clear();
            chart.extra.global_effects.clear();
        }
        let mut effects = std::mem::take(&mut chart.extra.global_effects);
        if config.fxaa {
            chart
                .extra
                .effects
                .push(Effect::new(0.0..f64::INFINITY, None, include_str!("fxaa.glsl"), Vec::new(), false).unwrap());
        }

        if config.has_mod(Mods::NIGHTCORE) {
            config.speed *= 1.5;
        }

        if config.has_mod(Mods::RAINBOW) {
            chart
                .extra
                .effects
                .push(Effect::new(0.0..f64::INFINITY, None, include_str!("rainbow.glsl"), Vec::new(), false).unwrap());
        }

        let info_offset = info.offset;
        let mut res = Resource::new(
            config,
            info,
            fs,
            player.as_ref().and_then(|it| it.avatar.clone()),
            background,
            illustration,
            chart.extra.effects.is_empty() && effects.is_empty() && !chart.has_rpen_skins(),
        )
        .await
        .context("Failed to load resources")?;
        crate::diagnostics::session(&res.config, &res.info);
        tracing::info!("game loading: resources ready, samples={}, shader_pre_render={}", res.config.sample_count, res.config.shader_pre_render);

        let eligible = Self::implicit_msaa_eligible(&chart, &res);
        res.chart_render_policy = crate::core::render_lifetime::Policy::continuous(eligible, res.config.sample_count);

        crate::core::clear_prepared_block_geometry();
        if res.config.shader_pre_render {
            let begun = std::time::Instant::now();
            unsafe { get_internal_gl() }.flush();
            res.update_size(crate::ext::get_viewport());
            if !res.config.block_area_simple && !chart.block_areas.is_empty() {
                let vp = res.camera.viewport.unwrap_or_else(crate::ext::get_viewport);
                crate::core::prepare_block_geometry(&chart.block_areas, vp.2.max(1) as usize, vp.3.max(1) as usize, res.aspect_ratio);
                next_frame().await;
            }
            if !res.no_effect {
                for effect in chart.extra.effects.iter_mut().chain(effects.iter_mut()) {
                    effect.prepare(*res.background);
                    next_frame().await;
                }
            }
            tracing::info!("shader loading preparation: {:.1} ms", begun.elapsed().as_secs_f64() * 1000.);
        }

        let practice_key = if mode == GameMode::Exercise {
            hex::encode(Sha256::digest(&chart_bytes))
        } else {
            String::new()
        };
        let practice_bookmarks = if mode == GameMode::Exercise {
            match practice::bookmarks(&practice_key) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(?e, "practice bookmarks unavailable");
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        // The raw source is only needed for the practice key; never keep a
        // hundreds-of-megabytes chart file alive for the whole session.
        drop(chart_bytes);
        let mut practice_originals = if mode == GameMode::Exercise || res.config.mods.intersects(Mods::NOTE_BEHAVIOR) {
            OriginalNotes::capture(&chart)
        } else {
            OriginalNotes(Vec::new())
        };
        // Build combo order from the source chart before converting Hold tails.
        let source_practice_notes = if mode == GameMode::Exercise {
            let mut notes: Vec<_> = chart
                .lines
                .iter()
                .flat_map(|l| &l.notes)
                .filter(|n| !n.fake)
                .map(|n| {
                    (
                        n.time,
                        match n.kind {
                            NoteKind::Hold { end_time, .. } => end_time,
                            _ => n.time,
                        },
                    )
                })
                .collect();
            notes.sort_by(|a, b| a.0.total_cmp(&b.0));
            notes
        } else {
            Vec::new()
        };
        let total_offset = (chart.offset + info_offset + res.config.offset) as f64;
        let practice_original_schedule = if mode == GameMode::Exercise {
            Self::correct_schedule(&chart, &res, total_offset)
        } else {
            Vec::new()
        };
        if mode == GameMode::Exercise {
            practice_originals.apply(&mut chart, res.config.practice.behavior);
        } else if res.config.mods.intersects(Mods::NOTE_BEHAVIOR) {
            practice_originals.apply(&mut chart, res.config.mods.note_behavior());
        }
        let practice_schedule = if mode == GameMode::Exercise {
            Self::correct_schedule(&chart, &res, total_offset)
        } else {
            Vec::new()
        };
        let practice_target_speed = res.config.speed;
        res.config.practice_multiplier = res.config.practice.multiplier(res.config.speed);
        res.windows = res.config.judge_windows();
        // Prepare extra sfx from chart.hitsounds（谱面里的自定义打击音保留一份，
        // 谱面渲染导出打击音时还要用）
        for (name, clip) in chart.hitsounds.iter() {
            if let Ok(clip) = res.create_sfx(clip.clone()) {
                res.extra_sfxs.insert(name.clone(), clip);
            }
        }

        let exercise_range = (chart.offset + info_offset + res.config.offset) as f64..res.track_length;

        let mut judge = Judge::new(&chart, res.config.hold_tail_judge);
        judge.configure_health(&res.config, mode == GameMode::Course);
        judge.set_grading(res.config.judge_grading);

        let music = Self::new_music(&mut res, &practice_schedule)?;
        tracing::info!("game loading: audio ready");
        crate::core::reset_block_effects();

        let pass_rate = pass_rate::Session::new(&res.config, mode == GameMode::Normal);
        let pass_rate_editor = (mode == GameMode::PassRate).then(|| pass_rate::Editor::new(res.track_length, pass_rate.data.as_ref()));
        Ok(Self {
            life_bar: life_bar::LifeBar::default(),
            should_exit: false,
            next_scene: None,
            failure: None,
            auto_retry_count: 0,
            retry_from: None,
            rewind_snapshots: VecDeque::new(),
            rewind_pending: None,
            rewind_used: 0,
            rewind_armed: None,
            rewind_notice: None,
            shield_pending: None,
            rewind_mark: 0,
            pending_music_rate: None,
            practice_loops: 0,

            mode,
            hide_ui: false,
            pass_rate,
            pass_rate_editor,
            video_indicators: None,
            video_life_bar: false,
            res,
            ending_background,
            chart,
            judge,
            gl: unsafe { get_internal_gl() },
            player,
            chart_format,
            effects,
            info_offset,

            offset_analysis: OffsetAnalysisPanel::new(),

            first_in: false,
            entered: false,
            rendered_first_frame: false,
            paused_before_background: None,
            exercise_range,
            practice_base: Default::default(),
            practice_panel: PracticePanel::default(),
            practice_progress: Default::default(),
            practice_last_events: Vec::new(),
            practice_tool_touches: Vec::new(),
            practice_last_touches: Vec::new(),
            practice_tools_return: false,
            practice_tools_position: 0.,
            practice_key,
            practice_bookmarks,
            practice_originals,
            practice_statistics: Statistics::default(),
            practice_partial: false,
            practice_target_speed,
            practice_schedule,
            practice_original_schedule,
            practice_combo: None,
            practice_notes: source_practice_notes,
            practice_auto: false,
            last_practice_accuracy: None,

            music,

            state: State::Starting,
            replay_frame_delta: None,
            video_entrance: None,
            video_progress: None,
            last_update_time: 0.,
            pause_rewind: None,
            pause_first_time: f32::NEG_INFINITY,

            bad_notes: Vec::new(),

            upload_fn,
            update_fn,
            save_fn,

            best_record: None,

            touch_points: Vec::new(),
            block_audio: Default::default(),

            fps_frame_count: 0,
            fps_total_time: 0.0,
            fps_last_frame_time: 0.0,

        })
    }

    fn new_music(res: &mut Resource, events: &[(f64, sasa::AudioClip)]) -> Result<Music> {
        if res.config.practice_active {
            let (mut player, stream) = practice::audio::Stream::new(
                res.music.clone(),
                MusicParams {
                    amplifier: res.config.music_amplifier(&res.music, res.config.volume_music),
                    playback_rate: res.config.speed as f64,
                    ..Default::default()
                },
                res.config.volume_sfx,
                events.to_vec(),
            );
            res.audio.add_renderer(stream)?;
            player.configure_practice(
                res.config.practice.preserve_pitch,
                res.config.practice.correct_sound || res.config.has_mod(Mods::PERFECT_SOUND),
            )?;
            return Ok(player);
        }
        Ok(res
            .audio
            .create_music(
                res.music.clone(),
                MusicParams {
                    amplifier: res.config.music_amplifier(&res.music, res.config.volume_music),
                    playback_rate: res.config.speed as _,
                    ..Default::default()
                },
            )?
            .into())
    }

    fn correct_schedule(chart: &Chart, res: &Resource, offset: f64) -> Vec<(f64, sasa::AudioClip)> {
        let mut events: Vec<_> = chart
            .lines
            .iter()
            .flat_map(|l| &l.notes)
            .filter(|n| !n.fake)
            .filter_map(|note| {
                use crate::judge::HitSound;
                let clip = match &note.hitsound {
                    HitSound::None => return None,
                    HitSound::Click => res.res_pack.sfx_click.clone(),
                    HitSound::Drag => res.res_pack.sfx_drag.clone(),
                    HitSound::Flick => res.res_pack.sfx_flick.clone(),
                    HitSound::Custom(name) => chart.hitsounds.get(name)?.clone(),
                };
                Some((note.time + offset, clip))
            })
            .collect();
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        events
    }

    fn ui_to_playfield(&self, point: Vec2) -> Vec2 {
        crate::viewport::map_position(point, self.res.last_vp, self.res.camera.viewport.unwrap_or(self.res.last_vp))
    }

    fn playfield_to_ui(&self, point: Vec2) -> Vec2 {
        crate::viewport::map_position(point, self.res.camera.viewport.unwrap_or(self.res.last_vp), self.res.last_vp)
    }

    fn pause_bounds(aspect_ratio: f32, progress: f32) -> Rect {
        let bar = 0.015;
        Rect::new(bar * 2.5 - 1., (-1. + 0.02 * 3.5) / aspect_ratio - (1. - progress) * 0.4, bar * 3., bar * 3.2)
    }

    fn displayed_pass_rate(&self) -> Option<crate::pass_rate::Segment> {
        if !self.res.config.show_pass_rate || !matches!(self.mode, GameMode::Normal | GameMode::View) {
            return None;
        }
        let data = self.pass_rate.data.as_ref()?;
        Some(data.segments[data.index(self.res.time + f64::from(self.offset()))])
    }

    fn ui(&mut self, ui: &mut Ui, tm: &mut TimeManager) -> Result<()> {
        let time = tm.now();
        let p = self.video_entrance.map_or_else(
            || match self.state {
                State::Starting => {
                    if time <= Self::BEFORE_TIME {
                        1. - (1. - time / Self::BEFORE_TIME).powi(3)
                    } else {
                        1.
                    }
                }
                State::BeforeMusic => 1.,
                State::Playing => 1.,
                State::Ending => {
                    let t = time - self.ending_start_time();
                    1. - (t / (AFTER_TIME + 0.3)).min(1.).powi(2)
                }
            } as f32,
            |(_, hud)| hud,
        );
        let pass_rate = if tm.paused() { None } else { self.displayed_pass_rate() };
        let res = &mut self.res;
        let eps = 2e-2 / res.aspect_ratio;
        let top = -1. / res.aspect_ratio;
        let pause = Self::pause_bounds(res.aspect_ratio, p);
        let pause_center = Point::new(pause.center().x, pause.center().y);
        if res.config.interactive
            && !tm.paused()
            && self.pause_rewind.is_none()
            && Judge::get_touches_in(res.camera.viewport.unwrap_or(res.last_vp)).iter().any(|touch| {
                touch.phase == TouchPhase::Started && {
                    let p = touch.position;
                    let mut p = Point::new(p.x, p.y);
                    if self.chart.camera_follows_chart() {
                        let Some(inverse) = self.chart.camera_screen_matrix(res.time, res.aspect_ratio).try_inverse() else {
                            return false;
                        };
                        p = inverse.transform_point(&p);
                    }
                    (pause_center - p).norm() < 0.05
                }
            })
        {
            let t = tm.now() as f32;
            if t - self.pause_first_time > PAUSE_CLICK_INTERVAL && res.config.double_click_to_pause {
                self.pause_first_time = t;
            } else {
                self.pause_first_time = f32::NEG_INFINITY;
                if !self.music.paused() {
                    self.music.pause()?;
                }
                tm.pause();
                #[cfg(target_env = "ohos")]
                miniquad::native::set_interceptor_state(false);
            }
        }
        ui.alpha(res.alpha * self.video_entrance.map_or(1., |(_, hud)| hud), |ui| {
            ui.text("MAGIC BUGFIX TEXT").color(Color::new(0., 0., 0., 0.)).draw();
            if tm.now() as f32 - self.pause_first_time <= PAUSE_CLICK_INTERVAL {
                ui.fill_circle(pause_center.x, pause_center.y, 0.05, Color::new(1., 1., 1., 0.5));
            }

            let margin = 0.03;

            let legacy_aui = !res.info.use_attach_ui_fix.unwrap_or_default();
            let unit_h = if legacy_aui { ui.text("0").measure_using(&PGR_FONT).h } else { 0. };

            // score
            let h = 0.07;
            let score_top = top + eps * 2.2 - (1. - p) * 0.4;
            let score_right = 1. - margin;
            let score = format!(
                "{:07}",
                self.judge
                    .displayed_score(res.config.has_mod(Mods::NO_COMBO_SCORE), res.config.theoretical_score)
            );
            let scale_point = legacy_aui.then(|| {
                let ct = ui.text(&score).size(0.8).measure_using(&PGR_FONT).center();
                (score_right - ct.x, score_top + ct.y)
            });
            self.chart
                .with_element(ui, res, UIElement::Score, scale_point, (score_right, score_top), |ui, c| {
                    ui.text(&score)
                        .pos(score_right, score_top)
                        .anchor(1., 0.)
                        .size(0.8)
                        .color(c)
                        .draw_using(&PGR_FONT);
                    // 准度与「可达最高准确率」上下排，判定详情接在它们下面。
                    let mut info_top = score_top + h;
                    if res.config.show_acc {
                        ui.text(format!("{:05.2}%", self.judge.real_time_accuracy() * 100.))
                            .pos(1. - margin, info_top)
                            .anchor(1., 0.)
                            .size(0.4)
                            .color(Color { a: c.a * 0.7, ..c })
                            .draw_using(&PGR_FONT);
                        info_top += 0.045;
                    }
                    // 练习模式只打区间内的一小段，`num_of_notes` 仍是整张谱，上限会低得
                    // 没有意义（区间外的音符永远「未判定」），所以那里不显示。
                    if res.config.show_max_acc && !res.config.practice_active {
                        ui.text(format!("MAX {:05.2}%", self.judge.max_accuracy() * 100.))
                            .pos(1. - margin, info_top)
                            .anchor(1., 0.)
                            .size(0.4)
                            .color(Color { a: c.a * 0.55, ..c })
                            .draw_using(&PGR_FONT);
                        info_top += 0.045;
                    }
                    if res.config.show_judgement_details {
                        judgement_details::draw(ui, res.config.judge_grading, self.judge.counts(), score_right, info_top, c.a);
                    }
                });

            self.chart.with_element(
                ui,
                res,
                UIElement::Pause,
                legacy_aui.then(|| (pause_center.x, pause_center.y)),
                (pause.x, pause.y),
                |ui, c| {
                    crate::ui::draw_pause_icon(ui, pause, c);
                    if let Some(segment) = pass_rate {
                        pass_rate::draw_hud(ui, segment, pause, c);
                    }
                },
            );
            let displayed_combo = if res.config.show_perfect_combo {
                self.judge.perfect_combo()
            } else {
                self.judge.combo()
            };
            if !res.config.hp_mode && displayed_combo >= 3 {
                if legacy_aui {
                    let combo_top = top + eps * 2. - (1. - p) * 0.4;
                    let btm = self
                        .chart
                        .with_element(ui, res, UIElement::ComboNumber, None, (0., combo_top + unit_h / 2.), |ui, c| {
                            ui.text(displayed_combo.to_string())
                                .pos(0., combo_top)
                                .anchor(0.5, 0.)
                                .color(c)
                                .draw_using(&PGR_FONT)
                                .bottom()
                        });
                    let combo_top = btm + 0.01;
                    self.chart
                        .with_element(ui, res, UIElement::Combo, None, (0., combo_top + unit_h * 0.2), |ui, c| {
                            ui.text(combo_label(&res.config))
                                .pos(0., combo_top)
                                .anchor(0.5, 0.)
                                .size(0.4)
                                .color(c)
                                .draw_using(&PGR_FONT);
                        });
                } else {
                    let combo = displayed_combo.to_string();
                    let ct = ui.text(&combo).size(1.0).measure().center();
                    let combo_y = top + eps * 2. - (1. - p) * 0.4 + ct.y;
                    let btm = self.chart.with_element(ui, res, UIElement::ComboNumber, None, (0., combo_y), |ui, c| {
                        ui.text(&combo)
                            .pos(0., combo_y)
                            .anchor(0.5, 0.5)
                            .size(1.0)
                            .color(c)
                            .draw_using(&PGR_FONT)
                            .bottom()
                    });
                    let ct = ui.text("COMBO").size(0.4).measure().center();
                    let combo_top = btm + 0.01 + ct.y;
                    self.chart.with_element(ui, res, UIElement::Combo, None, (0., combo_top), |ui, c| {
                        ui.text(combo_label(&res.config))
                            .pos(0., combo_top)
                            .anchor(0.5, 0.5)
                            .size(0.4)
                            .color(c)
                            .draw_using(&PGR_FONT);
                    });
                }
            }
            // 判定条独立于 combo 是否显示；位置取屏高的 1/6 处（`-top` 即 ui 空间里的半个屏高）。
            // 可在 设置 → 谱面 里关掉（`item-offset-indicator`）。
            if res.config.offset_indicator {
                draw_offset_indicator(ui, res, self.judge.recent_hits(), top + (-top) / 3.);
            }
            if res.config.show_early_late {
                timing_feedback::draw(ui, res, self.judge.recent_hits(), top);
            }
            if res.config.show_timing_offset {
                timing_feedback::draw_offsets(ui, res, self.judge.recent_hits(), self.judge.mean_offset(), top);
            }
            // 谱面调试叠加层（判定线 / 音符的编号、线高、时间、横向判定范围）。
            if res.config.chart_debug_line || res.config.chart_debug_note {
                debug_overlay(res, &self.chart, ui);
            }
            if res.config.practice_active && res.config.practice.ranges {
                practice_ranges::draw(res, &self.chart, ui, &self.judge.notes);
            }
            if res.config.practice_active && res.config.practice.view.scale < 1. {
                practice_ranges::visible_frame(res, ui);
            }
            // magic to make score visible, refer to phira/src/rate.rs#L219
            ui.text("").draw_using(&PGR_FONT);
            let lf = -1. + margin;
            let bt = -top - eps * 2.8 + (1. - p) * 0.4;
            let scale_point = legacy_aui.then(|| {
                let ct = ui.text(&res.info.name).size(0.5).measure().center();
                (lf + ct.x, bt - ct.y)
            });
            self.chart.with_element(ui, res, UIElement::Name, scale_point, (lf, bt), |ui, c| {
                ui.text(&res.info.name)
                    .pos(lf, bt)
                    .anchor(0., 1.)
                    .size(0.5)
                    .color(c)
                    .max_width(0.8)
                    .draw();
            });

            let scale_point = legacy_aui.then(|| {
                let ct = ui.text(&res.info.level).size(0.5).measure().center();
                (-lf - ct.x, bt - ct.y)
            });
            self.chart.with_element(ui, res, UIElement::Level, scale_point, (-lf, bt), |ui, c| {
                ui.text(&res.info.level).pos(-lf, bt).anchor(1., 1.).size(0.5).color(c).draw();
            });

            let hw = 0.003;
            let height = eps * 1.0;
            let bar_top = top - (1. - p) * 0.4;
            let progress = self.video_progress.unwrap_or_else(|| (res.time / res.track_length).clamp(0., 1.) as f32);
            let dest = progress * 2.;
            let head_x = (-1. + dest - hw).clamp(-1., 1. - hw * 2.);
            self.chart
                .with_element(ui, res, UIElement::Bar, Some((-1., bar_top + height / 2.)), (-1., bar_top + height / 2.), |ui, color| {
                    ui.fill_rect(Rect::new(-1., bar_top, dest, height), semi_white(0.6));
                    ui.fill_rect(Rect::new(head_x, bar_top, hw * 2., height), WHITE);
                });
        });
        Ok(())
    }

    fn debug_overlay(&self, ui: &mut Ui) {
        debug_overlay(&self.res, &self.chart, ui);
    }

    fn overlay_ui(&mut self, ui: &mut Ui, tm: &mut TimeManager) -> Result<()> {
        let failed = self.failure.is_some();
        let flash = self.has_flash_failure();
        let fade = self.failure.as_ref().map_or(1., |failure| failure.controls_alpha(tm.real_time()));
        let c = semi_white(self.res.alpha * fade);
        let res = &mut self.res;
        if tm.paused() {
            let h = 1. / res.aspect_ratio;
            draw_rectangle(-1., -h, 2., h * 2., Color::new(0., 0., 0., 0.6 * fade));
            let o = if self.mode == GameMode::Exercise { -0.3 } else { 0. };
            let buttons = practice::base::pause_buttons(o);
            let no_retry = matches!(self.mode, GameMode::Course);
            let disabled_color = semi_white(res.alpha * 0.4 * fade);
            practice::base::draw_pause_buttons(
                ui,
                buttons,
                [*res.icon_back, *res.icon_retry, *res.icon_resume],
                [c, if no_retry { disabled_color } else { c }, if failed { disabled_color } else { c }],
                !flash,
                false,
            );
            if res.config.interactive && (!flash || fade >= 1.) && !(self.mode == GameMode::Exercise && self.practice_panel.modal(tm.real_time() as f32)) {
                let mut clicked = None;
                for touch in Judge::get_touches_in(res.camera.viewport.unwrap_or(res.last_vp)) {
                    if touch.phase != TouchPhase::Started {
                        continue;
                    }
                    if let Some(index) = buttons.iter().position(|rect| rect.contains(touch.position)) {
                        clicked = Some(index as i32 - 1);
                    }
                }
                if no_retry && clicked == Some(0) || failed && clicked == Some(1) {
                    clicked = None;
                }
                let mut pos = self.music.position();
                if self.mode == GameMode::Exercise {
                    pos = tm.now();
                }
                if clicked.is_some_and(|it| it != -1) && (tm.speed - res.config.speed as f64).abs() > 0.01 {
                    debug!("recreating music");
                    self.music = Self::new_music(res, &self.practice_schedule)?;
                    self.block_audio.reset();
                }
                match clicked {
                    Some(-1) => {
                        self.should_exit = true;
                        #[cfg(target_env = "ohos")]
                        miniquad::native::set_interceptor_state(false);
                    }
                    Some(0) => {
                        self.auto_retry_count = 0;
                        self.rewind_used = 0;
                        self.practice_loops = 0;
                        self.last_practice_accuracy = None;
                        if self.mode == GameMode::Exercise {
                            self.practice_partial = false;
                            res.config.speed = practice::round_speed(&res.config, self.practice_target_speed, 0);
                            res.config.practice_multiplier = res.config.practice.multiplier(res.config.speed);
                            res.windows = res.config.judge_windows();
                            self.music.try_set_playback_rate(res.config.speed as f64);
                        }
                        reset!(self, *res, tm);
                        if self.mode == GameMode::Exercise {
                            let offset = (self.chart.offset + self.info_offset + res.config.offset) as f64;
                            self.judge.advance_to(&mut self.chart, self.exercise_range.start - offset);
                        }
                        #[cfg(target_env = "ohos")]
                        miniquad::native::set_interceptor_state(true);
                    }
                    Some(1) => {
                        if self.mode == GameMode::Exercise && (tm.now() > self.exercise_range.end || tm.now() < self.exercise_range.start) {
                            tm.seek_to(self.exercise_range.start);
                            self.music.seek_to(self.exercise_range.start)?;
                            pos = self.exercise_range.start;
                        }
                        self.music.play()?;
                        res.time -= 3.;
                        let dst = pos - 3.;
                        if dst < 0. {
                            self.music.pause()?;
                            self.state = State::BeforeMusic;
                        } else {
                            self.music.seek_to(dst)?;
                        }
                        let now = tm.now();
                        tm.speed = res.config.speed as _;
                        tm.resume();
                        tm.seek_to(now - 3.);
                        self.pause_rewind = Some(tm.now() - 0.2);
                        #[cfg(target_env = "ohos")]
                        miniquad::native::set_interceptor_state(true);
                    }
                    _ => {}
                }
            }
            if self.mode == GameMode::Exercise && !flash {
                let interactive = !self.practice_panel.modal(tm.real_time() as f32);
                let parent = self.res.last_vp;
                let fitted = self.res.camera.viewport.unwrap_or(parent);
                for touch in ui.ensure_touches() {
                    touch.position = crate::viewport::map_position(touch.position, parent, fitted);
                }
                let action = self.practice_base.render(
                    ui,
                    self.res.config.speed,
                    self.exercise_range.start,
                    self.exercise_range.end,
                    tm.now(),
                    self.offset().min(0.) as f64,
                    self.res.track_length,
                    interactive,
                );
                self.practice_panel.render(
                    ui,
                    tm.real_time() as f32,
                    &self.res.config,
                    self.practice_target_speed,
                    self.practice_combo.unwrap_or((1, self.practice_notes.len())),
                    self.practice_auto,
                    &self.practice_bookmarks,
                    &self.practice_statistics,
                    *self.res.icon_back,
                );
                for touch in ui.ensure_touches() {
                    touch.position = crate::viewport::map_position(touch.position, fitted, parent);
                }
                if let Some(action) = action {
                    self.practice_action(tm, action)?;
                }
            }
        }
        if flash {
            return Ok(());
        }
        if let Some(time) = self.pause_rewind {
            let dt = tm.now() - time;
            let t = 3 - dt.floor() as i32;
            if t <= 0 {
                self.pause_rewind = None;
            } else {
                let a = (1. - dt as f32 / 3.) * 1.;
                let h = 1. / self.res.aspect_ratio;
                draw_rectangle(-1., -h, 2., h * 2., Color::new(0., 0., 0., a));
                ui.text(t.to_string()).anchor(0.5, 0.5).size(1.).color(c).draw();
            }
        }
        // 回溯提示：淡入阶段说明后退了多少秒。
        if self.rewind_notice.is_some() && matches!(self.state, State::Starting) {
            ui.text(tl!("rewind-title", "sec" => format!("{:.1}", self.res.config.rewind_window())))
                .pos(0., 0.)
                .anchor(0.5, 0.5)
                .size(0.7)
                .color(Color { a: 0.85, ..WHITE })
                .draw();
        }
        // 回溯 HUD：无敌倒计时结束后接一段「距上次失误」计时，下方常驻剩余次数。
        if self.res.config.rewind_enabled && self.mode == GameMode::Normal {
            let h = 1. / self.res.aspect_ratio;
            let limit = self.res.config.rewind_limit;
            if self.rewind_notice.is_some() && matches!(self.state, State::Playing) {
                let until = self.judge.rewind_shield_until();
                let remain = until - self.res.time;
                // 放在连击数下方，字号放大。
                if remain > 0. {
                    ui.text(tl!("rewind-shield", "sec" => format!("{remain:.1}")))
                        .pos(0., -h + 0.66)
                        .anchor(0.5, 0.)
                        .size(0.5)
                        .color(Color { a: 0.75, ..WHITE })
                        .draw();
                } else {
                    ui.text(tl!("rewind-since", "sec" => format!("{:.1}", self.res.time - until)))
                        .pos(0., -h + 0.66)
                        .anchor(0.5, 0.)
                        .size(0.5)
                        .color(Color { a: 0.75, ..WHITE })
                        .draw();
                }
            }
            let count = if limit > 0 {
                tl!("rewind-count", "left" => limit.saturating_sub(self.rewind_used).to_string(), "limit" => limit.to_string()).to_string()
            } else {
                tl!("rewind-unlimited").to_string()
            };
            ui.text(count)
                .pos(0., -h + 1.24)
                .anchor(0.5, 0.)
                .size(0.34)
                .color(Color { a: 0.55, ..WHITE })
                .draw();
        }
        let touch_size = self.res.config.touch_point_size;
        let touch_alpha = self.res.config.touch_point_alpha;
        if self.res.config.touch_debug {
            // 颜色可调；透明度与半径和回放触点共用同一组配置。
            let color = Color {
                a: touch_alpha,
                ..Color::from_hex_rgb(self.res.config.touch_point_color)
            };
            for touch in Judge::get_touches_in(self.res.camera.viewport.unwrap_or(self.res.last_vp)) {
                ui.fill_circle(touch.position.x, touch.position.y, touch_size, color);
            }
        }
        for pos in &self.touch_points {
            ui.fill_circle(pos.0, pos.1, touch_size, Color { a: touch_alpha, ..BLUE });
        }
        Ok(())
    }

    fn interactive(res: &Resource, state: &State) -> bool {
        res.config.interactive && matches!(state, State::Playing)
    }

    fn has_flash_failure(&self) -> bool {
        self.failure.as_ref().is_some_and(failure::Failure::is_flash)
    }

    fn update_failure(&mut self, tm: &mut TimeManager) -> Result<()> {
        let Some(failure) = &self.failure else { return Ok(()) };
        let now = tm.real_time();
        self.pending_music_rate = None;
        if let Some(factor) = failure.slowdown_factor(now) {
            let speed = self.res.config.speed as f64 * factor;
            if (tm.speed - speed).abs() > 1e-6 {
                let time = tm.now();
                tm.speed = speed;
                tm.seek_to(time);
            }
            self.music.try_set_playback_rate(speed.max(0.01));
        } else if !tm.paused() {
            self.music.pause()?;
            tm.pause();
            self.block_audio.suspend(&mut self.music);
        } else if failure.controls_alpha(now) >= 1. && self.res.config.auto_retry as u32 > self.auto_retry_count {
            let target = (tm.now() - self.res.config.retry_lead as f64).max(0.);
            self.auto_retry_count += 1;
            self.retry_from = (target > 0.).then_some(target);
            let res = &mut self.res;
            reset!(self, *res, tm);
        }
        Ok(())
    }

    /// 失误回溯：持续记录判定快照，并在检测到失误时把整局回滚到若干秒之前。
    ///
    /// `before` 是这一帧更新判定之前各档判定的计数，用于识别「本帧新增的失误」。
    /// 返回 `true` 表示本帧已经整局重置，调用方应当立刻结束更新。
    fn update_rewind(&mut self, tm: &mut TimeManager, before: [u32; 8]) -> Result<bool> {
        // 先拷出需要的配置：后面的采样需要 &mut self，不能长期持有 config 借用。
        let enabled = self.res.config.rewind_enabled;
        let trigger = self.res.config.rewind_mode();
        let limit = self.res.config.rewind_limit;
        let hp_mode = self.res.config.hp_mode;
        if !enabled || self.mode != GameMode::Normal || tm.paused() || self.pause_rewind.is_some() {
            return Ok(false);
        }
        // 延迟回溯：失误后先照常打，到点再回滚；落点仍按失误那一刻算。
        // 延迟按真实秒数计（`speed` 倍速下谱面时间走得更快），与设置里的说明一致。
        if let Some(at) = self.rewind_armed {
            if self.failure.is_some() {
                // 已经进入失败结算（血条归零档），这次回溯作废，不把玩家「救活」。
                self.rewind_armed = None;
                return Ok(false);
            }
            let delay = self.res.config.rewind_delay_time() * self.res.config.speed.max(0.1) as f64;
            if self.res.time - at >= delay {
                self.rewind_armed = None;
                self.begin_rewind(tm, Some(at))?;
                return Ok(true);
            }
            return Ok(false);
        }
        if matches!(self.state, State::Playing | State::BeforeMusic) {
            self.capture_rewind_snapshot();
        }
        if !matches!(self.state, State::Playing) || self.failure.is_some() {
            return Ok(false);
        }
        // 无敌时间内不再回溯，否则同一次失误会被反复回滚。
        if self.judge.rewind_shielded(self.res.time) {
            return Ok(false);
        }
        if limit > 0 && self.rewind_used >= limit {
            return Ok(false);
        }
        let after = self.judge.counts();
        let triggered = match trigger {
            // 0：血条归零。没有血条时这一档没有意义。
            0 => hp_mode && self.judge.hp() <= 0.,
            1 => {
                after[Judgement::Bad as usize] > before[Judgement::Bad as usize]
                    || after[Judgement::Miss as usize] > before[Judgement::Miss as usize]
            }
            _ => (0..8usize).any(|grade| {
                grade != Judgement::Perfect as usize && grade != Judgement::PerfectPlus as usize && after[grade] > before[grade]
            }),
        };
        // 血条档（0）看的是血量，不涉及判定；其余档只认「到点该打却没打中」的音符。
        if !triggered || (trigger != 0 && !self.rewind_mistake_due()) {
            return Ok(false);
        }
        if self.res.config.rewind_delay_time() > 0. {
            // 先记下失误时刻，延迟结束再由上面的分支回溯。
            self.rewind_armed = Some(self.res.time);
            return Ok(false);
        }
        self.begin_rewind(tm, None)?;
        Ok(true)
    }

    /// 本帧新增的判定里，是否有算作失误的一条。
    ///
    /// 只要不是 Perfect / Perfect+ 就算：提前乱点出来的 Bad 同样算失误
    /// （点都点下去了，判定线上就是打错了）。
    fn rewind_mistake_due(&self) -> bool {
        let judgements = self.judge.judgements.borrow();
        let Some(new) = judgements.get(self.rewind_mark..) else {
            return false;
        };
        // 无敌期里被改判成 Perfect 的 Hold：玩家其实没有按住，尾判必然失败。
        // 这种失败不再算失误，否则会「回溯 → 同一个 Hold 又漏 → 再回溯」无限循环。
        let shielded_until = self.judge.rewind_shield_until();
        new.iter().any(|&(_, line, id, judgement, _, head)| {
            let due = judgement
                .ok()
                .or(head)
                .is_some_and(|grade| !matches!(grade, Judgement::Perfect | Judgement::PerfectPlus));
            if !due {
                return false;
            }
            let shielded_hold = self
                .chart
                .lines
                .get(line as usize)
                .and_then(|line| line.notes.get(id as usize))
                .is_some_and(|note| matches!(note.kind, NoteKind::Hold { .. }) && note.time < shielded_until);
            !shielded_hold
        })
    }

    /// 回溯落点是否安全：不能落在 Hold 体内（否则那个 Hold 会被整段跳过），
    /// 也不能紧贴着下一个音符（落地就得马上打）。
    fn rewind_landing_ok(&self, t: f64) -> bool {
        self.chart.lines.iter().all(|line| {
            line.notes.iter().all(|note| {
                if note.fake {
                    return true;
                }
                match &note.kind {
                    NoteKind::Hold { end_time, .. } => {
                        // 不能落在 Hold 体内；也不能紧贴 Hold 头（手指已经按在屏幕上时接不住）。
                        !(note.time <= t + 1e-6 && *end_time >= t - 1e-6) && (note.time >= t + 0.18 || note.time <= t - 0.05)
                    }
                    _ => note.time <= t - 0.05 || note.time >= t + 0.18,
                }
            })
        })
    }

    /// 执行一次回溯：判定与血条恢复到 `rewind_seconds` 之前，并给一段无敌时间。
    fn begin_rewind(&mut self, tm: &mut TimeManager, at: Option<f64>) -> Result<()> {
        let window = self.res.config.rewind_window();
        // 无敌时长按真实秒数计：谱面时间在 speed 倍速下走得更快。
        let shield = self.res.config.rewind_shield() * self.res.config.speed.max(0.1) as f64;
        // 快照与 `res.time` 同一口径，音频 / 时钟用音乐时间，两者相差一个 offset。
        let offset = self.offset() as f64;
        let target = (at.unwrap_or(self.res.time) - window).max(0.);
        // 优先挑落点安全的快照，最多再往回多找 1 秒。
        let mut picked: Option<RewindSnapshot> = None;
        for snapshot in self.rewind_snapshots.iter().rev() {
            if snapshot.time > target + 1e-6 {
                continue;
            }
            // 落点不安全（落在 Hold 体内、或紧贴下一个音符）就继续往更早的快照找。
            // 原来只在目标前 1 秒内找，找不到就退回「最新的那份」——一旦落进 Hold 体内，
            // `advance_to` 会把那个 Hold 直接标成已判定，它的尾判永远不会结算，
            // 判定总数就永久少几个（最高连击也就到不了满）。
            if self.rewind_landing_ok(snapshot.time) {
                picked = Some(snapshot.clone());
                break;
            }
        }
        // 一个安全落点都没有（例如整段都是 Hold 时）才退回最早的一份——那时它通常在
        // 所有 Hold 之前，仍不会切掉尾判。记录还没铺满回溯窗口时同理，不会整局重开。
        let snapshot = picked.or_else(|| self.rewind_snapshots.front().cloned());
        let pending = snapshot.map(|snapshot| RewindPending {
            shield,
            snapshot,
        });
        self.retry_from = pending.as_ref().and_then(|pending| {
            // 落点 0 由「从头开始」承担，不需要断点续练。
            (pending.snapshot.time > 0.).then(|| (pending.snapshot.time + offset).max(0.))
        });
        self.rewind_used += 1;
        // 只保留落点之前的历史：连续失误时才能继续往回退，
        // 而不是每次都被清空后落回同一个位置。
        if let Some(pending) = &pending {
            let landing = pending.snapshot.time;
            self.rewind_snapshots.retain(|snapshot| snapshot.time < landing);
        }
        let history = std::mem::take(&mut self.rewind_snapshots);
        // 录像不清零：回溯相当于在录像里往回 seek，只丢掉落点之后的旧事件。
        if let Some(pending) = &pending {
            self.judge.keep_recording_after_rewind(pending.snapshot.time);
        }
        let res = &mut self.res;
        reset!(self, *res, tm);
        // `reset!` 会清空快照与待落地的快照，这里把两者放回去。
        self.rewind_snapshots = history;
        self.rewind_notice = Some(tm.real_time());
        // 点「继续」时暂停菜单会起一段 3-2-1 倒计时（`pause_rewind`：期间画面全黑、
        // 不跑判定，但时钟照走）。回溯会自己重新起播，必须把它清掉，否则倒计时按
        // 旧时钟算，会多黑屏好几秒，而且无敌时间在这段黑屏里就耗完了。
        self.pause_rewind = None;
        match pending {
            // 有落点：直接跳过去开始播放，不再走 Starting/BeforeMusic。
            // 那两步会重新淡入、并且对音频重复 seek，移动端上能卡好几秒，
            // 无敌和画面都被白白浪费掉。
            Some(pending) => {
                let landing = pending.snapshot.time;
                self.retry_from = None;
                tm.seek_to(landing + offset);
                self.music.seek_to(landing + offset)?;
                // 断点续练：判定只能向前跳，这里正好是从头快进到落点。
                self.judge.advance_to(&mut self.chart, landing);
                self.judge.restore_rewind(&pending.snapshot);
                // 此刻已经开始播放，无敌从现在起算。
                self.judge.set_rewind_shield(landing + pending.shield);
                if self.mode == GameMode::Exercise {
                    self.practice_partial = landing > self.exercise_range.start + 1e-6;
                }
                self.pass_rate.start_at(landing);
                self.state = State::Playing;
                self.res.alpha = 1.;
                if !tm.paused() {
                    self.music.play()?;
                }
            }
            None => {
                self.rewind_pending = None;
                self.res.alpha = 0.;
            }
        }
        Ok(())
    }

    /// 按固定节奏（0.2 秒）给判定器拍快照，只保留回溯窗口内的最近若干份。
    fn capture_rewind_snapshot(&mut self) {
        let time = self.res.time;
        let span = self.res.config.rewind_window() + 5.;
        if self
            .rewind_snapshots
            .back()
            .map_or(true, |snapshot| time - snapshot.time >= 0.2)
        {
            let snapshot = self.judge.rewind_snapshot(time);
            self.rewind_snapshots.push_back(snapshot);
            while self.rewind_snapshots.len() > 96 {
                self.rewind_snapshots.pop_front();
            }
        }
        while self
            .rewind_snapshots
            .front()
            .is_some_and(|snapshot| time - snapshot.time > span)
        {
            self.rewind_snapshots.pop_front();
        }
    }

    pub fn offset(&self) -> f32 {
        self.chart.offset + self.res.config.offset + self.info_offset
    }

    fn live_input_delay(&self) -> f64 {
        if self.mode == GameMode::View || self.res.config.autoplay() {
            0.
        } else {
            self.res.config.input_latency_chart_seconds()
        }
    }

    fn ending_start_time(&self) -> f64 {
        self.res.track_length + WAIT_TIME + self.live_input_delay()
    }

    /// Offline export owns its clock and never enters the interactive scene lifecycle.
    pub fn set_video_frame(&mut self, time: f64, opacity: f32, delta: f32) {
        self.state = State::Playing;
        self.video_entrance = None;
        self.video_progress = None;
        self.res.time = time;
        self.res.alpha = opacity.clamp(0., 1.);
        self.set_replay_frame_delta(delta);
    }

    /// Offline entrance presentation does not advance music, judgement or scene state.
    /// The real chart and its attached HUD reach their normal geometry at one.
    pub fn set_video_entrance(&mut self, playfield: f32, hud: f32) {
        self.video_entrance = Some((playfield.clamp(0., 1.), hud.clamp(0., 1.)));
    }

    /// Export HUD progress follows the visible music interval, independently
    /// of chart offsets and judgement time.
    pub fn set_video_progress(&mut self, progress: f32) {
        self.video_progress = Some(progress.clamp(0., 1.));
    }

    /// Drop the displayed interpolation when the replay seeks.
    pub fn reset_life_display(&mut self) {
        self.life_bar.reset();
    }

    /// 回放 / 观战专用：按调用方已设置好的 `res.time` 刷新谱面动画、特效与判定线颜色。
    ///
    /// 不推进状态机、不处理输入判定（判定由回放器自行 `judge.commit`）。
    pub fn tick_replay(&mut self) {
        let counts = self.judge.counts();
        self.res.judge_line_color = if self.res.config.ap_fc_indicator {
            match crate::judge::combo_state(&counts) {
                0 => self.res.res_pack.info.color_perfect(),
                1 => self.res.res_pack.info.color_good(),
                _ => WHITE,
            }
        } else {
            WHITE
        };
        self.res.judge_line_color.a *= self.res.alpha;
        self.chart.update(&mut self.res);
        for e in &mut self.effects {
            e.update(&self.res);
        }
    }

    /// Replay transport can freeze effects while paused or after a discontinuous seek.
    pub fn set_replay_frame_delta(&mut self, delta: f32) {
        self.replay_frame_delta = Some(delta.max(0.));
    }

    /// Recorded contacts use the same animated coverage and sticky blocking as
    /// live input. Hiding the replay's finger markers must not disable this.
    pub fn update_replay_block_touches(&mut self, touches: &[(u64, Vec2)]) {
        self.judge.blocked_finger_ids.retain(|id| touches.iter().any(|p| p.0 == *id));
        self.chart.blocked_touches.clear();
        if !self.chart.has_block_areas() || touches.is_empty() {
            return;
        }
        if touches.iter().any(|(id, _)| !self.judge.blocked_finger_ids.contains(id)) {
            self.chart.prepare_rpe_input_time(self.res.time);
            self.chart.update_block_input(&self.res, self.res.time);
        }
        for &(id, position) in touches {
            let position = vec2(if self.res.config.flip_x() { -position.x } else { position.x }, position.y);
            let Some(position) = self.chart.unproject_touch(position, self.res.time, self.res.aspect_ratio) else {
                continue;
            };
            let point = Vector::new(position.x, -position.y);
            if self.judge.blocked_finger_ids.contains(&id) || self.chart.touch_blocked(point, self.res.time, self.res.aspect_ratio) {
                self.judge.blocked_finger_ids.insert(id);
                self.chart.blocked_touches.push((id, point));
            }
        }
    }

    pub fn sync_replay_block_audio(&mut self, playing: bool) {
        if playing {
            self.block_audio.sync(
                &mut self.music,
                (!self.res.config.block_area_simple || !self.chart.next_block_areas.is_empty()) && !self.chart.blocked_touches.is_empty(),
            );
        } else {
            self.block_audio.suspend(&mut self.music);
        }
    }

    fn tweak_offset(&mut self, ui: &mut Ui, ita: bool) {
        let labels = OffsetPanelLabels {
            adjust_offset: tl!("adjust-offset"),
            auto_offset: tl!("auto-offset-btn"),
            analysis_prompt: tl!("analysis-prompt"),
            analysis_computing: tl!("analysis-computing"),
            cancel: tl!("offset-cancel"),
            reset: tl!("offset-reset"),
            save: tl!("offset-save"),
        };
        match self.offset_analysis.render(ui, &self.chart, &mut self.info_offset, ita, &labels) {
            Some(OffsetPanelAction::Cancel) => self.next_scene = Some(NextScene::PopWithResult(Box::new(None::<f32>))),
            Some(OffsetPanelAction::Reset) => self.info_offset = 0.,
            Some(OffsetPanelAction::Save(offset)) => self.next_scene = Some(NextScene::PopWithResult(Box::new(Some(offset)))),
            None => {}
        }
    }
    pub fn get_avg_fps(&self) -> Option<f32> {
        if self.fps_frame_count > 0 && self.fps_total_time > 0.0 {
            Some(self.fps_frame_count as f32 / self.fps_total_time as f32)
        } else {
            None
        }
    }

    fn implicit_msaa_eligible(chart: &Chart, res: &Resource) -> bool {
        // Disabled blocks read only masks/noise; their scene snapshot is in the
        // active overlay after final resolve. Glyph/Paint/video may observe or
        // switch the target mid-chart; debug labels also upload glyphs. Paired
        // outputs follow the final resolve and swap as verified input/output
        // pairs, with an explicit-MSAA fallback if either allocation fails.
        #[cfg(feature = "video")]
        if !chart.extra.videos.is_empty() {
            return false;
        }
        !res.config.chart_debug
            && chart
                .lines
                .iter()
                .all(|line| matches!(line.kind, JudgeLineKind::Normal | JudgeLineKind::Texture(..) | JudgeLineKind::TextureGif(..)))
    }
}

impl Scene for GameScene {
    fn enter(&mut self, tm: &mut TimeManager, target: Option<RenderTarget>) -> Result<()> {
        tracing::info!("game entry begins");
        // A results overlay owns lifecycle callbacks while this scene is hidden.
        // Recover its interrupted stream before enqueueing reset/new-player
        // commands, which otherwise can wait forever for an audio callback.
        self.res.audio.recover_if_needed()?;
        #[cfg(target_arch = "wasm32")]
        on_game_start();
        #[cfg(target_env = "ohos")]
        miniquad::native::set_interceptor_state(true);
        if self.practice_tools_return {
            self.practice_tools_return = false;
            self.practice_panel.suspend(tm.real_time() as f32);
            self.res.camera.render_target = target;
            self.res.invalidate_render_surface();
            tm.speed = self.res.config.speed as f64;
            tm.adjust_time = self.res.config.adjust_time;
            tm.seek_to(self.practice_tools_position);
            tm.pause();
            self.music.pause()?;
            self.music.seek_to(self.practice_tools_position.max(0.))?;
            return Ok(());
        }
        // Loading already created the first renderer; recreate on re-entry.
        if self.entered {
            self.music = Self::new_music(&mut self.res, &self.practice_schedule)?;
            self.res.invalidate_render_surface();
        }
        self.res.camera.render_target = target;
        tm.speed = self.res.config.speed as _;
        tm.adjust_time = self.res.config.adjust_time;
        reset!(self, self.res, tm);
        if self.mode == GameMode::PassRate {
            tm.pause();
        }
        set_camera(&self.res.camera);
        self.first_in = true;
        self.entered = true;
        self.rendered_first_frame = false;
        self.paused_before_background = None;
        tracing::info!("game entry complete");
        Ok(())
    }

    fn on_result(&mut self, tm: &mut TimeManager, result: Box<dyn Any>) -> Result<()> {
        if let Some(offset) = result.downcast_ref::<RetryOffset>() {
            self.res.config.offset = offset.0;
            return Ok(());
        }
        if let Ok(selection) = result.downcast::<practice::tools::Selection>() {
            let start = (selection.start + self.offset() as f64).clamp(self.offset().min(0.) as f64, self.res.track_length - 0.05);
            let end = (selection.end + self.offset() as f64).clamp(start + 0.05, self.res.track_length);
            self.exercise_range = start..end;
            self.practice_combo = None;
            self.practice_range_changed(tm)?;
            self.practice_tools_position = start;
        }
        Ok(())
    }
    fn pause(&mut self, tm: &mut TimeManager) -> Result<()> {
        if let Some(editor) = &mut self.pass_rate_editor {
            editor.suspend();
        }
        self.background_pause(tm)?;
        #[cfg(target_env = "ohos")]
        miniquad::native::set_interceptor_state(false);
        Ok(())
    }

    fn resume(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.foreground_resume(tm);
        Ok(())
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        if let Some(editor) = &mut self.pass_rate_editor {
            if editor.playing {
                editor.seek_preview(self.music.position());
                if editor.preview_ended() {
                    editor.playing = false;
                    self.music.pause()?;
                }
            }
            self.res.time = (editor.time() - f64::from(self.chart.offset + self.info_offset)).max(0.);
            self.res.alpha = 1.;
            self.tick_replay();
            return Ok(());
        }
        if self.has_flash_failure() {
            return self.update_failure(tm);
        }
        if let Some(rate) = self.pending_music_rate {
            if self.music.try_set_playback_rate(rate) {
                self.pending_music_rate = None;
            }
        }
        self.offset_analysis
            .update(&self.chart, &self.res, self.info_offset, tm.real_time() as f32);

        self.res.audio.recover_if_needed()?;
        if self.mode == GameMode::Exercise && !tm.paused() && matches!(self.state, State::Playing) && self.practice_tool_touches.len() < 100_000 {
            let time = tm.now() - self.offset() as f64;
            for touch in Judge::get_touches_in(self.res.camera.viewport.unwrap_or(self.res.last_vp)) {
                let phase = match touch.phase {
                    TouchPhase::Started => 0,
                    TouchPhase::Moved | TouchPhase::Stationary => 1,
                    TouchPhase::Ended => 2,
                    TouchPhase::Cancelled => 3,
                };
                self.practice_tool_touches.push(practice::tools::TouchSample {
                    time,
                    id: touch.id,
                    phase,
                    x: touch.position.x,
                    y: touch.position.y,
                });
            }
        }
        if matches!(self.state, State::Playing) {
            tm.update(self.music.position());
        }
        if self.mode == GameMode::Exercise && tm.now() > self.exercise_range.end + self.live_input_delay() && !tm.paused() {
            // Resolve the final frame before resetting. A frame that crosses
            // the boundary must not drop its last Miss or Hold judgement.
            let cutoff = self.exercise_range.end - self.offset() as f64 + 1e-6;
            self.res.time = cutoff + self.live_input_delay();
            self.chart.update(&mut self.res);
            self.judge.update(&mut self.res, &mut self.chart, &mut self.bad_notes);
            self.judge
                .finish_practice_round(&mut self.chart, cutoff, self.res.config.hold_tail_judge);
            self.last_practice_accuracy = Some(self.judge.real_time_accuracy());
            let counts = self.judge.counts();
            let played = counts.iter().sum::<u32>();
            if !self.practice_partial && played != 0 {
                let accuracy = self.judge.real_time_accuracy();
                let result = self.judge.result(self.res.config.has_mod(Mods::NO_COMBO_SCORE));
                let score = if self.res.config.has_mod(Mods::NO_COMBO_SCORE) {
                    accuracy * 1_000_000.
                } else {
                    accuracy * 900_000. + result.max_combo as f64 / played as f64 * 100_000.
                };
                self.practice_statistics.push(Round {
                    speed: self.res.config.speed,
                    accuracy,
                    counts,
                    score: score.round() as u32,
                });
            }
            self.practice_last_events = self.practice_events();
            self.practice_last_touches = std::mem::take(&mut self.practice_tool_touches);
            let partial = self.practice_partial;
            self.practice_progress
                .finish(&self.res.config.practice.adaptive, self.judge.real_time_accuracy(), counts, partial);
            self.practice_partial = false;
            // A partial round must not advance the speed ramp.
            if !partial {
                self.practice_loops += 1;
            }
            let state = self.state.clone();
            reset!(self, self.res, tm);
            self.state = state;
            // 变速练习：每完成一圈提升一档速度并封顶在正常速度；谱面与音频同步变速。
            if self.res.config.practice_ramp || self.res.config.practice.adaptive.enabled {
                let speed = self.practice_speed();
                self.res.config.speed = speed;
                tm.speed = speed as f64;
                self.music.try_set_playback_rate(speed as f64);
                self.res.config.practice_multiplier = self.res.config.practice.multiplier(speed);
                self.res.windows = self.res.config.judge_windows();
            }
            let start = self.exercise_range.start - self.offset() as f64;
            self.judge.advance_to(&mut self.chart, start);
            tm.seek_to(self.exercise_range.start);
            if self.practice_auto {
                // reset! already resumes the clock; resuming twice panics.
                self.music.seek_to(self.exercise_range.start.max(0.))?;
                self.music.play()?;
            } else {
                tm.pause();
                self.music.pause()?;
            }
            #[cfg(target_env = "ohos")]
            miniquad::native::set_interceptor_state(false);
        }
        let offset = self.offset();
        let time = tm.now();
        let mut course_finished = false;
        // Capture the last Playing frame even when it transitions to Ending,
        // but never record ending/UI touches or the clamped fade-out clock.
        let capture_replay = !tm.paused() && self.pause_rewind.is_none() && matches!(self.state, State::BeforeMusic | State::Playing);
        let time = match self.state {
            State::Starting => {
                if time >= Self::BEFORE_TIME || self.rewind_pending.is_some() {
                    self.res.alpha = 1.;
                    self.state = State::BeforeMusic;
                    tm.reset();
                    let mut start = if self.mode == GameMode::Exercise {
                        self.exercise_range.start
                    } else {
                        offset.min(0.) as f64
                    };
                    let retry = self.retry_from.take();
                    if let Some(target) = retry {
                        start = target;
                    }
                    tm.seek_to(start);
                    if self.mode == GameMode::Exercise {
                        // Continuing from a retry lead is a partial round unless it
                        // lands exactly on the segment start. A normal start must
                        // clear a partial flag left by an earlier seek.
                        self.practice_partial = retry.is_some() && start > self.exercise_range.start + 1e-6;
                    }
                    if retry.is_some() {
                        self.pass_rate.start_at(start);
                        // 断点续练：判定只能向前跳，这里正好是从头快进到目标时刻。
                        self.music.seek_to(start)?;
                        // 回溯快照用的是判定时间轴（`res.time`），与音乐时间差一个 offset。
                        let judge_start = self.rewind_pending.as_ref().map_or(start, |pending| pending.snapshot.time);
                        self.judge.advance_to(&mut self.chart, judge_start);
                    }
                    if let Some(pending) = self.rewind_pending.take() {
                        // 判定与血条回滚到失误之前，然后接上无敌时间。
                        self.judge.restore_rewind(&pending.snapshot);
                        // 无敌从真正开始播放时起算，不把淡入/等待时间算进去。
                        self.shield_pending = Some(pending.shield);
                    }
                    self.last_update_time = tm.real_time();
                    if self.first_in && self.mode == GameMode::Exercise {
                        tm.pause();
                        self.first_in = false;
                    }
                    tm.now()
                } else {
                    #[cfg(target_os = "windows")]
                    {
                        // wtf bro. why must particles exist on Windows?
                        let emitter_config = self.res.emitter.emitter.config.clone();
                        let emitter_square_config = self.res.emitter.emitter_square.config.clone();
                        self.res.emitter.emitter.config.size = 0.0;
                        self.res.emitter.emitter_square.config.size = 0.0;
                        self.res.emitter.emitter.emit(vec2(0.0, 0.0), 1);
                        self.res.emitter.emitter_square.emit(vec2(0.0, 0.0), 1);
                        self.res.emitter.emitter.config = emitter_config;
                        self.res.emitter.emitter_square.config = emitter_square_config;
                    }
                    self.res.alpha = (1. - (1. - time / Self::BEFORE_TIME).powi(3)) as f32;
                    if self.mode == GameMode::Exercise {
                        self.exercise_range.start
                    } else {
                        offset as f64
                    }
                }
            }
            State::BeforeMusic => {
                if time >= 0.0 {
                    self.music.seek_to(time)?;
                    if !tm.paused() {
                        self.music.play()?;
                    }
                    if let Some(shield) = self.shield_pending.take() {
                        self.judge.set_rewind_shield(time + shield);
                    }
                    self.state = State::Playing;
                }
                time
            }
            State::Playing => {
                if time > self.ending_start_time() && self.failure.is_none() {
                    self.state = State::Ending;
                    #[cfg(target_env = "ohos")]
                    miniquad::native::set_interceptor_state(false);
                }
                time
            }
            State::Ending => {
                let t = time - self.ending_start_time();
                course_finished = self.mode == GameMode::Course && t >= AFTER_TIME + 0.3;
                if t >= AFTER_TIME + 0.3 && self.mode != GameMode::Course {
                    self.pass_rate.finish();
                    let result = self.judge.result(self.res.config.has_mod(Mods::NO_COMBO_SCORE));
                    // 续练可能跳过一部分音符，血条模式需要完整判完谱面才计成绩。
                    let complete_life_run = !self.res.config.hp_mode || result.counts.iter().sum::<u32>() == result.num_of_notes;
                    let record_data = if self.mode == GameMode::Normal
                        && complete_life_run
                        && self.upload_fn.is_some()
                        && self.res.config.is_official_play(self.res.config.mods)
                    {
                        self.res.info.id.map(|chart| UploadScore {
                            chart,
                            perfect: (result.counts[0] + result.counts[4]) as i32,
                            good: result.counts[1] as i32,
                            bad: result.counts[2] as i32,
                            miss: result.counts[3] as i32,
                            max_combo: result.max_combo as i32,
                            mods: self.res.config.mods.bits(),
                            notes: result.num_of_notes as i32,
                            speed: self.res.config.speed,
                            std: result.std,
                            score: result.score as i32,
                            accuracy: result.accuracy as f32,
                            full_combo: result.max_combo == result.num_of_notes,
                            note_count: result.num_of_notes as i32,
                        })
                    } else {
                        None
                    };
                    // Every finished play is eligible for the local history and
                    // replay; only the PB/upload gate below is restricted.
                    let history_record = SimpleRecord {
                        score: result.score as _,
                        accuracy: result.accuracy as _,
                        full_combo: result.max_combo == result.num_of_notes,
                        max_combo: result.max_combo,
                        num_of_notes: result.num_of_notes,
                        // Perfect+ 并入 Perfect，让历史记录保持官方那套 4 档。
                        counts: [result.counts[0] + result.counts[4], result.counts[1], result.counts[2], result.counts[3]],
                        grade_counts: Some(result.counts),
                        grading: Some(result.grading),
                        hist: result.hist.to_vec(),
                        std: result.std,
                    };
                    let record = if !complete_life_run
                        || self.res.config.mods.intersects(Mods::UNRATED)
                        || self.res.config.speed < 1.0 - 1e-3
                        // 失误回溯与自动游玩同性质：不上传，也不计入最佳成绩。
                        || self.res.config.rewind_enabled
                    {
                        None
                    } else {
                        Some(history_record.clone())
                    };
                    self.next_scene = match self.mode {
                        GameMode::Normal | GameMode::View => {
                            let historic_best = self.player.as_ref().map_or(0, |it| it.historic_best);
                            if let Some(f) = &self.save_fn {
                                f(history_record.clone(), record.is_some())?;
                            }
                            if let Some(new_rec) = &record {
                                if let Some(best) = &mut self.best_record {
                                    if !new_rec.grading.is_some_and(|g| g.detailed) {
                                        best.update(new_rec);
                                    }
                                } else if !new_rec.grading.is_some_and(|g| g.detailed) {
                                    self.best_record = record.clone();
                                }
                                if let Some(best) = &self.best_record {
                                    if let Some(player) = &mut self.player {
                                        player.historic_best = player.historic_best.max(best.score as _);
                                    }
                                }
                            }
                            Some(NextScene::Overlay(Box::new(EndingScene::new(
                                self.ending_background.clone(),
                                self.res.illustration.clone(),
                                self.res.player.clone(),
                                self.res.icons.clone(),
                                self.res.icon_retry.clone(),
                                self.res.icon_proceed.clone(),
                                self.res.mod_icons.clone(),
                                self.res.info.clone(),
                                self.judge.result(self.res.config.has_mod(Mods::NO_COMBO_SCORE)),
                                &self.res.config,
                                self.res.res_pack.ending.clone(),
                                self.upload_fn.as_ref().map(Arc::clone),
                                self.player.as_ref().map(|it| it.rks),
                                historic_best,
                                record_data,
                                self.best_record.clone(),
                                if self.res.config.show_avg_fps { self.get_avg_fps() } else { None },
                            )?)))
                        }
                        GameMode::Course => unreachable!(),
                        GameMode::TweakOffset => Some(NextScene::PopWithResult(Box::new(None::<f32>))),
                        GameMode::Exercise | GameMode::PassRate => None,
                    };
                }
                self.res.alpha = (1. - (t / AFTER_TIME).min(1.).powi(2)) as f32;
                self.res.track_length
            }
        };
        let music_time = time;
        let time = (time - offset as f64).max(0.);
        self.res.time = time;
        let rewind_before = self.judge.counts();
        if !tm.paused() && self.pause_rewind.is_none() && self.mode != GameMode::View {
            let from = self.judge.judgements.borrow().len();
            self.rewind_mark = from;
            self.judge.update(&mut self.res, &mut self.chart, &mut self.bad_notes);
            if self.pass_rate.recording() && self.failure.is_none() && matches!(self.state, State::BeforeMusic | State::Playing | State::Ending) {
                self.pass_rate.advance(music_time.min(self.res.track_length));
                let authored_offset = f64::from(self.chart.offset + self.info_offset);
                for &(_, line, note, judgement, _, head) in self.judge.judgements.borrow().iter().skip(from) {
                    if let Some(grade) = judgement.ok().or(head) {
                        let note_time = self.chart.lines[line as usize].notes[note as usize].time;
                        self.pass_rate.mark(note_time + authored_offset, grade);
                    }
                }
            }
        } else {
            self.judge.observe_paused_input();
            // Pause hides hover and suspends the filter, while release events
            // still clear the finger's blocked state.
            self.chart.blocked_touches.clear();
        }
        // 失误回溯会整局重置并回到若干秒之前，这一帧剩下的流程都不能再跑。
        if self.update_rewind(tm, rewind_before)? {
            return Ok(());
        }
        if tm.paused() || self.pause_rewind.is_some() {
            self.block_audio.suspend(&mut self.music);
        } else {
            self.block_audio.sync(
                &mut self.music,
                (!self.res.config.block_area_simple || !self.chart.next_block_areas.is_empty())
                    && matches!(self.state, State::Playing)
                    && !self.chart.blocked_touches.is_empty(),
            );
        }
        self.judge.set_recording_active(capture_replay);
        // The suspended hook may close already-recorded fingers released in
        // a pause, but cannot add menu touches or clamped ending frames.
        if let Some(update) = &mut self.update_fn {
            update(self.res.time, &mut self.res, &mut self.judge);
        }
        let counts = self.judge.counts();
        self.res.judge_line_color = if self.res.config.ap_fc_indicator {
            match crate::judge::combo_state(&counts) {
                0 => self.res.res_pack.info.color_perfect(),
                1 => self.res.res_pack.info.color_good(),
                _ => WHITE,
            }
        } else {
            WHITE
        };
        let empty_life = self.res.config.hp_mode && self.judge.hp() <= 0.;
        // The final update can still judge a note. Carry the resulting LIFE
        // forward only if the chart actually survived that update.
        if course_finished && !empty_life {
            self.next_scene = Some(NextScene::PopWithResult(Box::new(crate::course::StageResult {
                play: self.judge.result(true),
                life: self.judge.course_life(),
            })));
        }
        let failed = match self.state {
            State::Playing => {
                // 回溯后的无敌时间内不结算任何失败条件。
                !self.judge.rewind_shielded(self.res.time)
                    && (empty_life
                        || self.res.config.mods.contains(Mods::INSTANT_DEATH_AP)
                            && counts[1] + counts[2] + counts[3] + counts[5] + counts[6] + counts[7] > 0
                        || self.res.config.mods.contains(Mods::INSTANT_DEATH_FC) && counts[2] + counts[3] > 0)
            }
            // Judgements may still be applied in the first frames of the ending.
            State::Ending => empty_life,
            _ => false,
        };
        if failed && self.failure.is_none() && !self.res.config.mods.contains(Mods::NO_FAIL) {
            self.pass_rate.finish();
            use crate::config::HealthFailureEffect;
            let effect = if empty_life { self.res.config.hp_failure_effect } else { HealthFailureEffect::Slowdown };
            self.state = State::Playing;
            self.res.alpha = 1.;
            self.failure = Some(failure::Failure::new(effect, tm.real_time()));
            #[cfg(target_env = "ohos")]
            miniquad::native::set_interceptor_state(false);
            if self.has_flash_failure() {
                self.pause_rewind = None;
                self.practice_panel.hide();
                self.practice_base.cancel();
                return self.update_failure(tm);
            }
            show_message(tl!("game-over")).error();
        }
        self.update_failure(tm)?;
        self.res.judge_line_color.a *= self.res.alpha;
        self.chart.update(&mut self.res);
        let res = &mut self.res;
        if res.config.interactive && res.config.hotkeys.pressed(crate::hotkeys::Action::Pause) {
            // Resuming while dead would restart a clock frozen by the death fade
            // at its final ~0 rate; the death overlay's retry is the only exit.
            if tm.paused() && self.failure.is_none() {
                if matches!(self.state, State::Playing) {
                    self.music.play()?;
                    tm.resume();
                }
            } else if matches!(self.state, State::Playing | State::BeforeMusic) {
                if !self.music.paused() {
                    self.music.pause()?;
                }
                tm.pause();
            }
        }
        if Self::interactive(res, &self.state) {
            if res.config.hotkeys.pressed(crate::hotkeys::Action::Backward) && res.config.use_keyboard {
                res.time -= 1.;
                let dst = (self.music.position() - 1.).max(0.);
                self.music.seek_to(dst)?;
                tm.seek_to(dst);
                if self.mode == GameMode::Exercise {
                    self.practice_partial = true;
                }
            }
            if res.config.hotkeys.pressed(crate::hotkeys::Action::Forward) && res.config.use_keyboard {
                res.time += 5.;
                let dst = (self.music.position() + 5.).min(res.track_length);
                self.music.seek_to(dst)?;
                tm.seek_to(dst);
                if self.mode == GameMode::Exercise {
                    self.practice_partial = true;
                }
            }
            if res.config.hotkeys.pressed(crate::hotkeys::Action::Exit) {
                self.should_exit = true;
            }
        }
        for e in &mut self.effects {
            e.update(&self.res);
        }
        if let Some((id, text)) = take_input() {
            let offset = self.offset().min(0.);
            let (id, text) = if id == "exercise_combo_start" || id == "exercise_combo_end" {
                let (mut first, mut last) = self.practice_combo.unwrap_or((1, self.practice_notes.len()));
                if let Ok(value) = text.trim().parse::<usize>() {
                    if id.ends_with("start") {
                        first = value;
                    } else {
                        last = value;
                    }
                } else {
                    show_message(tl!("ex-invalid-format")).error();
                    return Ok(());
                }
                ("exercise_combo".to_owned(), format!("{first}-{last}"))
            } else {
                (id, text)
            };
            if self.mode == GameMode::Exercise && id.starts_with("practice_") {
                self.practice_input(tm, &id, &text)?;
                return Ok(());
            }
            match id.as_str() {
                "exercise_combo" => {
                    let parts = text
                        .split(|c: char| c == '-' || c == ',' || c.is_whitespace())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.parse::<usize>())
                        .collect::<std::result::Result<Vec<_>, _>>()
                        .unwrap_or_default();
                    let range = if parts.len() == 2 {
                        crate::practice::combo_range(&self.practice_notes, parts[0], parts[1], self.offset() as f64, self.res.track_length)
                    } else {
                        None
                    };
                    if let Some(range) = range {
                        self.exercise_range = range;
                        self.practice_combo = Some((parts[0], parts[1]));
                        self.practice_range_changed(tm)?;
                        show_message(tl!("ex-combo-applied")).ok();
                    } else {
                        show_message(format!("COMBO: 1–{}", self.practice_notes.len())).error();
                    }
                }
                "exercise_start" => {
                    if let Some(t) = parse_time(&text) {
                        if !(offset as f64..=self.res.track_length.min(self.exercise_range.end - 0.05).max(offset as f64)).contains(&t) {
                            show_message(tl!("ex-time-out-of-range")).error();
                        } else {
                            self.exercise_range.start = t;
                            self.practice_combo = None;
                            self.practice_range_changed(tm)?;
                            show_message(tl!("ex-time-set")).ok();
                        }
                    } else {
                        show_message(tl!("ex-invalid-format")).error();
                    }
                }
                "exercise_end" => {
                    if let Some(t) = parse_time(&text) {
                        if !((self.exercise_range.start + 0.05).max(offset as f64).min(self.res.track_length)..=self.res.track_length).contains(&t) {
                            show_message(tl!("ex-time-out-of-range")).error();
                        } else {
                            self.exercise_range.end = t;
                            self.practice_combo = None;
                            self.practice_end_changed(tm)?;
                            show_message(tl!("ex-time-set")).ok();
                        }
                    } else {
                        show_message(tl!("ex-invalid-format")).error();
                    }
                }
                _ => return_input(id, text),
            }
        }
        Ok(())
    }

    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        if let Some(editor) = &mut self.pass_rate_editor {
            let was_playing = editor.playing;
            match editor.touch(touch, tm) {
                pass_rate::Action::None => {}
                pass_rate::Action::Exit => {
                    self.should_exit = true;
                    editor.playing = false;
                }
                pass_rate::Action::Save => match editor.save(&mut self.pass_rate, &self.res.config) {
                    Ok(()) => {
                        self.should_exit = true;
                        editor.playing = false;
                    }
                    Err(err) => crate::scene::show_error(err),
                },
                pass_rate::Action::Restart => {
                    editor.seek_preview(0.);
                    if editor.playing {
                        self.music.seek_to(editor.time())?;
                    }
                }
                pass_rate::Action::Preview => {
                    editor.playing = !editor.playing;
                    if editor.playing {
                        if editor.preview_ended() {
                            editor.seek_preview(0.);
                        }
                        self.res.audio.recover_if_needed()?;
                        self.music.seek_to(editor.time())?;
                        self.music.play()?;
                    }
                }
            }
            if was_playing && !editor.playing {
                self.music.pause()?;
            }
            return Ok(true);
        }
        if self.has_flash_failure() {
            return Ok(false);
        }
        if self.mode == GameMode::TweakOffset {
            self.offset_analysis.touch(touch, tm.real_time() as f32);
        }
        if self.mode == GameMode::Exercise && tm.paused() {
            let touch = Touch {
                position: self.ui_to_playfield(touch.position),
                ..touch.clone()
            };
            let (consumed, action) = self.practice_panel.touch(&touch, tm.real_time() as f32);
            if consumed {
                self.practice_base.cancel();
            }
            if let Some(action) = action.or_else(|| if consumed { None } else { self.practice_base.touch(&touch) }) {
                self.practice_action(tm, action)?;
                return Ok(true);
            }
            // Unhandled touches must reach render-time controls (the original
            // speed slider and +/- buttons) through Main's Ui.
            return Ok(consumed);
        }
        Ok(false)
    }

    fn render(&mut self, tm: &mut TimeManager, ui: &mut Ui) -> Result<()> {
        if self.draw_failure_screen(tm, ui)? {
            return Ok(());
        }
        if self.mode == GameMode::Exercise {
            let eligible = Self::implicit_msaa_eligible(&self.chart, &self.res);
            self.res
                .refresh_chart_render_policy(crate::core::render_lifetime::Policy::continuous(eligible, self.res.config.sample_count));
        }
        if !self.rendered_first_frame {
            tracing::info!("game first frame begins");
        }
        if self.res.config.show_avg_fps {
            let current_time = tm.real_time();
            if matches!(self.state, State::Playing) && !tm.paused() {
                let frame_delta = current_time - self.fps_last_frame_time;
                self.fps_total_time += frame_delta;
                self.fps_frame_count += 1;
            }
            self.fps_last_frame_time = current_time;
        }

        // Scene-manager touches are expressed in the outer UI viewport.
        // Materialize them before switching to the chart's fitted viewport.
        if self.mode == GameMode::Exercise {
            set_camera(&ui.camera());
            ui.ensure_touches();
        }
        let res = &mut self.res;
        let asp = ui.viewport.2 as f32 / ui.viewport.3 as f32;
        res.update_size(ui.viewport);
        // The app draws its plugin overlay with a screen-space camera after
        // every frame. Never inherit that projection when fitting the chart.
        set_camera(&res.camera);

        let msaa = res.config.sample_count > 1;
        // No active effect: skip the offscreen chart target and the final blit.
        let idle_bypass = res.config.effect_render_optimized
            && !msaa
            && !res.config.practice_active
            && res.camera.render_target.is_none()
            && !self.chart.has_block_areas()
            && !self.chart.extra.effects.iter().chain(&self.effects).any(|e| e.active());
        if msaa {
            if let Some(target) = &mut res.chart_target {
                target.prepare_chart();
            }
        }

        let chart_onto = if idle_bypass {
            res.camera.render_target
        } else {
            res.chart_target.as_ref().map(|it| if msaa { it.input() } else { it.output() }).or(res.camera.render_target)
        };

        unsafe {
            self.gl
                .quad_gl
                .retain_render_pass_on_flush(if msaa && res.chart_target.as_ref().is_some_and(|target| target.retains_pass()) {
                    res.chart_target.as_ref().map(|target| target.input().render_pass)
                } else {
                    None
                });
        }
        push_camera_state();
        set_camera(&Camera2D {
            zoom: vec2(1., -asp),
            viewport: if res.chart_target.is_some() && !idle_bypass { None } else { Some(ui.viewport) },
            render_target: chart_onto,
            ..Default::default()
        });
        clear_background(BLACK);
        if self.chart.camera_follows_chart() {
            ui.with_gl(self.chart.camera_model(res.time, res.aspect_ratio, true), |_| draw_background(*res.background));
        } else {
            draw_background(*res.background);
        }
        pop_camera_state();

        let chart_target_vp = if res.chart_target.is_some() && !idle_bypass {
            let vp = res.camera.viewport.unwrap();
            Some((vp.0 - ui.viewport.0, vp.1 - ui.viewport.1, vp.2, vp.3))
        } else {
            res.camera.viewport
        };
        set_camera(&Camera2D {
            zoom: res.camera.zoom,
            viewport: chart_target_vp,
            render_target: chart_onto,
            ..Default::default()
        });

        let h = 1. / res.aspect_ratio;
        draw_rectangle(-1., -h, 2., h * 2., Color::new(0., 0., 0., res.alpha * res.info.background_dim));

        let mut practice_camera = if res.config.practice_active {
            Some(Camera2D {
                target: vec2(res.config.practice.view.x, res.config.practice.view.y),
                zoom: vec2(res.config.practice.view.scale, -res.aspect_ratio * res.config.practice.view.scale),
                viewport: chart_target_vp,
                render_target: chart_onto,
                ..Default::default()
            })
        } else {
            None
        };
        if let Some(camera) = &practice_camera {
            set_camera(camera);
        }
        if let Some((width, _)) = self.video_entrance.filter(|(width, _)| *width < 1.) {
            ui.scissor(Rect::new(-width, -h, width * 2., h * 2.), |ui| self.chart.render(ui, res));
        } else {
            self.chart.render(ui, res);
        }

        self.gl.quad_gl.render_pass(if idle_bypass {
            res.camera.render_pass()
        } else {
            res.chart_target.as_ref().map(|it| it.output().render_pass).or_else(|| res.camera.render_pass())
        });

        unsafe {
            self.gl.quad_gl.retain_render_pass_on_flush(None);
        }

        let mut particle_projection = self.chart.camera_screen_matrix(res.time, res.aspect_ratio);
        if res.config.flip_x() {
            let flip = Matrix::new_nonuniform_scaling(&Vector::new(-1., 1.));
            particle_projection = flip * particle_projection * flip;
        }
        self.gl.quad_gl.push_model_matrix(if res.projected_chart {
            crate::core::rpen_scene::clip_model(&particle_projection)
        } else {
            Mat4::IDENTITY
        });
        self.bad_notes.retain(|dummy| dummy.render(res));
        let t = tm.real_time();
        let real_dt = (t - std::mem::replace(&mut self.last_update_time, t)) as f32;
        let dt = self.replay_frame_delta.take().unwrap_or(real_dt);
        if res.config.particle {
            res.emitter.draw(dt);
        }
        self.gl.flush();
        self.gl.quad_gl.pop_model_matrix();
        // Keep HUD/pause controls in the same framebuffer as the chart. A
        // camera reset to res.camera would draw them directly to the screen,
        // where the later FXAA/custom-effect composite would overwrite them.
        let hud_camera = Camera2D {
            zoom: res.camera.zoom,
            viewport: chart_target_vp,
            render_target: if idle_bypass { res.camera.render_target } else { res.chart_target.as_ref().map(|target| target.output()).or(res.camera.render_target) },
            ..Default::default()
        };
        if let Some(camera) = &mut practice_camera {
            camera.render_target = hud_camera.render_target;
            set_camera(camera);
        }
        // Every gameplay HUD element belongs to the scene sampled by noise.
        set_camera(&hud_camera);
        // The practice covers belong to the screen, not the chart camera; draw
        // them after switching so they stay pinned while zooming/panning.
        crate::core::hide_cover::draw(res);
        if res.config.hp_mode && (!self.hide_ui || self.video_life_bar) {
            let old_top = std::mem::replace(&mut ui.top, 1. / res.aspect_ratio);
            let opacity = res.alpha * self.video_entrance.map_or(1., |(_, hud)| hud);
            self.life_bar.draw(ui, &res.config, self.judge.hp(), res.time, opacity);
            ui.top = old_top;
        }
        if !self.hide_ui || self.video_indicators.is_some() {
            if self.chart.camera_follows_chart() {
                let matrix = self.chart.camera_model(self.res.time, self.res.aspect_ratio, true);
                ui.with_gl(matrix, |ui| self.draw_video_hud(tm, ui))?;
            } else {
                self.draw_video_hud(tm, ui)?;
            }
        }

        if self.mode == GameMode::TweakOffset {
            push_camera_state();
            self.gl.quad_gl.viewport(None);
            set_camera(&Camera2D {
                zoom: vec2(1., -screen_aspect()),
                render_target: self.res.chart_target.as_ref().map(|it| it.output()).or(self.res.camera.render_target),
                ..Default::default()
            });
            self.tweak_offset(ui, Self::interactive(&self.res, &self.state));
            pop_camera_state();
        }

        if let Some(camera) = &practice_camera {
            set_camera(camera);
        }
        self.chart.render_block_overlay(&mut self.res);

        if !self.res.no_effect && !self.effects.is_empty() {
            push_camera_state();
            set_camera(&Camera2D {
                zoom: vec2(1., asp),
                ..Default::default()
            });
            for e in &self.effects {
                e.render(&mut self.res);
            }
            pop_camera_state();
        }
        if (msaa || !self.res.no_effect) && !idle_bypass {
            // render the texture onto screen
            if let Some(target) = &self.res.chart_target {
                self.gl.flush();
                // Submit the last effect output before sampling it (Mali-G52).
                unsafe { miniquad::gl::glFlush() };

                unsafe {
                    self.gl.quad_gl.retain_render_pass_on_flush(None);
                }
                push_camera_state();
                self.gl.quad_gl.viewport(None);
                set_camera(&Camera2D {
                    zoom: vec2(1., asp),
                    render_target: self.res.camera.render_target,
                    viewport: Some(ui.viewport),
                    ..Default::default()
                });
                draw_texture_ex(
                    target.output().texture,
                    -1.,
                    -ui.top,
                    WHITE,
                    DrawTextureParams {
                        dest_size: Some(vec2(2., ui.top * 2.)),
                        ..Default::default()
                    },
                );
                pop_camera_state();
                // Submit the final composite before present (Mali-G52).
                unsafe { miniquad::gl::glFlush() };
            }
        }

        // Draw pause/practice/interaction controls only after the complete
        // chart composite so noise and shaders cannot capture or obscure them.
        if !self.hide_ui && self.mode != GameMode::PassRate {
            self.draw_controls(tm, ui)?;
        }
        if !self.rendered_first_frame {
            self.rendered_first_frame = true;
            tracing::info!("game first frame complete");
        }
        // Leave the parent UI coordinate system active for scene input and
        // overlays, including when postprocessing is disabled.
        set_camera(&Camera2D {
            render_target: self.res.camera.render_target,
            ..ui.camera()
        });
        if let Some(editor) = &mut self.pass_rate_editor {
            editor.render(
                ui,
                tm.real_time() as f32,
                self.pass_rate.data.as_ref(),
                [*self.res.icon_back, *self.res.icon_retry, *self.res.icon_resume],
            );
        }
        if self.mode == GameMode::Course {
            // Fade the entire screen, not just notes/HUD, before the parent loads the next song.
            ui.fill_rect(ui.screen_rect(), crate::ext::semi_black(1. - self.res.alpha));
        }
        Ok(())
    }

    fn suppresses_overlays(&self) -> bool {
        self.has_flash_failure()
    }

    fn plugin_overlay(&self, tm: &TimeManager) -> Option<crate::extensions::Overlay> {
        if self.hide_ui || self.failure.is_some() || tm.paused() || self.pass_rate_editor.is_some() || self.res.alpha < 1. {
            return None;
        }
        Some(crate::extensions::Overlay::Game {
            time: self.res.time,
            duration: self.res.track_length,
            combo: self.judge.combo(),
            score: self.judge.displayed_score(self.res.config.has_mod(Mods::NO_COMBO_SCORE), self.res.config.theoretical_score),
            accuracy: self.judge.real_time_accuracy(),
        })
    }

    fn next_scene(&mut self, tm: &mut TimeManager) -> NextScene {
        if self.should_exit {
            self.pass_rate.finish();
            if tm.paused() {
                tm.resume();
            }
            tm.speed = 1.0;
            tm.adjust_time = false;
            match self.mode {
                // return result to update score and refresh
                GameMode::Normal => {
                    if let Some(rec) = &self.best_record {
                        NextScene::PopWithResult(Box::new(rec.clone()))
                    } else {
                        NextScene::Pop
                    }
                }
                GameMode::Exercise if self.res.config.practice_local_path.is_some() => {
                    NextScene::PopWithResult(Box::new(self.res.config.practice_overrides))
                }
                GameMode::Exercise | GameMode::PassRate | GameMode::View | GameMode::Course => NextScene::Pop,
                GameMode::TweakOffset => NextScene::PopWithResult(Box::new(None::<f32>)),
            }
        } else if let Some(next_scene) = self.next_scene.take() {
            if self.practice_tools_return {
                return next_scene;
            }
            if !matches!(next_scene, NextScene::None) && tm.paused() {
                tm.resume();
            }
            tm.speed = 1.0;
            tm.adjust_time = false;
            next_scene
        } else {
            NextScene::None
        }
    }
}

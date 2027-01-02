prpr_l10n::tl_file!("ending");

use super::{
    draw_background,
    game::{SimpleRecord, UploadScore},
    loading::UploadFn,
    NextScene, Scene,
};
use crate::{
    config::{Config, JudgeWindows},
    core::{Matrix, ModIcons, Vector, BOLD_FONT, PGR_FONT},
    ext::{create_audio_manger, rect_shadow, semi_black, semi_white, RectExt, SafeTexture, ScaleType},
    info::ChartInfo,
    judge::{icon_index, PlayResult, HIST_BUCKETS, HIST_MAX_MS},
    scene::show_message,
    task::Task,
    time::TimeManager,
    ui::{button_hit, clip_sector, DRectButton, Dialog, MessageHandle, RectButton, Ui},
};
use anyhow::Result;
use macroquad::prelude::*;
use sasa::{AudioClip, AudioManager, Music, MusicParams};
use serde::Deserialize;
use std::{cell::RefCell, ops::DerefMut};

mod mod_badges;
/// 「已应用推荐偏移」提示：停留 5 秒后淡出。
mod status;
mod status_badge;
#[cfg(all(test, not(any(target_os = "android", target_env = "ohos"))))]
mod lifecycle_tests;
use status::PlayStatus;

const TOAST_HOLD: f32 = 5.0;
const TOAST_FADE: f32 = 0.8;

pub(super) struct RetryOffset(pub f32);

fn recommended_offset(config: &Config, samples: &[f64]) -> Option<f32> {
    if config.autoplay() || !config.speed.is_finite() || config.speed <= 0. || !config.offset.is_finite() {
        return None;
    }
    let mut samples: Vec<_> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if samples.len() < 8 {
        return None;
    }
    let middle = samples.len() / 2;
    let even = samples.len() % 2 == 0;
    let (lower, upper_middle, _) = samples.select_nth_unstable_by(middle, f64::total_cmp);
    let median = if even {
        (lower.iter().copied().max_by(f64::total_cmp).unwrap() + *upper_middle) / 2.
    } else {
        *upper_middle
    };
    // Samples are real seconds; the global offset is subtracted in chart seconds.
    let delta = median * config.speed as f64;
    let offset = (config.offset as f64 + delta).clamp(-0.5, 0.5) as f32;
    ((offset - config.offset).abs() * 1000. >= 0.5).then_some(offset)
}

#[derive(Deserialize)]
pub struct RecordUpdateState {
    /// 本局是否刷新了该谱面的最佳成绩。
    pub best: bool,
    /// 相比旧最佳的分数提升；首次上传等于本局分数。
    pub improvement: i32,
}

pub struct EndingScene {
    background: SafeTexture,
    illustration: SafeTexture,
    player: SafeTexture,
    icons: [SafeTexture; 8],
    icon_retry: SafeTexture,
    icon_proceed: SafeTexture,
    mod_icons: ModIcons,
    target: Option<RenderTarget>,
    audio_config: Config,
    bgm: AudioClip,
    bgm_pending: bool,
    playback: Option<(AudioManager, Music)>,

    info: ChartInfo,
    result: PlayResult,
    display_score: u32,
    player_name: String,
    player_rks: Option<f32>,
    autoplay: bool,
    /// 是否绘制结算判定分布图（配置 `ending_judge_chart`）。
    judge_chart: bool,
    /// 本局实际生效的判定窗口（秒），用来给分布图按档位上色。
    judge_windows: JudgeWindows,
    /// 开启失误回溯时，结算里的成绩等级随机歪一点（弧度），用来一眼区分这局。
    rewind_spin: Option<f32>,
    status: PlayStatus,
    btn_status: RectButton,
    next: u8, // 0 -> none, 1 -> pop, 2 -> exit
    update_state: Option<RecordUpdateState>,

    upload_fn: Option<UploadFn>,
    upload_task: Option<(Task<Result<RecordUpdateState>>, MessageHandle)>,
    record_data: Option<UploadScore>,
    best_record: Option<SimpleRecord>,

    btn_retry: DRectButton,
    btn_proceed: DRectButton,
    btn_apply: DRectButton,
    btn_detail: RectButton,
    /// 点「详情」时展开每档判定的提前/延后计数。
    detail_mode: bool,

    tr_start: f32,

    avg_fps: Option<f32>,

    recommended_offset: Option<f32>,
    applied_offset: Option<f32>,
    /// 点下「应用推荐偏移」的时刻（场景时间），用于提示字样在 5 秒后淡出。
    applied_t: f32,
}

impl EndingScene {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        background: SafeTexture,
        illustration: SafeTexture,
        player: SafeTexture,
        icons: [SafeTexture; 8],
        icon_retry: SafeTexture,
        icon_proceed: SafeTexture,
        mod_icons: ModIcons,
        info: ChartInfo,
        result: PlayResult,
        config: &Config,
        bgm: AudioClip,
        upload_fn: Option<UploadFn>,
        player_rks: Option<f32>,
        historic_best: u32,
        record_data: Option<UploadScore>,
        best_record: Option<SimpleRecord>,
        avg_fps: Option<f32>,
    ) -> Result<Self> {
        let upload_task = upload_fn
            .as_ref()
            .and_then(|f| record_data.clone().map(|data| (f(data), show_message(tl!("uploading")).handle())));
        Ok(Self {
            background,
            illustration,
            player,
            icons,
            icon_retry,
            icon_proceed,
            mod_icons,
            target: None,
            audio_config: config.clone(),
            bgm,
            bgm_pending: true,
            playback: None,
            update_state: if upload_task.is_some() || result.grading.detailed {
                None
            } else {
                let (best, improvement) = if (result.score as i32) > (historic_best as i32) {
                    (true, result.score as i32 - historic_best as i32)
                } else {
                    (false, 0)
                };
                Some(RecordUpdateState { best, improvement })
            },
            status: PlayStatus::new(config, upload_task.is_some(), upload_fn.is_some() && info.id.is_some()),
            btn_status: RectButton::new(),

            info,
            display_score: result.displayed_score(config.theoretical_score),
            recommended_offset: recommended_offset(config, &result.offsets),
            result,
            player_name: config.player_name.clone(),
            player_rks,
            autoplay: config.autoplay(),
            judge_chart: config.ending_judge_chart,
            rewind_spin: config.rewind_enabled.then(|| {
                let mag = macroquad::rand::gen_range(0.14f32, 0.28);
                let sign = if macroquad::rand::gen_range(0, 2) == 0 { -1. } else { 1. };
                sign * mag
            }),
            judge_windows: config.judge_windows(),
            next: 0,

            upload_fn,
            upload_task,
            record_data,
            best_record,

            btn_retry: DRectButton::new(),
            btn_proceed: DRectButton::new(),
            btn_apply: DRectButton::new(),
            btn_detail: RectButton::new(),

            detail_mode: false,

            tr_start: f32::NAN,

            avg_fps,

            applied_offset: None,
            applied_t: 0.,
        })
    }
}

thread_local! {
    static RE_UPLOAD: RefCell<bool> = RefCell::default();
}

impl Scene for EndingScene {
    fn plugin_overlay(&self, _tm: &TimeManager) -> Option<crate::extensions::Overlay> {
        Some(crate::extensions::Overlay::Ending)
    }

    fn enter(&mut self, tm: &mut TimeManager, target: Option<RenderTarget>) -> Result<()> {
        tm.reset();
        tm.seek_to(-0.4);
        self.target = target;
        Ok(())
    }

    fn pause(&mut self, tm: &mut TimeManager) -> Result<()> {
        // The callback may already be suspended. Dropping the stream avoids
        // sending a command to its bounded queue while the app is backgrounded.
        self.playback = None;
        tm.pause();
        Ok(())
    }

    fn resume(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.bgm_pending = true;
        tm.resume();
        Ok(())
    }

    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        let t = tm.now() as f32;
        if self.btn_retry.touch(touch, t) {
            if self.upload_task.is_some() {
                show_message(tl!("still-uploading"));
            } else {
                self.tr_start = t;
                self.next = 1;
            }
            return Ok(true);
        }
        if self.btn_proceed.touch(touch, t) {
            if self.upload_task.is_some() {
                show_message(tl!("still-uploading"));
            } else {
                self.tr_start = t;
                self.next = 2;
            }
            return Ok(true);
        }
        if let Some(offset) = self.recommended_offset.filter(|_| self.btn_apply.touch(touch, t)) {
            button_hit();
            crate::config::request_global_offset(offset);
            self.recommended_offset = None;
            self.applied_offset = Some(offset);
            self.applied_t = t;
            return Ok(true);
        }
        if self.btn_status.touch(touch) {
            button_hit();
            Dialog::plain(tl!("play-settings"), self.status.details.clone()).show();
            return Ok(true);
        }
        if self.btn_detail.touch(touch) {
            button_hit();
            self.detail_mode = !self.detail_mode;
            return Ok(true);
        }
        Ok(false)
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        if self.bgm_pending && tm.now() >= 0. && self.target.is_none() {
            self.bgm_pending = false;
            let mut audio = create_audio_manger(&self.audio_config)?;
            let mut music = audio.create_music(
                self.bgm.clone(),
                MusicParams {
                    amplifier: self.audio_config.music_amplifier(&self.bgm, self.audio_config.volume_music),
                    loop_mix_time: 0.,
                    ..Default::default()
                },
            )?;
            music.play()?;
            self.playback = Some((audio, music));
        } else if let Some((audio, _)) = &mut self.playback {
            audio.recover_if_needed()?;
        }
        if RE_UPLOAD.with(|it| std::mem::replace(it.borrow_mut().deref_mut(), false)) && self.upload_task.is_none() {
            self.upload_task = self
                .record_data
                .clone()
                .map(|data| ((self.upload_fn.as_ref().unwrap())(data), show_message(tl!("uploading")).handle()));
        }
        if let Some((task, handle)) = &mut self.upload_task {
            if let Some(result) = task.take() {
                handle.cancel();
                match result {
                    Err(err) => {
                        let error = format!("{:?}", err.context(tl!("upload-failed")));
                        Dialog::plain(tl!("upload-failed"), error)
                            .buttons(vec![tl!("upload-cancel").to_string(), tl!("upload-retry").to_string()])
                            .listener(move |_dialog, pos| {
                                if pos == 1 {
                                    RE_UPLOAD.with(|it| *it.borrow_mut() = true);
                                }
                                false
                            })
                            .show();
                    }
                    Ok(state) => {
                        self.update_state = Some(state);
                        show_message(tl!("uploaded")).ok();
                    }
                }
                self.upload_task = None;
            }
        }
        Ok(())
    }

    fn render(&mut self, tm: &mut TimeManager, ui: &mut Ui) -> Result<()> {
        let mut cam = ui.camera();
        let asp = -cam.zoom.y;
        let top = 1. / asp;
        let t = tm.now() as f32;
        cam.render_target = self.target;
        let sr = ui.screen_rect();
        set_camera(&cam);
        draw_background(*self.background);

        fn ran(t: f32, l: f32, r: f32) -> f32 {
            ((t - l) / (r - l)).clamp(0., 1.)
        }

        let ct = vec2(-0.55, 1.2);
        let start = vec2(1.25, 0.9) - ct;
        let end = vec2(-0.15, -0.7) - ct;
        let angle_start = start.y.atan2(start.x) * 0.4;
        let angle_end = end.y.atan2(end.x);
        let center_angle = 1.8;

        let p = ran(t, 0.1, 1.8);
        let p = 1. - (1. - p).powi(3);
        let sector_start = p * (angle_end - angle_start - center_angle) + angle_start;
        let project_y = ct.y + (1. - ct.x) * (sector_start + center_angle).sin();

        let pf = ran(t, 2., 2.4);

        if project_y < top {
            let c = ui.background();
            let y = -top + 0.12;
            let br = Rect::new(-1., y, 2., 0.34);
            ui.fill_rect(br, (c, (-1., y), Color { a: 0.1, ..c }, (1., y + 0.3)));

            let res = &self.result;

            let y = y - 0.07;
            ui.fill_rect(Rect::new(-1., y, 2., 0.07), Color { a: 0.3, ..c });
            let r = ui
                .text(&self.info.name)
                .pos(-0.53 + (1.2 - y) / 1.9 * 0.4, y + 0.012)
                .color(semi_white(0.6))
                .max_width(0.8)
                .size(0.56)
                .draw();
            ui.text(&self.info.level)
                .pos(0.97, r.y)
                .anchor(1., 0.)
                .size(0.56)
                .color(semi_white(0.7))
                .draw();

            let icon = &self.icons[icon_index(res.score, res.max_combo == res.num_of_notes)];
            let p = ran(t, 1.7, 2.4).powi(2);
            let r = Rect::new(0.75, br.center().y, 0., 0.).feather(0.13 + (1. - p) * 0.05);
            // 开启失误回溯打出来的成绩：等级图标绕自身中心随机歪一点，方便一眼区分。
            if let Some(angle) = self.rewind_spin {
                let c = r.center();
                ui.with(
                    Matrix::new_translation(&Vector::new(c.x, c.y))
                        * nalgebra::Rotation2::new(angle).to_homogeneous()
                        * Matrix::new_translation(&Vector::new(-c.x, -c.y)),
                    |ui| ui.fill_rect(r, (**icon, r, ScaleType::Fit, semi_white(p))),
                );
            } else {
                ui.fill_rect(r, (**icon, r, ScaleType::Fit, semi_white(p)));
            }

            let y = y + 0.16;
            let lf = -0.48 + (1.2 - y) / 1.9 * 0.4;
            let mut x = lf;
            let p = ran(t, 0.9, 2.6);
            let mut digits = Vec::with_capacity(7);
            let mut s = self.display_score;
            for _ in 0..7 {
                digits.push(s % 10);
                s /= 10;
            }
            digits.reverse();
            let s = 1.5;
            let sr = ui.text("0").size(s).measure_using(&PGR_FONT);
            let h = sr.h;
            ui.scissor(Rect::new(-1., y, 2., h + 0.01), |ui| {
                for (i, d) in digits.into_iter().enumerate() {
                    let p = (p * (1. + (0.16 * (6 - i) as f32).powi(2))).min(1.);
                    let p = 1. - (1. - p).powi(3);
                    let mut p = d as f32 + (1. - p) * 7.;
                    if p > 10. {
                        p -= 10.;
                    }
                    let up = p as u32;
                    let dw = (up + 1) % 10;
                    let o = -h * (p - up as f32);
                    ui.text(up.to_string())
                        .pos(x + sr.w / 2., y + o)
                        .anchor(0.5, 0.)
                        .size(s)
                        .draw_using(&PGR_FONT);
                    ui.text(dw.to_string())
                        .pos(x + sr.w / 2., y + h + o)
                        .anchor(0.5, 0.)
                        .size(s)
                        .draw_using(&PGR_FONT);
                    x += sr.w;
                }
            });

            if let Some(s) = &self.update_state {
                if s.best {
                    ui.text(format!("{}  {:+07}", tl!("new-best"), s.improvement))
                        .pos(x - 0.01, y - 0.016)
                        .anchor(1., 1.)
                        .color(semi_white(pf))
                        .size(0.5)
                        .draw_using(&BOLD_FONT);
                }
            }

            let cl = semi_white(0.6);
            let ct = semi_white(0.8);
            let cs = semi_white(0.4);
            let s = 0.5;

            let r = ui
                .text(tl!("accuracy"))
                .pos(lf - 0.017, y + h + 0.03)
                .color(cl)
                .size(s)
                .draw_using(&BOLD_FONT);
            let r = ui
                .text(format!("{:.2}%", res.accuracy * 100.))
                .pos(r.right() + 0.02, r.y)
                .color(ct)
                .size(s)
                .draw_using(&BOLD_FONT);

            let r = ui.text("|").pos(r.right() + 0.03, r.y).color(cs).size(s).draw();

            let r = ui.text(tl!("error")).pos(r.right() + 0.03, r.y).color(cl).size(s).draw_using(&BOLD_FONT);
            let r = ui
                .text(format!("±{:.2}ms", res.std * 1000.))
                .pos(r.right() + 0.02, r.y)
                .size(s)
                .color(ct)
                .draw_using(&BOLD_FONT);

            if let Some(avg_fps) = self.avg_fps {
                let r = ui.text("|").pos(r.right() + 0.03, r.y).color(cs).size(s).draw();
                let r = ui.text("AVG FPS").pos(r.right() + 0.03, r.y).color(cl).size(s).draw_using(&BOLD_FONT);
                ui.text(format!("{:.1}", avg_fps))
                    .pos(r.right() + 0.02, r.y)
                    .size(s)
                    .color(ct)
                    .draw_using(&BOLD_FONT);
            }

            let mut y = -top + 0.4 + ui.top * 0.3;
            let tp = y;
            let mut x = -0.26 + (1.2 - y) / 1.9 * 0.4;
            let lf = x;
            let s = 0.64;
            if !res.grading.detailed {
                for (id, title) in crate::judge::visible_grades(res.grading) {
                    ui.text(title)
                        .pos(x, y)
                        .anchor(1., 0.)
                        .color(res.grading.color(id, semi_white(0.6)))
                        .size(s)
                        .draw_using(&BOLD_FONT);
                    let r = if self.detail_mode && id != 3 {
                        let r = ui
                            .text(format!("-{}", res.early_kind[id]))
                            .pos(x + 0.03, y)
                            .size(s)
                            .color(Color::from_hex_rgb(0x81d4fa))
                            .draw_using(&BOLD_FONT);
                        ui.text(format!("+{}", res.late_kind[id]))
                            .pos(r.right() + 0.01, y)
                            .size(s)
                            .color(Color::from_hex_rgb(0xffab91))
                            .draw_using(&BOLD_FONT)
                    } else {
                        ui.text(res.counts[id].to_string()).pos(x + 0.06, y).size(s).draw_using(&BOLD_FONT)
                    };
                    let dy = r.h + 0.03;
                    y += dy;
                    x -= dy / 1.9 * 0.4;
                }
            }

            let p = ran(t, 0.8, 1.8);
            let p = 1. - (1. - p).powi(3);
            let y = tp;
            let x = lf + 0.42;
            let r = ui
                .text(tl!("max-combo"))
                .pos(x, y)
                .anchor(1., 0.)
                .color(semi_white(0.6))
                .size(s)
                .draw_using(&BOLD_FONT);
            let mut r = Rect::new(r.right() + 0.03, r.y + 0.004, 0.45, r.h);
            let draw_par = |ui: &mut Ui, r: Rect, p: f32, c: Color| {
                let sl = 1.9 / 0.4;
                let w = p * r.w;
                let d = r.h / sl;
                let mut b = ui.builder(c);
                b.add(r.x, r.bottom());
                if w < d {
                    b.add(r.x + w, r.bottom());
                    b.add(r.x + w, r.bottom() - w * sl);
                    b.triangle(0, 1, 2);
                } else {
                    b.add(r.x + d, r.y);
                    b.add(r.x + w, r.y);
                    b.add(r.x + w.min(r.w - d), r.bottom());
                    b.triangle(0, 1, 2);
                    b.triangle(0, 2, 3);
                    if w + d > r.right() {
                        b.add(r.x + w, r.y + (r.w - w) * sl);
                        b.triangle(2, 3, 4);
                    }
                }
                b.commit();
            };
            draw_par(ui, r, 1., semi_black(0.4));
            let ct = r.center();
            let combo = (res.max_combo as f32 * p).round() as u32;
            let text = format!("{combo} / {}", res.num_of_notes);
            ui.text(&text)
                .pos(ct.x, ct.y)
                .anchor(0.5, 0.5)
                .no_baseline()
                .size(0.4)
                .draw_using(&BOLD_FONT);
            let p = combo as f32 / res.num_of_notes as f32;
            draw_par(ui, r, p, WHITE);
            r.w *= p;
            ui.scissor(r, |ui| {
                ui.text(text)
                    .pos(ct.x, ct.y)
                    .anchor(0.5, 0.5)
                    .no_baseline()
                    .size(0.4)
                    .color(BLACK)
                    .draw_using(&BOLD_FONT);
            });

            if let Some(status_bounds) = status_badge::draw(ui, &self.status, &self.mod_icons, br.bottom()) {
                self.btn_status.set(ui, status_bounds);
            } else {
                self.btn_status = RectButton::new();
            }

            // 结算判定分布图（早 ← → 晚）：21 个桶、0ms 居中。
            // 画在分数 / 判定列表这一层（曲绘扇形之前），所以开屏动画会像遮住其它 UI 一样遮住它；
            // 颜色按判定档位分：perfect 区间金色、good 蓝色、bad 红色、超出 bad 窗（miss）灰色。
            if self.judge_chart && !self.autoplay {
                let hist = &self.result.hist;
                if hist.iter().any(|it| *it > 0) {
                    let w = 0.9;
                    let h = 0.085;
                    // 往右挪：左边缘不再压到左侧曲绘上。
                    let x0 = -0.26;
                    // 落位：标题栏底边（-top + 0.46）与判定列表顶边之间那条空隙的正中。
                    let cy = -top + 0.43 + top * 0.15;
                    let base = cy + h / 2.;
                    let bw = w / HIST_BUCKETS as f32;
                    let mid = HIST_BUCKETS as f32 / 2.;
                    let max = hist.iter().copied().max().unwrap_or(1).max(1) as f32;
                    // 每个桶中心对应的时间偏移（毫秒），用来按判定窗口分档上色。
                    let bucket_ms = (HIST_MAX_MS * 2. / HIST_BUCKETS as f64) as f32;
                    let p_ms = self.judge_windows.perfect as f32 * 1000.;
                    let g_ms = self.judge_windows.good as f32 * 1000.;
                    let b_ms = self.judge_windows.bad as f32 * 1000.;
                    let gold = Color::new(1., 0.84, 0.35, 0.95);
                    let blue = Color::new(0.45, 0.72, 1., 0.92);
                    let red = Color::new(1., 0.42, 0.42, 0.92);
                    let grey = Color::new(0.62, 0.62, 0.66, 0.9);
                    for (i, count) in hist.iter().enumerate() {
                        let bh = h * (*count as f32 / max);
                        let off = (i as f32 + 0.5) * bucket_ms - HIST_MAX_MS as f32;
                        let a = off.abs();
                        let color = if a <= p_ms {
                            gold
                        } else if a <= g_ms {
                            blue
                        } else if a <= b_ms {
                            red
                        } else {
                            grey
                        };
                        ui.fill_rect(Rect::new(x0 + bw * i as f32 + bw * 0.1, base - bh, bw * 0.8, bh), color);
                    }
                    // 0ms 参考线
                    let zx = x0 + bw * mid;
                    ui.fill_rect(Rect::new(zx - 0.0008, cy - h / 2., 0.0016, h), semi_white(0.4));
                }
            }
        }
        clip_sector(ui, ct, sector_start, sector_start + center_angle, |ui| {
            ui.fill_rect(sr, (*self.illustration, sr));
        });
        let sector_start = (p * 1.4 - 0.3).max(0.) * (angle_end - angle_start - center_angle) + angle_start;
        clip_sector(ui, ct, sector_start, sector_start + center_angle * 0.5, |ui| {
            ui.fill_rect(sr, (*self.illustration, sr.feather(0.15)));
        });

        // Draw the left-aligned table above the illustration so its opening mask cannot hide labels.
        if project_y < top && self.result.grading.detailed {
            ui.alpha(pf, |ui| {
                crate::ui::draw_judgement_grid(ui, &self.result, crate::ui::judgement_grid_area(ui.top), self.detail_mode);
            });
        }

        ui.alpha(pf, |ui| {
            let s = 0.05;
            let pad = 0.02;
            let mw = 0.4;
            let w = s * 2. + pad + ui.text(&self.player_name).size(0.6).measure().w.min(mw) + 0.02;
            let r = Rect::new(-0.96, -top + 0.04, w, s * 2.);
            ui.fill_path(&r.feather(0.01).rounded(s + 0.01), semi_black(0.6));
            ui.avatar(r.x + s, r.y + s, s, t, Ok(Some(self.player.clone())));
            let lf = r.x + s * 2. + pad;
            ui.text(&self.player_name).pos(lf, r.y + s).anchor(0., 1.).max_width(mw).size(0.6).draw();
            ui.text(if let Some(rks) = &self.player_rks {
                format!("{rks:.2}")
            } else {
                String::new()
            })
            .pos(lf, r.y + s + 0.008)
            .size(0.4)
            .color(semi_white(0.7))
            .draw();
        });

        // —— 顶部「详情」入口、底部操作按钮、以及应用偏移后的淡出提示 ——
        if project_y < top {
            let detail_y = -top + 0.48;
            let dr = ui
                .text(tl!("detail"))
                .pos(1. - 0.02, detail_y)
                .anchor(1., 0.)
                .size(0.5)
                .color(if self.detail_mode { semi_white(0.4) } else { WHITE })
                .draw_using(&BOLD_FONT);
            self.btn_detail.set(ui, dr.feather(0.02));

            // 「已应用推荐偏移」提示：与「详情」同高、右对齐在其左侧，显示 5 秒后淡出。
            if self.applied_offset.is_some() {
                let a = ((TOAST_HOLD + TOAST_FADE - (t - self.applied_t)) / TOAST_FADE).clamp(0., 1.);
                if a > 0. {
                    ui.text(tl!("offset-applied"))
                        .pos(dr.x - 0.03, dr.y)
                        .anchor(1., 0.)
                        .max_width(0.34)
                        .size(0.5)
                        .color(semi_white(a * 0.9))
                        .draw_using(&BOLD_FONT);
                }
            }

            let mut r = Rect::new(0.96, ui.top - 0.04, 0.25, 0.1);
            r.x -= r.w;
            r.y -= r.h;
            self.btn_proceed.render_shadow(ui, r, t, |ui, path| {
                ui.fill_path(&path, Color::from_hex_rgb(0x3f51b5));
                let ir = Rect::new(r.x + 0.05, r.center().y, 0., 0.).feather(0.03);
                ui.fill_rect(ir, (*self.icon_proceed, ir));
                ui.text(tl!("proceed"))
                    .pos((ir.right() + r.right() - 0.01) / 2., r.center().y)
                    .anchor(0.5, 0.5)
                    .no_baseline()
                    .size(0.44)
                    .draw_using(&BOLD_FONT);
            });

            r.x -= r.w + 0.02;
            self.btn_retry.render_shadow(ui, r, t, |ui, path| {
                ui.fill_path(&path, Color::from_hex_rgb(0x78909c));
                let ir = Rect::new(r.x + 0.05, r.center().y, 0., 0.).feather(0.03);
                ui.fill_rect(ir, (*self.icon_retry, ir));
                ui.text(tl!("retry"))
                    .pos((ir.right() + r.right() - 0.01) / 2., r.center().y)
                    .anchor(0.5, 0.5)
                    .no_baseline()
                    .size(0.44)
                    .draw_using(&BOLD_FONT);
            });

            // Keep the original position on tablets. Only move up if the actual grade grid overlaps.
            r.x -= r.w + 0.02;
            if self.result.grading.detailed && crate::ui::judgement_grid_area(top).bottom() > r.y {
                r.x += r.w + 0.02;
                r.y -= r.h + 0.02;
            }
            if self.recommended_offset.is_some() {
                self.btn_apply.render_shadow(ui, r, t, |ui, path| {
                    ui.fill_path(&path, Color::from_hex_rgb(0x78909c));
                    ui.text(tl!("apply-offset"))
                        .pos(r.center().x, r.center().y)
                        .anchor(0.5, 0.5)
                        .no_baseline()
                        .size(0.44)
                        .draw_using(&BOLD_FONT);
                });
            }
        }

        if !self.tr_start.is_nan() {
            let p = ((t - self.tr_start) / 0.5).min(1.);
            if p >= 1. {
                self.tr_start = f32::NAN;
            }
            let p = 1. - (1. - p).powi(3);
            let mut r = sr;
            r.y -= r.h * (1. - p);
            rect_shadow(r, 0.01, 0.5);
            let (tex, alpha) = if self.next == 1 {
                (&self.background, 0.3)
            } else {
                (&self.illustration, 0.55)
            };
            ui.fill_rect(r, (**tex, r));
            ui.fill_rect(r, semi_black(alpha));
        }

        Ok(())
    }

    fn next_scene(&mut self, _tm: &mut TimeManager) -> NextScene {
        if !self.tr_start.is_nan() {
            return NextScene::None;
        }
        match self.next {
            0 => NextScene::None,
            1 => self
                .applied_offset
                .map_or(NextScene::Pop, |offset| NextScene::PopWithResult(Box::new(RetryOffset(offset)))),
            2 => {
                if let Some(rec) = &self.best_record {
                    NextScene::PopNWithResult(2, Box::new(rec.clone()))
                } else {
                    NextScene::PopN(2)
                }
            }
            _ => unreachable!(),
        }
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;

    #[test]
    fn offset_recommendation_centers_the_typical_hit_at_the_played_speed() {
        let mut config = Config::default();
        config.offset = 0.03;
        config.speed = 1.5;
        // Six late hits and two badly early hits: the old mean says to move earlier.
        let samples = [-0.180, 0.018, 0.010, -0.150, 0.014, 0.022, 0.016, 0.020];
        assert!(samples.iter().sum::<f64>() < 0.);
        for direction in [-1., 1.] {
            let samples = samples.map(|offset| offset * direction);
            let updated = recommended_offset(&config, &samples).unwrap();
            let chart_delta = (updated - config.offset) as f64;
            let median = direction * 0.015;
            assert!((median - chart_delta / config.speed as f64).abs() < 1e-8);
        }
    }

    #[test]
    fn offset_recommendation_needs_enough_hits_and_respects_the_offset_limit() {
        let mut config = Config::default();
        config.offset = 0.49;
        assert_eq!(recommended_offset(&config, &[0.08; 7]), None);
        assert_eq!(recommended_offset(&config, &[0.0001; 8]), None);
        assert_eq!(recommended_offset(&config, &[0.08; 8]), Some(0.5));
        config.offset = 0.5;
        assert_eq!(recommended_offset(&config, &[0.08; 8]), None);
    }
}

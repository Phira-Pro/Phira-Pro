// 回放播放场景：在 Phira Pro 内直接查看 `.phirar` 回放。
//
// 谱面使用真正的 `GameScene`（View 模式）渲染，
// 回放时把录制好的判定事件按时间戳重放到谱面上（分数 / 连击 / 音符判定位与原
// 局完全一致），触摸帧用于画出手指触点。

use crate::{
    replay::{self, ChartRef, Replay},
    scene::fs_from_path,
};
use anyhow::{Context, Result};
use macroquad::prelude::*;
use prpr::{
    config::{Config, Mods},
    ext::{semi_white, RectExt, BLACK_TEXTURE},
    judge::JudgeStatus,
    scene::{GameMode, GameScene, LoadingScene, NextScene, Scene},
    time::TimeManager,
    ui::{DRectButton, Scroll, Ui},
};
use std::{collections::HashMap, path::PathBuf};

mod keyboard;
mod playback;
pub(crate) use playback::VideoReplay;
use playback::Playback;

pub struct ReplayScene {
    game_scene: GameScene,
    playback: Playback,

    // 回放时钟
    current: f64,
    playing: bool,
    particle_delta: f32,
    speed: f32,

    // 判定 / 触点应用进度

    // 触点插值用（同 phira-monitor 的 PlayerView）
    last_t: f64,

    // UI
    exit: bool,
    btn_back: DRectButton,
    btn_play: DRectButton,
    rate: crate::popup::ChooseButton,
    controls: Vec<DRectButton>,
    expanded: bool,
    controls_visible: bool,
    info_mode: bool,
    info_scroll: Scroll,
    fingers: bool,
    finger_ids: bool,
    ranges: bool,
    saved_playing: bool,
    drag: Option<u64>,
    drag_playing: bool,
    pending_seek: Option<f64>,
    pending_frame_step: bool,
    timeline: Rect,
    a: Option<f64>,
    b: Option<f64>,
    looping: bool,
    errors: Vec<f64>,
    selected_error: Option<usize>,
    frame_fallback: bool,
    checkpoints: Vec<Checkpoint>,
    checkpoint_step: f64,
}

impl ReplayScene {
    #[cfg(test)]
    pub(crate) fn analysis_state(&self) -> (u32, [u32; 8]) {
        (self.game_scene.judge.score(false), self.game_scene.judge.counts())
    }
    pub(crate) fn analysis_pause(&mut self) {
        let _ = self.game_scene.music.pause();
        self.game_scene.sync_replay_block_audio(false);
    }
    pub(crate) fn analysis_contacts(&self, time: f64) -> Vec<String> {
        let mut live = std::collections::BTreeMap::new();
        for (i, e) in self.playback.replay.touches.iter().enumerate().take_while(|(_, e)| e.t as f64 <= time + 1e-6) {
            if e.phase >= 2 {
                live.remove(&e.id);
            } else {
                live.insert(e.id, (i, *e));
            }
        }
        live.values()
            .map(|(i, e)| {
                let p = self.touch_position(vec2(e.x, e.y), *i, time);
                format!("F{} ({:.2},{:.2})", self.playback.finger_numbers[*i], p.x, p.y)
            })
            .collect()
    }
    pub(crate) fn analysis_events(&self) -> Vec<prpr::practice::tools::Event> {
        self.playback.replay
            .judges
            .iter()
            .map(|e| prpr::practice::tools::Event {
                time: e.t,
                line: e.line,
                index: e.note,
                grade: match e.kind {
                    7 => 5,
                    8 => 6,
                    9 => 7,
                    5 => e.head_grade.unwrap_or(0),
                    6 => e.head_grade.unwrap_or(1),
                    g => g,
                },
                diff: e.diff as f64,
                head: matches!(e.kind, 5 | 6),
            })
            .collect()
    }
    pub(crate) fn analysis_tick(&mut self, time: f64, playing: bool, rate: f32, fingers: bool, audio: bool) -> Result<()> {
        let time = time.clamp(0., self.end());
        self.particle_delta = (time - self.current).clamp(0., 0.1) as f32;
        if time < self.current {
            self.seek(time);
        } else {
            self.current = time;
        }
        self.fingers = fingers;
        self.finger_ids = true;
        self.game_scene.res.time = time;
        self.game_scene.res.alpha = 1.;
        self.apply_judges(time, false);
        self.apply_touches(time);
        self.game_scene.tick_replay();
        self.checkpoint();
        self.playing = playing && audio;
        self.speed = rate / self.game_scene.res.config.speed.max(0.05);
        self.game_scene.res.audio.recover_if_needed()?;
        self.sync_music();
        self.game_scene.sync_replay_block_audio(self.playing);
        Ok(())
    }
    pub(crate) fn analysis_render(&mut self, tm: &mut TimeManager, ui: &mut Ui, target: RenderTarget) -> Result<()> {
        self.game_scene.res.camera.render_target = Some(target);
        self.game_scene.set_replay_frame_delta(self.particle_delta);
        self.particle_delta = 0.;
        // Practice leaves the shared scene clock paused. Render the replay with
        // its own unpaused clock so practice pause controls never enter a pane.
        let real = tm.real_time();
        let mut render_clock = TimeManager::manual(Box::new(move || real));
        render_clock.seek_to(self.current);
        self.game_scene.render(&mut render_clock, ui)?;
        let use_keyboard = self.game_scene.res.config.use_keyboard;
        let keys = if use_keyboard { self.playback.visible_keys().to_vec() } else { Vec::new() };
        if self.fingers || keyboard::enabled(use_keyboard, &keys) {
            let fitted = self.game_scene.res.camera.viewport.unwrap_or(ui.viewport);
            let mut touch_ui = Ui::new(ui.text_painter, Some(fitted));
            set_camera(&Camera2D {
                render_target: Some(target),
                ..touch_ui.camera()
            });
            let c = &self.game_scene.res.config;
            if self.fingers {
                for (id, pos, fade) in self.visible_touches() {
                    let alpha = c.touch_point_alpha * fade;
                    touch_ui.fill_circle(pos.x, pos.y, c.touch_point_size, Color { a: alpha, ..BLUE });
                    touch_ui
                        .text(format!("F{id}"))
                        .pos(pos.x, pos.y - c.touch_point_size)
                        .anchor(0.5, 1.)
                        .size(0.28)
                        .color(semi_white(alpha))
                        .draw();
                }
            }
            keyboard::draw(&mut touch_ui, &keys, use_keyboard);
        }
        Ok(())
    }
    pub async fn new(path: PathBuf) -> Result<Self> {
        let replay = replay::load(&path).context("Failed to read the replay")?;
        replay.ensure_playable()?;
        let binding = replay::library::all()?
            .into_iter()
            .find(|i| i.path == path)
            .and_then(|i| i.binding)
            .and_then(|b| b.local_path);
        let candidates = crate::get_data().charts.iter().map(|c| c.local_path.clone()).collect::<Vec<_>>();
        match replay::library::match_chart(&replay, binding.as_deref(), &candidates).await? {
            replay::library::Match::Found(local, verified) => Self::new_bound(path, local, verified).await,
            replay::library::Match::WrongVersion => anyhow::bail!("Chart version mismatch; go to Settings → Charts → Replay files to link the chart used for recording"),
            replay::library::Match::WrongAudio => anyhow::bail!("Chart content matches, but the music version differs from the replay"),
            replay::library::Match::WrongServer => anyhow::bail!("The replay's chart server differs from the current server"),
            replay::library::Match::Missing => anyhow::bail!("The chart this replay needs is missing; go to Settings → Charts → Replay files to download or link it"),
        }
    }
    pub async fn new_bound(path: PathBuf, local_path: String, verified: bool) -> Result<Self> {
        let replay = replay::load(&path).context("Failed to read the replay")?;
        replay.ensure_playable()?;
        let mut fs = fs_from_path(&local_path)?;
        let mut info = prpr::fs::load_info(fs.as_mut()).await?;
        playback::verify_content(&replay, fs.as_mut(), &info).await?;
        if !verified {
            prpr::scene::show_message("Old replay has no content fingerprint; the chart link was not verified").warn();
        }

        info.id = match &replay.chart {
            Some(ChartRef::Id(id)) => Some(*id),
            _ => info.id,
        };
        let mut config = crate::get_data().config.clone();
        let nightcore = playback::configure(&replay, &mut config, &mut info);
        config.res_pack_path = crate::get_data().selected_respack_path()?;
        config.sample_count = 4;

        let (background, illustration) = match LoadingScene::load(fs.as_mut(), &info.illustration).await {
            Ok((ill, bg, _)) => (bg, ill),
            Err(_) => (BLACK_TEXTURE.clone(), BLACK_TEXTURE.clone()),
        };

        let mut game_scene = GameScene::new(GameMode::View, info, config, fs, None, background, illustration, None, None, None).await?;

        game_scene.res.config.mods.set(Mods::NIGHTCORE, nightcore);
        let playback = Playback::new(replay);
        playback.validate_notes(&game_scene)?;
        // 回放不跑正常时钟，必须手动把状态机推过 Starting / BeforeMusic 到 Playing，
        // 否则 `ui()` 会一直停留在开场进度（p≈0），HUD 整体错位、透明度也不对。
        // （不能靠循环调 update 推进：同一帧内 get_time() 不变，状态永远走不出去。）
        let mut tm = TimeManager::from_config(&game_scene.res.config);
        game_scene.enter(&mut tm, None)?;
        tm.seek_to(GameScene::BEFORE_TIME + 0.1);
        game_scene.update(&mut tm)?; // Starting -> BeforeMusic
        tm.seek_to(0.1);
        game_scene.update(&mut tm)?; // BeforeMusic -> Playing
        let _ = game_scene.music.pause();
        let _ = game_scene.music.seek_to(game_scene.offset() as f64);

        let mut errors = playback.replay.judges.iter().filter(|e| matches!(e.kind, 2 | 3)).map(|e| e.t).collect::<Vec<_>>();
        errors.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        let note_count = game_scene.chart.lines.iter().map(|l| l.notes.len()).sum::<usize>().max(1);
        let checkpoint_count = ((16 << 20) / (note_count * 64)).min(32);
        let checkpoint_step = if checkpoint_count == 0 {
            f64::INFINITY
        } else {
            (game_scene.res.track_length / checkpoint_count as f64).max(5.)
        };
        Ok(Self {
            game_scene,
            playback,
            current: 0.,
            playing: false,
            particle_delta: 0.,
            speed: 1.,
            last_t: 0.,
            exit: false,
            btn_back: DRectButton::new(),
            btn_play: DRectButton::new(),
            rate: crate::popup::ChooseButton::new()
                .with_options(replay::transport::RATES.iter().map(|r| format!("{r}×")).collect())
                .with_selected(4)
                .with_compact_popup(),
            controls: (0..21).map(|_| DRectButton::new()).collect(),
            expanded: false,
            fingers: true,
            finger_ids: false,
            ranges: false,
            controls_visible: true,
            info_mode: false,
            info_scroll: Scroll::new(),
            saved_playing: false,
            drag: None,
            drag_playing: false,
            pending_seek: None,
            pending_frame_step: false,
            timeline: Rect::default(),
            a: None,
            b: None,
            looping: false,
            errors,
            selected_error: None,
            frame_fallback: false,
            checkpoints: Vec::new(),
            checkpoint_step,
        })
    }

    pub(crate) fn review_at(&mut self, time: f64) {
        self.playing = false;
        self.seek(time);
        self.sync_music();
    }

    fn restart(&mut self) {
        self.selected_error = None;
        self.pending_seek = None;
        self.pending_frame_step = false;
        self.looping = false;
        self.frame_fallback = false;
        self.rewind_to(0.);
        self.current = 0.;
    }

    /// 跳转到 `t`：先重置谱面/判定状态再静默快进到 `t`。
    ///
    /// 若不重置，`JudgeLineCache`（`update_order` / `above_indices` / `below_indices`）
    /// 与音符的 `judge` 状态都只进不退，往回拖进度条后之前那段音符会"消失"；
    /// 重置 + 重放才能实现真正的"再看一次"。
    fn seek(&mut self, t: f64) {
        let t = t.clamp(0., self.end());
        if (t - self.current).abs() < 1e-9 {
            return;
        }
        self.rewind_to(t);
        self.current = t;
    }

    /// 把谱面与判定状态重置，并静默快进到 `t`（不产生打击特效）。
    fn rewind_to(&mut self, t: f64) {
        self.game_scene.sync_replay_block_audio(false);
        {
            let scene = &mut self.game_scene;
            scene.judge.reset();
            scene.reset_life_display();
            scene.chart.reset();
            scene.bad_notes.clear();
            scene.res.emitter.emitter.reset();
            scene.res.emitter.emitter_square.reset();
            scene.res.judge_line_color = scene.res.res_pack.info.color_perfect();
        }
        self.playback.judge_idx = 0;
        self.playback.touch_idx = 0;
        self.playback.block_frame_idx = 0;
        self.playback.current_touches.clear();
        self.playback.finishing_holds.clear();
        self.playback.reset_keys();
        if let Some(checkpoint) = self.checkpoints.iter().rev().find(|c| c.t <= t) {
            self.game_scene.judge.restore_replay_snapshot(&checkpoint.judge);
            for (line, states) in self.game_scene.chart.lines.iter_mut().zip(&checkpoint.notes) {
                for (note, status) in line.notes.iter_mut().zip(states) {
                    note.judge = status.clone();
                }
            }
            self.playback.judge_idx = checkpoint.judge_idx;
            self.playback.touch_idx = checkpoint.touch_idx;
            self.playback.block_frame_idx = self.playback.replay.frames.partition_point(|time| *time <= checkpoint.t);
            self.game_scene.judge.blocked_finger_ids = checkpoint.blocked_fingers.clone();
            self.playback.current_touches = checkpoint.touches.clone();
            self.playback.finishing_holds = checkpoint.holds.clone();
        }
        self.game_scene.res.time = t;
        self.particle_delta = 0.;
        self.apply_judges(t, true);
        self.apply_touches(t);
        let target = (t + self.game_scene.offset() as f64).max(0.);
        let _ = self.game_scene.music.seek_to(target);
    }

    /// 应用 `t` 时刻之前的所有判定事件到谱面（参照 phira-monitor 的 PlayerView）。
    /// `silent = true` 时不产生打击特效 / 爆炸，用于拖动跳转与回溯快进。
    fn apply_judges(&mut self, t: f64, silent: bool) {
        self.apply_judges_with_audio(t, silent, !silent);
    }

    fn apply_judges_with_audio(&mut self, time: f64, silent: bool, audio: bool) {
        self.playback.apply_judges(&mut self.game_scene, time, silent, audio);
    }

    fn apply_touches(&mut self, time: f64) {
        self.playback.apply_touches(&mut self.game_scene, time);
    }

    fn step_to(&mut self, t: f64) {
        if t >= self.current {
            self.particle_delta = (t - self.current).max(0.) as f32;
            self.current = t;
            return;
        }
        // Rebuild only the visible effect tail when stepping backwards. Full
        // seeks stay silent; this never recommits a score twice or plays old SFX.
        let lifetime = self.game_scene.res.emitter.emitter.config.lifetime.max(0.5) as f64;
        let start = (t - lifetime).max(0.);
        self.rewind_to(start);
        let mut previous = start;
        while let Some(event) = self.playback.replay.judges.get(self.playback.judge_idx).filter(|e| e.t <= t).copied() {
            self.advance_particles((event.t - previous).max(0.) as f32);
            self.game_scene.res.time = event.t;
            self.game_scene.tick_replay();
            self.apply_judges_with_audio(event.t, false, false);
            previous = event.t;
        }
        self.advance_particles((t - previous).max(0.) as f32);
        self.current = t;
        self.particle_delta = 0.;
    }
    fn advance_particles(&mut self, dt: f32) {
        self.game_scene.res.emitter.emitter.advance(dt);
        self.game_scene.res.emitter.emitter_square.advance(dt);
    }
    fn touch_position(&self, pos: Vec2, index: usize, time: f64) -> Vec2 {
        self.playback.touch_position(pos, index, time)
    }

    fn visible_touches(&self) -> Vec<(u64, Vec2, f32)> {
        self.playback.visible_touches(self.current)
    }
    fn queue_seek(&mut self, t: f64) {
        self.selected_error = None;
        self.frame_fallback = false;
        if self.a.zip(self.b).is_some_and(|(a, b)| t < a || t >= b) {
            self.looping = false;
        }
        self.pending_seek = Some(t);
        self.pending_frame_step = false;
    }
    fn checkpoint(&mut self) {
        if !self.checkpoint_step.is_finite() {
            return;
        }
        if self.checkpoints.last().is_some_and(|c| self.current < c.t + self.checkpoint_step) {
            return;
        }
        self.checkpoints.push(Checkpoint {
            t: self.current,
            judge_idx: self.playback.judge_idx,
            touch_idx: self.playback.touch_idx,
            judge: self.game_scene.judge.replay_snapshot(),
            notes: self
                .game_scene
                .chart
                .lines
                .iter()
                .map(|l| l.notes.iter().map(|n| n.judge.clone()).collect())
                .collect(),
            touches: self.playback.current_touches.clone(),
            holds: self.playback.finishing_holds.clone(),
            blocked_fingers: self.game_scene.judge.blocked_finger_ids.clone(),
        });
    }
    fn control(&mut self, i: usize) {
        use replay::transport::{error_index, frame_step};
        if matches!(i, 10 | 15 | 16 | 17) && self.playback.replay.touches.is_empty() {
            prpr::scene::show_message("This replay has no recorded touches; they can't be shown or adjusted").warn();
            return;
        }
        match i {
            0 => self.restart(),
            1 => self.queue_seek((self.pending_seek.unwrap_or(self.current) - 5.).max(0.)),
            2 => self.queue_seek((self.pending_seek.unwrap_or(self.current) + 5.).min(self.end())),
            3..=6 => {
                self.playing = false;
                let (target, recorded) =
                    frame_step(&self.playback.replay.frames, self.pending_seek.unwrap_or(self.current), [-10, -1, 1, 10][i - 3], self.end());
                self.queue_seek(target);
                self.pending_frame_step = true;
                self.frame_fallback = !recorded;
            }
            7 => {
                self.a = Some(self.current);
                if self.b.is_some_and(|b| b <= self.current + 0.05) {
                    self.b = None;
                    self.looping = false;
                }
            }
            8 => {
                if self.a.is_some_and(|a| self.current - a >= 0.05) {
                    self.b = Some(self.current);
                    self.looping = true;
                } else {
                    prpr::scene::show_message("Set A first, then set B at least 50 ms later").warn();
                }
            }
            9 => {
                if self.a.is_some() && self.b.is_some() {
                    self.looping = !self.looping;
                } else {
                    prpr::scene::show_message("Set A and B before enabling the loop").warn();
                }
            }
            10 => self.fingers = !self.fingers,
            11 => self.expanded = !self.expanded,
            12 | 13 => {
                if let Some(index) = error_index(&self.errors, self.pending_seek.unwrap_or(self.current), i == 13, self.selected_error) {
                    let target = (self.errors[index] - 1.).max(0.);
                    self.queue_seek(target);
                    self.selected_error = Some(index);
                    self.playing = false;
                } else {
                    prpr::scene::show_message(if self.errors.is_empty() {
                        "The replay has no BAD / MISS"
                    } else if i == 13 {
                        "This is the last miss"
                    } else {
                        "No earlier miss"
                    });
                }
            }
            14 => {
                if self.playback.replay.settings.is_some() {
                    self.ranges = !self.ranges;
                } else {
                    prpr::scene::show_message("Old replay has no judgement config; the original judgement windows can't be shown").warn();
                }
            }
            15 => self.finger_ids = !self.finger_ids,
            16 => {
                self.fingers = true;
                self.game_scene.res.config.touch_point_size = if self.game_scene.res.config.touch_point_size > 0.035 {
                    0.012
                } else {
                    self.game_scene.res.config.touch_point_size + 0.008
                }
            }
            17 => {
                self.fingers = true;
                self.game_scene.res.config.touch_point_alpha = if self.game_scene.res.config.touch_point_alpha >= 0.9 {
                    0.25
                } else {
                    self.game_scene.res.config.touch_point_alpha + 0.25
                }
            }
            18 => {
                self.a = None;
                self.b = None;
                self.looping = false;
            }
            19 => self.controls_visible = !self.controls_visible,
            20 => {
                self.info_mode = !self.info_mode;
                self.info_scroll.y_scroller.reset();
            }
            _ => {}
        }
    }
}
struct Checkpoint {
    t: f64,
    judge_idx: usize,
    touch_idx: usize,
    judge: prpr::judge::ReplayJudgeState,
    notes: Vec<Vec<JudgeStatus>>,
    touches: HashMap<u64, (Vec2, usize)>,
    holds: HashMap<(u32, u32), f64>,
    blocked_fingers: std::collections::HashSet<u64>,
}

impl Scene for ReplayScene {
    fn plugin_overlay(&self, _tm: &TimeManager) -> Option<prpr::extensions::Overlay> {
        Some(prpr::extensions::Overlay::Replay)
    }

    fn enter(&mut self, tm: &mut TimeManager, _target: Option<RenderTarget>) -> Result<()> {
        tm.reset();
        // `real_time()` 是「自 app 启动起」的绝对时间，必须在这里对齐，否则首帧 dt 巨大，
        // 回放会一帧直接跳到结尾。
        self.last_t = tm.real_time();
        Ok(())
    }

    fn pause(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.saved_playing = if self.drag.is_some() { self.drag_playing } else { self.playing };
        self.playing = false;
        self.drag = None;
        let _ = self.game_scene.music.pause();
        self.game_scene.sync_replay_block_audio(false);
        tm.pause();
        Ok(())
    }

    fn resume(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.playing = self.saved_playing;
        tm.resume();
        self.last_t = tm.real_time();
        Ok(())
    }

    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        let t = tm.real_time() as f32;
        if self.controls[19].touch(touch, t) {
            self.control(19);
            return Ok(true);
        }
        if !self.controls_visible {
            return Ok(false);
        }
        if self.rate.top_touch(touch, t) {
            return Ok(true);
        }
        if matches!(touch.phase, TouchPhase::Started) && self.timeline.contains(touch.position) {
            self.drag = Some(touch.id);
            self.drag_playing = self.playing;
            self.playing = false;
        }
        if self.drag == Some(touch.id) {
            let p = ((touch.position.x - self.timeline.x) / self.timeline.w).clamp(0., 1.);
            if !matches!(touch.phase, TouchPhase::Cancelled) {
                self.queue_seek(self.end() * p as f64);
            }
            if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.drag = None;
                self.playing = self.drag_playing;
            }
            return Ok(true);
        }
        if self.btn_back.touch(touch, t) {
            self.exit = true;
            return Ok(true);
        }
        if self.btn_play.touch(touch, t) {
            if !self.playing && self.current >= self.end() - 0.01 {
                self.restart();
            }
            self.playing = !self.playing;
            return Ok(true);
        }
        if self.rate.touch(touch, t) {
            return Ok(true);
        }
        if self.expanded && self.controls[20].touch(touch, t) {
            self.control(20);
            return Ok(true);
        }
        if self.expanded && self.info_mode && self.info_scroll.touch(touch, t) {
            return Ok(true);
        }
        for i in 0..19 {
            if !matches!(i, 0 | 1 | 2 | 11 | 12 | 13) && (!self.expanded || self.info_mode) {
                continue;
            }
            if self.controls[i].touch(touch, t) {
                self.control(i);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        let dt = (tm.real_time() - self.last_t).clamp(0., 0.25);
        self.last_t = tm.real_time();
        self.rate.update(tm.real_time() as f32);
        self.info_scroll.update(tm.real_time() as f32);
        if self.rate.changed() {
            self.speed = replay::transport::RATES[self.rate.selected()];
        }
        self.particle_delta = 0.;
        if let Some(target) = self.pending_seek.take() {
            if std::mem::take(&mut self.pending_frame_step) {
                self.step_to(target);
            } else {
                self.seek(target);
            }
        }
        if self.playing {
            self.particle_delta = dt as f32 * self.speed * self.game_scene.res.config.speed;
            let target = self.current + dt * self.speed as f64 * self.game_scene.res.config.speed as f64;
            if let Some(target) = replay::transport::loop_target(target, self.a, self.b, self.looping) {
                self.seek(target);
            } else {
                self.current = target.min(self.end());
                if target >= self.end() {
                    self.playing = false;
                }
            }
        }
        let _ = self.game_scene.res.audio.recover_if_needed();
        self.game_scene.res.time = self.current;
        self.game_scene.res.alpha = 1.;
        self.apply_judges(self.current, false);
        self.apply_touches(self.current);
        // Playback indicators are composited after GameScene, in its fitted
        // chart viewport; gameplay HUD/post-processing must not hide them.
        self.game_scene.touch_points.clear();
        self.game_scene.res.config.chart_debug = self.ranges;
        self.game_scene.res.config.chart_debug_note = self.ranges;
        self.game_scene.tick_replay();
        self.checkpoint();
        self.sync_music();
        self.game_scene.sync_replay_block_audio(self.playing);
        Ok(())
    }

    fn render(&mut self, tm: &mut TimeManager, ui: &mut Ui) -> Result<()> {
        set_camera(&ui.camera());
        clear_background(Color::new(0.06, 0.08, 0.10, 1.));
        let t = tm.real_time() as f32;
        let height = if !self.controls_visible {
            0.
        } else if self.expanded {
            0.53
        } else {
            0.23
        };
        let vp = ui.viewport;
        let console_pixels = (height * vp.2 as f32 / 2.).round() as i32;
        let chart_vp = (vp.0, vp.1 + console_pixels, vp.2, (vp.3 - console_pixels).max(1));
        {
            let mut chart_ui = Ui::new(ui.text_painter, Some(chart_vp));
            self.game_scene.set_replay_frame_delta(self.particle_delta);
            self.particle_delta = 0.;
            self.game_scene.render(tm, &mut chart_ui)?;
            let use_keyboard = self.game_scene.res.config.use_keyboard;
            let keys = if use_keyboard { self.playback.visible_keys().to_vec() } else { Vec::new() };
            if self.fingers || keyboard::enabled(use_keyboard, &keys) {
                let fitted = self.game_scene.res.camera.viewport.unwrap_or(chart_vp);
                let mut touch_ui = Ui::new(chart_ui.text_painter, Some(fitted));
                set_camera(&touch_ui.camera());
                let config = &self.game_scene.res.config;
                if self.fingers {
                    for (id, pos, fade) in self.visible_touches() {
                        let alpha = config.touch_point_alpha * fade;
                        touch_ui.fill_circle(pos.x, pos.y, config.touch_point_size, Color { a: alpha, ..BLUE });
                        if self.finger_ids {
                            touch_ui
                                .text(format!("F{}", id))
                                .pos(pos.x, pos.y - config.touch_point_size - 0.008)
                                .anchor(0.5, 1.)
                                .no_baseline()
                                .size(0.32 * vp.2 as f32 / fitted.2 as f32)
                                .color(semi_white(alpha))
                                .draw();
                        }
                    }
                }
                keyboard::draw(&mut touch_ui, &keys, use_keyboard);
            }
        }
        set_camera(&ui.camera());
        self.controls[19].render_text(
            ui,
            panel_cell(7, 1, -ui.top + 0.065, 0.055),
            t,
            if self.controls_visible { "Hide controls" } else { "Show controls" },
            0.30,
            false,
        );
        if !self.controls_visible {
            self.timeline = Rect::default();
            return Ok(());
        }
        let y = ui.top - height;
        ui.fill_rect(Rect::new(-1., y, 2., height), Color::new(0.08, 0.10, 0.13, 1.));
        let timeline = Rect::new(-0.94, y + 0.025, 1.88, 0.012);
        self.timeline = Rect::new(timeline.x, timeline.y - 0.02, timeline.w, 0.055);
        ui.fill_path(&timeline.rounded(0.006), semi_white(0.2));
        let position = self.pending_seek.unwrap_or(self.current);
        ui.fill_path(&Rect::new(timeline.x, timeline.y, timeline.w * (position / self.end().max(0.001)) as f32, timeline.h).rounded(0.006), WHITE);
        for error in &self.errors {
            ui.fill_rect(Rect::new(timeline.x + timeline.w * (*error / self.end()) as f32, timeline.y - 0.004, 0.002, 0.02), RED);
        }
        for (marker, label) in [(self.a, "A"), (self.b, "B")] {
            if let Some(time) = marker {
                let x = timeline.x + timeline.w * (time / self.end()) as f32;
                ui.fill_rect(Rect::new(x, timeline.y - 0.008, 0.003, 0.028), SKYBLUE);
                ui.text(label).pos(x, y + 0.05).size(0.28).draw();
            }
        }
        let cy = y + 0.062;
        let bh = 0.067;
        self.btn_back.render_text(ui, panel_cell(0, 1, cy, bh), t, "Back", 0.34, false);
        self.btn_play
            .render_text(ui, panel_cell(1, 1, cy, bh), t, if self.playing { "Pause" } else { "Play" }, 0.34, false);
        for (i, label) in [(0, "Restart"), (1, "−5s"), (2, "+5s")] {
            self.controls[i].render_text(ui, panel_cell(i + 2, 1, cy, bh), t, label, 0.34, false);
        }
        self.rate.render(ui, panel_cell(5, 1, cy, bh), t);
        self.controls[12].render_text(ui, panel_cell(6, 1, cy, bh), t, "Previous miss", 0.33, false);
        self.controls[13].render_text(ui, panel_cell(7, 1, cy, bh), t, "Next miss", 0.33, false);
        self.controls[11].render_text(
            ui,
            panel_cell(7, 1, cy + 0.09, bh),
            t,
            if self.expanded { "Collapse analysis" } else { "Expand analysis" },
            0.33,
            self.expanded,
        );
        ui.text(format!("{} / {}", clock(position), clock(self.end())))
            .pos(panel_cell(6, 1, cy, bh).right(), cy + 0.09 + bh / 2.)
            .anchor(1., 0.5)
            .no_baseline()
            .size(0.31)
            .max_width(panel_cell(5, 2, cy, bh).w)
            .draw();
        let name = self.playback.replay.meta.player.as_deref().unwrap_or("Player not recorded");
        let diff = if self.playback.replay.has_diffs {
            self.playback.replay.judges[..self.playback.judge_idx]
                .last()
                .map(|e| {
                    if e.kind == 3 {
                        "MISS · no tap error".into()
                    } else if self
                        .game_scene
                        .chart
                        .lines
                        .get(e.line as usize)
                        .and_then(|l| l.notes.get(e.note as usize))
                        .is_some_and(|n| matches!(n.kind, prpr::core::NoteKind::Click | prpr::core::NoteKind::Hold { .. }))
                    {
                        format!("{} {:+.2}ms", kind_name(e.head_grade.unwrap_or(e.kind)), e.diff * 1000.)
                    } else {
                        format!("{} · untimed judgement", kind_name(e.kind))
                    }
                })
                .unwrap_or_default()
        } else {
            "Old replay: error not recorded".into()
        };
        let recorded_rate = if self.playback.replay.has_speed {
            format!("Recorded {:.2}×", self.game_scene.res.config.speed)
        } else {
            "Recording speed not recorded".into()
        };
        ui.text(format!("{name} · {recorded_rate} · Viewing {:.2}× · {diff}", self.speed))
            .pos(-0.94, cy + 0.09 + bh / 2.)
            .anchor(0., 0.5)
            .no_baseline()
            .size(0.34)
            .max_width(panel_cell(0, 5, cy, bh).w)
            .color(semi_white(0.7))
            .draw();
        if self.expanded {
            let y = cy + 0.18;
            if self.info_mode {
                self.controls[20].render_text(ui, panel_cell(6, 2, y, 0.065), t, "Back to analysis", 0.34, true);
                let lines = recording_info(&self.playback.replay, &self.game_scene.res.config);
                let info_width = panel_cell(0, 6, y, bh).w;
                self.info_scroll.size((info_width, 0.22));
                ui.scope(|ui| {
                    ui.dx(-0.94);
                    ui.dy(y);
                    self.info_scroll.render(ui, |ui| {
                        for (i, line) in lines.iter().enumerate() {
                            ui.text(line).pos(0., i as f32 * 0.052).size(0.34).max_width(info_width - 0.02).draw();
                        }
                        (info_width, lines.len() as f32 * 0.052)
                    });
                });
                for index in [3, 4, 5, 6, 7, 8, 9, 10, 14, 15, 16, 17, 18] {
                    self.controls[index].invalidate();
                }
                self.rate.render_top(ui, t, 1.);
                return Ok(());
            }
            let labels = ["−10 frames", "−1 frame", "+1 frame", "+10 frames", "Set A", "Set B", "A–B loop", "Clear A/B"];
            for (n, label) in labels.iter().enumerate() {
                let index = if n == 7 { 18 } else { n + 3 };
                self.controls[index].render_text(
                    ui,
                    panel_cell(n, 1, y, bh),
                    t,
                    *label,
                    0.34,
                    match index {
                        9 => self.looping,
                        _ => false,
                    },
                );
            }
            let y = y + 0.08;
            let size_label = format!("Size {:.0}", self.game_scene.res.config.touch_point_size * 1000.);
            let alpha_label = format!("Opacity {:.0}%", self.game_scene.res.config.touch_point_alpha * 100.);
            for (n, (index, label, active)) in [
                (10, if self.playback.replay.touches.is_empty() { "Touches not recorded" } else { "Touches" }, self.fingers),
                (15, "Touch ID", self.finger_ids),
                (16, size_label.as_str(), false),
                (17, alpha_label.as_str(), false),
                (
                    14,
                    if self.playback.replay.settings.is_some() {
                        "Judgement range"
                    } else {
                        "Range not recorded"
                    },
                    self.ranges,
                ),
            ]
            .iter()
            .enumerate()
            {
                self.controls[*index].render_text(ui, panel_cell(n, if n == 4 { 2 } else { 1 }, y, bh), t, *label, 0.34, *active);
            }
            let frame = if self.playback.replay.frames.is_empty() || self.frame_fallback {
                "No consecutive recorded frames · 60 Hz reference step".into()
            } else {
                format!("Recorded frame {}/{}", self.playback.replay.frames.partition_point(|t| *t <= self.current), self.playback.replay.frames.len())
            };
            self.controls[20].render_text(ui, panel_cell(6, 2, y, bh), t, "Recording info", 0.34, false);
            ui.text(frame)
                .pos(0.94, y + 0.078)
                .anchor(1., 0.)
                .size(0.29)
                .max_width(0.66)
                .color(semi_white(0.6))
                .draw();
            let info = format!(
                "{} · {} · {} · {}",
                self.playback.replay.meta.name,
                self.playback.replay.meta.level,
                self.playback.replay
                    .meta
                    .recorded_at
                    .map(|time| crate::history::Record { time, ..Default::default() }.time_text())
                    .unwrap_or("Time not recorded".into()),
                self.playback.replay.meta.fingerprint.as_ref().map_or("Content fingerprint not recorded", |_| "Chart content verified")
            );
            ui.text(info)
                .pos(-0.94, y + 0.078)
                .size(0.32)
                .max_width(1.20)
                .color(semi_white(0.6))
                .draw();
            if self.ranges {
                let windows = self.game_scene.res.config.judge_windows();
                ui.text(format!(
                    "Recording window (ms): PERFECT −{:.1}/+{:.1} · GOOD −{:.1}/+{:.1} · BAD −{:.1}/+{:.1}",
                    windows.early[1] * 1000.,
                    windows.late[1] * 1000.,
                    windows.early[2] * 1000.,
                    windows.late[2] * 1000.,
                    windows.early[3] * 1000.,
                    windows.late[3] * 1000.
                ))
                .pos(-0.94, y + 0.12)
                .size(0.30)
                .max_width(1.88)
                .draw();
            }
        } else {
            for index in [3, 4, 5, 6, 7, 8, 9, 10, 14, 15, 16, 17, 18, 20] {
                self.controls[index].invalidate();
            }
        }
        self.rate.render_top(ui, t, 1.);
        Ok(())
    }

    fn next_scene(&mut self, _tm: &mut TimeManager) -> NextScene {
        if self.exit {
            NextScene::Pop
        } else {
            NextScene::None
        }
    }
}

impl ReplayScene {
    fn end(&self) -> f64 {
        self.game_scene
            .res
            .track_length
            .max(self.playback.replay.judges.last().map_or(0., |e| e.t + 0.001))
    }

    /// 让音乐跟随回放时钟：播放 / 暂停、倍速，并在拖动进度后重新对齐。
    ///
    /// `res.time` 与音乐位置差一个谱面偏移量（`GameScene::offset`），所以目标位置要补上它。
    fn sync_music(&mut self) {
        let target = (self.current + self.game_scene.offset() as f64).max(0.);
        let music = &mut self.game_scene.music;
        if self.playing {
            music.try_set_playback_rate((self.speed * self.game_scene.res.config.speed).max(0.05) as f64);
            if (music.position() - target).abs() > 0.12 {
                let _ = music.seek_to(target);
            }
            if music.paused() {
                let _ = music.play();
            }
        } else if !music.paused() {
            let _ = music.pause();
        } else if (music.position() - target).abs() > 0.12 {
            let _ = music.seek_to(target);
        }
    }
}

fn clock(t: f64) -> String {
    format!("{}:{:05.2}", t.max(0.) as u64 / 60, t.max(0.) % 60.)
}
/// All console rows share the timeline's edges and an eight-column grid.
fn panel_cell(column: usize, span: usize, y: f32, height: f32) -> Rect {
    const GAP: f32 = 0.02;
    const WIDTH: f32 = (1.88 - GAP * 7.) / 8.;
    Rect::new(-0.94 + column as f32 * (WIDTH + GAP), y, WIDTH * span as f32 + GAP * (span - 1) as f32, height)
}
fn kind_name(kind: u8) -> &'static str {
    match kind {
        0 => "PERFECT",
        1 => "GOOD",
        2 => "BAD",
        3 => "MISS",
        4 => "PERFECT+",
        5 => "HOLD PERFECT",
        6 => "HOLD GOOD",
        7 => "GREAT",
        8 => "OK",
        9 => "MEH",
        _ => "?",
    }
}

fn recording_info(replay: &Replay, config: &Config) -> Vec<String> {
    let on = |v| if v { "on" } else { "off" };
    let mut lines = vec![
        format!(
            "Player: {} · ID {} (from file)",
            replay.meta.player.as_deref().unwrap_or("Not recorded"),
            replay.meta.player_id.map_or("Not recorded".into(), |id| id.to_string())
        ),
        format!(
            "Time: {}",
            replay
                .meta
                .recorded_at
                .map_or("Not recorded".into(), |time| crate::history::Record { time, ..Default::default() }.time_text())
        ),
        format!("Chart: {} · {}", replay.meta.name, replay.meta.level),
        format!("Chart source: {}", replay.meta.server.as_deref().unwrap_or("Not recorded / local chart")),
        format!(
            "Chart version: {}",
            replay
                .chart_updated
                .map_or("Update time not recorded".into(), |time| crate::history::Record { time, ..Default::default() }.time_text())
        ),
        format!(
            "Chart content: {} · Music: {}",
            if replay.meta.fingerprint.is_some() {
                "Verified"
            } else {
                "Fingerprint not recorded"
            },
            if replay.meta.audio_fingerprint.is_some() {
                "Verified"
            } else {
                "Fingerprint not recorded"
            }
        ),
        format!(
            "Recording speed: {} · viewing speed is set separately",
            if replay.has_speed {
                format!("{:.2}×", config.speed)
            } else {
                "Not recorded".into()
            }
        ),
        format!("Recording offset: {:+.2} ms · Mods: {:?}", replay.offset * 1000., config.mods),
        format!("Data: {} judgements · {} touches · {} recorded frames", replay.judges.len(), replay.touches.len(), replay.frames.len()),
    ];
    if let Some(result) = &replay.meta.result {
        lines.push(format!("Original score: {:07} · {:.2}% · MAX COMBO {}", result.score, result.accuracy * 100., result.max_combo));
        if let Some(counts) = result.grade_counts {
            for (id, label) in prpr::judge::visible_grades(result.grading.unwrap_or(replay.grading)) {
                lines.push(format!("{label}: {}", counts[id]));
            }
        } else {
            lines.push(format!("PERFECT (incl. PERFECT+) / GOOD / BAD / MISS: {:?}", result.counts));
        }
    } else {
        lines.push("Original score: not recorded".into());
    }
    if let Some(s) = &replay.settings {
        lines.push(format!(
            "Judgement: {} · PERFECT+ {} · detailed judgement {}",
            if matches!(s.algorithm, prpr::config::JudgeAlgorithm::Phigros) {
                "Phigros"
            } else {
                "Phira Pro"
            },
            on(s.grading.perfect_plus),
            on(s.grading.detailed)
        ));
        let windows = config.judge_windows();
        for (i, label) in ["PERFECT+", "PERFECT", "GOOD", "BAD"].iter().enumerate() {
            lines.push(format!("{label}: −{:.2}ms / +{:.2}ms", windows.early[i] * 1000., windows.late[i] * 1000.));
        }
        if s.grading.detailed {
            for (i, label) in ["GREAT", "OK", "MEH"].iter().enumerate() {
                lines.push(format!("{label}: −{:.2}ms / +{:.2}ms", windows.extended_early[i] * 1000., windows.extended_late[i] * 1000.));
            }
        }
        lines.push(format!("Strict judgement {} · fullscreen judgement {} · no combo score {}", on(s.strict), on(s.fullscreen), on(s.no_combo_score)));
        lines.push(format!("Drag protect {} · flick protect {} · hold tail {}", on(s.drag_protect), on(s.flick_protect), on(s.hold_tail)));
        let compensation = if replay.gameplay.as_ref().is_some_and(|settings| settings.input_time_corrected) {
            "Input delay compensation"
        } else {
            "Extra late-side tolerance"
        };
        lines.push(format!("{compensation} {:.2} ms, theoretical scoring {}", s.late_ms, on(replay.theoretical_score)));
        if matches!(s.algorithm, prpr::config::JudgeAlgorithm::Phigros) {
            let p = &s.phigros;
            lines.push(format!(
                "Drag window −{:.2}/+{:.2} ms · flick multiplier −{:.2}/+{:.2}",
                p.drag_sides()[0],
                p.drag_sides()[1],
                p.flick_sides()[0],
                p.flick_sides()[1]
            ));
            lines.push(format!("Tap width {:.2} · special note width {:.2}", p.tap_width, p.special_width));
            lines.push(format!("BAD edge {:.2} · shrink factor {:.2} · error divisor {:.2}", p.bad_edge, p.bad_shrink_factor, p.metric_divisor));
            lines.push(format!("Protection delta {:.2} ms · Hold protection {} frames", p.protection_ms, p.hold_safe_frames));
            lines.push(format!("Hold tail {:.2} ms · delayed Miss {:.2} ms", p.hold_tail_ms, p.hold_delayed_miss_ms));
            lines.push(format!("Special note early {:.2} ms · frame compensation {} · overrun delay {}", p.special_early_ms, on(p.frame_compensation), on(p.late_overrun)));
            lines.push(format!("Strict early window {:?} · late window {:?} ms", p.strict_sides()[0], p.strict_sides()[1]));
            lines.push(format!("Flick speed {:.3} · reference DPI {:.1} · device DPI {:.1}", p.flick_speed, p.flick_dpi, p.device_dpi));
            lines.push(format!("Sampling {:.1} Hz · displacement factor {:.2} · min projection {:.3}", p.flick_sample_hz, p.flick_multiplier, p.flick_projection_min));
        }
    } else {
        lines.push("Old format has no full judgement config; the original windows can't be inferred.".into());
    }
    if let Some(g) = &replay.gameplay {
        let capacity = prpr::config::Config::hp_capacity_for_scale(g.hp_scale);
        lines.push(format!(
            "Health bar {}, regen disabled {}, damage {:.2}×, max health {}, keyboard {}",
            on(g.hp_mode),
            on(g.hp_disable_healing),
            g.hp_amount,
            capacity,
            on(g.use_keyboard)
        ));
    }
    lines
}

// This graphics suite uses prpr's record-gated inspection hooks. Keep ordinary
// library tests buildable without them; CI separately compiles the full suite.
#[cfg(all(test, target_os = "windows", record))]
mod tests;

#[cfg(all(test, target_os = "windows"))]
mod fixtures;

#[cfg(all(test, target_os = "windows"))]
mod export_tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "replay/feedback_tests.rs"]
mod feedback_tests;

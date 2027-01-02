//! Judgement system

use crate::{
    config::{Config, JudgeAlgorithm, JudgeWindows, Mods},
    core::{BadNote, Chart, NoteKind, Point, Resource, Vector, NOTE_WIDTH_RATIO_BASE},
    ext::{get_viewport, NotNanExt},
};
use macroquad::prelude::{
    utils::{register_input_subscriber, repeat_all_miniquad_input},
    *,
};
use miniquad::{EventHandler, MouseButton};
use once_cell::sync::Lazy;
use sasa::{PlaySfxParams, Sfx};
use serde::Serialize;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    mem,
    num::FpCategory,
};

pub const FLICK_SPEED_THRESHOLD: f32 = 0.8;
#[cfg(not(closed))]
mod health;
#[cfg(test)]
#[path = "judge/input_tests.rs"]
mod input_tests;
mod phigros;
#[cfg(test)]
#[path = "judge/rpe_next_tests.rs"]
mod rpe_next_tests;
#[cfg(test)]
#[path = "judge/stationary_tests.rs"]
mod stationary_tests;
mod touch_frame;
/// Perfect+（Perfect+）的默认窗口。比 Perfect 更严格，且不参与准确率/分数计算。
pub const LIMIT_PERFECT_PLUS: f64 = 0.016;
pub const LIMIT_PERFECT: f64 = 0.08;
pub const LIMIT_GOOD: f64 = 0.16;
pub const LIMIT_BAD: f64 = 0.22;
pub const UP_TOLERANCE: f64 = 0.05;
pub const DIST_FACTOR: f64 = 0.2;
/// Horizontal hit tolerance shared by input matching and note diagnostics.
pub const X_DIFF_MAX: f64 = 0.21 / (16. / 9.) * 2.;
/// 结算判定分布图的桶数。
pub const HIST_BUCKETS: usize = 21;
/// 结算判定分布图的半宽（毫秒）：横轴覆盖 -HIST_MAX_MS .. +HIST_MAX_MS。
pub const HIST_MAX_MS: f64 = 200.;

#[derive(Debug, Clone)]
pub enum HitSound {
    None,
    Click,
    Flick,
    Drag,
    Custom(String),
}

impl HitSound {
    pub fn play(&self, res: &mut Resource) {
        if res.config.has_mod(Mods::PERFECT_SOUND) || (res.config.practice_active && res.config.practice.correct_sound) {
            return;
        }
        self.play_chart_cue(res);
    }

    fn play_chart_cue(&self, res: &mut Resource) {
        match self {
            HitSound::None => {}
            HitSound::Click => play_sfx(&mut res.sfx_click, &res.config),
            HitSound::Flick => play_sfx(&mut res.sfx_flick, &res.config),
            HitSound::Drag => play_sfx(&mut res.sfx_drag, &res.config),
            HitSound::Custom(s) => {
                if let Some(sfx) = res.extra_sfxs.get_mut(s) {
                    play_sfx(sfx, &res.config);
                }
            }
        }
    }

    pub fn default_from_kind(kind: &NoteKind) -> Self {
        match kind {
            NoteKind::Click => HitSound::Click,
            NoteKind::Flick => HitSound::Flick,
            NoteKind::Drag => HitSound::Drag,
            NoteKind::Hold { .. } => HitSound::Click,
        }
    }
}

pub fn play_sfx(sfx: &mut Sfx, config: &Config) {
    if config.volume_sfx <= 1e-2 {
        return;
    }
    let _ = sfx.play(PlaySfxParams {
        amplifier: config.volume_sfx,
    });
}

#[cfg(all(not(target_os = "windows"), not(target_os = "ios")))]
pub fn get_uptime() -> f64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let ret = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    assert!(ret == 0);
    time.tv_sec as f64 + time.tv_nsec as f64 * 1e-9
}

#[cfg(target_os = "ios")]
pub fn get_uptime() -> f64 {
    objc2_foundation::NSProcessInfo::processInfo().systemUptime()
}

#[cfg(target_os = "windows")]
pub fn get_uptime() -> f64 {
    miniquad::native::windows::get_uptime()
}

pub struct FlickTracker {
    threshold: f32,
    last_point: Point,
    last_delta: Option<Vector>,
    last_time: f32,
    flicked: bool,
    stopped: bool,
}

impl FlickTracker {
    pub fn new(_dpi: u32, time: f32, point: Point) -> Self {
        // TODO maybe a better approach?
        let dpi = 275;
        Self {
            threshold: FLICK_SPEED_THRESHOLD * dpi as f32 / 386.,
            last_point: point,
            last_delta: None,
            last_time: time,
            flicked: false,
            stopped: true,
        }
    }

    pub fn push(&mut self, time: f32, position: Point) {
        let delta = position - self.last_point;
        self.last_point = position;
        let dt = time - self.last_time;
        self.last_time = time;
        if dt <= 0. || !dt.is_finite() {
            return;
        }
        if delta.norm_squared() <= f32::EPSILON * f32::EPSILON {
            self.stopped = true;
            return;
        }
        if let Some(last_delta) = &self.last_delta {
            let speed = delta.dot(last_delta) / dt;
            if speed < self.threshold {
                self.stopped = true;
            }
            if self.stopped && !self.flicked {
                self.flicked = delta.magnitude() / dt >= self.threshold * 2.;
            }
            // if speed < self.threshold || self.stopped {
            // self.stopped = delta.magnitude() / dt < self.threshold * 5.;
            // self.flicked = self.threshold <= speed;
            // if self.flicked {
            // warn!("new flick!");
            // }
            // }
        }
        self.last_delta = Some(delta.normalize());
    }
}

#[derive(Debug, Clone)]
pub enum JudgeStatus {
    NotJudged,
    PreJudge,
    Judged,
    Hold(bool, f64, f64, bool, f64, Judgement), // perfect, at, diff, pre-judge, up-time, head-grade
}

impl JudgeStatus {
    /// A successful score before a hold's tail must not acquire the Miss rendering state.
    /// Shared with event replay so early completion has the same visual lifetime.
    pub fn finish_hold_score(&mut self, time: f64, tail: f64) -> bool {
        if time < tail {
            if let Self::Hold(_, _, _, ref mut scored, _, _) = self {
                *scored = true;
                return true;
            }
        }
        false
    }
}

#[repr(u8)]
#[derive(Debug, Copy, Clone, PartialEq, Serialize)]
pub enum Judgement {
    Perfect,
    Good,
    Bad,
    Miss,
    /// Perfect+（Perfect+）：比 Perfect 更严格，但只作为 Perfect 的子分类，
    /// 不改变准确率与分数口径。追加在末尾以保持既有下标语义（0..=3）不变。
    PerfectPlus,
    Great,
    Ok,
    Meh,
}

/// 局内 early/late 判定条保留的最近命中数。
pub const MAX_RECENT_HITS: usize = 24;

/// Both perfect grades preserve AP; lower successful grades preserve only FC.
pub fn combo_state(counts: &[u32; 8]) -> u8 {
    use Judgement::*;
    if [Bad, Miss].iter().any(|grade| counts[*grade as usize] != 0) {
        2
    } else if [Great, Good, Ok, Meh].iter().any(|grade| counts[*grade as usize] != 0) {
        1
    } else {
        0
    }
}

/// 把一个时间偏移（秒，负=偏早）按判定窗口折算成判定等级；超出 bad 窗即 Miss。
///
/// 尾判（mania 风格的松手判定）也走这套口径。
pub fn judgement_of_offset(off: f64, limits: &JudgeWindows) -> Judgement {
    let side = limits.for_offset(off);
    judgement_at_distance(off.abs(), &side, false)
}

/// Classify an already compensated distance; Phigros uses open window boundaries.
pub fn judgement_at_distance(d: f64, w: &JudgeWindows, open: bool) -> Judgement {
    let fits = |limit| if open { d < limit } else { d <= limit };
    if w.grading.perfect_plus && fits(w.perfect_plus) {
        Judgement::PerfectPlus
    } else if fits(w.perfect) {
        Judgement::Perfect
    } else if w.grading.detailed && fits(w.extended[0]) {
        Judgement::Great
    } else if fits(w.good) {
        Judgement::Good
    } else if w.grading.detailed && fits(w.extended[1]) {
        Judgement::Ok
    } else if w.grading.detailed && fits(w.extended[2]) {
        Judgement::Meh
    } else if !w.grading.mania && fits(w.bad) {
        Judgement::Bad
    } else {
        Judgement::Miss
    }
}

pub const GRADE_ORDER: [(usize, &str); 8] = [
    (4, "PERFECT+"),
    (0, "PERFECT"),
    (5, "GREAT"),
    (1, "GOOD"),
    (6, "OK"),
    (7, "MEH"),
    (2, "BAD"),
    (3, "MISS"),
];
pub fn visible_grades(grading: crate::config::JudgeGrading) -> impl Iterator<Item = (usize, &'static str)> {
    GRADE_ORDER
        .into_iter()
        .filter(move |(i, _)| (*i != 4 || grading.perfect_plus) && (*i != 2 || !grading.mania) && (*i < 5 || grading.detailed))
}

/// The signed error after input compensation. Avoid reporting sub-nanosecond
/// subtraction noise as an Early or Late hit when the clocks align.
fn timing_error(input_time: f64, note_time: f64, speed: f64) -> f64 {
    let offset = (input_time - note_time) / speed;
    if offset.abs() <= 1e-9 {
        0.
    } else {
        offset
    }
}

const CLICK_PROTECTION_GAP: f64 = 0.01;

#[derive(Clone, Copy, Debug)]
struct MatchCandidate {
    target: (usize, u32),
    dt: f64,
    key: f64,
    offset: f64,
    head: bool,
    protected: bool,
}

/// Keep existing distance-weighted matching, with a separate timing-only
/// interception for early tap/hold heads scanned before or after the protector.
struct TouchMatcher {
    click: bool,
    drag_protect: bool,
    flick_protect: bool,
    ceiling: f64,
    closest: Option<MatchCandidate>,
    protection: Vec<MatchCandidate>,
}

impl TouchMatcher {
    fn new(click: bool, drag_protect: bool, flick_protect: bool, bad: f64) -> Self {
        Self {
            click,
            drag_protect,
            flick_protect,
            ceiling: bad + (X_DIFF_MAX / NOTE_WIDTH_RATIO_BASE - 1.).max(0.) * DIST_FACTOR,
            closest: None,
            protection: Vec::new(),
        }
    }

    fn time_limit(&self, bad: f64) -> f64 {
        self.closest.map_or(self.ceiling, |c| c.key).max(bad)
    }

    /// Called only after the note passes its spatial and judgement-window gates.
    fn consider(&mut self, target: (usize, u32), kind: &NoteKind, status: &JudgeStatus, offset: f64, dt: f64, dist: f64, good: f64) {
        let protected =
            self.click && ((self.drag_protect && matches!(kind, NoteKind::Drag)) || (self.flick_protect && matches!(kind, NoteKind::Flick)));
        if protected && !matches!(status, JudgeStatus::NotJudged | JudgeStatus::PreJudge) {
            return;
        }
        let dt = if !protected && matches!(kind, NoteKind::Drag | NoteKind::Flick) {
            dt + good
        } else {
            dt
        };
        let candidate = MatchCandidate {
            target,
            dt,
            key: dt + (dist / NOTE_WIDTH_RATIO_BASE - 1.).max(0.) * DIST_FACTOR,
            offset,
            head: matches!(kind, NoteKind::Click | NoteKind::Hold { .. }),
            protected,
        };
        if protected {
            self.protection.push(candidate);
        } else if candidate.key < self.closest.map_or(self.ceiling, |c| c.key) {
            self.closest = Some(candidate);
        }
    }

    fn finish(mut self) -> Option<MatchCandidate> {
        // A later special within 10ms replaces the previous one even if its
        // absolute offset is larger. Resolve in chart-time order across lines.
        self.protection
            .sort_by(|a, b| b.offset.total_cmp(&a.offset).then(a.target.cmp(&b.target)));
        let mut protection: Option<MatchCandidate> = None;
        for candidate in self.protection {
            if protection.is_none_or(|best| -candidate.offset + 1e-12 < best.offset.abs() + CLICK_PROTECTION_GAP) {
                protection = Some(candidate);
            }
        }
        if let Some(protection) = protection {
            let intercepts = self.closest.is_none_or(|head| {
                head.head && head.offset < 0.
                    // Only absorb round-off from subtracting chart timestamps;
                    // late leniency and horizontal ranking do not alter 10ms.
                    && head.offset.abs() - protection.offset.abs() + 1e-12 >= CLICK_PROTECTION_GAP
            });
            if intercepts {
                return Some(protection);
            }
        }
        self.closest
    }
}

fn consume_click_protection(kind: &NoteKind, matched: &mut HashSet<(usize, u32)>, target: (usize, u32)) {
    if matches!(kind, NoteKind::Drag) {
        // Click matching is independent of Drag's held-finger score arming.
        matched.insert(target);
    }
}

fn finger_blocked(blocked_finger_ids: &mut HashSet<u64>, id: u64, phase: TouchPhase, inside: bool) -> bool {
    if matches!(phase, TouchPhase::Started | TouchPhase::Ended | TouchPhase::Cancelled) {
        blocked_finger_ids.remove(&id);
    }
    if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
        return false;
    }
    if inside {
        blocked_finger_ids.insert(id);
    }
    blocked_finger_ids.contains(&id)
}

/// 一次命中的真实时间偏移，供局内 early/late 判定条绘制。
#[derive(Debug, Clone, Copy)]
pub struct RecentHit {
    /// 相对音符时间的时间差（秒）。负 = 偏早，正 = 偏晚。
    pub offset: f64,
    pub judgement: Judgement,
    /// 记录时的游戏时间，用于淡出。
    pub time: f64,
}

#[cfg(not(closed))]
#[derive(Default, Clone)]
pub(crate) struct JudgeInner {
    grading: crate::config::JudgeGrading,
    diffs: Vec<f64>,

    combo: u32,
    perfect_combo: u32,
    max_combo: u32,
    counts: [u32; 8],
    num_of_notes: u32,
    early_kind: [u32; 8],
    late_kind: [u32; 8],
    recent: Vec<RecentHit>,
    /// 本局所有有效命中的偏移（秒），供结算时的偏差统计使用。
    offsets: Vec<f64>,
    offset_sum: f64,
    /// 判定时间误差分布（-HIST_MAX_MS .. +HIST_MAX_MS，共 HIST_BUCKETS 个桶）。
    hist: [u32; HIST_BUCKETS],
    health: health::Health,
    /// 失误回溯后的无敌截止时间（与 `res.time` 同一口径）：在此之前 Bad/Miss 只计数、不扣血。
    rewind_shield_until: f64,
}

#[cfg(not(closed))]
impl JudgeInner {
    pub fn new(num_of_notes: u32) -> Self {
        Self {
            grading: Default::default(),
            diffs: Vec::new(),

            combo: 0,
            perfect_combo: 0,
            max_combo: 0,
            counts: [0; 8],
            num_of_notes,
            early_kind: [0; 8],
            late_kind: [0; 8],
            recent: Vec::new(),
            offsets: Vec::new(),
            offset_sum: 0.,
            hist: [0; HIST_BUCKETS],
            health: health::Health::default(),
            rewind_shield_until: 0.,
        }
    }

    pub fn hp(&self) -> f32 {
        self.health.ratio()
    }

    /// 记录一次命中的真实偏移。Miss 与拖拽/滑动音符没有有意义的偏移，不记录。
    pub fn push_recent(&mut self, offset: f64, judgement: Judgement, time: f64) {
        let judgement = if !self.grading.perfect_plus && matches!(judgement, Judgement::PerfectPlus) {
            Judgement::Perfect
        } else {
            judgement
        };
        if !offset.is_finite() {
            return;
        }
        // 累计本局所有有效命中的偏移；Miss 不代表击打精度，不入统计。
        if !matches!(judgement, Judgement::Miss) {
            self.offsets.push(offset);
            self.offset_sum += offset;
            // 同一批「真实计时」的命中同时进结算分布图。
            self.push_hist(offset);
        }
        if matches!(judgement, Judgement::Miss) {
            return;
        }
        if self.recent.len() == MAX_RECENT_HITS {
            self.recent.remove(0);
        }
        self.recent.push(RecentHit { offset, judgement, time });
    }

    /// 记录一次真实计时的判定误差（秒），用于结算画面的判定分布图。
    pub fn push_hist(&mut self, diff: f64) {
        let width = HIST_MAX_MS * 2. / HIST_BUCKETS as f64;
        let idx = ((diff * 1000. + HIST_MAX_MS) / width).clamp(0., HIST_BUCKETS as f64 - 1.) as usize;
        self.hist[idx] += 1;
    }

    pub fn recent_hits(&self) -> &[RecentHit] {
        &self.recent
    }

    fn mean_offset(&self) -> Option<f64> {
        (!self.offsets.is_empty()).then(|| self.offset_sum / self.offsets.len() as f64)
    }

    /// 测试用：不带时刻的提交（永不处于回溯无敌时间内）。
    #[cfg(test)]
    pub fn commit(&mut self, what: Judgement, diff: f64) {
        self.commit_at(what, diff, f64::INFINITY);
    }

    /// `t` 为判定时刻（与 `res.time` 同一口径）。失误回溯的无敌时间内
    /// Bad/Miss 仍然计入判定与准确率，但既不扣血也不断连。
    pub fn commit_at(&mut self, what: Judgement, diff: f64, t: f64) {
        let what = if !self.grading.perfect_plus && matches!(what, Judgement::PerfectPlus) {
            Judgement::Perfect
        } else {
            what
        };
        let what = if self.grading.mania && matches!(what, Judgement::Bad) {
            Judgement::Miss
        } else {
            what
        };
        use Judgement::*;
        // 回溯无敌：任何非完美判定都按 Perfect 记账，不断连、不扣血、不影响准确率。
        let what = if t < self.rewind_shield_until && !matches!(what, Perfect | PerfectPlus) {
            Perfect
        } else {
            what
        };
        if matches!(what, Judgement::Good) {
            self.diffs.push(diff);
        }
        if diff < 0. {
            self.early_kind[what as usize] += 1;
        } else if diff > 0. {
            self.late_kind[what as usize] += 1;
        }
        self.counts[what as usize] += 1;
        self.perfect_combo = if matches!(what, Perfect | PerfectPlus) {
            self.perfect_combo + 1
        } else {
            0
        };
        self.health.apply(what);
        match what {
            Perfect | PerfectPlus | Great | Good | Ok | Meh => {
                self.combo += 1;
                if self.combo > self.max_combo {
                    self.max_combo = self.combo;
                }
            }
            _ => {
                self.combo = 0;
            }
        }
    }

    pub fn reset(&mut self) {
        self.combo = 0;
        self.perfect_combo = 0;
        self.max_combo = 0;
        self.counts = [0; 8];
        self.diffs.clear();
        self.early_kind = [0; 8];
        self.late_kind = [0; 8];
        self.recent.clear();
        self.offsets.clear();
        self.offset_sum = 0.;
        self.hist = [0; HIST_BUCKETS];
        self.health.reset();
        self.rewind_shield_until = 0.;
    }

    /// Perfect+ 与 Perfect 同权，因此结果与接入 Perfect+ 之前逐位相同。
    fn perfect_count(&self) -> u32 {
        self.counts[0] + self.counts[4]
    }

    pub fn accuracy(&self) -> f64 {
        self.accuracy_sum() / self.num_of_notes.max(1) as f64
    }

    fn accuracy_sum(&self) -> f64 {
        let [good, great, ok, meh] = if self.grading.mania {
            [2. / 3., 300. / 305., 1. / 3., 1. / 6.]
        } else {
            [0.65, 0.85, 0.5, 0.25]
        };
        self.perfect_count() as f64
            + self.counts[1] as f64 * good
            + self.counts[5] as f64 * great
            + self.counts[6] as f64 * ok
            + self.counts[7] as f64 * meh
    }

    pub fn real_time_accuracy(&self) -> f64 {
        let cnt = self.counts.iter().sum::<u32>();
        if cnt == 0 {
            return 1.;
        }
        self.accuracy_sum() / cnt as f64
    }

    /// 从当前进度起，剩下的音符全部按 Perfect 判定的最终准确率上限。
    ///
    /// 满分权重恒为 1，所以上限 = (已判定的权重和 + 未判定音符数) / 总音符数；已漏掉的音符
    /// 会永久压低上限，因此它只减不增。全部音符判定完之后与 [`Self::accuracy`] 相等。
    pub fn max_accuracy(&self) -> f64 {
        if self.num_of_notes == 0 {
            return 1.;
        }
        let judged: u32 = self.counts.iter().sum();
        let remaining = self.num_of_notes.saturating_sub(judged) as f64;
        (self.accuracy_sum() + remaining) / self.num_of_notes as f64
    }

    /// `no_combo_score` 为真时不把最大连击计入分数（分数 = 准确率 × 1,000,000）。
    pub fn score(&self, no_combo_score: bool) -> u32 {
        const TOTAL: u32 = 1000000;
        if self.perfect_count() == self.num_of_notes {
            TOTAL
        } else if no_combo_score {
            (self.accuracy() * TOTAL as f64).round() as u32
        } else {
            let score = (0.9 * self.accuracy() + self.max_combo as f64 / self.num_of_notes as f64 * 0.1) * TOTAL as f64;
            score.round() as u32
        }
    }

    pub fn result(&self, no_combo_score: bool) -> PlayResult {
        let early = self.diffs.iter().filter(|it| **it < 0.).count() as u32;
        // The score protocol measures RMS about the note time, including
        // 250ms for misses and zero for automatic judgements. A centered
        // standard deviation would misleadingly report zero for uniformly
        // late hits, and previously disagreed with the uploaded record.
        let mean = self.mean_offset().unwrap_or_default() as f32;
        let std = timing_mean_square(&self.offsets, self.counts[3], self.num_of_notes).sqrt() as f32;
        PlayResult {
            grading: self.grading,
            score: self.score(no_combo_score),
            accuracy: self.accuracy(),
            max_combo: self.max_combo,
            num_of_notes: self.num_of_notes,
            counts: self.counts,
            early,
            late: self.diffs.len() as u32 - early,
            std,
            mean,
            offsets: self.offsets.clone(),
            hist: self.hist,
            early_kind: self.early_kind,
            late_kind: self.late_kind,
        }
    }

    pub fn combo(&self) -> u32 {
        self.combo
    }
    pub fn perfect_combo(&self) -> u32 {
        self.perfect_combo
    }

    pub fn counts(&self) -> [u32; 8] {
        self.counts
    }
}

/// Timing statistic shared by the result screen and score token (seconds²).
pub fn timing_mean_square(offsets: &[f64], misses: u32, notes: u32) -> f64 {
    if notes == 0 {
        return 0.;
    }
    (offsets.iter().filter(|it| it.is_finite()).map(|it| it * it).sum::<f64>() + misses as f64 * 0.25 * 0.25) / notes as f64
}

#[cfg(test)]
mod tests {
    use super::{judgement_of_offset, JudgeInner, JudgeStatus, Judgement, MAX_RECENT_HITS};
    use crate::config::JudgeWindows;

    #[test]
    fn both_perfect_grades_preserve_gold_and_lower_grades_change_line_state() {
        let mut counts = [0; 8];
        counts[Judgement::Perfect as usize] = 100;
        counts[Judgement::PerfectPlus as usize] = 200;
        assert_eq!(super::combo_state(&counts), 0);
        for grade in [Judgement::Great, Judgement::Good, Judgement::Ok, Judgement::Meh] {
            counts[grade as usize] = 1;
            assert_eq!(super::combo_state(&counts), 1);
            counts[grade as usize] = 0;
        }
        for grade in [Judgement::Bad, Judgement::Miss] {
            counts[grade as usize] = 1;
            assert_eq!(super::combo_state(&counts), 2);
        }
    }

    #[test]
    fn perfect_combo_is_a_display_streak_without_changing_score_or_max_combo() {
        use Judgement::*;
        for breaker in [Great, Good, Ok, Meh, Bad, Miss] {
            let mut j = JudgeInner::new(6);
            j.commit(PerfectPlus, 0.);
            j.commit(Perfect, 0.);
            assert_eq!(j.perfect_combo(), 2);
            j.commit(breaker, 0.);
            assert_eq!(j.perfect_combo(), 0);
            j.commit(Perfect, 0.);
            assert_eq!(j.perfect_combo(), 1);
            if matches!(breaker, Great | Good | Ok | Meh) {
                assert_eq!(j.combo(), 4);
                assert_eq!(j.result(false).max_combo, 4);
            }
            let copy = j.clone();
            assert_eq!(copy.perfect_combo(), 1);
            assert_eq!(copy.score(false), j.score(false));
            j.reset();
            assert_eq!(j.perfect_combo(), 0);
        }
    }

    #[test]
    fn hold_score_and_replay_preserve_success_until_tail() {
        for perfect in [true, false] {
            let mut status = JudgeStatus::Hold(perfect, 0.5, -0.03, false, f64::INFINITY, Judgement::Perfect);
            assert!(status.finish_hold_score(0.781, 1.));
            assert!(matches!(status, JudgeStatus::Hold(p, 0.5, -0.03, true, _, _) if p == perfect));
            assert!(status.finish_hold_score(0.99, 1.));
            assert!(!status.finish_hold_score(1., 1.), "real tail ends the visual hold");
        }
        let mut miss = JudgeStatus::Judged;
        assert!(!miss.finish_hold_score(0.8, 1.), "a miss must never regain successful hold effects");
        let mut unhit = JudgeStatus::NotJudged;
        assert!(!unhit.finish_hold_score(0.8, 1.), "a score cannot invent a missing head event");
    }

    fn match_pair(
        kind: &crate::core::NoteKind,
        status: &super::JudgeStatus,
        head_offset: f64,
        special_offset: f64,
        enabled: bool,
        reverse: bool,
    ) -> super::MatchCandidate {
        use super::{JudgeStatus, TouchMatcher};
        use crate::core::NoteKind;
        let mut matcher = TouchMatcher::new(true, enabled, enabled, super::LIMIT_BAD);
        for special in if reverse { [true, false] } else { [false, true] } {
            let (target, kind, status, off) = if special {
                ((1, 0), kind, status, special_offset)
            } else {
                ((0, 0), &NoteKind::Click, &JudgeStatus::NotJudged, head_offset)
            };
            matcher.consider(target, kind, status, off, off.abs(), 0., super::LIMIT_GOOD);
        }
        matcher.finish().unwrap()
    }

    #[test]
    fn click_protection_requires_early_head_and_at_least_ten_ms_closer() {
        use super::JudgeStatus::NotJudged;
        use crate::core::NoteKind::{Drag, Flick};
        for kind in [Drag, Flick] {
            for reverse in [false, true] {
                for (head, special, intercept) in [
                    (-0.100, -0.091, false), // 9ms closer
                    (-0.100, -0.090, true),  // inclusive 10ms
                    (-0.100, -0.089, true),
                    (-0.100, 0.090, true), // late special can still be closer
                    (-0.100, 0.091, false),
                    (-0.100, -0.100, false),
                    (-0.100, -0.110, false),
                    (-0.020, -0.01000001, false), // actually below threshold
                    (0.100, 0., false),           // late blue cannot be intercepted
                    (0., 0., false),              // exactly on-time blue
                ] {
                    let selected = match_pair(&kind, &NotJudged, head, special, true, reverse);
                    assert_eq!(selected.protected, intercept, "{kind:?}: head={head}, special={special}, reverse={reverse}");
                    assert_eq!(selected.target.0, usize::from(intercept));
                }
            }
        }
    }

    #[test]
    fn nearby_protectors_follow_chronology_instead_of_nearest_absolute_offset() {
        use super::{JudgeStatus, TouchMatcher};
        use crate::core::NoteKind;
        for reverse in [false, true] {
            for (head, protected) in [(0.010, false), (0.015, true)] {
                let mut matcher = TouchMatcher::new(true, true, true, super::LIMIT_BAD);
                let mut notes = [(0, 0., NoteKind::Flick), (1, 0.005, NoteKind::Drag), (2, head, NoteKind::Click)];
                if reverse {
                    notes.reverse();
                }
                for (id, time, kind) in notes {
                    let offset = -0.1 - time;
                    matcher.consider((id, 0), &kind, &JudgeStatus::NotJudged, offset, offset.abs(), 0., super::LIMIT_GOOD);
                }
                let selected = matcher.finish().unwrap();
                assert_eq!(selected.protected, protected);
                assert_eq!(selected.target.0, if protected { 1 } else { 2 });
            }
        }
    }

    #[test]
    fn yellow_consumes_one_click_but_red_can_intercept_repeated_clicks() {
        use super::{consume_click_protection, JudgeStatus};
        use crate::core::NoteKind::{Drag, Flick};
        for kind in [Drag, Flick] {
            for status in [JudgeStatus::NotJudged, JudgeStatus::PreJudge] {
                let mut matched = std::collections::HashSet::new();
                for click in 0..3 {
                    let selected = match_pair(&kind, &status, -0.100, 0., !matched.contains(&(1, 0)), click % 2 == 0);
                    let intercept = matches!(kind, Flick) || click == 0;
                    assert_eq!(selected.protected, intercept, "{kind:?} click {click}");
                    if selected.protected {
                        consume_click_protection(&kind, &mut matched, (1, 0));
                    }
                }
                assert!(matches!(status, JudgeStatus::NotJudged | JudgeStatus::PreJudge));
                assert_eq!(matched.contains(&(1, 0)), matches!(kind, Drag));
            }
        }
    }

    #[test]
    fn protection_uses_signed_timing_and_not_horizontal_rank() {
        use super::{JudgeStatus, TouchMatcher};
        use crate::core::NoteKind;
        for (head, special, expected) in [(-0.100, 0.099, false), (-0.100, 0.090, true), (0.001, 0., false)] {
            let mut matcher = TouchMatcher::new(true, true, true, super::LIMIT_BAD);
            matcher.consider(
                (0, 0),
                &NoteKind::Click,
                &JudgeStatus::NotJudged,
                head,
                f64::abs(head),
                super::X_DIFF_MAX,
                super::LIMIT_GOOD,
            );
            matcher.consider((1, 0), &NoteKind::Flick, &JudgeStatus::NotJudged, special, f64::abs(special), 0., super::LIMIT_GOOD);
            assert_eq!(matcher.finish().unwrap().protected, expected);
        }
    }

    #[test]
    fn independent_protection_switches_and_flick_gestures_preserve_legacy_ranking() {
        use super::{JudgeStatus, TouchMatcher};
        use crate::core::NoteKind;
        for kind in [NoteKind::Drag, NoteKind::Flick] {
            assert!(!match_pair(&kind, &JudgeStatus::NotJudged, -0.100, 0., false, false).protected);
            let drag = matches!(kind, NoteKind::Drag);
            for click in [true, false] {
                for enabled in [false, true] {
                    let mut matcher =
                        TouchMatcher::new(click, if drag { enabled } else { true }, if drag { true } else { enabled }, super::LIMIT_BAD);
                    matcher.consider((0, 0), &kind, &JudgeStatus::NotJudged, 0., 0., 0., super::LIMIT_GOOD);
                    assert_eq!(matcher.finish().unwrap().protected, click && enabled);
                }
            }
        }
        let mut matcher = TouchMatcher::new(true, true, true, super::LIMIT_BAD);
        matcher.consider(
            (0, 0),
            &NoteKind::Hold {
                end_time: 2.,
                end_height: 1.,
            },
            &JudgeStatus::NotJudged,
            -0.100,
            0.100,
            0.,
            super::LIMIT_GOOD,
        );
        matcher.consider((1, 0), &NoteKind::Drag, &JudgeStatus::NotJudged, 0., 0., 0., super::LIMIT_GOOD);
        assert!(matcher.finish().unwrap().protected, "hold heads use the same click interception rule");
    }

    #[test]
    fn finger_blocking_survives_field_disappearance_until_release() {
        use macroquad::prelude::TouchPhase::*;
        let mut blocked_finger_ids = std::collections::HashSet::new();
        assert!(super::finger_blocked(&mut blocked_finger_ids, 7, Started, true));
        assert!(super::finger_blocked(&mut blocked_finger_ids, 7, Stationary, false));
        assert!(super::finger_blocked(&mut blocked_finger_ids, 7, Moved, false));
        assert!(!super::finger_blocked(&mut blocked_finger_ids, 8, Started, false));
        assert!(!super::finger_blocked(&mut blocked_finger_ids, 7, Ended, true));
        assert!(!super::finger_blocked(&mut blocked_finger_ids, 7, Started, false));
        assert!(super::finger_blocked(&mut blocked_finger_ids, 7, Moved, true));
        assert!(!super::finger_blocked(&mut blocked_finger_ids, 7, Cancelled, true));
    }

    #[test]
    fn configured_windows_keep_exact_boundaries() {
        let mut config = crate::config::Config::default();
        config.lim_perfect_plus_ms = 12.;
        config.lim_perfect_ms = 40.;
        config.lim_good_ms = 90.;
        config.lim_bad_ms = 180.;
        let w = config.judge_windows();
        for (ms, expected) in [
            (12., Judgement::PerfectPlus),
            (40., Judgement::Perfect),
            (90., Judgement::Good),
            (180., Judgement::Bad),
            (181., Judgement::Miss),
        ] {
            for sign in [-1., 1.] {
                assert_eq!(judgement_of_offset(sign * ms / 1000., &w) as u8, expected as u8);
            }
        }
    }

    #[test]
    fn input_compensation_corrects_signed_errors_and_timing_counts_at_each_speed() {
        let mut config: crate::config::Config = serde_yaml::from_str("lateLeniencyMs: 15").unwrap();
        let windows = config.judge_windows();
        for speed in [0.75, 1., 1.5] {
            config.speed = speed;
            let note_time = 1.5;
            let mut judge = JudgeInner::new(3);
            for (received_ms, expected_ms) in [(15., 0.), (-5., -20.), (25., 10.)] {
                let received = note_time + received_ms * speed as f64 / 1000.;
                let corrected = received - config.input_latency_chart_seconds();
                let offset = super::timing_error(corrected, note_time, speed as f64);
                assert!((offset * 1000. - expected_ms).abs() < 1e-8);
                if expected_ms == 0. {
                    assert_eq!(offset, 0.);
                }
                let grade = judgement_of_offset(offset, &windows);
                judge.push_recent(offset, grade, received);
                judge.commit(grade, offset);
            }
            let result = judge.result(false);
            assert_eq!(result.offsets[0], 0.);
            assert_eq!(result.early_kind.iter().sum::<u32>(), 1);
            assert_eq!(result.late_kind.iter().sum::<u32>(), 1);
        }
    }

    #[test]
    fn stationary_and_duplicate_timestamp_flick_samples_stay_finite() {
        let mut tracker = super::FlickTracker::new(275, 0., super::Point::new(0., 0.));
        tracker.push(0., super::Point::new(0., 0.));
        tracker.push(0.01, super::Point::new(0., 0.));
        tracker.push(0.02, super::Point::new(0.05, 0.));
        tracker.push(0.03, super::Point::new(0.10, 0.));
        assert!(tracker.flicked);
        assert!(tracker.last_delta.unwrap().iter().all(|v| v.is_finite()));
    }

    #[test]
    fn extended_grades_boundaries_scoring_and_perfect_plus_switch() {
        let mut cfg = crate::config::Config::default();
        cfg.lim_perfect_ms = 40.;
        cfg.lim_good_ms = 100.;
        cfg.judge_grading.detailed = true;
        cfg.judge_grading.late_ms = [75., 135., 165.];
        let windows = cfg.judge_windows();
        for (offset, expected) in [
            (0., Judgement::PerfectPlus),
            (0.03, Judgement::Perfect),
            (0.05, Judgement::Great),
            (0.09, Judgement::Good),
            (0.12, Judgement::Ok),
            (0.15, Judgement::Meh),
            (0.20, Judgement::Bad),
            (0.23, Judgement::Miss),
        ] {
            for sign in [-1., 1.] {
                assert_eq!(judgement_of_offset(offset * sign, &windows) as u8, expected as u8);
            }
        }
        assert_eq!(judgement_of_offset(-0.072, &windows) as u8, Judgement::Good as u8);
        assert_eq!(judgement_of_offset(0.072, &windows) as u8, Judgement::Great as u8);
        for (n, bound) in [0.016, 0.040, 0.070, 0.100, 0.130, 0.160, 0.220].into_iter().enumerate() {
            let expected = [4, 0, 5, 1, 6, 7, 2][n];
            assert_eq!(judgement_of_offset(-bound, &windows) as u8, expected);
            assert_ne!(super::judgement_at_distance(bound, &windows.for_offset(-1.), true) as u8, expected);
        }
        let mut j = JudgeInner::new(8);
        j.grading = cfg.judge_grading;
        for (id, _) in super::GRADE_ORDER {
            j.commit(
                match id {
                    4 => Judgement::PerfectPlus,
                    0 => Judgement::Perfect,
                    5 => Judgement::Great,
                    1 => Judgement::Good,
                    6 => Judgement::Ok,
                    7 => Judgement::Meh,
                    2 => Judgement::Bad,
                    _ => Judgement::Miss,
                },
                0.,
            );
        }
        assert_eq!(j.counts(), [1; 8]);
        assert_eq!(j.max_combo, 6);
        assert_eq!(j.combo(), 0);
        assert!((j.accuracy() - 4.25 / 8.).abs() < 1e-12);
        assert_eq!(j.score(true), 531250);
        assert_eq!(j.score(false), 553125);
        cfg.judge_grading.perfect_plus = false;
        cfg.theoretical_score = true;
        cfg.clamp_judge_windows();
        assert!(!cfg.theoretical_score);
        assert_eq!(judgement_of_offset(0., &cfg.judge_windows()) as u8, Judgement::Perfect as u8);
        let mut j = JudgeInner::new(1);
        j.grading = cfg.judge_grading;
        j.commit(Judgement::PerfectPlus, 0.);
        assert_eq!(j.counts(), [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(j.result(false).displayed_score(true), 1000000);
        assert!(!cfg.is_official_play(crate::config::Mods::empty()));
        cfg.force_official_play(&mut crate::config::Mods::empty());
        assert!(!cfg.judge_grading.detailed);
    }

    #[test]
    fn max_accuracy_treats_every_remaining_note_as_perfect() {
        let mut j = JudgeInner::new(4);
        assert!((j.max_accuracy() - 1.).abs() < 1e-12, "nothing judged yet");

        // 漏掉一个：剩下三个全 Perfect 也只有 75%。
        j.commit(Judgement::Miss, 0.);
        assert!((j.max_accuracy() - 0.75).abs() < 1e-12);
        assert!((j.real_time_accuracy() - 0.).abs() < 1e-12, "current accuracy is still 0");

        // 打低（Great = 0.85）同样压上限，但比漏掉好一点。
        j.commit(Judgement::Great, 0.);
        assert!((j.max_accuracy() - (0.85 + 2.) / 4.).abs() < 1e-12);

        // 全部判完：上限就是最终准度。
        j.commit(Judgement::Perfect, 0.);
        j.commit(Judgement::Perfect, 0.);
        assert!((j.max_accuracy() - j.accuracy()).abs() < 1e-12);
        assert!((j.accuracy() - 2.85 / 4.).abs() < 1e-12);
    }

    #[test]
    fn max_accuracy_never_increases() {
        let mut j = JudgeInner::new(6);
        let mut last = j.max_accuracy();
        for grade in [Judgement::Perfect, Judgement::Miss, Judgement::Great, Judgement::Perfect, Judgement::Good, Judgement::Meh] {
            j.commit(grade, 0.);
            let now = j.max_accuracy();
            assert!(now <= last + 1e-12, "{now} > {last}");
            last = now;
        }
        assert!((last - j.accuracy()).abs() < 1e-12, "the ceiling equals the final accuracy at the end");
    }

    #[test]
    fn max_accuracy_of_an_empty_chart_is_full() {
        // 没有音符时不该显示 0%，否则空谱面会看到一个假的 0。
        assert!((JudgeInner::new(0).max_accuracy() - 1.).abs() < 1e-12);
    }

    #[test]
    fn mania_windows_and_requested_accuracy_weights_match_all_six_grades() {
        let mut c = crate::config::Config::default();
        c.apply_osu_mania_od(10);
        let w = c.judge_windows();
        let offsets = [0.0135, 0.0345, 0.0675, 0.0975, 0.1215, 0.122];
        let grades = [
            Judgement::Perfect,
            Judgement::Great,
            Judgement::Good,
            Judgement::Ok,
            Judgement::Meh,
            Judgement::Miss,
        ];
        for ((offset, grade), weight) in offsets.into_iter().zip(grades).zip([1., 300. / 305., 2. / 3., 1. / 3., 1. / 6., 0.]) {
            for sign in [-1., 1.] {
                assert_eq!(judgement_of_offset(offset * sign, &w) as u8, grade as u8);
            }
            let mut j = JudgeInner::new(1);
            j.grading = c.judge_grading;
            j.commit(grade, offset);
            assert!((j.accuracy() - weight).abs() < 1e-12);
            assert!((j.real_time_accuracy() - weight).abs() < 1e-12);
        }
        let mut j = JudgeInner::new(1);
        j.grading = c.judge_grading;
        j.commit(Judgement::Bad, 0.15);
        assert_eq!(j.counts()[2], 0);
        assert_eq!(j.counts()[3], 1);
    }

    #[test]
    fn theoretical_result_bonus_does_not_change_saved_score() {
        let result = super::PlayResult {
            score: 1_000_000,
            counts: [0, 0, 0, 0, 2000, 0, 0, 0],
            ..Default::default()
        };
        assert_eq!(result.displayed_score(true), 1_002_000);
        assert_eq!(result.displayed_score(false), 1_000_000);
        assert_eq!(result.score, 1_000_000);
    }

    #[test]
    fn gameplay_and_result_theoretical_scores_share_the_bonus() {
        let mut judge = JudgeInner::new(10);
        for _ in 0..9 {
            judge.commit(Judgement::PerfectPlus, 0.);
        }
        judge.commit(Judgement::Good, 0.12);
        for no_combo in [false, true] {
            let raw = judge.score(no_combo);
            let result = judge.result(no_combo);
            assert_eq!(super::score_for_display(raw, judge.counts()[4], true), result.displayed_score(true));
            assert_eq!(result.displayed_score(true), raw + 9);
            assert_eq!(result.displayed_score(false), raw);
            assert_eq!(judge.score(no_combo), raw);
        }
    }

    #[test]
    fn full_combo_rating_precedes_score_tiers() {
        for score in [690000, 819999, 879999, 919999, 959000, 999999] {
            assert_eq!(super::icon_index(score, true), 6);
        }
        assert_eq!(super::icon_index(1000000, true), 7);
        assert_eq!(super::icon_index(959000, false), 4);
        assert_eq!(super::icon_index(960000, false), 5);
    }

    /// 时间偏移 → 判定等级的分档，早/晚对称，超过 bad 窗即 Miss。尾判走同一口径。
    #[test]
    fn offset_tiering() {
        let limits = JudgeWindows {
            perfect_plus: 0.016,
            perfect: 0.08,
            good: 0.16,
            bad: 0.22,
            fullscreen: false,
            grading: Default::default(),
            extended: [0.; 3],
            extended_early: [0.; 3],
            extended_late: [0.; 3],
            early: [0.016, 0.08, 0.16, 0.22],
            late: [0.016, 0.08, 0.16, 0.22],
        };
        assert!(matches!(judgement_of_offset(0.0, &limits), Judgement::PerfectPlus));
        assert!(matches!(judgement_of_offset(0.016, &limits), Judgement::PerfectPlus));
        assert!(matches!(judgement_of_offset(0.05, &limits), Judgement::Perfect));
        assert!(matches!(judgement_of_offset(-0.05, &limits), Judgement::Perfect));
        assert!(matches!(judgement_of_offset(0.12, &limits), Judgement::Good));
        assert!(matches!(judgement_of_offset(0.20, &limits), Judgement::Bad));
        assert!(matches!(judgement_of_offset(0.30, &limits), Judgement::Miss));
        assert!(matches!(judgement_of_offset(-0.30, &limits), Judgement::Miss));
    }

    /// Perfect+ 与 Perfect 同权：同样的「完美」个数落在哪一档，准确率、分数、连击都应一致。
    #[test]
    fn sided_offset_tiering_covers_tail_and_pro_grades() {
        let mut cfg = crate::config::Config::default();
        cfg.judge_timing.early_ms = Some([16., 60., 100., 200.]);
        cfg.judge_timing.late_ms = Some([20., 90., 180., 220.]);
        let windows = cfg.judge_windows();
        for (offset, expected) in [
            (-0.018, Judgement::Perfect),
            (0.018, Judgement::PerfectPlus),
            (-0.075, Judgement::Good),
            (0.075, Judgement::Perfect),
            (-0.150, Judgement::Bad),
            (0.150, Judgement::Good),
            (-0.201, Judgement::Miss),
            (0.201, Judgement::Bad),
        ] {
            assert_eq!(judgement_of_offset(offset, &windows) as u8, expected as u8);
        }
    }

    #[test]
    fn perfect_plus_weighs_like_perfect() {
        let mut a = JudgeInner::new(4);
        for _ in 0..3 {
            a.commit(Judgement::Perfect, 0.01);
        }
        a.commit(Judgement::Good, 0.1);

        let mut b = JudgeInner::new(4);
        for _ in 0..3 {
            b.commit(Judgement::PerfectPlus, 0.005);
        }
        b.commit(Judgement::Good, 0.1);

        assert_eq!(a.counts(), [3, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b.counts(), [0, 1, 0, 0, 3, 0, 0, 0]);
        assert_eq!(a.accuracy(), b.accuracy());
        assert_eq!(a.score(false), b.score(false));
        assert_eq!(a.combo(), b.combo());
        assert_eq!(a.score(false), 921250);
    }

    /// 全 Perfect+ 与全 Perfect 一样拿满分。
    #[test]
    fn all_perfect_plus_is_full_score() {
        let mut j = JudgeInner::new(10);
        for _ in 0..10 {
            j.commit(Judgement::PerfectPlus, 0.0);
        }
        assert_eq!(j.score(false), 1000000);
        assert!((j.accuracy() - 1.).abs() < 1e-12);
    }

    #[test]
    fn mean_offset_includes_on_time_hits_and_resets() {
        let mut j = JudgeInner::new(64);
        assert!(j.mean_offset().is_none());
        j.push_recent(0.01, Judgement::Perfect, 1.);
        j.push_recent(0.03, Judgement::Perfect, 2.);
        j.push_recent(0., Judgement::Perfect, 3.);
        j.push_recent(0.5, Judgement::Miss, 4.);
        assert_eq!(j.offsets.len(), 3);
        assert_eq!(j.recent_hits().last().unwrap().offset, 0.);
        assert!((j.mean_offset().unwrap() - 0.04 / 3.).abs() < 1e-9);
        j.reset();
        assert!(j.mean_offset().is_none());
        j.push_recent(-0.02, Judgement::Perfect, 1.);
        assert_eq!(j.mean_offset(), Some(-0.02));
    }

    #[test]
    fn result_error_matches_the_score_protocol_with_bias_misses_and_auto_notes() {
        let mut j = JudgeInner::new(4);
        for _ in 0..2 {
            j.push_recent(0.02, Judgement::Perfect, 1.);
            j.commit(Judgement::Perfect, 0.02);
        }
        j.commit(Judgement::Perfect, 0.); // Automatic drag/flick: no timing sample.
        j.commit(Judgement::Miss, 0.);
        let expected = ((2. * 0.02f64.powi(2) + 0.25f64.powi(2)) / 4.).sqrt();
        assert!((j.result(false).std as f64 - expected).abs() < 1e-8);
        assert!((j.result(false).mean - 0.02).abs() < 1e-8);
        assert_eq!(super::timing_mean_square(&[], 4, 4).sqrt(), 0.25);
        assert_eq!(super::timing_mean_square(&[], 0, 0), 0.);
        j.push_recent(f64::NAN, Judgement::Perfect, 2.);
        assert_eq!(j.offsets.len(), 2);
    }

    /// 判定条只记录真实偏移：Miss 不入队，队列长度封顶。
    #[test]
    fn recent_hits_records_real_offsets_only() {
        let mut j = JudgeInner::new(64);
        j.push_recent(0.01, Judgement::Perfect, 1.);
        j.push_recent(0.2, Judgement::Miss, 2.);
        assert_eq!(j.recent_hits().len(), 1);
        assert!(matches!(j.recent_hits()[0].judgement, Judgement::Perfect));

        for i in 0..MAX_RECENT_HITS + 5 {
            j.push_recent(i as f64 * 0.001, Judgement::Good, i as f64);
        }
        assert_eq!(j.recent_hits().len(), MAX_RECENT_HITS);
    }

    /// 失误回溯的无敌时间：窗口内任何非完美判定都按 Perfect 记账（不断连、不扣血）。
    #[test]
    fn rewind_shield_turns_mistakes_into_perfect() {
        let mut j = JudgeInner::new(8);
        j.rewind_shield_until = 3.;
        j.commit_at(Judgement::Miss, 0., 2.);
        assert!((j.hp() - 1.).abs() < 1e-6);
        assert_eq!(j.counts()[Judgement::Perfect as usize], 1);
        assert_eq!(j.counts()[Judgement::Miss as usize], 0);
        assert_eq!(j.combo(), 1);
        j.commit_at(Judgement::Miss, 0., 3.);
        assert!(j.hp() < 1.);
        assert_eq!(j.counts()[Judgement::Miss as usize], 1);
        assert_eq!(j.combo(), 0);
    }

}

#[rustfmt::skip]
#[cfg(closed)]
pub mod inner;
#[cfg(closed)]
use inner::*;

type Judgements = Vec<(f64, u32, u32, Result<Judgement, bool>, f64, Option<Judgement>)>;

#[cfg(not(closed))]
#[derive(Clone)]
pub struct ReplayJudgeState(JudgeInner);

/// 失误回溯用的判定快照。只保存判定器的累积状态；谱面音符游标由
/// [`Judge::advance_to`] 在落点处重新定位，因此不需要额外记录。
#[derive(Clone)]
pub struct RewindSnapshot {
    /// 快照时刻，与 `GameScene::res.time` 同一口径。
    pub time: f64,
    inner: JudgeInner,
}

#[repr(C)]
pub struct Judge {
    phigros: Option<phigros::Engine>,
    click_protected: HashSet<(usize, u32)>,
    // notes of each line in order
    // LinkedList::drain_filter is unstable...
    pub notes: Vec<(Vec<u32>, usize)>,
    pub trackers: HashMap<u64, FlickTracker>,
    pub last_time: f64,
    pub blocked_finger_ids: HashSet<u64>,
    sound_schedule: Vec<(f64, HitSound)>,
    sound_cursor: usize,

    key_down_count: u32,

    pub(crate) inner: JudgeInner,
    pub judgements: RefCell<Judgements>,
    recording_attempt: u64,
    recording_active: bool,
    /// 回溯时保留现有录像：只截掉落点之后的事件，而不是从零重录。
    rewind_record_keep: bool,
    rewind_record_cut: Option<f64>,
}

#[derive(Default)]
struct TouchStatus {
    touches: Vec<Touch>,
    held_keys: HashSet<KeyCode>,
    pressed_keys: Vec<KeyCode>,
}

impl TouchStatus {
    fn press_key(&mut self, key: KeyCode, _repeat: bool) {
        if self.held_keys.insert(key) {
            self.pressed_keys.push(key);
        }
    }

    fn release_key(&mut self, key: KeyCode) {
        self.held_keys.remove(&key);
    }

    fn next_frame(&self) -> Self {
        Self {
            held_keys: self.held_keys.clone(),
            ..Default::default()
        }
    }

    fn keyboard_state(&self, enabled: bool, bindings: &crate::hotkeys::Bindings) -> (u32, u32) {
        if !enabled { return (0, 0); }
        let hit = |key: &&KeyCode| bindings.action(**key) == crate::hotkeys::Action::Hit;
        (self.pressed_keys.iter().filter(hit).count() as u32,
         self.held_keys.iter().filter(hit).count() as u32)
    }
}

static SUBSCRIBER_ID: Lazy<usize> = Lazy::new(register_input_subscriber);
thread_local! {
    static TOUCHES: RefCell<TouchStatus> = RefCell::default();
    static WHEEL: RefCell<(f32, f32)> = RefCell::default();
}

pub fn take_wheel() -> (f32, f32) {
    WHEEL.with(|it| mem::take(&mut *it.borrow_mut()))
}

impl Judge {
    /// A selected time segment may end before a Hold's natural judgement.
    /// Count its outstanding result once instead of silently losing it.
    pub fn finish_practice_round(&mut self, chart: &mut Chart, time: f64, tail_judge: bool) {
        for (line_id, line) in chart.lines.iter_mut().enumerate() {
            for (id, note) in line.notes.iter_mut().enumerate() {
                if note.fake || note.time > time || matches!(note.judge, JudgeStatus::Judged) {
                    continue;
                }
                let held = matches!(note.judge, JudgeStatus::Hold(..));
                self.commit(time, Judgement::Miss, line_id as u32, id as u32, 0.);
                if tail_judge && !held && matches!(note.kind, NoteKind::Hold { .. }) {
                    self.commit(time, Judgement::Miss, line_id as u32, id as u32, 0.);
                }
                note.judge = JudgeStatus::Judged;
            }
        }
    }
    #[cfg(not(closed))]
    pub fn replay_snapshot(&self) -> ReplayJudgeState {
        ReplayJudgeState(self.inner.clone())
    }
    #[cfg(not(closed))]
    pub fn restore_replay_snapshot(&mut self, state: &ReplayJudgeState) {
        self.inner = state.0.clone();
    }
    /// 失误回溯：记录当前判定状态，供 [`Self::restore_rewind`] 回滚。
    pub fn rewind_snapshot(&self, time: f64) -> RewindSnapshot {
        RewindSnapshot {
            time,
            inner: self.inner.clone(),
        }
    }
    /// 把判定状态回滚到某个快照。连击、判定计数、血量与统计一并恢复；
    /// 回放录像与 `judgements` 日志不回滚（调用方会用整局重置配合）。
    pub fn restore_rewind(&mut self, snapshot: &RewindSnapshot) {
        self.inner = snapshot.inner.clone();
    }
    /// 设置回溯无敌的截止时刻（与 `res.time` 同一口径）。
    pub fn set_rewind_shield(&mut self, until: f64) {
        self.inner.rewind_shield_until = until;
    }
    /// 当前时刻是否仍在回溯无敌时间内。
    pub fn rewind_shielded(&self, t: f64) -> bool {
        t < self.inner.rewind_shield_until
    }
    /// 回溯无敌的截止时刻（没有无敌时为 0）。
    pub fn rewind_shield_until(&self) -> f64 {
        self.inner.rewind_shield_until
    }
    pub fn record_replay_offset(&mut self, t: f64, grade: Judgement, diff: f64) {
        self.inner.push_recent(diff, grade, t);
    }
    pub fn new(chart: &Chart, hold_tail_judge: bool) -> Self {
        let mut sound_schedule: Vec<_> = chart
            .lines
            .iter()
            .flat_map(|line| line.notes.iter())
            .filter(|note| !note.fake)
            .map(|note| (note.time, note.hitsound.clone()))
            .collect();
        sound_schedule.sort_by(|a, b| a.0.total_cmp(&b.0));
        let notes = chart
            .lines
            .iter()
            .map(|line| {
                let mut idx: Vec<u32> = (0..(line.notes.len() as u32)).filter(|it| !line.notes[*it as usize].fake).collect();
                idx.sort_by_key(|id| line.notes[*id as usize].time.not_nan());
                (idx, 0)
            })
            .collect();
        let mut num_of_notes: u32 = chart.lines.iter().map(|it| it.notes.iter().filter(|it| !it.fake).count() as u32).sum();
        if hold_tail_judge {
            // 尾判模式下每个 hold 头尾各判一次，谱面音符数也相应增加。
            num_of_notes += chart
                .lines
                .iter()
                .map(|it| it.notes.iter().filter(|it| !it.fake && matches!(it.kind, NoteKind::Hold { .. })).count() as u32)
                .sum::<u32>();
        }
        Self {
            recording_attempt: 0,
            recording_active: true,
            rewind_record_keep: false,
            rewind_record_cut: None,
            phigros: None,
            click_protected: HashSet::new(),
            notes,
            trackers: HashMap::new(),
            last_time: 0.,
            blocked_finger_ids: HashSet::new(),
            sound_schedule,
            sound_cursor: 0,

            key_down_count: 0,

            inner: JudgeInner::new(num_of_notes),
            judgements: RefCell::new(Vec::new()),
        }
    }

    pub fn reset(&mut self) {
        // 回溯会在中途重置判定：此时沿用同一卷录像，不换 attempt，
        // 否则录制钩子会丢弃整段录像、从落点重新开录（回放只剩后半段）。
        if !self.rewind_record_keep {
            self.recording_attempt = self.recording_attempt.wrapping_add(1);
        }
        self.recording_active = true;
        self.phigros = None;
        self.click_protected.clear();
        self.notes.iter_mut().for_each(|it| it.1 = 0);
        self.trackers.clear();
        self.blocked_finger_ids.clear();
        self.sound_cursor = 0;
        self.key_down_count = 0;
        self.inner.reset();
        self.judgements.borrow_mut().clear();
    }

    /// Explicit attempt identity: clock correction, pause countdowns and the
    /// ending animation are not retries and must never erase a replay tape.
    pub fn recording_attempt(&self) -> u64 {
        self.recording_attempt
    }

    pub fn recording_active(&self) -> bool {
        self.recording_active
    }
    pub fn set_recording_active(&mut self, active: bool) {
        self.recording_active = active;
    }

    /// 回溯：继续录制同一次尝试的录像，落点之后（被放弃的时间线）的事件
    /// 由录制钩子用 [`Self::take_rewind_record_cut`] 截掉。
    pub fn keep_recording_after_rewind(&mut self, cut: f64) {
        self.rewind_record_keep = true;
        self.rewind_record_cut = Some(cut);
    }
    pub fn take_rewind_record_keep(&mut self) -> bool {
        std::mem::take(&mut self.rewind_record_keep)
    }
    pub fn take_rewind_record_cut(&mut self) -> Option<f64> {
        self.rewind_record_cut.take()
    }

    /// Releases still arrive while gameplay judgement is paused. Consuming
    /// their lifecycle prevents fingers from remaining blocked after resuming.
    pub fn observe_paused_input(&mut self) {
        if let Some(engine) = &mut self.phigros {
            engine.clear_input();
        }
        TOUCHES.with(|status| {
            let status = status.borrow();
            self.key_down_count = 0;
            for touch in &status.touches {
                if matches!(touch.phase, TouchPhase::Started | TouchPhase::Ended | TouchPhase::Cancelled) {
                    self.blocked_finger_ids.remove(&touch.id);
                    self.trackers.remove(&touch.id);
                }
            }
        });
    }

    /// Advance note pointers past notes before time `t`, marking them as judged.
    /// Used in exercise mode to skip notes before the exercise range start.
    pub fn advance_to(&mut self, chart: &mut Chart, t: f64) {
        if let Some(engine) = &mut self.phigros {
            engine.advance_to(t);
        }
        for (line, (idx, st)) in chart.lines.iter_mut().zip(self.notes.iter_mut()) {
            while *st < idx.len() {
                let note = &mut line.notes[idx[*st] as usize];
                if note.time >= t {
                    break;
                }
                note.judge = JudgeStatus::Judged;
                *st += 1;
            }
        }
        self.last_time = t;
        self.sound_cursor = self.sound_schedule.partition_point(|(time, _)| *time < t);
    }

    pub fn set_grading(&mut self, grading: crate::config::JudgeGrading) {
        self.inner.grading = grading;
    }

    pub fn commit(&mut self, t: f64, what: Judgement, line_id: u32, note_id: u32, diff: f64) {
        let what = if !self.inner.grading.perfect_plus && matches!(what, Judgement::PerfectPlus) {
            Judgement::Perfect
        } else {
            what
        };
        let what = if self.inner.grading.mania && matches!(what, Judgement::Bad) {
            Judgement::Miss
        } else {
            what
        };
        // 回溯无敌：任何非完美判定都按 Perfect 记（不断连、不扣血），
        // 且不额外播放击打音效（音效由输入路径负责，这里不触发）。
        let what = if self.rewind_shielded(t) && !matches!(what, Judgement::Perfect | Judgement::PerfectPlus) {
            Judgement::Perfect
        } else {
            what
        };
        self.judgements.borrow_mut().push((t, line_id, note_id, Ok(what), diff, None));
        self.inner.commit_at(what, diff, t);
    }

    #[inline]
    pub fn accuracy(&self) -> f64 {
        self.inner.accuracy()
    }

    #[inline]
    pub fn real_time_accuracy(&self) -> f64 {
        self.inner.real_time_accuracy()
    }

    /// 剩余音符全部 Perfect 时本局能达到的最高准确率。
    #[inline]
    pub fn max_accuracy(&self) -> f64 {
        self.inner.max_accuracy()
    }

    #[inline]
    pub fn score(&self, no_combo_score: bool) -> u32 {
        self.inner.score(no_combo_score)
    }

    pub fn displayed_score(&self, no_combo_score: bool, theoretical: bool) -> u32 {
        score_for_display(
            self.score(no_combo_score),
            self.inner.counts[Judgement::PerfectPlus as usize],
            theoretical && self.inner.grading.perfect_plus,
        )
    }

    pub(crate) fn on_new_frame() {
        crate::input_capture::begin_frame();
        let mut handler = Handler {
            status: TOUCHES.with(|it| it.borrow().next_frame()),
            wheel: (0., 0.),
            seen_keys: HashSet::new(),
        };
        repeat_all_miniquad_input(&mut handler, *SUBSCRIBER_ID);
        handler.finalize();
        crate::diagnostics::frame(&handler.status.touches);
        TOUCHES.with(|it| {
            *it.borrow_mut() = handler.status;
        });
        WHEEL.with(|it| {
            *it.borrow_mut() = handler.wheel;
        });
    }

    fn touch_transform_in(vp: crate::viewport::Viewport, flip_x: bool) -> impl Fn(&mut Touch) {
        move |touch| {
            let p = touch.position;
            touch.position = vec2(
                (p.x - vp.0 as f32) / vp.2 as f32 * 2. - 1.,
                ((p.y - (screen_height() - (vp.1 + vp.3) as f32)) / vp.3 as f32 * 2. - 1.) / (vp.2 as f32 / vp.3 as f32),
            );
            if flip_x {
                touch.position.x *= -1.;
            }
        }
    }

    pub fn get_touches() -> Vec<Touch> {
        Self::get_touches_in(get_viewport())
    }

    /// HUD input uses the on-screen playfield, even while drawing to a
    /// postprocess target whose viewport origin is local to that texture.
    pub fn get_touches_in(vp: crate::viewport::Viewport) -> Vec<Touch> {
        TOUCHES.with(|it| {
            let guard = it.borrow();
            let tr = Self::touch_transform_in(vp, false);
            guard
                .touches
                .iter()
                .cloned()
                .map(|mut it| {
                    tr(&mut it);
                    it
                })
                .collect()
        })
    }

    pub fn update(&mut self, res: &mut Resource, chart: &mut Chart, bad_notes: &mut Vec<BadNote>) {
        chart.blocked_touches.clear();
        if res.config.has_mod(Mods::PERFECT_SOUND) && !res.config.practice_active {
            while let Some((time, sound)) = self.sound_schedule.get(self.sound_cursor) {
                if *time > res.time {
                    break;
                }
                sound.play_chart_cue(res);
                self.sound_cursor += 1;
            }
        }
        if res.config.autoplay() {
            self.auto_play_update(res, chart);
            return;
        }
        let spd = res.config.speed as f64;
        let input_delay = res.config.input_latency_chart_seconds();
        // 黄 / 红键保护：仅拦截 early 蓝键，且保护音符须至少近 10ms。
        let drag_protect = res.config.drag_protect;
        let flick_protect = res.config.flick_protect;

        let uptime = get_uptime();
        // Input belongs to the fitted on-screen playfield, never to whichever
        // framebuffer or camera the previous render pass left active.
        let input_viewport = res.camera.viewport.unwrap_or(res.last_vp);

        let now = res.time;
        let t = now - input_delay;
        // TODO optimize
        let mut touches: HashMap<u64, Touch> = {
            let mut touches = touches();
            let btn = MouseButton::Left;
            let id = button_to_id(btn);
            if is_mouse_button_pressed(btn) {
                let p = mouse_position();
                touches.push(Touch {
                    id,
                    phase: TouchPhase::Started,
                    position: vec2(p.0, p.1),
                    time: f64::NEG_INFINITY,
                });
            } else if is_mouse_button_down(btn) {
                let p = mouse_position();
                touches.push(Touch {
                    id,
                    phase: TouchPhase::Moved,
                    position: vec2(p.0, p.1),
                    time: f64::NEG_INFINITY,
                });
            } else if is_mouse_button_released(btn) {
                let p = mouse_position();
                touches.push(Touch {
                    id,
                    phase: TouchPhase::Ended,
                    position: vec2(p.0, p.1),
                    time: f64::NEG_INFINITY,
                });
            }
            let tr = Self::touch_transform_in(input_viewport, res.config.flip_x());
            touches
                .into_iter()
                .map(|mut it| {
                    tr(&mut it);
                    (it.id, it)
                })
                .collect()
        };
        // use native method of removing blocked id when absent in current snapshot
        self.blocked_finger_ids.retain(|id| touches.contains_key(id));
        let (events, keys_down, keys_held) = TOUCHES.with(|it| {
            let guard = it.borrow();
            let events = guard.touches.clone();
            let (down, held) = guard.keyboard_state(res.config.use_keyboard, &res.config.hotkeys);
            (events, down, held)
        });
        self.key_down_count = keys_held;
        let mut event_order = HashMap::new();
        for (index, event) in events.iter().enumerate() {
            event_order.entry(event.id).or_insert(index);
        }
        {
            fn to_local(Vec2 { x, y }: Vec2) -> Point {
                Point::new(x / screen_width() * 2. - 1., y / screen_height() * 2. - 1.)
            }
            let delta = (now / spd - self.last_time) / (events.len() + 1) as f64;
            let mut t = self.last_time;
            for Touch {
                id,
                phase,
                position: p,
                time,
            } in events.into_iter()
            {
                t += delta;
                let t = t as f32;
                let mut event = Touch {
                    id,
                    phase,
                    position: p,
                    time,
                };
                Self::touch_transform_in(input_viewport, res.config.flip_x())(&mut event);
                touch_frame::merge_event(&mut touches, &mut self.blocked_finger_ids, event);
                let p = to_local(p);
                match phase {
                    TouchPhase::Started => {
                        self.trackers.insert(id, FlickTracker::new(res.dpi, t, p));
                    }
                    TouchPhase::Moved | TouchPhase::Stationary => {
                        if let Some(tracker) = self.trackers.get_mut(&id) {
                            tracker.push(t, p);
                        }
                    }
                    TouchPhase::Ended => {
                        self.trackers.remove(&id);
                    }
                    TouchPhase::Cancelled => {
                        self.trackers.remove(&id);
                    }
                }
            }
        }
        // ended and cancelled touches are now removable
        touches.retain(|_, touch| !matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled));
        let mut touches: Vec<Touch> = touches
            .into_values()
            .map(|mut it| {
                it.time = if it.time.is_infinite() {
                    f64::NEG_INFINITY
                } else {
                    t - (uptime - it.time) * spd
                };
                it
            })
            .collect();
        if res.config.judge_algorithm == JudgeAlgorithm::Phigros {
            touches.sort_by_key(|touch| (event_order.get(&touch.id).copied().unwrap_or(usize::MAX), touch.id));
        }
        if res.config.practice_active {
            // Held touches stay in screen space. Transform the frame-local copy
            // exactly once, before both zone blocking and note matching.
            let mut view = res.config.practice.view;
            if res.config.flip_x() {
                view.x = -view.x;
            }
            for touch in &mut touches {
                touch.position = view.screen_to_chart(touch.position);
            }
        }
        // Phigros 9th-chapter block areas: a touch that lands inside an active
        if chart.rpen.as_ref().is_some_and(|r| r.camera.is_some()) {
            touches.retain_mut(|touch| {
                let Some(p) = chart.unproject_touch(touch.position, t, res.aspect_ratio) else {
                    return false;
                };
                touch.position = p;
                true
            });
        }
        // Phigros 9th-chapter block areas: a touch that lands inside an active
        // zone (`enableTime <= t < disableTime`) is removed from the touch list,
        // so the notes underneath it are never hit and end up as misses.
        let rpe_input_prepared = chart.prepare_rpe_input_time(t);
        if chart.has_block_areas() {
            if !touches.is_empty() {
                chart.update_block_input(res, t);
            }
            let aspect = res.aspect_ratio;
            let mut blocked_touch_positions = Vec::new();
            // blocking persists after leaving the region until the id disappears from the touches
            touches.retain(|touch| {
                let p = Vector::new(touch.position.x, -touch.position.y);
                let inside = !self.blocked_finger_ids.contains(&touch.id) && chart.touch_blocked(p, t, aspect);
                if finger_blocked(&mut self.blocked_finger_ids, touch.id, TouchPhase::Stationary, inside) {
                    blocked_touch_positions.push((touch.id, p));
                    false
                } else {
                    true
                }
            });
            chart.blocked_touches = blocked_touch_positions;
        }
        // pos[line][touch]
        let mut pos = Vec::<Vec<Option<Point>>>::with_capacity(chart.lines.len());
        for id in 0..chart.lines.len() {
            if !rpe_input_prepared {
                chart.lines[id].object.set_time(t);
            }
            let inv = chart.lines[id].now_transform(res, &chart.lines).try_inverse().unwrap();
            pos.push(
                touches
                    .iter()
                    .map(|touch| {
                        let p = touch.position;
                        let p = inv.transform_point(&Point::new(p.x, -p.y));
                        fn ok(f: f32) -> bool {
                            matches!(f.classify(), FpCategory::Zero | FpCategory::Subnormal | FpCategory::Normal)
                        }
                        if ok(p.x) && ok(p.y) {
                            Some(p)
                        } else {
                            None
                        }
                    })
                    .collect(),
            );
        }
        let time_of = |touch: &Touch| {
            if touch.time.is_infinite() {
                t
            } else {
                touch.time
            }
        };
        let limits = res.windows;
        let milthm = res.config.mods.contains(crate::config::Mods::MILTHM);
        let has_hold_contact = !touches.is_empty() || self.key_down_count != 0;
        let mut judgements = Vec::new();
        // 尾判模式：hold 的尾判需要额外结算一次（`(line_id, note_id, 尾判偏移)`）。
        // 和 `judgements` 分开收集，避免在后面那个循环里再借 `self.notes`。
        let mut tail_judgements: Vec<(usize, u32, f64)> = Vec::new();
        if res.config.judge_algorithm == JudgeAlgorithm::Phigros {
            let engine = self.phigros.get_or_insert_with(|| {
                let specs = chart
                    .lines
                    .iter()
                    .enumerate()
                    .flat_map(|(line, value)| {
                        value.notes.iter().enumerate().filter(|(_, n)| !n.fake).map(move |(id, n)| phigros::Spec {
                            target: (line, id as u32),
                            time: n.time,
                            end: if let NoteKind::Hold { end_time, .. } = n.kind {
                                end_time
                            } else {
                                n.time
                            },
                            kind: match n.kind {
                                NoteKind::Click => phigros::Kind::Tap,
                                NoteKind::Hold { .. } => phigros::Kind::Hold,
                                NoteKind::Drag => phigros::Kind::Drag,
                                NoteKind::Flick => phigros::Kind::Flick,
                            },
                            skipped: matches!(n.judge, JudgeStatus::Judged),
                        })
                    })
                    .collect();
                phigros::Engine::new(specs)
            });
            // world unit = physical screen height / 10, independent of note size and aspect override.
            let world_scale = input_viewport.2 as f64 / screen_height() as f64 * 5.;
            let mut fingers: Vec<_> = touches
                .iter()
                .map(|touch| phigros::Finger {
                    id: touch.id,
                    started: touch.phase == TouchPhase::Started,
                    world: [touch.position.x as f64 * world_scale, touch.position.y as f64 * world_scale],
                    keyboard: false,
                })
                .collect();
            for key in 0..keys_down.max(u32::from(self.key_down_count != 0)) {
                fingers.push(phigros::Finger {
                    id: u64::MAX / 2 - key as u64,
                    started: key < keys_down,
                    world: [0., 0.],
                    keyboard: true,
                });
            }
            let (windows, events) = engine.step(&res.config, now, get_frame_time() as f64, res.dpi as f64, &fingers, |(line, id), finger| {
                if finger >= touches.len() {
                    return Some((0., 0.));
                }
                let p = pos[line][finger]?;
                let note = &mut chart.lines[line].notes[id as usize];
                note.object.translation.0.set_time(t);
                Some((
                    if res.windows.fullscreen {
                        0.
                    } else {
                        (p.x - note.object.translation.0.now()).abs() as f64 * world_scale / note.judge_area as f64
                    },
                    p.y as f64 * world_scale,
                ))
            });
            res.windows = windows;
            for event in events {
                let (line, id) = event.target;
                let head_fx = if matches!(event.action, phigros::Action::Head { .. }) {
                    chart.lines[line].notes[id as usize].object.set_time(now);
                    let line = &chart.lines[line];
                    let note = &line.notes[id as usize];
                    Some((line.now_transform(res, &chart.lines) * note.object.now(res), note.rotation(line)))
                } else {
                    None
                };
                let note = &mut chart.lines[line].notes[id as usize];
                match event.action {
                    phigros::Action::Head { judgement, offset } => {
                        let perfect = matches!(judgement, Judgement::Perfect | Judgement::PerfectPlus);
                        note.hitsound.play(res);
                        if let Some((matrix, rotation)) = head_fx {
                            let color = note.fx_color.unwrap_or_else(|| {
                                res.config.judge_grading.color(
                                    judgement as usize,
                                    if perfect {
                                        res.res_pack.info.fx_perfect()
                                    } else {
                                        res.res_pack.info.fx_good()
                                    },
                                )
                            });
                            res.with_model(matrix, |res| res.emit_at_origin(rotation, color));
                        }
                        self.judgements
                            .borrow_mut()
                            .push((now, line as u32, id, Err(perfect), offset, Some(judgement)));
                        self.inner.push_recent(offset, judgement, now);
                        if res.config.hold_tail_judge {
                            self.commit(now, judgement, line as u32, id, offset);
                        }
                        note.judge = JudgeStatus::Hold(perfect, now, note.time + offset * spd, false, f64::INFINITY, judgement);
                    }
                    phigros::Action::Score { judgement, offset } => {
                        if res.config.hold_tail_judge && matches!(note.kind, NoteKind::Hold { .. }) {
                            self.inner.push_recent(offset, judgement, now);
                        }
                        if let NoteKind::Hold { end_time, .. } = note.kind {
                            // Keep a successful hold bright and emitting until its real tail.
                            // The Phigros engine has already committed it and never scores it twice.
                            if matches!(judgement, Judgement::Miss) || !note.judge.finish_hold_score(now, end_time) {
                                note.judge = JudgeStatus::Judged;
                            }
                        } else {
                            note.judge = JudgeStatus::Judged;
                        }
                        judgements.push((judgement, line, id, Some(note.time + offset * spd)));
                    }
                    phigros::Action::EndHold => note.judge = JudgeStatus::Judged,
                }
            }
        } else {
            // clicks & flicks (the established Phira Pro engine).
            for (id, touch) in touches.iter().enumerate() {
                let click = touch.phase == TouchPhase::Started;
                let flick = matches!(touch.phase, TouchPhase::Moved | TouchPhase::Stationary)
                    && self.trackers.get_mut(&touch.id).is_some_and(|it| it.flicked);
                if !(click || flick) {
                    continue;
                }
                let t = time_of(touch);
                let mut matcher = TouchMatcher::new(click, drag_protect, flick_protect, limits.bad);
                for (line_id, ((line, pos), (idx, st))) in chart.lines.iter_mut().zip(pos.iter()).zip(self.notes.iter_mut()).enumerate() {
                    let Some(pos) = pos[id] else {
                        continue;
                    };
                    for id in &idx[*st..] {
                        let note = &mut line.notes[*id as usize];
                        if click && self.click_protected.contains(&(line_id, *id)) {
                            continue;
                        }
                        if !matches!(note.judge, JudgeStatus::NotJudged | JudgeStatus::PreJudge) {
                            continue;
                        }
                        if !click && matches!(note.kind, NoteKind::Click | NoteKind::Hold { .. }) {
                            continue;
                        }
                        let offset = timing_error(t, note.time, spd);
                        if -offset >= matcher.time_limit(limits.early[3]) {
                            break;
                        }
                        let limits = limits.for_offset(offset);
                        let dt = offset.abs();
                        let x = &mut note.object.translation.0;
                        x.set_time(t);
                        let dist = if limits.fullscreen {
                            0.
                        } else {
                            (x.now() - pos.x).abs() as f64 / note.judge_area as f64
                        };
                        if dist > X_DIFF_MAX {
                            continue;
                        }
                        let gate = if matches!(note.kind, NoteKind::Click) {
                            limits.bad - limits.perfect * (dist - 0.9).max(0.)
                        } else {
                            limits.acceptance()
                        };
                        if dt > gate {
                            continue;
                        }
                        matcher.consider((line_id, *id), &note.kind, &note.judge, offset, dt, dist, limits.acceptance());
                    }
                }
                if let Some(candidate) = matcher.finish() {
                    let (line_id, id) = candidate.target;
                    let dt = candidate.dt;
                    let limits = limits.for_offset(candidate.offset);
                    let line = &mut chart.lines[line_id];
                    if candidate.protected {
                        let note = &mut line.notes[id as usize];
                        consume_click_protection(&note.kind, &mut self.click_protected, (line_id, id));
                        continue;
                    }
                    if matches!(line.notes[id as usize].kind, NoteKind::Drag) {
                        continue;
                    }
                    if click {
                        // click & hold
                        let note = &mut line.notes[id as usize];
                        if matches!(note.kind, NoteKind::Flick) {
                            continue; // to next loop
                        }
                        if dt <= limits.acceptance() || matches!(note.kind, NoteKind::Hold { .. }) {
                            let perfect = dt <= limits.perfect;
                            match note.kind {
                                NoteKind::Click => {
                                    note.judge = JudgeStatus::Judged;
                                    let judgement = judgement_at_distance(dt, &limits, false);
                                    judgements.push((judgement, line_id, id, Some(t)));
                                }
                                NoteKind::Hold { .. } => {
                                    note.hitsound.play(res);
                                    let offset = candidate.offset;
                                    let event_time = t + input_delay;
                                    self.judgements.borrow_mut().push((
                                        event_time,
                                        line_id as _,
                                        id,
                                        Err(perfect),
                                        offset,
                                        Some(judgement_at_distance(dt, &limits, false)),
                                    ));
                                    // 头判的偏移：按下时就进判定条（原来要等按住结束才显示）。
                                    let head_j = judgement_at_distance(dt, &limits, false);
                                    self.inner.push_recent(offset, head_j, event_time);
                                    // 尾判模式：头判在按下时立即结算，尾判等松手 / 结尾再结算。
                                    if res.config.hold_tail_judge {
                                        self.commit(event_time, head_j, line_id as _, id, offset);
                                    }
                                    note.judge = JudgeStatus::Hold(perfect, event_time, t, false, f64::INFINITY, head_j);
                                }
                                _ => unreachable!(),
                            };
                        } else {
                            // prevent extra judgements
                            if matches!(note.judge, JudgeStatus::NotJudged) {
                                // keep the note after bad judgement
                                line.notes[id as usize].judge = JudgeStatus::PreJudge;
                                judgements.push((Judgement::Bad, line_id, id, None));
                            }
                        }
                    } else {
                        // flick
                        line.notes[id as usize].judge = JudgeStatus::PreJudge;
                        if let Some(tracker) = self.trackers.get_mut(&touch.id) {
                            tracker.flicked = false;
                        }
                    }
                }
            }
            for _ in 0..keys_down {
                // find the earliest not judged click / hold note
                if let Some((line_id, id)) = chart
                    .lines
                    .iter()
                    .zip(self.notes.iter())
                    .enumerate()
                    .filter_map(|(line_id, (line, (idx, st)))| {
                        idx[*st..]
                            .iter()
                            .cloned()
                            .find(|id| {
                                let note = &line.notes[*id as usize];
                                matches!(note.judge, JudgeStatus::NotJudged) && matches!(note.kind, NoteKind::Click | NoteKind::Hold { .. })
                            })
                            .map(|id| (line_id, id))
                    })
                    .min_by_key(|(line_id, id)| chart.lines[*line_id].notes[*id as usize].time.not_nan())
                {
                    let note = &mut chart.lines[line_id].notes[id as usize];
                    let offset = timing_error(t, note.time, spd);
                    let limits = limits.for_offset(offset);
                    let dt = offset.abs();
                    if dt
                        <= if matches!(note.kind, NoteKind::Click) {
                            limits.bad
                        } else {
                            limits.acceptance()
                        }
                    {
                        let perfect = dt <= limits.perfect;
                        match note.kind {
                            NoteKind::Click => {
                                note.judge = JudgeStatus::Judged;
                                judgements.push((judgement_at_distance(dt, &limits, false), line_id, id, None));
                            }
                            NoteKind::Hold { .. } => {
                                note.hitsound.play(res);
                                self.judgements.borrow_mut().push((
                                    now,
                                    line_id as _,
                                    id,
                                    Err(perfect),
                                    offset,
                                    Some(judgement_at_distance(dt, &limits, false)),
                                ));
                                // 头判的偏移：按下时就进判定条（原来要等按住结束才显示）。
                                let head_j = judgement_at_distance(dt, &limits, false);
                                self.inner.push_recent(offset, head_j, now);
                                // 尾判模式：头判在按下时立即结算，尾判等松手 / 结尾再结算。
                                if res.config.hold_tail_judge {
                                    self.commit(now, head_j, line_id as _, id, offset);
                                }
                                note.judge = JudgeStatus::Hold(perfect, now, t, false, f64::INFINITY, head_j);
                            }
                            _ => unreachable!(),
                        };
                    }
                } else {
                    break;
                }
            }
            for (line_id, ((line, pos), (idx, st))) in chart.lines.iter_mut().zip(pos.iter()).zip(self.notes.iter()).enumerate() {
                line.object.set_time(t);
                for id in &idx[*st..] {
                    let note = &mut line.notes[*id as usize];
                    if let NoteKind::Hold { end_time, .. } = &note.kind {
                        if milthm {
                            if let JudgeStatus::Hold(_, _, _, ref mut pre_judge, _, _) = note.judge {
                                if t >= *end_time {
                                    *pre_judge = true;
                                } else if !has_hold_contact {
                                    note.judge = JudgeStatus::Judged;
                                    judgements.push((Judgement::Miss, line_id, *id, None));
                                }
                                continue;
                            }
                        }
                        if res.config.hold_tail_judge {
                            // 尾判（mania 风格）：头判在按下时已结算，这里只跟踪「松手时刻」，
                            // 到结尾时刻再按松手早晚结算尾判（见下面的 `tail_judgements`）。
                            if let JudgeStatus::Hold(_, _, _, _, ref mut up_time, _) = note.judge {
                                let x = &mut note.object.translation.0;
                                x.set_time(t);
                                let x = x.now();
                                let on_note = self.key_down_count != 0
                                    || pos.iter().any(|it| {
                                        it.is_some_and(|it| limits.fullscreen || (it.x - x).abs() as f64 / note.judge_area as f64 <= X_DIFF_MAX)
                                    });
                                if on_note {
                                    *up_time = f64::INFINITY;
                                } else {
                                    if up_time.is_infinite() {
                                        *up_time = t;
                                    }
                                    // 松手位置离结尾还远（超出 bad 窗）→ 尾判直接 Miss。
                                    if t > *up_time + UP_TOLERANCE && (*end_time - t) / spd > limits.early[3] {
                                        note.judge = JudgeStatus::Judged;
                                        judgements.push((Judgement::Miss, line_id, *id, None));
                                    }
                                }
                                continue;
                            }
                        }
                        if let JudgeStatus::Hold(_, _, _, ref mut pre_judge, ref mut up_time, _) = note.judge {
                            if (*end_time - t) / spd <= limits.early[3] {
                                *pre_judge = true;
                                continue;
                            }
                            let x = &mut note.object.translation.0;
                            x.set_time(t);
                            let x = x.now();
                            if self.key_down_count == 0
                                && !pos.iter().any(|it| {
                                    it.is_some_and(|it| limits.fullscreen || (it.x - x).abs() as f64 / note.judge_area as f64 <= X_DIFF_MAX)
                                })
                            {
                                if t > *up_time + UP_TOLERANCE {
                                    note.judge = JudgeStatus::Judged;
                                    judgements.push((Judgement::Miss, line_id, *id, None));
                                } else if up_time.is_infinite() {
                                    *up_time = t;
                                }
                            } else {
                                *up_time = f64::INFINITY;
                            }
                            continue;
                        }
                    }
                    if !matches!(note.judge, JudgeStatus::NotJudged) {
                        continue;
                    }
                    // process miss
                    let dt = (t - note.time) / spd;
                    if dt > limits.late[3] {
                        note.judge = JudgeStatus::Judged;
                        judgements.push((Judgement::Miss, line_id, *id, None));
                        if res.config.hold_tail_judge && matches!(note.kind, NoteKind::Hold { .. }) {
                            // 尾判模式下 hold 头尾各算一次
                            judgements.push((Judgement::Miss, line_id, *id, None));
                        }
                        continue;
                    }
                    if -dt > limits.early[3] {
                        break;
                    }
                    if !matches!(note.kind, NoteKind::Drag) && (self.key_down_count == 0 || !matches!(note.kind, NoteKind::Flick)) {
                        continue;
                    }
                    let limits = limits.for_offset(dt);
                    let dt = dt.abs();
                    let x = &mut note.object.translation.0;
                    x.set_time(t);
                    let x = x.now();
                    if self.key_down_count != 0
                        || pos.iter().any(|it| {
                            it.is_some_and(|it| {
                                let dx = if limits.fullscreen {
                                    0.
                                } else {
                                    (it.x - x).abs() as f64 / note.judge_area as f64
                                };
                                dx <= X_DIFF_MAX && dt <= (limits.bad - limits.perfect * (dx - 0.9).max(0.))
                            })
                        })
                    {
                        note.judge = JudgeStatus::PreJudge;
                    }
                }
            }
            // process pre-judge
            for (line_id, (line, (idx, st))) in chart.lines.iter_mut().zip(self.notes.iter()).enumerate() {
                line.object.set_time(t);
                for id in &idx[*st..] {
                    let note = &mut line.notes[*id as usize];
                    // 尾判模式：按松手时刻相对结尾的早晚结算尾判（头判已在按下时结算）。
                    if res.config.hold_tail_judge {
                        if let JudgeStatus::Hold(_, _, _, _, up, _) = note.judge {
                            if let NoteKind::Hold { end_time, .. } = note.kind {
                                if end_time <= t {
                                    note.judge = JudgeStatus::Judged;
                                    let off = if up.is_infinite() { 0. } else { timing_error(up, end_time, spd) };
                                    tail_judgements.push((line_id, *id, off));
                                    continue;
                                }
                            }
                        }
                    }
                    if let JudgeStatus::Hold(_, _, diff, true, _, _) = note.judge {
                        if let NoteKind::Hold { end_time, .. } = &note.kind {
                            if *end_time <= t {
                                note.judge = JudgeStatus::Judged;
                                let offset = timing_error(diff, note.time, spd);
                                let judgement = judgement_of_offset(offset, &limits);
                                judgements.push((judgement, line_id, *id, Some(diff)));
                                continue;
                            }
                        }
                    }
                    // TODO adjust
                    let ghost_t = t + limits.acceptance();
                    if matches!(note.kind, NoteKind::Click) {
                        if ghost_t < note.time {
                            break;
                        }
                    } else if t < note.time {
                        // `idx` 按时间有序：遇到未来音符后，后面全是未来音符，直接 break 退出即可。
                        // （原来是 `continue`，会在**每帧**把该线从 `st` 到结尾的**全部**音符扫一遍，
                        // 非 Click 音符极多的谱面（Flick/Drag 观赏谱）会因此每帧扫描数百万个音符而卡死。）
                        break;
                    }
                    if matches!(note.judge, JudgeStatus::PreJudge) {
                        let diff = if let JudgeStatus::Hold(_, _, diff, _, _, _) = note.judge {
                            Some(diff)
                        } else {
                            None
                        };
                        note.judge = JudgeStatus::Judged;
                        if !matches!(note.kind, NoteKind::Click) {
                            let judgement =
                                if diff.is_some_and(|d| (d - note.time).abs() / spd <= limits.for_offset((d - note.time) / spd).perfect_plus) {
                                    Judgement::PerfectPlus
                                } else {
                                    Judgement::Perfect
                                };
                            judgements.push((judgement, line_id, *id, diff));
                        }
                    }
                }
            }
        }
        for (judgement, line_id, id, diff) in judgements {
            // Special notes have no tap timing offset. Store successful hits in
            // the highest enabled perfect grade, including Phigros-engine events.
            let judgement = if matches!(chart.lines[line_id].notes[id as usize].kind, NoteKind::Drag | NoteKind::Flick)
                && matches!(judgement, Judgement::Perfect | Judgement::PerfectPlus)
            {
                if res.config.judge_grading.perfect_plus {
                    Judgement::PerfectPlus
                } else {
                    Judgement::Perfect
                }
            } else {
                judgement
            };
            let judgement = if res.config.judge_grading.mania && matches!(judgement, Judgement::Bad) {
                Judgement::Miss
            } else {
                judgement
            };
            let line = &mut chart.lines[line_id];
            let note = &mut line.notes[id as usize];
            if res.config.judge_grading.mania && matches!(judgement, Judgement::Miss) {
                note.judge = JudgeStatus::Judged;
            }
            line.object.set_time(now);
            note.object.set_time(now);
            let line = &chart.lines[line_id];
            let note = &line.notes[id as usize];
            let line_tr = line.now_transform(res, &chart.lines);
            let offset = if matches!(judgement, Judgement::Miss) {
                0.25
            } else if matches!(note.kind, NoteKind::Drag | NoteKind::Flick) {
                0.
            } else {
                timing_error(diff.unwrap_or(t), note.time, spd)
            };
            // 拖拽/滑动的偏移是补齐出来的合成值，不进判定条；
            // hold 的头判偏移在按下时已经进过判定条了，这里不再重复。
            if !matches!(note.kind, NoteKind::Drag | NoteKind::Flick | NoteKind::Hold { .. }) {
                self.inner.push_recent(offset, judgement, now);
            }
            self.commit(now, judgement, line_id as _, id, offset);
            if matches!(note.kind, NoteKind::Hold { .. }) {
                continue;
            }
            if match judgement {
                // Perfect+ 与 P 都算命中：都要出打击特效与音效。
                // （漏掉 `PerfectPlus` 会让Perfect+ 以及自动判定的拖拽 / 滑动音符完全没有特效和音效，
                // 多押时几路按键的时间戳略有差异、常常一个Perfect+ 一个不是，看起来就像「只渲染了一个」。）
                Judgement::Perfect | Judgement::PerfectPlus => {
                    res.with_model(line_tr * note.object.now(res), |res| {
                        res.emit_at_origin(
                            note.rotation(line),
                            note.fx_color
                                .unwrap_or_else(|| res.config.judge_grading.color(judgement as usize, res.res_pack.info.fx_perfect())),
                        )
                    });
                    true
                }
                Judgement::Good | Judgement::Great | Judgement::Ok | Judgement::Meh => {
                    res.with_model(line_tr * note.object.now(res), |res| {
                        res.emit_at_origin(
                            note.rotation(line),
                            note.fx_color
                                .unwrap_or_else(|| res.config.judge_grading.color(judgement as usize, res.res_pack.info.fx_good())),
                        )
                    });
                    true
                }
                Judgement::Bad => {
                    if !matches!(note.kind, NoteKind::Hold { .. }) {
                        bad_notes.push(BadNote {
                            time: now,
                            kind: note.kind.clone(),
                            matrix: {
                                let mut mat = line_tr;
                                if !note.above {
                                    mat.append_nonuniform_scaling_mut(&Vector::new(1., -1.));
                                }
                                let incline_sin = line.incline.now_opt().map(|it| it.to_radians().sin()).unwrap_or_default();
                                mat *= note.now_transform(
                                    res,
                                    &line.ctrl_obj.borrow_mut(),
                                    ((note.height - line.height.now() as f64) / res.aspect_ratio as f64 * note.speed * res.config.flow_speed as f64)
                                        as f32,
                                    incline_sin,
                                );
                                mat
                            },
                        });
                    }
                    false
                }
                _ => false,
            } {
                note.hitsound.play(res);
            }
        }
        for (line, (idx, st)) in chart.lines.iter().zip(self.notes.iter_mut()) {
            while idx
                .get(*st)
                .is_some_and(|id| matches!(line.notes[*id as usize].judge, JudgeStatus::Judged))
            {
                *st += 1;
            }
        }
        // 尾判模式：hold 的尾判统一在这里结算——按松手时刻相对结尾的早晚定档。
        for (line_id, id, off) in tail_judgements {
            let j = judgement_of_offset(off, &limits);
            self.inner.push_recent(off, j, now);
            self.commit(now, j, line_id as _, id, off);
        }
        self.last_time = now / spd;
    }

    fn auto_play_update(&mut self, res: &mut Resource, chart: &mut Chart) {
        let t = res.time;
        let spd = res.config.speed as f64;
        let mut judgements = Vec::new();
        for (line_id, (line, (idx, st))) in chart.lines.iter_mut().zip(self.notes.iter_mut()).enumerate() {
            for id in &idx[*st..] {
                let note = &mut line.notes[*id as usize];
                if let JudgeStatus::Hold(..) = note.judge {
                    if let NoteKind::Hold { end_time, .. } = note.kind {
                        if t >= end_time {
                            note.judge = JudgeStatus::Judged;
                            judgements.push((line_id, *id));
                            continue;
                        }
                    }
                }
                if !matches!(note.judge, JudgeStatus::NotJudged) {
                    continue;
                }
                if note.time > t {
                    break;
                }
                note.judge = if matches!(note.kind, NoteKind::Hold { .. }) {
                    note.hitsound.play(res);
                    self.judgements
                        .borrow_mut()
                        .push((t, line_id as _, *id, Err(true), 0., Some(Judgement::PerfectPlus)));
                    JudgeStatus::Hold(
                        true,
                        t,
                        (t - note.time) / spd,
                        false,
                        f64::INFINITY,
                        if res.config.judge_grading.perfect_plus {
                            Judgement::PerfectPlus
                        } else {
                            Judgement::Perfect
                        },
                    )
                } else {
                    judgements.push((line_id, *id));
                    JudgeStatus::Judged
                };
            }
            while idx
                .get(*st)
                .is_some_and(|id| matches!(line.notes[*id as usize].judge, JudgeStatus::Judged))
            {
                *st += 1;
            }
        }
        for (line_id, id) in judgements.into_iter() {
            self.commit(t, Judgement::PerfectPlus, line_id as _, id, 0.);
            // 尾判模式：hold 头尾各算一次。
            if res.config.hold_tail_judge && matches!(chart.lines[line_id].notes[id as usize].kind, NoteKind::Hold { .. }) {
                self.commit(t, Judgement::PerfectPlus, line_id as _, id, 0.);
            }
            let (note_transform, note_hitsound) = {
                let line = &mut chart.lines[line_id];
                let note = &mut line.notes[id as usize];
                let nt = if matches!(note.kind, NoteKind::Hold { .. }) { t } else { note.time };
                line.object.set_time(nt);
                note.object.set_time(nt);
                (note.object.now(res), note.hitsound.clone())
            };
            let line = &chart.lines[line_id];
            let note = &line.notes[id as usize];
            res.with_model(line.now_transform(res, &chart.lines) * note_transform, |res| {
                res.emit_at_origin(
                    note.rotation(line),
                    note.fx_color.unwrap_or_else(|| {
                        res.config
                            .judge_grading
                            .color(if res.config.judge_grading.perfect_plus { 4 } else { 0 }, res.res_pack.info.fx_perfect())
                    }),
                )
            });
            if !matches!(note.kind, NoteKind::Hold { .. }) {
                note_hitsound.play(res);
            }
        }
    }

    #[inline]
    pub fn result(&self, no_combo_score: bool) -> PlayResult {
        self.inner.result(no_combo_score)
    }

    #[inline]
    pub fn combo(&self) -> u32 {
        self.inner.combo()
    }
    pub fn perfect_combo(&self) -> u32 {
        self.inner.perfect_combo()
    }

    #[inline]
    pub fn counts(&self) -> [u32; 8] {
        self.inner.counts()
    }

    pub fn recent_hits(&self) -> &[RecentHit] {
        self.inner.recent_hits()
    }

    pub fn mean_offset(&self) -> Option<f64> {
        self.inner.mean_offset()
    }

    pub fn hp(&self) -> f32 {
        self.inner.hp()
    }

    pub(crate) fn course_life(&self) -> Option<crate::course::CourseLife> {
        #[cfg(not(closed))]
        {
            self.inner.health.course_life()
        }
        #[cfg(closed)]
        {
            None
        }
    }

    /// Seed the next course chart before its gameplay scene is entered.
    pub fn carry_course_life(&mut self, life: crate::course::CourseLife) {
        #[cfg(not(closed))]
        self.inner.health.carry_course_life(life);
    }

    pub fn configure_health(&mut self, config: &Config, course: bool) {
        #[cfg(not(closed))]
        {
            self.inner.health = health::Health::from_config(config, course);
        }
        #[cfg(closed)]
        {
            self.inner.set_hp_amount(config.hp_amount);
            self.inner.set_hp_scale(config.hp_scale);
        }
    }
}

struct Handler {
    status: TouchStatus,
    wheel: (f32, f32),
    seen_keys: HashSet<KeyCode>,
}
impl Handler {
    fn finalize(&mut self) {
        // Recover missing subscriber events from the native frame snapshot.
        for key in crate::hotkeys::pressed_keys() {
            if !self.seen_keys.contains(&key) { self.status.press_key(key, false); }
        }
        // Reconcile with the native snapshot if a release was lost (e.g. focus loss).
        self.status.held_keys.retain(|key| is_key_down(*key));
        if is_mouse_button_down(MouseButton::Left) {
            self.status.touches.push(Touch {
                id: button_to_id(MouseButton::Left),
                phase: TouchPhase::Moved,
                position: mouse_position().into(),
                time: f64::NEG_INFINITY,
            });
        }
    }
}

fn button_to_id(button: MouseButton) -> u64 {
    u64::MAX
        - match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            MouseButton::Unknown => 3,
        }
}

impl EventHandler for Handler {
    fn update(&mut self, _: &mut miniquad::Context) {}
    fn draw(&mut self, _: &mut miniquad::Context) {}
    fn touch_event(&mut self, _: &mut miniquad::Context, phase: miniquad::TouchPhase, id: u64, x: f32, y: f32, time: f64) {
        let phase_name = match phase {
            miniquad::TouchPhase::Started => "down",
            miniquad::TouchPhase::Moved => "move",
            miniquad::TouchPhase::Ended => "up",
            miniquad::TouchPhase::Cancelled => "cancel",
        };
        crate::input_capture::push("touch", phase_name, id, time, Some((x, y)));
        self.status.touches.push(Touch {
            id,
            phase: phase.into(),
            position: vec2(x, y),
            time,
        });
    }

    fn mouse_wheel_event(&mut self, _ctx: &mut miniquad::Context, x: f32, y: f32) {
        self.wheel.0 += x;
        self.wheel.1 += y;
    }

    fn mouse_button_down_event(&mut self, _ctx: &mut miniquad::Context, button: MouseButton, x: f32, y: f32) {
        crate::input_capture::push("mouse", "down", button_to_id(button), f64::NEG_INFINITY, Some((x, y)));
        self.status.touches.push(Touch {
            id: button_to_id(button),
            phase: TouchPhase::Started,
            position: vec2(x, y),
            time: f64::NEG_INFINITY,
        });
    }

    fn mouse_button_up_event(&mut self, _ctx: &mut miniquad::Context, button: MouseButton, x: f32, y: f32) {
        crate::input_capture::push("mouse", "up", button_to_id(button), f64::NEG_INFINITY, Some((x, y)));
        self.status.touches.push(Touch {
            id: button_to_id(button),
            phase: TouchPhase::Ended,
            position: vec2(x, y),
            time: f64::NEG_INFINITY,
        });
    }

    fn key_down_event(&mut self, _ctx: &mut miniquad::Context, _keycode: KeyCode, _keymods: miniquad::KeyMods, repeat: bool) {
        crate::input_capture::push("keyboard", if repeat { "repeat" } else { "down" }, _keycode as u64, f64::NEG_INFINITY, None);
        self.seen_keys.insert(_keycode);
        self.status.press_key(_keycode, repeat);
    }

    fn key_up_event(&mut self, _ctx: &mut miniquad::Context, _keycode: KeyCode, _keymods: miniquad::KeyMods) {
        crate::input_capture::push("keyboard", "up", _keycode as u64, f64::NEG_INFINITY, None);
        self.seen_keys.insert(_keycode);
        self.status.release_key(_keycode);
    }

    fn mouse_motion_event(&mut self, _ctx: &mut miniquad::Context, x: f32, y: f32) {
        crate::input_capture::push("mouse", "move", button_to_id(MouseButton::Left), f64::NEG_INFINITY, Some((x, y)));
    }
}

#[derive(Default)]
pub struct PlayResult {
    pub grading: crate::config::JudgeGrading,
    pub score: u32,
    pub accuracy: f64,
    pub max_combo: u32,
    pub num_of_notes: u32,
    pub counts: [u32; 8],
    pub early: u32,
    pub late: u32,
    /// Score-protocol RMS timing error (seconds), including 250ms misses.
    pub std: f32,
    /// 本局所有有效命中偏差的平均值（秒），负数偏早、正数偏晚。
    pub mean: f32,
    /// 本局所有有效命中的偏移（秒），供结算界面绘制偏差分布直方图。
    pub offsets: Vec<f64>,
    /// 判定时间误差分布（-HIST_MAX_MS .. +HIST_MAX_MS，共 HIST_BUCKETS 个桶）。
    pub hist: [u32; HIST_BUCKETS],
    pub early_kind: [u32; 8],
    pub late_kind: [u32; 8],
}

impl PlayResult {
    pub fn displayed_score(&self, theoretical: bool) -> u32 {
        score_for_display(self.score, self.counts[Judgement::PerfectPlus as usize], theoretical && self.grading.perfect_plus)
    }
}

fn score_for_display(score: u32, perfect_plus: u32, theoretical: bool) -> u32 {
    score.saturating_add(if theoretical { perfect_plus } else { 0 })
}

pub fn icon_index(score: u32, full_combo: bool) -> usize {
    match (score, full_combo) {
        (1000000, _) => 7,
        (_, true) => 6,
        (x, _) if x < 700000 => 0,
        (x, _) if x < 820000 => 1,
        (x, _) if x < 880000 => 2,
        (x, _) if x < 920000 => 3,
        (x, _) if x < 960000 => 4,
        _ => 5,
    }
}

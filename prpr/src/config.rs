//! Configuration module of the playing environment.\
//! e.g. player name, volume, speed, autoplay, etc.

use bitflags::bitflags;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

/// Persisted sentinel for unlimited rendering / maximum mobile refresh rate.
pub const UNLIMITED_FPS: u16 = u16::MAX;

mod grading;
pub use grading::JudgeGrading;
mod timing;
pub use timing::JudgeTiming;
mod phigros;
pub use phigros::PhigrosRules;
mod mania;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JudgeAlgorithm {
    #[default]
    PhiraPro,
    Phigros,
}
use std::cell::Cell;

pub static TIPS: Lazy<Vec<String>> = Lazy::new(|| include_str!("tips.txt").split('\n').map(str::to_owned).collect());

/// Phira Pro：自服（`phira-pro-api`）基础地址。
///
/// 「读官服、写自服」：谱面 / 用户 / 全局 rks 仍走官服；成绩固定上传到这里，
/// 单谱排行榜把官服与自服的记录合并展示。**固定值，不可配置。**
pub const PRO_API_URL: &str = "https://api.phira.pro";

thread_local! {
    static GLOBAL_OFFSET_REQUEST: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Pass the absolute offset (chart seconds) to the client on the scene thread for persistence.
pub(crate) fn request_global_offset(offset: f32) {
    GLOBAL_OFFSET_REQUEST.set(Some(offset));
}

pub fn take_global_offset_request() -> Option<f32> {
    GLOBAL_OFFSET_REQUEST.take()
}

/// LIFE 流光配色。
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, Debug)]
pub enum HealthBarColor {
    White,
    Green,
    Blue,
    #[default]
    Red,
    Golden,
    Rainbow,
}

impl HealthBarColor {
    pub const ALL: [HealthBarColor; 6] = [Self::White, Self::Green, Self::Blue, Self::Red, Self::Golden, Self::Rainbow];

    /// 血条填充色（RGB，0..=1）。
    pub fn rgb(self) -> (f32, f32, f32) {
        match self {
            Self::White => (1., 1., 1.),
            Self::Green => (0.35, 0.85, 0.45),
            Self::Blue => (0.4, 0.65, 1.),
            Self::Red => (1., 0., 0.),
            Self::Golden => (1., 0.85, 0.35),
            Self::Rainbow => (0.8, 0.55, 1.),
        }
    }

    /// 轮换到下一个颜色（设置页的色块按钮用）。
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|it| *it == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthFailureEffect {
    #[default]
    RedFlash,
    Slowdown,
}

bitflags! {
    #[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, Debug)]
    #[serde(transparent)]
    pub struct Mods: i32 {
        const AUTOPLAY = 0x0001;
        const FLIP_X = 0x0002;
        const FADE_OUT = 0x0004;
        const FADE_IN = 0x0008;
        const NIGHTCORE = 0x0010;
        const RAINBOW = 0x0020;
        const NO_SHADER = 0x0040;
        const INSTANT_DEATH_AP = 0x0080;
        const INSTANT_DEATH_FC = 0x0100;
        /// Phira Pro：所有判定窗口减半（更严格的判定）。因为只会让成绩更难，
        /// 所以不计入 `UNRATED`。
        const STRICT_JUDGE = 0x0200;
        /// Phira Pro：忽略横向位置，点屏幕任意处即可判定到最近的音符。
        /// 会让成绩更容易，因此计入 `UNRATED`。
        const FULLSCREEN_JUDGE = 0x0400;
        /// Phira Pro：失败只记录、不中止本局（练习用，血条与即时死亡都不会中断游玩）。
        /// 会让成绩更容易，因此计入 `UNRATED`。
        const NO_FAIL = 0x0800;
        /// 去连击分：连击不再计入分数，`score = accuracy * 1_000_000`。
        /// 会让成绩更容易，因此计入 `UNRATED`。
        ///
        /// 注：上游改版 Phirc Mod++ 把这个标志放在 `0x0200`，但我们的 `0x0200` 已被
        /// `STRICT_JUDGE` 占用，所以顺延到 `0x1000`（两边配置互不通用）。
        const NO_COMBO_SCORE = 0x1000;
        /// Practice cue: sounds follow the chart clock, independent of judgement.
        const PERFECT_SOUND = 0x2000;
        const NOTE_TAP = 0x4000;
        const NOTE_DRAG = 0x8000;
        const NOTE_FLICK = 0x10000;
        const MILTHM = 0x20000;
        const NOTE_BEHAVIOR = Self::NOTE_TAP.bits() | Self::NOTE_DRAG.bits() | Self::NOTE_FLICK.bits();

        const UNRATED = Self::AUTOPLAY.bits()
            | Self::NO_SHADER.bits()
            | Self::FULLSCREEN_JUDGE.bits()
            | Self::NO_FAIL.bits()
            | Self::NO_COMBO_SCORE.bits()
            | Self::PERFECT_SOUND.bits()
            | Self::MILTHM.bits()
            | Self::NOTE_BEHAVIOR.bits();
    }
}

impl Mods {
    pub fn note_behavior(self) -> crate::practice::NoteBehavior {
        use crate::practice::NoteBehavior::*;
        if self.contains(Self::NOTE_TAP) {
            Tap
        } else if self.contains(Self::NOTE_DRAG) {
            Drag
        } else if self.contains(Self::NOTE_FLICK) {
            Flick
        } else {
            Original
        }
    }
    pub fn cycle_note_behavior(&mut self) {
        use crate::practice::NoteBehavior::*;
        let next = self.note_behavior().next();
        self.remove(Self::NOTE_BEHAVIOR);
        self.insert(match next {
            Original => Self::empty(),
            Tap => Self::NOTE_TAP,
            Drag => Self::NOTE_DRAG,
            Flick => Self::NOTE_FLICK,
        });
    }
    pub fn toggle_mod(&mut self, flag: Mods) {
        if self.contains(flag) {
            self.remove(flag);
        } else {
            for &conflict in Mods::conflicts(flag) {
                self.remove(conflict);
            }
            self.insert(flag);
        }
    }
    fn conflicts(flag: Mods) -> &'static [Mods] {
        match flag {
            Mods::FADE_IN => &[Mods::FADE_OUT],
            Mods::FADE_OUT => &[Mods::FADE_IN],
            Mods::INSTANT_DEATH_AP => &[Mods::INSTANT_DEATH_FC, Mods::NO_FAIL],
            Mods::INSTANT_DEATH_FC => &[Mods::INSTANT_DEATH_AP, Mods::NO_FAIL],
            Mods::NO_FAIL => &[Mods::INSTANT_DEATH_AP, Mods::INSTANT_DEATH_FC],
            _ => &[],
        }
    }
}

pub const DEFAULT_LOG_STORAGE_MIB: u16 = 64;
pub const LOG_STORAGE_LIMITS_MIB: [u16; 6] = [16, 32, 64, 128, 256, 512];

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub judge_algorithm: JudgeAlgorithm,
    pub judge_timing: JudgeTiming,
    pub judge_grading: JudgeGrading,
    pub phigros_rules: PhigrosRules,
    /// UI font scale selector: 80/90/100/110/120 percent.
    pub font_size: usize,
    /// Gameplay/result display adds one per Perfect+; stored/uploaded score is unchanged.
    pub theoretical_score: bool,
    pub uniform_loudness: bool,
    pub loudness: f32,
    pub fixed_background: bool,
    pub background_video_crossfade: bool,
    pub background_dim: f32,
    pub gameplay_background_blur: f32,
    pub hide_upper_color: u32,
    pub hide_lower_color: u32,
    pub hide_upper_image: Option<String>,
    pub hide_lower_image: Option<String>,
    #[serde(rename = "adjust_time_new")]
    pub adjust_time: bool,
    pub aggressive: bool,
    /// Flat block ranges; skips materials, hover and music filtering, not judgement.
    pub block_area_simple: bool,
    /// Skip transparent ordinary CPU judge lines whose blend is framebuffer-identity.
    pub line_elision: bool,
    /// 字形上传使用轮换图集版本，避免写入 GPU 仍在采样的纹理。
    pub font_atlas_pool: bool,
    /// 合并的效果渲染优化：着色器变体、共享材质与空闲帧绕过 chart_target。
    pub effect_render_optimized: bool,
    pub menu_playlist: Option<String>,
    pub noise_glow: bool,
    pub noise_refraction: bool,
    /// Loading-time shader draws and exact static block geometry cache.
    pub shader_pre_render: bool,
    pub ap_fc_indicator: bool,
    pub aspect_ratio: Option<f32>,
    pub audio_buffer_size: Option<u32>,
    pub log_storage_mib: u16,
    pub chart_debug: bool,
    /// 判定线调试：把本该隐藏/淡出的判定线以淡影保留，并在线旁显示编号 / 线高 / z / 类型。
    pub chart_debug_line: bool,
    /// 音符调试：在音符旁显示线号 / 时间 / 高度 / 类型，并画出它的横向判定范围。
    pub chart_debug_note: bool,
    /// Restore integral-based official Hold length for resource pack compatibility.
    pub legacy_hold_rendering: bool,
    pub experimental_profile: bool,
    /// Android editor only: bypass the WebView GPU compositor if it shows black.
    pub rpen_software_rendering: bool,
    pub disable_effect: bool,
    pub double_click_to_pause: bool,
    pub double_hint: bool,
    pub fullscreen_mode: bool,
    pub fxaa: bool,
    /// Phira Pro：血条模式。
    pub hp_mode: bool,
    /// 血条模式下禁用正确打击回血。
    pub hp_disable_healing: bool,
    /// 血条模式的扣血倍率（越大越难）。
    pub hp_amount: f32,
    /// LIFE 流光厚度倍率。
    #[serde(rename = "lifeBarHeight")]
    pub hp_height: f32,
    /// LIFE 流光满血时的宽度设置。
    pub hp_width: f32,
    /// 兼容旧配置和回放。归一化血量的变动系数，等于 100 / 最大血量。
    pub hp_scale: f32,
    /// LIFE 的配色独立于旧矩形血条的填充色，升级后默认使用参考图的红色。
    #[serde(rename = "lifeBarColor")]
    pub hp_color: HealthBarColor,
    pub hp_failure_effect: HealthFailureEffect,
    /// Older replays retain their recorded Bad/Miss damage formula.
    #[serde(skip)]
    pub legacy_hp_damage: bool,
    /// Measured device input delay in real milliseconds. Preserve the existing config key.
    #[serde(rename = "lateLeniencyMs")]
    pub input_latency_compensation_ms: f32,
    /// 黄键保护：Drag 至少近 10ms 时拦截 early 蓝键/hold 点击，且仅一次。
    pub drag_protect: bool,
    /// 红键保护：Flick 至少近 10ms 时拦截 early 蓝键/hold 点击，可多次。
    pub flick_protect: bool,
    /// 连击数下方显示的文字；留空则回退到「COMBO / AUTOPLAY」。
    pub combo_text: String,
    /// 结算画面是否画判定时间分布图（早 ← → 晚）。
    pub ending_judge_chart: bool,
    /// 尾判：开启后 hold 与 osu!mania 一样头尾各判一次（偏移条也会显示两次）。
    pub hold_tail_judge: bool,
    /// 软件 UI 主题：强调色（十六进制 RRGGBB，例如 "2196f3"）。
    pub ui_accent: String,
    /// 软件 UI 主题：表面色（按钮与弹窗底色，十六进制 RRGGBB）。
    pub ui_surface: String,
    /// 是否显示当前帧率。
    pub show_fps: bool,
    /// 0 top center, 1 bottom center, 2 top left, 3 top right, 4 bottom left, 5 bottom right.
    pub fps_position: u8,
    /// Desktop software frame limit. 0 follows the display; UNLIMITED_FPS skips pacing.
    pub desktop_fps_limit: u16,
    /// Android / iOS requested refresh rate in Hz; UNLIMITED_FPS requests the device maximum.
    pub preferred_refresh_rate: u16,
    /// 失败后自动重试的次数上限（0 表示关闭）。
    pub auto_retry: f32,
    /// 自动重试/续练的提前量（秒）：从「失败时刻 − 提前量」处重开，0 表示从头开始。
    pub retry_lead: f32,
    /// Phira Pro：失误回溯。触发后回到 [`Self::rewind_seconds`] 之前并给一段无敌时间。
    pub rewind_enabled: bool,
    /// 回溯触发条件：0 = 血条归零，1 = Bad/Miss，2 = 任意非 Perfect。
    pub rewind_trigger: u8,
    /// 回溯秒数：回到失误前多少秒。
    pub rewind_seconds: f32,
    /// 回溯后的无敌秒数：期间 Bad/Miss 不扣血。
    pub rewind_invincible: f32,
    /// 每局回溯次数上限；0 表示不限次数。
    pub rewind_limit: u32,
    /// 失误后延迟多少秒再回溯；0 = 立刻回溯。
    pub rewind_delay: f32,
    /// 变速练习：练习模式每完成一圈就提速一档。
    pub practice_ramp: bool,
    #[serde(default)]
    pub practice: crate::practice::Options,
    #[serde(default)]
    pub practice_overrides: crate::practice::Overrides,
    #[serde(skip)]
    pub practice_active: bool,
    #[serde(skip)]
    pub practice_local_path: Option<String>,
    #[serde(skip)]
    pub pass_rate_path: Option<std::path::PathBuf>,
    pub show_pass_rate: bool,
    #[serde(skip)]
    pub practice_multiplier: f64,
    /// 变速练习的起始速度。
    pub practice_speed_start: f32,
    /// 变速练习每圈提升的速度。
    pub practice_speed_step: f32,
    pub interactive: bool,
    pub lim_bad_ms: f32,
    pub lim_good_ms: f32,
    pub lim_perfect_plus_ms: f32,
    pub lim_perfect_ms: f32,
    pub mods: Mods,
    /// Phira API 基础地址（登录、谱面列表、成绩上传等）。留空则回退到官方地址。
    /// 自建/私服时改成自己的 API 地址即可脱离官方服务。
    pub api_url: String,
    /// Phira 网页前端地址（谱面页 / 用户页 / 合集页 / 条款链接等）。留空则回退到官方地址。
    pub web_url: String,
    /// 服务器状态页地址（设置页「服务器状态」按钮）。留空则回退到官方地址。
    pub status_url: String,
    pub note_scale: f32,
    pub offline_mode: bool,
    pub offset: f32,
    pub particle: bool,
    pub player_name: String,
    pub player_rks: f32,
    pub preferred_sample_rate: Option<u32>,
    pub res_pack_path: Option<String>,
    pub sample_count: u32,
    pub show_acc: bool,
    /// 在准度下面再显示「剩余音符全 Perfect 时的最高准确率」。
    pub show_max_acc: bool,
    pub show_judgement_details: bool,
    pub show_perfect_combo: bool,
    pub show_avg_fps: bool,
    pub speed: f32,
    pub touch_debug: bool,
    /// 调试触点颜色（十六进制 RRGGBB），只作用于实时触点指示；回放触点固定为蓝色。
    pub touch_point_color: u32,
    /// 调试触点透明度（0..=1），实时触点与回放触点共用。
    pub touch_point_alpha: f32,
    /// 调试触点半径（屏幕坐标；1.0 约等于屏幕高度的一半），实时触点与回放触点共用。
    pub touch_point_size: f32,
    pub use_keyboard: bool,
    pub hotkeys: crate::hotkeys::Bindings,
    /// Phira Pro：谱面流速。只等比缩放音符的**视觉**流速，音乐与音调完全不变。
    /// `1.0` 为官方表现。会改变成绩可比性，因此计入「不可上传」项。
    pub flow_speed: f32,
    /// Opaque upper/lower cover height: 0..1 maps to 10%..90% of playfield.
    /// 由于上隐/下隐 Mod 本身就属于 UNRATED，这里不需要再单独参与成绩闸门。
    pub fade_strength: f32,
    /// Phira Pro：局内判定偏移条（屏幕上方那条早/晚指示）。默认开启。
    pub offset_indicator: bool,
    /// Display the latest measured timing offset and the running mean in the gameplay HUD.
    pub show_timing_offset: bool,
    /// Cosmetic timing feedback, independent of the selected judgement preset.
    pub show_early_late: bool,
    /// 0: below the offset indicator; 1: bottom of the playfield.
    pub early_late_position: u8,
    pub volume_bgm: f32,
    pub volume_music: f32,
    pub volume_sfx: f32,
    // for compatibility
    autoplay: Option<bool>,
}

/// 一次游玩实际使用的判定窗口（单位：秒）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JudgeWindows {
    pub perfect_plus: f64,
    pub perfect: f64,
    pub good: f64,
    pub bad: f64,
    /// 是否开启「全屏判定」（忽略横向位置）。
    pub fullscreen: bool,
    pub grading: JudgeGrading,
    pub extended: [f64; 3],
    pub extended_early: [f64; 3],
    pub extended_late: [f64; 3],
    pub early: [f64; 4],
    pub late: [f64; 4],
}

impl JudgeWindows {
    /// Negative offset = early; positive offset = late.
    pub fn for_offset(&self, offset: f64) -> Self {
        let [perfect_plus, perfect, good, bad] = if offset > 0. { self.late } else { self.early };
        Self {
            perfect_plus,
            perfect,
            good,
            bad,
            extended: if offset > 0. { self.extended_late } else { self.extended_early },
            ..*self
        }
    }
    pub fn acceptance(&self) -> f64 {
        if self.grading.detailed {
            self.extended[2]
        } else {
            self.good
        }
    }
    pub fn early_acceptance(&self) -> f64 {
        self.for_offset(-1.).acceptance()
    }
    pub fn late_acceptance(&self) -> f64 {
        self.for_offset(1.).acceptance()
    }
    pub fn refresh_maxima(&mut self) {
        self.extended = std::array::from_fn(|i| self.extended_early[i].max(self.extended_late[i]));
        [self.perfect_plus, self.perfect, self.good, self.bad] = std::array::from_fn(|i| self.early[i].max(self.late[i]));
    }
    pub fn add_frame_pad(&mut self, pad: f64) {
        for side in [&mut self.early, &mut self.late] {
            for v in &mut side[1..] {
                *v += pad;
            }
        }
        for side in [&mut self.extended_early, &mut self.extended_late] {
            for v in side {
                *v += pad;
            }
        }
        self.refresh_maxima();
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            judge_algorithm: JudgeAlgorithm::PhiraPro,
            judge_timing: JudgeTiming::default(),
            judge_grading: JudgeGrading::default(),
            phigros_rules: PhigrosRules::default(),
            font_size: 2,
            theoretical_score: false,
            uniform_loudness: false,
            loudness: 1.,
            fixed_background: false,
            background_video_crossfade: false,
            background_dim: 0.60,
            gameplay_background_blur: 0.5,
            hide_upper_color: 0,
            hide_lower_color: 0,
            hide_upper_image: None,
            hide_lower_image: None,
            adjust_time: false,
            aggressive: true,
            block_area_simple: false,
            line_elision: true,
            font_atlas_pool: true,
            effect_render_optimized: true,
            menu_playlist: None,
            noise_glow: true,
            noise_refraction: true,
            shader_pre_render: false,
            ap_fc_indicator: true,
            aspect_ratio: None,
            audio_buffer_size: None,
            log_storage_mib: DEFAULT_LOG_STORAGE_MIB,
            chart_debug: false,
            chart_debug_line: false,
            chart_debug_note: false,
            legacy_hold_rendering: false,
            experimental_profile: false,
            rpen_software_rendering: false,
            disable_effect: false,
            double_click_to_pause: true,
            double_hint: true,
            fxaa: false,
            hp_mode: false,
            hp_disable_healing: true,
            hp_amount: 1.0,
            hp_height: 1.5,
            hp_width: 0.6,
            hp_scale: 1.0,
            hp_color: HealthBarColor::default(),
            hp_failure_effect: HealthFailureEffect::default(),
            legacy_hp_damage: false,
            input_latency_compensation_ms: 0.,
            drag_protect: true,
            flick_protect: true,
            flow_speed: 1.,
            fade_strength: 0.,
            offset_indicator: true,
            show_timing_offset: false,
            show_early_late: false,
            early_late_position: 0,
            combo_text: "COMBO".to_owned(),
            ending_judge_chart: false,
            hold_tail_judge: false,
            ui_accent: "2196f3".to_owned(),
            ui_surface: "2a323c".to_owned(),
            show_fps: false,
            fps_position: 0,
            desktop_fps_limit: 0,
            preferred_refresh_rate: 120,
            auto_retry: 0.,
            retry_lead: 0.,
            rewind_enabled: false,
            rewind_trigger: 1,
            rewind_seconds: 5.,
            rewind_invincible: 3.,
            rewind_limit: 10,
            rewind_delay: 0.,
            practice_ramp: false,
            practice: Default::default(),
            practice_overrides: Default::default(),
            practice_active: false,
            practice_local_path: None,
            pass_rate_path: None,
            show_pass_rate: false,
            practice_multiplier: 1.,
            practice_speed_start: 0.7,
            practice_speed_step: 0.1,
            interactive: true,
            lim_bad_ms: (crate::judge::LIMIT_BAD * 1000.) as f32,
            lim_good_ms: (crate::judge::LIMIT_GOOD * 1000.) as f32,
            lim_perfect_plus_ms: (crate::judge::LIMIT_PERFECT_PLUS * 1000.) as f32,
            lim_perfect_ms: (crate::judge::LIMIT_PERFECT * 1000.) as f32,
            mods: Mods::default(),
            api_url: String::new(),
            web_url: String::new(),
            status_url: String::new(),
            note_scale: 1.0,
            offline_mode: false,
            fullscreen_mode: false,
            offset: 0.,
            particle: true,
            player_name: "Mivik".to_string(),
            player_rks: 15.,
            preferred_sample_rate: None,
            res_pack_path: None,
            sample_count: 1,
            show_acc: false,
            show_max_acc: false,
            show_judgement_details: false,
            show_perfect_combo: false,
            show_avg_fps: false,
            speed: 1.,
            touch_debug: false,
            touch_point_color: 0xff3b30,
            touch_point_alpha: 0.4,
            touch_point_size: 0.04,
            use_keyboard: false,
            hotkeys: Default::default(),
            volume_music: 1.,
            volume_sfx: 1.,
            volume_bgm: 1.,

            autoplay: None,
        }
    }
}

impl Config {
    pub fn log_storage_mib(&self) -> u16 {
        if LOG_STORAGE_LIMITS_MIB.contains(&self.log_storage_mib) {
            self.log_storage_mib
        } else {
            DEFAULT_LOG_STORAGE_MIB
        }
    }

    pub const MIN_HP_CAPACITY: u32 = 1;
    pub const MAX_HP_CAPACITY: u32 = 999;
    pub(crate) const DEFAULT_HP_CAPACITY: u32 = 100;
    pub const MIN_HP_DAMAGE: f32 = 1.;
    pub const MAX_HP_DAMAGE: f32 = 10.;

    /// Bad and Miss use the multiplier as a direct count of LIFE points.
    pub fn hp_damage(&self) -> f32 {
        if self.hp_amount.is_finite() {
            ((self.hp_amount * 10.).round() / 10.).clamp(Self::MIN_HP_DAMAGE, Self::MAX_HP_DAMAGE)
        } else {
            Self::MIN_HP_DAMAGE
        }
    }

    pub fn hp_capacity_for_scale(scale: f32) -> u32 {
        let scale = Self::valid_hp_scale(scale);
        (Self::DEFAULT_HP_CAPACITY as f32 / scale).round() as u32
    }

    pub fn hp_capacity(&self) -> u32 {
        Self::hp_capacity_for_scale(self.hp_scale)
    }

    pub fn set_hp_capacity(&mut self, health: u32) {
        self.hp_scale = Self::DEFAULT_HP_CAPACITY as f32 / health.clamp(Self::MIN_HP_CAPACITY, Self::MAX_HP_CAPACITY) as f32;
    }

    fn valid_hp_scale(scale: f32) -> f32 {
        if scale.is_finite() {
            let base = Self::DEFAULT_HP_CAPACITY as f32;
            scale.clamp(base / Self::MAX_HP_CAPACITY as f32, base / Self::MIN_HP_CAPACITY as f32)
        } else {
            1.
        }
    }

    pub const MIN_REWIND_SECONDS: f32 = 1.;
    pub const MAX_REWIND_SECONDS: f32 = 15.;
    pub const MAX_REWIND_INVINCIBLE: f32 = 10.;
    pub const MAX_REWIND_LIMIT: u32 = 20;
    pub const MAX_REWIND_DELAY: f32 = 5.;

    /// 回溯秒数（夹到可用范围；手改配置也不会把时钟退到负数以外的地方）。
    pub fn rewind_window(&self) -> f64 {
        if self.rewind_seconds.is_finite() {
            self.rewind_seconds.clamp(Self::MIN_REWIND_SECONDS, Self::MAX_REWIND_SECONDS) as f64
        } else {
            Self::MIN_REWIND_SECONDS as f64
        }
    }

    /// 回溯后的无敌秒数。
    pub fn rewind_shield(&self) -> f64 {
        if self.rewind_invincible.is_finite() {
            self.rewind_invincible.clamp(0., Self::MAX_REWIND_INVINCIBLE) as f64
        } else {
            0.
        }
    }

    /// 失误后延迟多少秒再回溯（0 = 立刻）。
    pub fn rewind_delay_time(&self) -> f64 {
        if self.rewind_delay.is_finite() {
            self.rewind_delay.clamp(0., Self::MAX_REWIND_DELAY) as f64
        } else {
            0.
        }
    }

    /// 回溯档位（0 血条归零 / 1 Bad・Miss / 2 任意非 Perfect）。
    pub fn rewind_mode(&self) -> u8 {
        self.rewind_trigger.min(2)
    }

    /// Global judgement switches and per-chart mods are independent sources.
    /// OR applies strictness once, including when both sources enable it.
    pub fn chart_mods(&self, chart: Mods) -> Mods {
        chart | (self.mods & (Mods::STRICT_JUDGE | Mods::FULLSCREEN_JUDGE | Mods::NO_COMBO_SCORE))
    }
    pub(crate) fn clear_legacy_autoplay(&mut self) {
        self.autoplay = None;
    }
    pub fn font_scale(&self) -> f32 {
        [0.8, 0.9, 1., 1.1, 1.2][self.font_size.min(4)]
    }

    /// One gain for menu, preview and gameplay. Does not alter SFX volume.
    pub fn music_volume(&self, fallback: f32) -> f32 {
        if self.uniform_loudness {
            self.loudness.clamp(0., 1.)
        } else {
            fallback
        }
    }

    pub fn music_amplifier(&self, clip: &sasa::AudioClip, fallback: f32) -> f32 {
        self.music_volume(fallback)
            * if self.uniform_loudness {
                crate::audio::music_normalization_gain(clip)
            } else {
                1.
            }
    }
    /// 强制各档窗口单调不减（perfect+ ≤ perfect ≤ good ≤ bad）。滑块越界或
    /// `data.json` 被手改成倒挂后，都会回到合法状态。
    pub fn clamp_judge_windows(&mut self) {
        let mut base = self.clone();
        base.mods.remove(Mods::STRICT_JUDGE);
        base.judge_timing = JudgeTiming::default();
        let windows = base.judge_windows();
        let scale = 1000.;
        self.lim_perfect_plus_ms = (windows.perfect_plus * scale) as f32;
        self.lim_perfect_ms = (windows.perfect * scale) as f32;
        self.lim_good_ms = (windows.good * scale) as f32;
        self.lim_bad_ms = (windows.bad * scale) as f32;
        self.judge_timing
            .normalize([self.lim_perfect_plus_ms, self.lim_perfect_ms, self.lim_good_ms, self.lim_bad_ms]);
        self.judge_grading.normalize(
            self.judge_timing
                .sides([self.lim_perfect_plus_ms, self.lim_perfect_ms, self.lim_good_ms, self.lim_bad_ms]),
        );
        if !self.judge_grading.perfect_plus {
            self.theoretical_score = false;
        }
    }

    /// 各档窗口的填写范围（毫秒），顺序为 perfect+ / perfect / good / bad。
    pub const JUDGE_WINDOW_RANGES: [(f32, f32); 4] = [(1., 80.), (1., 120.), (1., 250.), (1., 400.)];

    /// 按序号（0=perfect+, 1=perfect, 2=good, 3=bad）改写某一档判定窗口。
    ///
    /// 会保证 `perfect+ < perfect < good < bad` 严格递增：改动沿链条把不合规的
    /// 相邻档自动推到 `相邻值 ± 1ms`（往后加、往前减），最后再夹回各自的范围。
    pub fn set_judge_window(&mut self, idx: usize, value: f32) {
        let mut v = [self.lim_perfect_plus_ms, self.lim_perfect_ms, self.lim_good_ms, self.lim_bad_ms];
        let ranges = Self::JUDGE_WINDOW_RANGES;
        let idx = idx.min(3);
        v[idx] = if value.is_finite() { value } else { ranges[idx].0 };
        v[idx] = v[idx].clamp(ranges[idx].0, ranges[idx].1);
        // 后面的档必须依次更大
        for j in (idx + 1)..4 {
            v[j] = v[j].max(v[j - 1] + 1.);
        }
        // 前面的档必须依次更小
        for j in (0..idx).rev() {
            v[j] = v[j].min(v[j + 1] - 1.);
        }
        for j in 0..4 {
            v[j] = v[j].clamp(ranges[j].0, ranges[j].1);
        }
        // 夹取可能把两档重新拉平，最后再拉开一次
        for j in 1..4 {
            if v[j] <= v[j - 1] {
                v[j] = v[j - 1] + 1.;
            }
        }
        self.lim_perfect_plus_ms = v[0];
        self.lim_perfect_ms = v[1];
        self.lim_good_ms = v[2];
        self.lim_bad_ms = v[3];
    }

    /// Maximum device input delay in milliseconds.
    pub const INPUT_LATENCY_COMPENSATION_MAX: f32 = 200.;

    /// Input delay in real seconds, clamped to the supported range.
    #[inline]
    pub fn input_latency_compensation(&self) -> f64 {
        if !self.input_latency_compensation_ms.is_finite() {
            return 0.;
        }
        (self.input_latency_compensation_ms.clamp(0., Self::INPUT_LATENCY_COMPENSATION_MAX) as f64) / 1000.
    }

    /// Convert real input delay to chart time for matching timestamped and frame-based input.
    pub(crate) fn input_latency_chart_seconds(&self) -> f64 {
        self.input_latency_compensation() * self.speed as f64
    }

    /// 把配置里的毫秒窗口折算成判定用的秒数；开启 `Mods::STRICT_JUDGE` 时 PERFECT 及以下窗口减半，Perfect+ 保持用户配置。
    ///
    /// 这里会再夹一次单调性，因此即使配置倒挂也不会影响实际判定。
    pub fn judge_windows(&self) -> JudgeWindows {
        let valid = |v: f32, default: f64, range: (f32, f32)| {
            if v.is_finite() {
                v.clamp(range.0, range.1)
            } else {
                (default * 1000.) as f32
            }
        };
        let perfect_plus = valid(self.lim_perfect_plus_ms, crate::judge::LIMIT_PERFECT_PLUS, Self::JUDGE_WINDOW_RANGES[0]);
        let perfect = valid(self.lim_perfect_ms, crate::judge::LIMIT_PERFECT, Self::JUDGE_WINDOW_RANGES[1]).max(perfect_plus);
        let good = valid(self.lim_good_ms, crate::judge::LIMIT_GOOD, Self::JUDGE_WINDOW_RANGES[2]).max(perfect);
        let bad = valid(self.lim_bad_ms, crate::judge::LIMIT_BAD, Self::JUDGE_WINDOW_RANGES[3]).max(good);
        let scale = if self.mods.contains(Mods::STRICT_JUDGE) { 0.5 } else { 1. };
        let secs = |ms: f32| ms as f64 / 1000. * scale;
        let mut windows = JudgeWindows {
            perfect_plus: perfect_plus as f64 / 1000.,
            perfect: secs(perfect),
            good: secs(good),
            bad: secs(bad),
            fullscreen: self.mods.contains(Mods::FULLSCREEN_JUDGE),
            grading: self.judge_grading,
            extended: [0.; 3],
            extended_early: self.judge_grading.early_ms.map(secs),
            extended_late: self.judge_grading.late_ms.map(secs),
            early: self.judge_timing.sides([perfect_plus, perfect, good, bad])[0].map(secs),
            late: self.judge_timing.sides([perfect_plus, perfect, good, bad])[1].map(secs),
        };
        let sides = self.judge_timing.sides([perfect_plus, perfect, good, bad]);
        windows.early[0] = sides[0][0] as f64 / 1000.;
        windows.late[0] = sides[1][0] as f64 / 1000.;
        if self.judge_algorithm == JudgeAlgorithm::Phigros && self.mods.contains(Mods::STRICT_JUDGE) {
            let mut rules = self.phigros_rules.clone();
            rules.sanitize();
            let [early, late] = rules.strict_sides();
            windows.early = [windows.early[0], early[0] / 1000., early[1] / 1000., early[2] / 1000.];
            windows.late = [windows.late[0], late[0] / 1000., late[1] / 1000., late[2] / 1000.];
        }
        for side in [&mut windows.early, &mut windows.late] {
            // Perfect+ keeps its configured interval under STRICT. Raise lower
            // grades if necessary to keep the effective windows ordered.
            for i in (if self.judge_grading.perfect_plus { 1 } else { 2 })..4 {
                side[i] = side[i].max(side[i - 1]);
            }
        }
        for (ext, base) in [(&mut windows.extended_early, windows.early), (&mut windows.extended_late, windows.late)] {
            for (i, fallback) in [0.070, 0.130, 0.160].into_iter().enumerate() {
                if !ext[i].is_finite() {
                    ext[i] = fallback * scale;
                }
            }
            ext[0] = ext[0].clamp(base[1], base[2]);
            ext[1] = ext[1].clamp(base[2], base[3]);
            ext[2] = ext[2].clamp(ext[1], base[3]);
        }
        if self.practice_active {
            let multiplier = if self.practice_multiplier.is_finite() {
                self.practice_multiplier.clamp(0.1, 10.)
            } else {
                1.
            };
            for side in [&mut windows.early, &mut windows.late] {
                for value in side {
                    *value *= multiplier;
                }
            }
            for side in [&mut windows.extended_early, &mut windows.extended_late] {
                for value in side {
                    *value *= multiplier;
                }
            }
        }
        windows.refresh_maxima();
        windows
    }

    /// 列出当前配置里「会改变判定 / 玩法、且不是官方默认值」的项。
    ///
    /// 返回空表示本局的判定和玩法设置符合成绩上传规则。返回的是稳定的英文标识，用于日志与提示。
    ///
    /// 这些项之所以被算进来，是因为它们会让成绩与官方默认模式**不可比**
    /// （要么放宽了判定，要么改变了判定归属 / 生存条件）：
    /// - `offline_mode` / `use_keyboard` / 降速（上游 `rated` 口径）
    /// - 谱面 mod 或全局 mod 里带 `UNRATED`（自动游玩、全屏判定、无失败、去连击分……）
    ///   或 `STRICT_JUDGE`（判定窗口减半，成绩同样不可比）
    /// - 判定窗口 `lim_*_ms` 不是官方默认值
    /// - 自定义输入延迟补偿
    /// - Hold 尾判
    /// - 失误回溯（等于把失败回滚，与无失败 mod 同性质）
    /// 黄/红键保护、血条模式（含回血设置）、流速与判定颜色允许计入成绩。
    pub fn non_official_items(&self, run_mods: Mods) -> Vec<&'static str> {
        let mods = self.mods | run_mods;
        let mut items = Vec::new();
        if self.judge_grading.detailed || self.judge_grading.mania {
            items.push("judge_grading");
        }
        if self.judge_algorithm != JudgeAlgorithm::PhiraPro {
            items.push("judge_algorithm");
        }
        if self.judge_timing != JudgeTiming::default() {
            items.push("judge_timing");
        }
        if self.offline_mode {
            items.push("offline_mode");
        }
        if self.use_keyboard {
            items.push("use_keyboard");
        }
        if self.speed < 1. - 1e-3 {
            items.push("speed");
        }
        if mods.intersects(Mods::UNRATED) {
            items.push("mods");
        }
        if mods.contains(Mods::STRICT_JUDGE) {
            items.push("strict_judge");
        }
        for (name, value, default) in [
            ("lim_perfect_plus", self.lim_perfect_plus_ms, crate::judge::LIMIT_PERFECT_PLUS),
            ("lim_perfect", self.lim_perfect_ms, crate::judge::LIMIT_PERFECT),
            ("lim_good", self.lim_good_ms, crate::judge::LIMIT_GOOD),
            ("lim_bad", self.lim_bad_ms, crate::judge::LIMIT_BAD),
        ] {
            if (value - (default * 1000.) as f32).abs() >= 0.5 {
                items.push(name);
            }
        }
        if self.input_latency_compensation_ms > 0.5 {
            items.push("late_leniency");
        }
        if self.hold_tail_judge {
            items.push("hold_tail_judge");
        }
        if self.rewind_enabled {
            items.push("rewind");
        }
        items
    }

    /// 本局是否完全按官方默认的判定 / 玩法进行。
    ///
    /// 「官方游玩模式」用它来判断本局是否与官方口径一致。
    pub fn is_official_play(&self, run_mods: Mods) -> bool {
        self.non_official_items(run_mods).is_empty()
    }

    /// 把 [`Config::non_official_items`] 列出的项强制还原成官方默认值
    ///
    /// 只改动真正偏离默认的项，因此玩家合法的设置（例如提速到 1.5x）不会被误伤。
    /// 返回被改动过的项（空表示本来就一致）。
    pub fn force_official_play(&mut self, run_mods: &mut Mods) -> Vec<&'static str> {
        let changed = self.non_official_items(*run_mods);
        for item in &changed {
            match *item {
                "judge_algorithm" => self.judge_algorithm = JudgeAlgorithm::PhiraPro,
                "offline_mode" => self.offline_mode = false,
                "use_keyboard" => self.use_keyboard = false,
                "speed" => self.speed = 1.,
                "flow_speed" => self.flow_speed = 1.,
                "mods" => {
                    self.mods.remove(Mods::UNRATED);
                    run_mods.remove(Mods::UNRATED);
                }
                "strict_judge" => {
                    self.mods.remove(Mods::STRICT_JUDGE);
                    run_mods.remove(Mods::STRICT_JUDGE);
                }
                "judge_timing" => self.judge_timing = JudgeTiming::default(),
                "judge_grading" => self.judge_grading = JudgeGrading::default(),
                "lim_perfect_plus" => self.lim_perfect_plus_ms = (crate::judge::LIMIT_PERFECT_PLUS * 1000.) as f32,
                "lim_perfect" => self.lim_perfect_ms = (crate::judge::LIMIT_PERFECT * 1000.) as f32,
                "lim_good" => self.lim_good_ms = (crate::judge::LIMIT_GOOD * 1000.) as f32,
                "lim_bad" => self.lim_bad_ms = (crate::judge::LIMIT_BAD * 1000.) as f32,
                "late_leniency" => self.input_latency_compensation_ms = 0.,
                "drag_protect" => self.drag_protect = false,
                "flick_protect" => self.flick_protect = false,
                "hold_tail_judge" => self.hold_tail_judge = false,
                "rewind" => self.rewind_enabled = false,
                "hp_amount" => self.hp_amount = 1.,
                "hp_scale" => self.hp_scale = 1.,
                _ => {}
            }
        }
        changed
    }

    /// Phira Pro Flash（轻量版）：本构建不提供改判 / 降难度功能，加载配置时把相关项
    /// 一律夹回官方默认，防止手改 `data.json` 绕过界面。
    #[cfg(flash)]
    pub fn apply_flash_limits(&mut self) {
        self.judge_algorithm = JudgeAlgorithm::PhiraPro;
        self.offline_mode = false;
        self.use_keyboard = false;
        self.speed = if self.speed.is_finite() { self.speed.max(1.) } else { 1. };
        self.judge_timing = JudgeTiming::default();
        self.judge_grading = JudgeGrading::default();
        self.lim_perfect_plus_ms = (crate::judge::LIMIT_PERFECT_PLUS * 1000.) as f32;
        self.lim_perfect_ms = (crate::judge::LIMIT_PERFECT * 1000.) as f32;
        self.lim_good_ms = (crate::judge::LIMIT_GOOD * 1000.) as f32;
        self.lim_bad_ms = (crate::judge::LIMIT_BAD * 1000.) as f32;
        self.input_latency_compensation_ms = 0.;
        self.drag_protect = false;
        self.flick_protect = false;
        self.hold_tail_judge = false;
        self.practice_ramp = false;
        self.mods
            .remove(Mods::FULLSCREEN_JUDGE | Mods::NO_FAIL | Mods::NO_COMBO_SCORE | Mods::STRICT_JUDGE | Mods::MILTHM);
    }

    /// Phira Pro Flash：开启「自动游玩」时调用。
    ///
    /// 自动游玩是官方 Phira 自带的 Mod，因此保留；但它会让成绩不可上传
    /// （`AUTOPLAY` 在 `UNRATED` 里，`is_official_play` 会判定为 false）。
    /// 这里把**所有会影响成绩可比性的设置项**恢复成官方默认。`mods` 本身不动。
    #[cfg(flash)]
    pub fn sanitize_on_autoplay(&mut self) {
        self.judge_grading = JudgeGrading::default();
        self.judge_algorithm = JudgeAlgorithm::PhiraPro;
        self.offline_mode = false;
        self.use_keyboard = false;
        self.speed = 1.;
        self.flow_speed = 1.;
        self.judge_timing = JudgeTiming::default();
        self.lim_perfect_plus_ms = (crate::judge::LIMIT_PERFECT_PLUS * 1000.) as f32;
        self.lim_perfect_ms = (crate::judge::LIMIT_PERFECT * 1000.) as f32;
        self.lim_good_ms = (crate::judge::LIMIT_GOOD * 1000.) as f32;
        self.lim_bad_ms = (crate::judge::LIMIT_BAD * 1000.) as f32;
        self.input_latency_compensation_ms = 0.;
        self.drag_protect = false;
        self.flick_protect = false;
        self.hold_tail_judge = false;
        self.hp_amount = 1.;
        self.hp_scale = 1.;
    }

    /// 把当前主题色写入 `prpr::ui` 的全局量，供 `Ui::accent` / `Ui::background` 读取。
    /// 数值非法（或为空）时回落到默认色，绝不 panic。
    pub fn apply_ui_colors(&self) {
        crate::ui::FONT_DISPLAY_SCALE.store(self.font_scale().to_bits(), std::sync::atomic::Ordering::Relaxed);
        /// 解析 "rrggbb"（允许 `#` 前缀），非法值回落到 `def`。
        fn parse_hex(s: &str, def: u32) -> u32 {
            let s = s.trim().trim_start_matches('#');
            if s.len() != 6 {
                return def;
            }
            u32::from_str_radix(s, 16).unwrap_or(def)
        }
        crate::ui::UI_ACCENT.store(parse_hex(&self.ui_accent, 0x2196f3), std::sync::atomic::Ordering::Relaxed);
        crate::ui::UI_SURFACE.store(parse_hex(&self.ui_surface, 0x2a323c), std::sync::atomic::Ordering::Relaxed);
    }

    /// MSAA and FXAA are alternative anti-aliasing modes; configs written by
    /// older builds may still have both enabled.
    pub fn normalize_antialiasing(&mut self) {
        if self.sample_count != 1 {
            self.fxaa = false;
        }
    }

    pub fn init(&mut self) {
        self.gameplay_background_blur = if self.gameplay_background_blur.is_finite() {
            self.gameplay_background_blur.clamp(0., 1.)
        } else {
            0.5
        };
        if !self.judge_grading.perfect_plus {
            self.theoretical_score = false;
        }
        self.phigros_rules.sanitize();
        self.normalize_antialiasing();
        crate::ui::FONT_DISPLAY_SCALE.store(self.font_scale().to_bits(), std::sync::atomic::Ordering::Relaxed);
        if let Some(flag) = self.autoplay {
            self.mods.set(Mods::AUTOPLAY, flag);
        }
        // 兼容旧配置：血条的三项数值换过量纲（厚度曾是绝对值），这里夹回滑块区间。
        self.hp_amount = self.hp_damage();
        self.hp_width = self.hp_width.clamp(0.1, 1.0);
        self.hp_height = self.hp_height.clamp(0.5, 3.0);
        self.hp_scale = Self::valid_hp_scale(self.hp_scale);
        // Clamp invalid or out-of-range input delay from old settings files.
        self.input_latency_compensation_ms = if self.input_latency_compensation_ms.is_finite() {
            self.input_latency_compensation_ms.clamp(0., Self::INPUT_LATENCY_COMPENSATION_MAX)
        } else {
            0.
        };
        self.apply_ui_colors();
        crate::ui::SHOW_FPS.store(self.show_fps, std::sync::atomic::Ordering::Relaxed);
        crate::ui::FPS_POSITION.store(self.fps_position.min(5) as u32, std::sync::atomic::Ordering::Relaxed);
        #[cfg(target_env = "ohos")]
        {
            // Due to the fucking poor performance of the Maloon GPU, the sample count must be set to 1.
            self.sample_count = 1;
        }
        // Phira Pro Flash（轻量版）：不提供改判 / 降难度功能，这里把残留配置夹回官方默认。
        #[cfg(flash)]
        self.apply_flash_limits();
    }

    #[inline]
    pub fn has_mod(&self, m: Mods) -> bool {
        self.mods.contains(m)
    }

    #[inline]
    pub fn autoplay(&self) -> bool {
        self.has_mod(Mods::AUTOPLAY)
    }

    #[inline]
    pub fn flip_x(&self) -> bool {
        self.has_mod(Mods::FLIP_X)
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Mods, UNLIMITED_FPS};

    #[test]
    fn hp_capacity_bounds_survive_config_reload() {
        let mut config = Config::default();
        assert_eq!(config.hp_capacity(), 100);
        for (requested, expected) in [(0, 1), (1, 1), (999, 999), (1000, 999)] {
            config.set_hp_capacity(requested);
            let saved = serde_json::to_string(&config).unwrap();
            let restored: Config = serde_json::from_str(&saved).unwrap();
            assert_eq!(restored.hp_capacity(), expected);
        }
    }

    #[test]
    fn line_elision_defaults_on() {
        assert!(Config::default().line_elision);
    }

    #[test]
    fn font_atlas_pool_defaults_on() {
        assert!(Config::default().font_atlas_pool);
    }

    #[test]
    fn effect_render_optimized_defaults_on() {
        assert!(Config::default().effect_render_optimized);
    }

    #[test]
    fn note_behavior_mod_is_exclusive_unrated_and_separate_from_practice() {
        use crate::practice::NoteBehavior::*;
        let mut mods = Mods::FLIP_X;
        let mut c = Config::default();
        c.practice.behavior = Flick;
        for expected in [Tap, Drag, Flick, Original] {
            mods.cycle_note_behavior();
            assert_eq!(mods.note_behavior(), expected);
            assert!(mods.contains(Mods::FLIP_X));
            assert_eq!((mods & Mods::NOTE_BEHAVIOR).bits().count_ones(), if expected == Original { 0 } else { 1 });
            assert_eq!(c.is_official_play(mods), expected == Original);
            assert_eq!(c.practice.behavior, Flick);
        }
        c.show_judgement_details = true;
        c.show_perfect_combo = true;
        assert!(c.is_official_play(Mods::empty()), "HUD options must not invalidate scores");
        let restored: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(restored.show_judgement_details && restored.show_perfect_combo);
    }
    #[test]
    fn global_and_chart_strict_are_independent_and_never_compound() {
        for algorithm in [super::JudgeAlgorithm::PhiraPro, super::JudgeAlgorithm::Phigros] {
            for global in [false, true] {
                for chart in [false, true] {
                    let mut saved = Config::default();
                    saved.judge_algorithm = algorithm;
                    saved.mods.set(Mods::STRICT_JUDGE, global);
                    let mut local = Mods::FLIP_X;
                    local.set(Mods::STRICT_JUDGE, chart);
                    let mut run = saved.clone();
                    run.mods = saved.chart_mods(local);
                    let mut expected = Config::default();
                    expected.judge_algorithm = algorithm;
                    expected.mods.set(Mods::STRICT_JUDGE, global || chart);
                    assert_eq!(run.judge_windows().early, expected.judge_windows().early);
                    assert_eq!(run.judge_windows().late, expected.judge_windows().late);
                    assert_eq!(saved.mods.contains(Mods::STRICT_JUDGE), global);
                    assert_eq!(local.contains(Mods::STRICT_JUDGE), chart);
                    assert!(run.mods.contains(Mods::FLIP_X));
                    assert_eq!(run.judge_windows().perfect_plus, 0.016);
                }
            }
        }
    }

    /// 默认配置必须与接入配置前的硬编码窗口完全一致（±80/160/220 ms），否则就是行为变更。
    #[test]
    fn judge_windows_default_unchanged() {
        let conf = Config::default();
        assert_eq!(conf.lim_perfect_ms, 80.0);
        assert_eq!(conf.lim_good_ms, 160.0);
        assert_eq!(conf.lim_bad_ms, 220.0);
        assert_eq!(conf.lim_perfect_plus_ms, 16.0);
        let w = conf.judge_windows();
        assert!((w.perfect_plus - 0.016).abs() < 1e-12);
        assert!((w.perfect - 0.08).abs() < 1e-12);
        assert!((w.good - 0.16).abs() < 1e-12);
        assert!((w.bad - 0.22).abs() < 1e-12);
    }

    #[test]
    fn preferred_refresh_rate_persists_and_defaults_for_legacy_config() {
        let mut conf = Config::default();
        assert_eq!(conf.preferred_refresh_rate, 120);
        conf.preferred_refresh_rate = 240;

        let mut saved = serde_json::to_value(conf).unwrap();
        assert_eq!(saved["preferredRefreshRate"], 240);
        saved.as_object_mut().unwrap().remove("preferredRefreshRate");
        let restored: Config = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.preferred_refresh_rate, 120);
    }

    #[test]
    fn timing_feedback_is_cosmetic_and_survives_reload() {
        let mut config: Config = serde_json::from_str("{}").unwrap();
        assert!(!config.show_early_late);
        assert!(!config.show_timing_offset);
        assert!(config.offset_indicator);
        assert_eq!(config.early_late_position, 0);
        let before = config.non_official_items(Mods::empty());
        config.show_early_late = true;
        config.show_timing_offset = true;
        config.offset_indicator = false;
        config.early_late_position = 1;
        let restored: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert!(restored.show_early_late);
        assert!(restored.show_timing_offset);
        assert!(!restored.offset_indicator);
        assert_eq!(restored.early_late_position, 1);
        assert_eq!(before, restored.non_official_items(Mods::empty()));
    }

    #[test]
    fn hold_rendering_switch_persists_without_changing_judgement_or_rating() {
        let mut config: Config = serde_json::from_str("{}").unwrap();
        assert!(!config.legacy_hold_rendering);
        let eligibility = config.non_official_items(Mods::empty());
        let windows = config.judge_windows();
        config.legacy_hold_rendering = true;
        let saved = serde_json::to_value(&config).unwrap();
        assert_eq!(saved["legacyHoldRendering"], true);
        let restored: Config = serde_json::from_value(saved).unwrap();
        assert!(restored.legacy_hold_rendering);
        assert_eq!(eligibility, restored.non_official_items(Mods::empty()));
        assert_eq!(windows, restored.judge_windows());
    }

    #[test]
    fn desktop_limit_defaults_to_monitor_and_persists_independently_of_mobile_rate() {
        let mut conf: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(conf.desktop_fps_limit, 0);
        conf.desktop_fps_limit = 240;
        let saved = serde_json::to_string(&conf).unwrap();
        let restored: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.desktop_fps_limit, 240);
        assert_eq!(restored.preferred_refresh_rate, 120);
    }

    #[test]
    fn antialiasing_modes_are_exclusive_on_init() {
        let mut config = Config::default();
        config.sample_count = 4;
        config.fxaa = true;
        config.init();
        assert_eq!(config.sample_count, 4);
        assert!(!config.fxaa);

        config.sample_count = 1;
        config.fxaa = true;
        config.init();
        assert!(config.fxaa);

        config.sample_count = 2;
        config.fxaa = true;
        config.normalize_antialiasing();
        assert!(!config.fxaa);
    }

    #[test]
    fn unlimited_frame_settings_survive_save_and_reload() {
        let mut conf = Config::default();
        conf.desktop_fps_limit = UNLIMITED_FPS;
        conf.preferred_refresh_rate = UNLIMITED_FPS;
        let saved = serde_json::to_string(&conf).unwrap();
        let restored: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.desktop_fps_limit, UNLIMITED_FPS);
        assert_eq!(restored.preferred_refresh_rate, UNLIMITED_FPS);
    }

    /// 严格判定 Mod 在各档基础上整体减半。
    #[test]
    fn judge_windows_strict_halves() {
        let mut conf = Config::default();
        conf.mods.insert(Mods::STRICT_JUDGE);
        let w = conf.judge_windows();
        assert!((w.perfect_plus - 0.016).abs() < 1e-12);
        assert!((w.perfect - 0.04).abs() < 1e-12);
        assert!((w.good - 0.08).abs() < 1e-12);
        assert!((w.bad - 0.11).abs() < 1e-12);
    }

    #[test]
    fn strict_preserves_asymmetric_custom_perfect_plus_in_both_engines() {
        for algorithm in [super::JudgeAlgorithm::PhiraPro, super::JudgeAlgorithm::Phigros] {
            let mut c = Config::default();
            c.judge_algorithm = algorithm;
            c.mods = Mods::STRICT_JUDGE;
            c.judge_timing.set([16., 80., 160., 220.], 0, false, 20.);
            c.judge_timing.set([16., 80., 160., 220.], 0, true, 25.);
            let w = c.judge_windows();
            assert_eq!(w.early[0], 0.020);
            assert_eq!(w.late[0], 0.025);
            assert!(w.early[1] >= w.early[0] && w.late[1] >= w.late[0]);
        }
    }

    #[test]
    fn protection_health_flow_and_colors_are_score_eligible() {
        let mut c = Config::default();
        c.drag_protect = true;
        c.flick_protect = true;
        c.hp_mode = true;
        c.hp_amount = 2.;
        c.hp_scale = 0.5;
        c.flow_speed = 1.23;
        c.judge_grading.colors[0] = Some(0x12ab34);
        for disable_healing in [true, false] {
            c.hp_disable_healing = disable_healing;
            assert!(c.is_official_play(Mods::empty()));
            assert!(c.force_official_play(&mut Mods::empty()).is_empty());
            assert_eq!(c.hp_disable_healing, disable_healing);
            assert!(!c.is_official_play(Mods::NO_FAIL));
        }
        assert!(c.drag_protect && c.flick_protect && c.hp_mode);
    }

    /// 自定义毫秒窗口按比例生效。
    #[test]
    fn judge_windows_custom() {
        let mut conf = Config::default();
        conf.lim_perfect_ms = 40.0;
        conf.lim_good_ms = 100.0;
        conf.lim_bad_ms = 150.0;
        let w = conf.judge_windows();
        assert!((w.perfect - 0.04).abs() < 1e-12);
        assert!((w.good - 0.1).abs() < 1e-12);
        assert!((w.bad - 0.15).abs() < 1e-12);
    }

    /// 倒挂的配置即使没经过 `clamp_judge_windows` 也不会产出倒挂的窗口；
    /// 夹过之后配置本身也变合法。
    #[test]
    fn ui_colors_parse_and_fallback() {
        let mut config = Config::default();
        config.ui_accent = "#ff8800".to_owned();
        config.ui_surface = "not-a-color".to_owned();
        config.apply_ui_colors();
        assert_eq!(crate::ui::UI_ACCENT.load(std::sync::atomic::Ordering::Relaxed), 0xff8800);
        assert_eq!(crate::ui::UI_SURFACE.load(std::sync::atomic::Ordering::Relaxed), 0x2a323c);
    }

    #[test]
    fn judge_windows_clamped_monotonic() {
        let mut conf = Config::default();
        conf.lim_perfect_ms = 200.0;
        conf.lim_good_ms = 100.0;
        conf.lim_bad_ms = 50.0;
        let w = conf.judge_windows();
        assert!(w.perfect_plus <= w.perfect && w.perfect <= w.good && w.good <= w.bad);
        assert!((w.bad - 0.12).abs() < 1e-12);

        conf.clamp_judge_windows();
        assert_eq!(conf.lim_perfect_ms, 120.0);
        assert_eq!(conf.lim_good_ms, 120.0);
        assert_eq!(conf.lim_bad_ms, 120.0);
    }

    /// 全屏判定由 Mod 控制。
    #[test]
    fn judge_windows_fullscreen_flag() {
        let mut conf = Config::default();
        assert!(!conf.judge_windows().fullscreen);
        conf.mods.insert(Mods::FULLSCREEN_JUDGE);
        assert!(conf.judge_windows().fullscreen);
    }

    /// 改某一档时其它档会被连带调整，保证 perfect+ < perfect < good < bad 严格递增。
    #[test]
    fn judge_window_strict_order_on_edit() {
        let mut conf = Config::default();

        // 把 perfect 顶到上限：后面的档被连带顶上去。
        conf.set_judge_window(1, 200.);
        assert_eq!(conf.lim_perfect_ms, 120.);
        assert!(conf.lim_perfect_plus_ms < conf.lim_perfect_ms);
        assert!(conf.lim_perfect_ms < conf.lim_good_ms);
        assert!(conf.lim_good_ms < conf.lim_bad_ms);

        // 把 good 压到很小：前面的档被连带压下来。
        conf.set_judge_window(2, 3.);
        assert!(conf.lim_perfect_plus_ms < conf.lim_perfect_ms);
        assert!(conf.lim_perfect_ms < conf.lim_good_ms);
        assert!(conf.lim_good_ms < conf.lim_bad_ms);

        // 越界值会被夹回范围，且仍然严格递增。
        conf.set_judge_window(0, 999.);
        assert_eq!(conf.lim_perfect_plus_ms, 80.);
        assert!(conf.lim_perfect_plus_ms < conf.lim_perfect_ms);
        conf.set_judge_window(3, -5.);
        assert!(conf.lim_good_ms < conf.lim_bad_ms);
    }

    /// 公平性闸门：任何改动判定 / 玩法的项都必须被识别出来，且能被还原。
    #[test]
    fn official_play_gate() {
        let mut conf = Config::default();
        assert!(conf.is_official_play(Mods::empty()));
        assert!(conf.non_official_items(Mods::empty()).is_empty());

        // 加速是官方允许的（上游 rated 口径是 speed >= 1.0）。
        conf.speed = 1.5;
        assert!(conf.is_official_play(Mods::empty()));

        // 判定窗口被改动。
        conf.lim_perfect_ms += 20.;
        assert_eq!(conf.non_official_items(Mods::empty()), vec!["lim_perfect"]);
        assert_eq!(conf.force_official_play(&mut Mods::empty()), vec!["lim_perfect"]);
        assert!(conf.is_official_play(Mods::empty()));

        // 保护、HP 参数与流速仍计入成绩。输入延迟补偿和尾判受上传规则限制。
        conf.input_latency_compensation_ms = 70.;
        conf.drag_protect = true;
        conf.hold_tail_judge = true;
        assert_eq!(conf.non_official_items(Mods::empty()).len(), 2);
        conf.force_official_play(&mut Mods::empty());
        assert!(conf.is_official_play(Mods::empty()));

        // 降速 + 键盘 + 自动游玩 / 严格判定。
        conf.speed = 0.8;
        conf.use_keyboard = true;
        let mut mods = Mods::AUTOPLAY | Mods::STRICT_JUDGE;
        let items = conf.non_official_items(mods);
        for expect in ["speed", "use_keyboard", "mods", "strict_judge"] {
            assert!(items.contains(&expect), "missing {expect} in {items:?}");
        }
        let changed = conf.force_official_play(&mut mods);
        assert_eq!(changed.len(), items.len());
        assert!(conf.is_official_play(mods));
        assert!(!mods.intersects(Mods::UNRATED | Mods::STRICT_JUDGE));
    }
}

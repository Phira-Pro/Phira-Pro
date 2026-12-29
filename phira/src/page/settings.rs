prpr_l10n::tl_file!("settings");
mod color;
mod experience;
mod judgement;
mod performance;
pub(crate) mod search;
use color::{ColorAction, ColorPicker};
use experience::ExperienceList;
use judgement::JudgementPage;
use performance::PerformanceList;

use super::{
    export_pending, request_export, resolve_export, take_export, BlacklistPage, ExportConfig, HistoryPage, NextPage, OffsetPage, Page, SharedState,
    TransferPage,
};
use crate::{
    dir, get_data, get_data_mut,
    popup::ChooseButton,
    save_data,
    scene::BGM_VOLUME_UPDATED,
    sync_data,
    tabs::{Tabs, TitleFn},
};
use anyhow::{anyhow, Result};
use bytesize::ByteSize;
use inputbox::InputBox;
use macroquad::prelude::*;
use once_cell::sync::Lazy;
use prpr::ui::Dialog;
use prpr::{
    config::{Config, HealthFailureEffect, LOG_STORAGE_LIMITS_MIB},
    core::BOLD_FONT,
    ext::{open_url, poll_future, semi_white, LocalTask, RectExt, SafeTexture},
    log::{self, LogManager},
    scene::{request_input, return_input, show_error, show_message, take_input},
    task::Task,
    ui::{DRectButton, Scroll, Slider, Ui, PREFER_REDUCED_MOTION, UI_SFX_VOLUME},
};
use prpr_l10n::{LanguageIdentifier, LANG_IDENTS, LANG_NAMES};
use reqwest::Url;
use serde::Deserialize;
use std::{
    borrow::Cow,
    fs, io,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc, Arc},
};

thread_local! { static DRAWER_WIDTH: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) }; }

/// HUD 自定义：设置列表的行高（默认 0.15，可在编辑模式里调）。
pub(super) fn item_row_h() -> f32 {
    if DRAWER_WIDTH.get() > 0. {
        return 0.124;
    }
    crate::hud::param("settings", "row_h", 0.15).clamp(0.1, 0.3)
}
const INTERACT_WIDTH: f32 = 0.26;

/// 软件 UI 主题预设：(强调色, 表面色)，均为 0xRRGGBB。
const UI_PRESETS: [(u32, u32); 6] = [
    (0x2196f3, 0x2a323c),
    (0x9c6bff, 0x2e2a3c),
    (0x22c55e, 0x243029),
    (0xff7043, 0x3a2a26),
    (0xf06292, 0x3a2833),
    (0xb0bec5, 0x263238),
];
#[cfg(all(test, target_os = "windows"))]
mod hold_rendering_tests;
#[cfg(all(test, target_os = "windows"))]
mod qa;
#[cfg(all(test, target_os = "windows"))]
pub(crate) fn verify_background_blur(painter: &mut prpr::ui::TextPainter) {
    qa::background_blur_regression(painter);
}

/// 主题预设的显示名。
fn ui_preset_name(i: usize) -> String {
    match i {
        0 => tl!("theme-blue"),
        1 => tl!("theme-violet"),
        2 => tl!("theme-emerald"),
        3 => tl!("theme-sunset"),
        4 => tl!("theme-rose"),
        _ => tl!("theme-graphite"),
    }
    .into_owned()
}

struct NameList(String);
impl<'de> Deserialize<'de> for NameList {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = Vec::<String>::deserialize(deserializer)?;
        Ok(Self(s.join(", ")))
    }
}

#[derive(Deserialize)]
struct LocalizationListRaw {
    #[serde(rename = "en-US")]
    en_us: NameList,
    #[serde(rename = "fr-FR")]
    fr_fr: NameList,
    #[serde(rename = "de-DE")]
    de_de: NameList,
    #[serde(rename = "id-ID")]
    id_id: NameList,
    #[serde(rename = "ja-JP")]
    ja_jp: NameList,
    #[serde(rename = "ko-KR")]
    ko_kr: NameList,
    #[serde(rename = "pl-PL")]
    pl_pl: NameList,
    #[serde(rename = "pt-BR")]
    pt_br: NameList,
    #[serde(rename = "ru-RU")]
    ru_ru: NameList,
    #[serde(rename = "th-TH")]
    th_th: NameList,
    #[serde(rename = "zh-TW")]
    zh_tw: NameList,
    #[serde(rename = "tr-TR")]
    tr_tr: NameList,
    #[serde(rename = "vi-VN")]
    vi_vn: NameList,
}

struct LocalizationList(String);
impl<'de> Deserialize<'de> for LocalizationList {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = LocalizationListRaw::deserialize(deserializer)?;
        Ok(Self(format!(
            "\
English (en-US)\n{}\n
French (fr-FR)\n{}\n
German (de-DE)\n{}\n
Indonesian (id-ID)\n{}\n
Japanese (ja-JP)\n{}\n
Korean (ko-KR)\n{}\n
Polish (pl-PL)\n{}\n
Portuguese (pt-BR)\n{}\n
Russian (ru-RU)\n{}\n
Thai (th-TH)\n{}\n
Traditional Chinese (zh-TW)\n{}\n
Turkish (tr-TR)\n{}\n
Vietnamese (vi-VN)\n{}",
            raw.en_us.0,
            raw.fr_fr.0,
            raw.de_de.0,
            raw.id_id.0,
            raw.ja_jp.0,
            raw.ko_kr.0,
            raw.pl_pl.0,
            raw.pt_br.0,
            raw.ru_ru.0,
            raw.th_th.0,
            raw.zh_tw.0,
            raw.tr_tr.0,
            raw.vi_vn.0
        )))
    }
}

#[derive(Deserialize)]
struct StaffList {
    development: NameList,
    operations: NameList,
    documentation: NameList,
    art: NameList,
    music: NameList,
    audio: NameList,
    community: NameList,
    revision: NameList,
    localization: LocalizationList,
}

static STAFF_LIST: Lazy<StaffList> = Lazy::new(|| {
    let data = include_str!("../../staff.yml");
    serde_yaml::from_str(data).unwrap()
});

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SettingListType {
    General,
    Audio,
    Chart,
    Performance,
    Debug,
    Experience,
    About,
}

pub struct SettingsPage {
    wallpaper: Option<SafeTexture>,
    list_general: GeneralList,
    list_audio: AudioList,
    list_chart: ChartList,
    list_performance: PerformanceList,
    list_debug: DebugList,
    list_experience: ExperienceList,

    tabs: Tabs<SettingListType>,

    scroll: Scroll,
    save_time: f32,

    icon: SafeTexture,
    search: search::Search,
}

impl SettingsPage {
    const SAVE_TIME: f32 = 0.5;

    pub fn new(icon: SafeTexture, icon_lang: SafeTexture, search_icon: SafeTexture, close_icon: SafeTexture) -> Self {
        Self {
            wallpaper: crate::plugins::ui::native_background(),
            search: search::Search::new(search_icon, close_icon),
            list_general: GeneralList::new(icon_lang),
            list_audio: AudioList::new(),
            list_chart: ChartList::new(),
            list_performance: PerformanceList::new(),
            list_debug: DebugList::new(),
            list_experience: ExperienceList::new(),

            tabs: Tabs::new([
                (SettingListType::General, || tl!("general")),
                (SettingListType::Audio, || tl!("audio")),
                (SettingListType::Chart, || tl!("chart")),
                (SettingListType::Performance, || tl!("performance")),
                (SettingListType::Debug, || tl!("debug")),
                (SettingListType::Experience, || tl!("experience")),
                (SettingListType::About, || tl!("about")),
            ] as [(SettingListType, TitleFn); 7]),

            scroll: Scroll::new(),
            save_time: f32::INFINITY,

            icon,
        }
    }
}

const DEBUG_TOOLS: [&str; 4] = ["tool-diagnostics", "tool-render", "tool-workshop", "tool-hotkeys"];

impl Page for SettingsPage {
    fn themed(&self) -> bool {
        self.wallpaper.is_some()
    }

    fn label(&self) -> Cow<'static, str> {
        tl!("label")
    }

    fn exit(&mut self) -> Result<()> {
        BGM_VOLUME_UPDATED.store(true, Ordering::Relaxed);
        if self.save_time.is_finite() {
            save_data()?;
        }
        Ok(())
    }

    fn touch(&mut self, touch: &Touch, s: &mut SharedState) -> Result<bool> {
        if self.list_debug.export_busy() {
            return Ok(true);
        }
        let t = s.t;
        let (consumed, tab) = self.search.touch(touch, t);
        if let Some(tab) = tab {
            self.tabs.goto(s.rt, tab);
            self.list_performance.open_all();
            self.list_debug.section_open = [true; 3];
            self.scroll.y_scroller.reset();
        }
        if consumed {
            return Ok(true);
        }
        if self.search.active() {
            if self.themed() && self.tabs.touch(touch, s.rt) {
                self.search.cancel();
                self.scroll.y_scroller.reset();
                return Ok(true);
            }
            return Ok(self.scroll.touch(touch, t));
        }
        if match self.tabs.selected() {
            SettingListType::General => self.list_general.top_touch(touch, t),
            SettingListType::Audio => self.list_audio.top_touch(touch, t),
            SettingListType::Chart => self.list_chart.top_touch(touch, t),
            SettingListType::Performance => self.list_performance.top_touch(touch, t),
            SettingListType::Debug => self.list_debug.top_touch(touch, t),
            SettingListType::Experience => self.list_experience.top_touch(touch, t),
            SettingListType::About => false,
        } {
            return Ok(true);
        }

        if self.tabs.touch(touch, s.rt) {
            self.search.target = None;
            return Ok(true);
        }

        if self.scroll.touch(touch, t) {
            return Ok(true);
        }
        if let Some(p) = match self.tabs.selected() {
            SettingListType::General => self.list_general.touch(touch, t)?,
            SettingListType::Audio => self.list_audio.touch(touch, t)?,
            SettingListType::Chart => self.list_chart.touch(touch, t)?,
            SettingListType::Performance => self.list_performance.touch(touch, t)?,
            SettingListType::Debug => self.list_debug.touch(touch, t)?,
            SettingListType::Experience => self.list_experience.touch(touch, t)?,
            SettingListType::About => None,
        } {
            if p {
                self.save_time = t;
            }
            self.scroll.y_scroller.halt();
            return Ok(true);
        }
        Ok(false)
    }

    fn update(&mut self, s: &mut SharedState) -> Result<()> {
        self.list_debug.update_log_export(s.t);
        let t = s.t;
        if self.search.update() {
            self.scroll.y_scroller.reset();
        }
        if self.tabs.changed() {
            self.scroll.y_scroller.reset();
        }
        let changed = match self.tabs.selected() {
            SettingListType::General => self.list_general.update(t)?,
            SettingListType::Audio => self.list_audio.update(t)?,
            SettingListType::Chart => self.list_chart.update(t)?,
            SettingListType::Performance => self.list_performance.update(t)?,
            SettingListType::Debug => self.list_debug.update(t)?,
            SettingListType::Experience => self.list_experience.update(t)?,
            SettingListType::About => false,
        };
        self.scroll.update(t);
        if changed {
            self.save_time = t;
        }
        if t > self.save_time + Self::SAVE_TIME {
            save_data()?;
            self.save_time = f32::INFINITY;
        }
        Ok(())
    }

    fn render(&mut self, ui: &mut Ui, s: &mut SharedState) -> Result<()> {
        let t = s.t;
        let rt = s.rt;

        s.fader.render(ui, s.t, |ui| {
            let drawer = self.wallpaper.as_ref().map(|wallpaper| {
                use super::themed::{background, label, BAR};
                let accent = color_u8!(163, 127, 255, 255);
                background(ui, wallpaper, &tl!("label"), accent);
                let top = -ui.top + BAR;
                let height = ui.top - top;
                let compact = ui.top < 0.52;
                let rail = Rect::new(-1., top, 0.335, height);
                let body = Rect::new(rail.right(), top, if compact { 1.36 } else { 1.17 }, height);
                ui.fill_rect(rail, color_u8!(36, 34, 44, 255));
                ui.fill_rect(body, color_u8!(47, 45, 56, 255));
                let row = ((height - 0.024) / 7.).min(0.112);
                let mut current = String::new();
                self.tabs.strip(ui, |ui, i, name, active| {
                    let tab = Rect::new(rail.x, top + 0.012 + i as f32 * row, rail.w, row);
                    let color = if active {
                        current = name.to_owned();
                        ui.fill_rect(tab, color_u8!(53, 48, 69, 255));
                        ui.fill_path(&Rect::new(tab.x + 0.032, tab.y + row * 0.28, 0.007, row * 0.44).rounded(0.003), accent);
                        WHITE
                    } else {
                        color_u8!(186, 170, 229, 255)
                    };
                    label(ui, name, Rect::new(tab.x + 0.065, tab.y, tab.w - 0.082, row), 0.416, color, false);
                    tab
                });
                let inner = body.nonuniform_feather(-0.022, 0.);
                let header = Rect::new(inner.x, top + 0.014, inner.w, 0.084);
                label(ui, &current, Rect::new(header.x, header.y, inner.w * 0.4, header.h), 0.53, WHITE, false);
                self.search
                    .drawer_bar(ui, Rect::new(header.x + inner.w * 0.415, header.y, inner.w * 0.585, header.h));
                let y = header.bottom() + 0.016;
                ui.fill_rect(Rect::new(body.x, y, body.w, 0.003), color_u8!(31, 29, 38, 255));
                Rect::new(inner.x, y + 0.009, inner.w, ui.top - y - 0.025)
            });
            let r = ui.content_rect();
            if drawer.is_none() {
                self.search.bar(ui, r.right(), t);
            }
            let mut render_list = |ui: &mut Ui, item: &mut SettingListType| -> Result<()> {
                // HUD 自定义：设置列表区域（整体移动 / 缩放；行高仍是固定的 item_row_h()）。
                const SLOT_LIST: crate::hud::SlotDef = crate::hud::SlotDef::centered("list", [0., 0., 1.65, 1.1], crate::hud::Cap(true, true, true));
                let r = if let Some(bounds) = drawer {
                    bounds
                } else if crate::hud::has("settings", "list") {
                    crate::hud::slot(ui, "settings", SLOT_LIST)
                } else {
                    let r0 = r.feather(-0.01);
                    crate::hud::register("settings", SLOT_LIST, r0);
                    r0
                };
                self.scroll.size((r.w, r.h));
                ui.scope(|ui| {
                    ui.dx(r.x);
                    ui.dy(r.y);
                    search::FOCUS.with(|f| {
                        let mut f = f.borrow_mut();
                        f.0 = self.search.target.clone();
                        f.1 = None;
                    });
                    self.scroll.render(ui, |ui| {
                        if self.search.active() {
                            self.search.render(ui, r)
                        } else {
                            match item {
                                SettingListType::General => self.list_general.render(ui, r, t),
                                SettingListType::Audio => self.list_audio.render(ui, r, t),
                                SettingListType::Chart => self.list_chart.render(ui, r, t),
                                SettingListType::Performance => self.list_performance.render(ui, r, t),
                                SettingListType::Debug => self.list_debug.render(ui, r, t),
                                SettingListType::Experience => self.list_experience.render(ui, r, t),
                                SettingListType::About => render_about(ui, r, &self.icon),
                            }
                        }
                    });
                    search::FOCUS.with(|f| {
                        let mut f = f.borrow_mut();
                        if let Some(y) = f.1.take() {
                            self.scroll.y_scroller.offset += y - r.y - 0.025;
                            self.search.target = None;
                        }
                        f.0 = None;
                    });
                });

                Ok(())
            };
            if let Some(bounds) = drawer {
                let old = DRAWER_WIDTH.replace(bounds.w);
                let result = render_list(ui, self.tabs.selected_mut());
                DRAWER_WIDTH.set(old);
                result
            } else {
                self.tabs.render(ui, rt, r, render_list)
            }
        })?;

        if *self.tabs.selected() == SettingListType::Performance {
            self.list_performance.render_top(ui, t);
        }
        if *self.tabs.selected() == SettingListType::Debug {
            self.list_debug.render_top(ui, t);
        }
        if *self.tabs.selected() == SettingListType::Experience {
            self.list_experience.render_top(ui, t);
        }
        if self.list_debug.export_busy() {
            ui.full_loading(tl!("log-exporting"), t);
        }
        Ok(())
    }

    fn resume(&mut self) -> Result<()> {
        self.list_debug.on_page_resume();
        Ok(())
    }

    fn on_back_pressed(&mut self, _s: &mut SharedState) -> bool {
        if self.list_debug.export_busy() {
            return true;
        }
        if self.search.cancel() {
            return true;
        }
        match self.tabs.selected() {
            SettingListType::Debug => self.list_debug.picker.take().is_some(),
            SettingListType::Experience => self.list_experience.close_editor(),
            _ => false,
        }
    }

    fn next_page(&mut self) -> NextPage {
        self.next_page_inner()
    }
}

impl SettingsPage {
    fn next_page_inner(&mut self) -> NextPage {
        if matches!(self.tabs.selected(), SettingListType::General) {
            return self.list_general.next_page().unwrap_or_default();
        }
        if matches!(self.tabs.selected(), SettingListType::Audio) {
            return self.list_audio.next_page().unwrap_or_default();
        }
        if matches!(self.tabs.selected(), SettingListType::Chart) {
            return self.list_chart.next_page().unwrap_or_default();
        }
        if matches!(self.tabs.selected(), SettingListType::Debug) {
            return self.list_debug.next_page.take().unwrap_or_default();
        }
        NextPage::None
    }
}

fn render_about(ui: &mut Ui, mut r: Rect, icon: &SafeTexture) -> (f32, f32) {
    r.x = 0.;
    r.y = 0.;
    let ow = r.w;
    let r = r.feather(-0.02);

    let ct = r.center();
    let s = 0.1;
    let ir = Rect::new(ct.x - s, r.y + 0.05, s * 2., s * 2.);
    ui.fill_path(&ir.rounded(0.02), (**icon, ir));

    let staff = &*STAFF_LIST;
    let text = tl!(
        "about-content",
        "version" => format!("{} ({})", crate::PRO_VERSION, env!("GIT_HASH")),

        "development" => &staff.development.0,
        "operations" => &staff.operations.0,
        "documentation" => &staff.documentation.0,
        "art" => &staff.art.0,
        "music" => &staff.music.0,
        "audio" => &staff.audio.0,
        "community" => &staff.community.0,
        "revision" => &staff.revision.0,
        "localization" => &staff.localization.0
    );
    let (first, text) = text.split_once('\n').unwrap();
    let tr = ui
        .text(first)
        .pos(ct.x, ir.bottom() + 0.03)
        .anchor(0.5, 0.)
        .size(0.6)
        .draw_using(&BOLD_FONT);

    let r = ui
        .text(text.trim())
        .pos(r.x, tr.bottom() + 0.06)
        .size(0.55)
        .multiline()
        .max_width(r.w)
        .h_center()
        .draw();

    (ow, r.bottom() + 0.09)
}

// Controls stay in the first part of the row. Wrapped descriptions extend
// the row's scroll and touch layout before the following control is drawn.
macro_rules! render_setting_row {
    ($ui:ident, $height:ident, $width:expr; render_title($label_ui:ident, $title:expr, $subtitle:expr); $($body:tt)*) => {{
        let (_, row_height) = render_title($label_ui, $title, $subtitle, $width);
        $($body)*
        $ui.dy(row_height);
        $height += row_height;
    }};
    ($ui:ident, $height:ident, $width:expr; $($body:tt)*) => {{
        $($body)*
        let row_height = item_row_h();
        $ui.dy(row_height);
        $height += row_height;
    }};
}
use render_setting_row;

fn render_title<'a>(ui: &mut Ui, title: impl Into<Cow<'a, str>>, subtitle: Option<Cow<'a, str>>, width: f32) -> (f32, f32) {
    let title = title.into();
    search::focus(ui, &title);

    let drawer = DRAWER_WIDTH.get();
    let title_size = if drawer > 0. { 0.458 } else { 0.6 };
    let background = |ui: &mut Ui, h: f32| {
        if drawer > 0. {
            ui.fill_path(&Rect::new(0., 0.004, drawer, h - 0.008).rounded(0.012), color_u8!(40, 38, 48, 255));
        }
    };
    const SUBTITLE_SIZE: f32 = 0.35;
    const LEFT: f32 = 0.06;
    const GAP: f32 = 0.01;
    const VERTICAL_PAD: f32 = 0.012;
    let width = width.max(0.2);
    let row = item_row_h();
    let Some(subtitle) = subtitle else {
        background(ui, row);
        let right = ui
            .text(title)
            .pos(LEFT, row / 2.)
            .anchor(0., 0.5)
            .no_baseline()
            .size(title_size)
            .max_width(width)
            .draw()
            .right();
        return (right, row);
    };

    let title_height = ui.text(title.as_ref()).no_baseline().size(title_size).max_width(width).measure().h;
    let subtitle_height = ui.text(subtitle.as_ref()).size(SUBTITLE_SIZE).max_width(width).multiline().measure().h;
    let content_height = title_height + GAP + subtitle_height;
    let row_height = row.max(content_height + 2. * VERTICAL_PAD);
    background(ui, row_height);
    let y = (row_height - content_height) / 2.;
    let right = ui.text(title).pos(LEFT, y).no_baseline().size(title_size).max_width(width).draw().right();
    ui.text(subtitle)
        .pos(LEFT, y + title_height + GAP)
        .size(SUBTITLE_SIZE)
        .max_width(width)
        .multiline()
        .color(semi_white(0.6))
        .draw();
    (right, row_height)
}

#[inline]
fn render_switch(ui: &mut Ui, r: Rect, t: f32, btn: &mut DRectButton, on: bool) {
    if DRAWER_WIDTH.get() > 0. {
        btn.build(ui, t, r, |ui, _| {
            let track = Rect::new(r.right() - 0.133, r.center().y - 0.026, 0.123, 0.052);
            ui.fill_path(
                &track.rounded(0.026),
                if on {
                    color_u8!(139, 102, 237, 255)
                } else {
                    color_u8!(88, 83, 109, 255)
                },
            );
            ui.fill_circle(if on { track.right() - 0.026 } else { track.x + 0.026 }, track.center().y, 0.019, WHITE);
        });
        return;
    }
    btn.render_text(ui, r, t, if on { ttl!("switch-on") } else { ttl!("switch-off") }, 0.5, on);
}

#[inline]
pub(super) fn right_rect(w: f32) -> Rect {
    let rh = item_row_h() * 2. / 3.;
    Rect::new(w - 0.3, (item_row_h() - rh) / 2., INTERACT_WIDTH, rh)
}

/// 「恢复默认设置」的确认弹窗。
fn confirm_reset_settings() {
    Dialog::plain(tl!("reset-settings-title"), tl!("reset-settings-text").into_owned())
        .buttons(vec![tl!("reset-settings-cancel").into_owned(), tl!("reset-settings-confirm").into_owned()])
        .listener(|_dialog, pos| {
            if pos == 1 {
                reset_all_settings();
            }
            false
        })
        .show();
}

/// 一键把「设置」恢复为默认值：设置页上的全部选项（含语言、主题、判定 / 玩法、调试等）
/// 都会回到默认；账号、谱面、成绩与已导入资源都不受影响。
fn reset_all_settings() {
    let defaults = crate::data::Data::default();
    {
        let data = get_data_mut();
        data.config = defaults.config;
        data.judge_preset_id = None;
        // 语言回到「跟随系统」，下面 sync_data() 会立刻生效。
        data.language = None;
        data.prefer_reduced_motion = defaults.prefer_reduced_motion;
        data.accept_invalid_cert = defaults.accept_invalid_cert;
        data.enable_anys = defaults.enable_anys;
        data.anys_gateway = defaults.anys_gateway;
    }
    // 同步依赖这些配置的全局状态，否则要重启才生效。
    {
        let data = get_data();
        PREFER_REDUCED_MOTION.store(data.prefer_reduced_motion, Ordering::Relaxed);
        prpr::ui::SHOW_FPS.store(data.config.show_fps, Ordering::Relaxed);
        prpr::ui::FONT_ATLAS_POOL.store(data.config.font_atlas_pool, Ordering::Relaxed);
        prpr::core::EFFECT_RENDER_OPTIMIZED.store(data.config.effect_render_optimized, Ordering::Relaxed);
        UI_SFX_VOLUME.store(data.config.volume_sfx.to_bits(), Ordering::Relaxed);
        data.config.apply_ui_colors();
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    if let Err(err) = crate::set_refresh_rate(get_data().config.preferred_refresh_rate) {
        show_error(err);
    }
    BGM_VOLUME_UPDATED.store(true, Ordering::Relaxed);
    sync_data();
    let _ = save_data();
    show_message(tl!("reset-settings-done")).ok();
}

/// 移动端（Android / iOS / OHOS）触发系统文件选择器；桌面端为空操作，
/// 桌面走 `rfd::FileDialog`。选中的文件在 `GeneralList::update` 里按 id 取回。
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
fn request_mobile_file(id: &'static str) {
    prpr::scene::request_file(id);
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
fn request_mobile_file(_id: &'static str) {}

/// 桌面端选图（PNG / JPG / WebP / BMP）。移动端走系统选择器（iOS 为相册）。
#[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
fn pick_image(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("image", &["png", "jpg", "jpeg", "webp", "bmp"])
        .pick_file()
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
fn pick_background() -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(tl!("item-app-bg").into_owned());
    #[cfg(feature = "video")]
    let dialog = dialog.add_filter("image / video", &["png", "jpg", "jpeg", "webp", "bmp", "mp4", "mov", "m4v"]);
    #[cfg(not(feature = "video"))]
    let dialog = dialog.add_filter("image", &["png", "jpg", "jpeg", "webp", "bmp"]);
    dialog.pick_file()
}

fn import_background(path: &std::path::Path) {
    match crate::scene::appearance_background::import(path) {
        Ok(()) => {
            crate::scene::BACKGROUND_UPDATED.store(true, Ordering::Relaxed);
            show_message(tl!("item-app-bg-imported")).ok();
        }
        Err(err) => show_error(err),
    }
}

/// 桌面端选音频（背景音乐）。
#[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
fn pick_audio(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("audio", &["mp3", "ogg", "wav", "flac", "m4a", "aac"])
        .pick_file()
}

struct GeneralList {
    icon_lang: SafeTexture,

    lang_btn: ChooseButton,
    authorization_btn: DRectButton,

    #[cfg(all(any(target_os = "windows", target_os = "linux"), not(target_env = "ohos")))]
    fullscreen_btn: DRectButton,

    /// 桌面窗口图标与移动端启动图标。
    app_icon_btn: DRectButton,
    app_icon_reset_btn: DRectButton,
    #[cfg(target_os = "android")]
    app_icon_shortcut_btn: DRectButton,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    app_icon_task: Option<Task<Result<()>>>,
    /// 自定义主界面背景（导入 / 恢复默认）。
    app_bg_btn: DRectButton,
    app_bg_reset_btn: DRectButton,
    #[cfg(feature = "video")]
    background_crossfade_btn: DRectButton,
    /// 自定义主界面背景音乐（导入 / 恢复默认）。
    app_bgm_btn: DRectButton,
    app_bgm_reset_btn: DRectButton,
    /// 自定义立绘（导入 / 恢复默认）。
    appearance_import_btn: DRectButton,
    appearance_reset_btn: DRectButton,
    font_btn: DRectButton,
    font_reset_btn: DRectButton,
    /// 当前是否已导入自定义界面字体（每次进设置页时探测一次）。
    has_custom_font: bool,
    /// 界面主题下拉框，用法与语言选择一致。
    theme_btn: ChooseButton,
    /// 主题下拉框里的文案对应的界面语言；语言变了要重建选项。
    theme_lang: Option<String>,
    cache_btn: DRectButton,
    // Offline mode skips the online session restore entirely; the HYKB channel
    // requires the online anti-addiction check for every restored session, so
    // the switch does not exist there.
    #[cfg(not(feature = "hykb"))]
    offline_btn: DRectButton,
    server_status_btn: DRectButton,
    /// 打开「API 地址」输入（自建 / 私服用）。
    api_url_btn: DRectButton,
    /// 打开「Web 前端地址」输入（自建 / 私服用）。
    web_url_btn: DRectButton,
    /// 打开「服务器状态页地址」输入（自建 / 私服用）。
    status_url_btn: DRectButton,
    insecure_btn: DRectButton,
    enable_anys_btn: DRectButton,
    anys_gateway_btn: DRectButton,
    /// 打开「玩家黑名单」管理页。
    blacklist_btn: DRectButton,
    /// 进入 HUD 自定义编辑模式。
    hud_btn: DRectButton,
    /// 打开「数据迁移」页。
    transfer_btn: DRectButton,
    /// 打开「备份与还原」页。
    backup_btn: DRectButton,
    plugins_btn: DRectButton,
    /// 一键把设置恢复为默认值。
    reset_settings_btn: DRectButton,
    next_page: Option<NextPage>,

    cache_size: Option<u64>,
    cache_task: Option<Task<Result<u64>>>,
}

impl GeneralList {
    pub fn new(icon_lang: SafeTexture) -> Self {
        let mut this = Self {
            icon_lang,

            lang_btn: ChooseButton::new()
                .with_options(crate::selectable_langs().map(|id| LANG_NAMES[id].to_string()).collect())
                .with_selected(
                    get_data()
                        .language
                        .as_ref()
                        .and_then(|it| it.parse::<LanguageIdentifier>().ok())
                        .and_then(|ident| crate::selectable_langs().position(|id| LANG_IDENTS[id] == ident))
                        .unwrap_or_default(),
                ),

            authorization_btn: DRectButton::new(),

            #[cfg(all(any(target_os = "windows", target_os = "linux"), not(target_env = "ohos")))]
            fullscreen_btn: DRectButton::new(),

            app_icon_btn: DRectButton::new(),
            app_icon_reset_btn: DRectButton::new(),
            #[cfg(target_os = "android")]
            app_icon_shortcut_btn: DRectButton::new(),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            app_icon_task: None,
            app_bg_btn: DRectButton::new(),
            app_bg_reset_btn: DRectButton::new(),
            #[cfg(feature = "video")]
            background_crossfade_btn: DRectButton::new(),
            app_bgm_btn: DRectButton::new(),
            app_bgm_reset_btn: DRectButton::new(),
            appearance_import_btn: DRectButton::new(),
            appearance_reset_btn: DRectButton::new(),
            font_btn: DRectButton::new(),
            font_reset_btn: DRectButton::new(),
            has_custom_font: dir::custom_font_path().map(|it| PathBuf::from(it).exists()).unwrap_or(false),
            theme_btn: {
                // 按当前配置的强调色定位到对应预设。
                let cur = u32::from_str_radix(get_data().config.ui_accent.trim_start_matches('#'), 16).ok();
                let idx = UI_PRESETS.iter().position(|it| Some(it.0) == cur).unwrap_or(0);
                ChooseButton::new()
                    .with_options((0..UI_PRESETS.len()).map(ui_preset_name).collect())
                    .with_selected(idx)
            },
            theme_lang: None,
            cache_btn: DRectButton::new(),
            #[cfg(not(feature = "hykb"))]
            offline_btn: DRectButton::new(),
            server_status_btn: DRectButton::new(),
            api_url_btn: DRectButton::new(),
            web_url_btn: DRectButton::new(),
            status_url_btn: DRectButton::new(),
            insecure_btn: DRectButton::new(),
            enable_anys_btn: DRectButton::new(),
            anys_gateway_btn: DRectButton::new(),
            blacklist_btn: DRectButton::new(),
            hud_btn: DRectButton::new(),
            transfer_btn: DRectButton::new(),
            backup_btn: DRectButton::new(),
            plugins_btn: DRectButton::new(),
            reset_settings_btn: DRectButton::new(),
            next_page: None,

            cache_size: None,
            cache_task: None,
        };
        let _ = this.update_cache_size();
        this
    }

    pub fn top_touch(&mut self, touch: &Touch, t: f32) -> bool {
        if self.lang_btn.top_touch(touch, t) {
            return true;
        }
        if self.theme_btn.top_touch(touch, t) {
            return true;
        }
        false
    }

    pub fn next_page(&mut self) -> Option<NextPage> {
        self.next_page.take()
    }

    fn dir_size(path: impl Into<PathBuf>) -> io::Result<u64> {
        fn inner(mut dir: fs::ReadDir) -> io::Result<u64> {
            dir.try_fold(0, |acc, file| {
                let file = file?;
                let size = match file.metadata()? {
                    data if data.is_dir() => inner(fs::read_dir(file.path())?)?,
                    data => data.len(),
                };
                Ok(acc + size)
            })
        }

        inner(fs::read_dir(path.into())?)
    }

    fn update_cache_size(&mut self) -> Result<()> {
        self.cache_size = None;

        let cache_dir = dir::cache()?;
        self.cache_task = Some(Task::new(async { Ok(Self::dir_size(cache_dir)?) }));
        Ok(())
    }

    pub fn touch(&mut self, touch: &Touch, t: f32) -> Result<Option<bool>> {
        let data = get_data_mut();
        let config = &mut data.config;
        if self.lang_btn.touch(touch, t) {
            return Ok(Some(false));
        }

        #[cfg(not(target_env = "ohos"))]
        if self.app_icon_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
            if let Some(path) = pick_image(&tl!("item-app-icon")) {
                match dir::import_appearance("icon", &path) {
                    Ok(()) => {
                        show_message(tl!("item-app-icon-imported")).ok();
                    }
                    Err(err) => show_error(err),
                }
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            if self.app_icon_task.is_none() {
                match crate::app_icon::select(false) {
                    Ok(task) => self.app_icon_task = Some(task),
                    Err(err) => show_error(err),
                }
            }
            return Ok(Some(true));
        }
        #[cfg(target_os = "android")]
        if self.app_icon_shortcut_btn.touch(touch, t) {
            request_mobile_file("icon_import");
            return Ok(Some(true));
        }
        #[cfg(not(target_env = "ohos"))]
        if self.app_icon_reset_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            match dir::clear_appearance("icon") {
                Ok(_) => {
                    show_message(tl!("item-app-icon-reset-done")).ok();
                }
                Err(err) => show_error(err),
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            if self.app_icon_task.is_none() {
                match crate::app_icon::select(true) {
                    Ok(task) => self.app_icon_task = Some(task),
                    Err(err) => show_error(err),
                }
            }
            return Ok(Some(true));
        }
        // Phira Pro：自定义背景。
        if self.app_bg_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
            if let Some(path) = pick_background() {
                import_background(&path);
            }
            request_mobile_file("background_import");
            return Ok(Some(true));
        }
        if self.app_bg_reset_btn.touch(touch, t) {
            match crate::scene::appearance_background::clear() {
                Ok(_) => {
                    crate::scene::BACKGROUND_UPDATED.store(true, Ordering::Relaxed);
                    show_message(tl!("item-app-bg-reset-done")).ok();
                }
                Err(err) => show_error(err),
            }
            return Ok(Some(true));
        }
        #[cfg(feature = "video")]
        if self.background_crossfade_btn.touch(touch, t) {
            config.background_video_crossfade ^= true;
            return Ok(Some(true));
        }
        // Phira Pro：自定义背景音乐。
        if self.app_bgm_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
            if let Some(path) = pick_audio(&tl!("item-app-bgm")) {
                match dir::import_appearance_audio("bgm", &path) {
                    Ok(()) => {
                        crate::scene::BGM_UPDATED.store(true, Ordering::Relaxed);
                        show_message(tl!("item-app-bgm-imported")).ok();
                    }
                    Err(err) => show_error(err),
                }
            }
            request_mobile_file("bgm_import");
            return Ok(Some(true));
        }
        if self.app_bgm_reset_btn.touch(touch, t) {
            match dir::clear_appearance_audio("bgm") {
                Ok(_) => {
                    crate::scene::BGM_UPDATED.store(true, Ordering::Relaxed);
                    show_message(tl!("item-app-bgm-reset-done")).ok();
                }
                Err(err) => show_error(err),
            }
            return Ok(Some(true));
        }
        if self.theme_btn.touch(touch, t) {
            return Ok(Some(false));
        }
        // Phira Pro：自定义立绘。
        if self.appearance_import_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
            if let Some(path) = pick_image(&tl!("item-appearance-import")) {
                match dir::import_appearance("character", &path) {
                    Ok(()) => {
                        crate::scene::APPEARANCE_UPDATED.store(true, Ordering::Relaxed);
                        show_message(tl!("item-appearance-imported")).ok();
                    }
                    Err(err) => show_error(err),
                }
            }
            request_mobile_file("appearance_import");
            return Ok(Some(true));
        }
        if self.appearance_reset_btn.touch(touch, t) {
            match dir::clear_appearance("character") {
                Ok(_) => {
                    crate::scene::APPEARANCE_UPDATED.store(true, Ordering::Relaxed);
                    show_message(tl!("item-appearance-reset-done")).ok();
                }
                Err(err) => show_error(err),
            }
            return Ok(Some(true));
        }
        if self.font_btn.touch(touch, t) {
            #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
            if let Some(path) = rfd::FileDialog::new()
                .set_title(tl!("import-font"))
                .add_filter("font", &["ttf", "otf", "ttc"])
                .pick_file()
            {
                match dir::import_font(&path) {
                    Ok(_) => {
                        self.has_custom_font = true;
                        show_message(tl!("font-imported")).ok();
                    }
                    Err(err) => show_error(err.context(tl!("font-import-failed"))),
                }
            }
            request_mobile_file("font_import");
            return Ok(Some(true));
        }
        if self.font_reset_btn.touch(touch, t) {
            match dir::reset_font() {
                Ok(()) => {
                    self.has_custom_font = false;
                    show_message(tl!("font-reset-done")).ok();
                }
                Err(err) => show_error(err),
            }
            return Ok(Some(true));
        }

        #[cfg(all(any(target_os = "windows", target_os = "linux"), not(target_env = "ohos")))]
        if self.fullscreen_btn.touch(touch, t) {
            config.fullscreen_mode ^= true;

            macroquad::window::set_fullscreen(config.fullscreen_mode);

            return Ok(Some(true));
        }

        if self.cache_btn.touch(touch, t) {
            fs::remove_dir_all(dir::cache()?)?;
            #[cfg(target_os = "android")]
            prpr::ext::clear_android_diagnostic_logs()?;
            self.update_cache_size()?;
            show_message(tl!("item-cache-cleared")).ok();
            return Ok(Some(false));
        }
        #[cfg(not(feature = "hykb"))]
        if self.offline_btn.touch(touch, t) {
            config.offline_mode ^= true;
            return Ok(Some(true));
        }
        if self.server_status_btn.touch(touch, t) {
            let _ = open_url(&crate::client::status_url());
            return Ok(Some(true));
        }
        if self.authorization_btn.touch(touch, t) {
            save_data()?;
            crate::license::request_management();
            return Ok(Some(false));
        }
        if self.api_url_btn.touch(touch, t) {
            request_input("api_url", InputBox::new().default_text(&config.api_url));
            return Ok(Some(true));
        }
        if self.web_url_btn.touch(touch, t) {
            request_input("web_url", InputBox::new().default_text(&config.web_url));
            return Ok(Some(true));
        }
        if self.status_url_btn.touch(touch, t) {
            request_input("status_url", InputBox::new().default_text(&config.status_url));
            return Ok(Some(true));
        }
        if self.insecure_btn.touch(touch, t) {
            data.accept_invalid_cert ^= true;
            return Ok(Some(true));
        }
        if self.enable_anys_btn.touch(touch, t) {
            data.enable_anys ^= true;
            return Ok(Some(true));
        }
        if self.anys_gateway_btn.touch(touch, t) {
            request_input("anys_gateway", InputBox::new().default_text(&data.anys_gateway));
            return Ok(Some(true));
        }
        if self.blacklist_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(BlacklistPage::new())));
            return Ok(Some(true));
        }
        if self.hud_btn.touch(touch, t) {
            // 关掉设置页、回到主菜单并进入编辑模式（切页由 MainScene 处理）。
            crate::hud::set_edit(true);
            crate::hud::request_goto(crate::hud::PageId::Home);
            self.next_page = Some(NextPage::Pop);
            return Ok(Some(true));
        }
        if self.transfer_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(TransferPage::new())));
            return Ok(Some(true));
        }
        if self.backup_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(TransferPage::new())));
            return Ok(Some(true));
        }
        if self.plugins_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(super::plugins::PluginManager::new())));
            return Ok(Some(false));
        }
        if self.reset_settings_btn.touch(touch, t) {
            confirm_reset_settings();
            return Ok(Some(true));
        }
        Ok(None)
    }

    pub fn update(&mut self, t: f32) -> Result<bool> {
        // 主题名是构建选项时求值的：界面语言一变就得重建，否则会一直显示旧语言
        // （表现为「主题列表永远是启动时的语言」）。
        let cur_lang = get_data().language.clone();
        if self.theme_lang != cur_lang {
            self.theme_lang = cur_lang;
            self.theme_btn.set_options((0..UI_PRESETS.len()).map(ui_preset_name).collect());
        }
        self.lang_btn.update(t);
        self.theme_btn.update(t);
        if self.theme_btn.changed() {
            let (accent, surface) = UI_PRESETS[self.theme_btn.selected()];
            let config = &mut get_data_mut().config;
            config.ui_accent = format!("{accent:06x}");
            config.ui_surface = format!("{surface:06x}");
            config.apply_ui_colors();
            return Ok(true);
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some(result) = self.app_icon_task.as_mut().and_then(Task::take) {
            self.app_icon_task = None;
            match result {
                Ok(()) => {
                    show_message(tl!("item-app-icon-applied")).ok();
                }
                Err(err) => show_error(err),
            }
        }
        // 移动端系统文件选择器的返回结果。
        #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
        if let Some((id, file)) = prpr::scene::take_file() {
            match id.as_str() {
                #[cfg(target_os = "android")]
                "icon_import" => match crate::app_icon::pin_custom_image(&file) {
                    Ok(()) => {
                        show_message(tl!("item-app-icon-shortcut-done")).ok();
                    }
                    Err(err) => show_error(err),
                },
                "background_import" => import_background(std::path::Path::new(&file)),
                "bgm_import" => match dir::import_appearance_audio("bgm", std::path::Path::new(&file)) {
                    Ok(()) => {
                        crate::scene::BGM_UPDATED.store(true, Ordering::Relaxed);
                        show_message(tl!("item-app-bgm-imported")).ok();
                    }
                    Err(err) => show_error(err),
                },
                "appearance_import" => match dir::import_appearance("character", std::path::Path::new(&file)) {
                    Ok(()) => {
                        crate::scene::APPEARANCE_UPDATED.store(true, Ordering::Relaxed);
                        show_message(tl!("item-appearance-imported")).ok();
                    }
                    Err(err) => show_error(err),
                },
                "font_import" => match dir::import_font(std::path::Path::new(&file)) {
                    Ok(_) => {
                        self.has_custom_font = true;
                        show_message(tl!("font-imported")).ok();
                    }
                    Err(err) => show_error(err.context(tl!("font-import-failed"))),
                },
                _ => prpr::scene::return_file(id, file),
            }
        }
        let data = get_data_mut();
        if self.lang_btn.changed() {
            if let Some(id) = crate::selectable_langs().nth(self.lang_btn.selected()) {
                data.language = Some(LANG_IDENTS[id].to_string());
            }
            sync_data();
            return Ok(true);
        }
        if let Some((id, text)) = take_input() {
            if matches!(id.as_str(), "api_url" | "web_url" | "status_url") {
                let text = text.trim().trim_end_matches('/').to_owned();
                // 官服地址留空表示回退到官方地址；其余情况必须是合法的 http(s) URL。
                let valid = text.is_empty() || ((text.starts_with("http://") || text.starts_with("https://")) && Url::parse(&text).is_ok());
                if !valid {
                    show_error(anyhow::anyhow!("{}", tl!("item-url-invalid")));
                    return Ok(false);
                }
                match id.as_str() {
                    "api_url" => data.config.api_url = text,
                    "web_url" => data.config.web_url = text,
                    _ => data.config.status_url = text,
                }
                return Ok(true);
            } else if id == "anys_gateway" {
                if let Err(err) = Url::parse(&text) {
                    show_error(anyhow::Error::new(err).context(tl!("item-anys-gateway-invalid")));
                    return Ok(false);
                } else {
                    data.anys_gateway = text.trim_end_matches('/').to_string();
                    return Ok(true);
                }
            } else {
                return_input(id, text);
            }
        }
        if let Some(task) = &mut self.cache_task {
            if let Some(size) = task.take() {
                self.cache_size = size.ok();
                self.cache_task = None;
            }
        }
        Ok(false)
    }

    pub fn render(&mut self, ui: &mut Ui, r: Rect, t: f32) -> (f32, f32) {
        let w = r.w;
        let mut h = 0.;
        macro_rules! item {
            ($($b:tt)*) => { render_setting_row!(ui, h, (w - 0.48).min(1.2); $($b)*) };
        }
        let rr = right_rect(w);

        let data = get_data();
        let config = &data.config;
        item! {
            let (rt, _) = render_title(ui, tl!("item-lang"), None, (w - 0.55).min(1.2));
            let w = 0.06;
            let r = Rect::new(rt + 0.01, (item_row_h() - w) / 2., w, w);
            ui.fill_rect(r, (*self.icon_lang, r));
            self.lang_btn.render(ui, rr, t);
        }
        item! {
            render_title(ui, crate::license::management_label(), None);
            self.authorization_btn.render_text(ui, rr, t, tl!("item-blacklist-open"), 0.5, false);
        }

        #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
        item! {
            render_title(ui, tl!("item-app-icon"), Some(tl!("item-app-icon-window-sub")));
            self.app_icon_btn.render_text(ui, rr, t, tl!("item-appearance-import-btn"), 0.5, true);
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        item! {
            render_title(ui, tl!("item-app-icon"), Some(tl!("item-app-icon-launcher-sub")));
            self.app_icon_btn.render_text(ui, rr, t, tl!("item-app-icon-switch"), 0.5, true);
        }
        #[cfg(target_os = "android")]
        item! {
            render_title(ui, tl!("item-app-icon-shortcut"), None);
            self.app_icon_shortcut_btn.render_text(ui, rr, t, tl!("item-appearance-import-btn"), 0.5, true);
        }
        #[cfg(not(target_env = "ohos"))]
        item! {
            render_title(ui, tl!("item-app-icon-reset"), None);
            self.app_icon_reset_btn.render_text(ui, rr, t, tl!("font-reset-btn"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-app-bg"), Some(tl!("item-app-bg-sub")));
            self.app_bg_btn.render_text(ui, rr, t, tl!("item-appearance-import-btn"), 0.5, true);
        }
        #[cfg(feature = "video")]
        item! {
            render_title(ui, tl!("item-app-bg-crossfade"), Some(tl!("item-app-bg-crossfade-sub")));
            render_switch(ui, rr, t, &mut self.background_crossfade_btn, config.background_video_crossfade);
        }
        item! {
            render_title(ui, tl!("item-app-bg-reset"), None);
            self.app_bg_reset_btn.render_text(ui, rr, t, tl!("font-reset-btn"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-app-bgm"), Some(tl!("item-app-bgm-sub")));
            self.app_bgm_btn.render_text(ui, rr, t, tl!("item-appearance-import-btn"), 0.5, true);
        }
        item! {
            render_title(ui, tl!("item-app-bgm-reset"), None);
            self.app_bgm_reset_btn.render_text(ui, rr, t, tl!("font-reset-btn"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-appearance-import"), Some(tl!("item-appearance-import-sub")));
            self.appearance_import_btn.render_text(ui, rr, t, tl!("item-appearance-import-btn"), 0.5, true);
        }
        item! {
            render_title(ui, tl!("item-appearance-reset"), None);
            self.appearance_reset_btn.render_text(ui, rr, t, tl!("font-reset-btn"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-font"), Some(tl!("item-font-sub")));
            self.font_btn.render_text(ui, rr, t, tl!("import-font"), 0.5, self.has_custom_font);
        }
        item! {
            render_title(ui, tl!("item-font-reset"), Some(tl!("item-font-reset-sub")));
            self.font_reset_btn.render_text(ui, rr, t, tl!("font-reset-btn"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-ui-theme"), Some(tl!("item-ui-theme-sub")));
            self.theme_btn.render(ui, rr, t);
        }

        #[cfg(all(any(target_os = "windows", target_os = "linux"), not(target_env = "ohos")))]
        item! {
            render_title(ui, tl!("item-fullscreen"), None);
            render_switch(ui, rr, t, &mut self.fullscreen_btn, config.fullscreen_mode);
        }

        #[cfg(not(feature = "hykb"))]
        item! {
            render_title(ui, tl!("item-offline"), Some(tl!("item-offline-sub")));
            render_switch(ui, rr, t, &mut self.offline_btn, config.offline_mode);
        }
        item! {
            render_title(ui, tl!("item-server-status"), Some(tl!("item-server-status-sub")));
            self.server_status_btn.render_text(ui, rr, t, tl!("check-status"), 0.5, true);
        }
        item! {
            render_title(ui, tl!("item-api-url"), Some(tl!("item-api-url-sub")));
            // 留空时显示实际生效的官方地址，让用户知道当前用的是哪个。
            let shown = if config.api_url.is_empty() {
                Cow::Borrowed(crate::client::DEFAULT_API_URL)
            } else {
                Cow::Owned(config.api_url.clone())
            };
            self.api_url_btn.render_text(ui, rr, t, shown, 0.4, false);
        }
        item! {
            render_title(ui, tl!("item-web-url"), Some(tl!("item-web-url-sub")));
            let shown = if config.web_url.is_empty() {
                Cow::Borrowed(crate::client::DEFAULT_WEB_URL)
            } else {
                Cow::Owned(config.web_url.clone())
            };
            self.web_url_btn.render_text(ui, rr, t, shown, 0.4, false);
        }
        item! {
            render_title(ui, tl!("item-status-url"), Some(tl!("item-status-url-sub")));
            let shown = if config.status_url.is_empty() {
                Cow::Borrowed(crate::client::DEFAULT_STATUS_URL)
            } else {
                Cow::Owned(config.status_url.clone())
            };
            self.status_url_btn.render_text(ui, rr, t, shown, 0.4, false);
        }
        item! {
            render_title(ui, tl!("item-clear-cache"), Some(if let Some(size) = self.cache_size {
                Cow::Owned(tl!("item-cache-size", "size" => ByteSize(size).to_string()))
            } else {
                tl!("item-cache-size-loading")
            }));
            self.cache_btn.render_text(ui, rr, t, tl!("item-clear-cache-btn"), 0.5, true);
        }
        #[cfg(target_os = "android")]
        item! {
            render_title(ui, tl!("item-android-logs"), Some(tl!("item-android-logs-sub")));
        }
        ui.dy(0.04);
        h += 0.04;
        item! {
            render_title(ui, tl!("item-insecure"), Some(tl!("item-insecure-sub")));
            render_switch(ui, rr, t, &mut self.insecure_btn, data.accept_invalid_cert);
        }
        item! {
            render_title(ui, tl!("item-enable-anys"), Some(tl!("item-enable-anys-sub")));
            render_switch(ui, rr, t, &mut self.enable_anys_btn, data.enable_anys);
        }
        item! {
            render_title(ui, tl!("item-anys-gateway"), Some(tl!("item-anys-gateway-sub")));
            self.anys_gateway_btn.render_text(ui, rr, t, &data.anys_gateway, 0.4, false);
        }
        item! {
            render_title(ui, tl!("item-blacklist"), Some(tl!("item-blacklist-sub")));
            self.blacklist_btn.render_text(ui, rr, t, tl!("item-blacklist-open"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-hud"), Some(tl!("item-hud-sub")));
            self.hud_btn.render_text(ui, rr, t, tl!("item-hud-open"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-transfer"), Some(tl!("item-transfer-sub")));
            self.transfer_btn.render_text(ui, rr, t, tl!("transfer-open"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-backup"), Some(tl!("item-backup-sub")));
            self.backup_btn.render_text(ui, rr, t, tl!("backup-open"), 0.5, false);
        }
        item! {
            render_title(ui, tl!("plugins-settings"), Some(tl!("plugins-settings-sub")));
            self.plugins_btn.render_text(ui, rr, t, tl!("judgement-open"), 0.42, false);
        }
        item! {
            render_title(ui, tl!("item-reset-settings"), Some(tl!("item-reset-settings-sub")));
            self.reset_settings_btn.render_text(ui, rr, t, tl!("item-reset-settings-btn"), 0.5, false);
        }
        self.lang_btn.render_top(ui, t, 1.);
        self.theme_btn.render_top(ui, t, 1.);
        (w, h)
    }
}

struct AudioList {
    adjust_btn: DRectButton,
    music_slider: Slider,
    sfx_slider: Slider,
    bgm_slider: Slider,
    cali_btn: DRectButton,
    #[cfg(not(target_os = "android"))]
    preferred_sample_rate_btn: DRectButton,
    #[cfg(not(target_os = "android"))]
    audio_buffer_size_btn: DRectButton,
    cali_task: LocalTask<Result<OffsetPage>>,
    next_page: Option<NextPage>,
}

impl AudioList {
    pub fn new() -> Self {
        Self {
            adjust_btn: DRectButton::new(),
            music_slider: Slider::new(0.0..2.0, 0.05),
            sfx_slider: Slider::new(0.0..2.0, 0.05),
            bgm_slider: Slider::new(0.0..2.0, 0.05),
            cali_btn: DRectButton::new(),
            #[cfg(not(target_os = "android"))]
            preferred_sample_rate_btn: DRectButton::new(),
            #[cfg(not(target_os = "android"))]
            audio_buffer_size_btn: DRectButton::new(),

            cali_task: None,
            next_page: None,
        }
    }

    pub fn top_touch(&mut self, _touch: &Touch, _t: f32) -> bool {
        false
    }

    pub fn touch(&mut self, touch: &Touch, t: f32) -> Result<Option<bool>> {
        let data = get_data_mut();
        let config = &mut data.config;
        if self.adjust_btn.touch(touch, t) {
            config.adjust_time ^= true;
            return Ok(Some(true));
        }
        if let wt @ Some(_) = self.music_slider.touch(touch, t, &mut config.volume_music) {
            return Ok(wt);
        }
        if let wt @ Some(_) = self.sfx_slider.touch(touch, t, &mut config.volume_sfx) {
            UI_SFX_VOLUME.store(config.volume_sfx.to_bits(), Ordering::Relaxed);
            return Ok(wt);
        }
        let old = config.volume_bgm;
        if let wt @ Some(_) = self.bgm_slider.touch(touch, t, &mut config.volume_bgm) {
            if (config.volume_bgm - old).abs() > 0.001 {
                BGM_VOLUME_UPDATED.store(true, Ordering::Relaxed);
            }
            return Ok(wt);
        }
        if self.cali_btn.touch(touch, t) {
            self.cali_task = Some(Box::pin(OffsetPage::new()));
            return Ok(Some(false));
        }
        #[cfg(not(target_os = "android"))]
        if self.preferred_sample_rate_btn.touch(touch, t) {
            let options = [None, Some(44100), Some(48000), Some(88200), Some(96000), Some(192000)];
            let current = config.preferred_sample_rate;
            let selected = options.iter().position(|&r| r == current).unwrap_or(0);
            config.preferred_sample_rate = options[(selected + 1) % options.len()];
            return Ok(Some(true));
        }
        #[cfg(not(target_os = "android"))]
        if self.audio_buffer_size_btn.touch(touch, t) {
            let options = [None, Some(128), Some(256), Some(512), Some(1024)];
            let selected = options.iter().position(|&size| size == config.audio_buffer_size).unwrap_or(0);
            config.audio_buffer_size = options[(selected + 1) % options.len()];
            return Ok(Some(true));
        }
        Ok(None)
    }

    pub fn update(&mut self, _t: f32) -> Result<bool> {
        if let Some(task) = &mut self.cali_task {
            if let Some(res) = poll_future(task.as_mut()) {
                match res {
                    Err(err) => show_error(err.context(tl!("load-cali-failed"))),
                    Ok(page) => {
                        self.next_page = Some(NextPage::Overlay(Box::new(page)));
                    }
                }
                self.cali_task = None;
            }
        }
        Ok(false)
    }

    pub fn render(&mut self, ui: &mut Ui, r: Rect, t: f32) -> (f32, f32) {
        let w = r.w;
        let mut h = 0.;
        macro_rules! item {
            ($($b:tt)*) => { render_setting_row!(ui, h, (w - 0.48).min(1.2); $($b)*) };
        }
        let rr = right_rect(w);

        let data = get_data();
        let config = &data.config;
        item! {
            render_title(ui, tl!("item-adjust"), Some(tl!("item-adjust-sub")));
            render_switch(ui, rr, t, &mut self.adjust_btn, config.adjust_time);
        }
        item! {
            render_title(ui, tl!("item-music"), None);
            self.music_slider.render(ui, rr, t, config.volume_music, format!("{:.2}", config.volume_music));
        }
        item! {
            render_title(ui, tl!("item-sfx"), None);
            self.sfx_slider.render(ui, rr, t, config.volume_sfx, format!("{:.2}", config.volume_sfx));
        }
        item! {
            render_title(ui, tl!("item-bgm"), None);
            self.bgm_slider.render(ui, rr, t, config.volume_bgm, format!("{:.2}", config.volume_bgm));
        }
        item! {
            render_title(ui, tl!("item-cali"), None);
            self.cali_btn.render_text(ui, rr, t, format!("{:.0}ms", config.offset * 1000.), 0.5, true);
        }
        #[cfg(not(target_os = "android"))]
        item! {
            render_title(ui, tl!("item-preferred-sample-rate"), None);
            let text = if let Some(rate) = config.preferred_sample_rate {
                format!("{} Hz", rate)
            } else {
                tl!("preferred-sample-rate-default").to_string()
            };
            self.preferred_sample_rate_btn.render_text(ui, rr, t, text, 0.5, false);
        }
        #[cfg(not(target_os = "android"))]
        item! {
            render_title(ui, tl!("item-audio-buffer-size"), None);
            let text = match config.audio_buffer_size {
                Some(size) => size.to_string(),
                None => tl!("preferred-sample-rate-default").to_string(),
            };
            self.audio_buffer_size_btn.render_text(ui, rr, t, text, 0.5, false);
        }
        (w, h)
    }

    pub fn next_page(&mut self) -> Option<NextPage> {
        self.next_page.take()
    }
}

struct ChartList {
    show_acc_btn: DRectButton,
    /// 显示「剩余音符全 Perfect 时的最高准确率」。
    show_max_acc_btn: DRectButton,
    show_judgement_details_btn: DRectButton,
    show_perfect_combo_btn: DRectButton,
    ap_fc_indicator_btn: DRectButton,
    show_avg_fps_btn: DRectButton,
    dc_pause_btn: DRectButton,
    dhint_btn: DRectButton,
    use_keyboard_btn: DRectButton,
    speed_slider: Slider,
    size_slider: Slider,
    /// 谱面流速：只等比缩放音符的视觉流速，音乐与音调不变。
    flow_speed_slider: Slider,
    /// 上/下隐强度：音符出现/消失的高度，0 为官方表现。
    fade_strength_slider: Slider,
    background_blur_slider: Slider,
    /// 「自定义游玩宽高比」开关。
    custom_aspect_btn: DRectButton,
    /// 打开游玩宽高比输入框。
    aspect_btn: DRectButton,
    /// 局内判定偏移条开关。
    offset_indicator_btn: DRectButton,
    timing_offset_btn: DRectButton,
    early_late_btn: DRectButton,
    pass_rate_btn: DRectButton,
    early_late_position_btn: DRectButton,
    hp_mode_btn: DRectButton,
    hp_disable_healing_btn: DRectButton,
    hp_failure_btn: DRectButton,
    hp_amount_slider: Slider,
    hp_width_slider: Slider,
    hp_height_slider: Slider,
    hp_capacity_slider: Slider,
    hp_color_btn: DRectButton,
    /// Phira Pro：失误回溯。
    rewind_btn: DRectButton,
    rewind_trigger_btn: DRectButton,
    rewind_seconds_slider: Slider,
    rewind_delay_slider: Slider,
    rewind_invincible_slider: Slider,
    rewind_limit_slider: Slider,
    combo_text_btn: DRectButton,
    judge_chart_btn: DRectButton,
    judgement_btn: DRectButton,
    replays_btn: DRectButton,
    history_btn: DRectButton,
    next_page: Option<NextPage>,
}

impl ChartList {
    pub fn new() -> Self {
        Self {
            show_acc_btn: DRectButton::new(),
            show_max_acc_btn: DRectButton::new(),
            show_judgement_details_btn: DRectButton::new(),
            show_perfect_combo_btn: DRectButton::new(),
            ap_fc_indicator_btn: DRectButton::new(),
            show_avg_fps_btn: DRectButton::new(),
            dc_pause_btn: DRectButton::new(),
            dhint_btn: DRectButton::new(),
            use_keyboard_btn: DRectButton::new(),
            speed_slider: Slider::new(if cfg!(flash) { 1.0..2.0 } else { 0.5..2.0 }, 0.01),
            size_slider: Slider::new(0.8..1.2, 0.005),
            flow_speed_slider: Slider::new(0.5..4.0, 0.01),
            fade_strength_slider: Slider::new(0.0..1.0, 0.05),
            background_blur_slider: Slider::new(0.0..1.0, 0.01),
            custom_aspect_btn: DRectButton::new(),
            aspect_btn: DRectButton::new(),
            offset_indicator_btn: DRectButton::new(),
            timing_offset_btn: DRectButton::new(),
            early_late_btn: DRectButton::new(),
            pass_rate_btn: DRectButton::new(),
            early_late_position_btn: DRectButton::new(),
            hp_mode_btn: DRectButton::new(),
            hp_disable_healing_btn: DRectButton::new(),
            hp_failure_btn: DRectButton::new(),
            hp_amount_slider: Slider::new(Config::MIN_HP_DAMAGE..Config::MAX_HP_DAMAGE, 0.1),
            hp_width_slider: Slider::new(0.1..1.0, 0.01),
            hp_height_slider: Slider::new(0.5..3.0, 0.1),
            hp_capacity_slider: Slider::new(Config::MIN_HP_CAPACITY as f32..Config::MAX_HP_CAPACITY as f32, 1.),
            hp_color_btn: DRectButton::new(),
            rewind_btn: DRectButton::new(),
            rewind_trigger_btn: DRectButton::new(),
            rewind_seconds_slider: Slider::new(Config::MIN_REWIND_SECONDS..Config::MAX_REWIND_SECONDS, 0.5),
            rewind_delay_slider: Slider::new(0.0..Config::MAX_REWIND_DELAY, 0.5),
            rewind_invincible_slider: Slider::new(0.0..Config::MAX_REWIND_INVINCIBLE, 0.5),
            rewind_limit_slider: Slider::new(0.0..Config::MAX_REWIND_LIMIT as f32, 1.),
            combo_text_btn: DRectButton::new(),
            judge_chart_btn: DRectButton::new(),
            judgement_btn: DRectButton::new(),
            replays_btn: DRectButton::new(),
            history_btn: DRectButton::new(),
            next_page: None,
        }
    }

    pub fn top_touch(&mut self, _touch: &Touch, _t: f32) -> bool {
        false
    }

    pub fn touch(&mut self, touch: &Touch, t: f32) -> Result<Option<bool>> {
        let data = get_data_mut();
        let config = &mut data.config;
        if self.show_acc_btn.touch(touch, t) {
            config.show_acc ^= true;
            return Ok(Some(true));
        }
        if self.show_max_acc_btn.touch(touch, t) {
            config.show_max_acc ^= true;
            return Ok(Some(true));
        }
        if self.show_judgement_details_btn.touch(touch, t) {
            config.show_judgement_details ^= true;
            return Ok(Some(true));
        }
        if self.show_perfect_combo_btn.touch(touch, t) {
            config.show_perfect_combo ^= true;
            return Ok(Some(true));
        }
        if self.ap_fc_indicator_btn.touch(touch, t) {
            config.ap_fc_indicator ^= true;
            return Ok(Some(true));
        }
        if self.show_avg_fps_btn.touch(touch, t) {
            config.show_avg_fps ^= true;
            return Ok(Some(true));
        }
        if self.dc_pause_btn.touch(touch, t) {
            config.double_click_to_pause ^= true;
            return Ok(Some(true));
        }
        if self.dhint_btn.touch(touch, t) {
            config.double_hint ^= true;
            return Ok(Some(true));
        }
        // Phira Pro Flash（轻量版）：不提供键盘模式。
        if !cfg!(flash) && self.use_keyboard_btn.touch(touch, t) {
            config.use_keyboard ^= true;
            return Ok(Some(true));
        }
        if let wt @ Some(_) = self.speed_slider.touch(touch, t, &mut config.speed) {
            if wt == Some(true) {
                config.practice_overrides.speed = None;
            }
            return Ok(wt);
        }
        if let wt @ Some(_) = self.flow_speed_slider.touch(touch, t, &mut config.flow_speed) {
            if wt == Some(true) {
                config.practice_overrides.flow_speed = None;
            }
            return Ok(wt);
        }
        if let wt @ Some(_) = self.fade_strength_slider.touch(touch, t, &mut config.fade_strength) {
            if wt == Some(true) {
                config.practice_overrides.fade_strength = None;
            }
            return Ok(wt);
        }
        if let wt @ Some(_) = self.background_blur_slider.touch(touch, t, &mut config.gameplay_background_blur) {
            return Ok(wt);
        }
        // 自定义游玩宽高比：开关直接切换「覆盖 / 跟随谱面」，数值行打开输入框。
        if self.custom_aspect_btn.touch(touch, t) {
            config.aspect_ratio = if config.aspect_ratio.is_some() { None } else { Some(16. / 9.) };
            return Ok(Some(true));
        }
        if let Some(cur) = config.aspect_ratio {
            if self.aspect_btn.touch(touch, t) {
                request_input("aspect_ratio", InputBox::new().default_text(prpr::format_aspect_ratio(cur)));
                return Ok(Some(true));
            }
        }
        if self.offset_indicator_btn.touch(touch, t) {
            config.offset_indicator ^= true;
            return Ok(Some(true));
        }
        if self.timing_offset_btn.touch(touch, t) {
            config.show_timing_offset ^= true;
            return Ok(Some(true));
        }
        if self.early_late_btn.touch(touch, t) {
            config.show_early_late ^= true;
            return Ok(Some(true));
        }
        if self.pass_rate_btn.touch(touch, t) {
            config.show_pass_rate ^= true;
            return Ok(Some(true));
        }
        if config.show_early_late && self.early_late_position_btn.touch(touch, t) {
            config.early_late_position = if config.early_late_position == 0 { 1 } else { 0 };
            return Ok(Some(true));
        }
        if let wt @ Some(_) = self.size_slider.touch(touch, t, &mut config.note_scale) {
            if wt == Some(true) {
                config.practice_overrides.note_scale = None;
            }
            return Ok(wt);
        }
        if !cfg!(flash) && self.judgement_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(JudgementPage::new())));
            return Ok(Some(false));
        }
        if self.replays_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(super::replays::ReplayManager::new(None, false))));
            return Ok(Some(false));
        }
        if self.combo_text_btn.touch(touch, t) {
            request_input("combo_text", InputBox::new().default_text(&config.combo_text));
            return Ok(Some(true));
        }
        if self.judge_chart_btn.touch(touch, t) {
            config.ending_judge_chart ^= true;
            return Ok(Some(true));
        }
        let mut hp_capacity = config.hp_capacity() as f32;
        if let Some(changed) = self.hp_capacity_slider.touch(touch, t, &mut hp_capacity) {
            if changed {
                config.set_hp_capacity(hp_capacity as u32);
            }
            return Ok(Some(changed));
        }
        if self.hp_color_btn.touch(touch, t) {
            config.hp_color = config.hp_color.next();
            return Ok(Some(true));
        }
        if self.history_btn.touch(touch, t) {
            self.next_page = Some(NextPage::Overlay(Box::new(HistoryPage::new())));
            return Ok(Some(true));
        }
        if self.hp_mode_btn.touch(touch, t) {
            config.hp_mode ^= true;
            return Ok(Some(true));
        }
        if self.hp_disable_healing_btn.touch(touch, t) {
            config.hp_disable_healing ^= true;
            return Ok(Some(true));
        }
        if self.hp_failure_btn.touch(touch, t) {
            config.hp_failure_effect = match config.hp_failure_effect {
                HealthFailureEffect::RedFlash => HealthFailureEffect::Slowdown,
                HealthFailureEffect::Slowdown => HealthFailureEffect::RedFlash,
            };
            return Ok(Some(true));
        }
        if let wt @ Some(_) = self.hp_amount_slider.touch(touch, t, &mut config.hp_amount) {
            return Ok(wt);
        }
        if let wt @ Some(_) = self.hp_width_slider.touch(touch, t, &mut config.hp_width) {
            return Ok(wt);
        }
        if let wt @ Some(_) = self.hp_height_slider.touch(touch, t, &mut config.hp_height) {
            return Ok(wt);
        }
        if self.rewind_btn.touch(touch, t) {
            config.rewind_enabled ^= true;
            return Ok(Some(true));
        }
        if config.rewind_enabled {
            if self.rewind_trigger_btn.touch(touch, t) {
                config.rewind_trigger = (config.rewind_mode() + 1) % 3;
                return Ok(Some(true));
            }
            if let wt @ Some(_) = self.rewind_seconds_slider.touch(touch, t, &mut config.rewind_seconds) {
                return Ok(wt);
            }
            if let wt @ Some(_) = self.rewind_delay_slider.touch(touch, t, &mut config.rewind_delay) {
                return Ok(wt);
            }
            if let wt @ Some(_) = self.rewind_invincible_slider.touch(touch, t, &mut config.rewind_invincible) {
                return Ok(wt);
            }
            let mut limit = config.rewind_limit.min(Config::MAX_REWIND_LIMIT) as f32;
            if let Some(changed) = self.rewind_limit_slider.touch(touch, t, &mut limit) {
                if changed {
                    config.rewind_limit = limit.round().clamp(0., Config::MAX_REWIND_LIMIT as f32) as u32;
                }
                return Ok(Some(changed));
            }
        }
        Ok(None)
    }

    pub fn update(&mut self, _t: f32) -> Result<bool> {
        if let Some((id, text)) = take_input() {
            // 连击文字：这一行渲染在「谱面」页，输入处理也必须在这里。
            // 之前放在通用页的 update 里，而 `SettingsPage::update` 只更新**当前选中页**，
            // 于是在谱面页改完的输入会被原样退回、永远不生效（表现为「局内还是 COMBO」）。
            if id == "combo_text" {
                let mut text = text.trim().to_owned();
                if text.chars().count() > 16 {
                    text = text.chars().take(16).collect();
                }
                get_data_mut().config.combo_text = text;
                return Ok(true);
            }
            // 自定义游玩宽高比：接受 `16:9` 或小数两种写法。
            if id == "aspect_ratio" {
                return match prpr::parse_aspect_ratio(&text) {
                    Some(v) => {
                        get_data_mut().config.aspect_ratio = Some(v);
                        Ok(true)
                    }
                    None => {
                        show_error(anyhow::anyhow!(tl!("aspect-invalid").into_owned()));
                        Ok(false)
                    }
                };
            }
            return_input(id, text);
        }
        Ok(false)
    }

    pub fn render(&mut self, ui: &mut Ui, r: Rect, t: f32) -> (f32, f32) {
        let w = r.w;
        let mut h = 0.;
        macro_rules! item {
            ($($b:tt)*) => { render_setting_row!(ui, h, (w - 0.48).min(1.2); $($b)*) };
        }
        let rr = right_rect(w);

        let data = get_data();
        let config = &data.config;
        item! {
            render_title(ui, tl!("item-show-acc"), None);
            render_switch(ui, rr, t, &mut self.show_acc_btn, config.show_acc);
        }
        item! {
            render_title(ui, tl!("item-show-max-acc"), Some(tl!("item-show-max-acc-sub")));
            render_switch(ui, rr, t, &mut self.show_max_acc_btn, config.show_max_acc);
        }
        item! {
            render_title(ui, tl!("item-show-judgement-details"), Some(tl!("item-show-judgement-details-sub")));
            render_switch(ui, rr, t, &mut self.show_judgement_details_btn, config.show_judgement_details);
        }
        item! {
            render_title(ui, tl!("item-show-perfect-combo"), Some(tl!("item-show-perfect-combo-sub")));
            render_switch(ui, rr, t, &mut self.show_perfect_combo_btn, config.show_perfect_combo);
        }
        item! {
            render_title(ui, tl!("item-ap-fc-indicator"), Some(tl!("item-ap-fc-indicator-sub")));
            render_switch(ui, rr, t, &mut self.ap_fc_indicator_btn, config.ap_fc_indicator);
        }
        item! {
            render_title(ui, tl!("item-show-avg-fps"), Some(tl!("item-show-avg-fps-sub")));
            render_switch(ui, rr, t, &mut self.show_avg_fps_btn, config.show_avg_fps);
        }
        item! {
            render_title(ui, tl!("item-dc-pause"), None);
            render_switch(ui, rr, t, &mut self.dc_pause_btn, config.double_click_to_pause);
        }
        item! {
            render_title(ui, tl!("item-dhint"), Some(tl!("item-dhint-sub")));
            render_switch(ui, rr, t, &mut self.dhint_btn, config.double_hint);
        }
        // Phira Pro Flash（轻量版）：不提供键盘模式。
        if !cfg!(flash) {
            item! {
                render_title(ui, tl!("item-use-keyboard"), Some(tl!("item-use-keyboard-sub")));
                render_switch(ui, rr, t, &mut self.use_keyboard_btn, config.use_keyboard);
            }
        }
        item! {
            render_title(ui, tl!("item-speed"), None);
            self.speed_slider.render(ui, rr, t, config.speed, format!("{:.2}", config.speed));
        }
        item! {
            render_title(ui, tl!("item-flow-speed"), Some(tl!("item-flow-speed-sub")));
            self.flow_speed_slider.render(ui, rr, t, config.flow_speed, format!("{:.2}x", config.flow_speed));
        }
        item! {
            render_title(ui, tl!("item-fade-strength"), Some(tl!("item-fade-strength-sub")));
            let label = if config.fade_strength <= 0. {
                tl!("aspect-official").into_owned()
            } else {
                format!("{:.0}%", config.fade_strength * 100.)
            };
            self.fade_strength_slider.render(ui, rr, t, config.fade_strength, label);
        }
        item! {
            render_title(ui, tl!("item-note-size"), None);
            self.size_slider.render(ui, rr, t, config.note_scale, format!("{:.3}", config.note_scale));
        }
        item! {
            render_title(ui, tl!("item-gameplay-background-blur"), None);
            self.background_blur_slider.render(ui, rr, t, config.gameplay_background_blur, format!("{:.2}", config.gameplay_background_blur));
        }
        item! {
            render_title(ui, tl!("item-custom-aspect"), Some(tl!("item-custom-aspect-sub")));
            render_switch(ui, rr, t, &mut self.custom_aspect_btn, config.aspect_ratio.is_some());
        }
        if let Some(cur) = config.aspect_ratio {
            item! {
                render_title(ui, tl!("item-aspect-ratio"), Some(tl!("item-aspect-ratio-sub")));
                self.aspect_btn
                    .render_text(ui, rr, t, prpr::format_aspect_ratio(cur), 0.5, false);
            }
        }
        item! {
            render_title(ui, tl!("item-offset-indicator"), Some(tl!("item-offset-indicator-sub")));
            render_switch(ui, rr, t, &mut self.offset_indicator_btn, config.offset_indicator);
        }
        item! {
            render_title(ui, tl!("item-timing-offset"), Some(tl!("item-timing-offset-sub")));
            render_switch(ui, rr, t, &mut self.timing_offset_btn, config.show_timing_offset);
        }
        item! {
            render_title(ui, tl!("item-early-late"), Some(tl!("item-early-late-sub")));
            render_switch(ui, rr, t, &mut self.early_late_btn, config.show_early_late);
        }
        item! {
            render_title(ui, tl!("item-pass-rate"), Some(tl!("item-pass-rate-sub")));
            render_switch(ui, rr, t, &mut self.pass_rate_btn, config.show_pass_rate);
        }
        if config.show_early_late {
            item! {
                render_title(ui, tl!("item-early-late-position"), None);
                self.early_late_position_btn.render_text(ui, rr, t,
                    tl!(if config.early_late_position == 1 { "item-early-late-bottom" } else { "item-early-late-indicator" }), 0.38, false);
            }
        }
        if !cfg!(flash) {
            item! {
                render_title(ui, tl!("judgement-settings"), Some(tl!("judgement-settings-sub")));
                self.judgement_btn.render_text(ui, rr, t, tl!("judgement-open"), 0.42, false);
            }
        }
        item! {
            render_title(ui, tl!("replays-settings"), Some(tl!("replays-settings-sub")));
            self.replays_btn.render_text(ui, rr, t, tl!("judgement-open"), 0.42, false);
        }
        h += 0.04;
        item! {
            render_title(ui, tl!("item-hp-mode"), Some(tl!("item-hp-mode-sub")));
            render_switch(ui, rr, t, &mut self.hp_mode_btn, config.hp_mode);
        }
        item! {
            render_title(ui, tl!("item-hp-disable-healing"), Some(tl!("item-hp-disable-healing-sub")));
            render_switch(ui, rr, t, &mut self.hp_disable_healing_btn, config.hp_disable_healing);
        }
        item! {
            render_title(ui, tl!("item-hp-failure-effect"), None);
            let label = match config.hp_failure_effect {
                HealthFailureEffect::RedFlash => tl!("hp-failure-red-flash"),
                HealthFailureEffect::Slowdown => tl!("hp-failure-slowdown"),
            };
            self.hp_failure_btn.render_text(ui, rr, t, label, 0.46, false);
        }
        item! {
            render_title(ui, tl!("item-hp-capacity"), None);
            let capacity = config.hp_capacity();
            self.hp_capacity_slider.render(ui, rr, t, capacity as f32, capacity.to_string());
        }
        item! {
            render_title(ui, tl!("item-hp-amount"), None);
            let damage = config.hp_damage();
            self.hp_amount_slider.render(ui, rr, t, damage, format!("{damage:.1}x"));
        }
        item! {
            render_title(ui, tl!("item-hp-width"), None);
            self.hp_width_slider.render(ui, rr, t, config.hp_width, format!("{:.2}", config.hp_width));
        }
        item! {
            render_title(ui, tl!("item-hp-height"), None);
            self.hp_height_slider.render(ui, rr, t, config.hp_height, format!("{:.1}x", config.hp_height));
        }
        h += 0.04;
        item! {
            render_title(ui, tl!("item-rewind"), Some(tl!("item-rewind-sub")));
            render_switch(ui, rr, t, &mut self.rewind_btn, config.rewind_enabled);
        }
        if config.rewind_enabled {
            item! {
                render_title(ui, tl!("item-rewind-trigger"), Some(tl!("item-rewind-trigger-sub")));
                let label = match config.rewind_mode() {
                    0 => tl!("rewind-trigger-death"),
                    1 => tl!("rewind-trigger-bad"),
                    _ => tl!("rewind-trigger-non-perfect"),
                };
                self.rewind_trigger_btn.render_text(ui, rr, t, label, 0.42, false);
            }
            item! {
                render_title(ui, tl!("item-rewind-seconds"), None);
                self.rewind_seconds_slider
                    .render(ui, rr, t, config.rewind_seconds, format!("{:.1}s", config.rewind_window()));
            }
            item! {
                render_title(ui, tl!("item-rewind-delay"), Some(tl!("item-rewind-delay-sub")));
                self.rewind_delay_slider
                    .render(ui, rr, t, config.rewind_delay, format!("{:.1}s", config.rewind_delay_time()));
            }
            item! {
                render_title(ui, tl!("item-rewind-invincible"), None);
                self.rewind_invincible_slider
                    .render(ui, rr, t, config.rewind_invincible, format!("{:.1}s", config.rewind_shield()));
            }
            item! {
                render_title(ui, tl!("item-rewind-limit"), Some(tl!("item-rewind-limit-sub")));
                let limit = config.rewind_limit.min(Config::MAX_REWIND_LIMIT);
                let label = if limit == 0 {
                    tl!("rewind-limit-unlimited").into_owned()
                } else {
                    limit.to_string()
                };
                self.rewind_limit_slider
                    .render(ui, rr, t, limit as f32, label);
            }
        }
        h += 0.04;
        item! {
            render_title(ui, tl!("item-combo-text"), Some(tl!("item-combo-text-sub")));
            let label = if config.combo_text.is_empty() {
                tl!("combo-text-default").into_owned()
            } else {
                config.combo_text.clone()
            };
            self.combo_text_btn.render_text(ui, rr, t, label, 0.5, false);
        }
        item! {
            render_title(ui, tl!("item-judge-chart"), Some(tl!("item-judge-chart-sub")));
            render_switch(ui, rr, t, &mut self.judge_chart_btn, config.ending_judge_chart);
        }
        item! {
            render_title(ui, tl!("item-hp-color"), None);
            // 按钮本体只画底衬，色块由上面覆一层填充色表示当前颜色。
            self.hp_color_btn.render_text(ui, rr, t, "", 0.5, false);
            let (cr, cg, cb) = config.hp_color.rgb();
            // feather 正数向外扩、负数才向内收；这里要的是按钮内的一小块色块预览。
            ui.fill_rect(rr.feather(-0.012), Color::new(cr, cg, cb, 0.95));
        }
        h += 0.04;
        item! {
            render_title(ui, tl!("item-history"), Some(tl!("item-history-sub")));
            self.history_btn.render_text(ui, rr, t, tl!("item-history-open"), 0.5, false);
        }
        (w, h)
    }
}

impl ChartList {
    pub fn next_page(&mut self) -> Option<NextPage> {
        self.next_page.take()
    }
}

fn export_metadata() -> String {
    format!(
        "Phira {}\nos={} arch={}\ntime={}\nexport=manual\n",
        env!("VERSION_STRING"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        chrono::Local::now().to_rfc3339(),
    )
}

fn export_logs(config: ExportConfig, manager: Option<Arc<LogManager>>) -> Result<()> {
    let metadata = export_metadata();
    let result = manager
        .ok_or_else(|| anyhow!("log manager is unavailable"))
        .and_then(|manager| manager.write_zip(config.file, &metadata).map_err(Into::into));
    if result.is_err() {
        if let Err(error) = (config.deleter)() {
            tracing::warn!("failed to delete incomplete log export: {error}");
        }
    }
    result
}

struct DebugList {
    tools: [DRectButton; 4],
    next_page: Option<NextPage>,
    sections: [DRectButton; 3],
    section_open: [bool; 3],
    chart_debug_btn: DRectButton,
    chart_debug_line_btn: DRectButton,
    chart_debug_note_btn: DRectButton,
    legacy_hold_btn: DRectButton,
    experimental_profile_btn: DRectButton,
    #[cfg(target_os = "android")]
    rpen_software_btn: DRectButton,
    touch_debug_btn: DRectButton,
    touch_color_btn: DRectButton,
    touch_color_reset: DRectButton,
    picker: Option<ColorPicker>,
    dirty: bool,
    touch_alpha_slider: Slider,
    touch_size_slider: Slider,
    show_fps_btn: DRectButton,
    fps_position_btn: DRectButton,
    log_storage_btn: ChooseButton,
    export_logs_btn: DRectButton,
    export_requested: bool,
    /// Give-up time (game time) for the async platform file picker.
    export_deadline: f32,
    /// Set on page resume while an export is pending; the pickers report no
    /// cancellation, so an empty export slot at that point means cancelled.
    picker_resumed: bool,
    export_task: Option<mpsc::Receiver<Result<()>>>,
}

/// Backstop for pickers that never pause the app (split screen): give the
/// export lock up after a bounded wait.
const EXPORT_PICKER_TIMEOUT: f32 = 300.;

impl DebugList {
    pub fn new() -> Self {
        Self {
            tools: std::array::from_fn(|_| DRectButton::new()),
            next_page: None,
            sections: std::array::from_fn(|_| DRectButton::new()),
            section_open: [true; 3],
            chart_debug_btn: DRectButton::new(),
            chart_debug_line_btn: DRectButton::new(),
            chart_debug_note_btn: DRectButton::new(),
            legacy_hold_btn: DRectButton::new(),
            experimental_profile_btn: DRectButton::new(),
            #[cfg(target_os = "android")]
            rpen_software_btn: DRectButton::new(),
            touch_debug_btn: DRectButton::new(),
            touch_color_btn: DRectButton::new(),
            touch_color_reset: DRectButton::new(),
            picker: None,
            dirty: false,
            touch_alpha_slider: Slider::new(0.05..1.0, 0.05),
            touch_size_slider: Slider::new(0.01..0.15, 0.005),
            show_fps_btn: DRectButton::new(),
            fps_position_btn: DRectButton::new(),
            log_storage_btn: ChooseButton::new()
                .with_options(LOG_STORAGE_LIMITS_MIB.iter().map(|mib| format!("{mib} MiB")).collect())
                .with_selected(
                    LOG_STORAGE_LIMITS_MIB
                        .iter()
                        .position(|&mib| mib == get_data().config.log_storage_mib())
                        .unwrap(),
                )
                .with_compact_popup(),
            export_logs_btn: DRectButton::new(),
            export_requested: false,
            export_deadline: 0.,
            picker_resumed: false,
            export_task: None,
        }
    }

    /// True while a log export is waiting for the (async, platform) file
    /// picker or compressing in the background thread.
    pub fn export_busy(&self) -> bool {
        self.export_requested || self.export_task.is_some()
    }

    pub fn on_page_resume(&mut self) {
        if self.export_requested {
            self.picker_resumed = true;
        }
    }

    pub fn top_touch(&mut self, _touch: &Touch, _t: f32) -> bool {
        if let Some(picker) = &mut self.picker {
            if let Some(action) = picker.touch(_touch, _t) {
                if let ColorAction::Apply(Some(color)) = action {
                    get_data_mut().config.touch_point_color = color;
                    self.dirty = true;
                }
                self.picker = None;
            }
            return true;
        }
        self.log_storage_btn.top_touch(_touch, _t)
    }

    pub fn touch(&mut self, touch: &Touch, t: f32) -> Result<Option<bool>> {
        for (i, b) in self.tools.iter_mut().enumerate() {
            if b.touch(touch, t) {
                self.next_page = Some(match i {
                    0 => NextPage::Overlay(Box::new(crate::page::tools::ToolsPage::new())),
                    1 => NextPage::Overlay(Box::new(crate::page::RenderPage::new())),
                    2 => NextPage::Overlay(Box::new(crate::editor::EditorPage::new())),
                    _ => NextPage::Overlay(Box::new(super::hotkeys::HotkeyPage::new())),
                });
                return Ok(Some(false));
            }
        }
        for (index, button) in self.sections.iter_mut().enumerate() {
            if button.touch(touch, t) {
                self.section_open[index] ^= true;
                return Ok(Some(false));
            }
        }
        if self.log_storage_btn.touch(touch, t) {
            return Ok(Some(false));
        }
        if self.export_logs_btn.touch(touch, t) {
            let name = format!("phira-logs-{}.zip", chrono::Local::now().format("%Y%m%d-%H%M%S"));
            self.export_requested = request_export(name);
            self.export_deadline = t + EXPORT_PICKER_TIMEOUT;
            return Ok(Some(false));
        }
        let data = get_data_mut();
        let config = &mut data.config;
        if self.section_open[0] && self.chart_debug_btn.touch(touch, t) {
            config.chart_debug ^= true;
            config.practice_overrides.chart_debug = None;
            return Ok(Some(true));
        }
        if self.section_open[0] && self.chart_debug_line_btn.touch(touch, t) {
            config.chart_debug_line ^= true;
            config.practice_overrides.chart_debug_line = None;
            return Ok(Some(true));
        }
        if self.section_open[0] && self.chart_debug_note_btn.touch(touch, t) {
            config.chart_debug_note ^= true;
            config.practice_overrides.chart_debug_note = None;
            return Ok(Some(true));
        }
        if self.section_open[0] && self.legacy_hold_btn.touch(touch, t) {
            config.legacy_hold_rendering ^= true;
            return Ok(Some(true));
        }
        if self.section_open[0] && self.experimental_profile_btn.touch(touch, t) {
            config.experimental_profile ^= true;
            return Ok(Some(true));
        }
        #[cfg(target_os = "android")]
        if self.section_open[0] && self.rpen_software_btn.touch(touch, t) {
            config.rpen_software_rendering ^= true;
            return Ok(Some(true));
        }
        if self.section_open[1] && self.fps_position_btn.touch(touch, t) {
            config.fps_position = (config.fps_position.min(5) + 1) % 6;
            prpr::ui::FPS_POSITION.store(config.fps_position as u32, Ordering::Relaxed);
            return Ok(Some(true));
        }
        if self.section_open[1] && self.show_fps_btn.touch(touch, t) {
            config.show_fps ^= true;
            // 帧率由 prpr 的全局覆盖层绘制，这里同步开关。
            prpr::ui::SHOW_FPS.store(config.show_fps, Ordering::Relaxed);
            return Ok(Some(true));
        }
        if self.section_open[2] && self.touch_debug_btn.touch(touch, t) {
            config.touch_debug ^= true;
            return Ok(Some(true));
        }
        if self.section_open[2] && self.touch_color_btn.touch(touch, t) {
            self.picker = Some(ColorPicker::new(
                tl!("item-touch-color").into_owned(),
                Some(config.touch_point_color),
                Some(prpr::config::Config::default().touch_point_color),
                0,
            ));
            return Ok(Some(false));
        }
        if self.section_open[2] && self.touch_color_reset.touch(touch, t) {
            config.touch_point_color = prpr::config::Config::default().touch_point_color;
            return Ok(Some(true));
        }
        if let wt @ Some(_) = self.section_open[2]
            .then(|| self.touch_alpha_slider.touch(touch, t, &mut config.touch_point_alpha))
            .flatten()
        {
            return Ok(wt);
        }
        if let wt @ Some(_) = self.section_open[2]
            .then(|| self.touch_size_slider.touch(touch, t, &mut config.touch_point_size))
            .flatten()
        {
            return Ok(wt);
        }
        Ok(None)
    }

    pub fn update(&mut self, t: f32) -> Result<bool> {
        if let Some(picker) = &mut self.picker {
            picker.update();
        }
        self.log_storage_btn.update(t);
        if self.log_storage_btn.changed() {
            let limit = LOG_STORAGE_LIMITS_MIB[self.log_storage_btn.selected()];
            get_data_mut().config.log_storage_mib = limit;
            crate::apply_log_storage_limit(limit);
            return Ok(true);
        }
        let saved = get_data().config.log_storage_mib();
        self.log_storage_btn
            .set_selected(LOG_STORAGE_LIMITS_MIB.iter().position(|&mib| mib == saved).unwrap());
        if std::mem::take(&mut self.dirty) {
            return Ok(true);
        }
        Ok(false)
    }

    fn update_log_export(&mut self, t: f32) {
        if self.picker_resumed {
            self.picker_resumed = false;
            // The pickers report no cancellation. After resuming from the
            // fullscreen picker, an empty slot means it was dismissed without
            // a file (Android delivers the fd before onResume).
            if self.export_requested && !export_pending() {
                self.export_requested = false;
            }
        }
        if self.export_requested {
            if let Some(config) = take_export() {
                self.export_requested = false;
                match config {
                    Ok(config) => {
                        let manager = log::manager();
                        let (tx, rx) = mpsc::sync_channel(1);
                        std::thread::spawn(move || {
                            let _ = tx.send(export_logs(config, manager));
                        });
                        self.export_task = Some(rx);
                    }
                    Err(error) => show_error(anyhow::Error::new(error).context(tl!("log-export-failed"))),
                }
            } else if t > self.export_deadline {
                self.export_requested = false;
            }
        }
        if let Some(task) = &self.export_task {
            match task.try_recv() {
                Ok(result) => {
                    self.export_task = None;
                    match result {
                        Ok(()) => resolve_export(),
                        Err(error) => show_error(error.context(tl!("log-export-failed"))),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.export_task = None;
                    show_error(anyhow!("log export thread disconnected").context(tl!("log-export-failed")));
                }
            }
        }
    }

    pub fn render_top(&mut self, ui: &mut Ui, t: f32) {
        self.log_storage_btn.render_top(ui, t, 1.);
        if let Some(picker) = &mut self.picker {
            picker.render(ui, t);
        }
    }

    pub fn render(&mut self, ui: &mut Ui, r: Rect, t: f32) -> (f32, f32) {
        let w = r.w;
        let mut h = 0.;
        macro_rules! item {
            ($($b:tt)*) => { render_setting_row!(ui, h, (w - 0.48).min(1.2); $($b)*) };
        }
        let rr = right_rect(w);

        for (i, key) in DEBUG_TOOLS.iter().enumerate() {
            render_title(ui, tl!(*key), None, (w - 0.48).min(1.2));
            self.tools[i].render_text(ui, rr, t, tl!("tool-open"), 0.4, false);
            ui.dy(item_row_h());
            h += item_row_h();
        }
        let data = get_data();
        let config = &data.config;
        self.sections[0].render_text(
            ui,
            Rect::new(0.04, 0.005, w - 0.08, 0.085),
            t,
            format!("{}  {}", if self.section_open[0] { "−" } else { "+" }, tl!("practice-debug-display")),
            0.4,
            false,
        );
        ui.dy(0.11);
        h += 0.11;
        if self.section_open[0] {
            item! {
                render_title(ui, tl!("item-chart-debug"), Some(tl!("item-chart-debug-sub")));
                render_switch(ui, rr, t, &mut self.chart_debug_btn, config.chart_debug);
            }
            item! {
                render_title(ui, tl!("item-debug-line"), Some(tl!("item-debug-line-sub")));
                render_switch(ui, rr, t, &mut self.chart_debug_line_btn, config.chart_debug_line);
            }
            item! {
                render_title(ui, tl!("item-debug-note"), Some(tl!("item-debug-note-sub")));
                render_switch(ui, rr, t, &mut self.chart_debug_note_btn, config.chart_debug_note);
            }
            item! {
                render_title(ui, tl!("item-legacy-hold"), Some(tl!("item-legacy-hold-sub")));
                render_switch(ui, rr, t, &mut self.legacy_hold_btn, config.legacy_hold_rendering);
            }
            item! {
                render_title(ui, tl!("item-experimental-profile"), Some(tl!("item-experimental-profile-sub")));
                render_switch(ui, rr, t, &mut self.experimental_profile_btn, config.experimental_profile);
            }
            #[cfg(target_os = "android")]
            item! {
                render_title(ui, tl!("item-rpen-software"), Some(tl!("item-rpen-software-sub")));
                render_switch(ui, rr, t, &mut self.rpen_software_btn, config.rpen_software_rendering);
            }
        }
        self.sections[1].render_text(
            ui,
            Rect::new(0.04, 0.005, w - 0.08, 0.085),
            t,
            format!("{}  {}", if self.section_open[1] { "−" } else { "+" }, tl!("practice-debug-performance")),
            0.4,
            false,
        );
        ui.dy(0.11);
        h += 0.11;
        if self.section_open[1] {
            item! {
                render_title(ui, tl!("item-show-fps"), Some(tl!("item-show-fps-sub")));
                render_switch(ui, rr, t, &mut self.show_fps_btn, config.show_fps);
            }
            item! {
                render_title(ui, tl!("item-fps-position"), None);
                let names = ["fps-top-center", "fps-bottom-center", "fps-top-left", "fps-top-right", "fps-bottom-left", "fps-bottom-right"];
                self.fps_position_btn.render_text(ui, rr, t, tl!(names[config.fps_position.min(5) as usize]), 0.4, false);
            }
        }
        self.sections[2].render_text(
            ui,
            Rect::new(0.04, 0.005, w - 0.08, 0.085),
            t,
            format!("{}  {}", if self.section_open[2] { "−" } else { "+" }, tl!("practice-debug-input")),
            0.4,
            false,
        );
        ui.dy(0.11);
        h += 0.11;
        if self.section_open[2] {
            item! {
                render_title(ui, tl!("item-touch-debug"), Some(tl!("item-touch-debug-sub")));
                render_switch(ui, rr, t, &mut self.touch_debug_btn, config.touch_debug);
            }
            item! {
                render_title(ui, tl!("item-touch-color"), Some(tl!("item-touch-color-sub")));
                let swatch = Rect::new(rr.x - 0.29, rr.y, 0.26, rr.h);
                self.touch_color_btn.render_text(ui, swatch, t, format!("#{:06X}", config.touch_point_color), 0.36, false);
                ui.fill_path(&Rect::new(swatch.x - 0.045, swatch.y + 0.025, 0.03, 0.05).rounded(0.005), Color::from_hex_rgb(config.touch_point_color));
                self.touch_color_reset.render_text(ui, rr, t, tl!("color-reset"), 0.34, false);
            }
            item! {
                render_title(ui, tl!("item-touch-alpha"), None);
                self.touch_alpha_slider
                    .render(ui, rr, t, config.touch_point_alpha, format!("{:.2}", config.touch_point_alpha));
            }
            item! {
                render_title(ui, tl!("item-touch-size"), None);
                self.touch_size_slider
                    .render(ui, rr, t, config.touch_point_size, format!("{:.3}", config.touch_point_size));
            }
        }
        item! {
            render_title(ui, tl!("item-log-storage"), Some(tl!("item-log-storage-sub")));
            self.log_storage_btn.render(ui, rr, t);
        }
        item! {
            render_title(ui, tl!("item-export-logs"), Some(tl!("item-export-logs-sub")));
            self.export_logs_btn.render_text(ui, rr, t, tl!("item-export-logs-button"), 0.5, true);
        }
        (w, h)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn manual_log_export_includes_recent_logs_without_a_crash() {
        use std::{fs::File, io::Read, sync::Arc};

        let dir = tempfile::tempdir().unwrap();
        let manager = Arc::new(prpr::log::LogManager::new(dir.path().join("logs")).unwrap());
        let today = chrono::Local::now().date_naive();
        manager.append_line("latest diagnostic message").unwrap();
        std::fs::write(manager.path_for_date(today - chrono::Duration::days(6)), "earlier diagnostic message\n").unwrap();
        std::fs::write(manager.path_for_date(today - chrono::Duration::days(7)), "expired diagnostic message\n").unwrap();
        let output_path = dir.path().join("logs.zip");
        let config = super::ExportConfig {
            file: File::create(&output_path).unwrap(),
            deleter: Box::new(|| panic!("a successful export must be kept")),
        };

        super::export_logs(config, Some(manager)).unwrap();

        let mut archive = zip::ZipArchive::new(File::open(output_path).unwrap()).unwrap();
        // The active file is named after the UTC date, so check the in-memory
        // tail instead of guessing the file name.
        let mut tail = String::new();
        archive.by_name("log-tail.txt").unwrap().read_to_string(&mut tail).unwrap();
        assert!(tail.contains("latest diagnostic message"));
        assert!(archive.by_name(&format!("phira.{}.log", today - chrono::Duration::days(6))).is_ok());
        assert!(archive.by_name(&format!("phira.{}.log", today - chrono::Duration::days(7))).is_err());
        let mut metadata = String::new();
        archive.by_name("crash.txt").unwrap().read_to_string(&mut metadata).unwrap();
        assert!(metadata.contains("export=manual"));
        assert_eq!(archive.len(), 4);
    }

    #[test]
    fn failed_manual_log_export_removes_the_incomplete_file() {
        let dir = tempfile::tempdir().unwrap();
        let output_path = dir.path().join("logs.zip");
        let delete_path = output_path.clone();
        let config = super::ExportConfig {
            file: std::fs::File::create(&output_path).unwrap(),
            deleter: Box::new(move || std::fs::remove_file(delete_path)),
        };

        assert!(super::export_logs(config, None).is_err());
        assert!(!output_path.exists());
    }

    #[test]
    fn manual_log_export_metadata_uses_the_injected_version_string() {
        let metadata = super::export_metadata();

        assert!(metadata.starts_with(&format!("Phira {}\n", env!("VERSION_STRING"))));
        assert!(!metadata.contains("GIT_HASH"));
    }
}

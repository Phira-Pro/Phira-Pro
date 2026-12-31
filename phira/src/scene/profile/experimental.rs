use super::{b30, ProfileScene, L10N_LOCAL};
use crate::{
    client::{recv_raw, Client, UserManager},
    replay,
};
use anyhow::Result;
use chrono::Local;
use inputbox::{InputBox, InputMode};
use macroquad::{color_u8, prelude::*};
use prpr::{
    ext::{semi_black, ScaleType},
    judge::icon_index,
    scene::show_error,
    task::Task,
    ui::{DRectButton, Ui},
};
use serde::Deserialize;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const PANEL: Color = color_u8!(24, 30, 46, 255);
const STRIP: Color = color_u8!(35, 43, 64, 255);
const DIVIDER: Color = color_u8!(63, 72, 100, 255);
const MUTED: Color = color_u8!(187, 197, 221, 255);
const ACCENT: Color = color_u8!(176, 184, 255, 255);
const GOLD: Color = color_u8!(255, 208, 136, 255);

#[derive(Clone, Copy, Default, PartialEq)]
enum Section {
    #[default]
    Overview,
    Honors,
    Recent,
    B30,
}

const SECTIONS: [Section; 4] = [Section::Overview, Section::Honors, Section::Recent, Section::B30];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserStats {
    num_records: u64,
}

pub(super) struct ExperimentalProfile {
    section: Section,
    tabs: [DRectButton; 4],
    stats_task: Option<Task<Result<UserStats>>>,
    stats: Option<UserStats>,
    cover_visible: bool,
    cover_button: DRectButton,
    suonasi: Option<SuonasiPanel>,
}

impl ExperimentalProfile {
    pub(super) fn new(id: i32) -> Self {
        Self {
            section: Section::default(),
            tabs: std::array::from_fn(|_| DRectButton::new()),
            stats_task: Some(Task::new(async move { Ok(recv_raw(Client::get(format!("/user/{id}/stats"))).await?.json().await?) })),
            stats: None,
            cover_visible: true,
            cover_button: DRectButton::new(),
            suonasi: None,
        }
    }

    pub(super) fn update(&mut self, id: i32) {
        if let Some(result) = self.stats_task.as_mut().and_then(Task::take) {
            self.stats = result.ok();
            self.stats_task = None;
        }
        if let Some(panel) = &mut self.suonasi {
            panel.update(id);
        }
    }
}

#[derive(Default)]
struct SuonasiPanel {
    online_button: DRectButton,
    save_button: DRectButton,
    token_input: Option<Receiver<std::io::Result<Option<String>>>>,
    query: Option<Task<Result<b30::Snapshot, b30::QueryError>>>,
    snapshot: Option<b30::Snapshot>,
    error: Option<b30::QueryError>,
    image: Option<Task<Result<Vec<u8>>>>,
}

impl SuonasiPanel {
    fn update(&mut self, id: i32) {
        if let Some(result) = self.token_input.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(Ok(Some(token))) => {
                    self.token_input = None;
                    self.error = None;
                    self.snapshot = None;
                    self.query = Some(Task::new(b30::query(id, token)));
                }
                Ok(Ok(None)) => self.token_input = None,
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.token_input = None;
                    self.error = Some(b30::QueryError::Token);
                }
                Err(TryRecvError::Empty) => (),
            }
        }
        if let Some(result) = self.query.as_mut().and_then(Task::take) {
            self.query = None;
            match result {
                Ok(snapshot) => self.snapshot = Some(snapshot),
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(result) = self.image.as_mut().and_then(Task::take) {
            self.image = None;
            match result {
                Ok(png) => replay::request_export_bytes("PhiraPro-B30.png".to_owned(), png),
                Err(error) => show_error(error.context(tl!("b30-export-failed"))),
            }
        }
        replay::poll_export();
    }

    fn touch(&mut self, touch: &Touch, t: f32, player: &str) -> bool {
        if self.token_input.is_some() || self.query.is_some() || self.image.is_some() {
            return false;
        }
        if self.online_button.touch(touch, t) {
            let (send, recv) = mpsc::channel();
            let request = InputBox::new()
                .title(tl!("b30-token-title"))
                .prompt(tl!("b30-token-prompt"))
                .mode(InputMode::Password)
                .quiet(true);
            if request
                .show_async(move |result| {
                    let _ = send.send(result);
                })
                .is_ok()
            {
                self.token_input = Some(recv);
            } else {
                self.error = Some(b30::QueryError::Token);
            }
            return true;
        }
        if let Some(snapshot) = self.snapshot.as_ref().filter(|snapshot| !snapshot.is_empty()) {
            if self.save_button.touch(touch, t) {
                let snapshot = snapshot.clone();
                let player = player.to_owned();
                let source = tl!("b30-source-online").into_owned();
                self.image =
                    Some(Task::new(async move { tokio::task::spawn_blocking(move || b30::encode_png(&snapshot, &source, Some(&player))).await? }));
                return true;
            }
        }
        false
    }

    fn cancel_touch(&mut self, t: f32) {
        self.online_button.cancel(t);
        self.save_button.cancel(t);
    }

    fn render(&mut self, ui: &mut Ui, width: f32, t: f32) -> f32 {
        let mut x = 0.035;
        let buttons = self.token_input.is_none() && self.query.is_none() && self.image.is_none();
        let bw = (width - 0.085) / 2.;
        self.online_button
            .render_text(ui, Rect::new(x, 0.028, bw, 0.083), t, tl!("b30-online"), 0.43, buttons);
        x += bw + 0.015;
        self.save_button.invalidate();
        if self.snapshot.as_ref().is_some_and(|snapshot| !snapshot.is_empty()) {
            self.save_button
                .render_text(ui, Rect::new(x, 0.028, bw, 0.083), t, tl!("b30-export"), 0.43, buttons);
        }

        let mut y = 0.14;
        if self.query.is_some() || self.image.is_some() {
            ui.loading(0.065, y + 0.035, t, ACCENT, ());
            return y + 0.1;
        }
        if let Some(error) = &self.error {
            let text = match error {
                b30::QueryError::Token => tl!("b30-invalid-token"),
                b30::QueryError::Forbidden => tl!("b30-forbidden"),
                b30::QueryError::Missing => tl!("b30-missing"),
                b30::QueryError::Unavailable => tl!("b30-unavailable"),
                b30::QueryError::InvalidResponse => tl!("b30-invalid-response"),
            };
            y = draw_body_text(ui, text, y, width, GOLD) + 0.025;
        }
        let Some(snapshot) = &self.snapshot else {
            return draw_body_text(ui, tl!("b30-online-hint"), y, width, MUTED) + 0.035;
        };
        y = draw_body_text(ui, format!("{}   |   RKS {:.4}", tl!("b30-source-online"), snapshot.rks), y, width, ACCENT) + 0.035;
        if snapshot.is_empty() {
            return draw_body_text(ui, tl!("b30-no-scores"), y, width, MUTED) + 0.035;
        }
        for (title, prefix, entries, color) in [("PHI 3", "PHI", &snapshot.phi[..], GOLD), ("BEST 27", "B", &snapshot.best[..], ACCENT)] {
            ui.text(title).pos(0.035, y).size(0.45).color(color).draw();
            y += 0.067;
            for (i, entry) in entries.iter().enumerate() {
                let r = Rect::new(0.035, y, width - 0.07, 0.075);
                ui.fill_rect(r, STRIP);
                let center = r.center().y;
                ui.text(format!("{prefix}{:02}", i + 1))
                    .pos(r.x + 0.015, center)
                    .anchor(0., 0.5)
                    .no_baseline()
                    .size(0.35)
                    .color(color)
                    .draw();
                if let Some(entry) = entry {
                    ui.text(&entry.label)
                        .pos(r.x + 0.18, center)
                        .anchor(0., 0.5)
                        .no_baseline()
                        .size(0.43)
                        .max_width(r.w - 0.84)
                        .draw();
                    ui.text(format!("{:07}   {:.2}%   {:.3}", entry.score, entry.accuracy * 100., entry.rks))
                        .pos(r.right() - 0.015, center)
                        .anchor(1., 0.5)
                        .no_baseline()
                        .size(0.36)
                        .color(MUTED)
                        .draw();
                } else {
                    ui.text("—")
                        .pos(r.x + 0.18, center)
                        .anchor(0., 0.5)
                        .no_baseline()
                        .size(0.4)
                        .color(MUTED)
                        .draw();
                }
                y += r.h + 0.008;
            }
            y += 0.025;
        }
        y
    }
}

impl ProfileScene {
    pub(super) fn touch_experimental(&mut self, touch: &Touch, t: f32) -> Result<bool> {
        let profile = self.experimental.as_mut().unwrap();
        if profile.cover_button.touch(touch, t) {
            profile.cover_visible ^= true;
            return Ok(true);
        }
        for (section, button) in SECTIONS.into_iter().zip(profile.tabs.iter_mut()) {
            if button.touch(touch, t) {
                profile.section = section;
                self.scroll.y_scroller.suspend(t);
                self.scroll.set_offset(0., 0.);
                return Ok(true);
            }
        }
        if profile.section == Section::Recent {
            return self.touch_recent(touch, t);
        }
        if profile.section == Section::B30 && profile.suonasi.is_none() {
            return Ok(false);
        }
        let scrolled = self.scroll.touch(touch, t);
        if scrolled || !self.scroll.contains(touch) {
            if let Some(panel) = &mut profile.suonasi {
                panel.cancel_touch(t);
            }
            self.cancel_account_action_touches(t);
            return Ok(scrolled);
        }
        match profile.section {
            Section::Overview if self.user.is_some() => self.touch_profile_actions(touch, t),
            Section::B30 => {
                let player = match &self.user {
                    Some(user) => format!("{}   #{}", user.name, self.id),
                    None => format!("#{}", self.id),
                };
                Ok(profile.suonasi.as_mut().is_some_and(|panel| panel.touch(touch, t, &player)))
            }
            _ => Ok(false),
        }
    }

    pub(super) fn render_experimental(&mut self, ui: &mut Ui, t: f32) {
        let profile = self.experimental.as_mut().unwrap();
        let full = ui.top * 2.;
        let header_scale = (full / 1.05).min(1.);
        let width = 1.74;
        let left = -width / 2.;
        let top = -ui.top + 0.028;
        ui.fill_rect(Rect::new(left, top, width, full - 0.056), PANEL);
        ui.text(tl!("experimental-title"))
            .pos(left + 0.035, top + 0.032 * header_scale)
            .size(0.45 * header_scale)
            .color(MUTED)
            .draw();
        let header = if profile.cover_visible { (full * 0.16).min(0.28) } else { 0. };
        let cover = Rect::new(left, top + 0.084 * header_scale, width, header);
        if header > 0. {
            ui.fill_rect(cover, (*self.background, cover, ScaleType::CropCenter));
            ui.fill_rect(cover, semi_black(0.25));
        }
        let identity = Rect::new(left, cover.bottom(), width, 0.165 * header_scale);
        ui.fill_rect(identity, STRIP);
        let r = ui.avatar(left + 0.11, identity.center().y, 0.063 * header_scale, t, UserManager::opt_avatar(self.id, &self.icons.user));
        self.avatar_btn.set(ui, r);
        if let Some(user) = &self.user {
            let name = ui
                .text(&user.name)
                .pos(r.right() + 0.028, identity.y + 0.024 * header_scale)
                .size(0.77 * header_scale)
                .max_width(width - 0.72)
                .draw();
            self.btn_name.set(ui, name);
            let mut line = format!("#{}", self.id);
            if !self.user_badges.is_empty() {
                line.push_str("   ");
                line.push_str(&self.user_badges.join("  "));
            }
            ui.text(line)
                .pos(r.right() + 0.03, identity.y + 0.105 * header_scale)
                .size(0.37 * header_scale)
                .max_width(width - 0.72)
                .color(MUTED)
                .draw();
        } else {
            ui.text(format!("#{}", self.id))
                .pos(r.right() + 0.028, identity.center().y)
                .anchor(0., 0.5)
                .size(0.64 * header_scale)
                .color(MUTED)
                .draw();
        }
        profile.cover_button.render_text(
            ui,
            Rect::new(identity.right() - 0.36, identity.center().y - 0.033 * header_scale, 0.33, 0.066 * header_scale),
            t,
            if profile.cover_visible {
                tl!("experimental-hide-cover")
            } else {
                tl!("experimental-show-cover")
            },
            0.38 * header_scale,
            false,
        );

        // Tournament banners can occupy full-width rows between identity and statistics.
        let strip = Rect::new(left, identity.bottom(), width, 0.135 * header_scale);
        let user = self.user.as_ref();
        let joined = user.map(|user| user.joined.with_timezone(&Local).format("%Y-%m-%d").to_string());
        let login = user.map(|user| user.last_login.with_timezone(&Local).format("%Y-%m-%d").to_string());
        let values = [
            ("RKS".into(), user.map(|user| format!("{:.2}", user.rks))),
            (tl!("experimental-play-count"), profile.stats.as_ref().map(|stats| stats.num_records.to_string())),
            (tl!("experimental-joined"), joined),
            (tl!("experimental-last-login"), login),
        ];
        for (i, (label, value)) in values.into_iter().enumerate() {
            let x = strip.x + 0.035 + (strip.w - 0.07) / 4. * i as f32;
            ui.text(label)
                .pos(x, strip.y + 0.018 * header_scale)
                .max_width(0.37)
                .size(0.37 * header_scale)
                .color(MUTED)
                .draw();
            ui.text(value.as_deref().unwrap_or("—"))
                .pos(x, strip.y + 0.058 * header_scale)
                .max_width(0.37)
                .size(0.58 * header_scale)
                .draw();
        }

        let tabs = Rect::new(left, strip.bottom(), width, 0.09 * header_scale);
        ui.fill_rect(tabs, STRIP);
        let tab_width = tabs.w / 4.;
        let labels = [
            tl!("experimental-overview"),
            tl!("experimental-honors"),
            tl!("experimental-recent"),
            tl!("b30-tab"),
        ];
        for (i, (label, button)) in labels.into_iter().zip(profile.tabs.iter_mut()).enumerate() {
            let r = Rect::new(tabs.x + i as f32 * tab_width, tabs.y, tab_width, tabs.h);
            let active = profile.section == SECTIONS[i];
            button.build(ui, t, r, |ui, _| {
                let center = r.center();
                ui.text(label)
                    .pos(center.x, center.y)
                    .anchor(0.5, 0.5)
                    .no_baseline()
                    .max_width(r.w - 0.04)
                    .size(0.48 * header_scale)
                    .color(if active { WHITE } else { MUTED })
                    .draw();
            });
            if active {
                ui.fill_rect(Rect::new(r.x + 0.024, r.bottom() - 0.005, r.w - 0.048, 0.005), ACCENT);
            }
        }
        let section = profile.section;
        let height = (ui.top - 0.03 - tabs.bottom()).max(0.05);
        let mut scroll = std::mem::take(&mut self.scroll);
        let offset = scroll.y_scroller.offset;
        ui.scope(|ui| {
            ui.dx(left);
            ui.dy(tabs.bottom());
            scroll.size((width, height));
            scroll.render(ui, |ui| {
                let content = match section {
                    Section::Overview => self.render_experimental_overview(ui, width, t),
                    Section::Honors => draw_body_text(ui, tl!("experimental-no-honors"), 0.04, width, MUTED) + 0.04,
                    Section::Recent => self.render_experimental_recent(ui, width, height, offset, t),
                    Section::B30 => match &mut self.experimental.as_mut().unwrap().suonasi {
                        Some(panel) => panel.render(ui, width, t),
                        None => {
                            ui.text("This Page is not ready for use!")
                                .pos(width / 2., height / 2.)
                                .anchor(0.5, 0.5)
                                .no_baseline()
                                .size(0.52 * header_scale)
                                .max_width(width - 0.07)
                                .color(MUTED)
                                .draw();
                            height
                        }
                    },
                };
                (width, content)
            });
        });
        self.scroll = scroll;
    }

    fn render_experimental_overview(&mut self, ui: &mut Ui, width: f32, t: f32) -> f32 {
        let Some(user) = &self.user else {
            if self.load_task.is_some() {
                ui.loading(0.065, 0.065, t, ACCENT, ());
            }
            return 0.13;
        };
        let bio = user.bio.as_deref().filter(|bio| !bio.trim().is_empty());
        let y = if let Some(bio) = bio {
            draw_body_text(ui, bio, 0.042, width, WHITE)
        } else {
            draw_body_text(ui, tl!("experimental-no-bio"), 0.042, width, MUTED)
        } + 0.05;
        ui.fill_rect(Rect::new(0.035, y, width - 0.07, 0.002), DIVIDER);
        let r = ui.text(tl!("experimental-account")).pos(0.035, y + 0.025).size(0.46).color(MUTED).draw();
        self.render_account_actions(ui, Rect::new(0.035, r.bottom() + 0.024, 0.53, 0.085), t)
            .bottom()
            + 0.04
    }

    fn cancel_account_action_touches(&mut self, t: f32) {
        for button in [
            &mut self.btn_open_web,
            &mut self.btn_block,
            &mut self.btn_web_login,
            &mut self.btn_authorization,
            &mut self.btn_logout,
            &mut self.btn_delete,
        ] {
            button.cancel(t);
        }
        #[cfg(feature = "hykb")]
        {
            self.btn_hykb.cancel(t);
            self.btn_transfer.cancel(t);
        }
    }

    fn render_experimental_recent(&mut self, ui: &mut Ui, width: f32, height: f32, offset: f32, t: f32) -> f32 {
        let Some(items) = &mut self.record_items else {
            if self.record_task.is_some() {
                ui.loading(0.065, 0.065, t, ACCENT, ());
                return 0.13;
            }
            return draw_body_text(ui, tl!("experimental-recent-error"), 0.04, width, MUTED) + 0.04;
        };
        if items.is_empty() {
            return draw_body_text(ui, tl!("experimental-no-recent"), 0.04, width, MUTED) + 0.04;
        }
        let mut y = 0.024;
        for item in items {
            let r = Rect::new(0.026, y, width - 0.052, 0.084);
            y += r.h + 0.008;
            item.btn.invalidate();
            if r.bottom() < offset || r.y > height + offset {
                continue;
            }
            let index = icon_index(item.record.score as _, item.record.full_combo);
            item.btn.build(ui, t, r, |ui, path| {
                ui.fill_path(&path, STRIP);
                let rank = Rect::new(r.x + 0.013, r.y + 0.012, 0.06, 0.06);
                ui.fill_rect(rank, (*self.rank_icons[index], rank, ScaleType::Fit));
                let cy = r.center().y;
                let name = item.name.get();
                let chart_id = format!("#{}", item.record.chart.id);
                let title = name
                    .as_ref()
                    .and_then(|name| name.as_ref().ok())
                    .map_or(chart_id.as_str(), String::as_str);
                ui.text(title)
                    .pos(rank.right() + 0.025, cy)
                    .anchor(0., 0.5)
                    .no_baseline()
                    .max_width(r.w - 0.79)
                    .size(0.47)
                    .draw();
                ui.text(format!("{:.2}%", item.record.accuracy * 100.))
                    .pos(r.right() - 0.63, cy)
                    .anchor(0., 0.5)
                    .no_baseline()
                    .size(0.40)
                    .color(MUTED)
                    .draw();
                ui.text(format!("{:07}", item.record.score))
                    .pos(r.right() - 0.40, cy)
                    .anchor(0., 0.5)
                    .no_baseline()
                    .size(0.42)
                    .draw();
                ui.text(item.record.time.with_timezone(&Local).format("%m-%d").to_string())
                    .pos(r.right() - 0.025, cy)
                    .anchor(1., 0.5)
                    .no_baseline()
                    .size(0.37)
                    .color(MUTED)
                    .draw();
            });
        }
        y + 0.02
    }
}

fn draw_body_text<'a>(ui: &mut Ui, text: impl Into<std::borrow::Cow<'a, str>>, y: f32, width: f32, color: Color) -> f32 {
    ui.text(text)
        .pos(0.035, y)
        .size(0.46)
        .multiline()
        .max_width(width - 0.07)
        .color(color)
        .draw()
        .bottom()
}

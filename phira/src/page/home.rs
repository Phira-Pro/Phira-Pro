prpr_l10n::tl_file!("home");

use super::{
    load_font_with_cksum, set_bold_font, EventPage, LibraryPage, MessagePage, NextPage, Page, ResPackPage, SFader, SettingsPage, SharedState,
    BOLD_FONT_CKSUM,
};
use crate::{
    anim::Anim,
    client::{client_flavor, recv_raw, send_raw, Character, Client, ErrorCode, SessionExpired, User, UserManager},
    data::{CharacterTextOverrides, Data},
    dir, get_data, get_data_mut,
    icons::Icons,
    images::Images,
    login::Login,
    plugins::ui::Destination,
    save_data,
    scene::{check_read_tos_and_policy, ProfileScene, JUST_LOADED_TOS},
    threed::ThreeD,
};
use ::rand::{random, thread_rng, Rng};
use anyhow::{bail, Context, Result};
use image::DynamicImage;
use inputbox::{InputBox, InputMode};
use macroquad::prelude::*;
use prpr::{
    core::BOLD_FONT,
    ext::{open_url, screen_aspect, semi_black, semi_white, RectExt, SafeTexture, ScaleType},
    info::ChartInfo,
    scene::{request_input, return_input, show_error, take_input, NextScene},
    task::Task,
    ui::{button_hit_large, clip_rounded_rect, ClipType, DRectButton, Dialog, FontArc, RectButton, Scroll, Ui},
};
use prpr_l10n::LANG_IDENTS;
use reqwest::StatusCode;
use serde::Deserialize;
use std::{
    borrow::Cow,
    sync::{
        atomic::{AtomicI8, Ordering},
        Arc,
    },
};
use tap::Tap;
use tracing::{info, warn};

pub(crate) mod music_panel;

const BOARD_SWITCH_TIME: f32 = 4.;
const BOARD_TRANSIT_TIME: f32 = 1.2;

fn visible(component: &str) -> bool {
    !crate::plugins::ui::hidden("home", component)
}

type BoldFontUpdateTask = Task<Result<Option<(FontArc, String)>>>;

pub struct HomePage {
    icons: Arc<Icons>,

    btn_play: DRectButton,
    btn_event: DRectButton,
    btn_respack: DRectButton,
    btn_msg: DRectButton,
    btn_settings: DRectButton,
    btn_user: DRectButton,
    music_panel: music_panel::MusicPanel,

    next_page: Option<NextPage>,

    login: Login,
    update_task: Option<Task<Result<User>>>,
    /// Outcome of the session-restore pending-delete dialog: 0 = none,
    /// 1 = confirm (cancel the deletion and retry), 2 = cancel (log out).
    pending_delete_choice: Arc<AtomicI8>,

    need_back: bool,
    sf: SFader,

    board_task: Option<Task<Result<Option<DynamicImage>>>>,
    board_last_time: f32,
    board_last: Option<String>,
    board_tex_last: Option<SafeTexture>,
    board_tex: Option<SafeTexture>,
    board_dir: bool,

    has_new_task: Option<Task<Result<bool>>>,
    has_new: bool,

    check_update_task: Option<Task<Result<Option<crate::updates::Release>>>>,
    check_bold_font_update_task: Option<BoldFontUpdateTask>,

    btn_play_3d: ThreeD,
    btn_other_3d: ThreeD,

    character: Character,
    char_appear_p: Anim<f32>,
    char_last_illu: Option<String>,
    char_last_user_id: Option<i32>,
    char_fetch_task: Option<Task<Result<Character>>>,
    char_illu: Option<SafeTexture>,
    char_illu_task: Option<Task<Result<DynamicImage>>>,
    char_illu_is_local: bool,
    // progress of character screen
    char_screen_p: Anim<f32>,
    char_detail_input: Mat3,
    char_btn: RectButton,
    char_close_btn: DRectButton,
    char_text_start: f32,
    char_cached_size: f32,
    char_scroll: Scroll,
    char_edit_btn: RectButton,
    char_name_btn: RectButton,
    char_artist_btn: RectButton,
    char_designer_btn: RectButton,
    char_intro_btn: RectButton,
    char_intro_area: RectButton,
    char_name_en_btn: RectButton,

    #[cfg(feature = "hykb")]
    beian_btn: RectButton,
    /// Anti-addiction check started for a restored session whose refresh
    /// failed (see the `update_task` error branch).
    #[cfg(feature = "hykb")]
    anti_addiction_task: Option<Task<Result<()>>>,
}

impl HomePage {
    pub async fn new(icons: Arc<Icons>) -> Result<Self> {
        // HYKB builds must keep every restored session covered by the online
        // anti-addiction check: offline mode (whose switch does not exist
        // there) never skips the restore, so even a migrated config cannot
        // bypass coverage.
        #[cfg(feature = "hykb")]
        let offline = false;
        #[cfg(not(feature = "hykb"))]
        let offline = get_data().config.offline_mode;
        let update_task = if offline {
            None
        } else if let Some(u) = &get_data().me {
            UserManager::request(u.id);
            Some(Task::new(async {
                Client::refresh_tokens(false).await?;
                let me = Client::get_me().await?;
                // On HYKB builds a restored session still requires anti-addiction
                // coverage, from the check matching how it was signed in: the
                // HYKB SDK for HYKB logins, GTS for email logins.
                #[cfg(feature = "hykb")]
                crate::ensure_anti_addiction(&me).await?;
                Ok(me)
            }))
        } else {
            None
        };

        let flavor = client_flavor().await;

        let mut res = Self {
            icons: Arc::clone(&icons),

            btn_play: DRectButton::new().with_delta(-0.01).no_sound(),
            btn_event: DRectButton::new().with_elevation(0.002).no_sound(),
            btn_respack: DRectButton::new().with_elevation(0.002).no_sound(),
            btn_msg: DRectButton::new().with_radius(0.008).with_delta(-0.003).with_elevation(0.002),
            btn_settings: DRectButton::new().with_radius(0.008).with_delta(-0.003).with_elevation(0.002),
            btn_user: DRectButton::new().with_delta(-0.003),
            music_panel: music_panel::MusicPanel::default(),

            next_page: None,

            login: Login::new(icons),
            update_task,
            pending_delete_choice: Arc::new(AtomicI8::new(0)),

            need_back: false,
            sf: SFader::new(),

            board_task: None,
            board_last_time: f32::NEG_INFINITY,
            board_last: None,
            board_tex_last: None,
            board_tex: None,
            board_dir: false,

            has_new_task: None,
            has_new: false,

            check_update_task: if get_data().config.offline_mode {
                None
            } else {
                Some(Task::new(crate::updates::check()))
            },
            check_bold_font_update_task: if get_data().config.offline_mode {
                None
            } else {
                let cksum = BOLD_FONT_CKSUM.with(|it| it.borrow().clone());
                Some(Task::new(async move {
                    let resp = send_raw(Client::get("/font-bold").query(&[("cksum", cksum)]).query(&[("new_bold_font", "true")])).await?;
                    if resp.status() == StatusCode::NOT_MODIFIED {
                        info!("bold font not modified");
                        return Ok(None);
                    }
                    if !resp.status().is_success() {
                        let status = resp.status().as_str().to_owned();
                        let text = resp.text().await.context("failed to receive text")?;
                        if let Ok(what) = serde_json::from_str::<serde_json::Value>(&text) {
                            if let Some(detail) = what["error"].as_str() {
                                bail!("request failed ({status}): {detail}");
                            }
                        }
                        bail!("request failed ({status}): {text}");
                    }
                    info!("downloading new bold font");
                    let bytes = resp.bytes().await?;
                    std::fs::write(dir::bold_font_path()?, &bytes).context("failed to save font")?;
                    Ok(Some(load_font_with_cksum(bytes.to_vec())?))
                }))
            },

            btn_play_3d: ThreeD::new(),
            btn_other_3d: ThreeD::new().tap_mut(|it| {
                it.anchor = vec2(0.2, -0.2);
                it.angle = 0.14;
                it.sync();
            }),

            character: displayed_character(get_data(), None, local_character_art().is_some()),
            char_appear_p: Anim::new(0.),
            char_last_illu: None,
            char_last_user_id: None,
            char_fetch_task: None,
            char_illu: None,
            char_illu_task: None,
            char_illu_is_local: false,
            char_screen_p: Anim::new(0.),
            char_detail_input: Mat3::IDENTITY,
            char_btn: RectButton::new(),
            char_close_btn: DRectButton::new(),
            char_text_start: 0.,
            char_cached_size: 0.,
            char_scroll: Scroll::new().use_clip(ClipType::Clip),
            char_edit_btn: RectButton::new(),
            char_name_btn: RectButton::new(),
            char_artist_btn: RectButton::new(),
            char_designer_btn: RectButton::new(),
            char_intro_btn: RectButton::new(),
            char_intro_area: RectButton::new(),
            char_name_en_btn: RectButton::new(),

            #[cfg(feature = "hykb")]
            beian_btn: RectButton::new(),
            #[cfg(feature = "hykb")]
            anti_addiction_task: None,
        };
        if local_character_art().is_some() {
            let data = get_data_mut();
            if data.character_text_overrides.is_none() {
                data.character_text_overrides = data.character.as_ref().map(CharacterTextOverrides::from_character);
            }
        }
        res.load_char_illu();

        // A local character's first mipmap upload can compile a driver kernel.
        // Finish it during initialization, before menu animations/input start.
        // Do not wait for network characters or a slow/unavailable local file.
        #[cfg(not(closed))]
        if crate::dir::find_appearance("character").is_some() {
            let started = std::time::Instant::now();
            while res.char_illu_task.as_ref().is_some_and(|task| !task.ok()) && started.elapsed() < std::time::Duration::from_secs(1) {
                next_frame().await;
            }
            if let Some(image) = res.char_illu_task.as_mut().and_then(Task::take) {
                res.char_illu_task = None;
                match image {
                    Ok(image) => {
                        let tex: SafeTexture = image.into();
                        res.char_illu = Some(tex.with_mipmap());
                        res.char_appear_p.goto(1., 0., 0.5);
                    }
                    Err(err) => warn!(?err, "failed to prepare local character"),
                }
            }
        }

        Ok(res)
    }
}

fn local_character_art() -> Option<std::path::PathBuf> {
    #[cfg(not(closed))]
    return dir::find_appearance("character");
    #[cfg(closed)]
    None
}

fn displayed_character(data: &Data, remote: Option<Character>, has_local_art: bool) -> Character {
    let saved = data.character.as_ref();
    let mut character = remote.or_else(|| saved.cloned()).unwrap_or_default();
    if let Some(saved) = saved {
        if saved.id == character.id {
            // Older settings stored edits directly in this cached profile.
            character.name.clone_from(&saved.name);
            CharacterTextOverrides::from_character(saved).apply(&mut character);
        }
        character.name_en_override.clone_from(&saved.name_en_override);
    }
    if let Some(text) = &data.character_text_overrides {
        text.apply(&mut character);
    }
    if let Some(name) = &data.character_name_override {
        character.name.clone_from(name);
    } else if has_local_art {
        if let Some(saved) = saved {
            character.name.clone_from(&saved.name);
        }
    }
    character
}

fn edit_character(character: &mut Character, data: &mut Data, field: &str, value: String) -> bool {
    match field {
        "character-name" => {
            character.name.clone_from(&value);
            data.character_name_override = Some(value);
        }
        "character-name-en" => character.name_en_override = (!value.trim().is_empty()).then_some(value),
        "character-artist" | "character-designer" | "character-intro" => {
            let text = data.character_text_overrides.get_or_insert_with(CharacterTextOverrides::default);
            let (visible, saved) = match field {
                "character-artist" => (&mut character.artist, &mut text.artist),
                "character-designer" => (&mut character.designer, &mut text.designer),
                _ => (&mut character.intro, &mut text.intro),
            };
            visible.clone_from(&value);
            *saved = Some(value);
        }
        _ => return false,
    }
    data.character = Some(character.clone());
    true
}

fn detail_input_transform(model: Mat4) -> Mat3 {
    // The panel is drawn on z=0 after the UI transform. Invert its x/y/w projection
    // so its text buttons and scroller receive the same coordinates they registered.
    let plane = |column: Vec4| vec3(column.x, column.y, column.w);
    Mat3::from_cols(plane(model.x_axis), plane(model.y_axis), plane(model.w_axis)).inverse()
}

impl HomePage {
    fn load_char_illu(&mut self) {
        let local = local_character_art();
        let key = if let Some(path) = &local {
            format!("local:{}", path.display())
        } else if self.character.illust == "@" {
            format!("@{}", self.character.id)
        } else {
            self.character.illust.clone()
        };
        if self.char_last_illu.as_ref() == Some(&key) {
            return;
        }
        self.char_last_illu = Some(key);
        self.char_illu_is_local = local.is_some();
        self.char_illu = None;
        self.char_illu_task = None;
        self.char_appear_p.set(0.);

        if let Some(path) = local {
            self.char_illu_task = Some(Task::new(async move { Ok(Images::gpu_ready(image::load_from_memory(&std::fs::read(path)?)?)) }));
            return;
        }

        #[cfg(closed)]
        if self.character.illust == "@" {
            let id = self.character.id.clone();
            self.char_illu_task =
                Some(Task::new(
                    async move { Ok(image::load_from_memory(&crate::inner::resolve_data(load_file(&format!("res/{id}.char")).await?))?) },
                ));
        } else {
            let file = crate::page::File {
                url: self.character.illust.clone(),
            };
            self.char_illu_task =
                Some(Task::new(
                    async move { Ok(Images::gpu_ready(image::load_from_memory(&crate::inner::resolve_data(file.fetch().await?.to_vec()))?)) },
                ));
        }

    }

    fn toggle_character_details(&mut self, rt: f32) {
        self.char_btn.cancel();
        let target = if self.char_screen_p.to < 0.5 {
            self.char_text_start = rt;
            self.char_scroll.y_scroller.reset();
            1.
        } else {
            0.
        };
        self.char_screen_p.goto(target, rt, 0.5);
    }

    fn fetch_has_new(&mut self) {
        if get_data().config.offline_mode || get_data().me.is_none() || get_data().tokens.is_none() {
            self.has_new_task = None;
            self.has_new = false;
            return;
        }
        let time = get_data().message_check_time.unwrap_or_default();
        self.has_new_task = Some(Task::new(async move {
            #[derive(Deserialize)]
            struct Resp {
                has: bool,
            }
            let resp: Resp = recv_raw(Client::get("/message/has_new").query(&[("checked", time)]))
                .await?
                .json()
                .await?;
            Ok(resp.has)
        }));
    }

    fn render_not_char(&mut self, ui: &mut Ui, s: &mut SharedState) {
        // HUD 自定义：主菜单顶层组件（默认矩形与改造前逐像素一致）。
        const SLOT_PLAY: crate::hud::SlotDef = crate::hud::SlotDef::centered("play", [0., -0.33, 0.83, 0.45], crate::hud::Cap(true, true, true));
        let t = s.t;

        let pad = 0.04;
        // play button
        let r_play = crate::hud::slot(ui, "home", SLOT_PLAY);
        let r = r_play;
        let mat = self.btn_play_3d.now(ui, r, t);
        let top = ui.with_gl(mat, |ui| {
            s.render_fader(ui, |ui| {
                let top = r.bottom() + 0.02;
                if !visible("play") {
                    self.btn_play.invalidate();
                    return top + 0.03;
                }
                let rad = self.btn_play.config.radius;
                self.btn_play.render_shadow(ui, r, t, |ui, path| {
                    ui.fill_path(&path, semi_black(0.4));
                    if let Some(cur) = &self.board_tex {
                        let p = (t - self.board_last_time) / BOARD_TRANSIT_TIME;
                        if p > 1. {
                            self.board_tex_last = None;
                            ui.fill_path(&path, (**cur, r, ScaleType::CropCenter));
                        } else if let Some(last) = &self.board_tex_last {
                            let (cur, last) = if self.board_dir { (last, cur) } else { (cur, last) };
                            let p = 1. - (1. - p).powi(3);
                            let p = if self.board_dir { 1. - p } else { p };
                            clip_rounded_rect(ui, r, rad, |ui| {
                                let mut nr = r;
                                nr.h = r.h * (1. - p);
                                clip_rounded_rect(ui, nr, rad, |ui| ui.fill_rect(r, (**last, r, ScaleType::CropCenter)));

                                nr.h = r.h * p;
                                nr.y = r.bottom() - nr.h;
                                clip_rounded_rect(ui, nr, rad, |ui| ui.fill_rect(r, (**cur, r, ScaleType::CropCenter)));
                            });
                        } else {
                            ui.fill_path(&path, (**cur, r, ScaleType::CropCenter, semi_white(p)));
                        }
                    }
                    ui.fill_path(&path, (semi_black(0.7), (r.x, r.y), Color::default(), (r.x + 0.6, r.y)));
                    ui.text(tl!("play")).pos(r.x + pad, r.y + pad).max_width((r.w - pad * 2.).max(0.)).draw();
                    let r = Rect::new(r.x + 0.02, r.bottom() - 0.18, 0.17, 0.17);
                    ui.fill_rect(r, (*self.icons.play, r, ScaleType::Fit, semi_white(0.6)));
                });
                top + 0.03
            })
        });

        let text_and_icon = |s: &mut SharedState, ui: &mut Ui, r: Rect, btn: &mut DRectButton, text, icon| {
            let ow = r.w;
            s.render_fader(ui, |ui| {
                btn.render_shadow(ui, r, t, |ui, path| {
                    ui.fill_path(&path, semi_black(0.4));
                    let ir = Rect::new(r.x + 0.02, r.bottom() - 0.08, 0.14, 0.14);
                    ui.text(text)
                        .pos(r.x + 0.026, r.y + 0.026)
                        .size(0.7 * r.w / ow)
                        .max_width((r.w - 0.052).max(0.))
                        .draw();
                    ui.fill_rect(
                        {
                            let mut ir = ir;
                            ir.h = ir.h.min(r.bottom() - ir.y);
                            ir
                        },
                        (icon, ir, ScaleType::Fit, semi_white(0.4)),
                    );
                });
            });
        };

        let row_y = r_play.bottom() + 0.05;
        let r_event = crate::hud::slot_or(ui, "home", "event", crate::hud::Cap(true, true, true), Rect::new(0., row_y, 0.38, 0.23));
        let r_respack = crate::hud::slot_or(ui, "home", "respack", crate::hud::Cap(true, true, true), Rect::new(0.4, row_y, 0.29, 0.23));
        let r_msg = crate::hud::slot_or(ui, "home", "msg", crate::hud::Cap(true, false, false), Rect::new(0.71, row_y, 0.11, 0.11));
        let r_settings = crate::hud::slot_or(ui, "home", "settings", crate::hud::Cap(true, false, false), Rect::new(0.71, row_y + 0.12, 0.11, 0.11));
        let music_rect = music_panel::music_slot(ui);
        let mat = self.btn_other_3d.now(ui, Rect::new(0., top - 0.4, 0.83, 0.23), t);
        ui.with_gl(mat, |ui| {
            if visible("event") {
                text_and_icon(s, ui, r_event, &mut self.btn_event, tl!("event"), *self.icons.medal);
            }
            if visible("respack") {
                text_and_icon(s, ui, r_respack, &mut self.btn_respack, tl!("respack"), *self.icons.respack);
            }

            s.render_fader(ui, |ui| {
                if visible("msg") {
                    let r = r_msg;
                    self.btn_msg.render_shadow(ui, r, t, |ui, path| {
                        ui.fill_path(&path, semi_black(0.4));
                        let r = r.feather(-0.01);
                        ui.fill_rect(r, (*self.icons.msg, r, ScaleType::Fit));
                        if self.has_new {
                            let pad = 0.007;
                            ui.fill_circle(r.right() - pad, r.y + pad, 0.01, RED);
                        }
                    });
                }

                if visible("settings") {
                    let r = r_settings;
                    self.btn_settings.render_shadow(ui, r, t, |ui, path| {
                        ui.fill_path(&path, semi_black(0.4));
                        let r = r.feather(0.004);
                        ui.fill_rect(r, (*self.icons.settings, r, ScaleType::Fit));
                    });
                }
            });
        });
        let t = s.t;
        s.fader.render(ui, t, |ui| {
            if visible("music") {
                self.music_panel.render(ui, music_rect, t, &s.menu_music, &self.icons);
            }
        });
    }
}

impl Page for HomePage {
    fn plugin_page(&self, s: &SharedState) -> Option<crate::hud::PageId> {
        #[cfg(feature = "hykb")]
        if self.update_task.is_some() {
            return None;
        }
        (!self.sf.transiting()
            && !self.login.is_active()
            && !self.music_panel.popup_open()
            && !self.char_screen_p.transiting(s.rt)
            && self.char_screen_p.now(s.rt) < 1e-2)
            .then_some(crate::hud::PageId::Home)
    }

    fn open_destination(&mut self, target: Destination, s: &mut SharedState) -> Result<()> {
        use Destination::*;
        if matches!(target, Event | Message) && !check_read_tos_and_policy(true, true) {
            return Ok(());
        }
        if matches!(target, Library | Event | Respack) {
            button_hit_large();
        }
        let page: Box<dyn super::Page> = match target {
            Profile => {
                if let Some(me) = &get_data().me {
                    self.need_back = true;
                    self.sf.goto(s.t, ProfileScene::new(me.id, self.icons.clone(), s.icons.clone()));
                } else {
                    self.login.enter(s.t);
                }
                return Ok(());
            }
            Library => Box::new(LibraryPage::new(Arc::clone(&self.icons), s.icons.clone())?),
            Event if get_data().me.is_none() => {
                self.login.enter(s.t);
                return Ok(());
            }
            Event => Box::new(EventPage::new(Arc::clone(&self.icons), s.icons.clone())),
            Respack => Box::new(ResPackPage::new(Arc::clone(&self.icons))?),
            Message => Box::new(MessagePage::new(Arc::clone(&self.icons), s.icons.clone())),
            Settings => {
                Box::new(SettingsPage::new(self.icons.icon.clone(), self.icons.lang.clone(), self.icons.search.clone(), self.icons.close.clone()))
            }
            Favorites => Box::new(super::FavoritesPage::new(Arc::clone(&self.icons), s.icons.clone(), None, None)),
            History => Box::new(super::HistoryPage::new()),
            Replays => Box::new(super::replays::ReplayManager::new(None, false)),
            Plugins => Box::new(super::plugins::PluginManager::new()),
            _ => bail!("This navigation action is handled by the menu host"),
        };
        self.next_page = Some(NextPage::Overlay(page));
        Ok(())
    }

    fn label(&self) -> Cow<'static, str> {
        crate::page::HOME_LABEL.into()
    }

    fn enter(&mut self, s: &mut SharedState) -> Result<()> {
        if self.need_back {
            self.sf.enter(s.t);
            self.need_back = false;
        }
        self.fetch_has_new();
        Ok(())
    }

    fn touch(&mut self, touch: &Touch, s: &mut SharedState) -> Result<bool> {
        if self.sf.transiting() {
            return Ok(true);
        }
        // The HYKB startup check (refresh + verify SDK session) is blocking: keep
        // the home page inert until it resolves.
        #[cfg(feature = "hykb")]
        if self.update_task.is_some() {
            return Ok(true);
        }
        let t = s.t;
        let rt = s.rt;
        if self.login.touch(touch, s.t) {
            return Ok(true);
        }
        if self.char_screen_p.transiting(rt) {
            if self.char_screen_p.to > 0.5 && (self.char_close_btn.touch(touch, t) || self.char_btn.touch(touch)) {
                self.toggle_character_details(rt);
            }
            return Ok(true);
        }
        if self.char_screen_p.now(rt) < 1e-2 {
            if visible("music") && self.music_panel.touch(touch, t, &mut s.menu_music)? {
                if let Some(path) = self.music_panel.open_chart.take() {
                    // A fresh launch can play library music before the library
                    // page has populated SharedState's chart cards.
                    if !s.charts_local.iter().any(|c| c.local_path.as_ref() == Some(&path)) {
                        s.reload_local_charts();
                    }
                    if let Some(item) = s.charts_local.iter().find(|c| c.local_path.as_ref() == Some(&path)).cloned() {
                        self.sf
                            .goto(t, crate::scene::SongScene::new(item, Some(path), self.icons.clone(), s.icons.clone(), Default::default()));
                    } else {
                        prpr::scene::show_message("The local chart for the current song was removed; refresh the chart library").warn();
                    }
                }
                return Ok(true);
            }
            if visible("play") {
                self.btn_play_3d.touch(touch, t);
            }
            if visible("play") && self.btn_play.touch(touch, t) {
                self.open_destination(Destination::Library, s)?;
                return Ok(true);
            }
            if visible("event") && self.btn_event.touch(touch, t) {
                self.open_destination(Destination::Event, s)?;
                return Ok(true);
            }
            if visible("respack") && self.btn_respack.touch(touch, t) {
                self.open_destination(Destination::Respack, s)?;
                return Ok(true);
            }
            if visible("msg") && self.btn_msg.touch(touch, t) {
                self.open_destination(Destination::Message, s)?;
                return Ok(true);
            }
            if visible("settings") && self.btn_settings.touch(touch, t) {
                self.open_destination(Destination::Settings, s)?;
                return Ok(true);
            }
        } else {
            if self.char_close_btn.touch(touch, t) {
                self.toggle_character_details(rt);
                return Ok(true);
            }
            let pos = self.char_detail_input * touch.position.extend(1.);
            let detail_touch = Touch { position: pos.truncate() / pos.z, ..*touch };
            if self.char_name_btn.touch(&detail_touch) {
                request_input("character-name", InputBox::new().title("Character name").default_text(&self.character.name));
                return Ok(true);
            }
            if self.char_artist_btn.touch(&detail_touch) {
                request_input("character-artist", InputBox::new().title("Character artist").default_text(&self.character.artist));
                return Ok(true);
            }
            if self.char_designer_btn.touch(&detail_touch) {
                request_input("character-designer", InputBox::new().title("Character designer").default_text(&self.character.designer));
                return Ok(true);
            }
            let in_intro = self.char_intro_area.contains(detail_touch.position);
            if (in_intro || touch.phase != TouchPhase::Started) && self.char_scroll.touch(&detail_touch, t) {
                self.char_intro_btn.cancel();
                self.char_btn.cancel();
                return Ok(true);
            }
            if !in_intro {
                self.char_intro_btn.cancel();
            } else if self.char_intro_btn.touch(&detail_touch) {
                request_input(
                    "character-intro",
                    InputBox::new()
                        .title("Character introduction")
                        .default_text(&self.character.intro)
                        .mode(InputMode::Multiline),
                );
                return Ok(true);
            }
            if self.char_name_en_btn.touch(&detail_touch) {
                request_input(
                    "character-name-en",
                    InputBox::new()
                        .title("Translucent English name")
                        .prompt("Leave empty to use the default name")
                        .default_text(self.character.name_en())
                        .mode(InputMode::Text),
                );
                return Ok(true);
            }
            if self.char_edit_btn.touch(&detail_touch) {
                let _ = open_url(&format!("{}/settings/account", crate::client::web_url()));
                return Ok(true);
            }
        }
        if visible("user") && self.btn_user.touch(touch, t) {
            self.open_destination(Destination::Profile, s)?;
            return Ok(true);
        }
        #[cfg(feature = "hykb")]
        if self.beian_btn.touch(touch) {
            let _ = open_url("https://beian.miit.gov.cn/#/home");
            return Ok(true);
        }
        if visible("char_illu") && self.char_btn.touch(touch) {
            self.toggle_character_details(rt);
            return Ok(true);
        }
        Ok(false)
    }

    fn update(&mut self, s: &mut SharedState) -> Result<()> {
        let t = s.t;
        if let Some((id, value)) = take_input() {
            if id.starts_with("character-") && edit_character(&mut self.character, get_data_mut(), &id, value.clone()) {
                self.char_cached_size = 0.;
                save_data()?;
            } else {
                return_input(id, value);
            }
        }
        // HYKB builds require an account: while signed out, keep the login panel
        // forced open. Polling here (rather than only on entry) also covers the
        // player manually logging out and popping back to the home page.
        #[cfg(feature = "hykb")]
        if get_data().me.is_none() {
            self.login.force(t);
        }
        self.login.update(t)?;
        let current_user = Some(get_data().me.as_ref().map_or(-1, |it| it.id));
        if self.char_screen_p.now(s.rt) > 1e-2 {
            self.char_scroll.update(t);
        }
        if self.char_last_user_id != current_user {
            let locale = get_data().language.clone().unwrap_or(LANG_IDENTS[0].to_string());
            self.char_last_user_id = current_user;
            if get_data().config.offline_mode || get_data().me.is_none() || get_data().tokens.is_none() {
                self.char_fetch_task = None;
            } else {
                self.char_fetch_task =
                    Some(Task::new(async move { Ok(recv_raw(Client::get("/me/char").query(&[("locale", locale)])).await?.json().await?) }));
            }
        }
        if let Some(task) = &mut self.update_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        let expired = err.downcast_ref::<SessionExpired>().is_some_and(SessionExpired::is_current);
                        if expired {
                            crate::force_logout();
                        } else {
                            // The session survives temporary refresh failures,
                            // so on HYKB builds it still
                            // needs anti-addiction coverage: normally the task
                            // requests it after get_me, but a weak network can
                            // fail before that point, which used to leave the
                            // restored session playing with no coverage at all.
                            // Start the matching check under the persisted user:
                            // GTS fails closed (an init failure tears the session
                            // back down via -3, a failed check shows the SDK's
                            // exit-only dialog), and the HYKB sign-in logs out
                            // on any failure or account mismatch.
                            #[cfg(feature = "hykb")]
                            if let Some(me) = get_data().me.clone() {
                                self.anti_addiction_task = Some(Task::new(async move { crate::ensure_anti_addiction(&me).await }));
                            }
                        }
                        if err.downcast_ref::<ErrorCode>() == Some(&ErrorCode::PENDING_DELETE_REQUEST) {
                            self.pending_delete_choice.store(0, Ordering::SeqCst);
                            use crate::login::{tl as ltl, L10N_LOCAL};
                            let choice = Arc::clone(&self.pending_delete_choice);
                            Dialog::plain(ltl!("pending-delete-title").into_owned(), ltl!("pending-delete-message").into_owned())
                                .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                                .listener(move |_dialog, id| {
                                    if id == -1 {
                                        return true;
                                    }
                                    choice.store(if id == 1 { 1 } else { 2 }, Ordering::SeqCst);
                                    false
                                })
                                .show();
                        } else {
                            let mut message = tl!("failed-to-update").into_owned();
                            if expired {
                                message += "\n";
                                message += &tl!("note-try-login-again");
                            }
                            show_error(err.context(message));
                        }
                    }
                    Ok(val) => {
                        get_data_mut().me = Some(val);
                        save_data()?;
                    }
                }
                self.update_task = None;
            }
        }
        #[cfg(feature = "hykb")]
        if let Some(task) = &mut self.anti_addiction_task {
            if let Some(res) = task.take() {
                if let Err(err) = res {
                    show_error(err);
                }
                self.anti_addiction_task = None;
            }
        }
        match self.pending_delete_choice.swap(0, Ordering::Relaxed) {
            1 => {
                let tokens = get_data().tokens.clone();
                self.update_task = tokens.map(|_| {
                    Task::new(async move {
                        Client::refresh_tokens(true).await?;
                        let me = Client::get_me().await?;
                        // Same coverage rule as the startup restore above.
                        #[cfg(feature = "hykb")]
                        crate::ensure_anti_addiction(&me).await?;
                        Ok(me)
                    })
                });
            }
            2 => {
                crate::force_logout();
            }
            _ => {}
        }
        if self.board_task.is_none() && t - self.board_last_time > BOARD_SWITCH_TIME {
            let charts = &get_data().charts;
            let last_index = self
                .board_last
                .as_ref()
                .and_then(|path| charts.iter().position(|it| &it.local_path == path));
            if charts.is_empty() || (charts.len() == 1 && last_index.is_some()) {
                self.board_task = Some(Task::new(async move { Ok(None) }));
            } else {
                let mut index = thread_rng().gen_range(0..(charts.len() - last_index.is_some() as usize));
                if last_index.is_some_and(|it| it <= index) {
                    index += 1;
                }
                let path = charts[index].local_path.clone();
                let dir = prpr::dir::Dir::new(format!("{}/{}", dir::charts()?, path))?;
                self.board_last = Some(path);
                self.board_task = Some(Task::new(async move {
                    let info: ChartInfo = serde_yaml::from_reader(dir.open("info.yml")?)?;
                    let bytes = dir.read(info.illustration)?;
                    Ok(Some(Images::gpu_ready(image::load_from_memory(&bytes)?)))
                }));
            }
        }
        if let Some(task) = &mut self.board_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!(?err, "failed to load illustration for board");
                    }
                    Ok(image) => {
                        if let Some(image) = image {
                            let tex: SafeTexture = image.into();
                            self.board_tex_last = self.board_tex.replace(tex);
                            self.board_dir = random();
                        }
                    }
                }
                self.board_last_time = t;
                self.board_task = None;
            }
        }
        if let Some(task) = &mut self.has_new_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!("fail to load has new {:?}", err);
                    }
                    Ok(has) => {
                        self.has_new = has;
                    }
                }
                self.has_new_task = None;
            }
        }
        if let Some(task) = &mut self.check_update_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!("fail to check update {:?}", err);
                    }
                    Ok(Some(ver)) => {
                        if get_data().ignored_pro_release.as_deref() != Some(ver.tag_name.as_str()) {
                            Dialog::plain(
                                tl!("update", "version" => ver.tag_name.trim_start_matches('v').to_string()),
                                tl!("update-desc", "date" => ver.published_at.as_deref().unwrap_or("").get(..10).unwrap_or("").to_string(), "desc" => ver.body.as_deref().unwrap_or("A new version is out")),
                            )
                            .buttons(vec![
                                ttl!("cancel").into_owned(),
                                tl!("update-ignore").into_owned(),
                                tl!("update-go").into_owned(),
                            ])
                            .listener(move |_dialog, pos| {
                                match pos {
                                    1 => {
                                        get_data_mut().ignored_pro_release = Some(ver.tag_name.clone());
                                        let _ = save_data();
                                    }
                                    2 => {
                                        let _ = open_url(&ver.html_url);
                                    }
                                    _ => {}
                                }
                                false
                            })
                            .show();
                        }
                    }
                    _ => {}
                }
                self.check_update_task = None;
            }
        }
        if let Some(task) = &mut self.check_bold_font_update_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!("fail to check bold font update {:?}", err);
                    }
                    Ok(None) => {}
                    Ok(Some(parsed)) => {
                        info!(cksum = parsed.1, "new bold font");
                        set_bold_font(parsed);
                    }
                }
                self.check_bold_font_update_task = None;
            }
        }
        if let Some(task) = &mut self.char_illu_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!(?err, "fail to load char illu");
                    }
                    Ok(image) => {
                        self.char_appear_p.goto(1., t, 0.5);
                        let tex: SafeTexture = image.into();
                        self.char_illu = Some(tex.with_mipmap());
                    }
                }
                self.char_illu_task = None;
            }
        }
        if let Some(task) = &mut self.char_fetch_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!(?err, "fail to load char");
                    }
                    Ok(character) => {
                        self.character = displayed_character(get_data(), Some(character), local_character_art().is_some());
                        get_data_mut().character = Some(self.character.clone());
                        let _ = save_data();
                        self.char_cached_size = 0.;
                        self.load_char_illu();
                    }
                }
                self.char_fetch_task = None;
            }
        }
        if crate::scene::APPEARANCE_UPDATED.swap(false, Ordering::Relaxed) {
            // 立绘被导入/替换：清掉记忆键强制重新加载。
            self.char_last_illu = None;
            self.load_char_illu();
        }
        if JUST_LOADED_TOS.fetch_and(false, Ordering::Relaxed) {
            check_read_tos_and_policy(true, true);
        }

        Ok(())
    }

    fn render(&mut self, ui: &mut Ui, s: &mut SharedState) -> Result<()> {
        let t = s.t;
        let rt = s.rt;

        let cp = self.char_screen_p.now(rt);
        s.render_fader(ui, |ui| {
            if !visible("char_illu") {
                self.char_btn.cancel();
                return;
            }
            // HUD 自定义：立绘（锚在左下，换宽高比时贴合底边）。
            const SLOT_CHAR_ILLU: crate::hud::SlotDef =
                crate::hud::SlotDef::at("char_illu", crate::hud::Anchor::BottomLeft, [0.5, 0.97], [1., 1.7], crate::hud::Cap(true, true, true));
            let mut r = crate::hud::slot(ui, "home", SLOT_CHAR_ILLU);
            r.x += 0.14 * cp;
            if let Some(illu) = &self.char_illu {
                let p = self.char_appear_p.now(t);
                let (ox, oy, ow, oh) = if self.char_illu_is_local { (0., 0., 0., 0.) } else { self.character.illu_adjust };
                r = Rect::new(r.x + ox, r.y + (1. - p) * 0.05 + oy, r.w + ow, r.h + oh);
                // 只画在立绘槽位 r 内：原先画在整个屏幕、用 r 当裁剪区，槽位之外的
                // 顶点会采到纹理边缘像素（非透明图就是背景色），于是整屏被立绘背景糊满。
                ui.fill_rect(r, (**illu, r, ScaleType::CropCenter, semi_white(p)));
            }
            self.char_btn.set(ui, r);

            if cp > 1e-5 {
                let height = 0.8 - ((screen_aspect() - 16. / 9.) * 0.2).min(0.2);
                let r = Rect::new(0.16, (-height - height * cp) / 4., 0.6, height);
                let mat = ThreeD::build(vec2(0., 0.), r, 0.12);
                self.char_detail_input = detail_input_transform(mat);
                let gl = unsafe { get_internal_gl() }.quad_gl;
                gl.push_model_matrix(mat);

                ui.alpha(cp, |ui| {
                    let mut r = Rect::new(r.x, r.y + 0.14, r.w, r.h - 0.14);
                    ui.fill_rect(r, semi_black(0.3));
                    ui.fill_rect(Rect::new(r.x, r.y, 0.01, r.h), WHITE);
                    let mut t = ui.text(tl!("change-char")).pos(r.x + 0.01, r.bottom() + 0.015).size(0.3);
                    let ir = t.measure().feather(0.007);
                    t.ui.fill_rect(ir, semi_black(0.2));
                    self.char_edit_btn.set(t.ui, ir);
                    t.draw();
                    let pad = 0.01;

                    let mut t = ui
                        .text(self.character.name_en())
                        .pos(r.right() - pad, r.bottom() - pad)
                        .anchor(1., 1.)
                        .color(semi_white(0.2));
                    if self.char_cached_size < 1e-6 {
                        let mut initial = 2.;
                        loop {
                            t = t.size(initial);
                            if t.measure().w < r.w * 0.7 {
                                break;
                            }
                            initial *= 0.95;
                        }
                        self.char_cached_size = initial;
                    } else {
                        t = t.size(self.char_cached_size);
                    }
                    let bounds = t.measure().feather(0.01);
                    self.char_name_en_btn.set(t.ui, bounds);
                    t.draw();

                    r.x += 0.01;
                    r.w -= 0.01;

                    self.char_intro_area.set(ui, r);
                    self.char_scroll.size((r.w, r.h));
                    ui.scope(|ui| {
                        ui.dx(r.x);
                        ui.dy(r.y);
                        let ow = r.w;
                        self.char_scroll.render(ui, |ui| {
                            let r = Rect::new(0., 0., r.w, r.h);
                            let r = r.feather(-0.03);
                            let mut text = ui.text(&self.character.intro).pos(r.x, r.y).max_width(r.w).multiline().size(0.4);
                            let bounds = text.measure().feather(0.01);
                            self.char_intro_btn.set(text.ui, bounds);
                            let r = text.draw();
                            (ow, r.h + 0.1)
                        });
                    });
                });

                let r = Rect::new(r.x, r.y, 0.4, 0.12);

                ui.alpha(cp, |ui| {
                    let r = ui
                        .text(&self.character.name)
                        .pos(r.x + (1. - cp) * 0.12 + 0.01, r.center().y)
                        .anchor(0., 0.5)
                        .size(self.character.name_size.unwrap_or(1.4))
                        .draw_using(&BOLD_FONT);
                    self.char_name_btn.set(ui, r.feather(0.01));

                    let off = if self.character.baseline { 0. } else { 0.01 };
                    let mut artist_text = ui
                        .text(format!("Artist: {}", self.character.artist))
                        .pos(r.right() + (1. - cp) * 0.1 + 0.02, r.bottom() + off - 0.03)
                        .anchor(0., 1.)
                        .size(0.34)
                        .color(semi_white(0.7));
                    let bounds = artist_text.measure().feather(0.01);
                    self.char_artist_btn.set(artist_text.ui, bounds);
                    artist_text.draw();
                    let mut designer_text = ui
                        .text(format!("Designer: {}", self.character.designer))
                        .pos(r.right() + (1. - cp) * 0.1 + 0.016, r.bottom() + off)
                        .anchor(0., 1.)
                        .size(0.34)
                        .color(semi_white(0.7));
                    let bounds = designer_text.measure().feather(0.01);
                    self.char_designer_btn.set(designer_text.ui, bounds);
                    designer_text.draw();
                });

                gl.pop_model_matrix();
                ui.alpha(cp, |ui| {
                    let close = Rect::new(r.x + 0.66, r.y + 0.025, 0.075, 0.075);
                    self.char_close_btn.render_shadow(ui, close, t, |ui, path| {
                        ui.fill_path(&path, semi_black(0.45));
                        let icon = close.feather(-0.017);
                        ui.fill_rect(icon, (*self.icons.close, icon, ScaleType::Fit));
                    });
                });
            }
        });

        ui.alpha(1. - cp, |ui| {
            self.render_not_char(ui, s);
        });

        s.fader.roll_back();
        s.render_fader(ui, |ui| {
            if !visible("user") {
                self.btn_user.invalidate();
                return;
            }
            let rad = 0.05;
            let ct = (0.92, -ui.top + 0.08);
            self.btn_user.config.radius = rad;
            let r = Rect::new(ct.0, ct.1, 0., 0.).feather(rad);
            self.btn_user.build(ui, t, r, |ui, _| {
                ui.avatar(
                    ct.0,
                    ct.1,
                    r.w / 2.,
                    t,
                    get_data()
                        .me
                        .as_ref()
                        .map(|user| UserManager::opt_avatar(user.id, &self.icons.user))
                        .unwrap_or(Err(self.icons.user.clone())),
                );
            });
            let rt = ct.0 - rad - 0.02;
            if let Some(me) = &get_data().me {
                ui.text(&me.name).pos(rt, r.center().y + 0.002).anchor(1., 1.).size(0.6).draw();
                ui.text(format!("RKS {:.2}", me.rks))
                    .pos(rt, r.center().y + 0.008)
                    .anchor(1., 0.)
                    .size(0.4)
                    .color(semi_white(0.6))
                    .draw();
            } else {
                ui.text(tl!("not-logged-in"))
                    .pos(rt, r.center().y)
                    .anchor(1., 0.5)
                    .no_baseline()
                    .size(0.6)
                    .draw();
            }

            #[cfg(feature = "hykb")]
            {
                let r = ui.screen_rect();
                let r = ui
                    .text("备案号：闽ICP备18008307号-64A")
                    .pos(r.x + 0.02, r.bottom() - 0.03)
                    .size(0.5)
                    .anchor(0., 1.)
                    .draw();
                self.beian_btn.set(ui, r);
            }
        });

        self.login.render(ui, t);
        // Cover the home page with a blocking loader during the HYKB startup check.
        #[cfg(feature = "hykb")]
        if self.update_task.is_some() {
            ui.full_loading_simple(t);
        }
        self.sf.render(ui, t);

        Ok(())
    }

    fn render_top(&mut self, ui: &mut Ui, s: &mut SharedState) -> Result<()> {
        if visible("music") && self.char_screen_p.now(s.rt) < 1e-2 && !self.sf.transiting() {
            let fallback = if s.menu_music.loading() {
                tl!("music-loading")
            } else {
                tl!("music-empty")
            };
            self.music_panel.render_top(ui, &s.menu_music, &fallback);
        }
        Ok(())
    }

    fn next_page(&mut self) -> NextPage {
        self.next_page.take().unwrap_or_default()
    }

    fn next_scene(&mut self, s: &mut SharedState) -> NextScene {
        self.sf.next_scene(s.t).unwrap_or_default()
    }
}

#[cfg(test)]
mod character_tests {
    use super::*;

    #[test]
    fn tilted_details_map_visible_taps_back_to_the_text_bounds() {
        let panel = Rect::new(0.16, -0.4, 0.6, 0.8);
        let model = ThreeD::build(Vec2::ZERO, panel, 0.12);
        let text_point = vec2(0.23, -0.31);
        let projected = model * vec4(text_point.x, text_point.y, 0., 1.);
        let visible = vec2(projected.x, projected.y) / projected.w;
        let recovered = detail_input_transform(model) * visible.extend(1.);
        assert!((recovered.truncate() / recovered.z - text_point).length() < 1e-5);
    }

    #[test]
    fn local_edits_survive_saved_data_reload_and_a_different_remote_character() {
        let mut data = Data::default();
        let mut character = Character::default();
        edit_character(&mut character, &mut data, "character-name", "Custom name".into());
        edit_character(&mut character, &mut data, "character-name-en", "Local name".into());
        edit_character(&mut character, &mut data, "character-artist", "Artist".into());
        edit_character(&mut character, &mut data, "character-designer", "Designer".into());
        edit_character(&mut character, &mut data, "character-intro", "First line\nSecond line".into());

        let restored: Data = serde_json::from_str(&serde_json::to_string(&data).unwrap()).unwrap();
        let mut remote = Character::default();
        remote.id = "new_character".into();
        remote.intro = "Remote introduction".into();
        let displayed = displayed_character(&restored, Some(remote), true);
        assert_eq!(displayed.id, "new_character");
        assert_eq!(displayed.name, "Custom name");
        assert_eq!(displayed.name_en_override.as_deref(), Some("Local name"));
        assert_eq!(displayed.artist, "Artist");
        assert_eq!(displayed.designer, "Designer");
        assert_eq!(displayed.intro, "First line\nSecond line");
    }
}

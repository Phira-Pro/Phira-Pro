//! API v6–v7. Scripts build bounded snapshots. The host owns drawing, native layout,
//! hit testing and navigation. Never borrow the runtime across a page callback.
mod animation;
mod assets;
mod draw;
mod input;
pub(crate) mod library;
#[cfg(test)]
mod tests;
mod view;

use super::{invoke, Installed, Runtime, RUNTIME};
use crate::{
    hud::{Cap, PageId},
    icons::Icons,
};
use anyhow::{Context, Result};
use macroquad::prelude::{Rect, Touch, TouchPhase};
use prpr::{
    extensions::Overlay,
    ui::{Ui, CURRENT_FPS},
};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use view::{Permissions, View};

pub(super) use assets::Images;
pub(crate) use input::Response;
pub(crate) use view::{Destination, Navigation};

// Check depth and finite numbers before recursive serde conversion. In particular,
// converting a non-finite float to JSON null would silently remove optional fields.
pub(super) fn check_output(value: &rhai::Dynamic, depth: u8) -> Result<()> {
    anyhow::ensure!(depth <= 24, "界面返回对象嵌套超过 24 层");
    if let Ok(n) = value.as_float() {
        anyhow::ensure!(n.is_finite(), "界面返回值包含非有限数值");
    } else if let Ok(array) = value.as_array_ref() {
        for v in array.iter() {
            check_output(v, depth + 1)?;
        }
    } else if let Ok(map) = value.as_map_ref() {
        for v in map.values() {
            check_output(v, depth + 1)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Screen {
    page: &'static str,
    width: i32,
    height: i32,
    reduced_motion: bool,
}

impl Screen {
    fn new(ui: &Ui, page: &'static str) -> Self {
        Self {
            page,
            width: ui.viewport.2,
            height: ui.viewport.3,
            reduced_motion: crate::get_data().prefer_reduced_motion,
        }
    }

    fn bounds(self) -> Rect {
        let top = self.height as f32 / self.width as f32;
        Rect::new(-1., -top, 2., 2. * top)
    }

    fn menu(self) -> bool {
        !matches!(self.page, "game" | "replay" | "ending" | "song")
    }
}

pub(super) struct Session {
    permissions: Permissions,
    screen: Option<Screen>,
    last_tick: f64,
    state: Value,
    input: input::Input,
    view: View,
    images: Images,
    route: String,
    revision: u64,
    selected: String,
    search: String,
}

impl Session {
    pub(super) fn new(p: &Installed, images: Images) -> Option<Box<Self>> {
        if !p.manifest.permissions.iter().any(|p| p == "ui.render") {
            return None;
        }
        Some(Box::new(Self {
            permissions: Permissions::new(&p.manifest),
            screen: None,
            last_tick: 0.,
            state: p
                .settings
                .get("uiState")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or_else(super::empty_object),
            input: input::Input::default(),
            view: View::default(),
            images,
            route: String::new(),
            selected: String::new(),
            search: String::new(),
            revision: 0,
        }))
    }

    fn leave(&mut self) {
        if self.screen.take().is_some() {
            self.input = input::Input::default();
            self.view = View::default();
        }
    }

    fn update(&mut self, r: &mut Runtime, screen: Screen, time: f64, game: Option<Overlay>, route: &str) -> Result<()> {
        if screen.width < 2 || screen.height < 2 || (screen.page == "game" && !self.permissions.game) {
            self.leave();
            return Ok(());
        }
        let catalogue = screen.menu() && self.permissions.library;
        let (revision, count) = if catalogue { library::info() } else { (0, 0) };
        let first = self.screen != Some(screen) || self.route != route;
        if first {
            self.leave();
        } else if self.revision == revision {
            let hz = self.view.refresh_hz;
            let elapsed = time - self.last_tick;
            if self.input.events.is_empty() && elapsed >= 0. && (hz == 0 || elapsed < 1. / hz as f64) {
                return Ok(());
            }
            if (0.0..1. / 60.).contains(&elapsed) && !self.input.events.is_empty() && self.input.events.iter().all(|e| e["phase"] == "move") {
                return Ok(());
            }
        }
        let mut ctx = json!({
            "api": r.plugin.manifest.api, "page":screen.page, "first":first, "time":time,
            "fps":f32::from_bits(CURRENT_FPS.load(Ordering::Relaxed)), "reduced_motion":screen.reduced_motion,
            "width":2.0, "height":screen.bounds().h, "width_px":screen.width, "height_px":screen.height,
            "state":self.state, "events":std::mem::take(&mut self.input.events), "report":r.report,
            "assets":r.plugin.manifest.assets.get("ui").cloned().unwrap_or_else(super::empty_object),
        });
        if r.plugin.manifest.api >= 7 {
            ctx["route"] = json!(route);
        }
        if catalogue {
            if !self.selected.is_empty() && !library::known(&self.selected) {
                self.selected.clear();
            }
            ctx["library"] = json!({"count":count,"revision":revision});
            ctx["selected"] = json!(self.selected);
            ctx["search"] = json!(self.search);
        }
        if let Some(Overlay::Game {
            time,
            duration,
            combo,
            score,
            accuracy,
        }) = game.filter(|_| self.permissions.game)
        {
            ctx["game"] = json!({"time":time, "duration":duration, "combo":combo, "score":score, "accuracy":accuracy});
        }
        let mut callback = || invoke(r, "on_ui", &ctx, "ui.render");
        let value = (if catalogue { library::scoped(callback) } else { callback() }).with_context(|| r.error.clone().unwrap_or_default())?;
        let (mut view, state) = View::parse(value, screen, &self.permissions, &r.plugin.manifest.assets["uiImages"])?;
        view.timeline.enter(&self.view.timeline, time);
        if let Some(state) = state {
            self.state = state;
        }
        self.view = view;
        self.screen = Some(screen);
        self.route = route.to_owned();
        self.revision = revision;
        self.last_tick = time;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Menu {
    pub active: bool,
    pub replace_page: bool,
}

fn prepare(screen: Option<Screen>, time: f64, game: Option<Overlay>) -> Menu {
    prepare_for(screen, time, game, None)
}

fn prepare_for(screen: Option<Screen>, time: f64, game: Option<Overlay>, panel: Option<&str>) -> Menu {
    prepare_route(screen, time, game, panel, "")
}

fn prepare_route(screen: Option<Screen>, time: f64, game: Option<Overlay>, panel: Option<&str>, route: &str) -> Menu {
    let mut status = Menu::default();
    RUNTIME.with(|list| {
        for r in list.borrow_mut().iter_mut() {
            let Some(mut session) = r.ui.take() else { continue };
            if let Some(screen) = screen.filter(|_| r.error.is_none() && panel.is_none_or(|id| r.plugin.manifest.id == id)) {
                if let Err(error) = session.update(r, screen, time, game, route) {
                    tracing::warn!(id = r.plugin.manifest.id, ?error, "plugin UI suspended");
                    r.error = Some(format!("on_ui: {error:#}"));
                    session.leave();
                }
                let view = &mut session.view;
                view.timeline.sample(time, screen, &mut view.behind, &mut view.nodes);
                status.replace_page |= view.replace_page;
                status.active |= view.replace_page
                    || !view.hide.is_empty()
                    || !view.nodes.is_empty()
                    || !view.slots.is_empty()
                    || !view.behind.is_empty()
                    || view.row_h.is_some();
            } else {
                session.leave();
            }
            r.ui = Some(session);
        }
    });
    status
}

pub(crate) fn reset() {
    prepare(None, 0., None);
}

pub(crate) fn begin_menu(ui: &Ui, page: Option<PageId>, panel: Option<&str>, route: &str, time: f64) -> Menu {
    let screen = if panel.is_some() {
        Some(Screen::new(ui, "panel"))
    } else {
        page.map(|p| Screen::new(ui, p.key()))
    };
    library::begin_frame();
    if screen.is_some()
        && RUNTIME.with(|list| {
            list.borrow()
                .iter()
                .any(|r| r.error.is_none() && r.ui.as_ref().is_some_and(|s| s.permissions.library))
        })
    {
        library::sync(&crate::get_data().charts);
    }
    prepare_route(screen, time, None, panel, route)
}

pub(crate) fn hidden(page: &str, name: &str) -> bool {
    RUNTIME.with(|list| {
        list.borrow()
            .iter()
            .any(|r| active(r, page) && r.ui.as_ref().is_some_and(|s| s.view.replace_page || s.view.hide.contains(name)))
    })
}

pub(crate) fn replaced(page: &str) -> bool {
    RUNTIME.with(|list| {
        list.borrow()
            .iter()
            .any(|r| active(r, page) && r.ui.as_ref().is_some_and(|s| s.view.replace_page))
    })
}

pub(crate) fn custom_transitions() -> bool {
    RUNTIME.with(|list| {
        list.borrow()
            .iter()
            .any(|r| r.error.is_none() && r.ui.as_ref().is_some_and(|s| s.permissions.override_ui))
    })
}

pub(crate) fn background(ui: &mut Ui, icons: &Icons) {
    draw_layer(ui, true, Some(icons));
}

pub(crate) fn foreground(ui: &mut Ui, icons: &Icons) {
    draw_layer(ui, false, Some(icons));
}

fn draw_layer(ui: &mut Ui, behind: bool, icons: Option<&Icons>) {
    RUNTIME.with(|list| {
        for r in list.borrow_mut().iter_mut().filter(|r| r.error.is_none()) {
            let Some(session) = r.ui.as_deref_mut() else { continue };
            let elements = if behind { &session.view.behind } else { &session.view.nodes };
            draw::draw(ui, elements, &mut session.images, icons, session.input.pressed());
        }
    });
}

pub(crate) fn overlay(ui: &mut Ui, time: f64, main: &prpr::scene::Main) {
    if !RUNTIME.with(|list| list.borrow().iter().any(|r| r.ui.is_some() && r.error.is_none())) {
        return;
    }
    let overlay = main.plugin_overlay();
    let page = match overlay {
        Some(Overlay::Game { .. }) => "game",
        Some(Overlay::Replay) => "replay",
        Some(Overlay::Ending) => "ending",
        Some(Overlay::Song) => "song",
        None => {
            // MainScene owns its two menu layers and input between frames.
            RUNTIME.with(|list| {
                for session in list.borrow_mut().iter_mut().filter_map(|r| r.ui.as_deref_mut()) {
                    if session.screen.is_some_and(|s| !s.menu()) {
                        session.leave();
                    }
                }
            });
            return;
        }
    };
    if prepare(Some(Screen::new(ui, page)), time, overlay).active {
        draw_layer(ui, false, None);
    }
}

fn active(r: &Runtime, page: &str) -> bool {
    r.error.is_none() && r.ui.as_ref().and_then(|s| s.screen).is_some_and(|s| s.page == page)
}

// Installation order is also paint order. The last visible matching control wins.
pub(crate) fn touch(page: PageId, touch: &Touch) -> Response {
    touch_page(page.key(), touch)
}

pub(crate) fn touch_panel(touch: &Touch) -> Response {
    touch_page("panel", touch)
}

pub(crate) fn search(owner: &str, text: Option<&str>) -> Option<String> {
    RUNTIME.with(|list| {
        let mut list = list.borrow_mut();
        let r = list.iter_mut().find(|r| r.plugin.manifest.id == owner && r.error.is_none())?;
        let s =
            r.ui.as_deref_mut()
                .filter(|s| s.permissions.library && s.permissions.navigation && s.screen.is_some_and(Screen::menu))?;
        if let Some(text) = text {
            s.search = text.trim().chars().take(64).collect();
            s.input.push(json!({"kind":"search","id":"","value":s.search}));
        }
        Some(s.search.clone())
    })
}

fn touch_page(page: &str, touch: &Touch) -> Response {
    RUNTIME.with(|list| {
        let mut list = list.borrow_mut();
        let mut replace = false;
        if touch.phase == TouchPhase::Started {
            for s in list.iter_mut().filter_map(|r| r.ui.as_deref_mut()) {
                s.input.release(touch.id);
            }
        }
        for r in list.iter_mut().rev().filter(|r| active(r, page)) {
            let s = r.ui.as_deref_mut().unwrap();
            replace |= s.view.replace_page;
            let response = s.input.touch(&s.view.nodes, touch);
            match response {
                Response::Pass => {}
                Response::Open(target) if page != "home" => {
                    return Response::Navigate(Navigation {
                        owner: r.plugin.manifest.id.clone(),
                        target,
                        chart: String::new(),
                        route: String::new(),
                    })
                }
                Response::Navigate(mut action) => {
                    if action.target.chart() {
                        s.selected = action.chart.clone();
                        if action.target == Destination::Select {
                            s.input.push(json!({"id":"","kind":"select","chart":action.chart}));
                            return Response::Consumed;
                        }
                    }
                    action.owner = r.plugin.manifest.id.clone();
                    return Response::Navigate(action);
                }
                other => return other,
            }
        }
        if replace {
            Response::Consumed
        } else {
            Response::Pass
        }
    })
}

pub(crate) fn slot(page: &str, name: &str, cap: Cap, original: Rect) -> Rect {
    RUNTIME.with(|list| {
        list.borrow()
            .iter()
            .rev()
            .filter(|r| active(r, page))
            .find_map(|r| {
                let s = r.ui.as_ref()?;
                Some(s.view.slots.get(name)?.resolve(s.screen?.bounds(), cap, original))
            })
            .unwrap_or(original)
    })
}

pub(crate) fn row_height(page: &str) -> Option<f32> {
    RUNTIME.with(|list| {
        list.borrow()
            .iter()
            .rev()
            .filter(|r| active(r, page))
            .find_map(|r| r.ui.as_ref()?.view.row_h)
    })
}

// Only the native manager can persist a snapshot. Saving one plugin must not
// reload the others and lose their unsaved UI changes.
pub(crate) fn save_state(id: &str) -> Result<()> {
    RUNTIME.with(|list| {
        let mut list = list.borrow_mut();
        let r = list
            .iter_mut()
            .find(|r| r.plugin.manifest.id == id && r.error.is_none())
            .context("请先启用插件并确认运行正常")?;
        let state = &r.ui.as_ref().context("该插件未声明 ui.render")?.state;
        let mut installed = super::read_index()?;
        let p = installed.iter_mut().find(|p| p.manifest.id == id).context("插件已不存在")?;
        anyhow::ensure!(p.settings.is_object() && r.plugin.settings.is_object(), "插件设置格式无效");
        p.settings["uiState"] = state.clone();
        anyhow::ensure!(serde_json::to_vec(&p.settings)?.len() <= 16 << 10, "合并界面状态后设置超过 16 KiB");
        super::write_index(&installed)?;
        std::sync::Arc::make_mut(&mut r.plugin).settings["uiState"] = state.clone();
        Ok(())
    })
}

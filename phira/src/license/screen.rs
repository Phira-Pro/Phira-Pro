prpr_l10n::tl_file!("license");

use super::{device::Device, Action, Api, CachedAuthorization, Failure, Outcome, Status};
use crate::{get_data, icons::Icons, login::Login, popup::ChooseButton, selectable_langs};
use anyhow::Result;
use inputbox::InputBox;
use macroquad::prelude::*;
use prpr_l10n::{LANG_IDENTS, LANG_NAMES};
use prpr::{
    ext::RectExt,
    scene::{copy_to_clipboard, request_input, return_input, take_input, Scene},
    task::Task,
    time::TimeManager,
    ui::Ui,
};
use std::{
    borrow::Cow,
    cell::RefCell,
    rc::Rc,
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    time::{Duration, Instant},
};

static MANAGE_REQUEST: AtomicBool = AtomicBool::new(false);

pub(crate) fn request_management() {
    MANAGE_REQUEST.store(true, Ordering::Relaxed);
}

#[derive(Clone)]
pub(crate) struct Gate(Rc<RefCell<State>>);

struct State {
    api: Arc<Api>,
    player: Option<i32>,
    authorized: bool,
    online: bool,
    enter: bool,
    auto_enter: bool,
    wake: Instant,
    task: Option<(Action, Task<Result<Outcome, Failure>>)>,
    status: Option<Status>,
    error: Option<Failure>,
}

impl Gate {
    pub(crate) fn new() -> Result<Self> {
        let api = Arc::new(Api::new(Arc::new(Device::load()?))?);
        Ok(Self(Rc::new(RefCell::new(State {
            api,
            player: None,
            authorized: false,
            online: false,
            enter: false,
            auto_enter: true,
            wake: Instant::now(),
            task: None,
            status: None,
            error: None,
        }))))
    }

    pub(crate) fn refresh(&self) {
        self.0.borrow_mut().wake = Instant::now();
    }

    pub(crate) fn tick(&self) {
        let mut state = self.0.borrow_mut();
        let player = get_data().tokens.as_ref().and(get_data().me.as_ref()).map(|user| user.id);
        if player != state.player {
            let was_signed_in = state.player.is_some();
            state.player = player;
            state.authorized = false;
            state.online = false;
            state.enter = false;
            state.status = None;
            state.error = None;
            state.task = None;
            state.wake = Instant::now();
            if was_signed_in {
                state.auto_enter = false;
                state.erase_local();
                state.api = Arc::new(state.api.new_session());
            }
        }
        if let Some((action, result)) = state.task.as_mut().and_then(|(action, task)| task.take().map(|result| (*action, result))) {
            state.task = None;
            let next = if matches!(result, Err(Failure::Unavailable)) { 15 } else { 45 };
            state.wake = Instant::now() + Duration::from_secs(next);
            match result {
                Ok(outcome) => state.apply(outcome),
                Err(error) => state.failed(action, error),
            }
            if state.authorized && state.auto_enter {
                state.enter = true;
                state.auto_enter = false;
            }
        }
        if state.task.is_none() && state.player.is_some() && state.wake <= Instant::now() {
            state.start(Action::Status, None);
        }
    }

    pub(crate) fn open_management(&self) -> bool {
        if !MANAGE_REQUEST.swap(false, Ordering::Relaxed) {
            return false;
        }
        let mut state = self.0.borrow_mut();
        state.auto_enter = false;
        state.enter = false;
        state.wake = Instant::now();
        true
    }

    pub(crate) fn authorized(&self) -> bool {
        self.0.borrow().authorized
    }

    pub(crate) fn take_enter(&self) -> bool {
        let mut state = self.0.borrow_mut();
        std::mem::take(&mut state.enter) && state.authorized
    }
}

impl State {
    fn start(&mut self, action: Action, code: Option<String>) {
        let Some(player) = self.player else { return };
        if self.task.is_some() {
            return;
        }
        if action == Action::Unbind {
            // Once the device asks to unlink itself, an interrupted response
            // must not allow it to reuse its previous offline authorization.
            if !self.online {
                self.error = Some(Failure::Unavailable);
                return;
            }
            if let Err(error) = CachedAuthorization::clear() {
                self.error = Some(Failure::Local(error));
                return;
            }
            self.authorized = false;
        }
        if action != Action::Status {
            self.auto_enter = false;
        }
        let api = Arc::clone(&self.api);
        self.task = Some((action, Task::new(async move { api.request(player, action, code).await })));
        self.error = None;
    }

    fn erase_local(&mut self) {
        if let Err(error) = CachedAuthorization::clear() {
            self.error = Some(Failure::Local(error));
        }
    }

    fn apply(&mut self, mut outcome: Outcome) {
        self.online = true;
        self.error = None;
        self.authorized = outcome.status.authorized();
        if let Some(authorization) = outcome.authorization {
            if let Err(error) = authorization.save() {
                self.authorized = false;
                self.error = Some(Failure::Local(error));
            }
        } else {
            self.erase_local();
        }
        if outcome.status.pair_code.is_none() {
            outcome.status.pair_code = self.status.as_mut().and_then(|status| status.pair_code.take());
        }
        self.status = Some(outcome.status);
    }

    fn failed(&mut self, action: Action, error: Failure) {
        match &error {
            Failure::Unavailable => {
                self.online = false;
                self.authorized = self.player.is_some_and(|player| CachedAuthorization::read()
                    .is_some_and(|cache| cache.verified(player, &self.api.device).is_ok()));
            }
            Failure::LoginExpired => {
                self.authorized = false;
                self.erase_local();
                crate::force_logout();
            }
            Failure::Code(code) if matches!(code.as_str(), "account_inactive" | "account_revoked" | "device_not_bound" | "device_blocked") => {
                self.authorized = false;
                self.erase_local();
            }
            Failure::Local(error) => {
                tracing::warn!(%error, "Device authorization could not be processed");
                if action == Action::Status {
                    self.authorized = false;
                }
            }
            _ if action == Action::Status => self.authorized = false,
            _ => {}
        }
        self.error = Some(error);
    }
}

pub(crate) struct Screen {
    gate: Gate,
    login: Login,
    language: ChooseButton,
    code: String,
    confirm_unlink: bool,
}

impl Screen {
    pub(crate) fn new(gate: Gate, icons: Arc<Icons>) -> Self {
        let current = prpr_l10n::locale_order()[0];
        let language = ChooseButton::new()
            .with_options(selectable_langs().map(|id| LANG_NAMES[id].to_owned()).collect())
            .with_selected(selectable_langs().position(|id| id == current).unwrap_or_default())
            .with_compact_popup()
            .with_popup_height(0.56);
        Self {
            gate,
            login: Login::new(icons),
            language,
            code: String::new(),
            confirm_unlink: false,
        }
    }
}

pub(crate) fn management_label() -> Cow<'static, str> {
    tl!("authorization-title")
}

fn error_text(error: &Failure) -> Cow<'static, str> {
    tl!(match error {
        Failure::Unavailable => "authorization-error-unavailable",
        Failure::LoginExpired => "authorization-error-login-expired",
        Failure::Local(_) => "authorization-error-local",
        Failure::Code(code) => match code.as_str() {
            "activation_code_unavailable" => "authorization-error-code",
            "device_limit" => "authorization-error-device-limit",
            "device_blocked" => "authorization-device-blocked",
            "account_revoked" => "authorization-account-revoked",
            "official_account_required" => "authorization-official-required",
            _ => "authorization-error-request",
        },
    })
}

impl Scene for Screen {
    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        let t = tm.now() as f32;
        Ok(self.login.touch(touch, t) || self.language.top_touch(touch, t) || self.language.touch(touch, t))
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        let t = tm.now() as f32;
        self.login.update(t)?;
        self.language.update(t);
        if self.language.changed() {
            if let Some(id) = selectable_langs().nth(self.language.selected()) {
                let language = LANG_IDENTS[id].clone();
                crate::get_data_mut().language = Some(language.to_string());
                prpr_l10n::set_prefered_locale(Some(language));
                crate::save_data()?;
            }
        }
        if let Some((id, value)) = take_input() {
            if id == "phira-pro-activation-code" {
                self.code = value.trim().to_owned();
            } else {
                return_input(id, value);
            }
        }
        Ok(())
    }

    fn render(&mut self, tm: &mut TimeManager, ui: &mut Ui) -> Result<()> {
        set_camera(&ui.camera());
        let t = tm.now() as f32;
        let mut state = self.gate.0.borrow_mut();
        let top = ui.top;
        let scale = (top / 0.64).min(1.);
        let y = |value: f32| value * scale;
        let width = 1.56;
        let left = -width / 2.;
        ui.fill_rect(Rect::new(-1., -top, 2., top * 2.), Color::from_hex_rgb(0x111c2b));
        ui.fill_path(&Rect::new(left, y(-0.57), width, y(1.14)).rounded(0.035), Color::from_hex_rgb(0x1b2b3d));
        ui.text("Phira Pro").pos(left + 0.12, y(-0.45)).size(0.94).anchor(0., 0.5).color(WHITE).draw();
        let language_rect = Rect::new(left + width - 0.60, y(-0.50), 0.48, y(0.10));
        let language_label = tl!("authorization-language");
        self.language.render_control(ui, language_rect, t, Some(language_label.as_ref()));
        ui.text(management_label()).pos(left + 0.12, y(-0.34)).size(0.49).anchor(0., 0.5).color(Color::from_hex_rgb(0x75d9ce)).draw();

        if let Some(player) = state.player {
            let name = get_data().me.as_ref().map_or("", |me| me.name.as_str());
            ui.text(format!("{name} (#{player})")).pos(left + 0.12, y(-0.225)).size(0.49).max_width(1.3).draw();
        }
        let status = state.status.as_ref();
        let official = super::is_official_server();
        let subtitle = tl!(if !official {
            "authorization-official-required"
        } else if state.player.is_none() {
            "authorization-sign-in-required"
        } else if state.authorized && state.online {
            "authorization-device-authorized"
        } else if state.authorized {
            "authorization-device-offline"
        } else {
            match status.map(|status| (status.account.as_str(), status.device.as_str())) {
                Some(("revoked", _)) => "authorization-account-revoked",
                Some(("inactive", _)) => "authorization-account-inactive",
                Some((_, "blocked")) => "authorization-device-blocked",
                Some(_) => "authorization-device-required",
                None => "authorization-checking",
            }
        });
        ui.text(subtitle).pos(left + 0.12, y(-0.13)).size(0.46 * scale).max_width(1.3).multiline().draw();

        if let Some(status) = status {
            if status.account == "active" && !status.devices.is_empty() {
                let descriptions = status.devices.iter().map(|device| {
                    let label = format!("{} ({})", device.label, device.fingerprint);
                    if device.current {
                        tl!("authorization-current-device", "device" => label)
                    } else {
                        label
                    }
                }).collect::<Vec<_>>().join("  /  ");
                ui.text(descriptions).pos(left + 0.12, y(-0.045)).size(0.38).max_width(1.3).multiline().draw();
            }
            if let Some(pair_code) = status.pair_code.as_ref() {
                ui.text(pair_code).pos(left + 0.12, y(0.045)).size(0.39).max_width(1.3).draw();
                if ui.button("license-copy-pairing", Rect::new(0.34, y(0.02), 0.31, y(0.08)), tl!("authorization-copy")) {
                    copy_to_clipboard(pair_code)?;
                }
            }
        }
        if let Some(error) = &state.error {
            ui.text(error_text(error)).pos(left + 0.12, y(0.14)).size(0.38 * scale).multiline().max_width(1.3)
                .color(Color::from_hex_rgb(0xffbda8)).draw();
        }
        let first = Rect::new(left + 0.12, y(0.245), 0.63, y(0.102));
        let second = Rect::new(0.04, first.y, first.w, first.h);
        if state.task.is_some() {
            ui.text(tl!("authorization-connecting")).pos(left + 0.12, y(0.29)).size(0.43).draw();
        } else if !official {
            if ui.button("license-use-official", first, tl!("authorization-use-official")) {
                crate::get_data_mut().config.api_url.clear();
                state.erase_local();
                crate::force_logout();
                crate::save_data()?;
            }
        } else if state.player.is_none() {
            if ui.button("license-login", first, tl!("authorization-sign-in")) {
                self.login.enter(t);
            }
        } else if self.confirm_unlink {
            if ui.button("license-confirm", first, tl!("authorization-confirm-unlink")) {
                self.confirm_unlink = false;
                state.start(Action::Unbind, None);
            }
            if ui.button("license-cancel", second, ttl!("cancel")) {
                self.confirm_unlink = false;
            }
        } else if state.authorized {
            if ui.button("license-continue", first, tl!("authorization-enter")) {
                state.enter = true;
            }
            if state.online && ui.button("license-unlink", second, tl!("authorization-unlink")) {
                self.confirm_unlink = true;
            }
        } else if state.online {
            match state.status.as_ref().map(|status| (status.account.as_str(), status.device.as_str())) {
                Some(("inactive", _)) => {
                    let label = tl!(if self.code.is_empty() { "authorization-input-code" } else { "authorization-edit-code" });
                    if ui.button("license-code", first, label) {
                        request_input("phira-pro-activation-code", InputBox::new().default_text(&self.code));
                    }
                    if !self.code.is_empty() && ui.button("license-redeem", second, tl!("authorization-redeem")) {
                        state.start(Action::Redeem, Some(std::mem::take(&mut self.code)));
                    }
                }
                Some(("active", device)) => {
                    if device != "blocked" && ui.button("license-bind", first, tl!("authorization-bind")) {
                        state.start(Action::Bind, None);
                    }
                    if ui.button("license-pair", second, tl!("authorization-pair")) {
                        state.start(Action::Pair, None);
                    }
                }
                _ => {}
            }
        }
        if state.player.is_some() && state.task.is_none() {
            let lower = |r: Rect| Rect::new(r.x, y(0.405), r.w, r.h);
            if ui.button("license-retry", lower(first), tl!("authorization-retry")) {
                state.start(Action::Status, None);
            }
            if ui.button("license-logout", lower(second), tl!("authorization-sign-out")) {
                state.erase_local();
                crate::force_logout();
            }
        }
        drop(state);
        self.language.render_top(ui, t, 1.);
        self.login.render(ui, t);
        Ok(())
    }
}

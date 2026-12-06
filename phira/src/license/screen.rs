use super::{device::Device, Action, Api, CachedAuthorization, Failure, Outcome, Status};
use crate::{get_data, icons::Icons, login::Login};
use anyhow::Result;
use inputbox::InputBox;
use macroquad::prelude::*;
use prpr::{
    ext::RectExt,
    scene::{copy_to_clipboard, request_input, return_input, take_input, Scene},
    task::Task,
    time::TimeManager,
    ui::Ui,
};
use std::{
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
    code: String,
    confirm_unlink: bool,
}

impl Screen {
    pub(crate) fn new(gate: Gate, icons: Arc<Icons>) -> Self {
        Self { gate, login: Login::new(icons), code: String::new(), confirm_unlink: false }
    }
}

fn text<'a>(chinese: bool, zh: &'a str, english: &'a str) -> &'a str {
    if chinese { zh } else { english }
}

fn chinese() -> bool {
    get_data().language.as_deref().is_some_and(|language| language.starts_with("zh"))
}

pub(crate) fn management_label() -> &'static str {
    text(chinese(), "授权与设备", "Authorization & devices")
}

fn error_text(error: &Failure, zh: bool) -> &str {
    let copy = |cn, en| text(zh, cn, en);
    match error {
        Failure::Unavailable => copy("无法连接授权服务，请检查网络后重试。", "Authorization server unavailable. Check your connection and try again."),
        Failure::LoginExpired => copy("登录已过期，请重新登录 Phira。", "Your session expired. Sign in to Phira again."),
        Failure::Local(_) => copy("无法验证或保存设备授权。", "The device authorization could not be verified or saved."),
        Failure::Code(code) => match code.as_str() {
            "activation_code_unavailable" => copy("激活码无效、已使用、已过期或已回收。", "This code is invalid, used, expired or revoked."),
            "device_limit" => copy("已授权两台设备。请在原设备上解绑，或联系管理员。", "Two devices are authorized. Unlink one on that device or contact an administrator."),
            "device_blocked" => copy("此设备已被强制解绑，请联系管理员。", "An administrator must authorize this device again."),
            "account_revoked" => copy("账号激活已撤销，请联系管理员。", "Account activation was revoked. Contact an administrator."),
            "official_account_required" => copy("请使用官方 Phira 账号和服务地址登录。", "Sign in with an official Phira account."),
            _ => copy("操作失败，请重新验证后重试。", "The request failed. Verify your device and try again."),
        },
    }
}

impl Scene for Screen {
    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        Ok(self.login.touch(touch, tm.now() as f32))
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.login.update(tm.now() as f32)?;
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
        let zh = chinese();
        let copy = |cn, en| text(zh, cn, en);
        let mut state = self.gate.0.borrow_mut();
        let top = ui.top;
        let scale = (top / 0.64).min(1.);
        let y = |value: f32| value * scale;
        let width = 1.56;
        let left = -width / 2.;
        ui.fill_rect(Rect::new(-1., -top, 2., top * 2.), Color::from_hex_rgb(0x111c2b));
        ui.fill_path(&Rect::new(left, y(-0.57), width, y(1.14)).rounded(0.035), Color::from_hex_rgb(0x1b2b3d));
        ui.text("Phira Pro").pos(left + 0.12, y(-0.45)).size(0.94).anchor(0., 0.5).color(WHITE).draw();
        ui.text(management_label()).pos(left + 0.12, y(-0.34)).size(0.49).anchor(0., 0.5).color(Color::from_hex_rgb(0x75d9ce)).draw();

        if let Some(player) = state.player {
            let name = get_data().me.as_ref().map_or("", |me| me.name.as_str());
            ui.text(format!("{name}  ·  #{player}")).pos(left + 0.12, y(-0.225)).size(0.49).max_width(1.3).draw();
        }
        let status = state.status.as_ref();
        let official = super::is_official_server();
        let subtitle = if !official {
            copy("使用官方 Phira 服务登录并验证账号。", "Use the official Phira server to sign in and verify your account.")
        } else if state.player.is_none() {
            copy("登录 Phira 账号以验证授权。", "Sign in to Phira to verify your authorization.")
        } else if state.authorized {
            if state.online { copy("本机已授权。", "This device is authorized.") }
            else { copy("本机已授权 · 离线", "This device is authorized · Offline") }
        } else {
            match status.map(|status| (status.account.as_str(), status.device.as_str())) {
                Some(("revoked", _)) => copy("账号激活已撤销，请联系管理员。", "Account activation was revoked. Contact an administrator."),
                Some(("inactive", _)) => copy("账号尚未激活，请兑换激活码。", "Redeem an activation code for this account."),
                Some((_, "blocked")) => copy("本机需要管理员重新授权。", "An administrator must authorize this device again."),
                Some(_) => copy("请授权本机后进入 Phira Pro。", "Authorize this device to enter Phira Pro."),
                None => copy("正在检查账号和设备授权。", "Checking account and device authorization."),
            }
        };
        ui.text(subtitle).pos(left + 0.12, y(-0.13)).size(0.46).max_width(1.3).multiline().draw();

        if let Some(status) = status {
            if status.account == "active" && !status.devices.is_empty() {
                let descriptions = status.devices.iter().map(|device| {
                    let current = if device.current { copy("（本机）", " (this device)") } else { "" };
                    format!("{} · {}{current}", device.label, device.fingerprint)
                }).collect::<Vec<_>>().join("  /  ");
                ui.text(descriptions).pos(left + 0.12, y(-0.045)).size(0.38).max_width(1.3).multiline().draw();
            }
            if let Some(pair_code) = status.pair_code.as_ref() {
                ui.text(pair_code).pos(left + 0.12, y(0.045)).size(0.39).max_width(1.3).draw();
                if ui.button("license-copy-pairing", Rect::new(0.43, y(0.02), 0.22, y(0.08)), copy("复制", "Copy")) {
                    copy_to_clipboard(pair_code)?;
                }
            }
        }
        if let Some(error) = &state.error {
            ui.text(error_text(error, zh)).pos(left + 0.12, y(0.14)).size(0.38).multiline().max_width(1.3)
                .color(Color::from_hex_rgb(0xffbda8)).draw();
        }
        let first = Rect::new(left + 0.12, y(0.245), 0.63, y(0.102));
        let second = Rect::new(0.04, first.y, first.w, first.h);
        if state.task.is_some() {
            ui.text(copy("正在连接…", "Connecting…")).pos(left + 0.12, y(0.29)).size(0.43).draw();
        } else if !official {
            if ui.button("license-use-official", first, copy("切换到官方 Phira", "Use official Phira")) {
                crate::get_data_mut().config.api_url.clear();
                state.erase_local();
                crate::force_logout();
                crate::save_data()?;
            }
        } else if state.player.is_none() {
            if ui.button("license-login", first, copy("登录 Phira", "Sign in to Phira")) {
                self.login.enter(tm.now() as f32);
            }
        } else if self.confirm_unlink {
            if ui.button("license-confirm", first, copy("确认解绑本机", "Confirm unlink")) {
                self.confirm_unlink = false;
                state.start(Action::Unbind, None);
            }
            if ui.button("license-cancel", second, copy("取消", "Cancel")) {
                self.confirm_unlink = false;
            }
        } else if state.authorized {
            if ui.button("license-continue", first, copy("进入 Phira Pro", "Enter Phira Pro")) {
                state.enter = true;
            }
            if state.online && ui.button("license-unlink", second, copy("解绑本机", "Unlink this device")) {
                self.confirm_unlink = true;
            }
        } else if state.online {
            match state.status.as_ref().map(|status| (status.account.as_str(), status.device.as_str())) {
                Some(("inactive", _)) => {
                    let label = if self.code.is_empty() { copy("输入激活码", "Enter activation code") } else { copy("修改激活码", "Edit activation code") };
                    if ui.button("license-code", first, label) {
                        request_input("phira-pro-activation-code", InputBox::new().default_text(&self.code));
                    }
                    if !self.code.is_empty() && ui.button("license-redeem", second, copy("兑换", "Redeem")) {
                        state.start(Action::Redeem, Some(std::mem::take(&mut self.code)));
                    }
                }
                Some(("active", device)) => {
                    if device != "blocked" && ui.button("license-bind", first, copy("授权本机", "Authorize this device")) {
                        state.start(Action::Bind, None);
                    }
                    if ui.button("license-pair", second, copy("生成配对码", "Create pairing code")) {
                        state.start(Action::Pair, None);
                    }
                }
                _ => {}
            }
        }
        if state.player.is_some() && state.task.is_none() {
            let lower = |r: Rect| Rect::new(r.x, y(0.405), r.w, r.h);
            if ui.button("license-retry", lower(first), copy("重新验证", "Verify again")) {
                state.start(Action::Status, None);
            }
            if ui.button("license-logout", lower(second), copy("退出账号", "Sign out")) {
                state.erase_local();
                crate::force_logout();
            }
        }
        drop(state);
        self.login.render(ui, tm.now() as f32);
        Ok(())
    }
}

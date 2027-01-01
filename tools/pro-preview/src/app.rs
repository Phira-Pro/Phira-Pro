use crate::{
    model::Model,
    paint::{fill, label, string, Hit, Painter},
    scroll::{ListSpec, Scroller},
};
use macroquad::prelude::*;
use serde_json::{json, Value};

const RATIOS: [(&str, f32); 4] = [("16:9", 16. / 9.), ("20:9", 20. / 9.), ("21:9", 21. / 9.), ("4:3", 4. / 3.)];
const ACCENT: Color = Color::new(0.89, 0.19, 0.51, 1.);
const DIM: Color = Color::new(0.75, 0.79, 0.86, 1.);
const BG: Color = Color::new(0.044, 0.048, 0.068, 1.);

pub enum Dialog {
    Search { key: String, text: String },
    Chart { title: &'static str, name: String, mods: String },
    Native(&'static str),
}
struct Press {
    hit: Hit,
    origin: Vec2,
    moved: bool,
    list: bool,
    last_x: f32,
}
pub struct App {
    pub model: Model,
    pub painter: Painter,
    pub dialog: Option<Dialog>,
    ratio: usize,
    empty: bool,
    english: bool,
    press: Option<Press>,
    pub list: Scroller,
}

impl App {
    pub fn new() -> Self {
        let mut app = Self {
            model: Model::new(false),
            painter: Painter::new(),
            dialog: None,
            ratio: 0,
            empty: false,
            english: std::env::args().any(|arg| arg == "--english"),
            press: None,
            list: Scroller::default(),
        };
        app.update(None);
        app
    }
    fn update(&mut self, event: Option<Value>) {
        self.model.ctx["locale"] = json!(if self.english { "en-US" } else { "zh-CN" });
        self.model.update(RATIOS[self.ratio].1, get_time(), event);
        let spec = self.model.view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|n| n.get("scroll_list"))
            .map(|v| serde_json::from_value::<ListSpec>(v.clone()).unwrap());
        self.list.bind(spec.as_ref(), self.model.ctx["reduced_motion"] == true);
    }
    fn toolbar_scale(&self) -> f32 {
        let limit = (screen_width() / 1280.).clamp(1., 1.6);
        (screen_width() / 800.).min(screen_height() / 350.).clamp(0.01, limit)
    }
    pub fn stage(&self) -> Rect {
        let bar = 46. * self.toolbar_scale();
        let a = RATIOS[self.ratio].1;
        let w = screen_width().min((screen_height() - bar) * a).max(1.);
        Rect::new((screen_width() - w) * 0.5, (screen_height() + bar - w / a) * 0.5, w, w / a)
    }
    fn button(p: &mut Painter, id: &str, title: &str, r: Rect, scale: f32, active: bool) {
        fill(r, 6. * scale, if active { ACCENT } else { Color::from_hex_rgb(0x333442) });
        label(p.font, title, r, 15. * scale, 0.5, WHITE, active);
        p.hits.push(Hit {
            rect: r,
            node: json!({"id":id}),
        });
    }
    fn toolbar(&mut self) {
        let tr = |zh: &'static str, en: &'static str| if self.english { en } else { zh };
        let k = self.toolbar_scale();
        let p = &mut self.painter;
        let w = screen_width();
        draw_rectangle(0., 0., w, 46. * k, Color::from_hex_rgb(0x1d1e29));
        let mut right = w - 12. * k;
        let mut button = |id: &str, title: &str, span: f32, active: bool| {
            right -= span * k;
            Self::button(p, id, title, Rect::new(right, 7. * k, span * k, 32. * k), k, active);
            right -= 6. * k;
        };
        button("@back", tr("返回  Esc", "Back  Esc"), 92., false);
        button("@reset", tr("重置", "Reset"), 64., false);
        button(
            "@empty",
            if self.empty {
                tr("恢复样例", "Samples")
            } else {
                tr("空谱库", "Empty")
            },
            96.,
            self.empty,
        );
        button("@language", tr("EN", "中文"), 53., false);
        right -= 12. * k;
        for (i, (title, _)) in RATIOS.iter().enumerate().rev() {
            let span = 62. * k;
            right -= span;
            Self::button(p, &format!("@ratio{i}"), title, Rect::new(right, 7. * k, span, 32. * k), k, self.ratio == i);
            right -= 6. * k;
        }
        label(p.font, "PRO", Rect::new(17. * k, 0., 48. * k, 46. * k), 19. * k, 0., Color::from_hex_rgb(0xff79ad), true);
        label(
            p.font,
            if self.empty {
                tr("离线预览   /   空谱库", "Preview  /  Empty")
            } else {
                tr("离线预览   /   12 首样例", "Preview  /  12 charts")
            },
            Rect::new(72. * k, 0., right - 78. * k, 46. * k),
            15. * k,
            0.,
            DIM,
            false,
        );
    }

    fn overlay(&mut self) {
        let tr = |zh: &'static str, en: &'static str| if self.english { en } else { zh };
        let Some(dlg) = &self.dialog else { return };
        let p = &mut self.painter;
        p.hits.clear();
        let screen = Rect::new(0., 0., screen_width(), screen_height());
        fill(screen, 0., Color::new(0.015, 0.02, 0.05, 0.72));
        p.hits.push(Hit {
            rect: screen,
            node: json!({"id":"@cancel"}),
        });
        let k = (screen.w / 590.).min(screen.h / 340.).min(1.16);
        let area = |x: f32, y: f32, w: f32, h: f32| Rect::new(screen.w * 0.5 + (x - 259.) * k, screen.h * 0.5 + (y - 118.) * k, w * k, h * k);
        let panel = area(0., 0., 518., 236.);
        fill(panel, 16. * k, Color::from_hex_rgb(0x252634));
        p.hits.push(Hit {
            rect: panel,
            node: json!({"id":"@panel"}),
        });
        let line = |text: &str, y: f32, size: f32, color: Color, bold: bool| label(p.font, text, area(28., y, 462., 32.), size * k, 0., color, bold);
        let mut confirm = tr("返回预览", "Back");
        match dlg {
            Dialog::Search { key, text } => {
                line(
                    if key == "mod_search" {
                        tr("搜索模组或缩写", "Search mods or codes")
                    } else {
                        tr("搜索曲名、曲师或谱师", "Search songs, artists or mappers")
                    },
                    18.,
                    22.,
                    WHITE,
                    true,
                );
                fill(area(28., 64., 462., 50.), 7. * k, Color::from_hex_rgb(0x161722));
                label(p.font, &format!("{text}│"), area(41., 64., 436., 50.), 20. * k, 0., WHITE, false);
                line(
                    tr("Enter 搜索    ·    Esc 取消    ·    Ctrl + V 粘贴", "Enter to search   ·   Esc to cancel   ·   Ctrl + V to paste"),
                    121.,
                    15.,
                    DIM,
                    false,
                );
                Self::button(p, "@clear", tr("清空", "Clear"), area(28., 170., 104., 42.), 1.06 * k, false);
                Self::button(p, "@cancel", tr("取消", "Cancel"), area(242., 170., 104., 42.), 1.06 * k, false);
                confirm = tr("搜索", "Search");
            }
            Dialog::Chart { title, name, mods } => {
                line(title, 18., 18., Color::from_hex_rgb(0xff83b6), true);
                line(name, 59., 24., WHITE, true);
                line(mods, 92., 17., WHITE, false);
                line(
                    tr("样例数据仅用于检查界面传参，不进入实际对局。", "This preview uses sample data. Gameplay is disabled."),
                    128.,
                    15.,
                    DIM,
                    false,
                );
            }
            Dialog::Native(page) => {
                line(page, 20., 22., WHITE, true);
                line(tr("此入口指向 Phira Pro 客户端。", "This opens in the Phira Pro client."), 69., 18., WHITE, false);
                line(tr("离线预览只展示主题和样例数据。", "The preview shows the theme with sample data."), 107., 16., DIM, false);
            }
        }
        Self::button(p, "@ok", confirm, area(358., 170., 132., 42.), 1.06 * k, true);
    }

    pub fn draw(&mut self, now: f64) {
        if let Some(event) = self.list.tick(now) {
            self.update(Some(event));
        }
        let s = self.stage();
        clear_background(BG);
        self.painter.scroll_y = self.list.offset();
        self.painter.view(&self.model.view, s, now);
        if self.dialog.is_none() {
            if let Some(h) = self.hit(mouse_position().into()) {
                if h.node["hover"].as_str().is_some_and(|v| v != "#00000000") {
                    let radius = if h.node["hit_circle"] == true {
                        h.rect.w * 0.5
                    } else {
                        h.node["radius"].as_f64().unwrap_or_default() as f32 * s.w * 0.5
                    };
                    fill(
                        h.rect,
                        radius,
                        Color {
                            a: if self.press.is_some() { 0.18 } else { 0.085 },
                            ..WHITE
                        },
                    );
                }
            }
        }
        // The plugin's play disc deliberately extends beyond the viewport.
        draw_rectangle(0., 0., screen_width(), s.y, BG);
        draw_rectangle(0., s.bottom(), screen_width(), screen_height() - s.bottom(), BG);
        draw_rectangle(0., s.y, s.x, s.h, BG);
        draw_rectangle(s.right(), s.y, screen_width() - s.right(), s.h, BG);
        self.toolbar();
        self.overlay();
    }

    fn hit(&self, point: Vec2) -> Option<&Hit> {
        let inside = self.stage().contains(point);
        self.painter
            .hits
            .iter()
            .rev()
            .find(|h| (inside || h.id().starts_with('@')) && h.contains(point))
    }
    fn nav(&mut self, id: &str, open: &str, key: &str) {
        let event = self.model.navigate(id, open, key);
        self.update(event);
    }
    fn back(&mut self) {
        self.press = None;
        self.list.cancel();
        if self.dialog.take().is_some() {
            return;
        }
        match self.model.back() {
            "back" => self.nav("", "back", ""),
            "" => {}
            id => self.nav(id, "", ""),
        }
    }
    fn submit(&mut self) {
        if let Some(Dialog::Search { key, text }) = self.dialog.take() {
            let text = text.trim();
            self.model.ctx[&key] = json!(text);
            self.update(Some(json!({"kind":key,"id":"","value":text})));
        }
    }
    fn activate(&mut self, n: &Value) {
        let tr = |zh: &'static str, en: &'static str| if self.english { en } else { zh };
        let id = string(&n["id"]);
        match id {
            "@cancel" | "@back" => return self.back(),
            "@panel" => return,
            "@ok" => return self.submit(),
            "@clear" => {
                if let Some(Dialog::Search { text, .. }) = &mut self.dialog {
                    text.clear();
                }
                return;
            }
            "@language" => {
                self.english = !self.english;
                return self.update(None);
            }
            "@reset" | "@empty" => {
                self.empty = id == "@empty" && !self.empty;
                let mut new = Model::new(self.empty);
                if id == "@empty" {
                    // Keep the current screen, filters and layout for side-by-side testing.
                    for key in ["page", "state", "search", "mod_search", "selected"] {
                        new.ctx[key] = self.model.ctx[key].take();
                    }
                }
                new.ctx["reduced_motion"] = self.model.ctx["reduced_motion"].take();
                self.model = new;
                return self.update(None);
            }
            _ => {
                if let Some(v) = id.strip_prefix("@ratio") {
                    self.ratio = v.parse().unwrap();
                    return self.update(None);
                }
            }
        }
        let open = string(&n["open"]);
        match open {
            "" | "library" | "home" | "back" | "select" => self.nav(id, open, string(&n["chart"])),
            "search" | "mod_search" => {
                self.dialog = Some(Dialog::Search {
                    key: open.into(),
                    text: string(&self.model.ctx[open]).into(),
                })
            }
            "play" | "detail" => {
                if let Some(c) = self.model.chart(&n["chart"]) {
                    let mods = n["mods"]
                        .as_array()
                        .or_else(|| c["mods"].as_array())
                        .unwrap()
                        .iter()
                        .map(string)
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    self.dialog = Some(Dialog::Chart {
                        title: if open == "play" {
                            tr("开局参数预览", "Play options")
                        } else {
                            tr("谱面详情预览", "Chart details")
                        },
                        name: format!("{}   /   {}", string(&c["name"]), string(&c["level"])),
                        mods: format!("{}    {}", tr("模组", "Mods"), if mods.is_empty() { tr("无", "None") } else { &mods }),
                    });
                }
            }
            _ => {
                self.dialog = Some(Dialog::Native(match open {
                    "settings" => tr("原生设置", "Game settings"),
                    "plugins" => tr("插件管理", "Plugins"),
                    "favorites" => tr("收藏", "Favorites"),
                    "history" => tr("游玩记录", "History"),
                    "profile" => tr("个人资料", "Profile"),
                    "native_library" => tr("原生谱库", "Chart browser"),
                    "replays" => tr("回放", "Replays"),
                    "respack" => tr("资源包", "Resource packs"),
                    "event" => tr("活动", "Events"),
                    "message" => tr("消息", "Messages"),
                    _ => tr("客户端功能", "Phira Pro"),
                }))
            }
        }
    }

    pub fn down(&mut self, pos: Vec2) {
        self.press = self.hit(pos).map(|h| Press {
            hit: h.clone(),
            origin: pos,
            moved: false,
            list: self.list.handles(string(&h.node["scroll"])),
            last_x: f32::NAN,
        });
        if self.press.as_ref().is_some_and(|p| p.list) {
            self.list.begin(get_time());
        }
    }
    fn scroll(&mut self, steps: i32) {
        self.update(Some(json!({"kind":"scroll","id":"songs","steps":steps})));
    }
    pub fn drag(&mut self, pos: Vec2, release: bool) {
        let threshold = self.stage().w * 0.0225;
        let Some(mut press) = self.press.take() else { return };
        let delta = pos - press.origin;
        press.moved |= delta.length() > threshold;
        let h = &press.hit;
        if press.list {
            let travel = delta * (2. / self.stage().w);
            let moved = self.list.drag(travel.x, travel.y, get_time(), release);
            press.moved |= moved;
            if release
                && !press.moved
                && self
                    .hit(pos)
                    .is_some_and(|other| other.id() == h.id() && other.node["chart"] == h.node["chart"])
            {
                self.activate(&h.node);
            }
        } else if h.node["kind"] == "slider" {
            if press.last_x != pos.x || release {
                press.last_x = pos.x;
                let value = ((pos.x - h.rect.x) / h.rect.w).clamp(0., 1.);
                self.update(Some(json!({"kind":"change","id":h.id(),"value":value,"phase":if release {"end"}else{"move"}})));
            }
        } else if release {
            if !press.moved && self.hit(pos).is_some_and(|other| other.id() == h.id()) {
                self.activate(&h.node);
            } else if h.node["scroll"] == "songs" && delta.y.abs() > threshold.max(delta.x.abs()) {
                self.scroll(if delta.y < 0. { 1 } else { -1 });
            }
        }
        if !release {
            self.press = Some(press);
        }
    }
    pub fn input(&mut self) {
        let typing = matches!(self.dialog, Some(Dialog::Search { .. }));
        while let Some(c) = get_char_pressed() {
            if let Some(Dialog::Search { text, .. }) = &mut self.dialog {
                if !c.is_control() && text.chars().count() < 36 {
                    text.push(c);
                }
            }
        }
        if is_key_pressed(KeyCode::Escape) || is_mouse_button_pressed(MouseButton::Right) {
            return self.back();
        }
        if is_key_pressed(KeyCode::Enter) && self.dialog.is_some() {
            return self.submit();
        }
        if typing {
            if let Some(Dialog::Search { text, .. }) = &mut self.dialog {
                if is_key_pressed(KeyCode::Backspace) {
                    text.pop();
                }
                if is_key_pressed(KeyCode::Delete) {
                    text.clear();
                }
                if (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl)) && is_key_pressed(KeyCode::V) {
                    // Only read text on explicit paste in a focused search field.
                    if let Some(s) = unsafe { get_internal_gl() }.quad_context.clipboard_get() {
                        text.extend(s.chars().filter(|c| !c.is_control()).take(36usize.saturating_sub(text.chars().count())));
                    }
                }
            }
        }
        let pos = mouse_position().into();
        if is_mouse_button_pressed(MouseButton::Left) {
            self.down(pos);
        }
        if self.press.is_some() {
            self.drag(pos, is_mouse_button_released(MouseButton::Left));
        } else {
            let wheel = mouse_wheel().1;
            if wheel != 0. && self.hit(pos).is_some_and(|h| h.node["scroll"] == "songs") {
                if self.list.handles("songs") {
                    self.list.wheel(wheel);
                } else {
                    self.scroll(if wheel < 0. { 1 } else { -1 });
                }
            }
        }
    }
}

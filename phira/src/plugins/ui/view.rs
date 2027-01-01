//! Validate one declarative UI snapshot before publishing any part of it.
use super::{
    animation::{Animation, Timeline},
    assets, library, Screen,
};
use crate::hud::Cap;
use anyhow::{ensure, Context, Result};
use macroquad::prelude::{vec2, Color, Rect, WHITE};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Destination {
    Library,
    Respack,
    Settings,
    Favorites,
    History,
    Replays,
    Plugins,
    Event,
    Message,
    Home,
    Back,
    Page,
    Select,
    Detail,
    Play,
    Search,
    ModSearch,
    NativeLibrary,
    Profile,
}

impl Destination {
    pub fn chart(self) -> bool {
        matches!(self, Self::Select | Self::Detail | Self::Play)
    }
    pub fn legacy(self) -> bool {
        matches!(
            self,
            Self::Library
                | Self::Respack
                | Self::Settings
                | Self::Favorites
                | Self::History
                | Self::Replays
                | Self::Plugins
                | Self::Event
                | Self::Message
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Navigation {
    pub target: Destination,
    pub owner: String,
    pub chart: String,
    pub route: String,
    pub mods: Option<prpr::config::Mods>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Group,
    Rect,
    Circle,
    Line,
    Text,
    Clock,
    Image,
    Progress,
    Button,
    Toggle,
    Slider,
    Drag,
}

impl Kind {
    pub fn interactive(self) -> bool {
        matches!(self, Self::Button | Self::Toggle | Self::Slider | Self::Drag)
    }
}

#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(super) enum Fit {
    #[default]
    Contain,
    Cover,
    Stretch,
}

#[derive(Clone, Copy)]
pub(super) struct Paint(pub Color);

impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let invalid = || serde::de::Error::custom("颜色应为 RGB 整数、#RRGGBB 或 #RRGGBBAA");
        let rgba = match Value::deserialize(d)? {
            Value::Number(n) => (n.as_u64().filter(|n| *n <= 0xffffff).ok_or_else(invalid)? as u32) << 8 | 255,
            Value::String(s) => {
                let s = s.strip_prefix('#').ok_or_else(invalid)?;
                if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(invalid());
                }
                let v = u32::from_str_radix(s, 16).map_err(|_| invalid())?;
                match s.len() {
                    6 => v << 8 | 255,
                    8 => v,
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        };
        let [r, g, b, a] = rgba.to_be_bytes();
        Ok(Self(Color::from_rgba(r, g, b, a)))
    }
}

fn one() -> f32 {
    1.
}
fn size() -> f32 {
    0.45
}
fn stroke() -> f32 {
    0.004
}
fn white() -> Paint {
    Paint(WHITE)
}
fn middle() -> [f32; 2] {
    [0.5; 2]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Node {
    pub kind: Kind,
    #[serde(default)]
    pub id: String,
    pub rect: [f32; 4],
    #[serde(default)]
    anchor: [f32; 2],
    #[serde(default = "one")]
    pub alpha: f32,
    #[serde(default = "white")]
    pub color: Paint,
    pub end_color: Option<Paint>,
    #[serde(default)]
    pub vertical: bool,
    pub border: Option<Paint>,
    #[serde(default = "stroke")]
    pub stroke: f32,
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub text: String,
    #[serde(default = "size")]
    pub size: f32,
    #[serde(default = "middle")]
    pub align: [f32; 2],
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub multiline: bool,
    #[serde(default = "white")]
    pub fg: Paint,
    #[serde(default)]
    pub value: f32,
    #[serde(default)]
    pub checked: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub hit_circle: bool,
    pub hover: Option<Paint>,
    #[serde(default)]
    pub scroll: String,
    scroll_list: Option<super::scroll::ListSpec>,
    #[serde(default)]
    pub scroll_factor: f32,
    pub open: Option<Destination>,
    #[serde(default)]
    pub chart: String,
    #[serde(default, deserialize_with = "super::mods::deserialize")]
    pub mods: Option<prpr::config::Mods>,
    #[serde(default)]
    pub route: String,
    animate: Option<Animation>,
    #[serde(default)]
    pub image: String,
    pub region: Option<[f32; 4]>,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default)]
    clip: bool,
    // Decode one level at a time. Enforce our depth limit before descending.
    #[serde(default)]
    children: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Placement {
    rect: [f32; 4],
    #[serde(default)]
    anchor: [f32; 2],
}

fn place(parent: Rect, [x, y, w, h]: [f32; 4], [ax, ay]: [f32; 2]) -> Rect {
    Rect::new(parent.x + (parent.w - w) * ax + x, parent.y + (parent.h - h) * ay + y, w, h)
}

impl Placement {
    pub fn resolve(&self, screen: Rect, cap: Cap, original: Rect) -> Rect {
        let mut rect = self.rect;
        if !cap.1 {
            rect[2] = original.w;
        }
        if !cap.2 {
            rect[3] = original.h;
        }
        let mut r = place(screen, rect, self.anchor);
        if !cap.0 {
            r.x = original.x;
            r.y = original.y;
        }
        r
    }
}

fn check_rect([x, y, w, h]: [f32; 4], anchor: [f32; 2], line: bool) -> Result<()> {
    ensure!(x.abs() <= 8. && y.abs() <= 8. && anchor.into_iter().all(|v| (0. ..=1.).contains(&v)), "rect 偏移或 anchor 超出范围");
    if line {
        ensure!(w.abs() <= 4. && h.abs() <= 4. && w.hypot(h) >= 0.001, "线段长度无效");
    } else {
        ensure!((0.001..=4.).contains(&w) && (0.001..=4.).contains(&h), "rect 宽高应在 0.001–4 之间");
    }
    Ok(())
}

fn slot_names(page: &str) -> &'static [&'static str] {
    match page {
        "home" => &["play", "event", "respack", "msg", "settings", "char_illu", "music"],
        "library" => &[
            "list",
            "course",
            "topbar",
            "multi",
            "close",
            "import",
            "fav",
            "order",
            "search",
            "pager",
            "prev-page",
            "next-page",
        ],
        "favorites" => &["grid", "topbar"],
        "message" => &["list", "content"],
        "respack" => &["list", "preview"],
        "history" | "blacklist" => &["list"],
        _ => &[],
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Output {
    state: Option<Value>,
    refresh_hz: Option<u8>,
    behind: Vec<Value>,
    nodes: Vec<Value>,
    slots: BTreeMap<String, Placement>,
    row_h: Option<f32>,
    replace_home: bool,
    replace_page: bool,
    hide: BTreeSet<String>,
}

pub(super) struct Element {
    pub node: Node,
    pub hovered: bool,
    pub rect: Rect,
    pub clip: Rect,
    pub track: Option<usize>,
    pub base: Rect,
    pub opacity: f32,
    pub scale: f32,
}

impl Element {
    pub fn hit(&self, position: macroquad::prelude::Vec2) -> bool {
        let r = self.rect;
        self.node.kind.interactive()
            && !self.node.disabled
            && self.node.alpha > 0.
            && r.contains(position)
            && self.clip.contains(position)
            && (!self.node.hit_circle || position.distance_squared(vec2(r.x + r.w * 0.5, r.y + r.h * 0.5)) <= (r.w.min(r.h) * 0.5).powi(2))
    }
}

#[derive(Default)]
pub(super) struct View {
    pub behind: Vec<Element>,
    pub nodes: Vec<Element>,
    pub slots: BTreeMap<String, Placement>,
    pub row_h: Option<f32>,
    pub replace_page: bool,
    pub hide: BTreeSet<String>,
    pub timeline: Timeline,
    pub refresh_hz: u8,
}

#[derive(Default)]
pub(super) struct Permissions {
    pub menu_widgets: bool,
    pub button_effects: bool,
    pub interact: bool,
    pub layout: bool,
    pub game: bool,
    pub override_ui: bool,
    pub library: bool,
    pub navigation: bool,
    pub animation: bool,
}

impl Permissions {
    pub fn new(m: &super::super::Manifest) -> Self {
        let has = |name: &str| m.permissions.iter().any(|p| p == name);
        Self {
            menu_widgets: m.api >= 7,
            button_effects: m.api >= 7 && has("ui.interact"),
            interact: has("ui.interact"),
            layout: has("ui.layout"),
            game: has("ui.game"),
            override_ui: has("ui.override"),
            library: has("library.read"),
            navigation: has("navigation"),
            animation: has("ui.animation"),
        }
    }
}

struct Builder<'a> {
    can_interact: bool,
    home: bool,
    menu: bool,
    images: &'a Value,
    permissions: &'a Permissions,
    timeline: &'a mut Timeline,
    ids: BTreeSet<String>,
    max_nodes: usize,
    count: usize,
    chars: usize,
}

impl Builder<'_> {
    fn append(
        &mut self,
        dst: &mut Vec<Element>,
        items: Vec<Value>,
        parent: Rect,
        clip: Rect,
        alpha: f32,
        depth: u8,
        ancestor: Option<usize>,
    ) -> Result<()> {
        ensure!(depth <= 6, "最多嵌套 6 层 group");
        for item in items {
            self.count += 1;
            ensure!(self.count <= self.max_nodes, "界面节点超过 {} 个", self.max_nodes);
            let mut node: Node = serde_json::from_value(item).with_context(|| format!("节点 #{}", self.count))?;
            let kind = node.kind;
            if node.scroll_factor != 0. {
                ensure!(
                    self.can_interact && self.permissions.button_effects && kind == Kind::Rect && node.scroll_factor.abs() <= 4.,
                    "scroll_factor 仅支持 v7 菜单前景的矩形，范围为 -4 到 4"
                );
            }
            check_rect(node.rect, node.anchor, kind == Kind::Line)?;
            ensure!((0. ..=1.).contains(&node.alpha) && (0. ..=1.).contains(&node.value), "alpha 和 value 应在 0–1 之间");
            ensure!((0.1..=2.).contains(&node.size) && node.align.iter().all(|v| (0. ..=1.).contains(v)), "文字 size 或 align 无效");
            ensure!((0. ..=2.).contains(&node.radius) && (0.001..=0.1).contains(&node.stroke), "radius 或 stroke 无效");
            let chars = node.text.chars().count();
            self.chars += chars;
            ensure!(chars <= 512 && self.chars <= 4096, "文字长度超限");
            if kind.interactive() {
                ensure!(self.can_interact, "交互节点仅限菜单前景，且需要 ui.interact");
                ensure!(!node.id.trim().is_empty() && node.id.len() <= 64 && self.ids.insert(node.id.clone()), "交互 id 为空、过长或重复");
            }
            if node.hit_circle || node.hover.is_some() || !node.scroll.is_empty() {
                ensure!(kind == Kind::Button && self.permissions.button_effects, "按钮扩展需要 API v7 的交互按钮");
                ensure!(node.scroll.is_empty() || (!node.scroll.trim().is_empty() && node.scroll.len() <= 64), "scroll 标识需要 1–64 字节");
            }
            if let Some(dest) = node.open {
                ensure!(kind == Kind::Button && ((self.home && dest.legacy()) || self.permissions.navigation), "open 需要按钮和 navigation 权限");
                ensure!(
                    self.home || !matches!(dest, Destination::Event | Destination::Message | Destination::Profile),
                    "活动、消息与个人资料仅能从首页打开"
                );
                if dest.chart() || matches!(dest, Destination::Search | Destination::ModSearch) {
                    ensure!(self.permissions.library, "谱库操作需要 library.read");
                }
                ensure!(dest != Destination::ModSearch || super::mods::SUPPORTED, "此客户端使用原生模组页");
                if dest.chart() {
                    ensure!(library::known(&node.chart), "请使用当前谱库返回的 chart 标识");
                }
                if dest == Destination::Page {
                    ensure!(
                        !node.route.trim().is_empty() && node.route.chars().count() <= 32 && !node.route.chars().any(char::is_control),
                        "route 需要 1–32 个字符"
                    );
                }
            }
            ensure!(node.chart.is_empty() || node.open.is_some_and(Destination::chart), "chart 仅用于选曲或游玩");
            ensure!(node.mods.is_none() || node.open == Some(Destination::Play), "mods 仅用于直接游玩");
            ensure!(node.route.is_empty() || node.open == Some(Destination::Page), "route 仅用于 page");
            ensure!(node.animate.is_none() || self.permissions.animation, "animate 需要 ui.animation");
            if kind == Kind::Clock {
                ensure!(self.permissions.menu_widgets && self.menu, "clock 只支持 v7 菜单");
            }
            if let Some([x, y, w, h]) = node.region {
                ensure!(
                    self.permissions.menu_widgets && self.menu && kind == Kind::Image && matches!(node.fit, Fit::Stretch),
                    "region 需要 v7 菜单图片和 stretch 缩放"
                );
                ensure!(
                    x >= 0. && y >= 0. && w >= 1. / 4096. && h >= 1. / 4096. && x + w <= 1.000001 && y + h <= 1.000001,
                    "region 超出图片范围或区域过小"
                );
            }
            if kind == Kind::Image {
                let cover = self.menu
                    && self.permissions.library
                    && node
                        .image
                        .strip_prefix("cover:")
                        .or_else(|| node.image.strip_prefix("backdrop:"))
                        .is_some_and(library::known);
                ensure!(cover || assets::known(&node.image, self.menu, self.images), "无效图片名称：{}", node.image);
            }
            let rect = place(parent, node.rect, node.anchor);
            node.alpha *= alpha;
            let animated = ancestor.is_some() || node.animate.is_some() || node.scroll_list.is_some();
            let track = self.timeline.push(ancestor, rect, node.clip, node.animate.take())?;
            if let Some(spec) = node.scroll_list.take() {
                ensure!(
                    self.can_interact && self.permissions.button_effects && kind == Kind::Group && node.clip,
                    "scroll_list 需要 v7 菜单前景、ui.interact 和 clip 分组"
                );
                ensure!(spec.valid() && self.timeline.list.is_none(), "scroll_list 参数无效或重复");
                self.timeline.list = Some((track.expect("clipped group has a track"), spec));
            }
            if kind == Kind::Group {
                let clip = if node.clip && !animated { intersect(clip, rect) } else { clip };
                self.append(dst, node.children, rect, clip, node.alpha, depth + 1, track)?;
            } else {
                ensure!(node.children.is_empty() && !node.clip, "children / clip 仅用于 group");
                if node.alpha > 0. && clip.w > 0. && clip.h > 0. && (animated || kind == Kind::Line || rect.overlaps(&clip)) {
                    dst.push(Element {
                        hovered: false,
                        opacity: node.alpha,
                        base: rect,
                        track,
                        scale: 1.,
                        node,
                        rect,
                        clip,
                    });
                }
            }
        }
        Ok(())
    }
}

pub(super) fn intersect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    Rect::new(x, y, (a.right().min(b.right()) - x).max(0.), (a.bottom().min(b.bottom()) - y).max(0.))
}

impl View {
    pub fn parse(value: Value, screen: Screen, permissions: &Permissions, images: &Value) -> Result<(Self, Option<Value>)> {
        let out: Output = serde_json::from_value(value)?;
        let page = screen.page;
        let menu = screen.menu();
        if let Some(state) = &out.state {
            ensure!(state.is_object() && serde_json::to_vec(state)?.len() <= 8192, "state 必须是 8 KiB 以内的对象");
        }
        if !out.slots.is_empty() || out.row_h.is_some() || out.replace_home {
            ensure!(menu && permissions.layout, "修改原生布局需要 ui.layout 且仅限菜单");
        }
        ensure!(!out.replace_home || page == "home" && permissions.interact, "replace_home 仅限首页且需要 ui.interact");
        if out.replace_page || !out.hide.is_empty() {
            ensure!(permissions.override_ui && matches!(page, "home" | "library"), "替换页面或隐藏控件需要 ui.override 且仅限首页和谱库");
            ensure!(!out.replace_page || permissions.interact, "替换页面需要 ui.interact");
            for name in &out.hide {
                ensure!(
                    name == "title"
                        || slot_names(page).contains(&name.as_str())
                        || matches!((page, name.as_str()), ("home", "user") | ("library", "tabs")),
                    "未知组件 {page}.{name}"
                );
            }
        }
        ensure!(menu || out.behind.is_empty(), "behind 仅限菜单");
        if let Some(h) = out.row_h {
            ensure!(matches!(page, "history" | "blacklist") && (0.05..=0.2).contains(&h), "row_h 仅限历史或黑名单，范围 0.05–0.2");
        }
        for (name, slot) in &out.slots {
            ensure!(slot_names(page).contains(&name.as_str()), "未知槽位 {page}.{name}");
            check_rect(slot.rect, slot.anchor, false)?;
            let [_, _, w, h] = slot.rect;
            let (min_w, min_h) = match name.as_str() {
                "list" | "content" | "grid" | "preview" => (0.32, 0.25),
                "play" => (0.22, 0.2),
                "event" | "respack" | "search" | "multi" => (0.16, 0.09),
                _ => (0.04, 0.04),
            };
            ensure!(w >= min_w && h >= min_h && w <= 2., "槽位 {name} 尺寸超出范围");
        }
        let mut view = Self {
            slots: out.slots,
            row_h: out.row_h,
            replace_page: out.replace_page || out.replace_home,
            hide: out.hide,
            refresh_hz: out.refresh_hz.unwrap_or(5).min(if menu { 20 } else { 5 }),
            ..Default::default()
        };
        let mut builder = Builder {
            can_interact: false,
            home: page == "home",
            menu,
            images,
            permissions,
            timeline: &mut view.timeline,
            ids: BTreeSet::new(),
            max_nodes: if page == "library" && out.replace_page && permissions.library {
                192
            } else {
                128
            },
            count: 0,
            chars: 0,
        };
        let bounds = screen.bounds();
        builder.append(&mut view.behind, out.behind, bounds, bounds, 1., 0, None)?;
        builder.can_interact = menu && permissions.interact;
        builder.append(&mut view.nodes, out.nodes, bounds, bounds, 1., 0, None)?;
        Ok((view, out.state))
    }
}

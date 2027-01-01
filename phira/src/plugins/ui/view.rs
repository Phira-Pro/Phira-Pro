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
        let invalid = || serde::de::Error::custom("Colors must be an RGB integer, #RRGGBB, or #RRGGBBAA");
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
    ensure!(x.abs() <= 8. && y.abs() <= 8. && anchor.into_iter().all(|v| (0. ..=1.).contains(&v)), "rect offset or anchor is out of range");
    if line {
        ensure!(w.abs() <= 4. && h.abs() <= 4. && w.hypot(h) >= 0.001, "Invalid line segment length");
    } else {
        ensure!((0.001..=4.).contains(&w) && (0.001..=4.).contains(&h), "rect width and height must be between 0.001 and 4");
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
        ensure!(depth <= 6, "Groups can be nested at most 6 levels deep");
        for item in items {
            self.count += 1;
            ensure!(self.count <= self.max_nodes, "UI exceeds the limit of {} nodes", self.max_nodes);
            let mut node: Node = serde_json::from_value(item).with_context(|| format!("Node #{}", self.count))?;
            let kind = node.kind;
            if node.scroll_factor != 0. {
                ensure!(
                    self.can_interact && self.permissions.button_effects && kind == Kind::Rect && node.scroll_factor.abs() <= 4.,
                    "scroll_factor only supports v7 menu foreground rects in the range -4 to 4"
                );
            }
            check_rect(node.rect, node.anchor, kind == Kind::Line)?;
            ensure!((0. ..=1.).contains(&node.alpha) && (0. ..=1.).contains(&node.value), "alpha and value must be between 0 and 1");
            ensure!((0.1..=2.).contains(&node.size) && node.align.iter().all(|v| (0. ..=1.).contains(v)), "Invalid text size or align");
            ensure!((0. ..=2.).contains(&node.radius) && (0.001..=0.1).contains(&node.stroke), "Invalid radius or stroke");
            let chars = node.text.chars().count();
            self.chars += chars;
            ensure!(chars <= 512 && self.chars <= 4096, "Text is too long");
            if kind.interactive() {
                ensure!(self.can_interact, "Interactive nodes are only allowed in the menu foreground and require ui.interact");
                ensure!(!node.id.trim().is_empty() && node.id.len() <= 64 && self.ids.insert(node.id.clone()), "Interactive id is empty, too long, or duplicated");
            }
            if node.hit_circle || node.hover.is_some() || !node.scroll.is_empty() {
                ensure!(kind == Kind::Button && self.permissions.button_effects, "Button effects require an API v7 interactive button");
                ensure!(node.scroll.is_empty() || (!node.scroll.trim().is_empty() && node.scroll.len() <= 64), "scroll id must be 1–64 bytes");
            }
            if let Some(dest) = node.open {
                ensure!(kind == Kind::Button && ((self.home && dest.legacy()) || self.permissions.navigation), "open requires a button and the navigation permission");
                ensure!(
                    self.home || !matches!(dest, Destination::Event | Destination::Message | Destination::Profile),
                    "Events, messages, and profile can only be opened from the home page"
                );
                if dest.chart() || matches!(dest, Destination::Search | Destination::ModSearch) {
                    ensure!(self.permissions.library, "Library actions require library.read");
                }
                ensure!(dest != Destination::ModSearch || super::mods::SUPPORTED, "This client uses the native mods page");
                if dest.chart() {
                    ensure!(library::known(&node.chart), "Use the chart ids returned by the current library");
                }
                if dest == Destination::Page {
                    ensure!(
                        !node.route.trim().is_empty() && node.route.chars().count() <= 32 && !node.route.chars().any(char::is_control),
                        "route must be 1–32 characters"
                    );
                }
            }
            ensure!(node.chart.is_empty() || node.open.is_some_and(Destination::chart), "chart only applies to chart selection or play");
            ensure!(node.mods.is_none() || node.open == Some(Destination::Play), "mods only apply to direct play");
            ensure!(node.route.is_empty() || node.open == Some(Destination::Page), "route only applies to page");
            ensure!(node.animate.is_none() || self.permissions.animation, "animate requires ui.animation");
            if kind == Kind::Clock {
                ensure!(self.permissions.menu_widgets && self.menu, "clock only supports v7 menus");
            }
            if let Some([x, y, w, h]) = node.region {
                ensure!(
                    self.permissions.menu_widgets && self.menu && kind == Kind::Image && matches!(node.fit, Fit::Stretch),
                    "region requires a v7 menu image with stretch scaling"
                );
                ensure!(
                    x >= 0. && y >= 0. && w >= 1. / 4096. && h >= 1. / 4096. && x + w <= 1.000001 && y + h <= 1.000001,
                    "region is outside the image or too small"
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
                ensure!(cover || assets::known(&node.image, self.menu, self.images), "Invalid image name: {}", node.image);
            }
            let rect = place(parent, node.rect, node.anchor);
            node.alpha *= alpha;
            let animated = ancestor.is_some() || node.animate.is_some() || node.scroll_list.is_some();
            let track = self.timeline.push(ancestor, rect, node.clip, node.animate.take())?;
            if let Some(spec) = node.scroll_list.take() {
                ensure!(
                    self.can_interact && self.permissions.button_effects && kind == Kind::Group && node.clip,
                    "scroll_list requires the v7 menu foreground, ui.interact, and a clip group"
                );
                ensure!(spec.valid() && self.timeline.list.is_none(), "Invalid or duplicate scroll_list parameters");
                self.timeline.list = Some((track.expect("clipped group has a track"), spec));
            }
            if kind == Kind::Group {
                let clip = if node.clip && !animated { intersect(clip, rect) } else { clip };
                self.append(dst, node.children, rect, clip, node.alpha, depth + 1, track)?;
            } else {
                ensure!(node.children.is_empty() && !node.clip, "children / clip only apply to group");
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
            ensure!(state.is_object() && serde_json::to_vec(state)?.len() <= 8192, "state must be an object within 8 KiB");
        }
        if !out.slots.is_empty() || out.row_h.is_some() || out.replace_home {
            ensure!(menu && permissions.layout, "Changing the native layout requires ui.layout and only works in menus");
        }
        ensure!(!out.replace_home || page == "home" && permissions.interact, "replace_home only applies to the home page and requires ui.interact");
        if out.replace_page || !out.hide.is_empty() {
            ensure!(permissions.override_ui && matches!(page, "home" | "library"), "Replacing pages or hiding widgets requires ui.override and is limited to home and library");
            ensure!(!out.replace_page || permissions.interact, "Replacing a page requires ui.interact");
            for name in &out.hide {
                ensure!(
                    name == "title"
                        || slot_names(page).contains(&name.as_str())
                        || matches!((page, name.as_str()), ("home", "user") | ("library", "tabs")),
                    "Unknown widget {page}.{name}"
                );
            }
        }
        ensure!(menu || out.behind.is_empty(), "behind only applies to menus");
        if let Some(h) = out.row_h {
            ensure!(matches!(page, "history" | "blacklist") && (0.05..=0.2).contains(&h), "row_h only applies to history or blacklist, range 0.05–0.2");
        }
        for (name, slot) in &out.slots {
            ensure!(slot_names(page).contains(&name.as_str()), "Unknown slot {page}.{name}");
            check_rect(slot.rect, slot.anchor, false)?;
            let [_, _, w, h] = slot.rect;
            let (min_w, min_h) = match name.as_str() {
                "list" | "content" | "grid" | "preview" => (0.32, 0.25),
                "play" => (0.22, 0.2),
                "event" | "respack" | "search" | "multi" => (0.16, 0.09),
                _ => (0.04, 0.04),
            };
            ensure!(w >= min_w && h >= min_h && w <= 2., "Slot {name} size is out of range");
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

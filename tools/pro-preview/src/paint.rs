//! Draw the node types used by the bundled theme, in viewport-relative coordinates.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use macroquad::{models::Vertex as MeshVertex, prelude::*};
use serde_json::Value;
use std::collections::HashMap;

pub fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn number(v: &Value, default: f32) -> f32 {
    v.as_f64().map_or(default, |n| n as f32)
}
fn color(v: &Value, alpha: f32) -> Color {
    let hex = string(v).trim_start_matches('#');
    let rgb = u32::from_str_radix(hex, 16).unwrap_or(0xffffff);
    let mut col = if hex.len() == 8 {
        let [r, g, b, a] = rgb.to_be_bytes();
        Color::from_rgba(r, g, b, a)
    } else {
        Color::from_hex_rgb(rgb)
    };
    col.a *= alpha;
    col
}
#[derive(Clone)]
pub struct Hit {
    pub rect: Rect,
    pub node: Value,
}
impl Hit {
    pub fn contains(&self, point: Vec2) -> bool {
        self.rect.contains(point) && (self.node["hit_circle"] != true || self.rect.center().distance(point) <= self.rect.w.min(self.rect.h) * 0.5)
    }
    pub fn id(&self) -> &str {
        string(&self.node["id"])
    }
}

pub struct Painter {
    pub font: Font,
    pub scroll_y: f32,
    images: HashMap<String, Texture2D>,
    tracks: HashMap<String, (f64, u64)>,
    frame: u64,
    pub hits: Vec<Hit>,
}

fn texture(bytes: &[u8]) -> Texture2D {
    Texture2D::from_file_with_format(bytes, None)
}
impl Painter {
    pub fn new() -> Self {
        let raw: HashMap<String, String> = serde_json::from_str(include_str!("../../../docs/plugins/examples/pulse/images.json")).unwrap();
        let mut images: HashMap<_, _> = raw.into_iter().map(|(k, v)| (k, texture(&STANDARD.decode(v).unwrap()))).collect();
        macro_rules! embed {
            ($($key:literal => $file:literal),*) => {$(
                images.insert($key.into(),texture(include_bytes!(concat!("../../../assets/",$file))));
            )*};
        }
        for (i, cover) in super::fixtures::sample_covers(include_bytes!("../covers.png")).enumerate() {
            let tex = Texture2D::from_rgba8(cover.width() as u16, cover.height() as u16, cover.as_raw());
            images.insert(format!("cover{i}"), tex);
        }
        embed!("icon:play"=>"resume.png","icon:respack"=>"respack.png",
            "icon:msg"=>"message.png","icon:close"=>"close.png","icon:back"=>"back.png","icon:user"=>"user.png",
            "icon:settings"=>"settings.png","icon:star"=>"star.png","icon:download"=>"download.png","icon:search"=>"search.png");
        let font = load_ttf_font_from_bytes(include_bytes!("../../../assets/harmonyos.ttf")).unwrap();
        Self {
            font,
            scroll_y: 0.,
            images,
            tracks: HashMap::new(),
            frame: 0,
            hits: vec![],
        }
    }
    pub fn view(&mut self, graph: &Value, stage: Rect, now: f64) {
        self.hits.clear();
        self.frame += 1;
        for layer in ["behind", "nodes"] {
            self.nodes(&graph[layer], stage.point(), stage.w * 0.5, 1., now, None);
        }
        self.tracks.retain(|_, (_, f)| *f == self.frame);
    }

    fn nodes(&mut self, nodes: &Value, origin: Vec2, unit: f32, parent_alpha: f32, now: f64, curve: Option<(Rect, f32)>) {
        for n in nodes.as_array().unwrap() {
            let coord = |i: usize| number(&n["rect"][i], 0.) * unit;
            let mut r = Rect::new(origin.x + coord(0), origin.y + coord(1), coord(2), coord(3));
            if let Some((viewport, amount)) = curve {
                r.x += super::scroll::row_shift(amount, r.center().y - viewport.center().y, viewport.h) * unit;
            }
            r.y += number(&n["scroll_factor"], 0.) * self.scroll_y * unit;
            let mut alpha = parent_alpha * number(&n["alpha"], 1.);
            let mut scale = unit;
            let a = &n["animate"];
            if let Some(key) = a["key"].as_str() {
                let (start, frame) = self.tracks.entry(key.to_owned()).or_insert((now, self.frame));
                *frame = self.frame;
                let progress = ((now - *start) as f32 - number(&a["delay"], 0.)).max(0.) / number(&a["duration"], 0.3);
                let rest = if a["repeat"] == "loop" {
                    1. - progress.fract()
                } else if a["repeat"] == "ping_pong" {
                    0.5 * (1. + (progress * std::f32::consts::PI).cos())
                } else {
                    (1. - progress.min(1.)).powi(3)
                };
                let mix = |i: usize, base| number(&a["from"][i], base) * rest + number(&a["to"][i], base) * (1. - rest);
                let factor = mix(2, 1.);
                r.x += r.w * (1. - factor) * 0.5 + mix(0, 0.) * unit;
                r.y += r.h * (1. - factor) * 0.5 + mix(1, 0.) * unit;
                r.w *= factor;
                r.h *= factor;
                scale *= factor;
                alpha *= mix(3, 1.);
            }
            let kind = string(&n["kind"]);
            if kind == "group" {
                if n["clip"] == true {
                    let start = self.hits.len();
                    let shift = if n.get("scroll_list").is_some() { self.scroll_y * scale } else { 0. };
                    let clip = (r.x.round() as i32, r.y.round() as i32, r.w.round() as i32, r.h.round() as i32);
                    // Limit both pixels and interactive rectangles to the fixed viewport.
                    let old = unsafe { get_internal_gl() }.quad_gl.get_scissor();
                    unsafe { get_internal_gl() }.quad_gl.scissor(Some(clip));
                    let curve = n["scroll_list"]["curve"].as_f64().map(|c| (r, c as f32));
                    self.nodes(&n["children"], r.point() - vec2(0., shift), scale, alpha, now, curve);
                    unsafe { get_internal_gl() }.quad_gl.scissor(old);
                    for h in &mut self.hits[start..] {
                        h.rect = h.rect.intersect(r).unwrap_or_default();
                    }
                    self.hits.retain(|h| h.rect.w > 0. && h.rect.h > 0.);
                } else {
                    self.nodes(&n["children"], r.point(), scale, alpha, now, None);
                }
                continue;
            }
            if n["disabled"] == true {
                alpha *= 0.45;
            } else if matches!(kind, "button" | "slider") && alpha > 0.03 {
                self.hits.push(Hit { rect: r, node: n.clone() });
            }
            if alpha <= 0. {
                continue;
            }
            let bg = color(&n["color"], alpha);
            let fg = color(&n["fg"], alpha);
            let radius = number(&n["radius"], 0.) * scale;
            if kind == "clock" {
                let size = number(&n["size"], 0.45) * scale * 0.068;
                super::clock::display(|time| label(self.font, time, r, size, number(&n["align"][0], 0.5), bg, n["bold"] == true));
                continue;
            } else if kind == "slider" {
                let track = Rect::new(r.x, r.center().y - r.h * 0.1, r.w, r.h * 0.2);
                let w = number(&n["value"], 0.) * r.w;
                fill(track, radius, bg);
                fill(Rect { w, ..track }, radius, fg);
                let rad = r.h.min(r.w) * 0.45;
                let x = r.x + w.clamp(rad, r.w - rad);
                draw_circle(x, r.center().y, rad, fg);
                draw_circle(x, r.center().y, rad * 0.4, Color { a: alpha, ..WHITE });
            } else if kind != "text" {
                let end = if n["end_color"].is_null() { bg } else { color(&n["end_color"], alpha) };
                let tex = n["image"].as_str().map(|k| self.images[k]);
                let mut uv = Vec2::ONE;
                if let Some(image) = tex {
                    let ratio = image.width() / image.height() / (r.w / r.h);
                    match string(&n["fit"]) {
                        "cover" => uv = vec2(1. / ratio, ratio).min(Vec2::ONE),
                        "stretch" => {}
                        _ => {
                            let size = r.size() * vec2(ratio, 1. / ratio).min(Vec2::ONE);
                            let p = r.center() - size * 0.5;
                            r = Rect::new(p.x, p.y, size.x, size.y);
                        }
                    }
                }
                let border = n["border"]
                    .as_str()
                    .map(|_| (number(&n["stroke"], 0.004) * scale, color(&n["border"], alpha)));
                let src = if let Some(a) = n["region"].as_array() {
                    Rect::new(number(&a[0], 0.), number(&a[1], 0.), number(&a[2], 1.), number(&a[3], 1.))
                } else {
                    Rect::new((1. - uv.x) / 2., (1. - uv.y) / 2., uv.x, uv.y)
                };
                quad(r, radius, [bg, end], n["vertical"] == true, tex, src, border);
            }
            if let Some(text) = n["text"].as_str() {
                let size = number(&n["size"], 0.45) * scale * 0.068;
                label(self.font, text, r, size, number(&n["align"][0], 0.5), if kind == "text" { bg } else { fg }, n["bold"] == true);
            }
        }
    }
}

// A single mesh handles clipped covers, gradients and slanted-panel textures.
fn quad(r: Rect, radius: f32, [from, to]: [Color; 2], vertical: bool, texture: Option<Texture2D>, src: Rect, border: Option<(f32, Color)>) {
    if r.w <= 0. || r.h <= 0. || (from.a == 0. && to.a == 0. && border.is_none()) {
        return;
    }
    let radius = radius.min(r.w * 0.5).min(r.h * 0.5);
    let divisions = if radius > 0. { 6 } else { 0 };
    let mut vertices = vec![];
    let mut indices = vec![];
    for (i, dir) in [vec2(1., 1.), vec2(-1., 1.), vec2(-1., -1.), vec2(1., -1.)].into_iter().enumerate() {
        let center = r.center() + dir * (r.size() * 0.5 - Vec2::splat(radius));
        for j in 0..=divisions {
            let a = (i as f32 + j as f32 / divisions.max(1) as f32) * std::f32::consts::FRAC_PI_2;
            let p = center + vec2(a.cos(), a.sin()) * radius;
            let f = (p - r.point()) / r.size();
            let t = if vertical { f.y } else { f.x };
            let mix = |a: f32, b: f32| a + (b - a) * t;
            vertices.push(MeshVertex {
                position: p.extend(0.),
                uv: src.point() + f * src.size(),
                color: Color::new(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b), mix(from.a, to.a)),
            });
        }
    }
    if let Some((stroke, c)) = border {
        for (v, next) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            draw_line(v.position.x, v.position.y, next.position.x, next.position.y, stroke.max(1.), c);
        }
    }
    if from.a != 0. || to.a != 0. {
        for k in 2..vertices.len() as u16 {
            indices.extend([0, k - 1, k]);
        }
        draw_mesh(&Mesh { vertices, indices, texture });
    }
}
pub fn fill(r: Rect, radius: f32, c: Color) {
    quad(r, radius, [c, c], false, None, Rect::new(0., 0., 1., 1.), None)
}
pub fn label(font: Font, s: &str, r: Rect, size: f32, align: f32, c: Color, bold: bool) {
    if s.is_empty() || r.w < 2. || r.h < 2. {
        return;
    }
    let size = size.min(r.h * 0.93).max(4.);
    // Use a small set of atlas sizes, including while the disc is animating.
    let px = if size > 34. {
        64
    } else if size > 19. {
        32
    } else {
        20
    };
    let scale = size / px as f32;
    let measure = |s: &str| measure_text(s, Some(font), px, scale);
    let mut t = s.to_string();
    if measure(s).width > r.w {
        let mut keep = t.chars().count();
        while keep > 0 && measure(&t).width > r.w {
            keep -= 1;
            t = s.chars().take(keep).chain(['…']).collect();
        }
    }
    let d = measure(&t);
    let x = r.x + (r.w - d.width) * align;
    let y = r.y + (r.h - d.height) * 0.5 + d.offset_y;
    let params = TextParams {
        font,
        font_size: px,
        font_scale: scale,
        color: c,
        ..Default::default()
    };
    draw_text_ex(&t, x, y, params);
    if bold {
        draw_text_ex(&t, x + size * 0.034, y, params);
    }
}

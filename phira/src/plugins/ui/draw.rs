use super::{
    view::{Element, Fit, Kind, Node},
    Images,
};
use crate::icons::Icons;
use macroquad::prelude::{vec2, Color, Rect, Vec2, WHITE};
use prpr::{
    core::BOLD_FONT,
    ext::{RectExt, ScaleType},
    ui::{IntoShading, Ui},
};

fn fill(ui: &mut Ui, r: Rect, radius: f32, paint: impl IntoShading) {
    if r.w <= 0. || r.h <= 0. {
        return;
    }
    if radius > 0. {
        ui.fill_path(&r.rounded(radius.min(r.w.min(r.h) * 0.5)), paint);
    } else {
        ui.fill_rect(r, paint);
    }
}

fn label(ui: &mut Ui, r: Rect, node: &Node, text: &str, color: Color, scale: f32) {
    if text.is_empty() {
        return;
    }
    let [x, y] = node.align;
    ui.scissor(r, |ui| {
        let mut text = ui
            .text(text)
            .pos(r.x + r.w * x, r.y + r.h * y)
            .anchor(x, y)
            .no_baseline()
            .max_width(r.w)
            .size((node.size * scale).clamp(0.05, 2.))
            .color(color);
        if node.multiline {
            text = text.multiline();
        }
        if node.bold {
            text.draw_using(&BOLD_FONT);
        } else {
            text.draw();
        }
    });
}

fn draw_element(ui: &mut Ui, e: &Element, images: &mut Images, icons: Option<&Icons>, pressed: bool) {
    let r = e.rect;
    let n = &e.node;
    let bg = n.color.0;
    let fg = n.fg.0;
    let center = r.center();
    let radius = (n.radius * e.scale).min(r.w.min(r.h) * 0.5);
    let stroke = n.stroke * e.scale;
    match n.kind {
        Kind::Group => return,
        Kind::Text => label(ui, r, n, &n.text, bg, e.scale),
        Kind::Clock => super::clock::display(|time| label(ui, r, n, time, bg, e.scale)),
        Kind::Rect | Kind::Button | Kind::Drag => {
            if let Some(end) = n.end_color {
                let to = if n.vertical { (r.x, r.bottom()) } else { (r.right(), r.y) };
                fill(ui, r, radius, (bg, (r.x, r.y), end.0, to));
            } else {
                fill(ui, r, radius, bg);
            }
            let highlight = if pressed {
                Some(Color { a: 0.15, ..WHITE })
            } else if e.hovered {
                n.hover.map(|it| it.0)
            } else {
                None
            };
            if let Some(color) = highlight {
                if n.hit_circle {
                    ui.fill_circle(center.x, center.y, r.w.min(r.h) * 0.5, color);
                } else {
                    fill(ui, r, radius, color);
                }
            }
            label(ui, r, n, &n.text, fg, e.scale);
        }
        Kind::Line => {
            let a = vec2(r.x, r.y);
            let b = vec2(r.right(), r.bottom());
            let d = (b - a).normalize_or_zero() * stroke * 0.5;
            let v = Vec2::new(-d.y, d.x);
            let mut mesh = ui.builder(bg);
            for p in [a - v, a + v, b - v, b + v] {
                mesh.add(p.x, p.y);
            }
            mesh.triangle(0, 1, 2);
            mesh.triangle(1, 2, 3);
            mesh.commit();
            return;
        }
        Kind::Circle => {
            let radius = r.w.min(r.h) * 0.5;
            ui.fill_circle(center.x, center.y, radius, bg);
            if let Some(border) = n.border {
                ui.stroke_circle(center.x, center.y, radius, stroke, border.0);
            }
            return;
        }
        Kind::Image => {
            if let Some(texture) = images.texture(&n.image, icons) {
                let mut dst = r;
                if matches!(n.fit, Fit::Contain) {
                    let scale = (r.w / texture.width()).min(r.h / texture.height());
                    dst.w = texture.width() * scale;
                    dst.h = texture.height() * scale;
                    dst.x = center.x - dst.w / 2.;
                    dst.y = center.y - dst.h / 2.;
                }
                let mode = if matches!(n.fit, Fit::Cover) {
                    ScaleType::CropCenter
                } else {
                    ScaleType::Fit
                };
                // Project the atlas onto a larger rectangle while drawing only the requested cell.
                let sample = if let Some([x, y, w, h]) = n.region {
                    Rect::new(dst.x - dst.w * x / w, dst.y - dst.h * y / h, dst.w / w, dst.h / h)
                } else {
                    dst
                };
                fill(ui, dst, radius, (texture, sample, mode, bg));
            }
            label(ui, r, n, &n.text, fg, e.scale);
        }
        Kind::Progress | Kind::Slider => {
            let thumb = if n.kind == Kind::Slider { r.h.min(r.w) * 0.45 } else { 0. };
            let track = if thumb > 0. {
                Rect::new(r.x, center.y - r.h * 0.1, r.w, r.h * 0.2)
            } else {
                r
            };
            fill(ui, track, radius, bg);
            fill(
                ui,
                Rect {
                    w: track.w * n.value,
                    ..track
                },
                radius,
                fg,
            );
            if thumb > 0. {
                let cx = r.x + (r.w * n.value).clamp(thumb, r.w - thumb);
                ui.fill_circle(cx, center.y, thumb, fg);
                ui.fill_circle(cx, center.y, thumb * if pressed { 0.65 } else { 0.4 }, WHITE);
            }
        }
        Kind::Toggle => {
            let rad = r.w.min(r.h) * 0.5;
            fill(ui, r, rad, if n.checked { fg } else { bg });
            ui.fill_circle(if n.checked { r.right() - rad } else { r.x + rad }, center.y, rad * 0.75, WHITE);
        }
    }
    if let Some(border) = n.border {
        ui.stroke_path(&r.rounded(radius), stroke, border.0);
    }
}

pub(super) fn draw(ui: &mut Ui, elements: &[Element], images: &mut Images, icons: Option<&Icons>, pressed: Option<&str>) {
    for e in elements {
        if e.node.alpha <= 0. || e.clip.w <= 0. || e.clip.h <= 0. || (e.node.kind != Kind::Line && !e.rect.overlaps(&e.clip)) {
            continue;
        }
        let mut paint = |ui: &mut Ui| {
            ui.alpha(e.node.alpha * if e.node.disabled { 0.45 } else { 1. }, |ui| {
                draw_element(ui, e, images, icons, pressed == Some(e.node.id.as_str()));
            });
        };
        if e.clip == ui.screen_rect() {
            paint(ui);
        } else {
            ui.scissor(e.clip, paint);
        }
    }
}

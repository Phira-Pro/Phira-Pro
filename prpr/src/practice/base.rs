//! Original exercise controls; extra configuration lives in the side drawer.
use super::{format_time, panel::Action};
use crate::{
    ext::{RectExt, ScaleType},
    ui::{RectButton, Ui},
};
use macroquad::prelude::*;
use std::collections::BTreeMap;
prpr_l10n::tl_file!("game");

#[derive(Clone, Copy)]
pub(crate) enum Marker {
    Start,
    End,
    Playhead,
}

#[derive(Clone, Copy)]
pub(crate) struct Timeline {
    pub rect: Rect,
    earliest: f64,
    latest: f64,
}

impl Timeline {
    pub const MARKER_RADIUS: f32 = 0.03;

    pub fn new(y: f32, earliest: f64, latest: f64) -> Self {
        Self { rect: Rect::new(-0.7, y - 0.06, 1.4, 0.12), earliest, latest }
    }

    pub fn x(self, time: f64) -> f32 {
        self.rect.x + ((time - self.earliest) / (self.latest - self.earliest).max(0.001)) as f32 * self.rect.w
    }

    pub fn draw(self, ui: &mut Ui, start: f64, end: f64) {
        let r = self.rect;
        ui.fill_rect(r, GRAY);
        ui.fill_rect(Rect::new(self.x(start), r.y, self.x(end) - self.x(start), r.h), WHITE);
    }

    pub fn draw_marker(self, ui: &mut Ui, time: f64, marker: Marker) -> Rect {
        let r = self.rect;
        let x = self.x(time);
        let (y, top, bottom, color) = match marker {
            Marker::Start => (r.y - 0.06, r.y - 0.06, r.bottom(), BLUE),
            Marker::End => (r.bottom() + 0.06, r.y, r.bottom() + 0.06, RED),
            Marker::Playhead => (r.center().y, r.y, r.bottom(), GREEN),
        };
        ui.fill_rect(Rect::new(x, top, 0., bottom - top).feather(0.005), color);
        ui.fill_circle(x, y, Self::MARKER_RADIUS, color);
        Rect::new(x, y, 0., 0.).feather(Self::MARKER_RADIUS)
    }

    pub fn draw_current_time(self, ui: &mut Ui, current: f64) {
        ui.text(format_time(current)).pos(0., self.rect.center().y - 0.23).anchor(0.5, 0.).size(0.8).draw();
    }

    pub fn draw_range_times(self, ui: &mut Ui, start: f64, end: f64, pressed: [bool; 2]) -> [Rect; 2] {
        let y = self.rect.center().y + 0.2;
        let separator = ui.text(tl!("to")).pos(0., y).size(0.8).anchor(0.5, 0.).draw();
        [
            (start, separator.x - 0.02, 1., pressed[0]),
            (end, separator.right() + 0.02, 0., pressed[1]),
        ]
        .map(|(value, x, anchor, pressed)| {
            let mut text = ui.text(format_time(value)).pos(x, y).anchor(anchor, 0.).size(0.8).color(BLACK);
            let rect = text.measure();
            text.ui.fill_rect(rect.feather(0.01), Color::new(1., 1., 1., if pressed { 0.5 } else { 1. }));
            text.draw();
            rect
        })
    }
}

pub(crate) fn pause_buttons(y: f32) -> [Rect; 3] {
    let half = 0.06;
    [-0.17, 0., 0.17].map(|x| Rect::new(x, y, 0., 0.).feather(half))
}

pub(crate) fn draw_pause_buttons(ui: &mut Ui, rects: [Rect; 3], icons: [Texture2D; 3], colors: [Color; 3], show_resume: bool, playing: bool) {
    let [back, retry, resume] = rects;
    ui.fill_rect(back, (icons[0], back, ScaleType::Fit, colors[0]));
    ui.fill_rect(retry, (icons[1], retry.feather(0.02), ScaleType::Fit, colors[1]));
    if playing {
        crate::ui::draw_pause_icon(ui, resume.feather(-0.023), colors[2]);
    } else if show_resume {
        ui.fill_rect(resume, (icons[2], resume, ScaleType::Fit, colors[2]));
    }
}

#[derive(Default)]
pub struct Base {
    start: RectButton,
    end: RectButton,
    markers: [(Rect, i8); 3],
    drag: Option<(u64, i8)>,
    bounds: (f64, f64),
    range: (f64, f64),
    points: BTreeMap<String, Vec2>,
}
impl Base {
    pub fn cancel(&mut self) {
        self.start.cancel();
        self.end.cancel();
        self.drag = None;
    }
    pub fn touch(&mut self, touch: &Touch) -> Option<Action> {
        if touch.phase == TouchPhase::Started && self.drag.is_none() {
            self.drag = self
                .markers
                .iter()
                .find(|(r, _)| r.contains(touch.position))
                .map(|(_, kind)| (touch.id, *kind));
        }
        if let Some((_, kind)) = self.drag.filter(|(id, _)| *id == touch.id) {
            if touch.phase == TouchPhase::Cancelled {
                self.drag = None;
                return None;
            }
            if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.drag = None;
            }
            let fraction = ((touch.position.x + 0.7) / 1.4).clamp(0., 1.) as f64;
            let time = self.bounds.0 + (self.bounds.1 - self.bounds.0) * fraction;
            return Some(if kind == 0 {
                Action::Seek(time)
            } else {
                Action::Boundary(kind < 0, time)
            });
        }
        if self.start.touch(touch) {
            return Some(Action::Input("exercise_start".into(), format_time(self.range.0)));
        }
        if self.end.touch(touch) {
            return Some(Action::Input("exercise_end".into(), format_time(self.range.1)));
        }
        None
    }
    pub fn render(
        &mut self,
        ui: &mut Ui,
        speed: f32,
        start: f64,
        end: f64,
        current: f64,
        earliest: f64,
        length: f64,
        interactive: bool,
    ) -> Option<Action> {
        self.points.clear();
        self.range = (start, end);
        self.bounds = (earliest, length);
        let hidden_touches = if interactive { None } else { Some(std::mem::take(ui.ensure_touches())) };
        let mut next_speed = speed;
        ui.scope(|ui| {
            ui.dx(0.3);
            ui.dy(-0.3);
            let r = ui.slider(tl!("speed"), 0.1..2.0, 0.01, &mut next_speed, Some(0.5));
            let cy = r.h - 0.025;
            for (key, x) in [("speed-start", 0.), ("speed-end", 0.5), ("speed-minus", 0.545), ("speed-plus", 0.605)] {
                let p = ui.to_global((x, cy));
                self.points.insert(key.into(), vec2(p.0, p.1));
            }
        });
        let timeline = Timeline::new(0.06, earliest, length);
        timeline.draw(ui, start, end);
        for (i, (time, marker, kind)) in [(start, Marker::Start, -1), (end, Marker::End, 1), (current, Marker::Playhead, 0)].into_iter().enumerate() {
            let rect = timeline.draw_marker(ui, time, marker);
            self.markers[i] = (ui.rect_to_global(rect), kind);
            self.points.insert(format!("marker:{kind}"), self.markers[i].0.center());
        }
        timeline.draw_current_time(ui, current);
        let [left, right] = timeline.draw_range_times(ui, start, end, [self.start.touching(), self.end.touching()]);
        for (key, rect, button) in [("exercise_start", left, &mut self.start), ("exercise_end", right, &mut self.end)] {
            button.set(ui, rect);
            self.points.insert(key.into(), ui.rect_to_global(rect).center());
        }
        if let Some(touches) = hidden_touches {
            *ui.ensure_touches() = touches;
        }
        (interactive && (next_speed - speed).abs() > 0.0001).then(|| Action::Value("practice_speed".into(), next_speed))
    }
    #[cfg(record)]
    pub fn control_point(&self, key: &str) -> Option<Vec2> {
        self.points.get(key).copied()
    }
}

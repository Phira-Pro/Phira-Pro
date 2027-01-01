//! Per-frame transform tree. Draw and pointer hit testing use the exact same
//! sampled rectangles and nested clips, even when Rhai is idle.
use super::view::{intersect, Element};
use anyhow::{ensure, Result};
use macroquad::prelude::{vec2, Rect, Vec2};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Ease {
    Linear,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    #[default]
    OutCubic,
    InOutCubic,
    InOutSine,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Repeat {
    #[default]
    Once,
    Loop,
    PingPong,
}

fn identity() -> [f32; 4] {
    [0., 0., 1., 1.]
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Animation {
    key: String,
    duration: f64,
    #[serde(default)]
    delay: f64,
    #[serde(default = "identity")]
    from: [f32; 4],
    #[serde(default = "identity")]
    to: [f32; 4],
    #[serde(default)]
    repeat: Repeat,
    #[serde(default)]
    beat: bool,
    #[serde(default)]
    easing: Ease,
}

impl Animation {
    fn validate(&self) -> Result<()> {
        ensure!(!self.key.trim().is_empty() && self.key.len() <= 96, "Animation key must be 1–96 bytes");
        ensure!((0.016..=120.).contains(&self.duration) && (0.0..=30.).contains(&self.delay), "Animation timing is out of range");
        for [dx, dy, scale, a] in [self.from, self.to] {
            ensure!(dx.abs() <= 4. && dy.abs() <= 4. && (0.01..=4.).contains(&scale) && (0.0..=1.).contains(&a), "Animation offset, scale, or alpha is out of range");
        }
        Ok(())
    }

    fn sample(&self, elapsed: f64, reduced: bool, phase: Option<f32>) -> [f32; 4] {
        if reduced {
            return self.to;
        }
        let t = ((elapsed - self.delay) / self.duration).max(0.);
        let t = match self.repeat {
            Repeat::Once => t.min(1.),
            Repeat::Loop => t.fract(),
            Repeat::PingPong => 1. - (t % 2. - 1.).abs(),
        } as f32;
        let p = match self.easing {
            Ease::Linear => t,
            Ease::InQuad => t * t,
            Ease::OutQuad => 1. - (1. - t).powi(2),
            Ease::InOutQuad => {
                if t < 0.5 {
                    2. * t * t
                } else {
                    1. - 2. * (1. - t).powi(2)
                }
            }
            Ease::InCubic => t * t * t,
            Ease::OutCubic => 1. - (1. - t).powi(3),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4. * t * t * t
                } else {
                    1. - 4. * (1. - t).powi(3)
                }
            }
            Ease::InOutSine => (1. - (t * std::f32::consts::PI).cos()) * 0.5,
        };
        // A brief attack on each beat and a smooth release. An unknown
        // tempo preserves the author's usual time-based animation.
        let p = if self.beat { phase.map_or(p, |v| (1. - v).powi(3)) } else { p };
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * p)
    }
}

#[derive(Clone, Copy)]
struct Transform {
    shift: Vec2,
    scale: f32,
    alpha: f32,
    clip: Rect,
}

impl Transform {
    fn apply(self, r: Rect) -> Rect {
        Rect::new(r.x * self.scale + self.shift.x, r.y * self.scale + self.shift.y, r.w * self.scale, r.h * self.scale)
    }
}

struct Track {
    parent: Option<usize>,
    bounds: Rect,
    clip: bool,
    anim: Option<Animation>,
    value: Transform,
}

#[derive(Default)]
pub(super) struct Timeline {
    tracks: Vec<Track>,
    starts: HashMap<String, f64>,
    pub list: Option<(usize, super::scroll::ListSpec)>,
    pub scroll_y: f32,
    pub beat_phase: Option<f32>,
}

impl Timeline {
    pub fn push(&mut self, parent: Option<usize>, bounds: Rect, clip: bool, anim: Option<Animation>) -> Result<Option<usize>> {
        if let Some(a) = &anim {
            a.validate()?;
            self.starts.insert(a.key.clone(), 0.);
        } else if !clip && !self.list.as_ref().is_some_and(|(track, spec)| Some(*track) == parent && spec.curve != 0.) {
            return Ok(parent);
        }
        let index = self.tracks.len();
        self.tracks.push(Track {
            parent,
            bounds,
            clip,
            anim,
            value: Transform {
                shift: Vec2::ZERO,
                scale: 1.,
                alpha: 1.,
                clip: bounds,
            },
        });
        Ok(Some(index))
    }

    pub fn enter(&mut self, old: &Self, now: f64) {
        for (key, start) in &mut self.starts {
            *start = old.starts.get(key).copied().unwrap_or(now);
        }
    }

    pub fn sample(&mut self, now: f64, screen: super::Screen, behind: &mut [Element], nodes: &mut [Element]) {
        if self.tracks.is_empty() {
            return;
        }
        let root = Transform {
            shift: Vec2::ZERO,
            scale: 1.,
            alpha: 1.,
            clip: screen.bounds(),
        };
        for i in 0..self.tracks.len() {
            let (before, rest) = self.tracks.split_at_mut(i);
            let t = &mut rest[0];
            let mut current = t.parent.map_or(root, |p| before[p].value);
            if let Some((track, spec)) = &self.list {
                if t.parent == Some(*track) && spec.curve != 0. {
                    // All descendants inherit one row transform, including the transparent hit button.
                    let viewport = before[*track].bounds;
                    let dy = t.bounds.center().y - viewport.center().y - self.scroll_y;
                    current.shift.x += super::scroll::row_shift(spec.curve, dy, viewport.h) * current.scale;
                }
            }
            if let Some(a) = &t.anim {
                let [dx, dy, scale, alpha] = a.sample(now - self.starts[&a.key], screen.reduced_motion, self.beat_phase);
                let scale = scale.min(8. / current.scale);
                current.shift += (vec2(dx, dy) + t.bounds.center() * (1. - scale)) * current.scale;
                current.scale *= scale;
                current.alpha *= alpha;
            }
            if t.clip {
                current.clip = intersect(current.clip, current.apply(t.bounds));
            }
            if self.list.as_ref().is_some_and(|(track, _)| *track == i) {
                // Translate the contents, keeping the viewport and its hit mask fixed.
                current.shift.y -= self.scroll_y * current.scale;
            }
            t.value = current;
        }
        for e in behind.iter_mut().chain(nodes) {
            if let Some(i) = e.track {
                let tr = self.tracks[i].value;
                e.rect = tr.apply(e.base);
                e.clip = tr.clip;
                e.node.alpha = e.opacity * tr.alpha;
                e.scale = tr.scale;
            }
            if e.node.scroll_factor != 0. {
                // A scrollbar outside the viewport tracks the same sub-row movement.
                if e.track.is_none() {
                    e.rect = e.base;
                }
                e.rect.y += e.node.scroll_factor * self.scroll_y * e.scale;
            }
        }
    }
}

#[test]
fn beat_tracks_follow_position_even_when_the_script_is_idle() {
    let a: Animation = serde_json::from_str(r#"{"key":"hit","duration":1,"beat":true,"to":[0,0,2,1]}"#).unwrap();
    assert_eq!(a.sample(0., false, Some(0.))[2], 2.);
    assert_eq!(a.sample(0., false, Some(0.5))[2], 1.125);
    assert_eq!(a.sample(0., false, Some(1.))[2], 1.);
    assert_eq!(a.sample(0., false, None)[2], 1.);
    assert_eq!(a.sample(0., true, Some(0.9))[2], 2.);
}

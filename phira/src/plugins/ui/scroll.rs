//! A sliding window of equal-height rows. The host moves the fractional part
//! every frame; only crossing a row boundary requires another plugin callback.
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListSpec {
    pub id: String,
    pub first: u32,
    pub last: u32,
    pub step: f32,
    #[serde(default)]
    pub curve: f32,
    #[serde(default)]
    pub reset: bool,
    #[serde(default)]
    pub reduced: bool,
}

impl ListSpec {
    pub fn valid(&self) -> bool {
        !self.id.trim().is_empty() && self.id.len() <= 64 && self.first <= self.last && (0.01..=4.).contains(&self.step) && self.curve.abs() <= 1.
    }
}

/// Horizontal shift at the row centre. Both renderers use the same curve for drawing and hit testing.
pub fn row_shift(curve: f32, dy: f32, height: f32) -> f32 {
    let t = (2. * dy / height).clamp(-1., 1.);
    curve * t * t
}

#[derive(Default)]
pub struct Scroller {
    spec: Option<ListSpec>,
    position: f64, // measured in rows
    velocity: f64,
    target: Option<f64>,
    frame: f64,
    finger: Option<Finger>,
}

struct Finger {
    previous_y: f32,
    time: f64,
    moved: bool,
    stopped: bool,
}

impl Scroller {
    pub fn bind(&mut self, spec: Option<&ListSpec>, reduced: bool) {
        let Some(spec) = spec.filter(|s| s.valid()) else {
            *self = Self::default();
            return;
        };
        if spec.reset
            || self
                .spec
                .as_ref()
                .is_none_or(|old| old.id != spec.id || old.last != spec.last || old.step != spec.step)
            || self.position.floor() as u32 != spec.first
        {
            *self = Self {
                position: spec.first as f64,
                ..Self::default()
            };
        }
        let mut spec = spec.clone();
        spec.reduced |= reduced;
        if spec.reduced {
            self.velocity = 0.;
            self.target = None;
        }
        self.spec = Some(spec);
    }

    pub fn handles(&self, id: &str) -> bool {
        self.spec.as_ref().is_some_and(|s| s.id == id)
    }

    pub fn offset(&self) -> f32 {
        self.spec
            .as_ref()
            .map_or(0., |s| ((self.position - s.first as f64).clamp(0., 1.) as f32) * s.step)
    }

    pub fn begin(&mut self, time: f64) {
        let time = if time.is_finite() { time } else { self.frame };
        let stopped = self.velocity.abs() > 0.5 || self.target.is_some();
        self.target = None;
        self.velocity = 0.;
        self.finger = Some(Finger {
            previous_y: 0.,
            time,
            moved: false,
            stopped,
        });
    }

    pub fn cancel(&mut self) {
        self.finger = None;
        self.velocity = 0.;
        self.target = None;
    }

    // A grab belongs to the list even when the row under it has been recycled.
    // Returns true when a release must NOT activate the pressed row.
    pub fn drag(&mut self, dx: f32, dy: f32, time: f64, end: bool) -> bool {
        // Mouse-backed touches may carry NEG_INFINITY instead of an event time.
        let time = if time.is_finite() { time } else { self.frame };
        let (Some(spec), Some(f)) = (&self.spec, &mut self.finger) else {
            return true;
        };
        if !dx.is_finite() || !dy.is_finite() {
            self.cancel();
            return true;
        }
        f.moved |= dx * dx + dy * dy >= 0.014 * 0.014;
        if f.moved && (f.previous_y != 0. || dy.abs() >= dx.abs()) {
            let distance = ((f.previous_y - dy) / spec.step) as f64;
            let dt = time - f.time;
            if distance != 0. {
                let speed = (distance / dt.clamp(1. / 180., 0.12)).clamp(-32., 32.);
                self.velocity = if spec.reduced || dt <= 0. || dt > 0.14 {
                    0.
                } else {
                    0.36 * self.velocity + 0.64 * speed
                };
                self.position = (self.position + distance).clamp(0., spec.last as f64);
                f.previous_y = dy;
                f.time = time;
            } else if dt > 0.075 {
                self.velocity = 0.;
            }
        }
        let consumed = f.moved || f.stopped;
        if end {
            self.finger = None;
            if self.velocity.abs() < 1.2 {
                self.velocity = 0.;
            }
        }
        consumed
    }

    pub fn wheel(&mut self, y: f32) {
        let Some(spec) = &self.spec else { return };
        if self.finger.is_some() || !y.is_finite() || y == 0. {
            return;
        }
        let next = (self.target.unwrap_or(self.position) - y.signum() as f64).clamp(0., spec.last as f64);
        self.velocity = 0.;
        if spec.reduced {
            self.position = next;
        } else {
            self.target = Some(next);
        }
    }

    pub fn tick(&mut self, now: f64) -> Option<Value> {
        let spec = self.spec.as_ref()?;
        if !now.is_finite() {
            return None;
        }
        let dt = (now - self.frame).clamp(0., 0.064);
        self.frame = now;
        if self.finger.is_none() {
            if let Some(goal) = self.target {
                self.position = goal + (self.position - goal) * (-23. * dt).exp();
                if (goal - self.position).abs() < 0.003 {
                    self.position = goal;
                    self.target = None;
                }
            } else if self.velocity != 0. {
                let decay = (-7.5 * dt).exp();
                self.position = (self.position + self.velocity * (1. - decay) / 7.5).clamp(0., spec.last as f64);
                self.velocity *= decay;
                if self.velocity.abs() < 0.08 || self.position == 0. || self.position >= spec.last as f64 {
                    self.velocity = 0.;
                }
            }
        }
        let first = self.position.floor() as u32;
        (first != spec.first).then(|| json!({"kind":"scroll_to","id":spec.id,"index":first}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> ListSpec {
        ListSpec {
            id: "tracks".into(),
            first: 0,
            last: 10,
            step: 0.125,
            curve: 0.,
            reset: false,
            reduced: false,
        }
    }

    #[test]
    fn curved_rows_follow_the_viewport_even_between_script_updates() {
        let mut spec = list();
        spec.curve = 0.08;
        assert!(spec.valid());
        assert_eq!(row_shift(spec.curve, 0., 1.), 0.);
        assert_eq!(row_shift(spec.curve, -0.25, 1.), 0.02);
        assert_eq!(row_shift(spec.curve, 0.25, 1.), 0.02);
        assert_eq!(row_shift(spec.curve, 0.75, 1.), 0.08);
        spec.curve = 1.1;
        assert!(!spec.valid());
    }

    #[test]
    fn flick_continues_across_rebind_then_stops_on_press() {
        let mut s = Scroller::default();
        let mut spec = list();
        s.bind(Some(&spec), false);
        s.tick(1.);
        s.begin(1.);
        assert!(s.drag(0., -0.09, 1.025, false));
        assert!(s.tick(1.025).is_none());
        assert!((s.offset() - 0.09).abs() < 0.0001);
        assert!(s.drag(0., -0.09, 1.030, true));
        let event = s.tick(1.069).unwrap();
        assert_eq!(event["kind"], "scroll_to");
        assert_eq!(event["index"], 1);
        spec.first = 1;
        s.bind(Some(&spec), false);
        let offset = s.offset();
        assert!(offset > 0.);
        s.begin(1.07);
        assert!(s.drag(0., 0., 1.075, true));
        assert!(s.tick(1.12).is_none());
        assert_eq!(offset, s.offset());
        s.begin(1.13);
        assert!(!s.drag(0., 0., 1.14, true));
    }

    #[test]
    fn mouse_timestamp_falls_back_to_the_frame_clock() {
        let mut s = Scroller::default();
        s.bind(Some(&list()), false);
        s.tick(1.);
        s.begin(f64::NEG_INFINITY);
        s.tick(1.02);
        s.drag(0., -0.09, f64::NEG_INFINITY, true);
        assert!(s.tick(1.025).is_none());
        assert!(s.offset().is_finite() && s.offset() > 0.09);
    }

    #[test]
    fn boundaries_reset_and_reduced_motion() {
        let mut s = Scroller::default();
        let mut spec = list();
        s.bind(Some(&spec), true);
        s.begin(1.);
        s.drag(0., -0.075, 1.02, true);
        assert!(s.tick(5.).is_none());
        assert!((s.offset() - 0.075).abs() < 0.0001);
        spec.reset = true;
        s.bind(Some(&spec), true);
        assert_eq!(s.offset(), 0.);
        s.begin(5.);
        s.drag(0., -4., 5.05, true);
        assert_eq!(s.tick(5.1).unwrap()["index"], 10);
        spec.first = 10;
        s.bind(Some(&spec), true);
        s.wheel(-1.);
        assert!(s.tick(5.2).is_none());
        s.wheel(1.);
        assert_eq!(s.tick(5.3).unwrap()["index"], 9);
        s.bind(None, false);
        assert!(!s.handles("tracks"));
        assert!(s.tick(5.4).is_none());
    }
}

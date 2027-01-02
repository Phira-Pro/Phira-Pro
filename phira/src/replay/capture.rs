//! v6 preserves backend input separately from the v5-compatible playback tape.
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Capture {
    pub schema: u32,
    pub recorder: String,
    pub inputs: Vec<Input>,
    pub anchors: Vec<Anchor>,
    pub dropped: u64,
    /// Events are subscriber observations; only touch backends may supply OS time.
    pub clock: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Input {
    pub seq: u64,
    pub frame: u64,
    pub active: bool,
    pub event: prpr::input_capture::Input,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyEvent {
    pub t: f64,
    pub key: u64,
    pub down: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Anchor {
    pub frame: u64,
    pub uptime: f64,
    pub chart_time: f64,
    pub active: bool,
    pub speed: f32,
    /// Pixel viewport and pixel framebuffer height for exact coordinate conversion.
    pub viewport: [i32; 4],
    pub screen_height: f32,
}

impl Capture {
    pub fn new() -> Self {
        Self {
            schema: 1,
            recorder: format!("{} ({}) / replay v6 / input observer 1", crate::PRO_VERSION, env!("GIT_HASH")),
            clock: "uptime-relative; subscriber observation; touch backend timestamp when present".into(),
            ..Default::default()
        }
    }

    pub fn validate(&self, limit: usize) -> anyhow::Result<()> {
        anyhow::ensure!(self.schema == 1 && self.inputs.len() <= limit && self.anchors.len() <= limit, "Invalid input recording version or count");
        anyhow::ensure!(self.recorder.len() <= 1024 && self.clock.len() <= 1024, "Input recording description too long");
        let time = |v: f64| v.is_finite() && v.abs() <= 172800.;
        anyhow::ensure!(
            self.inputs.iter().all(|input| {
                let e = &input.event;
                matches!(e.source.as_ref(), "touch" | "mouse" | "keyboard")
                    && matches!(e.phase.as_ref(), "down" | "move" | "up" | "cancel" | "repeat")
                    && time(e.observed_time)
                    && e.event_time.is_none_or(time)
                    && e.x.is_none_or(f32::is_finite)
                    && e.y.is_none_or(f32::is_finite)
            }) && self.inputs.windows(2).all(|w| w[0].seq < w[1].seq && w[0].frame <= w[1].frame),
            "Invalid raw input sequence"
        );
        anyhow::ensure!(
            self.anchors.iter().enumerate().all(|(i, a)| a.frame == i as u64
                && time(a.uptime)
                && time(a.chart_time)
                && a.speed.is_finite()
                && a.speed > 0.
                && a.speed <= 16.
                && a.viewport[2] > 0
                && a.viewport[3] > 0
                && a.screen_height.is_finite()
                && a.screen_height > 0.)
                && self.anchors.windows(2).all(|w| w[0].frame < w[1].frame && w[0].uptime <= w[1].uptime),
            "Invalid recording clock anchor"
        );
        anyhow::ensure!(
            self.inputs
                .iter()
                .all(|i| self.anchors.get(i.frame as usize).is_some_and(|a| a.active == i.active)),
            "Input is missing its clock anchor"
        );
        Ok(())
    }

    /// Derived display tape. Raw input stays immutable and retains cancellation.
    /// This maps source time through the consuming frame's clock anchor; it does
    /// not invent sub-frame timestamps for mouse/keyboard or rejudge any notes.
    pub fn playback_touches(&self) -> Vec<super::TouchEvent> {
        use std::collections::HashMap;
        let mut ids = HashMap::new();
        let mut next_id = 0u64;
        let mut active: HashMap<u64, (f32, f32)> = HashMap::new();
        let mut out = Vec::new();
        let mut cursor = 0;
        for a in &self.anchors {
            if !a.active {
                for (id, (x, y)) in active.drain() {
                    out.push(super::TouchEvent {
                        phase: super::PHASE_UP,
                        id,
                        x,
                        y,
                        t: a.chart_time as f32,
                    });
                }
            }
            while let Some(input) = self.inputs.get(cursor).filter(|i| i.frame == a.frame) {
                cursor += 1;
                let e = &input.event;
                if !input.active || e.source == "keyboard" {
                    continue;
                }
                let (Some(x), Some(y)) = (e.x, e.y) else { continue };
                let key = (e.source.clone(), e.id);
                let id = *ids.entry(key).or_insert_with(|| {
                    let id = next_id;
                    next_id += 1;
                    id
                });
                if e.phase == "move" && !active.contains_key(&id) {
                    continue;
                }
                if matches!(e.phase.as_ref(), "up" | "cancel") && !active.contains_key(&id) {
                    continue;
                }
                let phase = match e.phase.as_ref() {
                    "down" => super::PHASE_DOWN,
                    "move" => super::PHASE_MOVE,
                    "up" | "cancel" => super::PHASE_UP,
                    _ => continue,
                };
                let [vx, vy, vw, vh] = a.viewport;
                let x = (x - vx as f32) * 2. / vw as f32 - 1.;
                // Match Judge::get_touches_in and Ui: pixel input starts at
                // the top-left, viewport origins at the bottom-left, Y down.
                let y = (y - (a.screen_height - (vy + vh) as f32) - vh as f32 / 2.) * 2. / vw as f32;
                let t = a.input_time(e);
                out.push(super::TouchEvent {
                    phase,
                    id,
                    x,
                    y,
                    t: t as f32,
                });
                if phase == super::PHASE_UP {
                    active.remove(&id);
                } else {
                    active.insert(id, (x, y));
                }
            }
        }
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    }

    /// Derived keyboard display tape from the raw observer log. Repeats and
    /// inactive frames are ignored, and losing focus/pausing releases every
    /// held key so the overlay cannot stay latched after a seek or resume.
    pub fn playback_keys(&self) -> Vec<KeyEvent> {
        use std::collections::BTreeSet;
        let mut held = BTreeSet::new();
        let mut out = Vec::new();
        let mut cursor = 0;
        for a in &self.anchors {
            if !a.active {
                for key in std::mem::take(&mut held) {
                    out.push(KeyEvent {
                        t: a.chart_time,
                        key,
                        down: false,
                    });
                }
            }
            while let Some(input) = self.inputs.get(cursor).filter(|i| i.frame == a.frame) {
                cursor += 1;
                if !input.active || !a.active {
                    continue;
                }
                let e = &input.event;
                if e.source != "keyboard" {
                    continue;
                }
                let t = a.input_time(e);
                match e.phase.as_ref() {
                    "down" if held.insert(e.id) => out.push(KeyEvent { t, key: e.id, down: true }),
                    "up" if held.remove(&e.id) => out.push(KeyEvent { t, key: e.id, down: false }),
                    _ => {}
                }
            }
        }
        if let Some(last) = self.anchors.last() {
            for key in std::mem::take(&mut held) {
                out.push(KeyEvent {
                    t: last.chart_time,
                    key,
                    down: false,
                });
            }
        }
        // Preserve the recorded event order (important when a keyboard seek
        // rewinds chart time), but keep timestamps monotonic for playback.
        let mut last_t = f64::NEG_INFINITY;
        for event in &mut out {
            event.t = event.t.max(last_t);
            last_t = event.t;
        }
        out
    }
}

impl Anchor {
    fn input_time(&self, e: &prpr::input_capture::Input) -> f64 {
        let observed = e.event_time.unwrap_or(e.observed_time);
        let t = self.chart_time + (observed - self.uptime) * self.speed as f64;
        // An incompatible backend clock cannot silently move an input to
        // another part of the song. The raw value remains available.
        if (observed - self.uptime).abs() <= 0.25 {
            t
        } else {
            self.chart_time
        }
    }
}

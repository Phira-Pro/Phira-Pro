//! Capture gestures on the pressed control only. Scripts never see device IDs or global touches.
use super::view::{Destination, Element, Kind, Navigation};
use macroquad::prelude::{Touch, TouchPhase, Vec2};
use serde_json::{json, Value};

#[derive(PartialEq, Eq, Debug)]
pub(crate) enum Response {
    Pass,
    Consumed,
    Open(Destination),
    Navigate(Navigation),
}

struct Grab {
    pointer: u64,
    // Only the first pointer drives a control. Swallow the rest of a second
    // gesture too, even if the first pointer lets go in the meantime.
    primary: bool,
    id: String,
    kind: Kind,
    open: Option<Destination>,
    chart: String,
    route: String,
    last: Vec2,
}

#[derive(Default)]
pub(super) struct Input {
    grabs: Vec<Grab>,
    pub events: Vec<Value>,
}

impl Input {
    pub fn push(&mut self, event: Value) {
        if self.events.len() == 64 {
            self.events.remove(0);
        }
        self.events.push(event);
    }
    pub fn pressed(&self) -> Option<&str> {
        self.grabs.iter().rev().find(|g| g.primary).map(|g| g.id.as_str())
    }

    pub fn release(&mut self, pointer: u64) {
        self.grabs.retain(|g| g.pointer != pointer);
    }

    pub fn touch(&mut self, nodes: &[Element], touch: &Touch) -> Response {
        let pos = touch.position;
        if touch.phase == TouchPhase::Started {
            let Some(e) = nodes.iter().rev().find(|e| e.hit(pos)) else {
                return Response::Pass;
            };
            if self.grabs.len() >= 16 {
                return Response::Consumed;
            }
            self.grabs.push(Grab {
                pointer: touch.id,
                primary: !self.grabs.iter().any(|g| g.primary && g.id == e.node.id),
                id: e.node.id.clone(),
                kind: e.node.kind,
                open: e.node.open,
                chart: e.node.chart.clone(),
                route: e.node.route.clone(),
                last: pos,
            });
        }
        let Some(index) = self.grabs.iter().position(|g| g.pointer == touch.id) else {
            return Response::Pass;
        };
        let g = &mut self.grabs[index];
        let ended = touch.phase == TouchPhase::Ended;
        let cancelled = touch.phase == TouchPhase::Cancelled;
        let mut response = Response::Consumed;
        let control = nodes.iter().find(|e| {
            e.node.id == g.id
                && e.node.kind == g.kind
                && !e.node.disabled
                && e.node.open == g.open
                && e.node.chart == g.chart
                && e.node.route == g.route
        });
        if let Some(e) = control.filter(|_| g.primary) {
            let phase = match touch.phase {
                TouchPhase::Started => "start",
                TouchPhase::Moved => "move",
                TouchPhase::Ended => "end",
                TouchPhase::Cancelled => "cancel",
                TouchPhase::Stationary => return Response::Consumed,
            };
            let event = match g.kind {
                Kind::Button if ended && e.hit(pos) => {
                    if let Some(dest) = g.open {
                        response = if dest.legacy() {
                            Response::Open(dest)
                        } else {
                            Response::Navigate(Navigation {
                                target: dest,
                                owner: String::new(),
                                chart: g.chart.clone(),
                                route: g.route.clone(),
                            })
                        };
                        None
                    } else {
                        Some(json!({"id":g.id, "kind":"click"}))
                    }
                }
                Kind::Toggle if ended && e.hit(pos) => Some(json!({"id":g.id, "kind":"change", "value":!e.node.checked})),
                Kind::Slider if !cancelled => {
                    Some(json!({"id":g.id, "kind":"change", "phase":phase, "value":((pos.x-e.rect.x)/e.rect.w).clamp(0.,1.)}))
                }
                Kind::Drag => {
                    let delta = if cancelled { Vec2::ZERO } else { pos - g.last };
                    Some(json!({"id":g.id, "kind":"drag", "phase":phase, "dx":delta.x, "dy":delta.y}))
                }
                _ => None,
            };
            g.last = pos;
            if let Some(mut event) = event {
                // Coalesce moves before the next UI tick. Preserve the full drag distance.
                if phase == "move" {
                    let previous = self.events.iter().rposition(|v| v["id"] == g.id);
                    if let Some(i) = previous.filter(|&i| self.events[i]["phase"] == "move") {
                        let old = self.events.remove(i);
                        if g.kind == Kind::Drag {
                            for key in ["dx", "dy"] {
                                event[key] = json!(old[key].as_f64().unwrap_or(0.) + event[key].as_f64().unwrap_or(0.));
                            }
                        }
                    }
                }
                self.push(event);
            }
        }
        if ended || cancelled {
            self.grabs.swap_remove(index);
        }
        response
    }
}

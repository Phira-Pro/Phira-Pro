//! Fixture-only host for the PRO example. No installed plugins, account, saves or chart files.
use rhai::{Dynamic, Engine, Scope, AST};
use serde_json::{json, Value};
use std::sync::Arc;

const SCRIPT: &str = include_str!("../../../docs/plugins/examples/pulse/main.rhai");
const MANIFEST: &str = include_str!("../../../docs/plugins/examples/pulse/manifest.json");

fn sample_charts() -> Vec<Value> {
    [
        ("Blue Horizon", "Northwind", 13),
        ("Afterglow", "Stella", 15),
        ("星图", "北纬四十度", 9),
        ("Luminous", "Halcyon", 12),
        ("Sunset Drive", "Night Shift", 14),
        ("Solstice", "Ray", 11),
        ("浮光", "微澜", 7),
        ("Overtone", "Piano Room", 16),
        ("The Long Road Home", "Riverside", 12),
        ("水面的微光", "晴川", 5),
        ("Constellation", "Stella", 10),
        ("Arc Light", "Northwind", 15),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, composer, d))| {
        let cover = format!("cover{i}");
        let played = i % 3 != 1;
        let score = if played { 997420 - i * 4721 } else { 0 };
        json!({"key":format!("demo-{i}"),"name":name,"composer":composer,"charter":(["Nova","海岸线","Aria"][i%3]),
            "id":null,"level":format!("{} {d}",if d<8 {"EZ"} else if d<12 {"HD"} else {"IN"}),
            "difficulty":d as f64,"illustrator":"PRO","cover":cover,"backdrop":cover,"has_record":played,
            "score":score,"accuracy":score as f64 / 1e6,"full_combo":i%4==0 && played,"mods":[]})
    })
    .collect()
}
fn dynamic(v: Value) -> Dynamic {
    rhai::serde::to_dynamic(v).expect("valid sample")
}

fn query(charts: &[Value], start: i64, limit: i64, search: &str, order: &str, filter: &Value) -> Dynamic {
    let text = search.trim().to_lowercase();
    let mut rows: Vec<_> = charts
        .iter()
        .filter(|c| {
            let d = c["difficulty"].as_f64().unwrap();
            let pass = match filter["record"].as_str() {
                Some("played") => c["has_record"] == true,
                Some("unplayed") => c["has_record"] == false,
                Some("full_combo") => c["full_combo"] == true,
                _ => true,
            };
            pass && d >= filter["min_difficulty"].as_f64().unwrap_or(0.)
                && d <= filter["max_difficulty"].as_f64().unwrap_or(f64::MAX)
                && ["name", "level", "composer", "charter"]
                    .iter()
                    .any(|&k| c[k].as_str().unwrap().to_lowercase().contains(&text))
        })
        .collect();
    let field = order.trim_start_matches('-');
    if field != "default" {
        rows.sort_by(|a, b| match (a[field].as_f64(), b[field].as_f64()) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            _ => a[field].as_str().cmp(&b[field].as_str()),
        });
    }
    if order.starts_with('-') {
        rows.reverse();
    }
    let total = rows.len();
    let size = limit.clamp(1, 48) as usize;
    let offset = if start as usize >= total {
        total.saturating_sub(1) / size * size
    } else {
        start as usize
    };
    dynamic(json!({"total":total,"offset":offset,"items":&rows[offset..total.min(offset+size)]}))
}

fn scores(charts: &[Value], key: &str, sort: &str) -> Dynamic {
    let Some(c) = charts.iter().find(|c| c["key"] == key && c["has_record"] == true) else {
        return dynamic(json!([]));
    };
    let score = c["score"].as_u64().unwrap();
    let mut rows: Vec<Value> = [(0, 720), (12347, 522), (43202, 397), (44417, 451), (70237, 308)]
        .into_iter()
        .enumerate()
        .map(|(i, (delta, combo))| {
            json!({"score":score-delta,"accuracy":(score-delta) as f64/1e6+if i==3 {0.01} else {0.0},
            "max_combo":combo,"full_combo":i==0 && c["full_combo"]==true})
        })
        .collect();
    if sort == "accuracy" {
        rows.sort_by(|a, b| b[sort].as_f64().partial_cmp(&a[sort].as_f64()).unwrap());
    }
    dynamic(json!(rows))
}

// Names in the preview are display data only. No gameplay settings are applied.
fn mods(input: rhai::Array, action: &str) -> Dynamic {
    let mut active: Vec<String> = input.into_iter().map(|s| s.to_string()).collect();
    let note = ["note_tap", "note_drag", "note_flick"];
    if action == "note_behavior" {
        let next = note.iter().position(|&s| active.iter().any(|k| k == s)).map_or(0, |i| i + 1);
        active.retain(|k| !note.contains(&k.as_str()));
        if let Some(&k) = note.get(next) {
            active.push(k.into());
        }
    } else if !action.is_empty() {
        if let Some(i) = active.iter().position(|k| k == action) {
            active.remove(i);
        } else {
            for set in [&["fade_in", "fade_out"][..], &["instant_death_ap", "instant_death_fc", "no_fail"]] {
                if set.contains(&action) {
                    active.retain(|k| !set.contains(&k.as_str()));
                }
            }
            active.push(action.into());
        }
    }
    let unrated = active.iter().any(|k| {
        matches!(
            k.as_str(),
            "autoplay"
                | "no_shader"
                | "strict_judge"
                | "fullscreen_judge"
                | "no_fail"
                | "no_combo_score"
                | "perfect_sound"
                | "milthm"
                | "note_tap"
                | "note_drag"
                | "note_flick"
        )
    });
    dynamic(json!({"active":active,"unrated":unrated}))
}

pub struct Model {
    engine: Engine,
    script: AST,
    settings: Dynamic,
    charts: Arc<Vec<Value>>,
    pub ctx: Value,
    pub view: Value,
}

impl Model {
    pub fn new(empty: bool) -> Self {
        let charts = Arc::new(if empty { vec![] } else { sample_charts() });
        let mut engine = Engine::new();
        engine
            .set_module_resolver(rhai::module_resolvers::DummyModuleResolver::new())
            .set_max_operations(25000)
            .set_max_call_levels(32)
            .set_max_expr_depths(64, 32)
            .set_max_string_size(128 << 10)
            .set_max_array_size(65536)
            .set_max_map_size(65536);
        let data = charts.clone();
        engine.register_fn("library_get", move |key: &str| data.iter().find(|x| x["key"] == key).cloned().map_or(Dynamic::UNIT, dynamic));
        let data = charts.clone();
        engine.register_fn("library_query", move |start: i64, limit: i64, q: &str, s: &str| query(&data, start, limit, q, s, &Value::Null));
        let data = charts.clone();
        engine.register_fn("library_query", move |start: i64, limit: i64, q: &str, s: &str, f: rhai::Map| {
            let filter = rhai::serde::from_dynamic(&Dynamic::from_map(f)).unwrap();
            query(&data, start, limit, q, s, &filter)
        });
        let data = charts.clone();
        engine.register_fn("library_scores", move |key: &str, sort: &str| scores(&data, key, sort));
        engine.register_fn("play_mods", mods);
        let script = engine.compile(SCRIPT).expect("compile PRO");
        let settings = dynamic(serde_json::from_str::<Value>(MANIFEST).unwrap()["settings"].take());
        let ctx = json!({"api":7,"page":"home","state":{},"selected":"","search":"","mod_search":"",
            "features":{"button_scroll":true,"scroll_list":true,"scroll_curve":true,"hover":true,"hit_circle":true,"image_region":true,"clock":true},
            "width":2.0,"height":1.125,
            "library":{"count":charts.len(),"scores":true,"filters":true,"mods":true},"reduced_motion":false,
            "events":[],"first":true,"time":0.0});
        Self {
            engine,
            script,
            settings,
            charts,
            ctx,
            view: Value::Null,
        }
    }

    pub fn chart(&self, key: &Value) -> Option<&Value> {
        self.charts.iter().find(|c| &c["key"] == key)
    }

    pub fn update(&mut self, aspect: f32, time: f64, event: Option<Value>) {
        self.ctx["events"] = Value::Array(event.into_iter().collect());
        self.ctx["time"] = json!(time);
        self.ctx["height"] = json!(2.0 / aspect);
        let output = self
            .engine
            .call_fn::<Dynamic>(&mut Scope::new(), &self.script, "on_ui", (dynamic(self.ctx.clone()), self.settings.clone()))
            .expect("PRO on_ui");
        self.view = rhai::serde::from_dynamic(&output).unwrap();
        self.ctx["state"] = self.view["state"].take();
        self.ctx["first"] = json!(false);
    }
    pub fn back(&self) -> &'static str {
        let s = &self.ctx["state"];
        if s["mod_open"] == true {
            "close_mods"
        } else if self.ctx["page"] == "library" {
            "back"
        } else if s["mode"] != "" {
            "dismiss"
        } else if s["folded"] == false {
            "fold"
        } else {
            ""
        }
    }
    pub fn navigate(&mut self, id: &str, open: &str, chart: &str) -> Option<Value> {
        match open {
            "library" | "home" | "back" => {
                self.ctx["page"] = json!(if open == "library" { "library" } else { "home" });
                self.ctx["first"] = json!(true);
                None
            }
            "select" => {
                self.ctx["selected"] = json!(chart);
                Some(json!({"kind":"select","id":"","chart":chart}))
            }
            _ => Some(json!({"kind":"click","id":id})),
        }
    }
}

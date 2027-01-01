//! Exercise real hit targets through the same renderer and pointer handler as the window.
use super::app::{App, Dialog};
use macroquad::prelude::*;
use serde_json::json;

pub const DIR: &str = "target/pro-preview-qa";

fn target(app: &App, id: &str) -> Rect {
    app.painter
        .hits
        .iter()
        .find(|h| h.id() == id)
        .unwrap_or_else(|| panic!("missing {id}, found {:?}", app.painter.hits.iter().map(|h| h.id()).collect::<Vec<_>>()))
        .rect
}
async fn frame(app: &mut App) {
    next_frame().await;
    app.draw(get_time());
    let view = &app.model.view;
    fn count(v: &serde_json::Value) -> usize {
        v.as_array().map_or(0, |a| a.iter().map(|n| 1 + count(&n["children"])).sum())
    }
    let budget = if app.model.ctx["page"] == "library" { 192 } else { 128 };
    let nodes = count(&view["behind"]) + count(&view["nodes"]);
    assert!(nodes <= budget, "theme node budget exceeded {nodes}/{budget}, state {}", app.model.ctx["state"]);
}
fn shot(name: &str) {
    get_screen_data().export_png(&format!("{DIR}/{name}.png"));
}
async fn click(app: &mut App, id: &str) {
    let point = target(app, id).center();
    let top = app.painter.hits.iter().rev().find(|h| h.contains(point)).unwrap();
    assert_eq!(top.id(), id, "occluded {id}");
    app.down(point);
    app.drag(point, true);
    frame(app).await;
}
async fn search(app: &mut App, id: &str, term: &str) {
    click(app, id).await;
    let Some(Dialog::Search { text, .. }) = &mut app.dialog else {
        panic!("no search on {id}")
    };
    *text = term.to_string();
    click(app, "@ok").await;
}

pub async fn run(app: &mut App) {
    // Keep the packaged test library and the standalone preview visually identical.
    std::fs::create_dir_all(format!("{DIR}/sample-covers")).unwrap();
    for (i, cover) in super::fixtures::sample_covers(include_bytes!("../covers.png")).enumerate() {
        cover.save(format!("{DIR}/sample-covers/{i}.png")).unwrap();
    }
    // Freeze transitions while exercising hit tests at their destination.
    app.model.ctx["reduced_motion"] = json!(true);
    app.model.update(16. / 9., get_time(), None);
    frame(app).await;
    shot("intro");
    let hub = target(app, "hub");
    app.down(hub.point() + Vec2::splat(3.));
    app.drag(hub.point() + Vec2::splat(3.), true);
    assert_eq!(app.model.ctx["state"]["folded"], true);
    click(app, "hub").await;
    shot("home");
    let locale = app.model.ctx["locale"].clone();
    click(app, "@language").await;
    assert_ne!(app.model.ctx["locale"], locale);
    let translated = if locale == "en-US" { "快速游玩" } else { "Quick play" };
    assert!(app.model.view.to_string().contains(translated));
    click(app, "@language").await;
    assert_eq!(app.model.ctx["locale"], locale);
    click(app, "settings").await;
    click(app, "cat1").await;
    shot("settings");
    let scale = target(app, "scale");
    app.down(scale.center());
    app.drag(scale.center(), true);
    assert!((app.model.ctx["state"]["scale"].as_f64().unwrap() - 0.9).abs() < 0.001);
    frame(app).await;
    click(app, "artwork").await;
    assert_eq!(app.model.ctx["state"]["artwork"], false);
    click(app, "artwork").await;
    click(app, "close_drawer").await;
    click(app, "browse").await;
    shot("browser");
    click(app, "layout").await;
    assert_eq!(app.model.ctx["state"]["list"], true);
    click(app, "layout").await;
    click(app, "card1").await;
    click(app, "library").await;
    assert_eq!(app.model.ctx["state"]["pick"], "demo-1");
    click(app, "mods").await;
    search(app, "find_mod", "mx").await;
    target(app, "mod_flip_x");
    assert!(!app.painter.hits.iter().any(|h| h.id() == "mod_no_fail"));
    search(app, "find_mod", "").await;
    click(app, "mod_no_fail").await;
    click(app, "mod_flip_x").await;
    click(app, "save_preset").await;
    click(app, "clear_mods").await;
    click(app, "use_preset").await;
    assert_eq!(app.model.ctx["state"]["mod_list"].as_array().unwrap().len(), 2);
    shot("mods");
    click(app, "@ratio1").await;
    shot("mods-20x9");
    click(app, "mod_play").await;
    assert!(
        matches!(&app.dialog,Some(Dialog::Chart{name,mods,..}) if name.contains("Afterglow") && mods.contains("no_fail") && mods.contains("flip_x"))
    );
    shot("launch");
    click(app, "@ok").await;
    click(app, "mod_done").await;
    click(app, "row0").await;
    assert!(!app.model.view["behind"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["animate"].is_object()));
    shot("library-20x9");
    click(app, "@ratio0").await;
    shot("library");
    let row = target(app, "row2").center();
    let second = target(app, "row1");
    app.down(row);
    app.drag(row - vec2(0., 29.), false);
    frame(app).await;
    assert!((target(app, "row2").center().y - row.y + 29.).abs() < 0.1);
    assert!(target(app, "row1").x > second.x);
    assert_eq!(app.model.ctx["state"]["start"], 0);
    shot("mid-scroll");
    app.drag(row - vec2(0., 100.), false);
    frame(app).await;
    app.drag(row, true);
    frame(app).await;
    assert_eq!(app.model.ctx["state"]["pick"], "demo-0");
    app.down(row);
    app.drag(row - vec2(0., 100.), true);
    frame(app).await;
    assert!(app.model.ctx["state"]["start"].as_i64().unwrap() > 0);
    assert_eq!(app.model.ctx["state"]["pick"], "demo-0");
    click(app, "locate").await;
    assert_eq!(app.model.ctx["state"]["start"], 0);
    search(app, "search", "星图").await;
    assert_eq!(app.model.ctx["state"]["pick"], "demo-2");
    search(app, "search", "").await;
    click(app, "difficulty").await;
    assert_eq!(app.model.ctx["state"]["min_level"], 9);
    click(app, "status").await;
    click(app, "order").await;
    click(app, "reset").await;
    click(app, "@ratio2").await;
    click(app, "play").await;
    assert!(matches!(app.dialog, Some(Dialog::Chart { .. })));
    click(app, "@ok").await;
    click(app, "@ratio3").await;
    click(app, "@back").await;
    assert_eq!(app.model.ctx["page"], "home");
    click(app, "library").await;
    click(app, "@empty").await;
    shot("empty");
    assert!(!app.painter.hits.iter().any(|h| h.id() == "play"));
    click(app, "empty").await;
    assert!(matches!(app.dialog, Some(Dialog::Native(_))));
    click(app, "@ok").await;
    click(app, "@empty").await;
    target(app, "row0");
    click(app, "@reset").await;
    assert_eq!(app.model.ctx["library"]["count"], 12);
    app.model.ctx["reduced_motion"] = json!(false);
    click(app, "@ratio0").await;
    let start = get_time();
    next_frame().await;
    app.draw(start + 0.5);
    let center = target(app, "hub").center();
    app.down(center);
    app.drag(center, true);
    next_frame().await;
    app.draw(start + 0.51);
    let initial = target(app, "hub");
    next_frame().await;
    app.draw(start + 1.);
    let final_disc = target(app, "hub");
    assert!(initial.w > final_disc.w && initial.center().x > final_disc.center().x);
    shot("home-animated");
    next_frame().await;
    app.draw(start + 1.38);
    shot("home-contracted");
    click(app, "quick").await;
    assert!(matches!(app.dialog, Some(Dialog::Chart { .. })));
    click(app, "@ok").await;
    next_frame().await;
    app.draw(start + 1.45);
    click(app, "library").await;
    // Seven rows, five scores and a fading cover exercise the maximum animated scene.
    for (row, prev) in [("row2", "cover0"), ("row3", "cover2"), ("row5", "cover3")] {
        click(app, row).await;
        assert!(app.model.view["behind"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["image"] == prev && node["animate"]["to"][3] == 0));
    }
    click(app, "mods").await;
    assert_eq!(app.model.ctx["state"]["mod_open"], true);
    std::fs::write(format!("{DIR}/ok.txt"),"PRO UI preview passed. Four aspect ratios, animation, pointer routing, sliders, continuous scroll, UTF-8 search, filters, presets, launch summary and empty library.").unwrap();
}

// Optional deterministic capture of the real theme, including the sub-row
// movement between script updates. This uses the same list physics as the client.
pub async fn capture(app: &mut App) {
    std::fs::create_dir_all(format!("{DIR}/frames")).unwrap();
    for i in 0..300 {
        let t = i as f64 / 30.;
        let tap = match i {
            47 => Some("hub"),
            132 => Some("library"),
            221 => Some("row2"),
            248 => Some("mods"),
            270 => Some("mod_flip_x"),
            _ => None,
        };
        if let Some(id) = tap {
            let p = target(app, id).center();
            app.down(p);
            app.drag(p, true);
        }
        if i == 169 {
            app.list.begin(t);
        }
        if (170..=182).contains(&i) {
            let progress = (i - 169) as f32 / 13.;
            app.list.drag(0., -0.41 * progress.powf(1.46), t, i == 182);
        }
        app.draw(t);
        get_screen_data().export_png(&format!("{DIR}/frames/{i:03}.png"));
        next_frame().await;
    }
}

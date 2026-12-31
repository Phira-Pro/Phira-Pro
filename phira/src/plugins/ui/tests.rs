use super::*;
use crate::plugins::{self, Manifest};
use macroquad::prelude::{vec2, Vec2};

const EXAMPLE: &str = include_str!("../../../../docs/plugins/examples/orbit/main.rhai");
#[path = "v7_tests.rs"]
mod v7;

fn orbit() -> Installed {
    let manifest: Manifest = serde_json::from_str(include_str!("../../../../docs/plugins/examples/orbit/manifest.json")).unwrap();
    Installed {
        settings: manifest.settings.clone(),
        manifest,
        script: EXAMPLE.into(),
        enabled: true,
    }
}

fn screen(page: &'static str) -> Screen {
    Screen {
        page,
        width: 1280,
        height: 720,
        reduced_motion: false,
    }
}

fn start(p: Installed) {
    RUNTIME.with(|r| *r.borrow_mut() = vec![Runtime::load(p).unwrap()]);
}

fn inspect<T>(f: impl FnOnce(&Session) -> T) -> T {
    RUNTIME.with(|r| {
        let runtime = r.borrow();
        let r = &runtime[0];
        assert!(r.error.is_none(), "{:?}", r.error);
        f(r.ui.as_ref().unwrap())
    })
}

fn send(phase: TouchPhase, position: Vec2) -> Response {
    touch(
        PageId::Home,
        &Touch {
            phase,
            id: 99,
            position,
            time: 1.,
        },
    )
}

fn center(id: &str) -> Vec2 {
    inspect(|s| s.view.nodes.iter().find(|e| e.node.id == id).unwrap().rect.center())
}

fn click(id: &str) -> Response {
    let p = center(id);
    assert_eq!(send(TouchPhase::Started, p), Response::Consumed);
    send(TouchPhase::Ended, p)
}

#[test]
fn documented_counter_updates_only_when_clicked() {
    let manual = include_str!("../../../../docs/plugins/ui.md");
    let snippet = |start: &str| manual.split_once(start).unwrap().1.split_once("```").unwrap().0.trim();
    let manifest: Manifest = serde_json::from_str(snippet("```json")).unwrap();
    let id = manifest.id.clone();
    start(Installed {
        settings: manifest.settings.clone(),
        manifest,
        script: snippet("```rhai").into(),
        enabled: true,
    });
    let panel = Some(screen("panel"));
    assert!(!prepare(Some(screen("home")), 0., None).active);
    assert!(prepare_for(panel, 0., None, Some(&id)).active);
    let position = center("add");
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        assert_eq!(
            touch_panel(&Touch {
                phase,
                position,
                id: 1,
                time: 0.
            }),
            Response::Consumed
        );
    }
    prepare_for(panel, 0., None, Some(&id));
    prepare_for(panel, 10., None, Some(&id));
    inspect(|s| {
        assert_eq!(s.state["count"], 1);
        assert_eq!(s.view.nodes[0].node.text, "次数  1");
        assert_eq!(s.last_tick, 0.);
    });
}

#[test]
fn rapid_drags_stay_separate_and_a_second_finger_cannot_click_through() {
    let mut p = orbit();
    p.script = r#"fn on_ui(ctx, settings) {
        #{ nodes: [#{ kind: "drag", id: "d", rect: [0,0,1,1] }] }
    }"#
    .into();
    start(p);
    prepare(Some(screen("home")), 0., None);
    let pos = center("d");
    let event = |id, phase, x| {
        let t = Touch {
            phase,
            id,
            position: pos + vec2(x, 0.),
            time: 0.,
        };
        assert_eq!(touch(PageId::Home, &t), Response::Consumed);
    };
    event(1, TouchPhase::Started, 0.);
    event(2, TouchPhase::Started, 0.);
    event(1, TouchPhase::Moved, 0.25);
    event(1, TouchPhase::Ended, 0.25);
    event(2, TouchPhase::Moved, 0.75);
    event(2, TouchPhase::Ended, 0.75);
    event(1, TouchPhase::Started, 0.);
    event(1, TouchPhase::Moved, -0.25);
    event(1, TouchPhase::Ended, -0.25);
    inspect(|s| {
        let events = &s.input.events;
        assert_eq!(events.len(), 6);
        assert_eq!(events[1]["dx"], 0.25);
        assert_eq!(events[4]["dx"], -0.25);
        assert_eq!(s.input.pressed(), None);
    });
}

#[test]
fn package_versions_permissions_and_callback() {
    let tmp = tempfile::tempdir().unwrap();
    let index = tmp.path().join("plugins/index.json");
    let zip = tmp.path().join("orbit.zip");
    plugins::tests::write_example_package(&zip, "orbit", &["manifest.json", "main.rhai"]);
    plugins::install_package(&zip, &index).unwrap();
    let p = plugins::read_index_at(&index).unwrap().remove(0);
    assert!(!p.enabled);
    let mut manifest = p.manifest;
    for version in [1, 2, 3, 4, 5, 8] {
        manifest.api = version;
        assert!(plugins::verify(&manifest, EXAMPLE).is_err());
    }
    manifest.api = 6;
    assert!(plugins::verify(&manifest, "fn on_ui(ctx) { #{} }").is_err());
    manifest.permissions.remove(0);
    assert!(plugins::verify(&manifest, EXAMPLE).is_err());
    manifest.permissions = vec!["ui.render".into(), "ui.io".into()];
    assert!(plugins::verify(&manifest, EXAMPLE).is_err());
    assert_eq!(plugins::callback_operation_limit("on_ui", u64::MAX), 25_000);
}

#[test]
fn shipped_theme_switches_pages_and_controls_without_overwriting_report() {
    start(orbit());
    RUNTIME.with(|list| list.borrow_mut()[0].report = json!({"score":10}));
    let home = Some(screen("home"));
    let status = prepare(home, 1., None);
    inspect(|s| assert_eq!(s.view.refresh_hz, 0));
    assert!(status.active && status.replace_page);
    assert_eq!(click("start"), Response::Open(Destination::Library));
    assert_eq!(click("palette"), Response::Consumed);
    prepare(home, 1., None);
    inspect(|s| assert_eq!(s.state["theme"], 1));
    click("hud");
    prepare(home, 1., None);
    inspect(|s| assert_eq!(s.state["hud"], false));
    let pos = center("opacity");
    send(TouchPhase::Started, pos);
    send(TouchPhase::Moved, pos + vec2(0.01, 0.0));
    send(TouchPhase::Ended, pos - vec2(0.5, 0.0));
    prepare(home, 1., None);
    inspect(|s| assert_eq!(s.state["opacity"], 0.0));
    let pos = center("handle");
    send(TouchPhase::Started, pos);
    for i in 1..=100 {
        send(TouchPhase::Moved, pos - vec2(i as f32 / 500., 0.));
    }
    send(TouchPhase::Ended, pos - vec2(0.25, 0.));
    inspect(|s| assert_eq!(s.input.events.len(), 3));
    prepare(home, 1., None);
    assert!((center("handle").x - pos.x + 0.25).abs() < 1e-5);
    click("reset");
    prepare(home, 1., None);
    click("native");
    assert!(!prepare(home, 1., None).replace_page);
    let play = slot("home", "play", Cap(true, true, true), Rect::default());
    assert!((play.x - 0.025).abs() < 1e-5);
    assert_eq!(send(TouchPhase::Started, play.center()), Response::Pass);
    prepare(Some(screen("history")), 1., None);
    assert_eq!(row_height("history"), Some(0.115));
    assert_eq!(slot("home", "play", Cap(true, true, true), Rect::default()), Rect::default());
    let game = Overlay::Game {
        time: 15.,
        duration: 60.,
        combo: 5,
        score: 1234,
        accuracy: 0.97,
    };
    prepare(Some(screen("game")), 1., Some(game));
    inspect(|s| assert_eq!(s.view.nodes[0].node.value, 0.25));
    assert_eq!(send(TouchPhase::Started, Vec2::ZERO), Response::Pass);
    prepare(home, 1., None);
    inspect(|s| assert_eq!(s.state["native"], true));
    assert_eq!(plugins::reports()["example.orbit"], r#"{"score":10}"#);
    reset();
    assert_eq!(send(TouchPhase::Started, Vec2::ZERO), Response::Pass);
}

#[test]
fn manager_panel_is_private_and_shares_the_owners_state() {
    start(orbit());
    let mut other = orbit();
    other.manifest.id = "other".into();
    other.script = r#"fn on_ui(ctx, settings) { if ctx.page == "panel" { throw "wrong owner"; } #{} }"#.into();
    RUNTIME.with(|list| list.borrow_mut().push(Runtime::load(other).unwrap()));
    let panel = Some(screen("panel"));
    let owner = Some("example.orbit");
    assert!(prepare_for(panel, 0., None, owner).active);
    let position = center("palette");
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        assert_eq!(
            touch_panel(&Touch {
                id: 3,
                phase,
                position,
                time: 0.
            }),
            Response::Consumed
        );
    }
    prepare_for(panel, 0., None, owner);
    assert!(prepare(Some(screen("home")), 0., None).replace_page);
    inspect(|s| assert_eq!(s.state["theme"], 1));
    assert_eq!(plugins::reports()["other"], "null");
}

#[test]
fn snapshots_reject_non_finite_numbers_and_excessive_depth_before_serde() {
    assert!(check_output(&rhai::Dynamic::from(f64::NAN), 0).is_err());
    let mut v = rhai::Dynamic::UNIT;
    for _ in 0..25 {
        v = rhai::Dynamic::from_array(vec![v]);
    }
    assert!(check_output(&v, 0).is_err());
}

#[test]
fn cached_layout_recomputes_on_resize_and_filters_game_data() {
    let mut p = orbit();
    p.manifest.permissions = vec!["ui.render".into()];
    p.script = r#"fn on_ui(ctx, settings) {
        if ctx.contains("game") { throw "unexpected game data"; }
        let count = if ctx.state.contains("count") { ctx.state.count + 1 } else { 1 };
        #{state:#{count:count, first:ctx.first}, refresh_hz:100,
          nodes:[#{kind:"rect", anchor:[1,1], rect:[-0.1,-0.2,0.4,0.2]}]}
    }"#
    .into();
    start(p);
    let mut home = screen("home");
    prepare(Some(home), 1., None);
    prepare(Some(home), 1.02, None);
    inspect(|s| assert_eq!(s.state, json!({"count":1,"first":true})));
    prepare(Some(home), 1.06, None);
    inspect(|s| assert_eq!(s.state, json!({"count":2,"first":false})));
    home.height = 960;
    prepare(Some(home), 1.061, None);
    inspect(|s| {
        assert_eq!(s.state, json!({"count":3,"first":true}));
        let r = s.view.nodes[0].rect;
        assert!((r.right() - 0.9).abs() < 1e-5 && (r.bottom() - 0.55).abs() < 1e-5);
    });
    prepare(
        Some(screen("game")),
        2.,
        Some(Overlay::Game {
            time: 1.,
            duration: 1.,
            combo: 0,
            score: 0,
            accuracy: 1.,
        }),
    );
    inspect(|s| assert!(s.screen.is_none() && s.view.nodes.is_empty()));
}

#[test]
fn controls_use_paint_order_clipping_and_pointer_capture() {
    let mut p = orbit();
    p.script = r##"fn on_ui(ctx, settings) {
        #{nodes:[
            #{kind:"button", id:"lower", rect:[0,0,2,1]},
            #{kind:"group", rect:[0.5,0.5,0.5,0.5], clip:true, children:[
                #{kind:"button",id:"upper",rect:[0,0,1,1],color:"#AABBCC90"},
                #{kind:"button",id:"off",rect:[0,0,1,1],disabled:true}
            ]}
        ]}
    }"##
    .into();
    start(p);
    let home = Some(screen("home"));
    prepare(home, 0., None);
    let a = vec2(-0.1, 0.);
    let b = vec2(0.1, 0.);
    for (phase, pos) in [
        (TouchPhase::Started, a),
        (TouchPhase::Ended, b),
        (TouchPhase::Started, b),
        (TouchPhase::Cancelled, b),
        (TouchPhase::Started, a),
        (TouchPhase::Ended, a),
        (TouchPhase::Started, b),
        (TouchPhase::Ended, b),
    ] {
        assert_eq!(send(phase, pos), Response::Consumed);
    }
    inspect(|s| {
        assert_eq!(
            s.input.events,
            json!([{"kind":"click","id":"upper"},{"kind":"click","id":"lower"}])
                .as_array()
                .unwrap()
                .clone()
        )
    });
    send(TouchPhase::Started, a);
    reset();
    prepare(home, 0., None);
    assert_eq!(send(TouchPhase::Ended, a), Response::Pass);
    assert_eq!(send(TouchPhase::Started, vec2(0., 0.52)), Response::Pass);
}

#[test]
fn invalid_snapshots_and_forbidden_actions_are_rejected() {
    let home = screen("home");
    let all = Permissions {
        layout: true,
        interact: true,
        game: true,
        ..Default::default()
    };
    let read = Permissions {
        layout: false,
        interact: false,
        game: false,
        ..Default::default()
    };
    let parse = |v, p: &Permissions| View::parse(v, home, p, &Value::Null);
    let button = json!({"kind":"button","id":"a","rect":[0,0,1,1]});
    let rect = json!({"kind":"rect","rect":[0,0,1,1]});
    assert!(parse(json!({"nodes":[button]}), &read).is_err());
    assert!(parse(json!({"replace_home":true}), &read).is_err());
    assert!(parse(json!({"slots":{"play":{"rect":[0,0,1,1]}}}), &read).is_err());
    assert!(View::parse(json!({"nodes":[button]}), screen("song"), &all, &Value::Null).is_err());
    assert!(View::parse(json!({"replace_home":true}), screen("library"), &all, &Value::Null).is_err());
    for v in [
        json!({"nodes":[button,button]}),
        json!({"behind":[button]}),
        json!({"nodes":[{"kind":"rect","rect":[0,0,1,0]}]}),
        json!({"nodes":[{"kind":"image","rect":[0,0,1,1],"image":"../secret.png"}]}),
        json!({"nodes":[{"kind":"text","rect":[0,0,1,1],"color":"#ZZZZZZ"}]}),
        json!({"nodes":[{"kind":"button","rect":[0,0,1,1],"id":"a","open":"file"}]}),
        json!({"nodes":[{"kind":"rect","rect":[0,0,1e100,1]}]}),
        json!({"nodes":[{"kind":"rect","rect":[0,0,1,1],"on_click":"something"}]}),
        json!({"nodes":vec![rect.clone();129]}),
        json!({"slots":{"unknown":{"rect":[0,0,1,1]}}}),
        json!({"state":{"key":"s".repeat(8192)}}),
        json!({"state":[1,2,3]}),
    ] {
        assert!(parse(v, &all).is_err());
    }
    let mut group = rect;
    for _ in 0..7 {
        group = json!({"kind":"group","rect":[0,0,1,1],"children":[group]});
    }
    assert!(parse(json!({"nodes":[group]}), &all).is_err());
}

#[test]
fn invalid_or_runaway_plugin_is_isolated_and_cannot_leave_a_hit_target() {
    let mut p = orbit();
    p.manifest.id = "broken".to_owned();
    p.script = r#"fn on_ui(ctx, settings) {
        if ctx.first { return #{nodes:[#{kind:"button",id:"a",rect:[0,0,2,2]}]}; }
        loop {}
    }"#
    .into();
    start(orbit());
    RUNTIME.with(|v| v.borrow_mut().push(Runtime::load(p).unwrap()));
    let home = Some(screen("home"));
    prepare(home, 0., None);
    assert_eq!(click("start"), Response::Consumed);
    prepare(home, 1., None);
    assert!(plugins::reports()["broken"].contains("on_ui"));
    assert_eq!(click("start"), Response::Open(Destination::Library));
    RUNTIME.with(|v| assert!(v.borrow()[1].ui.as_ref().unwrap().view.nodes.is_empty()));
}

#[test]
fn png_assets_are_bounded_and_owned_by_the_plugin() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use image::{ImageFormat, RgbaImage};
    let png = |width| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        RgbaImage::new(width, 1).write_to(&mut bytes, ImageFormat::Png).unwrap();
        STANDARD.encode(bytes.into_inner())
    };
    assert!(Images::decode(&json!({"uiImages":{"badge":png(1)}})).is_ok());
    assert!(Images::decode(&json!({"uiImages":{"badge":png(1025)}})).is_err());
    assert!(Images::decode(&json!({"uiImages":{"icon:play":png(1)}})).is_err());
    assert!(Images::decode(&json!({"uiImages":{"badge":"not a png"}})).is_err());
}

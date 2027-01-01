use super::*;
use crate::data::LocalChart;
use rhai::Dynamic;

#[path = "pulse_tests.rs"]
mod pulse;

fn prism() -> Installed {
    let manifest: Manifest = serde_json::from_str(include_str!("../../../../docs/plugins/examples/prism/manifest.json")).unwrap();
    Installed {
        settings: manifest.settings.clone(),
        manifest,
        script: include_str!("../../../../docs/plugins/examples/prism/main.rhai").into(),
        enabled: true,
    }
}

fn charts(n: usize) -> Vec<LocalChart> {
    (0..n)
        .map(|i| LocalChart {
            info: prpr::info::ChartInfo {
                name: format!("Track {i}"),
                composer: format!("Author {i}"),
                difficulty: i as f32,
                ..Default::default()
            }
            .into(),
            local_path: format!("custom/secret-{i}"),
            record: None,
            mods: Default::default(),
            played_unlock: false,
        })
        .collect()
}

fn tap(page: PageId, id: &str) -> Response {
    let position = center(id);
    let event = |phase| {
        touch(
            page,
            &Touch {
                phase,
                id: 46,
                position,
                time: 0.,
            },
        )
    };
    assert_eq!(event(TouchPhase::Started), Response::Consumed);
    event(TouchPhase::Ended)
}

fn show(page: &'static str, time: f64) {
    let mut s = screen(page);
    s.reduced_motion = true;
    let m = prepare(Some(s), time, None);
    inspect(|_| ());
    assert!(m.replace_page);
}

#[test]
fn display_clock_is_only_available_in_v7_menus() {
    let p = Permissions::new(&prism().manifest);
    let clock = json!({"nodes":[{"kind":"clock","rect":[0.,0.,0.16,0.08]}]});
    assert!(View::parse(clock.clone(), screen("home"), &p, &Value::Null).is_ok());
    assert!(View::parse(clock.clone(), screen("home"), &Permissions::default(), &Value::Null).is_err());
    assert!(View::parse(clock, screen("game"), &p, &Value::Null).is_err());
}

#[test]
fn atlas_regions_require_valid_stretched_menu_images() {
    let p = Permissions::new(&prism().manifest);
    let image = json!({"kind":"image","image":"icon:play","rect":[0.,0.,0.1,0.1],"fit":"stretch","region":[0.875,0.5,0.125,0.5]});
    let valid = |n: &Value, p: &Permissions| View::parse(json!({"nodes":[n]}), screen("home"), p, &Value::Null).is_ok();
    assert!(valid(&image, &p));
    assert!(!valid(&image, &Permissions::default()));
    for (field, v) in [
        ("kind", json!("rect")),
        ("image", json!("missing")),
        ("fit", json!("cover")),
        ("region", json!([-0.1, 0, 1, 1])),
        ("region", json!([0, 0, 0, 1])),
        ("region", json!([0, 0.8, 1, 0.3])),
    ] {
        let mut invalid = image.clone();
        invalid[field] = v;
        assert!(!valid(&invalid, &p));
    }
}

#[test]
fn manual_quickplay_is_installable_and_works_with_an_empty_and_populated_library() {
    let manual = include_str!("../../../../docs/plugins/ui-v7.md");
    let snippet = |start: &str| manual.split_once(start).unwrap().1.split_once("```").unwrap().0.trim();
    let manifest: Manifest = serde_json::from_str(snippet("```json")).unwrap();
    start(Installed {
        settings: manifest.settings.clone(),
        manifest,
        script: snippet("```rhai").into(),
        enabled: true,
    });
    library::invalidate();
    library::sync(&[]);
    show("home", 0.);
    assert_eq!(click("browse"), Response::Open(Destination::Library));
    show("library", 1.);
    inspect(|s| assert!(s.view.nodes.iter().all(|e| e.node.id != "play")));
    let rows = charts(1);
    library::sync(&rows);
    show("library", 2.);
    let Response::Navigate(nav) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(nav.target, Destination::Play);
    assert!(library::resolve(&nav.chart, &rows).is_some());
}

#[test]
#[ignore = "requires Node.js to generate the editor ZIPs"]
fn studio_exports_run_in_the_native_ui_host() {
    let tmp = tempfile::tempdir().unwrap();
    plugins::tests::write_studio_packages(tmp.path());
    let install = |name: &str| {
        let index = tmp.path().join(format!("{name}.json"));
        plugins::install_package(&tmp.path().join(format!("{name}.zip")), &index).unwrap();
        let mut p = plugins::read_index_at(&index).unwrap().remove(0);
        p.enabled = true;
        start(p);
    };
    let button = |dest| inspect(|s| s.view.nodes.iter().find(|e| e.node.open == Some(dest)).unwrap().node.id.clone());
    library::invalidate();
    library::sync(&[]);
    install("starfall");
    show("home", 0.);
    assert!(matches!(click(&button(Destination::NativeLibrary)), Response::Navigate(_)));
    show("library", 0.);
    let records = charts(7);
    library::sync(&records);
    show("library", 1.);
    assert_eq!(tap(PageId::Library, "next"), Response::Consumed);
    show("library", 2.);
    assert_eq!(tap(PageId::Library, "row1"), Response::Consumed);
    show("library", 3.);
    let Response::Navigate(nav) = tap(PageId::Library, &button(Destination::Play)) else {
        panic!()
    };
    assert_eq!(library::resolve(&nav.chart, &records).unwrap().info.name, "Track 6");
    show("home", 4.);
    let Response::Navigate(direct) = click(&button(Destination::Play)) else {
        panic!()
    };
    assert_eq!(direct.chart, nav.chart);
    search("studio.starfall", Destination::Search, Some("Author 3"));
    show("library", 5.);
    let Response::Navigate(detail) = tap(PageId::Library, &button(Destination::Detail)) else {
        panic!()
    };
    assert_eq!(library::resolve(&detail.chart, &records).unwrap().info.name, "Track 3");
    install("custom");
    let mut panel = screen("panel");
    panel.reduced_motion = true;
    let menu = prepare_route(Some(panel), 0., None, Some("studio.custom"), "page1", None);
    inspect(|s| assert!(s.view.nodes.iter().any(|e| e.node.image == "img1")));
    assert!(menu.active);
}

#[test]
fn theme_browses_searches_selects_and_returns_to_the_correct_chart() {
    let records = charts(7);
    library::invalidate();
    library::sync(&[]);
    start(prism());
    show("home", 0.);
    assert!(matches!(
        click("native"),
        Response::Navigate(Navigation {
            target: Destination::NativeLibrary,
            ..
        })
    ));
    library::invalidate();
    library::sync(&records);
    show("home", 0.);
    assert_eq!(click("library"), Response::Open(Destination::Library));
    let Response::Navigate(action) = click("tools") else { panic!() };
    assert_eq!(action.owner, "example.prism");
    assert_eq!(action.route, "shortcuts");
    let mut panel = screen("panel");
    panel.reduced_motion = true;
    assert!(prepare_route(Some(panel), 0., None, Some(&action.owner), &action.route, None).active);
    inspect(|s| assert!(s.view.nodes.iter().any(|e| e.node.id == "home")));
    show("library", 1.);
    assert_eq!(tap(PageId::Library, "row1"), Response::Consumed);
    show("library", 1.);
    let Response::Navigate(action) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(action.target, Destination::Play);
    assert_eq!(library::resolve(&action.chart, &records).unwrap().info.name, "Track 1");
    assert!(!action.chart.contains("secret"));
    assert!(library::resolve(&action.chart, &records[2..]).is_none());
    assert_eq!(tap(PageId::Library, "next"), Response::Consumed);
    show("library", 1.);
    inspect(|s| assert_eq!(s.state["start"], 5));
    assert_eq!(tap(PageId::Library, "row1"), Response::Consumed);
    show("library", 1.);
    let Response::Navigate(action) = tap(PageId::Library, "detail") else {
        panic!()
    };
    assert_eq!(library::resolve(&action.chart, &records).unwrap().info.name, "Track 6");
    assert_eq!(tap(PageId::Library, "order"), Response::Consumed);
    show("library", 1.);
    inspect(|s| assert_eq!(s.state["order"], 1));
    search("example.prism", Destination::Search, Some("aUTHor 2"));
    show("library", 1.);
    let Response::Navigate(action) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(library::resolve(&action.chart, &records).unwrap().info.name, "Track 2");
    show("home", 2.);
    let Response::Navigate(quick) = click("play") else { panic!() };
    assert_eq!(quick.chart, action.chart);
}

#[test]
fn permissions_unknown_controls_and_non_clicks_cannot_launch() {
    for capability in ["library.read", "ui.override", "ui.animation", "navigation"] {
        let mut p = prism();
        p.manifest.api = 6;
        p.manifest.permissions = vec!["ui.render".into(), "ui.interact".into(), capability.into()];
        assert!(Runtime::load(p).is_err());
    }
    let home = screen("home");
    let mut p = Permissions {
        interact: true,
        ..Default::default()
    };
    let invalid = |v, p: &Permissions| View::parse(v, home, p, &Value::Null).is_err();
    assert!(invalid(json!({"replace_page":true}), &p));
    assert!(invalid(json!({"hide":["play"]}), &p));
    assert!(invalid(json!({"nodes":[{"kind":"button","rect":[0.,0.,1.,1.],"id":"a","open":"back"}]}), &p));
    assert!(invalid(json!({"nodes":[{"kind":"rect","rect":[0.,0.,1.,1.],"animate":{"duration":1,"key":"x"}}]}), &p));
    p = Permissions::new(&prism().manifest);
    assert!(invalid(json!({"hide":["recovery"]}), &p));
    assert!(invalid(json!({"open":"play"}), &p));
    assert!(invalid(json!({"nodes":[{"kind":"button","rect":[0.,0.,1.,1.],"id":"a","open":"play","chart":"custom/secret-1"}]}), &p));
    assert!(invalid(json!({"nodes":[{"kind":"button","rect":[0.,0.,1.,1.],"id":"a","open":"page"}]}), &p));
    assert!(invalid(json!({"nodes":[{"kind":"rect","rect":[0.,0.,1.,1.],"animate":{"duration":0,"key":"x"}}]}), &p));
    assert!(View::parse(json!({"replace_page":true}), screen("song"), &p, &Value::Null).is_err());
    let records = charts(2);
    library::invalidate();
    library::sync(&records);
    start(prism());
    show("library", 0.);
    let pos = center("play");
    let event = |phase| {
        touch(
            PageId::Library,
            &Touch {
                id: 9,
                phase,
                position: pos,
                time: 0.,
            },
        )
    };
    assert_eq!(event(TouchPhase::Started), Response::Consumed);
    assert_eq!(tap(PageId::Library, "row1"), Response::Consumed);
    show("library", 1.);
    assert_eq!(event(TouchPhase::Ended), Response::Consumed);
    assert_eq!(event(TouchPhase::Ended), Response::Consumed);
    assert_eq!(event(TouchPhase::Started), Response::Consumed);
    assert_eq!(event(TouchPhase::Cancelled), Response::Consumed);
}

#[test]
fn catalogue_is_paged_scoped_and_contains_no_paths() {
    let records = charts(60);
    library::invalidate();
    library::sync(&records);
    let runtime = Runtime::load(prism()).unwrap();
    let eval = |src: &str| runtime.engine.eval::<Dynamic>(src);
    let query = r#"library_query(0,4,"","-difficulty")"#;
    assert!(eval(query).is_err());
    library::scoped(|| {
        let q: Value = rhai::serde::from_dynamic(&eval(query).unwrap()).unwrap();
        assert_eq!(q["total"], 60);
        assert_eq!(q["items"][0]["name"], "Track 59");
        assert_eq!(q["items"].as_array().unwrap().len(), 4);
        assert!(!q.to_string().contains("secret"));
        assert!(eval(r#"library_query(0,49,"","name")"#).is_err());
        for _ in 0..3 {
            assert!(eval(query).is_ok());
        }
        assert!(eval(query).is_err());
    });
    assert!(eval(query).is_err());
    let legacy = Runtime::load(orbit()).unwrap();
    assert!(library::scoped(|| legacy.engine.eval::<Dynamic>(query)).is_err());
}

#[test]
fn tween_updates_clipped_hit_regions_between_callbacks_and_respects_motion_preferences() {
    let mut p = prism();
    p.script = r#"fn on_ui(ctx,settings) {
        #{refresh_hz:0,hide:["play","user"],nodes:[
          #{kind:"group",clip:true,rect:[0.2,0.4,0.4,0.3], animate:#{key:"fly",duration:1.0,from:[1,0,1,0],easing:"linear"},
            children:[#{kind:"button",rect:[0,0,0.6,0.3],id:"start"}]}
        ]}
    }"#
    .into();
    start(p);
    prepare(Some(screen("home")), 0., None);
    assert!(hidden("home", "play") && hidden("home", "user") && !hidden("home", "music"));
    assert_eq!(send(TouchPhase::Started, center("start")), Response::Pass);
    prepare(Some(screen("home")), 0.5, None);
    assert_eq!(click("start"), Response::Consumed);
    inspect(|s| {
        assert_eq!(s.last_tick, 0.);
        let e = &s.view.nodes[0];
        assert!((e.rect.x + 0.3).abs() < 0.0001 && (e.node.alpha - 0.5).abs() < 0.0001);
        assert!(!e.hit(e.rect.center() + vec2(0.15, 0.)));
    });
    prepare(Some(screen("home")), 0.75, None);
    inspect(|s| assert!((s.view.nodes[0].rect.x + 0.55).abs() < 0.0001));
    let mut reduced = screen("home");
    reduced.reduced_motion = true;
    prepare(Some(reduced), 0.8, None);
    inspect(|s| assert!((s.view.nodes[0].rect.x + 0.8).abs() < 0.0001));
    reset();
    assert!(!hidden("home", "play"));
}

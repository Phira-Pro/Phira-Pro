use super::*;

fn plugin() -> Installed {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/plugins/examples/pulse");
    let read = |name| std::fs::read_to_string(folder.join(name)).unwrap();
    let mut manifest: Manifest = serde_json::from_str(&read("manifest.json")).unwrap();
    manifest.assets["uiImages"] = serde_json::from_str(&read("images.json")).unwrap();
    Installed {
        settings: manifest.settings.clone(),
        manifest,
        script: read("main.rhai"),
        enabled: true,
    }
}

fn phone() {
    let mut s = screen("library");
    s.width = 800;
    s.height = 360;
    s.reduced_motion = true;
    prepare(Some(s), 1., None);
    inspect(|s| {
        assert!(s.view.replace_page);
        assert_eq!(s.state["rows"], 4);
    });
}

#[test]
fn library_filters_apply_before_paging_and_share_the_query_budget() {
    let mut records = charts(20);
    records[8].record = Some(prpr::scene::SimpleRecord {
        full_combo: true,
        ..Default::default()
    });
    library::invalidate();
    library::sync(&records);
    let runtime = Runtime::load(plugin()).unwrap();
    let eval = |src: &str| runtime.engine.eval::<Dynamic>(src);
    let filter = r#"library_query(1, 2, "", "-difficulty", #{min_difficulty:6.0, max_difficulty:10.0, record:"unplayed"})"#;
    assert!(eval(filter).is_err());
    assert!(eval(r#"library_scores("unknown")"#).is_err());
    library::scoped(|| {
        let q: Value = rhai::serde::from_dynamic(&eval(filter).unwrap()).unwrap();
        assert_eq!(q["total"], 4);
        assert_eq!(q["items"][0]["name"], "Track 9");
        assert_eq!(q["items"][1]["name"], "Track 7");
        let q: Value = rhai::serde::from_dynamic(&eval(r#"library_query(0, 1, "author", "name", #{record:"full_combo"})"#).unwrap()).unwrap();
        assert_eq!(q["total"], 1);
        assert_eq!(q["items"][0]["name"], "Track 8");
        assert!(eval(r#"library_query(0, 1, "", "name", #{record:"invalid"})"#).is_err());
        assert!(eval(r#"library_query(0, 1, "", "name", #{min_difficulty:5.0, max_difficulty:2.0})"#).is_err());
        assert!(eval(r#"library_scores("unknown")"#).unwrap().into_array().unwrap().is_empty());
        assert!(eval(filter).is_ok());
        assert!(eval(filter).is_err());
    });
}

#[test]
fn pulse_mobile_swipe_does_not_select_or_launch_and_wheel_is_scoped() {
    let records = charts(12);
    library::invalidate();
    library::sync(&records);
    start(plugin());
    show("home", 0.);
    let hub = center("hub");
    inspect(|s| {
        let e = s.view.nodes.iter().find(|e| e.node.id == "hub").unwrap();
        assert!(e.hit(hub));
        assert!(!e.hit(hub + vec2(e.rect.w * 0.45, e.rect.h * 0.45)));
    });
    inspect(|s| assert!(s.view.nodes.iter().all(|e| e.node.id != "library")));
    assert_eq!(click("hub"), Response::Consumed);
    show("home", 0.);
    assert_eq!(click("library"), Response::Open(Destination::Library));
    phone();
    let gesture = |phase, position| {
        assert_eq!(
            touch(
                PageId::Library,
                &Touch {
                    phase,
                    position,
                    id: 17,
                    time: 0.
                }
            ),
            Response::Consumed
        );
    };
    let row = center("row1");
    let initial = inspect(|s| {
        assert!(!s.view.nodes.iter().any(|e| matches!(e.node.id.as_str(), "prev" | "next")));
        s.state["pick"].clone()
    });
    gesture(TouchPhase::Started, row);
    gesture(TouchPhase::Moved, row - vec2(0., 0.035));
    phone();
    assert!((center("row1").y - row.y + 0.035).abs() < 0.0001);
    assert!(center("row1").x > row.x, "the hit area must follow the curved row");
    // Keep tracking the same finger after the original row has been recycled.
    for (distance, first) in [(0.13, 1), (0.32, 2), (0.49, 4)] {
        gesture(TouchPhase::Moved, row - vec2(0., distance));
        phone();
        inspect(|s| {
            assert_eq!(s.state["start"], first);
            assert_eq!(s.state["pick"], initial);
            assert!(s.selected.is_empty());
        });
    }
    gesture(TouchPhase::Cancelled, row - vec2(0., 0.49));
    phone();
    inspect(|s| assert_eq!(s.state["start"], 4));
    assert_eq!(tap(PageId::Library, "locate"), Response::Consumed);
    phone();
    gesture(TouchPhase::Started, row);
    gesture(TouchPhase::Moved, row - vec2(0., 0.13));
    phone();
    gesture(TouchPhase::Ended, row);
    phone();
    inspect(|s| {
        assert_eq!(s.state["start"], 0);
        assert!(s.selected.is_empty());
    });
    gesture(TouchPhase::Started, row);
    gesture(TouchPhase::Ended, row - vec2(0., 0.46));
    phone();
    inspect(|s| assert_eq!(s.state["start"], 4));
    menu_pointer(Some(center("play")), || panic!("non-scrolling button consumed the wheel"));
    menu_pointer(Some(center("row2")), || -1.);
    phone();
    inspect(|s| assert_eq!(s.state["start"], 5));
    menu_pointer(Some(center("row2")), || 1.);
    phone();
    assert_eq!(tap(PageId::Library, "row2"), Response::Consumed);
    phone();
    let Response::Navigate(play) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(play.target, Destination::Play);
    assert_eq!(library::resolve(&play.chart, &records).unwrap().info.name, "Track 6");
    show("home", 2.);
    let Response::Navigate(quick) = click("quick") else { panic!() };
    assert_eq!(quick.chart, play.chart);
}

#[test]
fn pulse_drawer_and_grid_share_the_selection_without_clicking_through() {
    let records = charts(22);
    library::invalidate();
    library::sync(&records);
    start(plugin());
    let draw = || show("home", 0.);
    draw();
    for id in ["hub", "settings", "cat1", "motion", "artwork"] {
        assert_eq!(click(id), Response::Consumed);
        draw();
    }
    inspect(|s| {
        assert_eq!(s.state["artwork"], false);
        assert!(s.view.nodes.iter().all(|e| e.node.id != "quick"));
    });
    for id in ["close_drawer", "browse", "next"] {
        assert_eq!(click(id), Response::Consumed);
        draw();
    }
    let offset = inspect(|s| s.state["start"].as_u64().unwrap());
    assert!(offset > 0);
    assert_eq!(click("card2"), Response::Consumed);
    draw();
    let picked = inspect(|s| s.state["pick"].as_str().unwrap().to_owned());
    assert_eq!(library::resolve(&picked, &records).unwrap().info.name, format!("Track {}", offset + 2));
    assert_eq!(click("library"), Response::Open(Destination::Library));
    phone();
    let Response::Navigate(nav) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(nav.chart, picked);
    draw();
    assert_eq!(click("fold"), Response::Consumed);
    draw();
    inspect(|s| assert_eq!(s.view.nodes.iter().filter(|e| e.node.kind.interactive()).count(), 1));
}

#[test]
#[cfg(not(flash))]
fn pulse_mods_are_scoped_to_the_selected_chart_and_obey_native_conflicts() {
    use prpr::config::Mods;
    let mut records = charts(10);
    records[0].mods = Mods::FLIP_X;
    library::invalidate();
    library::sync(&records);
    start(plugin());
    phone();
    let press = |id| {
        assert_eq!(tap(PageId::Library, id), Response::Consumed);
        phone();
    };
    press("mods");
    let Response::Navigate(query) = tap(PageId::Library, "find_mod") else {
        panic!()
    };
    assert_eq!(query.target, Destination::ModSearch);
    search(&query.owner, query.target, Some("mx"));
    phone();
    inspect(|s| {
        assert!(s.search.is_empty());
        assert!(s.view.nodes.iter().any(|e| e.node.id == "mod_flip_x"));
        assert!(!s.view.nodes.iter().any(|e| e.node.id == "mod_no_fail"));
    });
    search(&query.owner, query.target, Some(""));
    phone();
    for id in [
        "mod_instant_death_fc",
        "mod_no_fail",
        "mod_fade_in",
        "mod_fade_out",
        "mod_note_behavior",
        "save_preset",
        "clear_mods",
    ] {
        press(id);
    }
    let launch = |id| {
        let Response::Navigate(n) = tap(PageId::Library, id) else { panic!() };
        assert_eq!(n.target, Destination::Play);
        n.mods
    };
    assert_eq!(launch("mod_play"), Some(Mods::empty()));
    press("use_preset");
    let expected = Some(Mods::NO_FAIL | Mods::FLIP_X | Mods::FADE_OUT | Mods::NOTE_TAP);
    assert_eq!(launch("mod_play"), expected);
    press("close_mods");
    assert_eq!(launch("play"), expected);
    show("home", 3.);
    let Response::Navigate(quick) = click("quick") else { panic!() };
    assert_eq!(quick.mods, expected);
    phone();
    press("row1");
    assert_eq!(launch("play"), None);
    assert_eq!(records[0].mods, Mods::FLIP_X);
}

#[test]
fn pulse_long_chart_credits_fit_grid_and_library_on_wide_screens() {
    let mut records = charts(30);
    for chart in &mut records {
        chart.info.name = "长曲名".repeat(48);
        chart.info.composer = "曲师".repeat(64);
        chart.info.charter = "谱师".repeat(64);
        chart.info.level = "超长难度".repeat(32);
    }
    library::invalidate();
    library::sync(&records);
    start(plugin());
    show("home", 0.);
    for id in ["hub", "browse"] {
        assert_eq!(click(id), Response::Consumed);
        show("home", 0.);
    }
    for page in ["home", "library"] {
        for (width, height) in [(1280, 720), (800, 360), (1080, 440), (960, 720)] {
            let sc = Screen {
                page,
                width,
                height,
                reduced_motion: false,
            };
            prepare(Some(sc), 1., None);
            assert!(prepare(Some(sc), 2., None).replace_page);
            inspect(|s| {
                let cards = s
                    .view
                    .nodes
                    .iter()
                    .filter(|e| e.node.id.starts_with(if page == "home" { "card" } else { "row" }));
                for e in cards {
                    assert!(e.rect.h * width as f32 * 0.5 >= 39., "{} on {width}x{height}", e.node.id);
                }
            });
        }
    }
}

#[test]
fn pulse_empty_search_records_random_and_animated_phone_layouts() {
    library::invalidate();
    library::sync(&[]);
    start(plugin());
    show("home", 0.);
    phone();
    assert!(matches!(
        tap(PageId::Library, "empty"),
        Response::Navigate(Navigation {
            target: Destination::NativeLibrary,
            ..
        })
    ));
    let mut records = charts(8);
    records[0].record = Some(prpr::scene::SimpleRecord {
        score: 987654,
        accuracy: 0.9876,
        full_combo: true,
        ..Default::default()
    });
    library::sync(&records);
    phone();
    inspect(|s| assert!(s.view.nodes.iter().any(|e| e.node.text == "987,654")));
    let before = inspect(|s| s.state["pick"].clone());
    assert_eq!(tap(PageId::Library, "shuffle"), Response::Consumed);
    phone();
    inspect(|s| assert_ne!(s.state["pick"], before));
    assert_eq!(tap(PageId::Library, "order"), Response::Consumed);
    phone();
    inspect(|s| assert_eq!(s.state["order"], 1));
    search("phira.theme.pulse", Destination::Search, Some("No tracks"));
    phone();
    assert!(matches!(
        tap(PageId::Library, "empty"),
        Response::Navigate(Navigation {
            target: Destination::Search,
            ..
        })
    ));
    search("phira.theme.pulse", Destination::Search, Some(""));
    for page in ["home", "library"] {
        for (width, height) in [(1280, 720), (800, 360), (960, 720), (960, 400), (1080, 480)] {
            let sc = Screen {
                page,
                width,
                height,
                reduced_motion: false,
            };
            for t in [2., 3.] {
                assert!(prepare(Some(sc), t, None).active);
                inspect(|s| {
                    if t == 3. {
                        let bounds = sc.bounds();
                        for e in s.view.nodes.iter().filter(|e| e.node.kind.interactive()) {
                            if let Some(visible) = e.rect.intersect(e.clip) {
                                assert!(bounds.contains(visible.center()), "{}", e.node.id);
                            } else {
                                assert!(!e.hit(e.rect.center()));
                            }
                            assert!(e.rect.h * width as f32 * 0.5 >= 39., "{}", e.node.id);
                        }
                        if page == "library" {
                            let play = s.view.nodes.iter().find(|e| e.node.id == "play").unwrap().rect;
                            for row in s.view.nodes.iter().filter(|e| e.node.id.starts_with("row")) {
                                assert!(row.rect.bottom().min(row.clip.bottom()) <= play.y, "play overlaps {} on {width}x{height}", row.node.id);
                                assert!(!row.hit(play.center()));
                            }
                        }
                    }
                });
            }
        }
    }
}

#[test]
fn pulse_localizes_mobile_menus_and_opts_into_the_music_clock() {
    let mut runtime = Runtime::load(plugin()).unwrap();
    assert_eq!(runtime.plugin.manifest.assets["ui"]["nativeBackground"], "dusk");
    library::invalidate();
    library::sync(&charts(8));
    for (page, mode, zh, en) in [
        ("home", "", "快速游玩", "Quick play"),
        ("home", "settings", "游戏设置", "Game settings"),
        ("home", "browse", "下载 / 导入", "Get charts"),
        ("library", "", "定位当前", "Locate"),
    ] {
        for (locale, preference, expected, absent) in [
            ("en-US", "auto", en, zh),
            ("zh-CN", "auto", zh, en),
            ("fr-FR", "auto", en, zh),
            ("zh-CN", "en", en, zh),
            ("en-US", "zh", zh, en),
        ] {
            std::sync::Arc::make_mut(&mut runtime.plugin).settings["language"] = json!(preference);
            let ctx = json!({"locale":locale,"page":page,"time":0.1,"reduced_motion":false,"events":[],
                "features":{"button_scroll":true,"hit_circle":true,"hover":true,"music_beat":true,"scroll_list":true},
                "state":{"folded":false,"mode":mode,"category":0,"list":false,"focus":0,"start":0,"order":0,"rows":4,"pick":""},
                "height":0.9,"selected":"","search":"","library":{"count":8}});
            let value = library::scoped(|| invoke(&mut runtime, "on_ui", &ctx, "ui.render")).unwrap();
            let encoded = value.to_string();
            assert!(encoded.contains(expected) && !encoded.contains(absent), "{page}/{mode} in {locale}: expected {expected}");
            if page == "home" && mode.is_empty() {
                assert_eq!(encoded.matches("\"beat\":true").count(), 2);
            }
        }
    }
}

#[test]
fn pulse_omits_unrecognized_fields_on_early_v7() {
    let mut runtime = Runtime::load(plugin()).unwrap();
    let charts = charts(8);
    library::invalidate();
    library::sync(&charts);
    for page in ["home", "library"] {
        let ctx = json!({"page":page,"time":0.1,"reduced_motion":false,"events":[],"state":{"folded":false,"start":0,"order":0,"rows":5,"pick":""},"height":1.125,"selected":"","search":"","library":{"count":8}});
        let v = library::scoped(|| invoke(&mut runtime, "on_ui", &ctx, "ui.render")).unwrap();
        let encoded = v.to_string();
        assert!(!encoded.contains("\"region\"") && !encoded.contains("\"kind\":\"clock\"") && !encoded.contains("\"curve\""));
        assert!(!encoded.contains("\"hit_circle\"") && !encoded.contains("\"scroll\"") && !encoded.contains("\"hover\""));
        assert!(encoded.matches("\"kind\":").count() <= 128, "legacy v7 {page} must fit 128 nodes");
        let (view, _) =
            View::parse(v, screen(page), &Permissions::new(&runtime.plugin.manifest), &runtime.plugin.manifest.assets["uiImages"]).unwrap();
        assert!(view.replace_page && view.nodes.iter().any(|e| e.node.open == Some(Destination::Play)));
    }
}

#[test]
fn pulse_filters_reset_and_random_use_the_same_results() {
    let mut records = charts(20);
    for i in [8, 12, 18] {
        records[i].record = Some(prpr::scene::SimpleRecord {
            score: 980_000,
            ..Default::default()
        });
    }
    library::invalidate();
    library::sync(&records);
    start(plugin());
    phone();
    let slide = |value: f32| {
        let rect = inspect(|s| s.view.nodes.iter().find(|e| e.node.id == "difficulty").unwrap().rect);
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            let t = Touch {
                phase,
                id: 45,
                time: 0.,
                position: vec2(rect.x + rect.w * value, rect.center().y),
            };
            assert_eq!(touch(PageId::Library, &t), Response::Consumed);
        }
        phone();
    };
    slide(0.55);
    assert_eq!(tap(PageId::Library, "status"), Response::Consumed);
    phone();
    inspect(|s| assert_eq!(s.state["min_level"], 10));
    assert_eq!(tap(PageId::Library, "shuffle"), Response::Consumed);
    phone();
    let Response::Navigate(play) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(library::resolve(&play.chart, &records).unwrap().info.name, "Track 18");
    for _ in 0..2 {
        assert_eq!(tap(PageId::Library, "status"), Response::Consumed);
        phone();
    }
    inspect(|s| assert!(!s.view.nodes.iter().any(|e| e.node.id == "play")));
    assert_eq!(tap(PageId::Library, "clear"), Response::Consumed);
    phone();
    assert_eq!(tap(PageId::Library, "meta"), Response::Consumed);
    phone();
    inspect(|s| {
        assert_eq!(s.state["min_level"], 0);
        assert_eq!(s.state["status"], 0);
        assert_eq!(s.state["tab"], 1);
    });
}

#[test]
fn pulse_early_v7_supports_swipes_and_taps_with_standard_drag_events() {
    let records = charts(9);
    library::invalidate();
    library::sync(&records);
    start(plugin());
    RUNTIME.with(|r| r.borrow_mut()[0].ui.as_mut().unwrap().permissions.button_effects = false);
    phone();
    let row = || {
        inspect(|s| {
            let e = s
                .view
                .nodes
                .iter()
                .filter(|e| e.node.kind == view::Kind::Drag && e.node.id != "list_space")
                .nth(1)
                .unwrap();
            (e.rect.center(), e.node.id.clone())
        })
    };
    let (position, _) = row();
    let send = |phase, dy| {
        let t = Touch {
            phase,
            id: 4,
            position: position + vec2(0., dy),
            time: 0.,
        };
        assert_eq!(touch(PageId::Library, &t), Response::Consumed);
    };
    send(TouchPhase::Started, 0.);
    send(TouchPhase::Moved, -0.08);
    phone();
    send(TouchPhase::Cancelled, -0.08);
    phone();
    inspect(|s| assert_eq!(s.state["start"], 0));
    send(TouchPhase::Started, 0.);
    send(TouchPhase::Moved, -0.08);
    phone();
    send(TouchPhase::Ended, -0.13);
    phone();
    inspect(|s| assert_eq!(s.state["start"], 4));
    let (_, key) = row();
    assert_eq!(tap(PageId::Library, &key), Response::Consumed);
    phone();
    let Response::Navigate(play) = tap(PageId::Library, "play") else {
        panic!()
    };
    assert_eq!(library::resolve(&play.chart, &records).unwrap().info.name, "Track 5");
    show("home", 2.);
    let Response::Navigate(quick) = click("quick") else { panic!() };
    assert_eq!(quick.chart, play.chart);
}

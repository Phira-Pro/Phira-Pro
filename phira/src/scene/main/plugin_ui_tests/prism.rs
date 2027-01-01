use super::*;
use std::io::Write;

#[path = "../../../../../tools/pro-preview/src/fixtures.rs"]
mod fixtures;

fn local_charts(use_theme_cover: bool) {
    let mut samples = use_theme_cover.then(|| fixtures::sample_covers(&std::fs::read("tools/pro-preview/covers.png").unwrap()));
    for (i, (name, artist, level, asset)) in [
        ("Blue Horizon", "Northwind", 13, "background.jpg"),
        ("Afterglow", "Stella", 15, "abstract.jpg"),
        ("星图", "北纬四十度", 9, "background.jpg"),
        ("Luminous", "Halcyon", 12, "abstract.jpg"),
        ("Sunset Drive", "Night Shift", 14, "background.jpg"),
        ("Solstice", "Ray", 11, "abstract.jpg"),
    ]
    .into_iter()
    .enumerate()
    {
        let local_path = format!("custom/test-{i}");
        let dir = Path::new(&dir::charts().unwrap()).join(&local_path);
        std::fs::create_dir_all(&dir).unwrap();
        let cover = if use_theme_cover { "cover.png" } else { "cover.jpg" };
        let info = ChartInfo {
            name: name.into(),
            composer: artist.into(),
            charter: "Test".into(),
            level: format!("IN {level}"),
            difficulty: level as f32,
            music: "song.ogg".into(),
            illustration: cover.into(),
            ..Default::default()
        };
        std::fs::write(dir.join("info.yml"), serde_yaml::to_string(&info).unwrap()).unwrap();
        std::fs::write(
            dir.join("chart.json"),
            br#"{"formatVersion":3,"offset":0,"judgeLineList":[{
            "bpm":120,"speedEvents":[{"startTime":0,"endTime":100000,"value":1}],
            "judgeLineDisappearEvents":[{"startTime":0,"endTime":100000,"start":1,"end":1}],
            "judgeLineRotateEvents":[{"startTime":0,"endTime":100000,"start":0,"end":0}],
            "judgeLineMoveEvents":[{"startTime":0,"endTime":100000,"start":0.5,"end":0.5,"start2":0.5,"end2":0.5}],
            "notesAbove":[{"type":1,"time":64,"holdTime":0,"positionX":0,"speed":1,"floorPosition":1}],
            "notesBelow":[{"type":1,"time":128,"holdTime":0,"positionX":2,"speed":1,"floorPosition":2}]
        }]}"#,
        )
        .unwrap();
        std::fs::copy("assets/ending.ogg", dir.join("song.ogg")).unwrap();
        if let Some(covers) = &mut samples {
            covers.next().unwrap().save(dir.join(cover)).unwrap();
        } else {
            std::fs::copy(Path::new("assets").join(asset), dir.join(cover)).unwrap();
        }
        get_data_mut().charts.push(LocalChart {
            local_path,
            info: info.into(),
            record: None,
            mods: Default::default(),
            played_unlock: false,
        });
    }
}

fn install_observer(path: &Path) {
    // A separate v1 plugin verifies which chart GameScene actually parsed.
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    for (file, body) in [
        ("manifest.json", r#"{"id":"test.observe","name":"Test","api":1,"version":"1","permissions":["chart.read"]}"#),
        ("main.rhai", "fn on_chart(ctx,settings) { #{name:ctx.name,notes:ctx.note_count} }"),
    ] {
        z.start_file(file, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(body.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    plugins::import(path).unwrap();
    plugins::change("test.observe", Some(true), None, false).unwrap();
}

struct Theme {
    name: &'static str,
    id: &'static str,
    shortcuts: bool,
    library: Vec2,
    native_library: Vec2,
    library_play: Vec2,
    home_play: Vec2,
}

#[test]
#[ignore = "requires desktop OpenGL/audio; run separately with --ignored --test-threads=1"]
fn prism_home_library_direct_game() {
    exercise(Theme {
        name: "prism",
        id: "example.prism",
        shortcuts: true,
        library: vec2(-0.57, 0.22),
        native_library: vec2(0.74, -0.325),
        library_play: vec2(-0.43, 0.285),
        home_play: vec2(-0.16, 0.23),
    });
}

#[test]
#[ignore = "requires Node.js and desktop OpenGL/audio; run separately with --ignored --test-threads=1"]
fn studio_home_library_direct_game() {
    exercise(Theme {
        name: "starfall",
        id: "studio.starfall",
        shortcuts: false,
        library: vec2(-0.28, 0.34),
        native_library: vec2(0.74, -0.44),
        library_play: vec2(-0.44, 0.37),
        home_play: vec2(-0.68, 0.34),
    });
}

#[test]
#[ignore = "requires desktop OpenGL/audio; run separately with --ignored --test-threads=1"]
fn pulse_home_library_direct_game() {
    exercise(Theme {
        name: "pulse",
        id: "phira.theme.pulse",
        shortcuts: false,
        library: vec2(-0.075, 0.024),
        native_library: vec2(0.7, -0.49),
        library_play: vec2(0.86, 0.48),
        home_play: vec2(0.13, 0.024),
    });
}

// RectButton captures the pointer on press but only reports a click on release.
fn native_tap(scene: &mut MainScene, tm: &mut TimeManager, position: Vec2) {
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        let touch = Touch {
            id: 31,
            phase,
            position,
            time: tm.now(),
        };
        let handled = scene.touch(tm, &touch).unwrap();
        assert!(phase == TouchPhase::Started || handled, "unhandled native tap {position:?}");
    }
}

fn exercise(theme: Theme) {
    let checked_pages = Rc::new(Cell::new(0));
    let count = checked_pages.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).unwrap();
    macroquad::Window::from_config(
        Conf {
            headless: true,
            window_title: format!("{} integration", theme.name),
            window_width: 1280,
            window_height: 960,
            ..Default::default()
        },
        async move {
            set_pc_assets_folder("assets");
            next_frame().await;
            std::fs::create_dir_all("target/plugin-ui-qa").unwrap();
            std::fs::create_dir_all("target/judgement-panel-qa").unwrap();
            let isolated = crate::hud::IsolatedTestLayout::new();
            let mut data = crate::data::Data::default();
            data.config.offline_mode = true;
            data.config.sample_count = 1;
            data.config.volume_music = 0.;
            data.config.volume_sfx = 0.;
            data.config.shader_pre_render = false;
            if theme.name == "pulse" {
                let locale = std::env::var("PHIRA_UI_TEST_LANG").unwrap_or_else(|_| "en-US".to_owned());
                prpr_l10n::set_prefered_locale(Some(locale.parse().unwrap()));
                data.language = Some(locale);
            }
            data.prefer_reduced_motion = true;
            crate::set_data(data);
            local_charts(theme.name == "pulse");
            if theme.name == "pulse" {
                // Exercise the local chart ranking in this isolated directory only.
                crate::history::reload();
                for (i, score) in [985_073, 954_218, 997_420, 927_183, 953_003].into_iter().enumerate() {
                    crate::history::push(crate::history::Record {
                        key: crate::replay::key_for(None, Some(&crate::get_data().charts[0].local_path)),
                        score,
                        accuracy: score as f64 / 1_000_000.,
                        num_of_notes: 720,
                        max_combo: [522, 397, 720, 308, 451][i],
                        rated: true,
                        ..Default::default()
                    })
                    .unwrap();
                }
                crate::get_data_mut().charts[0].record = Some(prpr::scene::SimpleRecord {
                    score: 997_420,
                    accuracy: 0.99742,
                    full_combo: true,
                    ..Default::default()
                });
            }
            prpr::core::init_assets();
            prpr::ui::set_multilingual_fallback(FontArc::try_from_vec(std::fs::read("assets/font.ttf").unwrap()).unwrap());
            let font = FontArc::try_from_vec(std::fs::read("assets/harmonyos.ttf").unwrap()).unwrap();
            prpr::core::PGR_FONT.with(|p| {
                *p.borrow_mut() = Some(TextPainter::new(FontArc::try_from_vec(std::fs::read("assets/phigros.ttf").unwrap()).unwrap(), None))
            });
            let mut painter = TextPainter::new(font.clone(), None);
            plugins::init();
            install_observer(&isolated.saved_path().with_file_name("observe.zip"));
            let zip = isolated.saved_path().with_file_name(format!("{}.zip", theme.name));
            if theme.name == "starfall" {
                plugins::tests::write_studio_packages(zip.parent().unwrap());
            } else if theme.name == "pulse" {
                if let Some(package) = std::env::var_os("PHIRA_UI_TEST_PACKAGE") {
                    std::fs::copy(package, &zip).unwrap();
                } else {
                    plugins::tests::write_example_package(&zip, theme.name, &["manifest.json", "main.rhai", "images.json"]);
                }
            } else {
                plugins::tests::write_example_package(&zip, theme.name, &["manifest.json", "main.rhai"]);
            }
            plugins::import(&zip).unwrap();
            plugins::change(theme.id, Some(true), None, false).unwrap();
            MainScene::init().await.unwrap();
            let mut scene = MainScene::new_inner(font).await.unwrap();
            scene.pages.push(Box::new(HomePage::new(scene.icons.clone()).await.unwrap()));
            let mut tm = TimeManager::default();
            scene.enter(&mut tm, None).unwrap();
            for page in ["home", "library"] {
                let since = Instant::now();
                let expected = if page == "home" && theme.name == "pulse" {
                    // PRO has a bundled wallpaper. Chart textures start loading in the browser and song selector.
                    0
                } else if page == "home" {
                    1
                } else if theme.name == "pulse" {
                    6
                } else {
                    5
                };
                loop {
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    assert!(crate::hud::frame_slots().is_empty(), "{:?}", plugins::reports());
                    let loaded = plugin_ui::library::loaded_covers();
                    if loaded == expected {
                        count.set(count.get() + 1);
                        break;
                    }
                    if since.elapsed() > Duration::from_secs(5) {
                        eprintln!("loaded {loaded}/{expected} covers on {page}");
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                    next_frame().await;
                }
                if page == "home" && theme.name == "pulse" {
                    let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
                    scene.render(&mut tm, &mut ui).unwrap();
                    snapshot(&ui, "pulse-intro");
                    drop(ui);
                    tap(&mut scene, &mut tm, vec2(0., 0.));
                    scene.update(&mut tm).unwrap();
                    // Consume the menu tap at the same resolution, before a resize clears pending input.
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                }
                for (w, h, aspect) in [(960, 720, "4x3"), (1280, 548, "21x9"), (800, 360, "20x9"), (1280, 720, "16x9")] {
                    if page == "library" && theme.name == "pulse" && aspect == "16x9" {
                        // Return from the four-row phone viewport and wait for rows five and six.
                        let start = Instant::now();
                        loop {
                            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, w, h)))).unwrap();
                            if plugin_ui::library::loaded_covers() == 6 {
                                break;
                            }
                            assert!(start.elapsed() < Duration::from_secs(5), "{:?}", plugins::reports());
                            next_frame().await;
                        }
                    }
                    let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                    scene.render(&mut tm, &mut ui).unwrap();
                    snapshot(&ui, &format!("{}-{page}-{aspect}", theme.name));
                }
                if page == "home" && theme.name == "pulse" {
                    for (position, label) in [
                        (vec2(-0.57, 0.024), "settings"),
                        (vec2(0.75, -0.25), ""),
                        (vec2(0.34, 0.024), "browser"),
                        (vec2(0.78, -0.42), ""),
                    ] {
                        tap(&mut scene, &mut tm, position);
                        scene.update(&mut tm).unwrap();
                        let since = Instant::now();
                        loop {
                            let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
                            scene.render(&mut tm, &mut ui).unwrap();
                            assert!(crate::hud::frame_slots().is_empty(), "{:?}", plugins::reports());
                            if label != "browser" || plugin_ui::library::loaded_covers() == 6 {
                                if !label.is_empty() {
                                    snapshot(&ui, &format!("pulse-{label}"));
                                    drop(ui);
                                    let mut phone = Ui::new(&mut painter, Some((0, 0, 800, 360)));
                                    scene.render(&mut tm, &mut phone).unwrap();
                                    snapshot(&phone, &format!("pulse-{label}-20x9"));
                                    drop(phone);
                                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                                }
                                break;
                            }
                            if since.elapsed() > Duration::from_secs(5) {
                                snapshot(&ui, "pulse-failed-browser");
                                panic!("browser loaded {} covers, {:?}", plugin_ui::library::loaded_covers(), plugins::reports());
                            }
                            next_frame().await;
                        }
                        if label == "settings" {
                            tap(&mut scene, &mut tm, vec2(-0.42, -0.25));
                            scene.update(&mut tm).unwrap();
                            assert!(scene.pages.last().unwrap().themed(), "native settings did not inherit the theme");
                            for (w, h, aspect) in [(800, 360, "20x9"), (1280, 720, "16x9")] {
                                let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                                scene.render(&mut tm, &mut ui).unwrap();
                                snapshot(&ui, &format!("pulse-game-settings-{aspect}"));
                            }
                            // Select native Audio, then return through the usual page stack.
                            native_tap(&mut scene, &mut tm, vec2(-0.81, -0.29));
                            scene.update(&mut tm).unwrap();
                            let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
                            scene.render(&mut tm, &mut ui).unwrap();
                            snapshot(&ui, "pulse-audio");
                            drop(ui);
                            scene.back().unwrap();
                            scene.update(&mut tm).unwrap();
                            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                            assert_eq!(scene.pages.len(), 1);
                        }
                    }
                }
                if page == "home" && theme.shortcuts {
                    tap(&mut scene, &mut tm, vec2(0.76, -0.325));
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    assert_eq!(scene.pages.last().unwrap().plugin_route(), "shortcuts");
                    tap(&mut scene, &mut tm, vec2(-0.66, 0.30));
                    scene.update(&mut tm).unwrap();
                    assert_eq!(scene.pages.len(), 1);
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                }
                if page == "home" {
                    tap(&mut scene, &mut tm, theme.library);
                    scene.update(&mut tm).unwrap();
                    assert_eq!(scene.pages.last().unwrap().plugin_page(&scene.state), Some(PageId::Library));
                }
            }
            if theme.name == "pulse" {
                for _ in 0..2 {
                    tap(&mut scene, &mut tm, vec2(-0.226, -0.118));
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    assert!(crate::hud::frame_slots().is_empty(), "{:?}", plugins::reports());
                }
                if !cfg!(flash) {
                    for p in [vec2(-0.47, 0.48), vec2(-0.26, -0.139), vec2(0.66, -0.019)] {
                        tap(&mut scene, &mut tm, p);
                        scene.update(&mut tm).unwrap();
                        scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                        assert!(crate::hud::frame_slots().is_empty(), "{:?}", plugins::reports());
                    }
                    for (w, h, name) in [(800, 360, "pulse-mods-20x9"), (1280, 720, "pulse-mods")] {
                        let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                        scene.render(&mut tm, &mut ui).unwrap();
                        snapshot(&ui, name);
                    }
                    tap(&mut scene, &mut tm, vec2(-0.79, 0.48));
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    assert!(crate::get_data().charts[0].mods.is_empty());
                }
            }
            // A nested native-only library still offers native imports and downloads.
            tap(&mut scene, &mut tm, theme.native_library);
            scene.update(&mut tm).unwrap();
            scene.update(&mut tm).unwrap();
            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
            assert_eq!(scene.pages.len(), 3);
            assert!(scene.pages.last().unwrap().plugin_page(&scene.state).is_none());
            if theme.name == "pulse" {
                assert!(scene.pages.last().unwrap().themed(), "native library should use the themed layout");
                let since = Instant::now();
                loop {
                    if scene.state.charts_local.len() == 6 && scene.state.charts_local.iter().all(|c| c.illu.load_time.is_finite()) {
                        break;
                    }
                    assert!(since.elapsed() < Duration::from_secs(5), "native library did not request its six covers");
                    next_frame().await;
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                }
                for (w, h, aspect) in [(800, 360, "20x9"), (1280, 720, "16x9")] {
                    let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                    scene.render(&mut tm, &mut ui).unwrap();
                    snapshot(&ui, &format!("pulse-native-library-{aspect}"));
                }
                native_tap(&mut scene, &mut tm, vec2(0.73, -0.18));
                scene.update(&mut tm).unwrap();
                let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
                scene.render(&mut tm, &mut ui).unwrap();
                snapshot(&ui, "pulse-native-list");
                drop(ui);
                // The native list responds to quick sorting and to category tabs.
                for pos in [vec2(-0.49, -0.176), vec2(-0.19, -0.33), vec2(-0.46, -0.33)] {
                    native_tap(&mut scene, &mut tm, pos);
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                }
            } else {
                assert!(!crate::hud::frame_slots().is_empty());
            }
            scene.back().unwrap();
            scene.update(&mut tm).unwrap();
            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
            assert_eq!(scene.pages.len(), 2);
            // Pick the second row, then go directly into the normal loading pipeline.
            tap(&mut scene, &mut tm, vec2(0.4, if theme.name == "pulse" { -0.06 } else { -0.10 }));
            scene.update(&mut tm).unwrap();
            let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
            scene.render(&mut tm, &mut ui).unwrap();
            snapshot(&ui, &format!("{}-selected", theme.name));
            drop(ui);
            for (source, position) in [(PageId::Library, theme.library_play), (PageId::Home, theme.home_play)] {
                if source == PageId::Home {
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                }
                tap(&mut scene, &mut tm, position);
                assert!(scene.navigator.busy());
                let start = Instant::now();
                let mut loading = loop {
                    assert!(start.elapsed() < Duration::from_secs(20), "native launch timed out");
                    scene.update(&mut tm).unwrap();
                    match scene.next_scene(&mut tm) {
                        NextScene::Overlay(scene) => break scene,
                        NextScene::None => assert!(scene.navigator.busy(), "loader returned no scene"),
                        _ => panic!("unexpected scene"),
                    }
                    next_frame().await;
                };
                loading.enter(&mut tm, None).unwrap();
                let mut game = loop {
                    assert!(start.elapsed() < Duration::from_secs(40), "GameScene loading timed out");
                    tm.seek_to(tm.now() + 0.1);
                    loading.update(&mut tm).unwrap();
                    match loading.next_scene(&mut tm) {
                        NextScene::None => {}
                        NextScene::Replace(game) => break game,
                        NextScene::PopWithResult(err) => panic!("game failed: {:?}", err.downcast_ref::<anyhow::Error>()),
                        _ => panic!("expected native game"),
                    }
                    next_frame().await;
                };
                game.enter(&mut tm, None).unwrap();
                game.update(&mut tm).unwrap();
                game.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                let report: serde_json::Value = serde_json::from_str(&plugins::reports()["test.observe"]).unwrap();
                assert_eq!(report, serde_json::json!({"name":"Afterglow","notes":2}));
                drop(game);
                drop(loading);
                scene.enter(&mut tm, None).unwrap();
                scene.update(&mut tm).unwrap();
                scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                assert_eq!(scene.pages.last().unwrap().plugin_page(&scene.state), Some(source));
                assert!(crate::hud::frame_slots().is_empty());
                if source == PageId::Home {
                    break;
                }
                let back = Ui::new(&mut painter, Some((0, 0, 1280, 720))).back_rect().center();
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    scene
                        .touch(
                            &mut tm,
                            &Touch {
                                id: 33,
                                phase,
                                position: back,
                                time: 0.,
                            },
                        )
                        .unwrap();
                }
                assert_eq!(scene.pages.len(), 1);
            }
            assert!(!isolated.saved_path().exists());
            prpr::ui::cleanup_audio();
        },
    );
    assert_eq!(checked_pages.get(), 2, "unexpected chart texture count");
}

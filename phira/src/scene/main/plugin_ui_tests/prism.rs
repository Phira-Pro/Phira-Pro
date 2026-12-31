use super::*;
use std::io::Write;

fn local_charts() {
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
        let info = ChartInfo {
            name: name.into(),
            composer: artist.into(),
            charter: "Test".into(),
            level: format!("IN {level}"),
            difficulty: level as f32,
            music: "song.ogg".into(),
            illustration: "cover.jpg".into(),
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
        std::fs::copy(Path::new("assets").join(asset), dir.join("cover.jpg")).unwrap();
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

#[test]
#[ignore = "requires desktop OpenGL/audio; run separately with --ignored --test-threads=1"]
fn prism_home_library_direct_game() {
    let uploaded = Rc::new(Cell::new(0));
    let count = uploaded.clone();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).unwrap();
    macroquad::Window::from_config(
        Conf {
            headless: true,
            window_title: "Prism integration".into(),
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
            data.prefer_reduced_motion = true;
            crate::set_data(data);
            local_charts();
            prpr::core::init_assets();
            prpr::ui::set_multilingual_fallback(FontArc::try_from_vec(std::fs::read("assets/font.ttf").unwrap()).unwrap());
            let font = FontArc::try_from_vec(std::fs::read("assets/harmonyos.ttf").unwrap()).unwrap();
            prpr::core::PGR_FONT.with(|p| {
                *p.borrow_mut() = Some(TextPainter::new(FontArc::try_from_vec(std::fs::read("assets/phigros.ttf").unwrap()).unwrap(), None))
            });
            let mut painter = TextPainter::new(font.clone(), None);
            plugins::init();
            install_observer(&isolated.saved_path().with_file_name("observe.zip"));
            let zip = isolated.saved_path().with_file_name("prism.zip");
            plugins::tests::write_example_package(&zip, "prism", &["manifest.json", "main.rhai"]);
            plugins::import(&zip).unwrap();
            plugins::change("example.prism", Some(true), None, false).unwrap();
            MainScene::init().await.unwrap();
            let mut scene = MainScene::new_inner(font).await.unwrap();
            scene.pages.push(Box::new(HomePage::new(scene.icons.clone()).await.unwrap()));
            let mut tm = TimeManager::default();
            scene.enter(&mut tm, None).unwrap();
            for page in ["home", "library"] {
                let since = Instant::now();
                let expected = if page == "home" { 1 } else { 5 };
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
                for (w, h, aspect) in [(960, 720, "4x3"), (1280, 548, "21x9"), (1280, 720, "16x9")] {
                    let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                    scene.render(&mut tm, &mut ui).unwrap();
                    snapshot(&ui, &format!("prism-{page}-{aspect}"));
                }
                if page == "home" {
                    tap(&mut scene, &mut tm, vec2(0.76, -0.325));
                    scene.update(&mut tm).unwrap();
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    assert_eq!(scene.pages.last().unwrap().plugin_route(), "shortcuts");
                    tap(&mut scene, &mut tm, vec2(-0.66, 0.30));
                    scene.update(&mut tm).unwrap();
                    assert_eq!(scene.pages.len(), 1);
                    scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
                    tap(&mut scene, &mut tm, vec2(-0.57, 0.22));
                    scene.update(&mut tm).unwrap();
                    assert_eq!(scene.pages.last().unwrap().plugin_page(&scene.state), Some(PageId::Library));
                }
            }
            // A nested native-only library still offers native imports and downloads.
            tap(&mut scene, &mut tm, vec2(0.74, -0.325));
            scene.update(&mut tm).unwrap();
            scene.update(&mut tm).unwrap();
            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
            assert_eq!(scene.pages.len(), 3);
            assert!(scene.pages.last().unwrap().plugin_page(&scene.state).is_none());
            assert!(!crate::hud::frame_slots().is_empty());
            scene.back().unwrap();
            scene.update(&mut tm).unwrap();
            scene.render(&mut tm, &mut Ui::new(&mut painter, Some((0, 0, 1280, 720)))).unwrap();
            assert_eq!(scene.pages.len(), 2);
            // Pick the second row, then go directly into the normal loading pipeline.
            tap(&mut scene, &mut tm, vec2(0.4, -0.10));
            scene.update(&mut tm).unwrap();
            let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
            scene.render(&mut tm, &mut ui).unwrap();
            snapshot(&ui, "prism-selected");
            drop(ui);
            for (source, position) in [(PageId::Library, vec2(-0.43, 0.285)), (PageId::Home, vec2(-0.16, 0.23))] {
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
    assert_eq!(uploaded.get(), 2, "missing uploaded cover textures");
}

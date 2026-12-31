use super::*;
use crate::{
    hud::{Cap, PageId},
    plugins,
    plugins::ui::Destination,
};
use prpr::ui::TextPainter;
use std::{borrow::Cow, cell::Cell, path::Path, rc::Rc};

mod prism;

// Keep networking and login out of the graphics regression. MainScene still runs its
// actual page composition, hit routing, recovery button and HUD slot resolution.
#[derive(Default)]
struct TestHome {
    opened: Rc<Cell<Option<Destination>>>,
}
impl Page for TestHome {
    fn label(&self) -> Cow<'static, str> {
        crate::page::HOME_LABEL.into()
    }
    fn plugin_page(&self, _: &SharedState) -> Option<PageId> {
        Some(PageId::Home)
    }
    fn update(&mut self, _: &mut SharedState) -> Result<()> {
        Ok(())
    }
    fn open_destination(&mut self, dest: Destination, _: &mut SharedState) -> Result<()> {
        self.opened.set(Some(dest));
        Ok(())
    }
    fn touch(&mut self, _: &Touch, _: &mut SharedState) -> Result<bool> {
        Ok(false)
    }
    fn render(&mut self, ui: &mut Ui, _: &mut SharedState) -> Result<()> {
        let r = crate::hud::slot_or(ui, "home", "play", Cap(true, true, true), Rect::new(0., -0.33, 0.83, 0.45));
        ui.fill_rect(r, WHITE);
        Ok(())
    }
}

fn tap(scene: &mut MainScene, tm: &mut TimeManager, position: Vec2) {
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        let touch = Touch {
            id: 31,
            phase,
            position,
            time: tm.now(),
        };
        assert!(scene.touch(tm, &touch).unwrap());
    }
}

fn snapshot(ui: &Ui, name: &str) {
    let (_, _, w, h) = ui.viewport;
    let mut bytes = vec![0u8; (w * h * 4) as usize];
    unsafe {
        use miniquad::gl::*;
        get_internal_gl().flush();
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, bytes.as_mut_ptr() as _);
        assert_eq!(glGetError(), 0);
    }
    assert!(bytes.chunks_exact(4).filter(|p| p[1] > 155 && p[2] > 100).count() > 500);
    Image {
        width: w as u16,
        height: h as u16,
        bytes,
    }
    .export_png(&format!("target/plugin-ui-qa/{name}.png"));
}

#[test]
#[ignore = "requires desktop OpenGL; run separately with --ignored --test-threads=1"]
fn orbit_native_ui_and_recovery() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _runtime = runtime.enter();
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).unwrap();
    macroquad::Window::from_config(
        Conf {
            headless: true,
            window_title: "Orbit UI regression".into(),
            window_width: 1280,
            window_height: 960,
            ..Default::default()
        },
        async {
            set_pc_assets_folder("assets");
            next_frame().await;
            std::fs::create_dir_all("target/plugin-ui-qa").unwrap();
            std::fs::create_dir_all("target/judgement-panel-qa").unwrap();
            let isolated = crate::hud::IsolatedTestLayout::new();
            crate::set_data(crate::data::Data::default());
            crate::get_data_mut().config.offline_mode = true;
            prpr::core::init_assets();
            prpr::ui::set_multilingual_fallback(FontArc::try_from_vec(std::fs::read("assets/font.ttf").unwrap()).unwrap());
            let font = FontArc::try_from_vec(std::fs::read("assets/harmonyos.ttf").unwrap()).unwrap();
            let mut painter = TextPainter::new(font.clone(), None);
            MainScene::init().await.unwrap();
            let mut scene = MainScene::new_inner(font).await.unwrap();
            let home = TestHome::default();
            let opened = Rc::clone(&home.opened);
            scene.pages.push(Box::new(home));
            let mut tm = TimeManager::default();
            let zip = isolated.saved_path().with_file_name("orbit.zip");
            plugins::tests::write_example_package(&zip, "orbit", &["manifest.json", "main.rhai"]);
            plugins::import(&zip).unwrap();
            plugins::change("example.orbit", Some(true), None, false).unwrap();
            for (w, h, name) in [(960, 720, "orbit-4x3"), (1280, 548, "orbit-21x9"), (1280, 720, "orbit-16x9")] {
                let mut ui = Ui::new(&mut painter, Some((0, 0, w, h)));
                scene.render(&mut tm, &mut ui).unwrap();
                assert!(crate::hud::frame_slots().is_empty(), "{:?}", plugins::reports());
                snapshot(&ui, name);
                tap(&mut scene, &mut tm, vec2(-0.5, -0.04));
                assert_eq!(opened.take(), Some(Destination::Library));
                tap(&mut scene, &mut tm, vec2(0.92, ui.top - 0.08));
                assert_eq!(opened.take(), Some(Destination::Plugins));
            }
            let mut ui = Ui::new(&mut painter, Some((0, 0, 1280, 720)));
            tap(&mut scene, &mut tm, vec2(0.745, -0.04));
            scene.render(&mut tm, &mut ui).unwrap();
            snapshot(&ui, "orbit-peach");
            scene.pages.push(Box::new(crate::page::plugins::PluginManager::new()));
            scene.render(&mut tm, &mut ui).unwrap();
            snapshot(&ui, "orbit-manager");
            let manager_button = |scene: &mut MainScene, tm: &mut TimeManager, x| {
                for phase in [TouchPhase::Started, TouchPhase::Ended] {
                    let touch = Touch {
                        id: 83,
                        phase,
                        position: vec2(x, 0.3025),
                        time: tm.now(),
                    };
                    scene.touch(tm, &touch).unwrap();
                }
            };
            manager_button(&mut scene, &mut tm, 0.505);
            let NextPage::Overlay(panel) = scene.pages.last_mut().unwrap().next_page() else {
                panic!("expected plugin panel")
            };
            scene.pages.push(panel);
            scene.render(&mut tm, &mut ui).unwrap();
            snapshot(&ui, "orbit-panel");
            tap(&mut scene, &mut tm, vec2(0.19, -0.05));
            scene.render(&mut tm, &mut ui).unwrap();
            scene.pages.pop();
            scene.render(&mut tm, &mut ui).unwrap();
            manager_button(&mut scene, &mut tm, 0.785);
            scene.pages.pop();
            assert_eq!(plugins::installed().unwrap()[0].settings["uiState"]["theme"], 2);
            plugins::reload();
            scene.render(&mut tm, &mut ui).unwrap();
            tap(&mut scene, &mut tm, vec2(0.43, 0.28));
            scene.render(&mut tm, &mut ui).unwrap();
            assert!((crate::hud::frame_slots()[0].rect.x - 0.025).abs() < 1e-5);
            assert!(!isolated.saved_path().exists());
            plugins::change("example.orbit", Some(false), None, false).unwrap();
            scene.render(&mut tm, &mut ui).unwrap();
            assert!(scene.plugin_manager.is_none());
            assert_eq!(crate::hud::frame_slots()[0].rect.x, 0.);
            prpr::ui::cleanup_audio();
        },
    );
}

//! Production settings hit regions and FPS edge placement in the existing GL test.
use super::*;
use prpr::ext::BLACK_TEXTURE;
use prpr::ui::{FontArc, TextPainter};

#[test]
#[ignore = "requires desktop OpenGL"]
fn long_settings_subtitles_make_room_for_following_controls() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    macroquad::Window::from_config(
        Conf { headless: true, ..Default::default() },
        async move {
            next_frame().await;
            let font = FontArc::try_from_vec(fs::read(root.join("assets/harmonyos.ttf")).unwrap()).unwrap();
            let mut painter = TextPainter::new(font, None);
            for viewport in [(960, 720), (1280, 720), (1280, 548)] {
                let mut ui = Ui::new(&mut painter, Some((0, 0, viewport.0, viewport.1)));
                let ui = &mut ui;
                set_camera(&ui.camera());
                ui.dx(-0.8);
                ui.dy(-0.5);
                let mut height = 0.;
                let mut first = DRectButton::new();
                let mut second = DRectButton::new();
                let note = "Une longue description doit afficher toutes les informations réglables. ".repeat(6);
                let control = right_rect(1.6);
                let first_center = ui.rect_to_global(control).center();
                render_setting_row!(ui, height, 1.0; render_title(ui, "Arrière-plan", Some(Cow::Borrowed(&note)));
                    first.render_text(ui, control, 1., "Importer", 0.4, false);
                );
                let wrapped_height = height;
                let second_center = first_center + vec2(0., wrapped_height);
                render_setting_row!(ui, height, 1.0; render_title(ui, "Volume", None);
                    second.render_text(ui, control, 1., "Régler", 0.4, false);
                );
                assert!(wrapped_height > item_row_h() + 0.02, "the description must grow the row");
                assert!((height - wrapped_height - item_row_h()).abs() < 0.001);
                assert!(first.inner.contains(first_center));
                assert!(second.inner.contains(second_center));
                assert!(!first.inner.contains(second_center));
            }
        },
    );
}

pub(crate) fn background_blur_regression(painter: &mut TextPainter) {
    let mut list = ChartList::new();
    get_data_mut().config.gameplay_background_blur = 0.5;
    let mut draw = |list: &mut ChartList| {
        let mut ui = Ui::new(painter, Some((0, 0, 1280, 720)));
        set_camera(&ui.camera());
        clear_background(Color::new(0.10, 0.13, 0.18, 1.));
        ui.scope(|ui| {
            ui.dx(-0.8);
            ui.dy(-0.05);
            render_title(ui, tl!("item-gameplay-background-blur"), None, 1.2);
            let value = get_data().config.gameplay_background_blur;
            list.background_blur_slider.render(ui, right_rect(1.6), 2., value, format!("{value:.2}"));
        });
        unsafe { get_internal_gl() }.flush();
    };
    draw(&mut list);
    for (from, to, expected) in [(0.504, 0.348, 0.), (0.348, 0.660, 1.)] {
        for (phase, x) in [(TouchPhase::Started, from), (TouchPhase::Moved, to), (TouchPhase::Ended, to)] {
            list.touch(
                &Touch {
                    id: 981,
                    phase,
                    position: vec2(x, 0.025),
                    time: 0.,
                },
                2.,
            )
            .unwrap();
        }
        assert!((get_data().config.gameplay_background_blur - expected).abs() < 0.001);
        draw(&mut list);
    }
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        list.touch(
            &Touch {
                id: 982,
                phase,
                position: vec2(0.282, 0.025),
                time: 0.,
            },
            2.,
        )
        .unwrap();
    }
    assert!((get_data().config.gameplay_background_blur - 0.99).abs() < 0.001);
    save_data().unwrap();
    let data: crate::data::Data = serde_json::from_slice(&std::fs::read(format!("{}/data.json", dir::root().unwrap())).unwrap()).unwrap();
    assert!((data.config.gameplay_background_blur - 0.99).abs() < 0.001);
    get_data_mut().config.gameplay_background_blur = 0.5;
}

pub(super) fn center(button: &DRectButton) -> Vec2 {
    let mut sum = Vec2::ZERO;
    let mut count = 0;
    for y in -100..=100 {
        for x in -100..=100 {
            let p = vec2(x as f32 / 100., y as f32 / 100.);
            if button.inner.contains(p) {
                sum += p;
                count += 1;
            }
        }
    }
    assert!(count > 0, "settings entry must be visible");
    sum / count as f32
}
pub(super) fn capture(ui: &mut Ui, name: &str) {
    unsafe { get_internal_gl() }.flush();
    let (_, _, w, h) = ui.viewport;
    let mut bytes = vec![0; (w * h * 4) as usize];
    unsafe {
        use miniquad::gl::*;
        glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, bytes.as_mut_ptr() as _);
        assert_eq!(glGetError(), 0);
    }
    Image {
        width: w as u16,
        height: h as u16,
        bytes,
    }
    .export_png(&format!("target/judgement-panel-qa/{name}.png"));
}
fn render_debug(list: &mut DebugList, ui: &mut Ui, t: f32) {
    set_camera(&ui.camera());
    clear_background(Color::new(0.10, 0.13, 0.18, 1.));
    ui.scope(|ui| {
        ui.dx(-0.8);
        ui.dy(if list.section_open == [false, false, true] { -0.2 } else { -0.3 });
        list.render(ui, Rect::new(0., 0., 1.6, 5.), t);
    });
}

pub(super) fn render_regression(painter: &mut TextPainter) {
    super::color::render_regression(painter);
    super::experience::render_regression(painter);
    for (w, h, ratio) in [(960, 720, "4x3"), (1280, 720, "16x9"), (1280, 548, "21x9")] {
        let mut debug = DebugList::new();
        debug.section_open = [false, false, true];
        let mut ui = Ui::new(painter, Some((0, 0, w, h)));
        render_debug(&mut debug, &mut ui, 3.);
        let original = get_data().config.touch_point_color;
        let alpha = get_data().config.touch_point_alpha;
        let size = get_data().config.touch_point_size;
        let p = center(&debug.touch_color_btn);
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            debug
                .touch(
                    &Touch {
                        id: 804,
                        phase,
                        position: p,
                        time: 0.,
                    },
                    3.,
                )
                .unwrap();
        }
        debug.render_top(&mut ui, 3.);
        debug.picker.as_ref().unwrap().test_input("#1948C9");
        debug.update(3.).unwrap();
        assert_eq!(get_data().config.touch_point_color, original, "editing a palette must not apply prematurely");
        let p = debug.picker.as_ref().unwrap().test_button("apply");
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            assert!(debug.top_touch(
                &Touch {
                    id: 805,
                    phase,
                    position: p,
                    time: 0.
                },
                3.
            ));
        }
        assert!(debug.update(3.1).unwrap());
        assert_eq!(get_data().config.touch_point_color, 0x1948c9);
        save_data().unwrap();
        let reloaded: crate::data::Data =
            serde_json::from_str(&std::fs::read_to_string("target/judgement-panel-qa/data/data.json").unwrap()).unwrap();
        assert_eq!(reloaded.config.touch_point_color, 0x1948c9);
        render_debug(&mut debug, &mut ui, 3.);
        capture(&mut ui, &format!("touch-color-row-{ratio}"));
        let p = center(&debug.touch_color_reset);
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            debug
                .touch(
                    &Touch {
                        id: 806,
                        phase,
                        position: p,
                        time: 0.,
                    },
                    3.,
                )
                .unwrap();
        }
        assert_eq!(get_data().config.touch_point_color, prpr::config::Config::default().touch_point_color);
        assert_eq!(get_data().config.touch_point_alpha, alpha);
        assert_eq!(get_data().config.touch_point_size, size);

        let mut general = GeneralList::new(BLACK_TEXTURE.clone());
        let height = ui.scope(|ui| general.render(ui, Rect::new(0., 0., 1.6, 8.), 2.).1);
        set_camera(&ui.camera());
        clear_background(Color::new(0.10, 0.13, 0.18, 1.));
        ui.scope(|ui| {
            ui.dx(-0.8);
            ui.dy(-height + item_row_h() * 2. - 0.10);
            general.render(ui, Rect::new(0., 0., 1.6, 8.), 2.);
        });
        let p = center(&general.plugins_btn);
        capture(&mut ui, &format!("general-plugin-entry-{ratio}"));
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            general
                .touch(
                    &Touch {
                        id: 803,
                        phase,
                        position: p,
                        time: 0.,
                    },
                    2.,
                )
                .unwrap();
        }
        match general.next_page().unwrap() {
            NextPage::Overlay(page) => assert_eq!(page.label(), "Plugin management"),
            _ => panic!("general entry must open plugin manager"),
        }

        for (safe, suffix) in [([0.; 4], "normal"), ([0.12, 0.03, 0.06, 0.04], "safe-area")] {
            set_camera(&ui.camera());
            clear_background(Color::new(0.10, 0.13, 0.18, 1.));
            for position in 0..6 {
                let r = prpr::ui::draw_fps_overlay(&mut ui, 120., position, safe).unwrap();
                assert!(r.x >= -1. + safe[0] && r.right() <= 1. - safe[2]);
                assert!(r.y >= -ui.top + safe[1] && r.bottom() <= ui.top - safe[3]);
                assert!(r.h < 0.05, "FPS must be smaller than a normal UI row");
                if position == 0 {
                    assert!(r.y < -ui.top + 0.04);
                }
            }
            capture(&mut ui, &format!("fps-six-positions-{suffix}-{ratio}"));
        }
    }
    println!("Settings: general plugin entry, touch color and six FPS positions passed at three aspects");
}

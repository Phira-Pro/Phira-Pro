#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod app;
mod check;
#[path = "../../../phira/src/plugins/ui/clock.rs"]
mod clock;
mod fixtures;
mod model;
mod paint;
#[path = "../../../phira/src/plugins/ui/scroll.rs"]
mod scroll;

use macroquad::prelude::*;

fn main() {
    let check = std::env::args().any(|arg| arg == "--check");
    if check {
        std::fs::create_dir_all(check::DIR).unwrap();
        std::panic::set_hook(Box::new(|err| {
            let _ = std::fs::write(format!("{}/failed.txt", check::DIR), err.to_string());
            std::process::exit(1);
        }));
    }
    let config = Conf {
        window_title: "PRO 1.4  ·  UI Preview".into(),
        window_width: 1280,
        window_height: 766,
        headless: check,
        high_dpi: false,
        sample_count: 1,
        window_resizable: true,
        ..Default::default()
    };
    macroquad::Window::from_config(config, async move {
        next_frame().await;
        let mut preview = app::App::new();
        if check {
            if std::env::args().any(|arg| arg == "--frames") {
                check::capture(&mut preview).await;
                return;
            }
            check::run(&mut preview).await;
            return;
        }
        loop {
            preview.draw(get_time());
            preview.input();
            next_frame().await;
        }
    });
}

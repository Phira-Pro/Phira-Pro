//! Host-painted controls shared by the native settings and chart browser.
//! The active interface provides the wallpaper. All input stays with the host.
use macroquad::prelude::*;
use prpr::{
    core::BOLD_FONT,
    ext::{semi_black, RectExt, SafeTexture, ScaleType},
    ui::{DRectButton, RectButton, Ui},
};

pub(super) const BAR: f32 = 0.094;

pub(super) fn background(ui: &mut Ui, wallpaper: &SafeTexture, title: &str, accent: Color) {
    let screen = ui.screen_rect();
    ui.fill_rect(screen, (**wallpaper, screen, ScaleType::CropCenter));
    ui.fill_rect(screen, semi_black(0.58));
    ui.fill_rect(Rect::new(-1., -ui.top, 2., BAR), color_u8!(25, 25, 28, 254));
    // The scene owns the back arrow and its hit target.
    ui.fill_rect(Rect::new(-0.86, -ui.top + 0.026, 0.003, 0.042), color_u8!(75, 75, 80, 255));
    label(ui, "PRO", Rect::new(-0.83, -ui.top, 0.093, BAR), 0.42, accent, false);
    label(ui, title, Rect::new(-0.69, -ui.top, 0.65, BAR), 0.43, WHITE, false);
    ui.fill_rect(Rect::new(-0.827, -ui.top + BAR - 0.004, 0.078, 0.004), accent);
}

pub(super) fn label(ui: &mut Ui, text: &str, r: Rect, size: f32, color: Color, center: bool) {
    let x = if center { r.center().x } else { r.x };
    ui.text(text)
        .anchor(if center { 0.5 } else { 0. }, 0.5)
        .pos(x, r.center().y)
        .size(size)
        .no_baseline()
        .max_width(r.w)
        .color(color)
        .draw_using(&BOLD_FONT);
}

pub(super) fn search(
    ui: &mut Ui,
    button: &mut DRectButton,
    clear: &mut RectButton,
    r: Rect,
    text: &str,
    hint: &str,
    search_icon: &SafeTexture,
    close_icon: &SafeTexture,
) {
    ui.fill_path(&r.rounded(0.01), semi_black(0.29));
    button.inner.set(ui, r);
    let icon = Rect::new(r.right() - 0.068, r.center().y - 0.019, 0.038, 0.038);
    ui.fill_rect(icon, (**search_icon, icon, ScaleType::Fit));
    let mut content = r.nonuniform_feather(-0.024, 0.);
    content.w -= 0.075;
    if text.is_empty() {
        clear.set(ui, Rect::new(10., 10., 0., 0.));
        label(ui, hint, content, 0.37, color_u8!(159, 176, 187, 255), false);
    } else {
        let x = r.right() - 0.18;
        let cross = Rect::new(x + 0.027, icon.y, icon.w, icon.h);
        clear.set(ui, Rect::new(x, r.y, 0.092, r.h));
        ui.fill_rect(cross, (**close_icon, cross, ScaleType::Fit));
        content.w -= 0.1;
        label(ui, text, content, 0.39, WHITE, false);
    }
}

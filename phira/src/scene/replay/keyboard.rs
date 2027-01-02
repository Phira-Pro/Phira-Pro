//! Bottom-left keyboard display shared by replay playback and video export.
use macroquad::prelude::*;
use prpr::{
    ext::{semi_white, RectExt},
    hotkeys::{key_from_id, key_label},
    ui::Ui,
};
use std::borrow::Cow;

pub(super) const MAX_KEYS: usize = 10;
const MARGIN: f32 = 0.03;
const TITLE_SIZE: f32 = 0.5;
const KEY_HEIGHT: f32 = 0.085;
const KEY_FONT_SIZE: f32 = 0.27;
const KEY_PAD: f32 = 0.018;
const KEY_MIN_WIDTH: f32 = 0.09;
const KEY_GAP: f32 = 0.012;

pub(super) fn enabled(use_keyboard: bool, keys: &[u64]) -> bool {
    use_keyboard && !keys.is_empty()
}

/// Same baseline as the gameplay song title (`prpr/src/scene/game.rs`) once
/// the replay HUD entrance is settled.
fn title_baseline(top: f32) -> f32 {
    let eps = 2e-2 * top;
    top - eps * 2.8
}

pub(super) fn title_top(top: f32, title_h: f32) -> f32 {
    title_baseline(top) - title_h
}

pub(super) struct KeyLayout {
    pub rects: Vec<Rect>,
    pub font_size: f32,
}

pub(super) fn layout(widths: &[f32], top: f32, title_h: f32) -> Option<KeyLayout> {
    let widths = &widths[widths.len().saturating_sub(MAX_KEYS)..];
    if widths.is_empty() {
        return None;
    }
    let max_width = 2. - MARGIN * 2.;
    let base_widths = widths.iter().map(|w| (w + KEY_PAD * 2.).max(KEY_MIN_WIDTH)).collect::<Vec<_>>();
    let total_width = base_widths.iter().sum::<f32>() + KEY_GAP * (base_widths.len() - 1) as f32;
    let eps = 2e-2 * top;
    let bottom = title_top(top, title_h) - eps;
    let available_height = bottom + top;
    if total_width <= 0. || available_height <= 0. {
        return None;
    }
    let scale = (max_width / total_width).min(available_height / KEY_HEIGHT).min(1.);
    if !scale.is_finite() || scale <= 0.01 {
        return None;
    }
    let height = KEY_HEIGHT * scale;
    let gap = KEY_GAP * scale;
    let mut x = -1. + MARGIN;
    let y = bottom - height;
    let mut rects = Vec::with_capacity(base_widths.len());
    for width in base_widths {
        let width = width * scale;
        rects.push(Rect::new(x, y, width, height));
        x += width + gap;
    }
    Some(KeyLayout {
        rects,
        font_size: KEY_FONT_SIZE * scale,
    })
}

pub(super) fn draw(ui: &mut Ui, keys: &[u64], use_keyboard: bool) {
    if !enabled(use_keyboard, keys) {
        return;
    }
    let keys = &keys[keys.len().saturating_sub(MAX_KEYS)..];
    let labels = keys
        .iter()
        .map(|&id| match key_from_id(id) {
            Some(key) => Cow::Owned(key_label(key)),
            None => Cow::Owned(format!("#{id}")),
        })
        .collect::<Vec<Cow<'static, str>>>();
    let widths = labels
        .iter()
        .map(|label| ui.text(label.as_ref()).size(KEY_FONT_SIZE).measure().w)
        .collect::<Vec<_>>();
    let title_h = ui.text("0").size(TITLE_SIZE).measure().h;
    let Some(layout) = layout(&widths, ui.top, title_h) else {
        return;
    };
    for (label, rect) in labels.iter().zip(layout.rects) {
        let radius = (rect.h * 0.18).min(rect.w * 0.25);
        ui.fill_path(&rect.rounded(radius), semi_white(0.65));
        let border = (rect.h * 0.055).max(0.0015);
        let inner = Rect::new(rect.x + border, rect.y + border, (rect.w - border * 2.).max(0.), (rect.h - border * 2.).max(0.));
        ui.fill_path(&inner.rounded((radius - border).max(0.001)), Color::new(0.07, 0.09, 0.13, 0.86));
        ui.text(label.as_ref())
            .pos(rect.center().x, rect.center().y)
            .anchor(0.5, 0.5)
            .no_baseline()
            .size(layout.font_size)
            .max_width((rect.w - border * 3.).max(0.01))
            .color(WHITE)
            .draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_layout(top: f32, title_h: f32, widths: &[f32]) {
        let layout = layout(widths, top, title_h).unwrap();
        assert_eq!(layout.rects.len(), widths.len().min(MAX_KEYS));
        let left = -1. + MARGIN;
        let right = 1. - MARGIN;
        let title_top = title_top(top, title_h);
        for (i, rect) in layout.rects.iter().enumerate() {
            assert!(rect.x >= left - 1e-6 && rect.right() <= right + 1e-6, "horizontal overflow: {rect:?}");
            assert!(rect.bottom() < title_top, "keyboard covers title: {rect:?} vs {title_top}");
            assert!(rect.y >= -top - 1e-6, "vertical overflow: {rect:?}");
            if let Some(prev) = layout.rects.get(i.wrapping_sub(1)).filter(|_| i > 0) {
                assert!(prev.right() < rect.x, "keys overlap: {prev:?} {rect:?}");
            }
        }
    }

    #[test]
    fn layout_fits_above_title_at_common_aspect_ratios() {
        for top in [9. / 16., 3. / 4., 9. / 19.5] {
            let title_h = 0.06;
            assert_layout(top, title_h, &[0.12; 10]);
            assert_layout(top, title_h, &[0.16, 0.16, 0.14, 0.16, 0.16, 0.14, 0.14, 0.14, 0.14, 0.14]);
            assert_layout(top, title_h, &[0.3, 0.3, 0.3]);
        }
    }

    #[test]
    fn layout_prioritizes_latest_ten_keys_and_shrinks_long_labels() {
        let widths = [0.12; 12];
        let key_layout = layout(&widths, 9. / 16., 0.06).unwrap();
        assert_eq!(key_layout.rects.len(), MAX_KEYS);
        assert_layout(9. / 16., 0.06, &[0.6; 10]);
        assert!(layout(&[], 9. / 16., 0.06).is_none());
    }

    #[test]
    fn visibility_requires_keyboard_setting_and_keys() {
        assert!(!enabled(false, &[1]));
        assert!(!enabled(true, &[]));
        assert!(enabled(true, &[1]));
    }
}

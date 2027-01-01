use crate::{anim::Anim, get_data, Result};
use macroquad::prelude::*;
use prpr::{
    ext::{semi_black, RectExt},
    ui::{button_hit, rounded_rect_shadow, RectButton, ShadowConfig, Ui},
};
use std::borrow::Cow;

pub type TitleFn = fn() -> Cow<'static, str>;

struct TabItem<T> {
    value: T,
    title: TitleFn,
    btn: RectButton,
}

pub struct Tabs<T> {
    items: Vec<TabItem<T>>,
    selected: usize,

    upper_row: Anim<f32>,
    lower_row: Anim<f32>,

    content_progress: Anim<f32>,
    prev_go_up: bool,
    prev: usize,

    changed: bool,
}

impl<T> Tabs<T> {
    const LEFT: f32 = -0.94;
    const WIDTH: f32 = 0.2;
    const MIN_ROW_HEIGHT: f32 = 0.06;
    const DURATIONS: (f32, f32) = (0.24, 0.35);
    const CONTENT_DY: f32 = 0.06;
    const CONTENT_DURATION: f32 = 0.4;

    pub fn new(items: impl IntoIterator<Item = (T, TitleFn)>) -> Self {
        Tabs {
            items: items
                .into_iter()
                .map(|(value, title)| TabItem {
                    value,
                    title,
                    btn: RectButton::new(),
                })
                .collect(),
            selected: 0,

            upper_row: Anim::new(0.),
            lower_row: Anim::new(1.),

            content_progress: Anim::new(1.),
            prev_go_up: false,
            prev: 0,

            changed: false,
        }
    }

    pub fn selected(&self) -> &T {
        &self.items[self.selected].value
    }

    pub fn selected_mut(&mut self) -> &mut T {
        &mut self.items[self.selected].value
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut().map(|item| &mut item.value)
    }

    /// Preserve the same touch, selection and change notifications for custom tab layouts.
    pub(crate) fn strip(&mut self, ui: &mut Ui, mut draw: impl FnMut(&mut Ui, usize, &str, bool) -> Rect) {
        for (i, item) in self.items.iter_mut().enumerate() {
            let hit = draw(ui, i, &(item.title)(), self.selected == i);
            item.btn.set(ui, hit);
        }
    }

    pub fn changed(&mut self) -> bool {
        let changed = self.changed;
        self.changed = false;
        changed
    }

    pub fn goto(&mut self, t: f32, index: usize) {
        if index == self.selected {
            return;
        }

        let (mut upper, mut lower) = if get_data().prefer_reduced_motion { (0., 0.) } else { Self::DURATIONS };
        if index > self.selected {
            std::mem::swap(&mut upper, &mut lower);
            self.prev_go_up = true;
        } else {
            self.prev_go_up = false;
        }

        self.prev = self.selected;
        self.selected = index;
        self.upper_row.begin(t, upper);
        self.lower_row.begin(t, lower);
        self.content_progress.start(0., 1., t, Self::CONTENT_DURATION);

        self.changed = true;
    }

    pub fn touch(&mut self, touch: &Touch, t: f32) -> bool {
        for (index, item) in self.items.iter_mut().enumerate() {
            if item.btn.touch(touch) {
                button_hit();
                self.goto(t, index);
                return true;
            }
        }

        false
    }

    fn default_row(screen_top: f32, count: f32) -> Rect {
        let height = ((screen_top * 2. - 0.22) / count).clamp(Self::MIN_ROW_HEIGHT, 0.125);
        Rect::new(Self::LEFT, -screen_top + 0.16, Self::WIDTH, height)
    }

    fn fit_rows(mut row: Rect, count: f32, default_top: f32, reserved: Option<Rect>) -> Rect {
        if let Some(space) =
            reserved.filter(|space| row.x < space.right() && row.right() > space.x && row.y < space.bottom() && row.y + row.h * count > space.y)
        {
            let earliest_top = row.y.min(default_top);
            row.y = row.y.min((space.y - Self::MIN_ROW_HEIGHT * count).max(earliest_top));
            row.h = row.h.min((space.y - row.y).max(0.) / count);
        }
        row
    }

    fn render_plain(&mut self, ui: &mut Ui, mut r: Rect, c: Color, first: bool) {
        let size = 0.5 * (r.h / Self::MIN_ROW_HEIGHT).min(1.);
        for item in &mut self.items {
            item.btn.set(ui, r);
            if r.h == 0. {
                continue;
            }
            if first {
                ui.fill_rect(r, semi_black(0.4 * c.a));
            }
            ui.text((item.title)())
                .pos(r.center().x, r.center().y)
                .anchor(0.5, 0.5)
                .no_baseline()
                .size(size)
                .max_width((r.w - 0.02).max(0.))
                .color(c)
                .draw();
            r.y += r.h;
        }
    }

    pub fn render(&mut self, ui: &mut Ui, t: f32, cr: Rect, f: impl FnMut(&mut Ui, &mut T) -> Result<()>) -> Result<()> {
        self.render_with_sidebar_reservation(ui, t, cr, None, (true, true), f)
    }

    pub fn render_with_sidebar_reservation(
        &mut self,
        ui: &mut Ui,
        t: f32,
        cr: Rect,
        reserved: Option<Rect>,
        (show_tabs, show_content): (bool, bool),
        mut f: impl FnMut(&mut Ui, &mut T) -> Result<()>,
    ) -> Result<()> {
        // 编辑模式下可以直接在这里换 tab，以便编辑其它分页里的元素。
        crate::hud::set_tab_info(self.items.len(), self.selected);
        if let Some(idx) = crate::hud::take_tab_request() {
            if idx < self.items.len() {
                self.goto(t, idx);
            }
        }
        // Animate in row units so the highlight follows changes in sidebar height.
        self.upper_row.alter_to(self.selected as f32);
        self.lower_row.alter_to(self.selected as f32 + 1.);
        let (upper, lower) = (self.upper_row.now(t), self.lower_row.now(t));
        let count = self.items.len().max(1) as f32;
        let default_row = Self::default_row(ui.top, count);
        let key = crate::hud::cur_page().key();
        let tab_slot = crate::hud::SlotDef::centered("tabs", [0., 0., Self::WIDTH, 0.1], crate::hud::Cap(true, false, false));
        let custom = crate::hud::has(key, "tabs");
        let mut row = default_row;
        if custom {
            let slot = crate::hud::slot(ui, key, tab_slot);
            row.x = slot.x;
            row.y = slot.y - upper * row.h;
        }
        let row = Self::fit_rows(row, count, default_row.y, reserved);
        let highlight = Rect::new(row.x, row.y + upper * row.h, row.w, (lower - upper) * row.h);
        if !custom {
            crate::hud::register(key, tab_slot, highlight);
        }

        if show_tabs {
            self.render_plain(ui, row, WHITE, true);
        }
        if show_tabs && highlight.h > 0. {
            let r = highlight.nonuniform_feather(0.007, -0.012_f32.min(highlight.h * 0.2));
            rounded_rect_shadow(
                ui,
                r,
                &ShadowConfig {
                    radius: 0.008,
                    base: 0.5,
                    ..Default::default()
                },
            );
            ui.fill_path(&r.rounded(0.008), WHITE);
            ui.scissor(r, |ui| self.render_plain(ui, row, BLACK, false));
        }

        if !show_content {
            return Ok(());
        }
        ui.fill_path(&cr.rounded(0.005), semi_black(0.4));
        ui.scissor::<Result<()>>(cr, |ui| {
            let p = if get_data().prefer_reduced_motion {
                1.
            } else {
                self.content_progress.now(t)
            };
            if p < 1. {
                ui.scope(|ui| {
                    let dy = Self::CONTENT_DY * p;
                    ui.dy(if self.prev_go_up { -dy } else { dy });
                    ui.alpha(1. - p, |ui| f(ui, &mut self.items[self.prev].value))
                })?;
            }

            ui.scope(|ui| {
                let dy = Self::CONTENT_DY * (1. - p);
                ui.dy(if self.prev_go_up { dy } else { -dy });
                ui.alpha(p, |ui| f(ui, &mut self.items[self.selected].value))
            })?;

            Ok(())
        })?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_rows_fit_above_course_controls_on_wide_phones() {
        const COUNT: f32 = 5.;
        for aspect in [19.5 / 9., 20. / 9., 24. / 9.] {
            let top = 1. / aspect;
            let default_row = Tabs::<()>::default_row(top, COUNT);
            let course = Rect::new(default_row.x, top - 0.115, default_row.w, 0.085);
            let entrance = course.feather(0.015);
            let active = Rect::new(course.x, course.y - 0.18, course.w, course.h + 0.18).feather(0.015);

            let normal = Tabs::<()>::fit_rows(default_row, COUNT, default_row.y, Some(entrance));
            let compact = Tabs::<()>::fit_rows(default_row, COUNT, default_row.y, Some(active));
            assert!(normal.y + COUNT * normal.h <= entrance.y + 1e-6);
            assert!(compact.y + COUNT * compact.h <= active.y + 1e-6);
            assert!(0. < compact.h && compact.h < normal.h);
            assert_eq!(Tabs::<()>::fit_rows(default_row, COUNT, default_row.y, None), default_row);
        }
    }

    #[test]
    fn course_controls_outside_sidebar_do_not_change_its_rows() {
        let row = Tabs::<()>::default_row(0.45, 5.);
        let course_on_right = Rect::new(0.7, 0., 0.2, 0.3);
        assert_eq!(Tabs::<()>::fit_rows(row, 5., row.y, Some(course_on_right)), row);
    }
}

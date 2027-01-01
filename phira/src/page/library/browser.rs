//! Alternate layout for the real library. The same ChartList, dialogs, actions
//! and touch handlers are used by both presentations.
use super::*;
use crate::page::themed::{background, label, search, BAR};

const ACCENT: Color = color_u8!(255, 89, 144, 255);
const LINK: Color = color_u8!(177, 212, 226, 255);

pub(super) struct Browser {
    wallpaper: SafeTexture,
    list: bool,
    layout: [RectButton; 2],
    orders: [RectButton; 4],
    played: [RectButton; 4],
}

impl Browser {
    pub(super) fn new(wallpaper: SafeTexture) -> Self {
        Self {
            wallpaper,
            list: false,
            layout: std::array::from_fn(|_| RectButton::new()),
            orders: std::array::from_fn(|_| RectButton::new()),
            played: std::array::from_fn(|_| RectButton::new()),
        }
    }
}

fn orders(local: bool) -> [ChartOrder; 4] {
    [
        ChartOrder::Name,
        ChartOrder::Composer,
        ChartOrder::Difficulty,
        if local { ChartOrder::Score } else { ChartOrder::Rating },
    ]
}

fn chip(ui: &mut Ui, hit: &mut RectButton, r: Rect, text: &str, active: bool) {
    hit.set(ui, r);
    if active || hit.touching() {
        ui.fill_path(&r.nonuniform_feather(-0.004, -0.01).rounded(0.008), color_u8!(67, 83, 90, 255));
    }
    label(ui, text, r.nonuniform_feather(-0.009, 0.), 0.352, if active { WHITE } else { LINK }, true);
}

fn tool(ui: &mut Ui, button: &mut DRectButton, r: Rect, name: &str, active: bool) {
    let face = r.feather(-0.007);
    button.inner.set(ui, r);
    ui.fill_path(
        &face.rounded(0.01),
        if active || button.inner.touching() {
            ACCENT
        } else {
            color_u8!(54, 67, 73, 255)
        },
    );
    label(ui, name, face.nonuniform_feather(-0.008, 0.), 0.368, WHITE, true);
}

fn played_name(index: usize) -> Cow<'static, str> {
    tl!(["browser-all", "browser-not-played", "browser-played", "browser-no-fc"][index])
}

impl LibraryPage {
    pub(super) fn played_label(&self) -> Cow<'static, str> {
        played_name(self.played_filter)
    }

    pub(super) fn browser_touch(&mut self, touch: &Touch, s: &mut SharedState) -> bool {
        let Some(browser) = &mut self.browser else { return false };
        let local = self.tabs.selected().ty == ChartListType::Local;
        if let Some(index) = browser.layout.iter_mut().position(|btn| btn.touch(touch)) {
            button_hit();
            browser.list = index == 1;
            self.tabs.selected_mut().view.reset_scroll();
            return true;
        }
        if let Some(index) = browser.orders.iter_mut().position(|btn| btn.touch(touch)) {
            let order = orders(local)[index];
            self.order_direction = if order == self.current_order {
                Some(!self.descending())
            } else {
                Some(matches!(order, ChartOrder::Score | ChartOrder::Rating))
            };
            self.current_order = order;
            self.note_page_order();
        } else if let Some(index) = browser.played.iter_mut().position(|btn| btn.touch(touch)) {
            self.played_filter = index;
        } else {
            return false;
        }
        button_hit();
        self.update_order_meta_menu_options();
        self.on_order_update(s);
        true
    }

    pub(super) fn render_browser(&mut self, ui: &mut Ui, t: f32) {
        let descending = self.descending();
        let chosen = self.tabs.selected().ty;
        let local = chosen == ChartListType::Local;
        let compact = cfg!(any(target_os = "android", target_os = "ios", target_env = "ohos")) || ui.top < 0.52 || ui.viewport.2 < 1000;
        let total = self.total_page().max(1);
        let skin = self.browser.as_mut().unwrap();
        background(ui, &skin.wallpaper, &tl!("browser-title"), ACCENT);
        let top = -ui.top + BAR;
        let w = if compact { 1.86 } else { 1.72 };
        let outer = Rect::new(-w * 0.5, top, w, ui.top - top);
        let inset = if compact { 0.026 } else { 0.05 };
        let inner = outer.nonuniform_feather(-inset, 0.);
        let left = inner.x;
        let right = inner.right();
        let step = if compact { 0.091 } else { 0.079 };
        let y = top + 0.013;
        let tab_y = y + step + 0.006;
        let extra = !compact || self.tabs.selected().view.multi_select.is_some();
        let tools_y = tab_y + step;
        let sort_y = tools_y + if extra { step } else { 0. };
        let grid_y = sort_y + step + 0.009;
        let bottom = ui.top - if local { 0.013 } else { step + 0.012 };
        let grid = Rect::new(left - 0.006, grid_y, inner.w + 0.012, (bottom - grid_y).max(0.126));
        if let Some(selected) = &self.course_selection {
            label(ui, &format!("{} / 3", selected.len()), Rect::new(0.22, -ui.top, 0.15, BAR), 0.4, WHITE, true);
            tool(ui, &mut self.course_start, Rect::new(0.38, -ui.top, 0.216, BAR), &tl!("browser-start"), selected.len() == 3);
            tool(ui, &mut self.course_btn, Rect::new(0.61, -ui.top, 0.29, BAR), &tl!("browser-leave"), false);
        } else {
            self.course_start.invalidate();
            tool(ui, &mut self.course_btn, Rect::new(0.61, -ui.top, 0.29, BAR), &tl!("browser-course"), false);
        }

        // The current category and filters stay visible while the grid scrolls.
        if let Some(chart) = self.tabs.selected().view.first_chart() {
            ui.fill_rect(outer, chart.illu.shading(outer, t));
        }
        ui.fill_rect(outer, color_u8!(26, 34, 38, 234));
        let multi = self.tabs.selected().view.multi_select.is_some();
        let mut field = Rect::new(left, y, inner.w, step);
        self.import_btn.invalidate();
        self.fav_btn.invalidate();
        self.filter_btn.invalidate();
        if local && !multi {
            field.w -= 0.48;
            tool(ui, &mut self.fav_btn, Rect::new(right - 0.47, y, 0.252, step), &tl!("browser-fav"), self.current_fav_index.is_some());
            tool(ui, &mut self.import_btn, Rect::new(right - 0.22, y, 0.226, step), &tl!("import"), false);
        } else if !local && chosen != ChartListType::Popular {
            field.w -= 0.26;
            tool(ui, &mut self.filter_btn, Rect::new(right - 0.25, y, 0.256, step), &tl!("browser-filter"), false);
        }
        if chosen == ChartListType::Popular {
            self.search_btn.invalidate();
            self.search_clr_btn.set(ui, Rect::new(10., 10., 0., 0.));
            label(ui, &tl!("popular"), field, 0.5, WHITE, false);
        } else {
            search(
                ui,
                &mut self.search_btn,
                &mut self.search_clr_btn,
                field,
                &self.search_str,
                &tl!("browser-hint"),
                &self.icons.search,
                &self.icons.close,
            );
        }
        label(ui, &tl!("browser-source"), Rect::new(left, tab_y, 0.205, step), 0.358, WHITE, false);
        let x = left + 0.21;
        let tab_w = (inner.w - 0.21) / 5.;
        let mut category = String::new();
        self.tabs.strip(ui, |ui, i, name, active| {
            let rect = Rect::new(x + i as f32 * tab_w, tab_y, tab_w, step);
            if active {
                category = name.to_owned();
                ui.fill_rect(Rect::new(rect.x + 0.035, rect.bottom() - 0.007, rect.w - 0.07, 0.004), ACCENT);
            }
            label(ui, name, rect.nonuniform_feather(-0.009, 0.), 0.39, if active { WHITE } else { LINK }, true);
            rect
        });
        if !extra || (multi && self.course_selection.is_none()) {
            for btn in &mut skin.played {
                btn.set(ui, Rect::new(10., 10., 0., 0.));
                btn.cancel();
            }
        }
        if extra {
            if multi && self.course_selection.is_none() {
                let count = self.tabs.selected().view.multi_select.as_ref().unwrap().len();
                label(ui, &tl!("multi-select-status","count"=>count), Rect::new(left, tools_y, 0.51, step), 0.35, WHITE, false);
                let sr = Rect::new(right - 0.885, tools_y, 0.32, step);
                let op = Rect::new(right - 0.56, tools_y, 0.31, step);
                tool(ui, &mut self.multi_select_btn, sr, &tl!("browser-select"), false);
                tool(ui, &mut self.multi_operation_btn, op, &tl!("browser-actions"), true);
                tool(ui, &mut self.multi_select_cancel_btn, Rect::new(right - 0.245, tools_y, 0.25, step), &tl!("browser-cancel"), false);
            } else {
                label(ui, &tl!("browser-filter"), Rect::new(left, tools_y, 0.205, step), 0.358, WHITE, false);
                let bw = (inner.w - 0.21) / 4.;
                for (i, hit) in skin.played.iter_mut().enumerate() {
                    chip(ui, hit, Rect::new(x + i as f32 * bw, tools_y, bw, step), &played_name(i), self.played_filter == i);
                }
            }
        }

        ui.fill_rect(Rect::new(outer.x, sort_y, outer.w, step), color_u8!(47, 57, 62, 255));
        ui.fill_rect(Rect::new(outer.x, sort_y + step, outer.w, ui.top - sort_y - step), color_u8!(33, 39, 42, 255));
        let sort = Rect::new(left - 0.005, sort_y, 0.19, step);
        tool(ui, &mut self.order_btn, sort, &tl!("browser-sort"), false);
        let sw = (inner.w - 0.19 - 0.315) / 4.;
        for (i, order) in orders(local).into_iter().enumerate() {
            let selected = self.current_order == order;
            let text = if selected {
                format!("{} {}", order.label(), if descending { "↓" } else { "↑" })
            } else {
                order.label().into_owned()
            };
            chip(ui, &mut skin.orders[i], Rect::new(left + 0.19 + i as f32 * sw, sort_y, sw, step), &text, selected);
        }
        for (i, hit) in skin.layout.iter_mut().enumerate() {
            let bounds = Rect::new(right - 0.31 + i as f32 * 0.155, sort_y, 0.155, step);
            chip(ui, hit, bounds, &tl!(if i == 0 { "browser-grid" } else { "browser-list" }), skin.list == (i == 1));
        }

        let view = &mut self.tabs.selected_mut().view;
        view.fixed_layout = Some((
            if skin.list {
                1
            } else if compact {
                2
            } else {
                3
            },
            if compact { 0.169 } else { 0.157 },
        ));
        view.banner_category = Some(category);
        if !local && view.charts.is_none() && self.online_task.is_none() && !self.online_pending_tos {
            let reason = if get_data().config.offline_mode {
                tl!("offline-mode")
            } else if get_data().me.is_none() {
                tl!("must-login")
            } else {
                tl!("failed-to-load-online")
            };
            label(ui, &reason, grid, 0.417, LINK, true);
        } else {
            view.render(ui, grid, t);
        }
        if !local {
            let y = ui.top - step - 0.009;
            tool(ui, &mut self.prev_page_btn, Rect::new(-0.45, y, 0.232, step), &tl!("prev-page"), false);
            label(ui, &format!("{}  /  {}", self.current_page + 1, total), Rect::new(-0.21, y, 0.42, step), 0.39, WHITE, true);
            tool(ui, &mut self.next_page_btn, Rect::new(0.218, y, 0.232, step), &tl!("next-page"), false);
        }
        self.show_order_options(ui, t, sort);
        self.show_multi_menus(ui, t, Rect::new(right - 0.56, tools_y, 0.31, step), Rect::new(right - 0.885, tools_y, 0.32, step));
    }
}

impl LibraryPage {
    pub(super) fn show_order_options(&mut self, ui: &mut Ui, t: f32, or: Rect) {
        if self.need_show_order_meta_menu {
            self.need_show_order_meta_menu = false;
            self.order_meta_menu
                .set_auto_adjust(Some(ui.screen_rect().nonuniform_feather(-0.03, -0.05)));
            if self.tabs.selected().ty == ChartListType::Local {
                self.order_menu_options = vec![
                    ChartOrder::Default,
                    ChartOrder::Name,
                    ChartOrder::Composer,
                    ChartOrder::Charter,
                    ChartOrder::Difficulty,
                    ChartOrder::Score,
                    ChartOrder::Accuracy,
                    ChartOrder::Unplayed,
                ];
            } else {
                self.order_menu_options = vec![
                    ChartOrder::Default,
                    ChartOrder::Rating,
                    ChartOrder::Name,
                    ChartOrder::Composer,
                    ChartOrder::Charter,
                    ChartOrder::Difficulty,
                    ChartOrder::Score,
                    ChartOrder::Accuracy,
                    ChartOrder::Unplayed,
                ];
            }
            self.order_meta_menu.set_bottom(true);
            self.order_meta_menu.set_auto_dismiss(false);
            self.update_order_meta_menu_options();
            self.order_meta_menu.set_selected(usize::MAX);
            self.order_meta_menu.show(ui, t, Rect::new(or.x, or.bottom() + 0.02, 0.4, 0.3));
        }
    }
    pub(super) fn show_multi_menus(&mut self, ui: &mut Ui, t: f32, r: Rect, sr: Rect) {
        if self.need_show_multi_operation_menu {
            self.need_show_multi_operation_menu = false;
            self.multi_operation_menu
                .set_auto_adjust(Some(ui.screen_rect().nonuniform_feather(-0.03, -0.05)));
            self.multi_operation_menu.set_bottom(true);
            self.multi_operation_menu.set_selected(usize::MAX);
            self.multi_operation_menu.set_auto_dismiss(false);
            self.multi_operation_menu.show(ui, t, Rect::new(r.x, r.bottom() + 0.02, 0.35, 0.4));
        }
        if self.need_show_multi_select_menu {
            self.need_show_multi_select_menu = false;
            self.multi_select_menu
                .set_auto_adjust(Some(ui.screen_rect().nonuniform_feather(-0.03, -0.05)));
            self.multi_select_menu.set_bottom(true);
            self.multi_select_menu.set_selected(usize::MAX);
            self.multi_select_menu.show(ui, t, Rect::new(sr.x, sr.bottom() + 0.02, 0.3, 0.2));
        }
    }
    pub(super) fn render_menus(&mut self, ui: &mut Ui, t: f32) -> Result<()> {
        self.order_menu.render(ui, t, 1.);
        self.order_meta_menu.render(ui, t, 1.);
        if self.need_show_order_menu {
            self.need_show_order_menu = false;
            self.order_menu.set_bottom(true);
            self.order_menu.set_selected(
                self.order_menu_options
                    .iter()
                    .position(|&it| it == self.current_order)
                    .unwrap_or(usize::MAX),
            );
            self.order_menu
                .set_options(self.order_menu_options.iter().map(|&it| self.order_label(it).into_owned()).collect());

            let mut r = self.order_meta_menu.rect();
            r.w = 0.3;
            r.x -= r.w + 0.02;
            r.h = (self.order_menu_options.len() as f32 * 0.09).min(0.72);
            self.order_menu.set_auto_adjust(Some(ui.screen_rect().feather(-0.03)));
            self.order_menu.show(ui, t, r);
        }
        self.multi_select_menu.render(ui, t, 1.);
        self.multi_operation_menu.render(ui, t, 1.);
        if self.need_show_manage_fav_menu {
            self.need_show_manage_fav_menu = false;
            self.manage_fav_menu.set_selected(usize::MAX);
            let mut r = self.multi_operation_menu.rect();
            r.w = 0.3;
            r.x -= r.w + 0.02;
            r.h = 0.4;
            self.manage_fav_menu.show(ui, t, r);
        }
        self.manage_fav_menu.render(ui, t, 1.);
        self.tags.render(ui, t);
        self.rating.render(ui, t);
        Ok(())
    }
}

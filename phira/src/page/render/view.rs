use super::*;
use prpr::{
    ext::{semi_black, semi_white, RectExt},
    ui::Ui,
};
use settings::{Category, Field, Kind};

const GAP: f32 = 0.012;
const BODY: f32 = 0.38;
const SMALL: f32 = 0.29;

fn paragraph(ui: &mut Ui, y: &mut f32, width: f32, value: &str, size: f32, color: Color) {
    let rect = ui
        .text(value)
        .pos(0., *y)
        .size(size)
        .no_baseline()
        .max_width(width)
        .multiline()
        .color(color)
        .draw();
    *y = rect.bottom() + GAP;
}

impl RenderPage {
    pub(super) fn render_view(&mut self, ui: &mut Ui, s: &mut SharedState) {
        let t = s.t;
        s.render_fader(ui, |ui| {
            let layout = layout::Layout::new(ui.content_rect());
            ui.fill_path(&layout.outer.rounded(0.012), semi_black(0.55));
            let r = layout.chart;
            let (name, subtitle) = self
                .selected
                .as_ref()
                .map(|v| (v.name.as_str(), v.subtitle.as_str()))
                .unwrap_or(("Choose a chart to render", "Pick from your chart library; display text can be set separately under Opening"));
            self.pick.build(ui, t, r, |ui, path| {
                ui.fill_path(&path, semi_black(0.30));
                ui.text(name)
                    .pos(r.x + 0.016, r.y + 0.012)
                    .size(0.41)
                    .no_baseline()
                    .max_width(r.w - 0.20)
                    .draw();
                ui.text(subtitle)
                    .pos(r.x + 0.016, r.y + 0.054)
                    .size(SMALL)
                    .no_baseline()
                    .max_width(r.w - 0.20)
                    .color(semi_white(0.65))
                    .draw();
                ui.text(if self.selected.is_some() { "Change" } else { "Choose" })
                    .pos(r.right() - 0.025, r.center().y)
                    .anchor(1., 0.5)
                    .no_baseline()
                    .size(BODY)
                    .draw();
            });
            let r = layout.replay;
            let selected = self.replay.is_some();
            let name = self.replay.as_ref().map_or("Auto play", |replay| replay.title.as_str());
            let clear_width = if selected { 0.12 } else { 0. };
            let pick = Rect::new(r.x, r.y, r.w - clear_width, r.h);
            self.pick_replay.build(ui, t, pick, |ui, path| {
                ui.fill_path(&path, semi_black(0.30));
                ui.text(if selected { "Change replay file" } else { "Choose replay file" })
                    .pos(pick.x + 0.016, pick.y + 0.012).size(0.37).no_baseline().max_width(pick.w - 0.032).draw();
                ui.text(name).pos(pick.x + 0.016, pick.y + 0.054).size(SMALL).no_baseline()
                    .max_width(pick.w - 0.032).color(semi_white(0.65)).draw();
            });
            if selected {
                let clear = Rect::new(pick.right() + 0.006, r.y, clear_width - 0.006, r.h);
                self.clear_replay.render_text(ui, clear, t, "Clear", SMALL, false);
            } else {
                self.clear_replay.invalidate();
            }
            if self.busy() {
                self.pick.invalidate();
                self.pick_replay.invalidate();
                self.clear_replay.invalidate();
            }
            let tab_count = settings::CATEGORIES.len();
            let tab_w = (layout.tabs.w - GAP * (tab_count - 1) as f32) / tab_count as f32;
            for (i, (tab, category)) in self.tabs.iter_mut().zip(settings::CATEGORIES).enumerate() {
                tab.render_text(
                    ui,
                    Rect::new(layout.tabs.x + i as f32 * (tab_w + GAP), layout.tabs.y, tab_w, layout.tabs.h),
                    t,
                    category.label(),
                    if tab_w < 0.21 { 0.27 } else { 0.34 },
                    self.category == category,
                );
            }
            for button in &mut self.fields {
                button.invalidate();
            }
            self.encoder_button.invalidate();
            let mut scroll = std::mem::take(&mut self.scroll);
            scroll.size((layout.settings.w, layout.settings.h));
            ui.scope(|ui| {
                ui.dx(layout.settings.x);
                ui.dy(layout.settings.y);
                scroll.render(ui, |ui| self.render_fields(ui, t, layout.settings.w));
            });
            self.scroll = scroll;
            ui.fill_path(&layout.status.rounded(0.006), semi_black(0.20));
            let mut status_scroll = std::mem::take(&mut self.status_scroll);
            status_scroll.size((layout.status.w - 0.024, layout.status.h - 0.016));
            ui.scope(|ui| {
                ui.dx(layout.status.x + 0.012);
                ui.dy(layout.status.y + 0.008);
                status_scroll.render(ui, |ui| self.render_status(ui, layout.status.w - 0.024));
            });
            self.status_scroll = status_scroll;
            self.start
                .render_text(ui, layout.footer[0], t, if self.busy() { "Cancel render" } else { "Start render" }, BODY, true);
            self.open.render_text(
                ui,
                layout.footer[1],
                t,
                if cfg!(target_os = "android") {
                    "Saved to Downloads"
                } else if cfg!(target_os = "ios") {
                    "View save location"
                } else {
                    "Open output folder"
                },
                BODY,
                false,
            );
            if cfg!(target_os = "android") {
                self.open.invalidate();
            }
        });
    }

    fn render_fields(&mut self, ui: &mut Ui, t: f32, width: f32) -> (f32, f32) {
        let mut y = 0.;
        let overview = self.category == Category::Overview;
        let count = settings::FIELDS.iter().filter(|f| overview || f.info().0 == self.category).count();
        paragraph(ui, &mut y, width, &format!("{}  /  {} items", self.category.label(), count), 0.40, WHITE);
        if self.busy() {
            paragraph(ui, &mut y, width, "Rendering with the current settings; you can edit them once it finishes or is cancelled.", SMALL, semi_white(0.65));
        } else if overview {
            paragraph(ui, &mut y, width, "All current parameters. Switch categories above to edit them.", SMALL, semi_white(0.65));
        } else if self.category == Category::Flow {
            paragraph(ui, &mut y, width, "Opening → gameplay intro → chart → gameplay outro → ending", SMALL, semi_white(0.65));
        } else if self.category == Category::Ending {
            paragraph(ui, &mut y, width, "Avatar, player info, and custom stats are only for the video.", SMALL, semi_white(0.65));
        }
        let columns = if width >= 1.35 { 2 } else { 1 };
        let column_w = (width - GAP * (columns - 1) as f32) / columns as f32;
        let mut col = 0;
        let mut row_height = 0f32;
        let mut row_body_height = 0f32;
        let mut last_category = None;
        let fields: Vec<_> = settings::FIELDS
            .iter()
            .copied()
            .filter(|field| overview || field.info().0 == self.category)
            .collect();
        for (index, &field) in fields.iter().enumerate() {
            let category = field.info().0;
            if overview && last_category != Some(category) {
                if col > 0 {
                    y += row_height + 0.008;
                    col = 0;
                    row_height = 0.;
                }
                y += GAP;
                paragraph(ui, &mut y, width, category.label(), 0.34, semi_white(0.8));
                last_category = Some(category);
            }
            if col == 0 {
                row_body_height = self.field_body_height(ui, column_w, field, overview);
                if columns == 2 {
                    if let Some(&next) = fields.get(index + 1).filter(|next| next.info().0 == category) {
                        row_body_height = row_body_height.max(self.field_body_height(ui, column_w, next, overview));
                    }
                }
            }
            let height = ui.scope(|ui| {
                ui.dx(col as f32 * (column_w + GAP));
                ui.dy(y);
                self.render_field(ui, t, column_w, field, overview, row_body_height)
            });
            row_height = row_height.max(height);
            col += 1;
            if col == columns {
                y += row_height + 0.008;
                col = 0;
                row_height = 0.;
            }
        }
        if col > 0 {
            y += row_height + 0.008;
        }
        if self.category == Category::Output {
            y += 0.015;
            paragraph(ui, &mut y, width, "Video encoder", BODY, WHITE);
            #[cfg(any(target_os = "windows", target_os = "android"))]
            {
                paragraph(ui, &mut y, width, &self.ffmpeg.description(), SMALL, semi_white(0.75));
                if let Some(label) = self.ffmpeg.button_label() {
                    self.encoder_button
                        .render_text(ui, Rect::new(0., y, width.min(0.7), 0.065), t, label, 0.33, false);
                    if self.busy() {
                        self.encoder_button.invalidate();
                    }
                    y += 0.08;
                }
            }
            #[cfg(not(any(target_os = "windows", target_os = "android")))]
            paragraph(
                ui,
                &mut y,
                width,
                if cfg!(target_os = "ios") {
                    "Use iOS system encoder"
                } else {
                    "Use system FFmpeg"
                },
                SMALL,
                semi_white(0.65),
            );
        }
        (width, y + 0.02)
    }

    fn field_value(&self, field: Field) -> String {
        if field == Field::ResourcePack {
            self.resource_packs
                .iter()
                .find(|choice| choice.selection == self.prefs.resource_pack)
                .map(|choice| choice.label.clone())
                .unwrap_or_else(|| "Resource pack unavailable; choose again".into())
        } else {
            settings::value(&self.prefs, field)
        }
    }

    fn field_body_height(&self, ui: &mut Ui, width: f32, field: Field, overview: bool) -> f32 {
        let (_, _, name, help) = field.info();
        let control_w = (width * 0.43).min(0.5);
        let label_w = width - control_w - 0.035;
        let label_h = ui.text(name).size(BODY).no_baseline().max_width(label_w).multiline().measure().h;
        let help_text = if overview { "" } else { help };
        let help_h = if help_text.is_empty() {
            0.
        } else {
            ui.text(help_text).size(SMALL).no_baseline().max_width(label_w).multiline().measure().h + 0.007
        };
        let value_h = if overview {
            ui.text(self.field_value(field))
                .size(0.31)
                .no_baseline()
                .max_width(control_w - 0.02)
                .multiline()
                .measure()
                .h
        } else {
            0.
        };
        (label_h + help_h + 0.026).max(value_h + 0.026).max(0.082)
    }

    fn render_field(&mut self, ui: &mut Ui, t: f32, width: f32, field: Field, overview: bool, height: f32) -> f32 {
        let (_, kind, name, help) = field.info();
        let enabled = settings::enabled(&self.prefs, field) && match field {
            Field::PassRate => self.has_ppr_replay(),
            Field::LifeColor => self.replay.is_some(),
            _ => true,
        };
        let value = self.field_value(field);
        let control_w = (width * 0.43).min(0.5);
        let label_w = width - control_w - 0.035;
        let label_h = ui.text(name).size(BODY).no_baseline().max_width(label_w).multiline().measure().h;
        let help_text = if overview { "" } else { help };
        let row = Rect::new(0., 0., width, height);
        ui.fill_path(&row.rounded(0.006), semi_black(0.22));
        let alpha = if enabled { 1. } else { 0.45 };
        ui.text(name)
            .pos(0.012, 0.012)
            .size(BODY)
            .no_baseline()
            .max_width(label_w)
            .multiline()
            .color(semi_white(alpha))
            .draw();
        if !help_text.is_empty() {
            ui.text(help_text)
                .pos(0.012, 0.019 + label_h)
                .size(SMALL)
                .no_baseline()
                .max_width(label_w)
                .multiline()
                .color(semi_white(0.57 * alpha))
                .draw();
        }
        let control = Rect::new(width - control_w - 0.01, height / 2. - 0.029, control_w, 0.058);
        if overview {
            ui.text(&value)
                .pos(control.x + 0.01, height / 2.)
                .anchor(0., 0.5)
                .no_baseline()
                .size(0.31)
                .max_width(control.w - 0.02)
                .multiline()
                .color(semi_white(0.8 * alpha))
                .draw();
        } else if matches!(field, Field::Resolution | Field::ResourcePack) {
            if self.busy() {
                ui.text(&value)
                    .pos(control.x, control.y)
                    .size(0.31)
                    .no_baseline()
                    .max_width(control.w)
                    .draw();
            } else {
                if field == Field::Resolution {
                    self.resolution_selector.render_control(ui, control, t, Some(&value));
                } else {
                    self.resource_pack_selector.render(ui, control, t);
                }
            }
        } else {
            let busy = self.busy();
            let button = &mut self.fields[field as usize];
            let caption = if kind == Kind::Folder { "Change folder" } else { &value };
            let chosen = kind == Kind::Toggle && value == "On";
            ui.alpha(if busy { 0.5 } else { alpha }, |ui| button.render_text(ui, control, t, caption, 0.34, chosen));
            if !enabled || busy {
                button.invalidate();
            }
        }
        let mut end = height + 0.005;
        if matches!(field, Field::Directory | Field::ResourcePack) && !overview {
            paragraph(ui, &mut end, width - 0.015, &value, SMALL, semi_white(0.60));
        }
        end
    }

    fn render_status(&mut self, ui: &mut Ui, width: f32) -> (f32, f32) {
        let mut y = 0.;
        match &self.job {
            Job::Idle => paragraph(ui, &mut y, width, "Choose a chart and visual preset to start exporting. Video renders at a fixed frame rate and plays no audio.", SMALL, semi_white(0.65)),
            Job::Loading(_) => paragraph(ui, &mut y, width, "Loading chart and building the video audio track…", BODY, WHITE),
            Job::Rendering { renderer, started } => {
                let (frame, total) = renderer.progress();
                let p = if total > 0 { frame as f32 / total as f32 } else { 0. }.clamp(0., 1.);
                let elapsed = started.elapsed().as_secs_f64();
                let eta = if frame > 0 {
                    fmt_duration(elapsed / frame as f64 * total.saturating_sub(frame) as f64)
                } else {
                    "Calculating".into()
                };
                paragraph(
                    ui,
                    &mut y,
                    width,
                    &format!("{}   {:.1}%   {frame}/{total} frames   about {eta} left", renderer.stage().map_or("Rendering", |stage| stage.label()), p * 100.),
                    SMALL,
                    WHITE,
                );
                let bar = Rect::new(0., y, width, 0.008);
                ui.fill_rect(bar, semi_white(0.15));
                if p > 0. {
                    ui.fill_rect(Rect::new(0., y, width * p, bar.h), WHITE);
                }
                y += 0.02;
            }
            Job::Done { path, frames, secs } => {
                paragraph(ui, &mut y, width, &format!("Rendered {frames} frames in {}", fmt_duration(*secs)), SMALL, WHITE);
                paragraph(ui, &mut y, width, path, SMALL, semi_white(0.65));
            }
            Job::Failed(err) => paragraph(ui, &mut y, width, &format!("Render failed: {err}"), SMALL, Color::new(1., 0.6, 0.55, 1.)),
        }
        (width, y + 0.005)
    }
}

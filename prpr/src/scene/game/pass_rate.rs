use super::L10N_LOCAL;
use crate::{
    config::Config,
    ext::RectExt,
    judge::Judgement,
    pass_rate::{add_node, move_node, Attempt, PassRate, Segment},
    practice::base::{draw_pause_buttons, pause_buttons, Marker, Timeline},
    time::TimeManager,
    ui::{DRectButton, RectButton, Ui},
};
use macroquad::prelude::*;
use std::path::PathBuf;

pub(super) struct Session {
    pub data: Option<PassRate>,
    writer: Option<PathBuf>,
    attempt: Option<Attempt>,
}

impl Session {
    pub fn new(config: &Config, record: bool) -> Self {
        let path = config.pass_rate_path.as_ref();
        let data = path.and_then(|path| match PassRate::load(path) {
            Ok(data) => data,
            Err(err) => {
                tracing::warn!(?err, "could not load segment pass rates");
                None
            }
        });
        let writer = path.filter(|_| record && !config.autoplay()).cloned();
        Self { data, writer, attempt: None }
    }

    pub fn recording(&self) -> bool {
        self.attempt.is_some()
    }

    pub fn begin(&mut self) {
        self.attempt = (self.writer.is_some() && self.data.is_some()).then(Attempt::default);
    }

    pub fn advance(&mut self, time: f64) {
        if let Some(attempt) = &mut self.attempt {
            attempt.advance(time);
        }
    }

    pub fn start_at(&mut self, time: f64) {
        if let Some(attempt) = &mut self.attempt {
            attempt.start_at(time);
        }
    }

    pub fn mark(&mut self, time: f64, grade: Judgement) {
        let (Some(data), Some(attempt)) = (&self.data, &mut self.attempt) else {
            return;
        };
        let state = match grade {
            Judgement::Perfect | Judgement::PerfectPlus => 0,
            Judgement::Bad | Judgement::Miss => 2,
            _ => 1,
        };
        attempt.mark(data.index(time), state);
    }

    pub fn finish(&mut self) {
        if let (Some(attempt), Some(path), Some(data)) = (self.attempt.take(), &self.writer, &mut self.data) {
            if attempt.finish(data) {
                if let Err(err) = data.save(path) {
                    tracing::warn!(?err, "could not save segment pass rates");
                    crate::scene::show_error(err);
                }
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.finish();
    }
}

fn rates(segment: Segment) -> Option<(String, String)> {
    let fc = format!("{:.1}%", segment.fc_rate?);
    let ap = format!("{:.1}%", segment.ap_rate?);
    Some((tl!("pass-rate-fc", "rate" => fc), tl!("pass-rate-ap", "rate" => ap)))
}

pub(super) fn draw_hud(ui: &mut Ui, segment: Segment, pause: Rect, color: Color) {
    let (fc, ap) = rates(segment).unwrap_or_else(|| {
        let unavailable = tl!("pass-rate-empty");
        (tl!("pass-rate-fc", "rate" => unavailable.as_ref()), tl!("pass-rate-ap", "rate" => unavailable.as_ref()))
    });
    for (i, text) in [fc, ap].into_iter().enumerate() {
        ui.text(text)
            .pos(pause.x, pause.bottom() + 0.018 + i as f32 * 0.043)
            .size(0.4)
            .color(Color { a: color.a * 0.7, ..color })
            .draw_using(&crate::core::PGR_FONT);
    }
}

pub(super) enum Action {
    None,
    Exit,
    Save,
    Restart,
    Preview,
}

enum Drag {
    Scrub,
    Node { index: usize, start_x: f32, before: Vec<f64> },
}

pub(super) struct Editor {
    duration: f64,
    nodes: Vec<f64>,
    undo: Vec<Vec<f64>>,
    selected: Option<usize>,
    region: usize,
    cursor: f64,
    pub playing: bool,
    drag: Option<(u64, Drag)>,
    timeline: Rect,
    edges: [Rect; 2],
    playback: [RectButton; 3],
    buttons: [DRectButton; 4],
}

impl Editor {
    pub fn new(duration: f64, data: Option<&PassRate>) -> Self {
        let duration = duration.max(0.001);
        let nodes = data
            .filter(|data| (data.duration - duration).abs() <= 0.001)
            .map_or_else(Vec::new, |data| data.nodes.clone());
        Self {
            duration,
            nodes,
            undo: Vec::new(),
            selected: None,
            region: 0,
            cursor: 0.,
            playing: false,
            drag: None,
            timeline: Rect::default(),
            edges: [Rect::default(); 2],
            playback: std::array::from_fn(|_| RectButton::new()),
            buttons: std::array::from_fn(|_| DRectButton::new().with_radius(0.009)),
        }
    }

    pub fn time(&self) -> f64 {
        self.cursor
    }

    pub fn seek_preview(&mut self, time: f64) {
        self.cursor = time.clamp(0., self.duration);
        self.region = self.nodes.partition_point(|node| *node <= self.cursor);
    }

    pub fn preview_ended(&self) -> bool {
        self.cursor >= self.duration - 0.03
    }

    pub fn suspend(&mut self) {
        self.playing = false;
        if let Some((_, Drag::Node { index, before, .. })) = self.drag.take() {
            self.nodes = before;
            self.seek_preview(self.nodes[index]);
        }
        for button in &mut self.playback {
            button.cancel();
        }
    }

    pub fn save(&self, session: &mut Session, config: &Config) -> anyhow::Result<()> {
        let path = config
            .pass_rate_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No PassRate storage path"))?;
        if session
            .data
            .as_ref()
            .is_some_and(|data| data.nodes == self.nodes && (data.duration - self.duration).abs() <= 0.001)
        {
            return Ok(());
        }
        let data = PassRate::new(self.duration, self.nodes.clone());
        data.save(path)?;
        session.data = Some(data);
        Ok(())
    }

    fn remember(&mut self, before: Vec<f64>) {
        if before != self.nodes {
            self.undo.push(before);
        }
    }

    fn scrub_time(&self, x: f32) -> f64 {
        f64::from((x - self.timeline.x) / self.timeline.w).clamp(0., 1.) * self.duration
    }

    pub fn touch(&mut self, touch: &Touch, tm: &TimeManager) -> Action {
        let t = tm.real_time() as f32;
        let x = touch.position.x;
        if let Some((id, drag)) = &self.drag {
            if touch.id != *id {
                return Action::None;
            }
            let ended = matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled);
            if touch.phase != TouchPhase::Cancelled {
                match drag {
                    Drag::Scrub => self.seek_preview(self.scrub_time(x)),
                    Drag::Node { index, start_x, before } => {
                        let index = *index;
                        let time = before[index] + f64::from((x - *start_x) / self.timeline.w) * self.duration;
                        self.nodes[index] = move_node(&self.nodes, self.duration, index, time);
                        self.seek_preview(self.nodes[index]);
                    }
                }
            }
            if ended {
                if let Some((_, Drag::Node { index, before, .. })) = self.drag.take() {
                    if touch.phase == TouchPhase::Cancelled {
                        self.nodes = before;
                        self.seek_preview(self.nodes[index]);
                    } else {
                        self.remember(before);
                    }
                }
            }
            return Action::None;
        }
        if touch.phase == TouchPhase::Started && self.timeline.w > 0. {
            if let Some(edge) = self.edges.iter().position(|rect| rect.contains(touch.position)) {
                self.playing = false;
                self.selected = None;
                self.seek_preview(if edge == 0 { 0. } else { self.duration });
                return Action::None;
            }
            if self.timeline.feather(0.015).contains(touch.position) {
                self.playing = false;
                let time = self.scrub_time(x);
                self.selected = self
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| (*node - time).abs() / self.duration * f64::from(self.timeline.w) <= 0.03)
                    .min_by(|(_, a), (_, b)| (*a - time).abs().total_cmp(&(*b - time).abs()))
                    .map(|(i, _)| i);
                let drag = if let Some(index) = self.selected {
                    self.seek_preview(self.nodes[index]);
                    Drag::Node { index, start_x: x, before: self.nodes.clone() }
                } else {
                    self.seek_preview(time);
                    Drag::Scrub
                };
                self.drag = Some((touch.id, drag));
                return Action::None;
            }
        }
        for (button, action) in self.playback.iter_mut().zip([Action::Exit, Action::Restart, Action::Preview]) {
            if button.touch(touch) {
                crate::ui::button_hit();
                return action;
            }
        }
        if let Some((index, time)) = add_node(&self.nodes, self.duration) {
            if self.buttons[0].touch(touch, t) {
                self.playing = false;
                let before = self.nodes.clone();
                self.nodes.insert(index, time);
                self.remember(before);
                self.selected = None;
                self.cursor = time;
                self.region = index + 1;
            }
        }
        if self.selected.is_some() && self.buttons[1].touch(touch, t) {
            self.playing = false;
            if let Some(index) = self.selected.take() {
                let before = self.nodes.clone();
                self.nodes.remove(index);
                self.remember(before);
                self.region = index;
            }
        }
        if !self.undo.is_empty() && self.buttons[2].touch(touch, t) {
            self.playing = false;
            if let Some(before) = self.undo.pop() {
                self.nodes = before;
                self.selected = None;
                self.region = self.nodes.partition_point(|node| *node <= self.cursor);
            }
        }
        if self.buttons[3].touch(touch, t) {
            return Action::Save;
        }
        Action::None
    }

    fn button_rect(index: usize) -> Rect {
        Rect::new(-0.44 + index as f32 * 0.225, 0.354, 0.205, 0.064)
    }

    fn layout_scale(ui: &Ui) -> f32 {
        (ui.top / 0.47).min(1.)
    }

    pub fn render(&mut self, ui: &mut Ui, t: f32, data: Option<&PassRate>, icons: [Texture2D; 3]) {
        ui.fill_rect(ui.screen_rect(), crate::ext::semi_black(0.6));
        let scale = Self::layout_scale(ui);
        ui.with(crate::core::Matrix::new_scaling(scale), |ui| {
            let playback = pause_buttons(-0.30);
            draw_pause_buttons(ui, playback, icons, [WHITE; 3], true, self.playing);
            for (button, rect) in self.playback.iter_mut().zip(playback) {
                button.set(ui, rect);
            }

            let timeline = Timeline::new(0.06, 0., self.duration);
            self.timeline = ui.rect_to_global(timeline.rect);
            timeline.draw(ui, 0., self.duration);
            let tracks = data.filter(|data| data.nodes == self.nodes && (data.duration - self.duration).abs() <= 0.001);
            let mut start = 0.;
            let mut compact_selection = false;
            for (index, end) in self.nodes.iter().copied().chain(std::iter::once(self.duration)).enumerate() {
                let (left, right) = (timeline.x(start), timeline.x(end));
                let width = right - left;
                if width >= 0.125 {
                    let x = (left + right) * 0.5;
                    let y = timeline.rect.center().y;
                    if let Some((fc, ap)) = tracks.and_then(|data| {
                        let segment = data.segments[index];
                        segment.fc_rate.zip(segment.ap_rate)
                    }) {
                        for (label, dy) in [(format!("FC {fc:.1}%"), -0.027), (format!("AP {ap:.1}%"), 0.027)] {
                            ui.text(label).pos(x, y + dy).anchor(0.5, 0.5).no_baseline().size(0.43).max_width(width - 0.025).color(BLACK).draw();
                        }
                    } else {
                        ui.text(tl!("pass-rate-empty"))
                            .pos(x, y).anchor(0.5, 0.5).no_baseline().size(0.36).max_width(width - 0.025).color(DARKGRAY).draw();
                    }
                } else if index == self.region {
                    compact_selection = true;
                }
                start = end;
            }

            self.edges = [timeline.draw_marker(ui, 0., Marker::Start), timeline.draw_marker(ui, self.duration, Marker::End)]
                .map(|rect| ui.rect_to_global(rect));
            timeline.draw_marker(ui, self.cursor, Marker::Playhead);
            for (index, &time) in self.nodes.iter().enumerate() {
                let x = timeline.x(time);
                let y = timeline.rect.center().y;
                if self.selected == Some(index) {
                    ui.fill_circle(x, y, Timeline::MARKER_RADIUS + 0.004, BLACK);
                }
                timeline.draw_marker(ui, time, Marker::Playhead);
                ui.text((index + 1).to_string()).pos(x, y).anchor(0.5, 0.5).no_baseline().size(0.51).color(BLACK).draw();
            }
            timeline.draw_current_time(ui, self.cursor);
            timeline.draw_range_times(ui, 0., self.duration, [false; 2]);

            let buttons = [
                (tl!("pass-rate-add"), add_node(&self.nodes, self.duration).is_some()),
                (tl!("pass-rate-delete"), self.selected.is_some()),
                (tl!("pass-rate-undo"), !self.undo.is_empty()),
                (tl!("offset-save"), true),
            ];
            for (index, (label, enabled)) in buttons.into_iter().enumerate() {
                ui.alpha(if enabled { 1. } else { 0.38 }, |ui| {
                    self.buttons[index].render_text(ui, Self::button_rect(index), t, label, 0.48, true);
                });
                if !enabled {
                    self.buttons[index].invalidate();
                }
            }
            if compact_selection {
                let selection = tracks
                    .and_then(|data| rates(data.segments[self.region]))
                    .map_or_else(|| tl!("pass-rate-empty").into_owned(), |(fc, ap)| format!("{fc}    {ap}"));
                ui.text(tl!("pass-rate-region", "number" => self.region + 1, "rates" => selection))
                    .pos(0., 0.451).anchor(0.5, 0.5).no_baseline().size(0.35).max_width(1.4).draw();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_exit_and_drop_only_persist_each_attempt_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chart.passrate");
        PassRate::new(25., vec![5., 10.]).save(&path).unwrap();
        let mut config = Config::default();
        config.pass_rate_path = Some(path.clone());
        let mut session = Session::new(&config, true);
        session.begin();
        session.advance(4.);
        session.mark(3., Judgement::Good);
        session.finish();
        session.advance(7.);
        session.finish();
        session.begin();
        session.start_at(5.);
        session.advance(12.);
        session.mark(8., Judgement::Miss);
        drop(session);
        let data = PassRate::load(&path).unwrap().unwrap();
        assert_eq!(data.segments.iter().map(|s| s.attempts).collect::<Vec<_>>(), [1, 1, 1]);
        assert_eq!(data.segments[0].fc_rate, Some(100.));
        assert_eq!(data.segments[0].ap_rate, Some(0.));
        assert_eq!(data.segments[1].fc_rate, Some(0.));
        assert_eq!(data.segments[2].ap_rate, Some(100.));
        let mut editor = Editor::new(25., Some(&data));
        let mut preview = Session::new(&config, false);
        editor.save(&mut preview, &config).unwrap();
        assert_eq!(PassRate::load(&path).unwrap().unwrap().segments[0].attempts, 1);
        editor.nodes[0] = 6.;
        editor.save(&mut preview, &config).unwrap();
        let reset = PassRate::load(&path).unwrap().unwrap();
        assert_eq!(reset.nodes, [6., 10.]);
        assert!(reset
            .segments
            .iter()
            .all(|s| s.attempts == 0 && s.fc_rate.is_none() && s.ap_rate.is_none()));
    }

    #[test]
    #[ignore = "requires desktop OpenGL"]
    fn pass_rate_editor_controls() {
        std::env::set_current_dir(PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap()).unwrap();
        macroquad::Window::from_config(
            Conf {
                window_width: 960,
                window_height: 540,
                headless: true,
                ..Default::default()
            },
            async {
                let font = crate::ui::FontArc::try_from_vec(std::fs::read("assets/harmonyos.ttf").unwrap()).unwrap();
                let mut painter = crate::ui::TextPainter::new(font, None);
                crate::ui::set_multilingual_fallback(crate::ui::FontArc::try_from_vec(std::fs::read("assets/font.ttf").unwrap()).unwrap());
                let icons = ["back", "retry", "resume"].map(|name| {
                    Texture2D::from_file_with_format(&std::fs::read(format!("assets/{name}.png")).unwrap(), Some(ImageFormat::Png))
                });
                let mut data = PassRate::new(12., vec![3.]);
                data.segments[0].fc_rate = Some(75.);
                data.segments[0].ap_rate = Some(50.);
                let mut editor = Editor::new(12., Some(&data));
                let tm = TimeManager::default();
                let render = |editor: &mut Editor, painter: &mut crate::ui::TextPainter| {
                    let mut ui = Ui::new(painter, Some((0, 0, 960, 540)));
                    set_camera(&ui.camera());
                    clear_background(Color::from_rgba(76, 128, 126, 255));
                    editor.render(&mut ui, 0., Some(&data), icons);
                };
                let touch = |editor: &mut Editor, position, phase| {
                    editor.touch(
                        &Touch {
                            id: 1,
                            position,
                            phase,
                            time: 0.,
                        },
                        &tm,
                    )
                };
                let click = |editor: &mut Editor, position| {
                    touch(editor, position, TouchPhase::Started);
                    touch(editor, position, TouchPhase::Ended)
                };
                render(&mut editor, &mut painter);
                unsafe { get_internal_gl() }.flush();
                get_screen_data().export_png("target/pass-rate-editor-qa.png");
                let control = |index| Editor::button_rect(index).center();
                click(&mut editor, control(1));
                assert_eq!(editor.nodes, [3.]); // Delete is disabled before selection.
                click(&mut editor, control(0));
                assert_eq!(editor.nodes, [3., 4.]);
                let r = editor.timeline;
                let point = |time: f32| vec2(r.x + time / 12. * r.w, r.center().y);
                touch(&mut editor, point(4.), TouchPhase::Started);
                touch(&mut editor, point(2.), TouchPhase::Moved);
                touch(&mut editor, point(2.), TouchPhase::Ended);
                assert_eq!(editor.nodes, [3., 4.]);
                touch(&mut editor, point(4.), TouchPhase::Started);
                touch(&mut editor, point(6.), TouchPhase::Moved);
                touch(&mut editor, point(6.), TouchPhase::Ended);
                assert!((editor.nodes[1] - 6.).abs() < 1e-5);
                render(&mut editor, &mut painter);
                click(&mut editor, control(1));
                assert_eq!(editor.nodes, [3.]);
                click(&mut editor, control(2));
                assert_eq!(editor.nodes.len(), 2);
                touch(&mut editor, point(8.), TouchPhase::Started);
                touch(&mut editor, point(9.), TouchPhase::Moved);
                touch(&mut editor, point(10.), TouchPhase::Ended);
                assert!((editor.time() - 10.).abs() < 1e-5);
                let [back, restart, preview] = pause_buttons(-0.30);
                assert!(matches!(click(&mut editor, back.center()), Action::Exit));
                assert!(matches!(click(&mut editor, restart.center()), Action::Restart));
                assert!(matches!(click(&mut editor, preview.center()), Action::Preview));
                render(&mut editor, &mut painter);
                assert!(matches!(click(&mut editor, control(3)), Action::Save));
            },
        );
    }
}

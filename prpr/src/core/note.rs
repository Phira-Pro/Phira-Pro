use super::{chart::ChartSettings, BpmList, CtrlObject, JudgeLine, Matrix, Object, Point, Resource};
use crate::extensions::HoldBodyLayout;
pub use crate::{
    judge::{HitSound, JudgeStatus},
    parse::RPE_HEIGHT,
};
use macroquad::prelude::*;

const HOLD_PARTICLE_INTERVAL: f64 = 0.15;
pub const FADEOUT_TIME: f64 = 0.16;
#[cfg(all(test, target_os = "windows"))]
#[path = "note/hold_rendering_tests.rs"]
mod hold_rendering_tests;
const BAD_TIME: f64 = 0.5;

fn note_head_base(height: f64, line_height: f64, speed: f64, aspect: f32, holding: bool) -> f32 {
    if holding {
        0.
    } else {
        ((height - line_height) / aspect as f64 * speed) as f32
    }
}

#[cfg(test)]
mod debug_geometry_tests {
    use super::*;
    use crate::core::{AnimFloat, Keyframe};

    #[test]
    fn head_tracks_scroll_and_stays_on_line_after_hold_start() {
        assert_eq!(super::note_head_base(4., 2., 3., 2., false), 3.);
        assert_eq!(super::note_head_base(4., 3., 3., 2., false), 1.5);
        assert_eq!(super::note_head_base(4., 2., -3., 2., false), -3.);
        assert_eq!(super::note_head_base(4., 5., 3., 2., true), 0.);
    }

    #[test]
    fn zero_speed_notes_evaluate_distance_controls_at_a_finite_fixed_position() {
        let mut note = Note {
            object: Object::default(),
            kind: NoteKind::Click,
            hitsound: HitSound::Click,
            time: 1.,
            height: 4.,
            speed: 0.,
            color: WHITE,
            fx_color: None,
            judge_area: 1.,
            hold_body_speed: None,
            above: true,
            multiple_hint: false,
            fake: false,
            judge: JudgeStatus::NotJudged,
        };
        let curve = AnimFloat::new(vec![Keyframe::new(0., 1., 2), Keyframe::new(100., 2., 2)]);
        let mut controls = CtrlObject {
            alpha: curve.clone(),
            size: curve.clone(),
            pos: curve.clone(),
            y: curve.clone(),
            skew: curve,
        };
        for speed in [0., -0.] {
            note.speed = speed;
            for line_height in [-100., 0., 100.] {
                note.init_ctrl_obj(&mut controls, line_height);
                for track in [&controls.alpha, &controls.size, &controls.pos, &controls.y, &controls.skew] {
                    assert_eq!(track.time, 0.);
                    assert_eq!(track.now(), 1.);
                }
            }
        }
        note.object.translation.1 = AnimFloat::fixed(0.2);
        note.init_ctrl_obj(&mut controls, 100.);
        assert!((controls.alpha.time - 90.).abs() < 0.001);
        note.speed = 2.;
        note.init_ctrl_obj(&mut controls, 2.);
        assert!((controls.alpha.time - 945.).abs() < 0.001, "nonzero speed keeps its original distance semantics");
    }
}

#[derive(Clone, Debug)]
pub enum NoteKind {
    Click,
    Hold { end_time: f64, end_height: f64 },
    Flick,
    Drag,
}

impl NoteKind {
    pub fn order(&self) -> i8 {
        match self {
            Self::Hold { .. } => 0,
            Self::Drag => 1,
            Self::Click => 2,
            Self::Flick => 3,
        }
    }
}

pub struct Note {
    pub object: Object,
    pub kind: NoteKind,
    pub hitsound: HitSound,
    pub time: f64,
    pub height: f64,
    pub speed: f64,
    pub color: Color,
    pub fx_color: Option<Color>,
    pub judge_area: f32,
    /// Optional body speed, independent of head scrolling (official PGR holds).
    /// None retains the native RPE integrated-tail behavior.
    pub hold_body_speed: Option<f64>,

    /// From the other side of the line
    pub above: bool,
    pub multiple_hint: bool,
    pub fake: bool,
    pub judge: JudgeStatus,
}

pub struct RenderConfig<'a> {
    pub settings: &'a ChartSettings,
    pub ctrl_obj: &'a mut CtrlObject,
    pub line_height: f64,
    pub appear_before: f64,
    pub draw_below: bool,
    pub incline_sin: f32,
}

#[allow(clippy::too_many_arguments)]
fn draw_tex(res: &Resource, texture: Texture2D, order: i8, x: f32, y: f32, color: Color, mut params: DrawTextureParams, clip: bool) {
    let Vec2 { x: w, y: h } = params.dest_size.unwrap();
    if h < 0. {
        return;
    }
    let mut p = [Point::new(x, y), Point::new(x + w, y), Point::new(x + w, y + h), Point::new(x, y + h)];
    if clip {
        if y + h <= 0. {
            return;
        }
        if y <= 0. {
            let r = -y / (y + h);
            p[0].y = 0.;
            p[1].y = 0.;
            let mut source = params.source.unwrap_or_else(|| Rect::new(0., 0., 1., 1.));
            source.y += source.h * r;
            params.source = Some(source);
        }
    }
    params.flip_y = true;
    draw_tex_pts(res, texture, order, p, color, params);
}
fn draw_tex_pts(res: &Resource, texture: Texture2D, order: i8, p: [Point; 4], color: Color, params: DrawTextureParams) {
    let mut p = p.map(|it| res.world_to_screen(it));
    let visible = p.map(|point| {
        if res.config.practice_active {
            let ui = res
                .config
                .practice
                .view
                .chart_to_screen(vec2(if res.config.flip_x() { -point.x } else { point.x }, -point.y));
            Point::new(ui.x, ui.y)
        } else {
            point
        }
    });
    if !res.projected_chart
        && (visible[0].x.min(visible[1].x.min(visible[2].x.min(visible[3].x))) > 1.
            || visible[0].x.max(visible[1].x.max(visible[2].x.max(visible[3].x))) < -1.
            || visible[0].y.min(visible[1].y.min(visible[2].y.min(visible[3].y))) > 1.
            || visible[0].y.max(visible[1].y.max(visible[2].y.max(visible[3].y))) < -1.)
    {
        return;
    }
    let Rect { x: sx, y: sy, w: sw, h: sh } = params.source.unwrap_or(Rect { x: 0., y: 0., w: 1., h: 1. });

    if params.flip_x {
        p.swap(0, 1);
        p.swap(2, 3);
    }
    if params.flip_y {
        p.swap(0, 3);
        p.swap(1, 2);
    }

    #[rustfmt::skip]
    let vertices = [
        Vertex::new(p[0].x, p[0].y, 0., sx     , sy     , color),
        Vertex::new(p[1].x, p[1].y, 0., sx + sw, sy     , color),
        Vertex::new(p[2].x, p[2].y, 0., sx + sw, sy + sh, color),
        Vertex::new(p[3].x, p[3].y, 0., sx     , sy + sh, color),
    ];
    res.note_buffer
        .borrow_mut()
        .push((order, texture.raw_miniquad_texture_handle().gl_internal_id()), vertices);
}

fn draw_center(res: &Resource, tex: Texture2D, order: i8, scale: f32, color: Color) {
    let hf = vec2(scale, tex.height() * scale / tex.width());
    draw_tex(
        res,
        tex,
        order,
        -hf.x,
        -hf.y,
        color,
        DrawTextureParams {
            dest_size: Some(hf * 2.),
            ..Default::default()
        },
        false,
    );
}

impl Note {
    fn hold_tail_height(&self, res: &Resource, visual_speed: f64, head: f64, integrated_tail: f64) -> f64 {
        let end = match self.kind {
            NoteKind::Hold { end_time, .. } => end_time,
            _ => self.time,
        };
        super::hold_body::tail_height(
            head,
            self.time,
            end,
            res.time,
            self.hold_body_speed.map(|v| v / res.aspect_ratio as f64 * visual_speed),
            integrated_tail,
            res.config.legacy_hold_rendering,
        )
    }
    pub fn rotation(&self, line: &JudgeLine) -> f32 {
        line.object.rotation.now() + if self.above { 0. } else { 180. }
    }

    pub fn plain(&self) -> bool {
        !self.fake && !matches!(self.kind, NoteKind::Hold { .. }) && self.object.translation.1.keyframes.len() <= 1
        // && self.ctrl_obj.is_default()
    }

    pub fn update(&mut self, res: &mut Resource, parent_rot: f32, parent_tr: &Matrix, ctrl_obj: &mut CtrlObject, line_height: f64) {
        self.object.set_time(res.time);
        if let Some(color) = if let JudgeStatus::Hold(perfect, at, _, _, _, grade) = &mut self.judge {
            if res.time > *at {
                *at += HOLD_PARTICLE_INTERVAL / res.config.speed as f64;
                Some(self.fx_color.unwrap_or_else(|| {
                    if *perfect {
                        res.config.judge_grading.color(*grade as usize, res.res_pack.info.fx_perfect())
                    } else {
                        res.config.judge_grading.color(*grade as usize, res.res_pack.info.fx_good())
                    }
                }))
            } else {
                None
            }
        } else {
            None
        } {
            self.init_ctrl_obj(ctrl_obj, line_height);
            res.with_model(parent_tr * self.now_transform(res, ctrl_obj, 0., 0.), |res| {
                res.emit_at_origin(parent_rot + if self.above { 0. } else { 180. }, color)
            });
        }
    }

    pub fn dead(&self) -> bool {
        (!matches!(self.kind, NoteKind::Hold { .. }) || matches!(self.judge, JudgeStatus::Judged)) && self.object.dead()
        // && self.ctrl_obj.dead()
    }

    fn init_ctrl_obj(&self, ctrl_obj: &mut CtrlObject, line_height: f64) {
        let offset = self.object.translation.1.now() as f64;
        // A zero-speed note is fixed to its line: its scroll distance is zero.
        // In particular, the usual 0 / 0 offset must not poison all controls.
        let distance = if self.speed == 0. {
            offset
        } else {
            self.height - line_height + offset / self.speed
        };
        ctrl_obj.set_height(distance * RPE_HEIGHT as f64 / 2.);
    }

    fn visual_speed(&self, res: &Resource, ctrl_obj: &CtrlObject) -> f64 {
        self.speed * res.config.flow_speed as f64 * ctrl_obj.y.now_opt().unwrap_or(1.) as f64
    }

    /// Debug overlays share scrolling, controls, incline and hold-head anchoring
    /// with rendering; Object::now alone leaves the overlay on the judge line.
    pub fn debug_transform(&self, res: &Resource, ctrl_obj: &mut CtrlObject, line_height: f64, incline_sin: f32) -> (Matrix, f64) {
        self.init_ctrl_obj(ctrl_obj, line_height);
        let speed = self.visual_speed(res, ctrl_obj);
        let base =
            note_head_base(self.height, line_height, speed, res.aspect_ratio, matches!(self.kind, NoteKind::Hold { .. }) && res.time >= self.time);
        (self.now_transform(res, ctrl_obj, base, incline_sin), speed)
    }

    pub fn now_transform(&self, res: &Resource, ctrl_obj: &CtrlObject, base: f32, incline_sin: f32) -> Matrix {
        let incline_val = 1. - incline_sin * (base * res.aspect_ratio + self.object.translation.1.now()) * RPE_HEIGHT / 2. / 360.;
        let mut tr = self.object.now_translation(res);
        tr.x *= if matches!(self.kind, NoteKind::Hold { .. }) {
            1.
        } else {
            incline_val * ctrl_obj.pos.now_opt().unwrap_or(1.)
        };
        tr.y += base;
        let mut scale = self.object.scale.now_with_def(1.0, 1.0);
        scale.x *= ctrl_obj.size.now_opt().unwrap_or(1.0);
        if res.info.note_uniform_scale {
            scale.y *= ctrl_obj.size.now_opt().unwrap_or(1.0);
        } else {
            scale.y = 1.0;
        };
        let mut shear = Matrix::identity();
        if !matches!(self.kind, NoteKind::Hold { .. }) {
            // RPEN skew is positionX * distanceControl (degrees), not a line rotation.
            let slope = (self.object.translation.0.now() * 675. * ctrl_obj.skew.now_opt().unwrap_or(0.))
                .to_radians()
                .tan()
                * if self.above { -1. } else { 1. };
            shear[(0, 1)] = if scale.x.abs() > 1e-9 { slope * scale.y / scale.x } else { 0. };
        }
        self.object.now_rotation().append_nonuniform_scaling(&scale).append_translation(&tr) * shear
    }

    pub fn render(&self, res: &mut Resource, config: &mut RenderConfig, bpm_list: &mut BpmList) {
        let is_hold = matches!(self.kind, NoteKind::Hold { .. });
        if matches!(self.judge, JudgeStatus::Judged) && !is_hold {
            return;
        }
        // 已经过去的普通音符直接返回，省掉后面几十行的无谓计算（高物量谱面下这是主要开销）。
        if !config.draw_below && !is_hold && (res.time - FADEOUT_TIME >= self.time || (self.fake && res.time >= self.time)) {
            return;
        }
        if config.appear_before.is_finite() {
            // TODO optimize
            let beat = bpm_list.beat(self.time);
            let time = bpm_list.time_beats(beat - config.appear_before);
            if time > res.time {
                return;
            }
        }
        let scale = (if res.config.double_hint && self.multiple_hint {
            res.res_pack.note_style_mh.click.width() / res.res_pack.note_style.click.width()
        } else {
            1.0
        }) * res.note_width;
        let hold_layout = if is_hold {
            crate::extensions::hold_body_layout()
        } else {
            HoldBodyLayout::ResourcePack
        };
        let ctrl_obj = &mut config.ctrl_obj;
        self.init_ctrl_obj(ctrl_obj, config.line_height);
        let mut color = Color {
            a: self.object.now_alpha(),
            ..self.color
        };
        color.a *= res.alpha * ctrl_obj.alpha.now_opt().unwrap_or(1.);
        // Phira Pro 谱面流速：只等比缩放音符的**视觉**流速。`line_height` 与 `height` 都乘在
        // 同一个 `spd` 上，所以两者差值 `base` 也跟着等比放大，音符看起来更快/更慢地接近判定线；
        // 判定时间、音乐与音调完全不受影响。
        let spd = self.visual_speed(res, ctrl_obj);

        let line_height = config.line_height / res.aspect_ratio as f64 * spd;
        let height = self.height / res.aspect_ratio as f64 * spd;

        let base = height - line_height;
        let cover_base = if !config.settings.hold_partial_cover {
            height - line_height
        } else {
            match self.kind {
                NoteKind::Hold { end_time: _, end_height } => {
                    let end_height = end_height / res.aspect_ratio as f64 * spd;
                    let head = if res.time >= self.time { 0. } else { height - line_height };
                    let tail = self.hold_tail_height(res, spd, head, end_height - line_height);
                    match hold_layout {
                        HoldBodyLayout::Percy { tail_offset } => super::hold_body::percy_tail(tail as f32, 2. * scale, tail_offset) as f64,
                        _ => tail,
                    }
                }
                _ => height - line_height,
            }
        };

        if !config.draw_below
            && (((res.time - FADEOUT_TIME >= self.time || self.fake && res.time >= self.time) && !matches!(self.kind, NoteKind::Hold { .. }))
                || (self.time > res.time && cover_base <= -0.001))
        {
            return;
        }
        let order = self.kind.order();
        let style = if res.config.double_hint && self.multiple_hint {
            &res.res_pack.note_style_mh
        } else {
            &res.res_pack.note_style
        };
        // Hidden mods now use opaque screen covers, shared across all lines.
        // Keep the chart's own note alpha, without a second timing fade.
        let mod_alpha = 1.0_f64;
        let draw = |res: &mut Resource, tex: Texture2D| {
            let mut color = color;
            if !config.draw_below {
                let alpha = (self.time - res.time).min(0.) / FADEOUT_TIME + 1.;
                color.a *= if self.fake && res.time >= self.time { 0. } else { alpha as f32 };
            }
            color.a *= mod_alpha as f32;
            res.with_model(self.now_transform(res, ctrl_obj, base as f32, config.incline_sin), |res| {
                draw_center(res, tex, order, scale, color);
            });
        };
        match self.kind {
            NoteKind::Click => {
                draw(res, *style.click);
            }
            NoteKind::Hold { end_time, end_height } => {
                res.with_model(self.now_transform(res, ctrl_obj, 0., 0.), |res| {
                    let style = if res.config.double_hint && self.multiple_hint {
                        &res.res_pack.note_style_mh
                    } else {
                        &res.res_pack.note_style
                    };
                    if matches!(self.judge, JudgeStatus::Judged) {
                        // miss
                        color.a *= 0.5;
                    }
                    if res.time >= end_time {
                        return;
                    }
                    let end_height = end_height / res.aspect_ratio as f64 * spd;
                    color.a *= mod_alpha as f32;

                    let h = if self.time <= res.time { line_height } else { height };
                    let bottom = (h - line_height) as f32;
                    let real_top = self.hold_tail_height(res, spd, bottom as f64, end_height - line_height) as f32;
                    let top = match hold_layout {
                        HoldBodyLayout::Percy { tail_offset } => super::hold_body::percy_tail(real_top, 2. * scale, tail_offset),
                        _ => real_top,
                    };
                    let body_visible = !matches!(hold_layout, HoldBodyLayout::Percy { .. }) || top > bottom;
                    // Once the visible tail reaches the head, hide the hold while
                    // the judgement system continues using the original end time.
                    if !body_visible && res.time >= self.time {
                        return;
                    }
                    let tex = &style.hold;
                    let ratio = style.hold_ratio();
                    // The optional layout anchors the first tile to the tail.
                    // Keep the resource-pack path unchanged as the default.
                    let tile_from_tail = hold_layout == HoldBodyLayout::TileFromTail;
                    let repeats = if tile_from_tail {
                        let body_aspect = style.hold_body_rect().h * tex.height() / tex.width();
                        super::hold_body::tail_tile_repeats(top - bottom, 2. * scale, body_aspect)
                    } else {
                        None
                    };
                    if !body_visible {
                        // A short hold may have only its head visible before the hit.
                    } else if let Some(repeats) = repeats {
                        // UV zero is at the tail. The last repeat is cropped at the head.
                        draw_tex(
                            res,
                            **style.tail_tile_texture(),
                            order,
                            -scale,
                            bottom,
                            color,
                            DrawTextureParams {
                                source: Some(Rect::new(0., 0., 1., repeats)),
                                dest_size: Some(vec2(scale * 2., top - bottom)),
                                ..Default::default()
                            },
                            false,
                        );
                    } else {
                        draw_tex(
                            res,
                            **(if res.res_pack.info.hold_repeat {
                                style.hold_body.as_ref().unwrap()
                            } else {
                                tex
                            }),
                            order,
                            -scale,
                            bottom,
                            color,
                            DrawTextureParams {
                                source: Some({
                                    if res.res_pack.info.hold_repeat {
                                        let hold_body = style.hold_body.as_ref().unwrap();
                                        let width = hold_body.width();
                                        let height = hold_body.height();
                                        Rect::new(0., 0., 1., (top - bottom) / scale / 2. * width / height)
                                    } else {
                                        style.hold_body_rect()
                                    }
                                }),
                                dest_size: Some(vec2(scale * 2., top - bottom)),
                                ..Default::default()
                            },
                            false,
                        );
                    }
                    // head
                    if res.time < self.time || res.res_pack.info.hold_keep_head {
                        let r = style.hold_head_rect();
                        let hf = vec2(scale, r.h / r.w * scale * ratio);
                        draw_tex(
                            res,
                            **tex,
                            order,
                            -scale,
                            bottom - if res.res_pack.info.hold_compact { hf.y } else { hf.y * 2. },
                            color,
                            DrawTextureParams {
                                source: Some(r),
                                dest_size: Some(hf * 2.),
                                ..Default::default()
                            },
                            false,
                        );
                    }
                    // tail
                    if !body_visible {
                        return;
                    }
                    let r = style.hold_tail_rect();
                    let hf = vec2(scale, r.h / r.w * scale * ratio);
                    draw_tex(
                        res,
                        **tex,
                        order,
                        -scale,
                        top - if res.res_pack.info.hold_compact { hf.y } else { 0. },
                        color,
                        DrawTextureParams {
                            source: Some(r),
                            dest_size: Some(hf * 2.),
                            ..Default::default()
                        },
                        false,
                    );
                });
            }
            NoteKind::Flick => {
                draw(res, *style.flick);
            }
            NoteKind::Drag => {
                draw(res, *style.drag);
            }
        }
    }
}

pub struct BadNote {
    pub time: f64,
    pub kind: NoteKind,
    pub matrix: Matrix,
}

impl BadNote {
    pub fn render(&self, res: &mut Resource) -> bool {
        if res.time > self.time + BAD_TIME {
            return false;
        }
        res.with_model(self.matrix, |res| {
            let style = &res.res_pack.note_style;
            draw_center(
                res,
                match &self.kind {
                    NoteKind::Click => *style.click,
                    NoteKind::Drag => *style.drag,
                    NoteKind::Flick => *style.flick,
                    _ => unreachable!(),
                },
                self.kind.order(),
                res.note_width,
                Color {
                    a: ((self.time - res.time).max(-1.) / BAD_TIME + 1.) as f32,
                    ..res.config.judge_grading.color(2, Color::new(0.423529, 0.262745, 0.262745, 1.))
                },
            );
        });
        true
    }
}

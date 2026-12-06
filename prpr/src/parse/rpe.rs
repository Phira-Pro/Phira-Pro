use anyhow::{Context, Result};
use image::{codecs::gif, AnimationDecoder, DynamicImage, ImageError};
use macroquad::prelude::{Color, WHITE};
use sasa::AudioClip;
use serde::{Deserialize, Deserializer};
use std::{any::Any, cell::RefCell, collections::HashMap, future::IntoFuture, io::Cursor, str::FromStr, sync::Arc, time::Duration};
use tracing::debug;

use super::{
    pgr::{parse_block_areas, PgrBlockArea},
    process_lines, L10N_LOCAL, RPE_TWEEN_MAP,
};
use crate::{
    core::{
        Anim, AnimFloat, AnimVector, BezierTween, BpmList, Chart, ChartExtra, ChartSettings, ClampedTween, CtrlObject, GeneralIntTween, GifFrames,
        HitSoundMap, IntClampedTween, IntStaticTween, JudgeLine, JudgeLineCache, JudgeLineKind, Keyframe, Note, NoteKind, Object, StaticTween,
        Triple, TweenFunction, TweenRef, Tweenable, UIElement, EPS, HEIGHT_RATIO,
    },
    ext::{NotNanExt, SafeTexture},
    fs::FileSystem,
    judge::{HitSound, JudgeStatus},
    parse::ParseWarnings,
};

pub const RPE_WIDTH: f32 = 1350.;
pub const RPE_HEIGHT: f32 = 900.;
const SPEED_RATIO: f64 = 10. / 45. / HEIGHT_RATIO;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEBpmItem {
    bpm: f64,
    start_time: Triple,
}

// serde is weird...
fn f32_zero() -> f32 {
    0.
}

fn f32_one() -> f32 {
    1.
}

fn default_anchor() -> [f32; 2] {
    // Older RPE charts omit this field and use a centred image pivot.
    [0.5, 0.5]
}

fn i32_one() -> i32 {
    1
}

fn rpe_version_default() -> i32 {
    160
}

fn deserialize_rpe_version<'de, D>(deserializer: D) -> std::result::Result<i32, D::Error>
where
    D: Deserializer<'de>,
{
    let value: Option<serde_json::Value> = Option::deserialize(deserializer)?;
    let parsed = match value {
        Some(serde_json::Value::Number(v)) => v.as_i64().map(|it| it as i32),
        Some(serde_json::Value::String(s)) => s.parse::<i32>().ok(),
        _ => None,
    };
    Ok(parsed.unwrap_or(rpe_version_default()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEEvent<T = f32> {
    #[serde(default = "f32_zero")]
    easing_left: f32,
    #[serde(default = "f32_one")]
    easing_right: f32,
    #[serde(default)]
    bezier: u8,
    #[serde(default)]
    bezier_points: [f32; 4],
    #[serde(default = "i32_one")]
    easing_type: i32,
    start: T,
    end: T,
    start_time: Triple,
    end_time: Triple,
}

impl<T> RPEEvent<T> {
    fn bezier_key(&self) -> [u32; 4] {
        self.bezier_points.map(f32::to_bits)
    }

    pub fn tween(&self, bezier_map: &BezierMap) -> TweenRef {
        let tween = RPE_TWEEN_MAP.get(self.easing_type.max(1) as usize).copied().unwrap_or(RPE_TWEEN_MAP[0]);
        let left = self.easing_left.clamp(0., 1.);
        let right = self.easing_right.clamp(0., 1.);
        if self.bezier != 0 {
            Arc::clone(&bezier_map[&self.bezier_key()])
        } else if tween <= 2 || (left.abs() < EPS as f32 && (right - 1.0).abs() < EPS as f32) || left >= right {
            StaticTween::get_rc(tween)
        } else {
            Arc::new(ClampedTween::new(tween, left..right))
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPECtrlEvent {
    easing: u8,
    x: f64,
    #[serde(flatten)]
    value: HashMap<String, f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEEventLayer {
    alpha_events: Option<Vec<RPEEvent>>,
    move_x_events: Option<Vec<RPEEvent>>,
    move_y_events: Option<Vec<RPEEvent>>,
    rotate_events: Option<Vec<RPEEvent>>,
    speed_events: Option<Vec<RPEEvent>>,
}

#[derive(Clone, Deserialize)]
struct RGBColor(u8, u8, u8);
impl From<RGBColor> for Color {
    fn from(RGBColor(r, g, b): RGBColor) -> Self {
        Self::from_rgba(r, g, b, 255)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEExtendedEvents {
    color_events: Option<Vec<RPEEvent<RGBColor>>>,
    text_events: Option<Vec<RPEEvent<String>>>,
    scale_x_events: Option<Vec<RPEEvent>>,
    scale_y_events: Option<Vec<RPEEvent>>,
    incline_events: Option<Vec<RPEEvent>>,
    paint_events: Option<Vec<RPEEvent>>,
    gif_events: Option<Vec<RPEEvent>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPENote {
    // TODO above == 0? what does that even mean?
    #[serde(rename = "type")]
    kind: u8,
    above: u8,
    start_time: Triple,
    end_time: Triple,
    position_x: f32,
    y_offset: f32,
    alpha: u16, // some alpha has 256...
    hitsound: Option<String>,
    #[serde(rename = "hitSound")]
    legacy_hitsound: Option<String>,
    size: f32,
    speed: f32,
    is_fake: u8,
    visible_time: f64,
    #[serde(default)]
    tint: Option<[u8; 3]>,
    #[serde(default, rename = "color")]
    legacy_tint: Option<[u8; 3]>,
    #[serde(default)]
    tint_hit_effects: Option<[u8; 3]>,
    #[serde(default)]
    judge_area: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEJudgeLine {
    // TODO group
    // TODO bpmfactor
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Texture")]
    texture: String,
    #[serde(default = "default_anchor")]
    anchor: [f32; 2],
    #[serde(rename = "father")]
    parent: Option<isize>,
    rotate_with_father: Option<bool>,
    event_layers: Vec<Option<RPEEventLayer>>,
    extended: Option<RPEExtendedEvents>,
    notes: Option<Vec<RPENote>>,
    is_cover: u8,
    #[serde(default)]
    z_order: i32,
    #[serde(rename = "attachUI")]
    attach_ui: Option<UIElement>,

    #[serde(default)]
    pos_control: Vec<RPECtrlEvent>,
    #[serde(default)]
    size_control: Vec<RPECtrlEvent>,
    #[serde(default)]
    alpha_control: Vec<RPECtrlEvent>,
    #[serde(default)]
    y_control: Vec<RPECtrlEvent>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEMetadata {
    offset: i32,
    #[serde(rename = "RPEVersion", default = "rpe_version_default", deserialize_with = "deserialize_rpe_version")]
    rpe_version: i32,
}

#[derive(Copy, Clone)]
enum SpeedEasingMode {
    Legacy,
    Modern,
}

struct SpeedIntegralTween {
    tween: TweenRef,
    k: f32,
    b: f32,
    total: f32,
}

impl SpeedIntegralTween {
    fn try_create(tween: TweenRef, k: f32, b: f32) -> Option<(TweenRef, f32)> {
        let mut result = Self { tween, k, b, total: 0. };
        let total = result.partial(1.);
        if !total.is_finite() || total.abs() < EPS as f32 {
            return None;
        }
        result.total = total;
        Some((Arc::new(result), total))
    }

    fn partial(&self, x: f32) -> f32 {
        self.tween.y(x) * self.k + self.b * x
    }
}

impl TweenFunction for SpeedIntegralTween {
    fn y(&self, x: f32) -> f32 {
        if x <= 0. {
            return 0.;
        }
        if x >= 1. {
            return 1.;
        }
        let y = self.partial(x) / self.total;
        if y.is_finite() {
            y
        } else {
            x
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn speed_linear_tween(start_speed: f32, end_speed: f32) -> TweenRef {
    if (start_speed - end_speed).abs() < EPS as f32 {
        StaticTween::get_rc(2)
    } else if start_speed.abs() > end_speed.abs() {
        Arc::new(ClampedTween::new(7 /*quadOut*/, 0.0..(1. - end_speed / start_speed)))
    } else {
        Arc::new(ClampedTween::new(6 /*quadIn*/, (start_speed / end_speed)..1.))
    }
}

fn speed_segment_tween(mode: SpeedEasingMode, start_speed: f32, end_speed: f32, tween: TweenRef) -> (TweenRef, f32) {
    let (tween, total) = match mode {
        SpeedEasingMode::Legacy => {
            let df0 = tween.derivative(0.);
            let df1 = tween.derivative(1.);
            let denom = df1 - df0;
            if !denom.is_finite() || denom.abs() < 1e-8 {
                return (speed_linear_tween(start_speed, end_speed), (start_speed + end_speed) / 2.);
            }
            let k = (end_speed - start_speed) / denom;
            let b = start_speed - k * df0;
            SpeedIntegralTween::try_create(tween, k, b)
        }
        SpeedEasingMode::Modern => {
            let int_tween: TweenRef = if let Some(s) = tween.as_any().downcast_ref::<StaticTween>() {
                IntStaticTween::get_rc(s.0)
            } else if let Some(s) = tween.as_any().downcast_ref::<ClampedTween>() {
                Arc::new(IntClampedTween::new(s.0, s.1.clone()))
            } else {
                Arc::new(GeneralIntTween::new(tween))
            };
            SpeedIntegralTween::try_create(int_tween, end_speed - start_speed, start_speed)
        }
    }
    .unwrap_or_else(|| (speed_linear_tween(start_speed, end_speed), (start_speed + end_speed) / 2.));
    (tween, total)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RPEChart {
    #[serde(rename = "META")]
    meta: RPEMetadata,
    #[serde(rename = "BPMList")]
    bpm_list: Vec<RPEBpmItem>,
    judge_line_list: Vec<RPEJudgeLine>,
    #[serde(default, alias = "BlockAreaList")]
    block_area_list: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    noise_area_options: NextNoiseOptions,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NextNoiseOptions {
    #[serde(default)]
    ignore_triple_inversion: bool,
}

fn parse_embedded_blocks(
    list: Vec<serde_json::Value>,
    bpm: &[RPEBpmItem],
) -> Result<(Vec<crate::core::BlockArea>, Vec<crate::core::rpe_next_block::Area>)> {
    use crate::core::rpe_next_block::{Area, AreaData, Tempo};
    let mut native = Vec::new();
    let mut next = Vec::new();
    let mut tempo = None;
    for (index, value) in list.into_iter().enumerate() {
        let parse = || -> Result<_> {
            let is_next = value.get("bottomLeft").is_some() || value.get("topRight").is_some();
            let is_native = value.get("bottomLeftPercentage").is_some() || value.get("topRightPercentage").is_some();
            anyhow::ensure!(is_next != is_native, "unknown or ambiguous block-area schema");
            if is_next {
                if tempo.is_none() {
                    tempo = Some(Tempo::new(bpm.iter().map(|b| (b.start_time.beats(), b.bpm)))?);
                }
                let data: AreaData = serde_json::from_value(value)?;
                next.push(Area::new(data, tempo.as_ref().unwrap())?);
            } else {
                native.push(serde_json::from_value::<PgrBlockArea>(value)?);
            }
            Ok(())
        };
        parse().with_context(|| format!("blockAreaList[{index}]"))?;
    }
    Ok((parse_block_areas(native), next))
}

type BezierMap = HashMap<[u32; 4], TweenRef>;

fn parse_events<T: Tweenable, V: Clone + Into<T>>(
    r: &mut BpmList,
    rpe: &[RPEEvent<V>],
    default: Option<T>,
    bezier_map: &BezierMap,
) -> Result<Anim<T>> {
    if rpe.is_empty() {
        return Ok(Anim::default());
    }
    let mut kfs = Vec::new();
    if let Some(default) = default {
        if rpe[0].start_time.beats() != 0.0 {
            kfs.push(Keyframe::new(0.0, default, 0));
        }
    }
    for e in rpe {
        kfs.push(Keyframe {
            time: r.time(&e.start_time),
            value: e.start.clone().into(),
            tween: e.tween(bezier_map),
        });
        kfs.push(Keyframe::new(r.time(&e.end_time), e.end.clone().into(), 0));
    }
    Ok(Anim::new(kfs))
}

fn parse_line_color(r: &mut BpmList, texture: &str, events: Option<&[RPEEvent<RGBColor>]>, bezier_map: &BezierMap) -> Result<Anim<Color>> {
    let default = if crate::core::rpe_block::marker_kind(texture).is_some() {
        Color::from_rgba(255, 84, 84, 255)
    } else {
        WHITE
    };
    parse_events(r, events.unwrap_or_default(), Some(default), bezier_map)
}

fn parse_layered_alpha(r: &mut BpmList, layers: &[Option<RPEEventLayer>], bezier_map: &BezierMap) -> Result<AnimFloat> {
    let mut tracks = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        let Some(events) = layer.as_ref().and_then(|layer| layer.alpha_events.as_deref()).filter(|events| !events.is_empty()) else {
            continue;
        };
        // A late opacity event on an additive layer contributes nothing before
        // it starts. Keep the base layer's authored starting opacity.
        let before = (index > 0 && events[0].start_time.beats() > 0.).then_some(0.);
        tracks.push(parse_events(r, events, before, bezier_map)?);
    }
    if tracks.is_empty() {
        return Ok(AnimFloat::fixed(0.));
    }
    let mut alpha = AnimFloat::chain(tracks);
    alpha.map_value(|value| value * (1. / 255.));
    Ok(alpha)
}

fn parse_speed_events(r: &mut BpmList, rpe: &[RPEEventLayer], bezier_map: &BezierMap, max_time: f64, mode: SpeedEasingMode) -> Result<AnimFloat> {
    let layers: Vec<_> = rpe.iter().filter_map(|it| it.speed_events.as_ref()).collect();
    if layers.is_empty() {
        return Ok(AnimFloat::default());
    }
    let mut anis = Vec::new();
    for layer in layers {
        if layer.is_empty() {
            continue;
        }
        let mut events = layer.iter().collect::<Vec<_>>();
        events.sort_by_key(|it| it.start_time.beats().not_nan());

        let mut kfs = vec![Keyframe::new(0.0, 0.0, 2)];
        let mut height = 0f64;
        let mut push_kf = |start_time: f64, end_time: f64, tween: TweenRef, factor: f32| {
            if end_time - start_time <= EPS {
                return;
            }
            if let Some(last) = kfs.last_mut() {
                if (last.time - start_time).abs() < EPS {
                    last.value = height as f32;
                    last.tween = tween;
                } else {
                    kfs.push(Keyframe {
                        time: start_time,
                        value: height as f32,
                        tween,
                    });
                }
            }
            height += factor as f64 * (end_time - start_time);
        };

        let mut cursor = 0.0;
        let mut last_speed = 0.0;
        for event in events {
            let start_time = r.time(&event.start_time).max(cursor);
            let end_time = r.time(&event.end_time).max(start_time);
            let start_speed = event.start * SPEED_RATIO as f32;
            let end_speed = event.end * SPEED_RATIO as f32;

            push_kf(cursor, start_time, StaticTween::get_rc(2), last_speed);
            if end_time > start_time + EPS {
                if event.bezier == 0 && event.easing_type == 0 {
                    push_kf(start_time, end_time, StaticTween::get_rc(2), start_speed);
                } else if event.bezier == 0 && event.easing_type <= 1 {
                    if start_speed * end_speed < 0. {
                        let x = start_speed / (start_speed - end_speed);
                        let mid = f64::tween(&start_time, &end_time, x);
                        for (start_time, end_time, start, end) in [(start_time, mid, start_speed, 0.), (mid, end_time, 0., end_speed)] {
                            let factor = start.midpoint(end);
                            let tween = speed_linear_tween(start, end);
                            push_kf(start_time, end_time, tween, factor);
                        }
                    } else {
                        let factor = start_speed.midpoint(end_speed);
                        let tween = speed_linear_tween(start_speed, end_speed);
                        push_kf(start_time, end_time, tween, factor);
                    }
                } else {
                    let (tween, factor) = speed_segment_tween(mode, start_speed, end_speed, event.tween(bezier_map));
                    push_kf(start_time, end_time, tween, factor);
                }
            }
            cursor = end_time;
            last_speed = end_speed;
        }

        push_kf(cursor, max_time, StaticTween::get_rc(2), last_speed);
        if let Some(last) = kfs.last() {
            if (last.time - max_time).abs() > EPS {
                kfs.push(Keyframe::new(max_time, height as f32, 0));
            }
        }
        anis.push(AnimFloat::new(kfs));
    }
    if anis.is_empty() {
        return Ok(AnimFloat::default());
    }
    Ok(AnimFloat::chain(anis))
}

fn parse_speed_events_legacy(r: &mut BpmList, rpe: &[RPEEventLayer], max_time: f64) -> Result<AnimFloat> {
    let rpe: Vec<_> = rpe.iter().filter_map(|it| it.speed_events.as_ref()).collect();
    if rpe.is_empty() {
        // TODO or is it?
        return Ok(AnimFloat::default());
    };
    let anis: Vec<_> = rpe
        .into_iter()
        .filter_map(|it| {
            if it.is_empty() {
                return None;
            }
            let mut kfs = Vec::new();
            for e in it {
                kfs.push(Keyframe::new(r.time(&e.start_time), e.start, 2));
                kfs.push(Keyframe::new(r.time(&e.end_time), e.end, 0));
            }
            Some(AnimFloat::new(kfs))
        })
        .collect();
    if anis.is_empty() {
        return Ok(AnimFloat::default());
    }
    let mut pts: Vec<_> = anis.iter().flat_map(|it| it.keyframes.iter().map(|it| it.time.not_nan())).collect();
    pts.push(max_time.not_nan());
    pts.sort();
    pts.dedup();
    let mut sani = AnimFloat::chain(anis);
    sani.map_value(|v| v * SPEED_RATIO as f32);
    for i in 0..(pts.len() - 1) {
        let now_time = *pts[i];
        let end_time = *pts[i + 1];
        sani.set_time(now_time);
        let speed = sani.now();
        sani.set_time(end_time - 1e-4);
        let end_speed = sani.now();
        if speed.signum() * end_speed.signum() < 0. {
            pts.push(f64::tween(&now_time, &end_time, speed / (speed - end_speed)).not_nan());
        }
    }
    pts.sort();
    pts.dedup();
    let mut kfs = Vec::new();
    let mut height = 0f64;
    for i in 0..(pts.len() - 1) {
        let now_time = *pts[i];
        let end_time = *pts[i + 1];
        sani.set_time(now_time);
        let speed = sani.now();
        // this can affect a lot! do not use end_time...
        // using end_time causes Hold tween (x |-> 0) to be recognized as Linear tween (x |-> x)
        sani.set_time(end_time - 1e-4);
        let end_speed = sani.now();
        kfs.push(if (speed - end_speed).abs() < EPS as f32 {
            Keyframe::new(now_time, height as f32, 2)
        } else if speed.abs() > end_speed.abs() {
            Keyframe {
                time: now_time,
                value: height as f32,
                tween: Arc::new(ClampedTween::new(7 /*quadOut*/, 0.0..(1. - end_speed / speed))),
            }
        } else {
            Keyframe {
                time: now_time,
                value: height as f32,
                tween: Arc::new(ClampedTween::new(6 /*quadIn*/, (speed / end_speed)..1.)),
            }
        });
        height += (speed + end_speed) as f64 * (end_time - now_time) / 2.;
    }
    if kfs.is_empty() {
        return Ok(Anim::default());
    }
    kfs.push(Keyframe::new(max_time, height as f32, 0));
    Ok(AnimFloat::new(kfs))
}

fn parse_gif_events<V: Clone + Into<f32>>(r: &mut BpmList, rpe: &[RPEEvent<V>], bezier_map: &BezierMap, gif: &GifFrames) -> Result<Anim<f32>> {
    let mut kfs = Vec::new();
    kfs.push(Keyframe::new(0.0, 0.0, 2));
    let mut next_rep_time: u128 = 0;
    for e in rpe {
        while r.time(&e.start_time) > next_rep_time as f64 / 1000. {
            kfs.push(Keyframe::new(next_rep_time as f64 / 1000., 1.0, 0));
            kfs.push(Keyframe::new(next_rep_time as f64 / 1000., 0.0, 2));
            next_rep_time += gif.total_time();
        }
        let stop_prog = 1. - (next_rep_time as f64 - r.time(&e.start_time) * 1000.) / gif.total_time() as f64;
        kfs.push(Keyframe::new(r.time(&e.start_time), stop_prog as f32, 0));
        kfs.push(Keyframe {
            time: r.time(&e.start_time),
            value: e.start.clone().into(),
            tween: e.tween(bezier_map),
        });
        kfs.push(Keyframe::new(r.time(&e.end_time), e.end.clone().into(), 2));
        next_rep_time = (r.time(&e.end_time) * 1000. + gif.total_time() as f64 * (1. - e.end.clone().into()) as f64).round() as u128;
    }

    // TODO maybe a better approach?
    const GIF_MAX_TIME: f64 = 2000.;
    while GIF_MAX_TIME > next_rep_time as f64 / 1000. {
        kfs.push(Keyframe::new(next_rep_time as f64 / 1000., 1.0, 0));
        kfs.push(Keyframe::new(next_rep_time as f64 / 1000., 0.0, 2));
        next_rep_time += gif.total_time();
    }
    if kfs.is_empty() {
        return Ok(Anim::default());
    }
    Ok(Anim::new(kfs))
}

async fn parse_notes(
    r: &mut BpmList,
    rpe: Vec<RPENote>,
    fs: &mut dyn FileSystem,
    height: &mut AnimFloat,
    hitsounds: &mut HitSoundMap,
) -> Result<Vec<Note>> {
    let mut notes = Vec::new();
    for note in rpe {
        let time = r.time(&note.start_time);
        height.set_time(time);
        let note_height = height.now();
        let y_offset = note.y_offset * 2. / RPE_HEIGHT * note.speed;
        let kind = match note.kind {
            1 => NoteKind::Click,
            2 => {
                let end_time = r.time(&note.end_time);
                height.set_time(end_time);
                NoteKind::Hold {
                    end_time,
                    end_height: height.now() as f64,
                }
            }
            3 => NoteKind::Flick,
            4 => NoteKind::Drag,
            _ => ptl!(bail "unknown-note-type", "type" => note.kind),
        };
        let hitsound = match note
            .hitsound
            .filter(|s| !s.is_empty())
            .or_else(|| note.legacy_hitsound.filter(|s| !s.is_empty()))
        {
            Some(s) => {
                let builtin = match s.as_str() {
                    "flick.mp3" => Some(HitSound::Flick),
                    "tap.mp3" => Some(HitSound::Click),
                    "drag.mp3" => Some(HitSound::Drag),
                    _ => None,
                };
                if builtin.is_some() && !fs.exists(&s).await? {
                    builtin.unwrap()
                } else {
                    if hitsounds.get(&s).is_none() {
                        let data = fs.load_file(&s).await;
                        if let Ok(data) = data {
                            hitsounds.insert(s.clone(), AudioClip::new(data)?);
                        } else {
                            ptl!(bail "hitsound-missing", "name" => s);
                        }
                    }
                    HitSound::Custom(String::from_str(&s)?)
                }
            }
            None => HitSound::default_from_kind(&kind),
        };
        notes.push(Note {
            object: Object {
                alpha: if note.visible_time >= time {
                    if note.alpha >= 255 {
                        AnimFloat::default()
                    } else {
                        AnimFloat::fixed(note.alpha as f32 / 255.)
                    }
                } else {
                    let alpha = note.alpha.min(255) as f32 / 255.;
                    AnimFloat::new(vec![Keyframe::new(0.0, 0.0, 0), Keyframe::new(time - note.visible_time, alpha, 0)])
                },
                translation: AnimVector(AnimFloat::fixed(note.position_x / (RPE_WIDTH / 2.)), AnimFloat::fixed(y_offset)),
                scale: AnimVector(AnimFloat::fixed(note.size), AnimFloat::fixed(note.size)),
                ..Default::default()
            },
            kind,
            hitsound,
            time,
            height: note_height as f64,
            speed: note.speed as f64,
            color: note.tint.or(note.legacy_tint).map_or(WHITE, |[r, g, b]| Color::from_rgba(r, g, b, 255)),
            fx_color: note.tint_hit_effects.map(|[r, g, b]| Color::from_rgba(r, g, b, 255)),
            judge_area: note.judge_area.unwrap_or(1.0),
            hold_body_speed: None,

            above: note.above == 1,
            multiple_hint: false,
            fake: note.is_fake != 0,
            judge: JudgeStatus::NotJudged,
        })
    }
    Ok(notes)
}

fn parse_ctrl_events(rpe: &[RPECtrlEvent], key: &str) -> AnimFloat {
    let vals: Vec<_> = rpe.iter().map(|it| it.value[key]).collect();
    if rpe.is_empty() || (rpe.len() == 2 && rpe[0].easing == 1 && (vals[0] - 1.).abs() < 1e-4) {
        return AnimFloat::default();
    }
    // In RPE, each control event's easing governs the interval ending at that
    // event's x, not starting from it. The Anim system uses kf[i].tween for
    // the interval [kf[i], kf[i+1]], so we shift the tween assignment: each
    // keyframe gets the tween from the next event.
    let tweens: Vec<TweenRef> = rpe
        .iter()
        .skip(1)
        .map(|it| StaticTween::get_rc(RPE_TWEEN_MAP.get(it.easing.max(1) as usize).copied().unwrap_or(RPE_TWEEN_MAP[0])))
        .chain(std::iter::once(StaticTween::get_rc(0)))
        .collect();
    AnimFloat::new(
        rpe.iter()
            .zip(vals)
            .zip(tweens)
            .map(|((it, val), tween)| Keyframe {
                time: it.x,
                value: val,
                tween,
            })
            .collect(),
    )
}

#[allow(clippy::too_many_arguments)]
async fn parse_judge_line(
    r: &mut BpmList,
    rpe: RPEJudgeLine,
    max_time: f64,
    speed_mode: SpeedEasingMode,
    fs: &mut dyn FileSystem,
    use_rpe_170_speed: bool,
    bezier_map: &BezierMap,
    hitsounds: &mut HitSoundMap,
    line_texture_map: &mut HashMap<String, SafeTexture>,
    load_visuals: bool,
) -> Result<JudgeLine> {
    let alpha = parse_layered_alpha(r, &rpe.event_layers, bezier_map)
        .with_context(|| ptl!("type-events-parse-failed", "type" => "alpha"))?;
    let event_layers: Vec<_> = rpe.event_layers.into_iter().flatten().collect();
    fn events_with_factor(
        r: &mut BpmList,
        event_layers: &[RPEEventLayer],
        get: impl Fn(&RPEEventLayer) -> &Option<Vec<RPEEvent>>,
        factor: f32,
        desc: &str,
        bezier_map: &BezierMap,
    ) -> Result<AnimFloat> {
        let anis: Vec<_> = event_layers
            .iter()
            .filter_map(|it| get(it).as_ref().map(|es| parse_events(r, es, None, bezier_map)))
            .collect::<Result<_>>()
            .with_context(|| ptl!("type-events-parse-failed", "type" => desc))?;
        let mut res = AnimFloat::chain(anis);
        if res.is_default() {
            return Ok(AnimFloat::fixed(0.0));
        }
        res.map_value(|v| v * factor);
        Ok(res)
    }
    let mut height = if use_rpe_170_speed {
        parse_speed_events(r, &event_layers, bezier_map, max_time, speed_mode)?
    } else {
        parse_speed_events_legacy(r, &event_layers, max_time)?
    };
    let mut notes = parse_notes(r, rpe.notes.unwrap_or_default(), fs, &mut height, hitsounds).await?;
    let cache = JudgeLineCache::new(&mut notes);
    let line = JudgeLine {
        object: Object {
            alpha,
            rotation: events_with_factor(r, &event_layers, |it| &it.rotate_events, -1., "rotate", bezier_map)?,
            translation: AnimVector(
                events_with_factor(r, &event_layers, |it| &it.move_x_events, 2. / RPE_WIDTH, "move X", bezier_map)?,
                events_with_factor(r, &event_layers, |it| &it.move_y_events, 2. / RPE_HEIGHT, "move Y", bezier_map)?,
            ),
            scale: {
                fn parse(r: &mut BpmList, opt: &Option<Vec<RPEEvent>>, factor: f32, default: f32, bezier_map: &BezierMap) -> Result<AnimFloat> {
                    let Some(events) = opt.as_ref().filter(|it| !it.is_empty()) else {
                        return Ok(AnimFloat::fixed(default));
                    };
                    let mut res = parse_events(r, events, None, bezier_map)?;
                    res.map_value(|v| v * factor);
                    Ok(res)
                }
                let factor = if rpe.texture == "line.png" { 1. } else { 2. / RPE_WIDTH };
                let default = if rpe.texture == "line.png" { 1. } else { factor };
                rpe.extended
                    .as_ref()
                    .map(|e| -> Result<_> {
                        Ok(AnimVector(
                            parse(
                                r,
                                &e.scale_x_events,
                                factor
                                    * if rpe.texture == "line.png"
                                        && rpe
                                            .extended
                                            .as_ref()
                                            .and_then(|it| it.text_events.as_ref())
                                            .is_none_or(|it| it.is_empty())
                                        && rpe.attach_ui.is_none()
                                    {
                                        0.5
                                    } else {
                                        1.
                                    },
                                default,
                                bezier_map,
                            )?,
                            parse(r, &e.scale_y_events, factor, default, bezier_map)?,
                        ))
                    })
                    .transpose()?
                    .unwrap_or_else(|| AnimVector(AnimFloat::fixed(default), AnimFloat::fixed(default)))
            },
        },
        ctrl_obj: RefCell::new(CtrlObject {
            alpha: parse_ctrl_events(&rpe.alpha_control, "alpha"),
            size: parse_ctrl_events(&rpe.size_control, "size"),
            pos: parse_ctrl_events(&rpe.pos_control, "pos"),
            y: parse_ctrl_events(&rpe.y_control, "y"),
            skew: AnimFloat::default(),
        }),
        height,
        incline: if let Some(events) = rpe.extended.as_ref().and_then(|e| e.incline_events.as_ref()) {
            parse_events(r, events, Some(0.), bezier_map).with_context(|| ptl!("incline-events-parse-failed"))?
        } else {
            AnimFloat::default()
        },
        notes,
        kind: if !load_visuals {
            JudgeLineKind::Normal
        } else if rpe.texture == "line.png" {
            if let Some(events) = rpe.extended.as_ref().and_then(|e| e.paint_events.as_ref()) {
                JudgeLineKind::Paint(
                    parse_events(r, events, Some(-1.), bezier_map).with_context(|| ptl!("paint-events-parse-failed"))?,
                    RefCell::default(),
                )
            } else if let Some(extended) = rpe.extended.as_ref() {
                if let Some(events) = extended.text_events.as_ref() {
                    JudgeLineKind::Text(parse_events(r, events, Some(String::new()), bezier_map).with_context(|| ptl!("text-events-parse-failed"))?)
                } else {
                    JudgeLineKind::Normal
                }
            } else {
                JudgeLineKind::Normal
            }
        } else if let Some(extended) = rpe.extended.as_ref() {
            if let Some(events) = extended.gif_events.as_ref() {
                let data = fs
                    .load_file(&rpe.texture)
                    .await
                    .with_context(|| ptl!("gif-load-failed", "path" => rpe.texture.clone()))?;
                let frames = GifFrames::new(
                    tokio::spawn(async move {
                        let decoder = gif::GifDecoder::new(Cursor::new(data))?;
                        debug!("decoding gif");
                        Ok::<std::vec::Vec<_>, ImageError>(decoder.into_frames().collect())
                    })
                    .into_future()
                    .await??
                    .into_iter()
                    .map(|frame| -> (u128, SafeTexture) {
                        let frame = frame.unwrap();
                        let delay: Duration = frame.delay().into();
                        (delay.as_millis(), SafeTexture::from(DynamicImage::ImageRgba8(frame.into_buffer())))
                    })
                    .collect(),
                );
                debug!("gif decoded");
                let events = parse_gif_events(r, events, bezier_map, &frames).with_context(|| ptl!("gif-events-parse-failed"))?;
                JudgeLineKind::TextureGif(events, frames, rpe.texture.clone())
            } else if let Some(texture) = line_texture_map.get(&rpe.texture) {
                debug!("texture {} reused, id: {}", rpe.texture.clone(), texture.clone().into_inner().raw_miniquad_texture_handle().gl_internal_id());
                JudgeLineKind::Texture(texture.clone(), rpe.texture.clone())
            } else {
                let texture = SafeTexture::from(image::load_from_memory(
                    &fs.load_file(&rpe.texture)
                        .await
                        .with_context(|| ptl!("illustration-load-failed", "path" => rpe.texture.clone()))?,
                )?)
                .with_mipmap();
                line_texture_map.insert(rpe.texture.clone(), texture.clone());
                JudgeLineKind::Texture(texture, rpe.texture.clone())
            }
        } else if let Some(texture) = line_texture_map.get(&rpe.texture) {
            debug!("texture {} reused, id: {}", rpe.texture.clone(), texture.clone().into_inner().raw_miniquad_texture_handle().gl_internal_id());
            JudgeLineKind::Texture(texture.clone(), rpe.texture.clone())
        } else {
            let texture = SafeTexture::from(image::load_from_memory(
                &fs.load_file(&rpe.texture)
                    .await
                    .with_context(|| ptl!("illustration-load-failed", "path" => rpe.texture.clone()))?,
            )?)
            .with_mipmap();
            line_texture_map.insert(rpe.texture.clone(), texture.clone());
            JudgeLineKind::Texture(texture, rpe.texture.clone())
        },
        color: parse_line_color(r, &rpe.texture, rpe.extended.as_ref().and_then(|e| e.color_events.as_deref()), bezier_map)
            .with_context(|| ptl!("color-events-parse-failed"))?,
        parent: {
            let parent = rpe.parent.unwrap_or(-1);
            if parent == -1 {
                None
            } else {
                Some(parent as usize)
            }
        },
        rot_with_parent: rpe.rotate_with_father.unwrap_or(false),
        z_index: rpe.z_order,
        show_below: rpe.is_cover != 1,
        attach_ui: rpe.attach_ui,

        cache,
    };
    Ok(line)
}

fn add_bezier<T>(map: &mut BezierMap, event: &RPEEvent<T>) {
    if event.bezier != 0 {
        let p = &event.bezier_points;
        map.entry(event.bezier_key())
            .or_insert_with(|| Arc::new(BezierTween::new((p[0], p[1]), (p[2], p[3]))));
    }
}

macro_rules! process_bezier {
    ($event_layer:expr, $map:expr, $($field:ident),*) => {
        $(
            for event in $event_layer.$field.iter().flatten() {
                add_bezier($map, event);
            }
        )*
    };
}

fn get_bezier_map(rpe: &RPEChart) -> BezierMap {
    let mut map = HashMap::new();
    for line in &rpe.judge_line_list {
        for event_layer in line.event_layers.iter().flatten() {
            process_bezier!(event_layer, &mut map, alpha_events, move_x_events, move_y_events, rotate_events, speed_events);
        }
        if let Some(ext_layer) = &line.extended {
            process_bezier!(ext_layer, &mut map, paint_events, scale_x_events, scale_y_events, gif_events, incline_events, text_events, color_events);
        }
    }
    map
}

pub async fn parse_rpe(source: &str, fs: &mut dyn FileSystem, extra: ChartExtra, use_rpe_170_speed: bool) -> Result<Chart> {
    parse_rpe_with_path(source, fs, extra, use_rpe_170_speed, None).await
}

/// The chart path disambiguates per-difficulty blockAreaList exports.
pub async fn parse_rpe_with_path(
    source: &str,
    fs: &mut dyn FileSystem,
    extra: ChartExtra,
    use_rpe_170_speed: bool,
    chart_path: Option<&str>,
) -> Result<Chart> {
    parse_rpe_options(source, fs, extra, use_rpe_170_speed, chart_path, true).await
}

pub async fn parse_rpe_options(
    source: &str,
    fs: &mut dyn FileSystem,
    extra: ChartExtra,
    use_rpe_170_speed: bool,
    chart_path: Option<&str>,
    use_rpen: bool,
) -> Result<Chart> {
    parse_rpe_impl(source, fs, extra, use_rpe_170_speed, chart_path, use_rpen, true, None).await
}

pub(crate) async fn parse_rpe_with_sidecar(
    source: &str,
    fs: &mut dyn FileSystem,
    chart_path: &str,
    use_rpe_170_speed: bool,
    use_rpen: bool,
    sidecar: Option<&str>,
) -> Result<Chart> {
    parse_rpe_impl(source, fs, ChartExtra::default(), use_rpe_170_speed, Some(chart_path), use_rpen, true, sidecar).await
}

/// CPU-only analysis preserves note/line geometry while skipping GPU resources.
pub async fn parse_rpe_for_analysis(
    source: &str,
    fs: &mut dyn FileSystem,
    use_rpe_170_speed: bool,
    chart_path: Option<&str>,
    use_rpen: bool,
) -> Result<Chart> {
    parse_rpe_impl(source, fs, ChartExtra::default(), use_rpe_170_speed, chart_path, use_rpen, false, None).await
}

#[allow(clippy::too_many_arguments)]
async fn parse_rpe_impl(
    source: &str,
    fs: &mut dyn FileSystem,
    extra: ChartExtra,
    use_rpe_170_speed: bool,
    chart_path: Option<&str>,
    use_rpen: bool,
    load_visuals: bool,
    sidecar: Option<&str>,
) -> Result<Chart> {
    let raw: serde_json::Value = serde_json::from_slice(super::json_bytes(source.as_bytes())).with_context(|| ptl!("json-parse-failed"))?;
    let rpe: RPEChart = serde_json::from_value(super::rpen::legacy_source(&raw)).with_context(|| ptl!("json-parse-failed"))?;
    let speed_mode = if rpe.meta.rpe_version >= 170 {
        SpeedEasingMode::Modern
    } else {
        SpeedEasingMode::Legacy
    };
    let bezier_map = get_bezier_map(&rpe);
    let (block_areas, next_block_areas) = match rpe.block_area_list {
        Some(list) => parse_embedded_blocks(list, &rpe.bpm_list)?,
        None => (super::block_area::load_external(fs, chart_path).await?, Vec::new()),
    };
    let bpms: Vec<_> = rpe.bpm_list.iter().map(|it| (it.start_time.beats(), it.bpm)).collect();
    let extra = if let Some(sidecar) = sidecar {
        super::extra::parse_extra_with_mirrors(sidecar, fs, Some(BpmList::new(bpms.clone())), use_rpen.then_some(&raw))
            .await
            .context("Failed to parse extra")?
    } else {
        extra
    };
    let mut r = BpmList::new(bpms.clone());
    fn vec<T>(v: &Option<Vec<T>>) -> impl Iterator<Item = &T> {
        v.iter().flat_map(|it| it.iter())
    }
    let mut hitsounds = HashMap::new();
    #[rustfmt::skip]
    let max_time = *rpe
        .judge_line_list
        .iter()
        .map(|line| {
            line.notes.as_ref().map(|notes| {
                notes
                    .iter()
                    .map(|note| r.time(&note.end_time).not_nan())
                    .max()
                    .unwrap_or_default()
            }).unwrap_or_default().max(
                line.event_layers.iter().filter_map(|it| it.as_ref().map(|layer| {
                    vec(&layer.alpha_events)
                        .chain(vec(&layer.move_x_events))
                        .chain(vec(&layer.move_y_events))
                        .chain(vec(&layer.rotate_events))
                        .map(|it| r.time(&it.end_time).not_nan())
                        .max().unwrap_or_default()
                })).max().unwrap_or_default()
            ).max(
                line.extended.as_ref().map(|e| {
                    vec(&e.scale_x_events)
                        .chain(vec(&e.scale_y_events))
                        .map(|it| r.time(&it.end_time).not_nan())
                        .max().unwrap_or_default()
                        .max(vec(&e.text_events).map(|it| r.time(&it.end_time).not_nan()).max().unwrap_or_default())
                }).unwrap_or_default()
            )
        })
        .max().unwrap_or_default() + 1.;
    // don't want to add a whole crate for a mere join_all...
    let mut lines = Vec::new();
    let mut block_anchors = Vec::new();
    let mut block_lifecycles = Vec::new();
    let mut line_texture_map = HashMap::new();
    for (id, rpe) in rpe.judge_line_list.into_iter().enumerate() {
        let factor = if use_rpen {
            super::rpen::number(&raw["judgeLineList"][id]["bpmfactor"], 1.)
        } else {
            1.
        };
        anyhow::ensure!(factor.is_finite() && factor > 0., "invalid bpmfactor on line {id}");
        let mut line_bpm = BpmList::new(bpms.iter().map(|&(b, v)| (b, v / factor)).collect());
        let mut trajectory_bpm = BpmList::new(bpms.clone());
        anyhow::ensure!(rpe.anchor.iter().all(|v| v.is_finite()), "Non-finite RPE anchor on line {id}");
        block_anchors.push(rpe.anchor);
        block_lifecycles.push(
            rpe.event_layers
                .iter()
                .flatten()
                .flat_map(|layer| layer.speed_events.iter().flatten())
                .map(|event| (line_bpm.time(&event.start_time), event.start))
                .collect(),
        );
        let name = rpe.name.clone();
        lines.push(
            parse_judge_line(
                &mut line_bpm,
                rpe,
                max_time * factor,
                speed_mode,
                fs,
                use_rpe_170_speed,
                &bezier_map,
                &mut hitsounds,
                &mut line_texture_map,
                load_visuals,
            )
            .await
            .with_context(move || ptl!("judge-line-location-name", "jlid" => id, "name" => name))?,
        );
        // Trajectory tracks use the global BPM map and apply the line factor once.
        if use_rpen {
            super::rpen::apply_motion(&raw["judgeLineList"][id], &mut lines[id], &mut trajectory_bpm, factor)?;
        }
    }
    fn has_cycle(line: &JudgeLine, lines: &[JudgeLine], visited: &mut Vec<usize>) -> Option<usize> {
        if let Some(parent_index) = line.parent {
            if visited.contains(&parent_index) {
                return Some(parent_index);
            }
            visited.push(parent_index);
            return has_cycle(&lines[parent_index], lines, visited);
        }
        None
    }
    for (i, line) in lines.iter().enumerate() {
        let mut vec = Vec::new();
        vec.push(i);
        if let Some(line) = has_cycle(line, &lines, &mut vec) {
            ptl!(bail "found infinite recursive parent relations", "line" => line)
        }
    }
    process_lines(&mut lines);
    let mut chart = Chart::new(rpe.meta.offset as f32 / 1000.0, lines, r, ChartSettings::default(), extra, hitsounds);
    chart.set_rpe_block_anchors(&block_anchors);
    chart.set_rpe_block_lifecycles(&block_lifecycles);
    // Embedded official blocks keep seconds, screen percentages and native
    // easing IDs. RPE BPM conversion applies only to the RPE line events.
    chart.block_areas = block_areas;
    chart.next_block_areas = next_block_areas;
    chart.next_single_inversion = rpe.noise_area_options.ignore_triple_inversion || (use_rpen && super::rpen::features(&raw));
    if use_rpen {
        let effects = if load_visuals {
            super::rpen::load_effects(&raw, &mut chart.bpm_list.borrow_mut(), fs).await?
        } else {
            Vec::new()
        };
        for effect in effects {
            if effect.global {
                chart.extra.global_effects.push(effect)
            } else {
                chart.extra.effects.push(effect)
            }
        }
        if super::rpen::features(&raw) {
            chart.rpen = Some(crate::core::rpen_scene::Scene::new(&raw, &mut chart.bpm_list.borrow_mut())?);
        }
        if let Some(layers) = raw["noiseAreaLayers"].as_array() {
            anyhow::ensure!(!layers.is_empty() && layers.len() <= 32, "RPEN noise layer count must be 1..32");
            let ids: Vec<_> = layers
                .iter()
                .map(|l| l["id"].as_str().context("invalid noise layer ID"))
                .collect::<Result<_>>()?;
            let mut unique = std::collections::HashSet::new();
            for id in &ids {
                anyhow::ensure!(unique.insert(*id), "duplicate noise layer ID");
            }
            let mut area_index = 0;
            for area in raw["blockAreaList"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|a| a.get("bottomLeft").is_some())
            {
                let id = area["layerId"].as_str().unwrap_or("default");
                let layer = ids.iter().position(|s| *s == id).with_context(|| format!("missing noise layer {id}"))?;
                chart.next_block_areas[area_index].layer = layer;
                area_index += 1;
            }
            chart.next_layer_renderers = (0..layers.len()).map(|_| Default::default()).collect();
            for layer in layers.iter().filter(|_| load_visuals) {
                let mut skin = crate::core::rpen_skin::Skin::load(layer, fs).await?;
                if let Some(skin) = &mut skin {
                    skin.time_offset = chart.offset as f64;
                }
                chart.next_layer_skins.push(skin);
            }
        }
    }
    Ok(chart)
}

pub async fn lint(source: &str) -> Result<ParseWarnings> {
    let raw: serde_json::Value = serde_json::from_slice(super::json_bytes(source.as_bytes())).with_context(|| ptl!("json-parse-failed"))?;
    let has_rpen_features = super::rpen::features(&raw);
    let rpe: RPEChart = serde_json::from_value(super::rpen::legacy_source(&raw)).with_context(|| ptl!("json-parse-failed"))?;
    if let Some(list) = rpe.block_area_list {
        parse_embedded_blocks(list, &rpe.bpm_list)?;
    }
    let has_new_speed_events = rpe
        .judge_line_list
        .iter()
        .flat_map(|line| line.event_layers.iter().flatten())
        .flat_map(|layer| layer.speed_events.iter())
        .flatten()
        .any(|event| event.easing_type > 1);
    let has_attach_ui = rpe.judge_line_list.iter().any(|line| line.attach_ui.is_some());

    Ok(ParseWarnings {
        has_new_speed_events,
        has_attach_ui,
        has_rpen_features,
    })
}

#[cfg(test)]
mod block_area_tests {
    use super::*;
    use crate::core::{BlockPhase, Vector, Zone};
    use serde_json::{json, Value};

    fn chart_json(bpm: f64) -> Value {
        json!({
            "META": {"offset": 320, "RPEVersion": 150},
            "BPMList": [{"bpm": bpm, "startTime": [0, 0, 1]}],
            "judgeLineList": [{
                "Name": "ordinary line", "Texture": "line.png", "isCover": 1,
                "eventLayers": [],
                "notes": [{
                    "type": 1, "above": 1, "startTime": [4, 0, 1], "endTime": [4, 0, 1],
                    "positionX": 0, "yOffset": 0, "alpha": 255, "size": 1,
                    "speed": 1, "isFake": 0, "visibleTime": 9999
                }]
            }]
        })
    }

    #[test]
    fn note_aliases_preserve_canonical_precedence_and_other_properties() {
        let mut raw = chart_json(120.);
        let note = &mut raw["judgeLineList"][0]["notes"][0];
        note["hitSound"] = json!("flick.mp3");
        note["color"] = json!([12, 34, 56]);
        note["tintHitEffects"] = json!([78, 90, 123]);
        note["judgeArea"] = json!(1.75);
        let chart = read_chart(raw.clone()).unwrap();
        let parsed = &chart.lines[0].notes[0];
        assert!(matches!(parsed.hitsound, HitSound::Flick));
        assert_eq!(parsed.color, Color::from_rgba(12, 34, 56, 255));
        assert_eq!(parsed.fx_color, Some(Color::from_rgba(78, 90, 123, 255)));
        assert_eq!(parsed.judge_area, 1.75);
        raw["judgeLineList"][0]["notes"][0]["hitsound"] = json!("drag.mp3");
        raw["judgeLineList"][0]["notes"][0]["tint"] = json!([1, 2, 3]);
        let chart = read_chart(raw).unwrap();
        assert!(matches!(chart.lines[0].notes[0].hitsound, HitSound::Drag));
        assert_eq!(chart.lines[0].notes[0].color, Color::from_rgba(1, 2, 3, 255));
    }

    #[test]
    fn packaged_sound_assets_override_reserved_legacy_names() {
        let directory = tempfile::tempdir().unwrap();
        let mut wave = Vec::new();
        wave.extend(b"RIFF");
        wave.extend(52u32.to_le_bytes());
        wave.extend(b"WAVEfmt ");
        wave.extend(16u32.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(1u16.to_le_bytes());
        wave.extend(8000u32.to_le_bytes());
        wave.extend(16000u32.to_le_bytes());
        wave.extend(2u16.to_le_bytes());
        wave.extend(16u16.to_le_bytes());
        wave.extend(b"data");
        wave.extend(16u32.to_le_bytes());
        wave.extend([0u8; 16]);
        std::fs::write(directory.path().join("tap.mp3"), wave).unwrap();
        let mut raw = chart_json(120.);
        raw["judgeLineList"][0]["notes"][0]["hitsound"] = json!("tap.mp3");
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        let chart = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(parse_rpe(&raw.to_string(), &mut fs, ChartExtra::default(), false))
            .unwrap();
        assert!(matches!(chart.lines[0].notes[0].hitsound, HitSound::Custom(_)));
    }

    #[test]
    fn bezier_cache_keeps_close_control_points_distinct_including_speed_events() {
        let event = |x| {
            serde_json::from_value::<RPEEvent>(json!({
                "startTime":[0,0,1], "endTime":[2,0,1], "start":0, "end":1,
                "bezier":1, "bezierPoints":[x,0.1,0.77,0.9]
            }))
            .unwrap()
        };
        let a = event(0.2341);
        let b = event(0.2349);
        let mut map = BezierMap::new();
        add_bezier(&mut map, &a);
        add_bezier(&mut map, &b);
        assert_eq!(map.len(), 2);
        assert!(!Arc::ptr_eq(&a.tween(&map), &b.tween(&map)));
        let mut raw = chart_json(120.);
        raw["judgeLineList"][0]["eventLayers"] = json!([{"speedEvents":[{
            "startTime":[0,0,1],"endTime":[4,0,1],"start":1,"end":2,
            "bezier":1,"bezierPoints":[0,0,0,1]
        }]}]);
        let parsed: RPEChart = serde_json::from_value(raw.clone()).unwrap();
        let map = get_bezier_map(&parsed);
        let layers: Vec<_> = parsed
            .judge_line_list
            .into_iter()
            .next()
            .unwrap()
            .event_layers
            .into_iter()
            .flatten()
            .collect();
        let mut bpm = BpmList::new(vec![(0., 120.)]);
        let mut height = parse_speed_events(&mut bpm, &layers, &map, 3., SpeedEasingMode::Modern).unwrap();
        height.set_time(2.);
        assert!((height.now() as f64 - 3.6 * SPEED_RATIO).abs() < 1e-6, "Bezier velocity must be integrated instead of treated as linear");
        assert!(read_chart(raw).is_ok());
    }

    #[test]
    fn recorder_colors_use_bpm_easing_and_default_red_before_first_event() {
        let events: Vec<RPEEvent<RGBColor>> = serde_json::from_value(json!([
            {"startTime": [4, 0, 1], "endTime": [6, 0, 1], "start": [84, 255, 84], "end": [84, 84, 255], "easingType": 1}
        ]))
        .unwrap();
        let mut bpm = BpmList::new(vec![(0., 150.), (4., 120.)]);
        let mut marker = crate::core::rpe_block::Marker::new(0, false, &AnimFloat::fixed(1.));
        marker.color = RefCell::new(parse_line_color(&mut bpm, "folder/isSubtract0.png", Some(&events), &HashMap::new()).unwrap());
        assert_eq!(marker.color_at(1.), crate::core::rpe_block::DEFAULT_COLOR);
        let middle = marker.color_at(2.1);
        assert!((middle[0] - 84. / 255.).abs() < 1e-6);
        assert!((middle[1] - 339. / 510.).abs() < 1e-6);
        assert!((middle[2] - middle[1]).abs() < 1e-6);
        assert_eq!(marker.color_at(1.6), [84. / 255., 1., 84. / 255.]);
        let mut ordinary = parse_line_color(&mut bpm, "line.png", Some(&events), &HashMap::new()).unwrap();
        ordinary.set_time(1.);
        assert_eq!(ordinary.now(), WHITE);
        assert!(parse_line_color(&mut bpm, "isSubtract1.png", Some(&[]), &HashMap::new())
            .unwrap()
            .is_default());
    }

    fn read_chart(source: Value) -> Result<Chart> {
        let directory = tempfile::tempdir().unwrap();
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(parse_rpe(&source.to_string(), &mut fs, ChartExtra::default(), false))
    }

    #[test]
    fn ordinary_rpe_tracks_do_not_enter_trajectory_validation() {
        let mut raw = chart_json(120.);
        raw["judgeLineList"][0]["eventLayers"] = json!([{
            "moveXEvents":[{"startTime":[8,0,1],"endTime":[2,0,1],"start":10,"end":20}]
        }]);
        let directory = tempfile::tempdir().unwrap();
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let source = raw.to_string();
        let mut legacy = runtime
            .block_on(parse_rpe_options(&source, &mut fs, ChartExtra::default(), false, None, false))
            .unwrap();
        let mut playback = runtime
            .block_on(parse_rpe_options(&source, &mut fs, ChartExtra::default(), false, None, true))
            .unwrap();
        let mut analysis = runtime.block_on(parse_rpe_for_analysis(&source, &mut fs, false, None, true)).unwrap();
        for time in [0., 1., 2., 4., 3., 0.] {
            legacy.lines[0].object.set_time(time);
            playback.lines[0].object.set_time(time);
            analysis.lines[0].object.set_time(time);
            let expected = legacy.lines[0].object.translation.0.now();
            assert_eq!(playback.lines[0].object.translation.0.now(), expected);
            assert_eq!(analysis.lines[0].object.translation.0.now(), expected);
        }

        raw["judgeLineList"][0]["eventLayers"][0]["moveXEvents"][0]["trajectory"] = json!({
            "version":1,"options":{"xExpression":"t","yExpression":"0"}
        });
        let error = read_chart(raw).err().expect("reversed trajectory must still be rejected");
        assert!(error.to_string().contains("invalid trajectory time range"));
    }

    #[test]
    fn opening_alpha_holds_boundaries_and_preserves_rpe_rpen_timing() {
        let mut raw = chart_json(120.);
        raw["META"]["RPEVersion"] = json!(240);
        raw["BPMList"] = json!([
            {"bpm":120,"startTime":[0,0,1]}, {"bpm":60,"startTime":[2,0,1]}
        ]);
        let base = raw["judgeLineList"][0].clone();
        raw["judgeLineList"] = json!([base.clone(), base.clone(), base]);
        let fade = json!({"startTime":[2,0,1],"endTime":[4,0,1],"start":0,"end":255,"easingType":5});
        for (line, events) in raw["judgeLineList"].as_array_mut().unwrap().iter_mut().zip([
            json!([fade.clone()]),
            json!([{"startTime":[-4,0,1],"endTime":[0,0,1],"start":255,"end":0}, fade.clone()]),
            json!([{"startTime":[0,0,1],"endTime":[0,0,1],"start":255,"end":0}, fade]),
        ]) {
            line["notes"] = json!([]);
            line["bpmfactor"] = json!(2);
            line["eventLayers"] = json!([
                {"alphaEvents":events},
                {"alphaEvents":[{"startTime":[0,0,1],"endTime":[1,0,1],"start":0,"end":0}]}
            ]);
        }
        let directory = tempfile::tempdir().unwrap();
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        for rpen in [false, true] {
            let factor = if rpen { 2. } else { 1. };
            let source = raw.to_string();
            let mut chart = runtime
                .block_on(parse_rpe_options(&source, &mut fs, ChartExtra::default(), true, None, rpen))
                .unwrap();
            let mut analysis = runtime.block_on(parse_rpe_for_analysis(&source, &mut fs, true, None, rpen)).unwrap();
            for line in &chart.lines {
                assert_eq!(line.object.alpha.now(), 0., "initial sample must resolve zero-time events");
            }
            for time in [0., -3., -1., 0., 0.5, 1., 2., 3., 4., 2., 0., -1.] {
                // The BPM change makes this fade last two seconds. Only the
                // RPEN path applies the line factor, exactly once.
                let fade = (((time - 1.) / 2.) as f32).clamp(0., 1.).powi(2);
                for (id, expected) in [
                    fade,
                    if time < 0. { ((-time / 2.) as f32).min(1.) } else { fade },
                    if time < 0. { 1. } else { fade },
                ]
                .into_iter()
                .enumerate()
                {
                    for parsed in [&mut chart, &mut analysis] {
                        parsed.lines[id].object.set_time(time * factor);
                        let actual = parsed.lines[id].object.alpha.now();
                        assert!((actual - expected).abs() < 1e-6, "line={id} time={time} rpen={rpen}: {actual} != {expected}");
                    }
                }
            }
        }
    }

    #[test]
    fn late_additive_alpha_does_not_draw_an_opening_line() {
        let mut raw = chart_json(120.);
        raw["META"]["RPEVersion"] = json!(141);
        let template = raw["judgeLineList"][0].clone();
        raw["judgeLineList"] = json!([template.clone(), template.clone(), template.clone(), template]);
        let transparent = json!({"alphaEvents":[{"startTime":[0,0,1],"endTime":[1,0,1],"start":0,"end":0}]});
        let late = json!({"alphaEvents":[{"startTime":[100,0,1],"endTime":[102,0,1],"start":255,"end":0,"easingType":1}]});
        for (line, layers) in raw["judgeLineList"].as_array_mut().unwrap().iter_mut().zip([
            json!([transparent, late.clone()]),
            json!([null, late.clone()]),
            json!([late]),
            json!([{"alphaEvents":[]}, {"alphaEvents":[]}]),
        ]) {
            line["eventLayers"] = layers;
        }
        let mut chart = read_chart(raw).unwrap();
        for (time, expectations) in [
            (0., [0., 0., 1., 0.]),
            (49.99, [0., 0., 1., 0.]),
            (50., [1., 1., 1., 0.]),
            (50.5, [0.5, 0.5, 0.5, 0.]),
            (51., [0., 0., 0., 0.]),
            (10., [0., 0., 1., 0.]),
        ] {
            for (line, expected) in chart.lines.iter_mut().zip(expectations) {
                line.object.set_time(time);
                assert_eq!(line.object.alpha.now_opt(), Some(expected), "line opacity at {time}s");
            }
        }
    }

    #[test]
    fn rpen_opt_out_restores_legacy_timing_geometry_and_controls() {
        let source = include_str!("../../tests/fixtures/rpen-extensions/chart.json");
        let directory = tempfile::tempdir().unwrap();
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let mut enabled = runtime
            .block_on(parse_rpe_options(source, &mut fs, ChartExtra::default(), true, None, true))
            .unwrap();
        let disabled = runtime
            .block_on(parse_rpe_options(source, &mut fs, ChartExtra::default(), true, None, false))
            .unwrap();
        assert_eq!(enabled.lines[0].notes.iter().map(|n| n.time).fold(f64::INFINITY, f64::min), 4.);
        assert_eq!(disabled.lines[0].notes.iter().map(|n| n.time).fold(f64::INFINITY, f64::min), 2.);
        enabled.lines[0].object.set_time(2.);
        assert!(enabled.lines[0].object.translation.0.now().abs() < 1e-5);
        assert!((enabled.lines[0].object.translation.1.now() - 120. * 2. / 900.).abs() < 1e-5);
        assert!(!enabled.lines[0].ctrl_obj.borrow().skew.is_default());
        assert!(disabled.lines[0].ctrl_obj.borrow().skew.is_default());
        assert_eq!(enabled.next_layer_renderers.len(), 2);
        assert!(disabled.next_layer_renderers.is_empty());
        assert!(enabled.touch_blocked(Vector::new(0., 0.), 1., 1.5));
        assert!(!disabled.touch_blocked(Vector::new(0., 0.), 1., 1.5));
        assert!(enabled.rpen.is_some());
        assert!(disabled.rpen.is_none());
    }

    #[test]
    fn rpe_next_export_is_distinguished_from_native_blocks_and_plays_global_beats() {
        let source: Value = serde_json::from_str(include_str!("../../tests/fixtures/rpe-next/chart.json")).unwrap();
        let chart = read_chart(source.clone()).unwrap();
        assert!(chart.block_areas.is_empty());
        assert_eq!(chart.next_block_areas.len(), 61);
        assert!((chart.offset - 0.32).abs() < 1e-6);
        assert!(chart.has_block_areas());
        assert!(chart.next_block_areas[0].sample(0.49, 1.5).is_none());
        assert_eq!(chart.next_block_areas[0].sample(1.1, 1.5).unwrap().state, 2);
        let p = chart.next_block_areas[0].sample(1.1, 1.5).unwrap().zone.center;
        assert!(chart.touch_blocked(p, 1.1, 1.5));
        // Shared cache must follow reverse replay seeking, not retain old poses.
        let before = chart.next_block_samples(1.1, 1.5)[0].zone.center;
        let _ = chart.next_block_samples(5., 1.5);
        assert_eq!(chart.next_block_samples(1.1, 1.5)[0].zone.center, before);
        let mut source = source;
        source["noiseAreaOptions"] = json!({"ignoreTripleInversion":true});
        assert!(read_chart(source).unwrap().next_single_inversion);
        let mut source = chart_json(120.);
        source["blockAreaList"] = json!([{"Name":"unknown"}]);
        let err = read_chart(source).err().unwrap();
        assert!(format!("{err:#}").contains("blockAreaList[0]"));
    }

    fn sidecar_blocks() -> Value {
        json!([{
            "topRightPercentage": {"x": 1.2, "y": 1.1},
            "bottomLeftPercentage": {"x": 1.0, "y": 0.1},
            "appearTime": 46.4, "enableTime": 47.0, "disableTime": 70.4, "disappearTime": 71.0,
            "isSubtract": true,
            "rotateEvents": [
                {"anchor": {"x": 1.1, "y": 0.6}, "time": 46.0, "easeType": 13, "rotation": -45},
                {"anchor": {"x": 0.5, "y": 0.5}, "time": 64.0, "easeType": 5, "rotation": 90}
            ],
            "moveEvents": [{"endPosition": {"x": 1.1, "y": 0.5}, "time": 46.4, "easeTypeX": 12, "easeTypeY": 14}],
            "scaleEvents": [{"anchor": {"x": 1.1, "y": 0.6}, "time": 46.0, "easeTypeX": 13, "easeTypeY": 2, "scale": {"x": 1.2, "y": 0.5}}]
        }])
    }

    fn sidecar_bytes() -> Vec<u8> {
        serde_json::to_vec(&json!({"blockAreaList": sidecar_blocks()})).unwrap()
    }

    fn drive_loading<T>(future: impl std::future::Future<Output = T>) -> T {
        // CPU loading workers deliberately do not wake the GL executor. Poll
        // as the loading screen does, rather than sleeping in block_on.
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let _guard = runtime.enter();
        let mut future = Box::pin(future);
        loop {
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
            std::thread::yield_now();
        }
    }

    fn read_chart_files(source: Value, path: &str, files: &[(&str, Vec<u8>)]) -> Result<Chart> {
        let directory = tempfile::tempdir().unwrap();
        for (name, bytes) in files.iter().cloned().chain(std::iter::once((path, source.to_string().into_bytes()))) {
            let file = directory.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
        let mut fs = crate::fs::ExternalFileSystem(Arc::new(crate::dir::Dir::new(directory.path()).unwrap()));
        let info = crate::info::ChartInfo {
            chart: path.to_owned(),
            ..Default::default()
        };
        drive_loading(crate::scene::GameScene::load_chart(&mut fs, &info)).map(|(chart, _, _)| chart)
    }

    #[test]
    fn external_official_lists_use_the_same_geometry_and_seconds_as_embedded_lists() {
        let mut embedded = chart_json(120.);
        embedded["blockAreaList"] = sidecar_blocks();
        let expected = read_chart(embedded).unwrap();
        for name in [
            "blockAreaList.json",
            "BlockAreaList.json",
            "BLOCKAREALIST.JSON",
            "1759600000010.blockAreaList.json",
        ] {
            for bpm in [60., 240.] {
                let chart = read_chart_files(chart_json(bpm), "1759600000010.json", &[(name, sidecar_bytes())]).unwrap();
                assert_eq!(chart.offset, 0.32);
                assert_eq!(chart.lines[0].notes[0].time, 4. * 60. / bpm);
                assert_eq!(chart.block_areas.len(), 1);
                let area = &chart.block_areas[0];
                assert_eq!(area.appear_time, 46.4);
                assert_eq!(area.rotate_events[0].time, 46.0);
                assert_eq!(area.rotate_events[0].ease, 13);
                assert!(area.is_subtract);
                for time in [46.4, 47., 55., 64., 70.4, 71.] {
                    assert_eq!(area.phase(time), expected.block_areas[0].phase(time));
                    assert_eq!(area.matrix(time, 16. / 9.), expected.block_areas[0].matrix(time, 16. / 9.));
                    assert!(Zone::from_area(area, time, 16. / 9.) == Zone::from_area(&expected.block_areas[0], time, 16. / 9.));
                }
            }
        }
    }

    #[test]
    fn embedded_lists_including_empty_lists_take_precedence_without_duplicates() {
        for key in ["blockAreaList", "BlockAreaList"] {
            let mut source = chart_json(120.);
            source[key] = sidecar_blocks();
            let chart = read_chart_files(source.clone(), "chart.json", &[("blockAreaList.json", sidecar_bytes())]).unwrap();
            assert_eq!(chart.block_areas.len(), 1);
            source[key] = json!([]);
            // An explicitly empty embedded list disables a stale sidecar.
            let chart = read_chart_files(source, "chart.json", &[("blockAreaList.json", b"invalid JSON".to_vec())]).unwrap();
            assert!(chart.block_areas.is_empty());
        }
    }

    #[test]
    fn external_file_selection_is_specific_and_ambiguous_exports_are_reported() {
        let empty = br#"{"blockAreaList":[]}"#.to_vec();
        let chart = read_chart_files(
            chart_json(120.),
            "AT.json",
            &[
                ("AT.blockAreaList.json", sidecar_bytes()),
                ("IN.blockAreaList.json", empty.clone()),
                ("blockAreaList.json", empty.clone()),
            ],
        )
        .unwrap();
        assert_eq!(chart.block_areas.len(), 1);
        let chart = read_chart_files(chart_json(120.), "renamed.json", &[("1759600000010.blockAreaList.json", sidecar_bytes())]).unwrap();
        assert_eq!(chart.block_areas.len(), 1);
        let result =
            read_chart_files(chart_json(120.), "chart.json", &[("AT.blockAreaList.json", sidecar_bytes()), ("IN.blockAreaList.json", empty)]);
        assert!(result.err().unwrap().to_string().contains("Multiple blockAreaList"));
        let chart = read_chart_files(
            chart_json(120.),
            "charts/AT.json",
            &[
                ("blockAreaList.json", br#"{"blockAreaList":[]}"#.to_vec()),
                ("charts/AT.blockAreaList.json", sidecar_bytes()),
            ],
        )
        .unwrap();
        assert_eq!(chart.block_areas.len(), 1);
    }

    #[test]
    fn external_lists_accept_bom_and_alias_but_report_malformed_files_with_their_name() {
        let mut bytes = b"\xef\xbb\xbf".to_vec();
        bytes.extend(serde_json::to_vec(&json!({"BlockAreaList": sidecar_blocks()})).unwrap());
        assert_eq!(
            read_chart_files(chart_json(120.), "chart.json", &[("blockAreaList.json", bytes)])
                .unwrap()
                .block_areas
                .len(),
            1
        );
        for bytes in [
            b"not JSON".to_vec(),
            br#"{}"#.to_vec(),
            br#"{"blockAreaList":[{"topRightPercentage":"invalid"}]}"#.to_vec(),
        ] {
            let err = read_chart_files(chart_json(120.), "chart.json", &[("chart.blockAreaList.json", bytes)])
                .err()
                .unwrap();
            assert!(format!("{err:#}").contains("chart.blockAreaList.json"));
        }
    }

    #[test]
    fn zip_import_does_not_choose_sidecar_as_chart_and_preserves_package_root() {
        use crate::fs::{FileSystem, ZipFileSystem};
        use std::io::Write;
        for prefix in ["", "package/"] {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default();
            if !prefix.is_empty() {
                zip.add_directory(prefix, options).unwrap();
            }
            // Put sidecars first to reproduce the old import-selection bug.
            zip.start_file(format!("{prefix}blockAreaList.json"), options).unwrap();
            zip.write_all(&sidecar_bytes()).unwrap();
            zip.start_file(format!("{prefix}AT.json"), options).unwrap();
            zip.write_all(chart_json(120.).to_string().as_bytes()).unwrap();
            let mut fs = ZipFileSystem::new(zip.finish().unwrap().into_inner()).unwrap();
            let mut files = fs.list_root().unwrap();
            files.sort();
            assert_eq!(files, vec!["AT.json", "blockAreaList.json"]);
            drive_loading(async {
                let mut info = crate::info::ChartInfo {
                    chart: "blockAreaList.json".to_owned(),
                    ..Default::default()
                };
                crate::fs::fix_info(&mut fs, &mut info).await.unwrap();
                assert_eq!(info.chart, "AT.json");
                let inferred = crate::fs::load_info(&mut fs).await.unwrap();
                assert_eq!(inferred.chart, "AT.json");
                let (chart, _, _) = crate::scene::GameScene::load_chart(&mut fs, &info).await.unwrap();
                assert_eq!(chart.block_areas.len(), 1);
                assert_eq!(chart.block_areas[0].enable_time, 47.);
            });
        }
    }

    #[test]
    fn embedded_official_blocks_keep_seconds_geometry_and_native_easing() {
        let blocks = json!([{
            "topRightPercentage": {"x": 0.8, "y": 0.7},
            "bottomLeftPercentage": {"x": 0.2, "y": 0.3},
            "appearTime": 1.25, "enableTime": 2.25,
            "disableTime": 4.5, "disappearTime": 5.5, "isSubtract": true,
            "rotateEvents": [
                {"anchor": {"x": 0.25, "y": 0.75}, "time": 1.5, "easeType": 13, "rotation": -45},
                {"anchor": {"x": 0.5, "y": 0.5}, "time": 3.25, "easeType": 14, "rotation": 90}
            ],
            "moveEvents": [{"endPosition": {"x": 0.7, "y": 0.4}, "time": 2.5, "easeTypeX": 12, "easeTypeY": 14}],
            "scaleEvents": [{"anchor": {"x": 0.3, "y": 0.6}, "time": 1.75, "easeTypeX": 13, "easeTypeY": 2, "scale": {"x": 1.2, "y": 0.5}}]
        }]);
        let official = super::super::parse_phigros(
            &json!({
                "formatVersion": 3, "offset": 0.32, "judgeLineList": [], "blockAreaList": blocks
            })
            .to_string(),
            ChartExtra::default(),
        )
        .unwrap();
        for name in ["blockAreaList", "BlockAreaList"] {
            for bpm in [60., 240.] {
                let mut source = chart_json(bpm);
                source[name] = blocks.clone();
                let chart = read_chart(source).unwrap();
                assert_eq!(chart.offset, 0.32);
                assert_eq!(chart.lines.len(), 1);
                assert!((chart.lines[0].notes[0].time - 4. * 60. / bpm).abs() < 1e-6);
                assert_eq!(chart.block_areas.len(), 1);
                let area = &chart.block_areas[0];
                assert_eq!(area.appear_time, 1.25);
                assert_eq!(area.enable_time, 2.25);
                assert_eq!(area.rotate_events[0].time, 1.5);
                assert_eq!(area.rotate_events[0].ease, 13);
                assert_eq!(area.move_events[0].time, 2.5);
                assert_eq!(area.scale_events[0].ease_x, 13);
                assert!(area.is_subtract);
                assert_eq!(area.phase(1.), BlockPhase::Hidden);
                assert_eq!(area.phase(2.), BlockPhase::Disabled);
                assert_eq!(area.phase(2.25), BlockPhase::Active);
                assert_eq!(area.phase(4.5), BlockPhase::Disabled);
                assert_eq!(area.phase(5.5), BlockPhase::Hidden);
                for time in [1.25, 1.75, 2., 2.25, 3.25, 4.5, 5.5] {
                    assert_eq!(area.matrix(time, 16. / 9.), official.block_areas[0].matrix(time, 16. / 9.));
                    assert!(Zone::from_area(area, time, 16. / 9.) == Zone::from_area(&official.block_areas[0], time, 16. / 9.));
                }
            }
        }
    }

    #[test]
    fn texture_line_anchor_is_preserved_and_legacy_charts_stay_centred() {
        let mut source = chart_json(120.)["judgeLineList"][0].clone();
        let line: RPEJudgeLine = serde_json::from_value(source.clone()).unwrap();
        assert_eq!(line.anchor, [0.5, 0.5]);
        for anchor in [[0.5, 1.], [0.5, 0.], [-0.25, 1.5]] {
            source["anchor"] = json!(anchor);
            let line: RPEJudgeLine = serde_json::from_value(source.clone()).unwrap();
            assert_eq!(line.anchor, anchor);
        }
    }

    #[test]
    fn missing_and_empty_lists_preserve_rpe_and_malformed_blocks_are_reported() {
        let mut source = chart_json(120.);
        assert!(read_chart(source.clone()).unwrap().block_areas.is_empty());
        source["blockAreaList"] = json!([]);
        let chart = read_chart(source.clone()).unwrap();
        assert!(chart.block_areas.is_empty());
        assert_eq!(chart.lines[0].notes[0].time, 2.);
        source["blockAreaList"] = json!([{"topRightPercentage": "invalid"}]);
        assert!(read_chart(source).is_err());
    }
}

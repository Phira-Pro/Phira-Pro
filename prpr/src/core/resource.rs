use super::{MSRenderTarget, Matrix, ModIcon, ModIcons, Point, NOTE_WIDTH_RATIO_BASE};
use crate::{
    config::{Config, JudgeWindows},
    ext::{create_audio_manger, nalgebra_to_glm, SafeTexture},
    fs::FileSystem,
    info::ChartInfo,
    particle::{AtlasConfig, ColorCurve, Emitter, EmitterConfig},
};
use anyhow::{bail, Context, Result};
use macroquad::prelude::*;
use miniquad::{
    gl::{GLuint, GL_LINEAR},
    Texture, TextureWrap,
};
use sasa::{AudioClip, AudioManager, Sfx};
use serde::Deserialize;
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    ops::DerefMut,
    path::Path,
    sync::atomic::AtomicU32,
};

pub const MAX_SIZE: usize = 8192; // 每个批次的最大 quad 数。原值 64 会让高物量谱面每帧产生上千次 draw call。
pub static DPI_VALUE: AtomicU32 = AtomicU32::new(250);
pub const BUFFER_SIZE: usize = 1024;

#[inline]
fn default_scale() -> f32 {
    1.
}

#[inline]
fn default_duration() -> f32 {
    0.5
}

#[inline]
fn default_perfect() -> u32 {
    0xe1ffec9f
}

#[inline]
fn default_good() -> u32 {
    0xebb4e1ff
}

#[inline]
fn default_tinted() -> bool {
    true
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResPackInfo {
    pub name: String,
    pub author: String,

    pub hit_fx: (u32, u32),
    #[serde(default = "default_duration")]
    pub hit_fx_duration: f32,
    #[serde(default = "default_scale")]
    pub hit_fx_scale: f32,
    #[serde(default)]
    pub hit_fx_rotate: bool,
    #[serde(default)]
    pub hide_particles: bool,
    #[serde(default = "default_tinted")]
    pub hit_fx_tinted: bool,

    pub hold_atlas: (u16, u16),
    #[serde(rename = "holdAtlasMH")]
    pub hold_atlas_mh: (u16, u16),

    #[serde(default)]
    pub hold_keep_head: bool,
    #[serde(default)]
    pub hold_repeat: bool,
    #[serde(default)]
    pub hold_compact: bool,

    #[serde(default = "default_perfect")]
    color_perfect: u32,
    #[serde(default = "default_good")]
    color_good: u32,

    #[serde(default)]
    pub description: String,
}

fn parse_color_guess_alpha(c: u32) -> Color {
    if c > 0xffffff {
        Color::from_hex_argb(c)
    } else {
        Color::from_hex_rgb(c)
    }
}

impl ResPackInfo {
    pub fn verify(&self) -> Result<()> {
        if self.name.is_empty() {
            bail!("empty name");
        }
        if self.name.len() > 100 {
            bail!("name too long");
        }
        if self.description.len() > 1000 {
            bail!("description too long");
        }
        if !(1..=10240).contains(&self.hit_fx.0.saturating_mul(self.hit_fx.1)) {
            bail!("Invalid hit_fx");
        }
        Ok(())
    }
    pub fn color_perfect(&self) -> Color {
        parse_color_guess_alpha(self.color_perfect)
    }

    pub fn color_good(&self) -> Color {
        parse_color_guess_alpha(self.color_good)
    }

    pub fn fx_perfect(&self) -> Color {
        if self.hit_fx_tinted {
            self.color_perfect()
        } else {
            WHITE
        }
    }

    pub fn fx_good(&self) -> Color {
        if self.hit_fx_tinted {
            self.color_good()
        } else {
            WHITE
        }
    }
}

pub struct NoteStyle {
    pub click: SafeTexture,
    pub hold: SafeTexture,
    pub flick: SafeTexture,
    pub drag: SafeTexture,
    pub hold_body: Option<SafeTexture>,
    pub hold_atlas: (u16, u16),
    tiled_hold_body: std::cell::OnceCell<SafeTexture>,
}

impl NoteStyle {
    /// Build a repeatable body texture only when a tiling layout needs it.
    fn make_hold_body(&self) -> SafeTexture {
        // Finish pending draws before the texture readback changes GL bindings.
        unsafe { get_internal_gl() }.flush();
        let pixels = self.hold.get_texture_data();
        let width = self.hold.width() as u16;
        let height = self.hold.height() as u16;
        let atlas = self.hold_atlas;
        let body = Texture2D::from_rgba8(
            width,
            height - atlas.0 - atlas.1,
            &pixels.bytes[(atlas.0 as usize * width as usize * 4)..(pixels.bytes.len() - atlas.1 as usize * width as usize * 4)],
        );
        body.raw_miniquad_texture_handle()
            .set_wrap(unsafe { get_internal_gl() }.quad_context, TextureWrap::Repeat);
        SafeTexture::from(body).with_filter(GL_LINEAR)
    }

    pub fn tail_tile_texture(&self) -> &SafeTexture {
        self.hold_body
            .as_ref()
            .unwrap_or_else(|| self.tiled_hold_body.get_or_init(|| self.make_hold_body()))
    }

    pub fn verify(&self) -> Result<()> {
        if self.hold_atlas.0.saturating_add(self.hold_atlas.1) as f32 >= self.hold.height() {
            bail!("Invalid atlas");
        }
        Ok(())
    }

    #[inline]
    fn to_uv(&self, t: u16) -> f32 {
        t as f32 / self.hold.height()
    }

    pub fn hold_ratio(&self) -> f32 {
        self.hold.height() / self.hold.width()
    }

    pub fn hold_head_rect(&self) -> Rect {
        let sy = self.to_uv(self.hold_atlas.1);
        Rect::new(0., 1. - sy, 1., sy)
    }

    pub fn hold_body_rect(&self) -> Rect {
        let sy = self.to_uv(self.hold_atlas.0);
        let ey = 1. - self.to_uv(self.hold_atlas.1);
        Rect::new(0., sy, 1., ey - sy)
    }

    pub fn hold_tail_rect(&self) -> Rect {
        let ey = self.to_uv(self.hold_atlas.0);
        Rect::new(0., 0., 1., ey)
    }
}

pub struct ResourcePack {
    pub info: ResPackInfo,
    pub note_style: NoteStyle,
    pub note_style_mh: NoteStyle,
    pub sfx_click: AudioClip,
    pub sfx_drag: AudioClip,
    pub sfx_flick: AudioClip,
    pub ending: AudioClip,
    pub hit_fx: SafeTexture,
}

impl ResourcePack {
    pub async fn from_path<T: AsRef<Path>>(path: Option<T>) -> Result<Self> {
        Self::load(
            if let Some(path) = path {
                crate::fs::fs_from_file(path.as_ref())?
            } else {
                crate::fs::fs_from_assets("respack/")?
            }
            .deref_mut(),
        )
        .await
    }

    pub async fn load(fs: &mut dyn FileSystem) -> Result<Self> {
        macro_rules! load_tex {
            ($path:literal) => {
                SafeTexture::from(crate::loading_cpu::image(fs.load_file($path).await.with_context(|| format!("Missing {}", $path))?).await?)
                    .with_filter(GL_LINEAR)
            };
        }
        let info: ResPackInfo = serde_yaml::from_str(&String::from_utf8(fs.load_file("info.yml").await.context("Missing info.yml")?)?)?;
        info.verify()?;
        let mut note_style = NoteStyle {
            click: load_tex!("click.png"),
            hold: load_tex!("hold.png"),
            flick: load_tex!("flick.png"),
            drag: load_tex!("drag.png"),
            hold_body: None,
            hold_atlas: info.hold_atlas,
            tiled_hold_body: Default::default(),
        };
        note_style.verify()?;
        let mut note_style_mh = NoteStyle {
            click: load_tex!("click_mh.png"),
            hold: load_tex!("hold_mh.png"),
            flick: load_tex!("flick_mh.png"),
            drag: load_tex!("drag_mh.png"),
            hold_body: None,
            hold_atlas: info.hold_atlas_mh,
            tiled_hold_body: Default::default(),
        };
        note_style_mh.verify()?;

        if info.hold_repeat {
            fn get_body(style: &mut NoteStyle) {
                let pixels = style.hold.get_texture_data();
                let width = style.hold.width() as u16;
                let height = style.hold.height() as u16;
                let atlas = style.hold_atlas;
                let res = Texture2D::from_rgba8(
                    width,
                    height - atlas.0 - atlas.1,
                    &pixels.bytes[(atlas.0 as usize * width as usize * 4)..(pixels.bytes.len() - atlas.1 as usize * width as usize * 4)],
                );
                let context = unsafe { get_internal_gl() }.quad_context;
                res.raw_miniquad_texture_handle().set_wrap(context, TextureWrap::Repeat);
                style.hold_body = Some(res.into());
            }
            get_body(&mut note_style);
            get_body(&mut note_style_mh);
        }
        let hit_fx = crate::loading_cpu::image(fs.load_file("hit_fx.png").await.context("Missing hit_fx.png")?)
            .await?
            .into();

        macro_rules! load_clip {
            ($path:literal) => {{
                // Missing-file fallback order remains ogg, wav, mp3, asset.
                // A present but invalid clip still returns its decode error.
                let bytes = if let Ok(bytes) = fs.load_file(concat!($path, ".ogg")).await {
                    bytes
                } else if let Ok(bytes) = fs.load_file(concat!($path, ".wav")).await {
                    bytes
                } else if let Ok(bytes) = fs.load_file(concat!($path, ".mp3")).await {
                    bytes
                } else {
                    load_file(concat!($path, ".ogg")).await?
                };
                crate::loading_cpu::audio(bytes).await?
            }};
        }

        Ok(Self {
            info,
            note_style,
            note_style_mh,
            sfx_click: load_clip!("click"),
            sfx_drag: load_clip!("drag"),
            sfx_flick: load_clip!("flick"),
            ending: load_clip!("ending"),
            hit_fx,
        })
    }
}

pub struct ParticleEmitter {
    pub scale: f32,
    pub emitter: Emitter,
    pub emitter_square: Emitter,
    pub hide_particles: bool,
}

impl ParticleEmitter {
    pub fn new(res_pack: &ResourcePack, scale: f32, hide_particles: bool) -> Result<Self> {
        let colors_curve = {
            let start = WHITE;
            let mut mid = start;
            let mut end = start;
            mid.a *= 0.7;
            end.a = 0.;
            ColorCurve { start, mid, end }
        };
        let mut res = Self {
            scale: res_pack.info.hit_fx_scale,
            emitter: Emitter::new(EmitterConfig {
                local_coords: false,
                texture: Some(*res_pack.hit_fx),
                lifetime: res_pack.info.hit_fx_duration,
                lifetime_randomness: 0.0,
                initial_rotation_randomness: 0.0,
                initial_direction_spread: 0.0,
                initial_velocity: 0.0,
                atlas: Some(AtlasConfig::new(res_pack.info.hit_fx.0 as _, res_pack.info.hit_fx.1 as _, ..)),
                emitting: false,
                colors_curve,
                ..Default::default()
            }),
            emitter_square: Emitter::new(EmitterConfig {
                local_coords: false,
                lifetime: res_pack.info.hit_fx_duration,
                lifetime_randomness: 0.0,
                initial_direction_spread: 2. * std::f32::consts::PI,
                size_randomness: 0.3,
                emitting: false,
                initial_velocity: 2.5 * scale,
                initial_velocity_randomness: 1. / 10.,
                linear_accel: -6. / 1.,
                colors_curve,
                ..Default::default()
            }),
            hide_particles,
        };
        res.set_scale(scale);
        Ok(res)
    }

    pub fn emit_at(&mut self, pt: Vec2, rotation: f32, color: Color) {
        self.emitter.config.initial_rotation = rotation;
        self.emitter.config.base_color = color;
        self.emitter.emit(pt, 1);
        if !self.hide_particles {
            self.emitter_square.config.base_color = color;
            self.emitter_square.emit(pt, 4);
        }
    }

    pub fn draw(&mut self, dt: f32) {
        self.emitter.draw(vec2(0., 0.), dt);
        self.emitter_square.draw(vec2(0., 0.), dt);
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.emitter.config.size = self.scale * scale / 5.;
        self.emitter_square.config.size = self.scale * scale / 44.;
    }
}

#[derive(Default)]
struct NoteMeshes {
    meshes: Vec<(Vec<Vertex>, Vec<u16>)>,
    current: usize,
}

type NoteBufferMap = BTreeMap<(i8, GLuint), NoteMeshes>;

#[derive(Default)]
pub struct NoteBuffer(NoteBufferMap);

impl NoteBuffer {
    pub fn push(&mut self, key: (i8, GLuint), vertices: [Vertex; 4]) {
        let batch = self.0.entry(key).or_default();
        if batch.meshes.get(batch.current).is_some_and(|it| it.0.len() + 4 > MAX_SIZE * 4) {
            batch.current += 1;
        }
        if batch.current == batch.meshes.len() {
            batch.meshes.push(Default::default());
        }
        let last = &mut batch.meshes[batch.current];
        let i = last.0.len() as u16;
        last.0.extend_from_slice(&vertices);
        last.1.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    pub fn draw_all(&mut self) {
        // Continue the current target; geometry recording snapshots draw state.
        let gl = unsafe { get_internal_gl() }.quad_gl;
        gl.draw_mode(DrawMode::Triangles);
        // Retain per-texture allocations across frames. GL copies geometry
        // while recording it; clearing these buffers doesn't alter queued draws.
        for ((_, tex_id), batch) in &mut self.0 {
            if batch.meshes.first().is_none_or(|mesh| mesh.0.is_empty()) {
                continue;
            }
            gl.texture(Some(Texture2D::from_miniquad_texture(unsafe { Texture::from_raw_id(*tex_id, miniquad::TextureFormat::RGBA8) })));
            for mesh in &mut batch.meshes {
                if mesh.0.is_empty() {
                    break;
                }
                gl.geometry(&mesh.0, &mesh.1);
                mesh.0.clear();
                mesh.1.clear();
            }
            batch.current = 0;
        }
    }
}

pub type SfxMap = HashMap<String, Sfx>;

pub struct Resource {
    pub config: Config,
    pub windows: JudgeWindows,
    pub info: ChartInfo,
    pub aspect_ratio: f32,
    pub dpi: u32,
    pub last_vp: (i32, i32, i32, i32),
    pub note_width: f32,

    pub time: f64,

    pub alpha: f32,
    pub judge_line_color: Color,

    pub camera: Camera2D,

    pub background: SafeTexture,
    pub illustration: SafeTexture,
    pub icons: [SafeTexture; 8],
    pub mod_icons: ModIcons,
    pub res_pack: ResourcePack,
    pub player: SafeTexture,
    pub icon_back: SafeTexture,
    pub icon_retry: SafeTexture,
    pub icon_resume: SafeTexture,
    pub icon_proceed: SafeTexture,
    pub offset_indicator: SafeTexture,

    pub emitter: ParticleEmitter,

    pub audio: AudioManager,
    pub music: AudioClip,
    pub(crate) hide_covers: [Option<SafeTexture>; 2],
    pub track_length: f64,
    pub sfx_click: Sfx,
    pub sfx_drag: Sfx,
    pub sfx_flick: Sfx,

    pub extra_sfxs: SfxMap,

    pub chart_target: Option<MSRenderTarget>,
    pub(crate) chart_render_policy: super::render_lifetime::Policy,
    pub(crate) snapshot_blit_sources: Vec<(miniquad::RenderPass, bool)>,

    pub no_effect: bool,
    pub projected_chart: bool,

    pub note_buffer: RefCell<NoteBuffer>,

    pub model_stack: Vec<Matrix>,
}

macro_rules! loads {
    ($($path:literal),*) => {
        [$(loads!(@detail $path)),*]
    };

    (@detail $path:literal) => {
        Texture2D::from_image(&load_image($path).await?).into()
    };
}

impl Resource {
    pub async fn load_icons() -> Result<[SafeTexture; 8]> {
        Ok(loads![
            "rank/F.png",
            "rank/C.png",
            "rank/B.png",
            "rank/A.png",
            "rank/S.png",
            "rank/V.png",
            "rank/FC.png",
            "rank/phi.png"
        ])
    }
    pub async fn load_mod_icons() -> Result<ModIcons> {
        let mut icons = Vec::with_capacity(ModIcon::PATHS.len());
        for path in ModIcon::PATHS {
            icons.push(Texture2D::from_image(&load_image(path).await?).into());
        }
        Ok(icons.try_into().unwrap_or_else(|_| unreachable!("fixed Mod icon count")))
    }

    pub async fn new(
        config: Config,
        info: ChartInfo,
        mut fs: Box<dyn FileSystem>,
        player: Option<SafeTexture>,
        background: SafeTexture,
        illustration: SafeTexture,
        has_no_effect: bool,
    ) -> Result<Self> {
        macro_rules! load_tex {
            ($path:literal) => {
                SafeTexture::from(Texture2D::from_image(&load_image($path).await?))
            };
        }
        let res_pack = ResourcePack::from_path(config.res_pack_path.as_ref())
            .await
            .context("Failed to load resource pack")?;
        // Start from the requested ratio; update_size applies adaptive fitting
        // to the actual scene viewport before drawing or processing input.
        let (aspect_ratio, _) = crate::viewport::playfield(crate::ext::get_viewport(), info.aspect_ratio, config.aspect_ratio, true);
        let camera = Camera2D {
            target: vec2(0., 0.),
            zoom: vec2(1., -aspect_ratio),
            ..Default::default()
        };

        let mut audio = create_audio_manger(&config)?;
        let music = crate::loading_cpu::audio(fs.load_file(&info.music).await?).await?;
        let hide_covers = super::hide_cover::load(&config);
        let track_length = music.length();
        let buffer_size = Some(BUFFER_SIZE);
        let sfx_click = audio.create_sfx(res_pack.sfx_click.clone(), buffer_size)?;
        let sfx_drag = audio.create_sfx(res_pack.sfx_drag.clone(), buffer_size)?;
        let sfx_flick = audio.create_sfx(res_pack.sfx_flick.clone(), buffer_size)?;

        let note_width = config.note_scale * NOTE_WIDTH_RATIO_BASE as f32;
        let note_scale = config.note_scale;

        let emitter = ParticleEmitter::new(&res_pack, note_scale, res_pack.info.hide_particles)?;

        let no_effect = config.disable_effect || has_no_effect;

        macroquad::window::gl_set_drawcall_buffer_capacity(MAX_SIZE * 4, MAX_SIZE * 6);
        let windows = config.judge_windows();
        Ok(Self {
            config,
            windows,
            info,
            aspect_ratio,
            dpi: DPI_VALUE.load(std::sync::atomic::Ordering::SeqCst),
            last_vp: (0, 0, 0, 0),
            note_width,

            time: 0.,

            alpha: 1.,
            judge_line_color: res_pack.info.fx_perfect(),

            camera,

            background,
            illustration,
            icons: Self::load_icons().await?,
            mod_icons: Self::load_mod_icons().await?,
            res_pack,
            player: if let Some(player) = player { player } else { load_tex!("player.jpg") },
            icon_back: load_tex!("back.png").with_mipmap(),
            icon_retry: load_tex!("retry.png").with_mipmap(),
            icon_resume: load_tex!("resume.png"),
            icon_proceed: load_tex!("proceed.png").with_mipmap(),
            offset_indicator: load_tex!("offset_indicator.png"),

            emitter,

            audio,
            music,
            track_length,
            hide_covers,
            sfx_click,
            sfx_drag,
            sfx_flick,
            extra_sfxs: SfxMap::new(),

            chart_target: None,
            chart_render_policy: super::render_lifetime::Policy::LEGACY,
            snapshot_blit_sources: Vec::new(),

            no_effect,
            projected_chart: false,

            note_buffer: RefCell::new(NoteBuffer::default()),

            model_stack: vec![Matrix::identity()],
        })
    }

    pub fn create_sfx(&mut self, clip: AudioClip) -> Result<Sfx> {
        self.audio.create_sfx(clip, Some(BUFFER_SIZE))
    }

    pub fn emit_at_origin(&mut self, rotation: f32, color: Color) {
        if !self.config.particle {
            return;
        }
        let pt = self.world_to_screen(Point::default());
        self.emitter.emit_at(
            vec2(if self.config.flip_x() { -pt.x } else { pt.x }, -pt.y),
            if self.res_pack.info.hit_fx_rotate { rotation.to_radians() } else { 0. },
            color,
        );
    }

    pub fn update_size(&mut self, vp: (i32, i32, i32, i32)) -> bool {
        let (aspect_ratio, fitted) = crate::viewport::playfield(vp, self.info.aspect_ratio, self.config.aspect_ratio, self.info.force_aspect_ratio);
        let resized = self.last_vp != vp;
        let needs_target = !self.no_effect || self.config.sample_count != 1;
        let target_changed = needs_target != self.chart_target.is_some();
        if !resized
            && !target_changed
            && self.aspect_ratio == aspect_ratio
            && self.camera.zoom.y == -aspect_ratio
            && self.camera.viewport == Some(fitted)
        {
            return false;
        }
        self.last_vp = vp;
        if resized || target_changed {
            self.snapshot_blit_sources.clear();
            self.chart_target = needs_target
                .then(|| MSRenderTarget::with_policy((vp.2.max(1) as u32, vp.3.max(1) as u32), self.config.sample_count, self.chart_render_policy));
        }
        self.aspect_ratio = aspect_ratio;
        self.camera.zoom.y = -aspect_ratio;
        self.camera.viewport = Some(fitted);
        true
    }

    pub(crate) fn invalidate_render_surface(&mut self) {
        self.last_vp = (-1, -1, -1, -1);
    }

    pub(crate) fn refresh_chart_render_policy(&mut self, policy: super::render_lifetime::Policy) {
        if self.chart_render_policy != policy {
            self.chart_render_policy = policy;
            self.invalidate_render_surface();
        }
    }

    pub fn world_to_screen(&self, pt: Point) -> Point {
        self.model_stack.last().unwrap().transform_point(&pt)
    }

    pub fn screen_to_world(&self, pt: Point) -> Point {
        self.model_stack.last().unwrap().try_inverse().unwrap().transform_point(&pt)
    }

    #[inline]
    pub fn with_model(&mut self, model: Matrix, f: impl FnOnce(&mut Self)) {
        let model = self.model_stack.last().unwrap() * model;
        self.model_stack.push(model);
        f(self);
        self.model_stack.pop();
    }

    #[inline]
    pub fn apply_model(&mut self, f: impl FnOnce(&mut Self)) {
        self.apply_model_of(&self.model_stack.last().unwrap().clone(), f);
    }

    #[inline]
    pub fn apply_model_of(&mut self, mat: &Matrix, f: impl FnOnce(&mut Self)) {
        unsafe { get_internal_gl() }.quad_gl.push_model_matrix(nalgebra_to_glm(mat));
        f(self);
        unsafe { get_internal_gl() }.quad_gl.pop_model_matrix();
    }
}

use super::*;
use crate::{dir, get_data};
use anyhow::{Context, Result};
use prpr::scene::{request_file, request_input, return_file, return_input, show_error, show_message, take_file, take_input, NextScene};
use std::{borrow::Cow, time::Instant};

impl RenderPage {
    pub fn new() -> Self {
        let prefs = load_prefs();
        let resource_packs = resource_pack::choices(get_data(), &PathBuf::from(dir::respacks().unwrap_or_default()), &prefs.resource_pack);
        let index = resource_packs
            .iter()
            .position(|choice| choice.selection == prefs.resource_pack)
            .unwrap_or(0);
        let resource_pack_selector = crate::popup::ChooseButton::new()
            .with_compact_popup()
            .with_control_text_size(0.34)
            .with_options(resource_packs.iter().map(|choice| choice.label.clone()).collect())
            .with_selected(index);
        let resolution_selector = crate::popup::ChooseButton::new()
            .with_compact_popup()
            .with_control_text_size(0.34)
            .with_popup_height(0.50)
            .with_options(
                std::iter::once("Custom…".into())
                    .chain(RESOLUTION_PRESETS.iter().map(|[width, height]| format!("{width} × {height}")))
                    .collect(),
            )
            .with_selected(prefs.resolution_choice());
        Self {
            prefs,
            resource_packs,
            resolution_selector,
            resource_pack_selector,
            selected: None,
            replay: None,
            pick_replay_request: false,
            pick_request: false,
            category: settings::Category::Output,
            scroll: Scroll::new(),
            status_scroll: Scroll::new(),
            tabs: std::array::from_fn(|_| DRectButton::new().with_radius(0.006)),
            fields: settings::FIELDS.iter().map(|_| DRectButton::new().with_radius(0.006)).collect(),
            pick: DRectButton::new().with_radius(0.008),
            pick_replay: DRectButton::new().with_radius(0.008),
            clear_replay: DRectButton::new().with_radius(0.008),
            start: DRectButton::new().with_radius(0.008),
            open: DRectButton::new().with_radius(0.008),
            encoder_button: DRectButton::new().with_radius(0.006),
            #[cfg(any(target_os = "windows", target_os = "android"))]
            ffmpeg: ffmpeg::Ffmpeg::new(),
            job: Job::Idle,
        }
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.job, Job::Loading(_) | Job::Rendering { .. })
    }

    pub(super) fn has_ppr_replay(&self) -> bool {
        self.replay.as_ref().and_then(|replay| replay.path.extension()).is_some_and(|ext| ext == "ppr")
    }
    fn out_dir(&self) -> PathBuf {
        #[cfg(target_os = "ios")]
        {
            use objc2_foundation::{NSSearchPathDirectory, NSSearchPathDomainMask, NSSearchPathForDirectoriesInDomains};
            let dirs = NSSearchPathForDirectoriesInDomains(NSSearchPathDirectory::DocumentDirectory, NSSearchPathDomainMask::UserDomainMask, true);
            if let Some(dir) = dirs.firstObject() {
                return PathBuf::from(dir.to_string()).join("render");
            }
        }
        if self.prefs.out_dir.is_empty() {
            data_root().join("render")
        } else {
            PathBuf::from(&self.prefs.out_dir)
        }
    }
    fn chart_path(&self) -> Option<PathBuf> {
        Some(PathBuf::from(dir::charts().ok()?).join(&self.selected.as_ref()?.local_path))
    }
    fn output_path(&self) -> Option<PathBuf> {
        let selected = self.selected.as_ref()?;
        let suffix = if self.replay.is_some() { "-replay" } else { "" };
        Some(
            self.out_dir()
                .join(format!("{} [{:.1}]{suffix}.mp4", sanitize(&selected.name), selected.difficulty)),
        )
    }
    fn options(&self) -> Result<VideoOptions> {
        let [width, height] = self.prefs.dimensions();
        let pass_rate_path = self.selected.as_ref().filter(|_| self.has_ppr_replay() && self.prefs.visuals.show_pass_rate)
            .map(|item| crate::pass_rate::path(&item.local_path)).transpose()?;
        Ok(VideoOptions {
            width,
            height,
            fps: FPS_CHOICES[self.prefs.fps],
            hitsound: self.prefs.hitsound,
            show_hud: self.prefs.hud,
            sample_count: get_data().config.sample_count.max(1),
            res_pack_path: self.prefs.resource_pack.resolve(get_data(), &PathBuf::from(dir::respacks()?))?,
            visuals: self.prefs.visuals.clone(),
            pass_rate_path,
            presentation: self.prefs.presentation.clone(),
            #[cfg(any(target_os = "windows", target_os = "android"))]
            ffmpeg_path: self.ffmpeg.path().map(std::path::Path::to_owned),
            ..Default::default()
        })
    }
    fn changed(&mut self) {
        save_prefs(&self.prefs);
    }
    fn cancel(&mut self) {
        if let Job::Rendering { renderer, .. } = &mut self.job {
            renderer.cancel();
        }
        self.job = Job::Idle;
    }

    fn start_export(&mut self) -> Result<()> {
        if self.busy() {
            self.cancel();
            return Ok(());
        }
        #[cfg(any(target_os = "windows", target_os = "android"))]
        if self.ffmpeg.path().is_none() {
            show_message("Install FFmpeg on the Output page and wait for the check to finish");
            self.category = settings::Category::Output;
            return Ok(());
        }
        let Some(chart) = self.chart_path() else {
            show_message("Choose a chart first");
            return Ok(());
        };
        let out = self.output_path().context("Couldn't generate the video file name")?;
        let options = self.options()?;
        options.validate()?;
        self.job = Job::Loading(if let Some(path) = self.replay.as_ref().map(|replay| replay.path.clone()) {
            let chart_id = self.selected.as_ref().and_then(|selected| selected.chart_id);
            Box::pin(async move {
                let replay = crate::scene::replay::VideoReplay::load(path, &chart, chart_id).await?;
                ChartVideoRenderer::new_with_replay(chart, options, out, Box::new(replay)).await
            })
        } else {
            Box::pin(ChartVideoRenderer::new(chart, options, out))
        });
        Ok(())
    }

    fn activate_field(&mut self, field: settings::Field) -> Result<()> {
        if field == settings::Field::PassRate && !self.has_ppr_replay() {
            return Ok(());
        }
        use settings::Kind;
        let (_, kind, _, _) = field.info();
        match kind {
            Kind::Text | Kind::Number => {
                let input = inputbox::InputBox::new().default_text(settings::input_value(&self.prefs, field));
                request_input(format!("video-field-{}", field as usize), input);
            }
            Kind::Folder => {
                #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
                if let Some(path) = rfd::FileDialog::new().set_title("Choose the video output folder").pick_folder() {
                    self.prefs.out_dir = path.display().to_string();
                    self.changed();
                }
                #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
                show_message("This platform uses the default video output folder");
            }
            Kind::Avatar => request_file("render-avatar"),
            Kind::Font => request_file("render-font"),
            _ => {
                settings::change(&mut self.prefs, field, None)?;
                self.changed();
            }
        }
        Ok(())
    }

    fn advance(&mut self, painter: &mut prpr::ui::TextPainter) {
        unsafe { get_internal_gl() }.flush();
        let mut complete = false;
        let mut failure = None;
        if let Job::Rendering { renderer, .. } = &mut self.job {
            let started = Instant::now();
            while !renderer.finished() {
                if let Err(err) = renderer.render_next_frame(painter) {
                    failure = Some(format!("{err:#}"));
                    break;
                }
                if started.elapsed() >= BUDGET {
                    break;
                }
            }
            complete = renderer.finished();
        }
        if let Some(err) = failure {
            self.job = Job::Failed(err);
        } else if complete {
            let job = std::mem::replace(&mut self.job, Job::Idle);
            if let Job::Rendering { renderer, started } = job {
                let frames = renderer.progress().0;
                self.job = match renderer.finish() {
                    Ok(path) => Job::Done {
                        path: publish_output(path),
                        frames,
                        secs: started.elapsed().as_secs_f64(),
                    },
                    Err(err) => Job::Failed(format!("{err:#}")),
                };
            }
        }
        unsafe { get_internal_gl() }.flush();
    }
}

impl Page for RenderPage {
    fn next_scene(&mut self, _: &mut SharedState) -> NextScene {
        if std::mem::take(&mut self.pick_replay_request) {
            NextScene::Overlay(Box::new(ReplayManager::render_picker()))
        } else {
            NextScene::None
        }
    }

    fn on_result(&mut self, result: Box<dyn std::any::Any>, _: &mut SharedState) -> Result<()> {
        if let Ok(replay) = result.downcast::<RenderReplay>() {
            self.replay = Some(*replay);
        }
        Ok(())
    }

    fn enter(&mut self, _s: &mut SharedState) -> Result<()> {
        if !self.busy() {
            self.resource_packs = resource_pack::choices(get_data(), &PathBuf::from(dir::respacks()?), &self.prefs.resource_pack);
            self.resource_pack_selector
                .set_options(self.resource_packs.iter().map(|choice| choice.label.clone()).collect());
            let index = self
                .resource_packs
                .iter()
                .position(|choice| choice.selection == self.prefs.resource_pack)
                .unwrap_or(0);
            self.resource_pack_selector.set_selected(index);
        }
        Ok(())
    }

    fn label(&self) -> Cow<'static, str> {
        "Chart rendering".into()
    }
    fn can_play_bgm(&self) -> bool {
        !self.busy()
    }
    fn take_render_picker_request(&mut self) -> bool {
        std::mem::take(&mut self.pick_request)
    }
    fn on_render_chart_picked(&mut self, local_path: String) {
        if let Some(chart) = get_data().charts.iter().find(|c| c.local_path == local_path) {
            self.selected = Some(Selected {
                local_path,
                chart_id: chart.info.id,
                name: chart.info.name.clone(),
                difficulty: chart.info.difficulty,
                subtitle: [chart.info.composer.as_str(), chart.info.level.as_str(), chart.info.charter.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / "),
            });
        }
    }

    fn update(&mut self, s: &mut SharedState) -> Result<()> {
        self.scroll.update(s.t);
        self.status_scroll.update(s.t);
        self.resolution_selector.update(s.t);
        if self.resolution_selector.changed() && !self.busy() {
            match self.resolution_selector.selected() {
                0 => {
                    self.resolution_selector.set_selected(self.prefs.resolution_choice());
                    request_input(
                        format!("video-field-{}", settings::Field::Resolution as usize),
                        inputbox::InputBox::new()
                            .title("Custom resolution")
                            .prompt("Enter pixel dimensions as width×height")
                            .default_text(self.prefs.resolution_text()),
                    );
                }
                index => {
                    self.prefs.resolution = Some(RESOLUTION_PRESETS[index - 1]);
                    self.changed();
                }
            }
        }
        self.resource_pack_selector.update(s.t);
        if self.resource_pack_selector.changed() && !self.busy() {
            if let Some(choice) = self.resource_packs.get(self.resource_pack_selector.selected()) {
                self.prefs.resource_pack = choice.selection.clone();
                self.changed();
            }
        }
        #[cfg(any(target_os = "windows", target_os = "android"))]
        self.ffmpeg.update();
        if let Some((id, text)) = take_input() {
            if let Some(field) = id
                .strip_prefix("video-field-")
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| settings::FIELDS.get(i))
                .copied()
            {
                if !self.busy() {
                    match settings::change(&mut self.prefs, field, Some(&text)) {
                        Ok(()) => {
                            if field == settings::Field::Resolution {
                                self.resolution_selector.set_selected(self.prefs.resolution_choice());
                            }
                            self.changed();
                        }
                        Err(err) => {
                            show_message(format!("Settings not saved: {err}"));
                        }
                    }
                }
            } else {
                return_input(id, text);
            }
        }
        if let Some((id, path)) = take_file() {
            if id == "render-avatar" {
                if !path.is_empty() && !self.busy() {
                    self.prefs.presentation.result.avatar = Some(path.into());
                    self.changed();
                }
            } else if id == "render-font" {
                if !path.is_empty() && !self.busy() {
                    self.prefs.presentation.font = Some(path.into());
                    self.changed();
                }
            } else {
                return_file(id, path);
            }
        }
        if let Job::Loading(future) = &mut self.job {
            if let Some(result) = prpr::ext::poll_future(future.as_mut()) {
                self.job = match result {
                    Ok(renderer) => Job::Rendering {
                        renderer,
                        started: Instant::now(),
                    },
                    Err(err) => Job::Failed(format!("{err:#}")),
                };
            }
        }
        Ok(())
    }

    fn touch(&mut self, touch: &Touch, s: &mut SharedState) -> Result<bool> {
        let t = s.t;
        if self.resolution_selector.top_touch(touch, t) || self.resource_pack_selector.top_touch(touch, t) {
            return Ok(true);
        }
        if self.scroll.touch(touch, t) || self.status_scroll.touch(touch, t) {
            for button in self.tabs.iter_mut().chain(self.fields.iter_mut()) {
                button.cancel(t);
            }
            for button in [&mut self.pick, &mut self.pick_replay, &mut self.clear_replay, &mut self.start, &mut self.open, &mut self.encoder_button] {
                button.cancel(t);
            }
            return Ok(true);
        }
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if tab.touch(touch, t) {
                self.category = settings::CATEGORIES[i];
                self.scroll.y_scroller.reset();
                return Ok(true);
            }
        }
        if self.start.touch(touch, t) {
            if let Err(err) = self.start_export() {
                show_error(err);
            }
            return Ok(true);
        }
        if !self.busy() && self.pick.touch(touch, t) {
            self.pick_request = true;
            return Ok(true);
        }
        if !self.busy() && self.clear_replay.touch(touch, t) {
            self.replay = None;
            return Ok(true);
        }
        if !self.busy() && self.pick_replay.touch(touch, t) {
            self.pick_replay_request = true;
            return Ok(true);
        }
        if self.open.touch(touch, t) {
            #[cfg(target_os = "ios")]
            show_message("Exported videos are in Files → On My iPhone / iPad → Phira Pro → render");
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                let path = self.out_dir();
                std::fs::create_dir_all(&path)?;
                if let Err(err) = open_in_file_manager(&path) {
                    show_error(err.into());
                }
            }
            return Ok(true);
        }
        if self.scroll.contains(touch) && !self.busy() {
            if self.category == settings::Category::Output
                && (self.resolution_selector.touch(touch, t) || self.resource_pack_selector.touch(touch, t))
            {
                return Ok(true);
            }
            #[cfg(any(target_os = "windows", target_os = "android"))]
            if self.encoder_button.touch(touch, t) {
                self.ffmpeg.action();
                return Ok(true);
            }
            for (i, button) in self.fields.iter_mut().enumerate() {
                if button.touch(touch, t) {
                    if let Err(err) = self.activate_field(settings::FIELDS[i]) {
                        show_message(format!("Settings not saved: {err}"));
                    }
                    return Ok(true);
                }
            }
        } else {
            for button in &mut self.fields {
                button.cancel(t);
            }
            self.encoder_button.cancel(t);
        }
        Ok(false)
    }

    fn render(&mut self, ui: &mut prpr::ui::Ui, s: &mut SharedState) -> Result<()> {
        let camera = ui.camera();
        self.advance(ui.text_painter);
        set_camera(&camera);
        self.render_view(ui, s);
        Ok(())
    }

    fn render_top(&mut self, ui: &mut prpr::ui::Ui, s: &mut SharedState) -> Result<()> {
        self.resource_pack_selector.render_top(ui, s.t, 1.);
        self.resolution_selector.render_top(ui, s.t, 1.);
        Ok(())
    }
}

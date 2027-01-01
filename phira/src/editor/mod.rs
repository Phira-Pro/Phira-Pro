//! RPEN integration point. Editor persistence and UI live outside game modules.
mod platform;
mod assets;
mod trial;
mod library;
mod preview;

use crate::page::{NextPage, Page, SharedState};
use anyhow::{Context, Result};
use macroquad::prelude::*;
use prpr::{
    ext::poll_future,
    scene::{NextScene, Scene},
    ui::{DRectButton, Ui},
};
use rpen_host::{EditorEvent, EditorHost};
use std::{borrow::Cow, future::Future, path::PathBuf, pin::Pin};

type Opening = Pin<Box<dyn Future<Output = Result<(EditorHost, PathBuf)>>>>;
type Loading = Pin<Box<dyn Future<Output = Result<Box<dyn Scene>>>>>;
pub(crate) struct EditorPage {
    opening: Option<Opening>,
    prepared: Option<(EditorHost, PathBuf)>,
    host: Option<EditorHost>,
    window: Option<platform::Window>,
    loading: Option<Loading>,
    next_scene: Option<NextScene>,
    next_page: NextPage,
    status: String,
    initialized: bool,
    trial_active: bool,
    reopen: DRectButton,
    library: library::LibraryAdapter,
    preview: preview::Preview,
}
impl EditorPage {
    pub fn new() -> Self {
        Self {
            opening: None,
            prepared: None,
            host: None,
            window: None,
            loading: None,
            next_scene: None,
            next_page: NextPage::None,
            status: "Preparing the offline chart editor".into(),
            initialized: false,
            trial_active: false,
            reopen: DRectButton::new(),
            library: library::LibraryAdapter::default(),
            preview: preview::Preview::default(),
        }
    }
}
async fn prepare() -> Result<(EditorHost, PathBuf)> {
    let root = PathBuf::from(crate::dir::root()?).join("editor");
    let assets = root.join(format!("runtime-{}-raw-v2", env!("PHIRA_BUILD_NUMBER")));
    let manifest = assets::load("files.json")
        .await
        .context("Chart editor assets aren't available; use a build that includes the RPEN chart editor")?;
    let index: serde_json::Value = serde_json::from_slice(&manifest)?;
    let names: Vec<String> = serde_json::from_value(index["files"].clone())?;
    // Comparing the manifest also detects rebuilt resources with the same build
    // number, so local iteration cannot silently keep an older frontend.
    if std::fs::read(assets.join(".complete")).ok().as_deref() != Some(manifest.as_slice())
        || names.iter().any(|name| !assets.join(name).is_file()) {
        for name in names {
            anyhow::ensure!(
                !name.contains(['\\', ':'])
                    && std::path::Path::new(&name)
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_))),
                "Invalid editor asset path"
            );
            let bytes = assets::load(&name).await?;
            let path = assets.join(&name);
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(path, bytes)?;
        }
        std::fs::write(assets.join(".complete"), &manifest)?;
    }
    let host = EditorHost::start(assets, root.clone())?;
    Ok((host, root.join("browser")))
}
impl Page for EditorPage {
    fn label(&self) -> Cow<'static, str> {
        "Chart editor".into()
    }
    fn can_play_bgm(&self) -> bool {
        false
    }
    fn enter(&mut self, _: &mut SharedState) -> Result<()> {
        if !self.initialized {
            self.opening = Some(Box::pin(prepare()));
            self.initialized = true;
        } else if self.trial_active {
            self.resume()?;
        }
        Ok(())
    }
    fn update(&mut self, s: &mut SharedState) -> Result<()> {
        if self.window.as_ref().is_some_and(platform::Window::close_requested) {
            self.window = None;
            self.host = None;
            self.next_page = NextPage::Pop;
            return Ok(());
        }
        if let Some(task) = &mut self.opening {
            if let Some(result) = poll_future(task.as_mut()) {
                self.opening = None;
                match result {
                    Ok((host, profile)) => {
                        self.prepared = Some((host, profile));
                    }
                    Err(error) => self.status = format!("Couldn't prepare the editor: {error}"),
                }
            }
        }
        // Let the native page finish its transition before covering it with a WebView.
        if !s.fader.transiting() {
            if let Some((host, profile)) = self.prepared.take() {
                match platform::Window::open(host.url.clone(), profile) {
                    Ok(window) => {
                        self.window = Some(window);
                        self.status = "RPEN editor opened".into();
                    }
                    Err(error) => { self.status = error.to_string(); return Ok(()); },
                };
                self.host = Some(host);
            }
        }
        if let Some(error) = self.window.as_ref().and_then(platform::Window::error) {
            self.status = error;
        }
        if let Some(task) = &mut self.loading {
            if let Some(result) = poll_future(task.as_mut()) {
                self.loading = None;
                match result {
                    Ok(scene) => {
                        self.trial_active = true;
                        self.next_scene = Some(NextScene::Overlay(scene));
                    }
                    Err(error) => {
                        self.status = format!("Failed to load playtest: {error}");
                        if let Some(host) = &self.host {
                            host.resume(Some(self.status.clone()));
                        }
                        if let Some(window) = &self.window {
                            window.visible(true);
                        }
                    }
                }
            }
        }
        if let Some(event) = self.host.as_ref().and_then(EditorHost::poll) {
            match event {
                EditorEvent::Play { request, bytes } => {
                    if self.loading.is_none() && !self.trial_active {
                        self.status = "Loading playtest snapshot".into();
                        self.host.as_ref().unwrap().playing();
                        if let Some(window) = &self.window {
                            window.visible(false);
                        }
                        self.loading = Some(Box::pin(trial::load(bytes, request)));
                    }
                }
                EditorEvent::Close => {
                    self.window = None;
                    self.host = None;
                    self.next_page = NextPage::Pop;
                }
                EditorEvent::Export { name, bytes } => crate::replay::request_export_bytes(name, bytes),
                EditorEvent::Library { id, request, bytes } => {
                    self.library.request(self.host.as_ref().unwrap(), id, request, bytes);
                }
            }
        }
        crate::replay::poll_export();
        if let Some(host) = &self.host {
            self.library.update(host, s);
            if !self.trial_active && self.loading.is_none() { self.preview.update(&host.preview()); }
        }
        Ok(())
    }
    fn resume(&mut self) -> Result<()> {
        if self.trial_active {
            self.trial_active = false;
            self.status = "Back to the chart editor".into();
            if let Some(host) = &self.host {
                host.resume(None);
            }
            if let Some(window) = &self.window {
                window.visible(true);
            }
        }
        Ok(())
    }
    fn exit(&mut self) -> Result<()> {
        self.preview = preview::Preview::default();
        self.window = None;
        self.host = None;
        Ok(())
    }
    fn on_back_pressed(&mut self, _: &mut SharedState) -> bool {
        if let Some(host) = self.host.as_ref().filter(|_| self.window.is_some()) {
            host.request_close();
            if let Some(window) = &self.window {
                window.visible(true);
            }
            true
        } else {
            false
        }
    }
    fn touch(&mut self, touch: &Touch, s: &mut SharedState) -> Result<bool> {
        if self.reopen.touch(touch, s.t) {
            if let Some(window) = &self.window {
                window.visible(true);
            }
            if self.window.is_none() && self.opening.is_none() { self.opening = Some(Box::pin(prepare())); }
            return Ok(true);
        }
        Ok(false)
    }
    fn render(&mut self, ui: &mut Ui, s: &mut SharedState) -> Result<()> {
        if !self.trial_active && self.loading.is_none() {
            if let Some(host) = &self.host { self.preview.render(&host.preview(), ui.text_painter); }
        }
        let t = s.t;
        s.render_fader(ui, |ui| {
            let r = ui.content_rect();
            ui.text("RPEN chart editor").pos(r.x + 0.04, r.y + 0.04).size(0.7).draw();
            ui.text(&self.status).pos(r.x + 0.04, r.y + 0.17).size(0.42).max_width(r.w - 0.08).draw();
            ui.text("Projects, assets, and extensions are stored in a separate editor folder. After a playtest you return to where you were editing.")
                .pos(r.x + 0.04, r.y + 0.27)
                .size(0.36)
                .max_width(r.w - 0.08)
                .draw();
            if !self.trial_active {
                self.reopen
                    .render_text(ui, Rect::new(r.x + 0.04, r.y + 0.4, 0.5, 0.1), t, if self.window.is_some() { "Back to editor" } else { "Reopen" }, 0.42, false);
            }
        });
        Ok(())
    }
    fn next_page(&mut self) -> NextPage {
        std::mem::take(&mut self.next_page)
    }
    fn next_scene(&mut self, _: &mut SharedState) -> NextScene {
        self.next_scene.take().unwrap_or_default()
    }
}

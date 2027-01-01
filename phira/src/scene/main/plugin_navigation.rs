//! Execute native navigation only after a host-tested button press and release.
//! No Rhai code is running while we change the page stack or load a chart.
use super::*;
use crate::plugins::ui::{self, Destination, Navigation};
use prpr::{
    ext::{poll_future, BLACK_TEXTURE},
    scene::{request_input, return_input, take_input, LocalSceneTask},
};

#[derive(Default)]
pub(super) struct Navigator {
    pub page: Option<NextPage>,
    loading: LocalSceneTask,
    ready: Option<NextScene>,
    pub in_scene: bool,
    search: Option<(String, Destination)>,
}

impl Navigator {
    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.ready.is_some()
    }

    pub fn update(&mut self) {
        if let Some((owner, target)) = &self.search {
            if let Some((id, text)) = take_input() {
                let pending = if *target == Destination::ModSearch {
                    "plugin_mod_search"
                } else {
                    "plugin_library_search"
                };
                if id == pending {
                    ui::search(owner, *target, Some(&text));
                    self.search = None;
                } else {
                    return_input(id, text);
                }
            }
        }
        if let Some(result) = self.loading.as_mut().and_then(|task| poll_future(task.as_mut())) {
            self.loading = None;
            match result {
                Ok(scene) => self.ready = Some(scene),
                Err(err) => show_error(err.context(itl!("nav-load-failed"))),
            }
        }
    }

    pub fn take_scene(&mut self) -> Option<NextScene> {
        let next = self.ready.take()?;
        self.in_scene = true;
        Some(next)
    }
}

// The old page fader draws both native pages at once. A replaced library or
// private plugin page instead enters atomically and uses its own timeline.
pub(super) fn atomic_page(page: &dyn Page, state: &SharedState) -> bool {
    page.themed() || !page.plugin_route().is_empty() || (ui::custom_transitions() && page.plugin_page(state) == Some(crate::hud::PageId::Library))
}

impl MainScene {
    pub(super) fn back(&mut self) -> Result<()> {
        if self.pages.len() > 1 && !self.pages.last_mut().unwrap().on_back_pressed(&mut self.state) {
            if self.pages.len() == 2 {
                self.state.menu_music.set_low_pass(0.)?;
            }
            self.pop()?;
        }
        Ok(())
    }

    pub(super) fn navigate(&mut self, action: Navigation) -> Result<()> {
        use Destination::*;
        let Navigation {
            target,
            owner,
            route,
            chart,
            mods,
        } = action;
        if !matches!(target, Play | Detail | Search | ModSearch | Back | Home) {
            anyhow::ensure!(self.pages.len() < 16, itl!("nav-limit"));
        }
        match target {
            Back => self.back()?,
            Home => {
                while self.pages.len() > 1 {
                    self.pages.pop().unwrap().exit()?;
                }
                self.state.menu_music.set_low_pass(0.)?;
                self.state.menu_music.set_active(true)?;
                self.pages[0].enter(&mut self.state)?;
                ui::reset();
            }
            Page => {
                let panel = crate::page::plugins::PluginPanel::custom(owner, route);
                self.navigator.page = Some(NextPage::Overlay(Box::new(panel)));
            }
            NativeLibrary => {
                let library = crate::page::LibraryPage::new(self.icons.clone(), self.state.icons.clone())?.native_only();
                self.navigator.page = Some(NextPage::Overlay(Box::new(library)));
            }
            Search | ModSearch => {
                let value = ui::search(&owner, target, None).context(itl!("nav-search-closed"))?;
                self.navigator.search = Some((owner, target));
                let (id, title) = if target == ModSearch {
                    ("plugin_mod_search", itl!("search-mods"))
                } else {
                    ("plugin_library_search", itl!("search-charts"))
                };
                request_input(id, inputbox::InputBox::new().title(title.as_ref()).default_text(value));
            }
            Play | Detail => {
                let c = ui::library::resolve(&chart, &get_data().charts).context(itl!("nav-chart-changed"))?;
                let path = &c.local_path;
                if let Some(embedded) = path.strip_prefix(':') {
                    anyhow::ensure!(embedded.split_once(':').is_some(), itl!("nav-embedded"));
                } else {
                    anyhow::ensure!(
                        !path.is_empty() && std::path::Path::new(path).components().all(|c| matches!(c, Component::Normal(_))),
                        itl!("nav-invalid-path")
                    );
                    anyhow::ensure!(std::path::Path::new(&dir::charts()?).join(path).exists(), itl!("nav-not-found"));
                    if let Some(id) = path.strip_prefix("download/") {
                        anyhow::ensure!(id.parse::<i32>().is_ok(), itl!("nav-invalid-id"));
                    }
                }
                prpr::ui::button_hit_large();
                if target == Play {
                    self.navigator.loading = SongScene::launch_from_library(c, mods)?;
                } else {
                    let item = ChartItem {
                        info: c.info.clone(),
                        local_path: Some(path.clone()),
                        illu: crate::page::Illustration::from_done(BLACK_TEXTURE.clone()),
                        chart_type: crate::page::ChartType::Imported,
                    };
                    let scene = SongScene::new(item, Some(path.clone()), self.icons.clone(), self.state.icons.clone(), c.mods);
                    self.navigator.ready = Some(NextScene::Overlay(Box::new(scene)));
                }
            }
            Library | Settings | Plugins | History | Favorites | Replays | Respack => {
                // Reuse the home page constructors for native pages, even from a
                // custom sub-page. Authenticated destinations stay on home.
                self.pages[0].open_destination(target, &mut self.state)?;
                self.navigator.page = Some(self.pages[0].next_page());
            }
            Profile => self.pages[0].open_destination(target, &mut self.state)?,
            Event | Message | Select => anyhow::bail!(itl!("nav-unavailable")),
        }
        Ok(())
    }
}

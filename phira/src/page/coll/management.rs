//! Local pack management shares the collection page's dialogs and chart picker.
use super::*;
use crate::page::{request_export, resolve_export, take_export, ExportConfig};
use std::{fs::File, io::Write};

pub(super) enum Export {
    Preparing(String, Task<Result<File>>),
    Choosing(File),
    Writing(Task<Result<()>>),
}

fn write_export(mut archive: File, config: ExportConfig) -> Result<()> {
    let ExportConfig { mut file, deleter } = config;
    let result = std::io::copy(&mut archive, &mut file).and_then(|_| file.flush());
    drop(file);
    if result.is_err() {
        if let Err(err) = deleter() {
            tracing::warn!(?err, "could not clean up incomplete song pack export");
        }
    }
    result.map_err(Into::into)
}

impl CollectionPage {
    pub(super) fn export_busy(&self) -> bool {
        matches!(self.export, Some(Export::Preparing(..) | Export::Writing(_)))
    }

    pub(super) fn update_export(&mut self) {
        let Some(export) = self.export.take() else { return };
        self.export = match export {
            Export::Preparing(name, mut task) => match task.take() {
                None => Some(Export::Preparing(name, task)),
                Some(Ok(archive)) => request_export(name).then_some(Export::Choosing(archive)),
                Some(Err(err)) => {
                    show_error(err.context("Couldn't package collection"));
                    None
                }
            },
            Export::Choosing(archive) => match take_export() {
                None => Some(Export::Choosing(archive)),
                Some(Ok(config)) => Some(Export::Writing(Task::new(async move {
                    tokio::task::spawn_blocking(move || write_export(archive, config)).await?
                }))),
                Some(Err(err)) => {
                    show_error(anyhow::Error::new(err).context("Couldn't create the export file"));
                    None
                }
            },
            Export::Writing(mut task) => match task.take() {
                None => Some(Export::Writing(task)),
                Some(Ok(())) => {
                    resolve_export();
                    None
                }
                Some(Err(err)) => {
                    show_error(err.context("Failed to export collection"));
                    None
                }
            },
        };
    }

    pub(super) fn cancel_card_touches(&mut self) {
        self.plus.cancel();
        for card in &mut self.cards {
            card.btn.cancel();
            card.long_touch.reset();
        }
    }

    pub(super) fn open_management(&mut self, index: usize, rt: f32) {
        let pack = self.cards[index].pack.clone();
        if pack.id.is_nil() {
            return;
        }
        self.cancel_card_touches();
        self.scroll.x_scroller.suspend(rt);
        self.managing = Some(pack.clone());
        let action = self.action.clone();
        Dialog::plain("Manage collection", format!("{}\nEditing charts only changes grouping. Deleting a collection keeps the local chart files.", pack.name))
            .buttons(vec!["Cancel".into(), "Edit name".into(), "Edit charts".into(), "Export collection".into(), "Delete collection".into()])
            .listener(move |_, index| {
                let next = match index {
                    1 => 3,
                    2 => 4,
                    3 => 7,
                    4 => 5,
                    _ => 0,
                };
                action.store(next, Ordering::Relaxed);
                false
            })
            .show();
    }

    pub(super) fn start_selection(&mut self, pack: Option<SongPack>, s: &SharedState) {
        self.cancel_selection();
        let charts = super::super::load_local();
        let selected = pack.as_ref().map_or_else(Vec::new, |pack| {
            pack.charts
                .iter()
                .filter_map(|path| charts.iter().find(|chart| chart.local_path.as_ref() == Some(path)))
                .map(|chart| chart.to_bare_ref())
                .collect::<Vec<_>>()
        });
        if pack.as_ref().is_some_and(|pack| selected.len() < pack.charts.len()) {
            show_message("Some charts are no longer local; they'll be removed from the grouping when you save").warn();
        }
        self.editing = pack.map(|pack| pack.id);
        let mut view = ChartsView::new(self.icons.clone(), s.icons.clone());
        view.can_refresh = false;
        view.allow_multi_select = false;
        view.multi_select = Some(selected);
        view.set(s.t, charts.into_iter().map(|chart| ChartDisplayItem::new(Some(chart), None)).collect());
        self.choose = Some(view);
    }

    pub(super) fn cancel_selection(&mut self) {
        self.choose = None;
        self.editing = None;
        self.pending_charts.clear();
        self.create.cancel(0.);
        self.cancel.cancel(0.);
    }

    pub(super) fn manage_action(&mut self, action: u8, s: &SharedState) -> Result<()> {
        let Some(pack) = self.managing.clone() else {
            return Ok(());
        };
        match action {
            3 => {
                self.renaming = Some(pack.id);
                request_input("songpack_rename", InputBox::new().default_text(pack.name));
            }
            4 => self.start_selection(Some(pack), s),
            5 => {
                let action = self.action.clone();
                Dialog::plain(
                    "Delete collection",
                    format!("Delete the collection \"{}\"?\nOnly the grouping is removed; local chart, music, and jacket files are kept and still usable in your local library.", pack.name),
                )
                .buttons(vec!["Cancel".into(), "Delete grouping".into()])
                .listener(move |_, index| {
                    if index == 1 {
                        action.store(6, Ordering::Relaxed);
                    }
                    false
                })
                .show();
            }
            6 => {
                match songpacks::remove(pack.id) {
                    Ok(()) => {
                        self.reload()?;
                        show_message("Collection grouping deleted; local chart files were kept").ok();
                    }
                    Err(err) => show_error(err),
                }
                self.managing = None;
            }
            7 => {
                let name = sanitize_filename::sanitize(&pack.name);
                let name = if name.is_empty() { "Collection".to_owned() } else { name };
                self.export = Some(Export::Preparing(format!("{name}.zip"), Task::new(async move {
                    tokio::task::spawn_blocking(move || songpacks::export(&pack)).await?
                })));
            }
            _ => {}
        }
        Ok(())
    }
}

//! Read-only menu catalogue. The script sees opaque keys, never local paths.
//! Only the main thread owns thumbnails and the per-callback query allowance.
use crate::{data::LocalChart, page::Illustration};
use macroquad::prelude::Texture2D;
use prpr::{
    ext::{SafeTexture, BLACK_TEXTURE},
    task::Task,
};
use rhai::{Dynamic, Engine, ImmutableString};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap};
use uuid::Uuid;

struct Entry {
    path: String,
    key: String,
    data: Value,
    search: String,
    id: Option<i32>,
    updated: Option<i64>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    min_difficulty: Option<f64>,
    max_difficulty: Option<f64>,
    record: RecordFilter,
}

#[derive(serde::Deserialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
enum RecordFilter {
    #[default]
    All,
    Played,
    Unplayed,
    FullCombo,
}

impl Filter {
    fn matches(&self, item: &Value) -> bool {
        let d = item["difficulty"].as_f64().unwrap_or_default();
        self.min_difficulty.is_none_or(|min| d >= min)
            && self.max_difficulty.is_none_or(|max| d <= max)
            && match self.record {
                RecordFilter::All => true,
                RecordFilter::Played => item["has_record"] == true,
                RecordFilter::Unplayed => item["has_record"] == false,
                RecordFilter::FullCombo => item["full_combo"] == true,
            }
    }
}

fn short(text: &str) -> String {
    text.chars().take(128).collect()
}

fn identity(c: &LocalChart) -> (Option<i32>, Option<i64>) {
    (c.info.id, c.info.chart_updated.map(|t| t.timestamp_millis()))
}

#[derive(Default)]
struct Catalog {
    entries: Vec<Entry>,
    by_key: HashMap<String, usize>,
    sorted: HashMap<String, Vec<usize>>,
    covers: HashMap<String, (Illustration, bool)>,
    backdrop: Option<Backdrop>,
    dirty: bool,
    revision: u64,
    budget: u8,
}

// Only one larger texture is kept for the selected chart, even when several
// themes are active. During rapid scrolling keep using the cheap thumbnails.
struct Backdrop {
    key: String,
    task: Option<Task<Option<image::DynamicImage>>>,
    texture: Option<SafeTexture>,
    used: bool,
}

impl Backdrop {
    fn pending(&self) -> bool {
        self.task.as_ref().is_some_and(|t| !t.ok())
    }
}

async fn decode_backdrop(path: String) -> Option<image::DynamicImage> {
    let mut fs = crate::scene::fs_from_path(&path).ok()?;
    let info = prpr::fs::load_info(&mut *fs).await.ok()?;
    let bytes = fs.load_file(&info.illustration).await.ok()?;
    let mut source = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 << 20);
    source.limits(limits);
    let image = source.decode().ok()?;
    let image = if image.width() > 1280 || image.height() > 800 {
        image.thumbnail(1280, 800)
    } else {
        image
    };
    Some(crate::images::Images::gpu_ready(image))
}

thread_local! { static LIBRARY: RefCell<Catalog> = RefCell::default(); }

pub(crate) fn invalidate() {
    LIBRARY.with(|c| c.borrow_mut().dirty = true);
}

pub(super) fn sync(charts: &[LocalChart]) {
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        if !c.dirty && c.revision != 0 && c.entries.len() == charts.len() {
            return;
        }
        let mut old: HashMap<_, _> = c.entries.drain(..).map(|e| ((e.path, e.id, e.updated), e.key)).collect();
        c.by_key.clear();
        c.sorted.clear();
        c.covers.clear();
        c.backdrop = None;
        c.dirty = false;
        c.revision += 1;
        for chart in charts {
            let path = chart.local_path.clone();
            let (id, updated) = identity(chart);
            let key = old
                .remove(&(path.clone(), id, updated))
                .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
            let info = &chart.info;
            let record = chart.record.as_ref();
            let data = json!({
                "key":key, "id":id, "name":short(&info.name), "composer":short(&info.composer),
                "charter":short(&info.charter), "illustrator":short(&info.illustrator), "level":short(&info.level),
                "difficulty":if info.difficulty.is_finite() { info.difficulty } else { 0. },
                "score":record.map_or(0, |r|r.score), "accuracy":record.map_or(0., |r|r.accuracy),
                "full_combo":record.is_some_and(|r|r.full_combo), "has_record":record.is_some(),
                "cover":format!("cover:{key}"), "backdrop":format!("backdrop:{key}"),
                "mods":super::mods::names(chart.mods),
            });
            let search = ["name", "composer", "charter", "level"]
                .map(|k| data[k].as_str().unwrap())
                .join(" ")
                .to_lowercase();
            let i = c.entries.len();
            c.by_key.insert(key.clone(), i);
            c.entries.push(Entry {
                path,
                key,
                data,
                search,
                id,
                updated,
            });
        }
    });
}

pub(super) fn info() -> (u64, usize) {
    LIBRARY.with(|c| (c.borrow().revision, c.borrow().entries.len()))
}

pub(super) fn known(key: &str) -> bool {
    LIBRARY.with(|c| c.borrow().by_key.contains_key(key))
}

// Resolve the original record again on release, never interpret a script string as a path or index.
pub(crate) fn resolve<'a>(key: &str, charts: &'a [LocalChart]) -> Option<&'a LocalChart> {
    LIBRARY.with(|c| {
        let c = c.borrow();
        let e = &c.entries[*c.by_key.get(key)?];
        charts
            .iter()
            .find(|item| item.local_path == e.path && identity(item) == (e.id, e.updated))
    })
}

impl Catalog {
    fn query(&mut self, start: i64, limit: i64, search: &str, order: &str, filter: Option<Filter>) -> Result<Dynamic, Box<rhai::EvalAltResult>> {
        if self.budget < 2 || !(1..=48).contains(&limit) || start < 0 || search.len() > 256 {
            return Err("library_query is only available to permitted menus; watch pagination range and query budget".into());
        }
        self.budget -= 2;
        let desc = order.starts_with('-');
        let column = order.strip_prefix('-').unwrap_or(order);
        let entries = &self.entries;
        if !matches!(column, "default" | "name" | "composer" | "charter" | "level" | "difficulty" | "score" | "accuracy") {
            return Err("Invalid library_query sort field".into());
        }
        let indices = self.sorted.entry(column.to_owned()).or_insert_with(|| {
            let mut indices: Vec<_> = (0..entries.len()).collect();
            if column != "default" {
                indices.sort_by(|&a, &b| {
                    let (a, b) = (&entries[a].data[column], &entries[b].data[column]);
                    if a.is_string() {
                        a.as_str().cmp(&b.as_str())
                    } else {
                        a.as_f64().unwrap_or(0.).total_cmp(&b.as_f64().unwrap_or(0.))
                    }
                });
            }
            indices
        });
        let term = search.trim().to_lowercase();
        let matches;
        let rows: &[usize] = if term.is_empty() && filter.is_none() {
            indices
        } else {
            matches = indices
                .iter()
                .copied()
                .filter(|&i| (term.is_empty() || entries[i].search.contains(&term)) && filter.as_ref().is_none_or(|f| f.matches(&entries[i].data)))
                .collect::<Vec<_>>();
            &matches
        };
        let total = rows.len();
        let offset = if start < total as i64 {
            start as usize
        } else {
            total.saturating_sub(1) / limit as usize * limit as usize
        };
        let items = (offset..total.min(offset + limit as usize))
            .map(|i| &entries[rows[if desc { total - 1 - i } else { i }]].data)
            .collect::<Vec<_>>();
        rhai::serde::to_dynamic(json!({"total":total, "offset":offset, "items":items})).map_err(|e| e.to_string().into())
    }
}

pub(crate) fn register(engine: &mut Engine) {
    super::mods::register(engine);
    engine.register_fn("library_query", |start: i64, limit: i64, search: ImmutableString, order: ImmutableString| {
        LIBRARY.with(|c| c.borrow_mut().query(start, limit, &search, &order, None))
    });
    engine.register_fn("library_query", |start: i64, limit: i64, search: ImmutableString, order: ImmutableString, filter: rhai::Map| {
        let f: Filter = rhai::serde::from_dynamic(&Dynamic::from_map(filter)).map_err(|e| e.to_string())?;
        let min = f.min_difficulty.unwrap_or(f64::MIN);
        let max = f.max_difficulty.unwrap_or(f64::MAX);
        if !min.is_finite() || !max.is_finite() || min > max {
            return Err("Invalid chart difficulty range".into());
        }
        LIBRARY.with(|c| c.borrow_mut().query(start, limit, &search, &order, Some(f)))
    });
    engine.register_fn("library_scores", |key: ImmutableString| scores(&key, false));
    engine.register_fn("library_scores", |key: ImmutableString, order: ImmutableString| match order.as_str() {
        "score" => scores(&key, false),
        "accuracy" => scores(&key, true),
        _ => Err("Invalid library_scores sort field".into()),
    });
    engine.register_fn("library_get", |key: ImmutableString| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
        LIBRARY.with(|c| {
            let mut c = c.borrow_mut();
            if c.budget == 0 {
                return Err("library_get can only be called within the menu UI budget".into());
            }
            c.budget -= 1;
            let Some(&i) = c.by_key.get(key.as_str()) else {
                return Ok(Dynamic::UNIT);
            };
            rhai::serde::to_dynamic(&c.entries[i].data).map_err(|e| e.to_string().into())
        })
    });
}

fn scores(key: &str, by_accuracy: bool) -> Result<Dynamic, Box<rhai::EvalAltResult>> {
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        if c.budget < 2 {
            return Err("library_scores can only be called within the menu UI budget".into());
        }
        c.budget -= 2;
        let Some(&i) = c.by_key.get(key) else {
            return Ok(Dynamic::from_array(vec![]));
        };
        let entry = &c.entries[i];
        let id = crate::replay::key_for(entry.id, Some(&entry.path));
        let scores = crate::history::top_scores(&id, by_accuracy);
        rhai::serde::to_dynamic(scores).map_err(|e| e.to_string().into())
    })
}

pub(super) fn scoped<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            LIBRARY.with(|c| c.borrow_mut().budget = 0);
        }
    }
    LIBRARY.with(|c| c.borrow_mut().budget = 8);
    let _reset = Reset;
    f()
}

// Keep only covers painted on the previous frame. Decode through the native
// thumbnail service, upload on the render thread, and cap outstanding work.
pub(super) fn begin_frame() {
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        c.covers
            .retain(|_, (cover, used)| std::mem::take(used) || cover.task.as_ref().is_some_and(|t| !t.ok()));
        if c.backdrop.as_mut().is_some_and(|b| !std::mem::take(&mut b.used) && !b.pending()) {
            c.backdrop = None;
        }
    });
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn loaded_covers() -> usize {
    LIBRARY.with(|c| {
        if c.borrow().backdrop.as_ref().is_some_and(|b| b.task.is_some()) {
            return 0;
        }
        c.borrow()
            .covers
            .values()
            .filter(|(image, _)| image.task.is_none() && image.texture.0.width() > 1.)
            .count()
    })
}

pub(super) fn backdrop(key: &str) -> Option<Texture2D> {
    let thumbnail = texture(key)?;
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        if c.backdrop.as_ref().is_none_or(|b| b.key != key) {
            if c.backdrop.as_ref().is_some_and(|b| b.used || b.pending()) || c.covers.values().filter(|(cover, _)| cover.task.is_some()).count() >= 6
            {
                return Some(thumbnail);
            }
            let path = c.entries[*c.by_key.get(key)?].path.clone();
            c.backdrop = Some(Backdrop {
                key: key.to_owned(),
                used: true,
                task: Some(Task::new(decode_backdrop(path))),
                texture: None,
            });
        }
        let b = c.backdrop.as_mut()?;
        b.used = true;
        if let Some(result) = b.task.as_mut().and_then(Task::take) {
            b.texture = result.map(Into::into);
            b.task = None;
        }
        Some(b.texture.as_ref().map_or(thumbnail, |t| **t))
    })
}

pub(super) fn texture(key: &str) -> Option<Texture2D> {
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        if !c.covers.contains_key(key) {
            // Dropping a Task does not cancel its work. Count pending decodes even
            // when a fast page turn has just moved them off screen.
            let busy = usize::from(c.backdrop.as_ref().is_some_and(Backdrop::pending));
            if c.covers.len() >= 48 || busy + c.covers.values().filter(|(cover, _)| cover.task.is_some()).count() >= 6 {
                return None;
            }
            let item = &c.entries[*c.by_key.get(key)?];
            let illu = crate::page::local_illustration(item.path.clone(), BLACK_TEXTURE.clone(), false);
            illu.notify();
            c.covers.insert(key.to_owned(), (illu, true));
        }
        let (cover, used) = c.covers.get_mut(key)?;
        *used = true;
        cover.settle(0.);
        Some(*cover.texture.0)
    })
}

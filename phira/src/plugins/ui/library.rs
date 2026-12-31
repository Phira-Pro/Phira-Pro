//! Read-only menu catalogue. The script sees opaque keys, never local paths.
//! Only the main thread owns thumbnails and the per-callback query allowance.
use crate::{data::LocalChart, page::Illustration};
use macroquad::prelude::Texture2D;
use prpr::ext::BLACK_TEXTURE;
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
    dirty: bool,
    revision: u64,
    budget: u8,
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
                "cover":format!("cover:{key}"),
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
    fn query(&mut self, start: i64, limit: i64, search: &str, order: &str) -> Result<Dynamic, Box<rhai::EvalAltResult>> {
        if self.budget < 2 || !(1..=48).contains(&limit) || start < 0 || search.len() > 256 {
            return Err("library_query 仅限授权菜单，注意分页范围和查询预算".into());
        }
        self.budget -= 2;
        let desc = order.starts_with('-');
        let column = order.strip_prefix('-').unwrap_or(order);
        let entries = &self.entries;
        if !matches!(column, "default" | "name" | "composer" | "charter" | "level" | "difficulty" | "score" | "accuracy") {
            return Err("library_query 排序字段无效".into());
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
        let rows: &[usize] = if term.is_empty() {
            indices
        } else {
            matches = indices.iter().copied().filter(|&i| entries[i].search.contains(&term)).collect::<Vec<_>>();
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
    engine.register_fn("library_query", |start: i64, limit: i64, search: ImmutableString, order: ImmutableString| {
        LIBRARY.with(|c| c.borrow_mut().query(start, limit, &search, &order))
    });
    engine.register_fn("library_get", |key: ImmutableString| -> Result<Dynamic, Box<rhai::EvalAltResult>> {
        LIBRARY.with(|c| {
            let mut c = c.borrow_mut();
            if c.budget == 0 {
                return Err("library_get 只能在菜单界面预算内调用".into());
            }
            c.budget -= 1;
            let Some(&i) = c.by_key.get(key.as_str()) else {
                return Ok(Dynamic::UNIT);
            };
            rhai::serde::to_dynamic(&c.entries[i].data).map_err(|e| e.to_string().into())
        })
    });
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
        c.borrow_mut()
            .covers
            .retain(|_, (cover, used)| std::mem::take(used) || cover.task.as_ref().is_some_and(|t| !t.ok()))
    });
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn loaded_covers() -> usize {
    LIBRARY.with(|c| {
        c.borrow()
            .covers
            .values()
            .filter(|(image, _)| image.task.is_none() && image.texture.0.width() > 1.)
            .count()
    })
}

pub(super) fn texture(key: &str) -> Option<Texture2D> {
    LIBRARY.with(|c| {
        let mut c = c.borrow_mut();
        if !c.covers.contains_key(key) {
            // Dropping a Task does not cancel its work. Count pending decodes even
            // when a fast page turn has just moved them off screen.
            if c.covers.len() >= 48 || c.covers.values().filter(|(cover, _)| cover.task.is_some()).count() >= 6 {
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

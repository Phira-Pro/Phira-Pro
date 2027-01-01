//! 本地成绩历史。
//!
//! 每次游玩结束后写一条记录到 `<data>/history.json`，给「成绩历史」页用
//! （列表 / 趋势图 / PB 对比 / 判定分布对比）。
//!
//! 设计上有意保持简单：
//! - 一个 JSON 文件装全部记录，超过 [`MAX_RECORDS`] 条时丢掉最旧的；
//! - 只在第一次访问时读盘，之后走内存，写入后立刻落盘（一次游玩写一次，不心疼）；
//! - 记录里的 `hist` 是判定误差直方图（早 ← → 晚），和结算画面那张图同源。
//!
//! 移植自上游改版 Phirc Mod++ 的 `phira/src/history.rs`。

use anyhow::{Context, Result};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

use crate::dir;

/// 最多保留多少条记录（大概够两年的量）。
pub const MAX_RECORDS: usize = 3000;

/// 一条游玩记录。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    /// Present only in the local-board view of a portable imported replay.
    pub replay_file: Option<String>,
    pub replay_player: Option<String>,
    pub replay_imported: bool,
    pub replay_result_unknown: bool,
    pub replay_mode: Option<String>,
    pub replay_speed: Option<f32>,
    pub replay_rules: Option<String>,
    /// 结束时的 Unix 毫秒时间戳。
    pub time: i64,
    /// 谱面标识：官方谱用 `id:<id>`，本地导入谱用 `local:<local_path>`，
    /// 都拿不到时退化成 `name:<名称>|<难度>`，用来在趋势图里把同一首归到一起。
    pub key: String,
    pub name: String,
    pub level: String,
    pub difficulty: f32,
    pub score: u32,
    pub accuracy: f64,
    pub max_combo: u32,
    pub num_of_notes: u32,
    /// Perfect / Good / Bad / Miss（Perfect+ 已并入 Perfect）
    pub counts: [u32; 4],
    pub grade_counts: Option<[u32; 8]>,
    pub grading: Option<prpr::config::JudgeGrading>,
    /// 判定误差分布（早 ← → 晚）
    pub hist: Vec<u32>,
    /// 本局成绩协议 RMS（秒）；旧存档可能保留旧版本的偏差标准差。
    pub std: f32,
    /// 是否计入本地成绩榜；未评级/降速对局只保留历史与回放。
    #[serde(default = "rated_default")]
    pub rated: bool,
}

fn rated_default() -> bool {
    true
}

impl Record {
    pub fn is_full_combo(&self) -> bool {
        self.num_of_notes > 0 && self.max_combo >= self.num_of_notes
    }

    /// 全 Perfect（收歌）。
    #[allow(dead_code)]
    pub fn is_all_perfect(&self) -> bool {
        self.num_of_notes > 0 && self.counts[0] >= self.num_of_notes
    }

    /// `YYYY-MM-DD HH:MM`（本地时区）。
    pub fn time_text(&self) -> String {
        use chrono::{Local, TimeZone};
        match Local.timestamp_millis_opt(self.time).single() {
            Some(t) => t.format("%Y-%m-%d %H:%M").to_string(),
            None => "-".to_owned(),
        }
    }
}

static RECORDS: Lazy<Mutex<Option<Vec<Record>>>> = Lazy::new(|| Mutex::new(None));
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Drops the in-memory list so the next read reloads the file (after a restore).
pub fn reload() {
    *RECORDS.lock().unwrap() = None;
    REVISION.fetch_add(1, Ordering::Relaxed);
}

pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

fn path() -> Result<String> {
    Ok(format!("{}/history.json", dir::root()?))
}

fn load_inner() -> Vec<Record> {
    (|| -> Result<Vec<Record>> {
        let path = path()?;
        if !std::path::Path::new(&path).exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("failed to read {path}"))?;
        if text.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&text).with_context(|| format!("failed to parse {path}"))?)
    })()
    .unwrap_or_default()
}

fn with_records<T>(f: impl FnOnce(&mut Vec<Record>) -> T) -> T {
    let mut guard = RECORDS.lock().unwrap();
    let records = guard.get_or_insert_with(load_inner);
    f(records)
}

pub fn ensure_loaded() {
    with_records(|_| ());
}

/// A compact local ranking. Keep replay identities, timestamps, paths and judgement
/// histograms out of the plugin snapshot.
#[derive(Serialize)]
pub(crate) struct ChartScore {
    score: u32,
    accuracy: f64,
    max_combo: u32,
    full_combo: bool,
}

pub(crate) fn top_scores(key: &str, by_accuracy: bool) -> Vec<ChartScore> {
    with_records(|records| ranked_scores(records, key, by_accuracy))
}

fn ranked_scores(records: &[Record], key: &str, by_accuracy: bool) -> Vec<ChartScore> {
    let mut ranked: Vec<_> = records.iter().filter(|r| r.rated && r.key == key).collect();
    ranked.sort_unstable_by(|a, b| {
        let score = (b.score, b.time).cmp(&(a.score, a.time));
        if by_accuracy {
            b.accuracy.total_cmp(&a.accuracy).then(score)
        } else {
            score
        }
    });
    ranked
        .into_iter()
        .take(5)
        .map(|r| ChartScore {
            score: r.score,
            accuracy: r.accuracy,
            max_combo: r.max_combo,
            full_combo: r.is_full_combo(),
        })
        .collect()
}

/// 全部记录（按时间从新到旧）。
pub fn all() -> Vec<Record> {
    with_records(|it| {
        let mut v = it.clone();
        v.sort_by_key(|it| std::cmp::Reverse(it.time));
        v
    })
}

/// 写入一条记录并落盘。
pub fn push(record: Record) -> Result<()> {
    with_records(|it| {
        it.push(record);
        if it.len() > MAX_RECORDS {
            let extra = it.len() - MAX_RECORDS;
            it.drain(..extra);
        }
    });
    REVISION.fetch_add(1, Ordering::Relaxed);
    save()
}

pub fn save() -> Result<()> {
    let text = with_records(|it| serde_json::to_string(it))?;
    let path = path()?;
    crate::transfer::write_atomic(std::path::Path::new(&path), text.as_bytes()).with_context(|| format!("failed to write {path}"))?;
    Ok(())
}

pub fn attach_replay(key: &str, time: i64, path: &std::path::Path) -> Result<()> {
    with_records(|records| {
        if let Some(record) = records.iter_mut().find(|r| r.key == key && r.time == time) {
            record.replay_file = Some(path.to_string_lossy().into_owned());
        }
    });
    REVISION.fetch_add(1, Ordering::Relaxed);
    save()
}

/// 导出成 JSON 文本。
pub fn export_json() -> Result<String> {
    ensure_loaded();
    let text = with_records(|it| serde_json::to_string_pretty(it))?;
    Ok(text)
}

/// 从 JSON 文本导入（按 `time + key + score` 去重合并），返回新增条数。
pub fn import_json(text: &str) -> Result<usize> {
    let incoming: Vec<Record> = serde_json::from_str(text).context("invalid score history JSON")?;
    let mut added = 0;
    with_records(|it| {
        for rec in incoming {
            let dup = it.iter().any(|x| x.time == rec.time && x.key == rec.key && x.score == rec.score);
            if !dup {
                it.push(rec);
                added += 1;
            }
        }
        it.sort_by_key(|it| it.time);
        if it.len() > MAX_RECORDS {
            let extra = it.len() - MAX_RECORDS;
            it.drain(..extra);
        }
    });
    if added > 0 {
        REVISION.fetch_add(1, Ordering::Relaxed);
        save()?;
    }
    Ok(added)
}

/// 记录一次游玩（结算时调用）。
#[allow(clippy::too_many_arguments)]
pub fn record_play(
    chart_id: Option<i32>,
    local_path: Option<&str>,
    name: &str,
    level: &str,
    difficulty: f32,
    score: u32,
    accuracy: f64,
    max_combo: u32,
    num_of_notes: u32,
    counts: [u32; 4],
    grade_counts: Option<[u32; 8]>,
    grading: Option<prpr::config::JudgeGrading>,
    hist: &[u32],
    std: f32,
    rated: bool,
) -> Result<i64> {
    let key = if let Some(id) = chart_id {
        format!("id:{id}")
    } else if let Some(path) = local_path {
        format!("local:{path}")
    } else {
        format!("name:{name}|{difficulty:.2}")
    };
    let time = chrono::Utc::now().timestamp_millis();
    push(Record {
        time,
        key,
        name: name.to_owned(),
        level: level.to_owned(),
        difficulty,
        score,
        accuracy,
        max_combo,
        num_of_notes,
        counts,
        grade_counts,
        grading,
        hist: hist.to_vec(),
        std,
        rated,
        ..Default::default()
    })?;
    Ok(time)
}

#[cfg(test)]
mod grade_tests {
    use super::*;
    #[test]
    fn plugin_ranking_filters_and_sorts_before_taking_five() {
        let mut records: Vec<_> = (1..=6)
            .map(|i| Record {
                key: "local:sample".into(),
                score: i * 100_000,
                accuracy: 1.0 - i as f64 * 0.01,
                rated: true,
                ..Default::default()
            })
            .collect();
        records.push(Record {
            score: 999_999,
            accuracy: 1.,
            rated: false,
            ..records[0].clone()
        });
        records.push(Record {
            key: "local:other".into(),
            score: 1_000_000,
            accuracy: 1.,
            ..records[0].clone()
        });
        let scores = ranked_scores(&records, "local:sample", false);
        assert_eq!(scores.len(), 5);
        assert_eq!(scores[0].score, 600_000);
        assert_eq!(ranked_scores(&records, "local:sample", true)[0].score, 100_000);
    }
    #[test]
    fn legacy_history_and_eight_grade_history_roundtrip_without_losing_counts() {
        let old: Record = serde_json::from_str(r#"{"counts":[3,2,1,0],"numOfNotes":6}"#).unwrap();
        assert!(old.grade_counts.is_none() && old.grading.is_none());
        let detailed = Record {
            counts: [2, 1, 1, 1],
            grade_counts: Some([1; 8]),
            grading: Some(prpr::config::JudgeGrading {
                detailed: true,
                ..Default::default()
            }),
            num_of_notes: 8,
            max_combo: 6,
            ..Default::default()
        };
        let restored: Record = serde_json::from_str(&serde_json::to_string(&detailed).unwrap()).unwrap();
        assert_eq!(restored.grade_counts, Some([1; 8]));
        assert!(restored.grading.unwrap().detailed);
        assert!(!restored.is_full_combo() && !restored.is_all_perfect());
    }
}

prpr_l10n::tl_file!("song");
mod pack;
mod preview;

#[cfg(feature = "video")]
use super::UnlockScene;
use super::{
    confirm_delete, confirm_dialog, fs_from_path, gen_custom_dir, import_chart_to, render_release_to_refresh, ProfileScene, RecordDetailScene,
    ASSET_CHART_INFO,
};
use crate::{
    charts_view::{delete_local_chart, NEED_UPDATE},
    client::{
        basic_client_builder, recv_raw, send_raw, Chart, ChartRef, ChartRefChartInfo, Client, Collection, CollectionUpdate, Permissions, Ptr, Record,
        User, UserManager, CLIENT_TOKEN,
    },
    data::{BriefChartInfo, LocalChart},
    dir, get_data, get_data_mut, history,
    icons::Icons,
    page::{
        local_illustration, request_export, resolve_export, take_export, thumbnail_path, ChartItem, ChartType, Fader, Illustration, SFader,
        FAV_UPDATED,
    },
    popup::Popup,
    rate::RateDialog,
    save_data,
    tags::TagsDialog,
};
use ::rand::{thread_rng, Rng};
use anyhow::{bail, Context, Error, Result};
use chrono::{DateTime, Utc};
use core::f32;
use futures_util::StreamExt;
use inputbox::{InputBox, InputMode};
use macroquad::prelude::*;
use once_cell::sync::Lazy;
use prpr::{
    config::Mods,
    core::{Tweenable, BOLD_FONT},
    ext::{
        open_url, poll_future, rect_shadow, semi_black, semi_white, unzip_into, JoinToString, LocalTask, RectExt, SafeTexture, ScaleType,
        BLACK_TEXTURE,
    },
    fs::{self},
    info::ChartInfo,
    judge::icon_index,
    scene::{
        request_file, request_input, return_file, return_input, show_error, show_message, take_file, take_input, BasicPlayer, GameMode, GameScene,
        LoadingScene, LocalSceneTask, NextScene, RecordUpdateState, SaveFn, Scene, SimpleRecord, UpdateFn, UploadFn, UploadScore,
    },
    task::Task,
    time::TimeManager,
    ui::{button_hit, render_chart_info, ChartInfoEdit, DRectButton, Dialog, LongTouchState, RectButton, Scroll, Ui, UI_AUDIO},
};
use regex::Regex;
use reqwest::Method;
use sanitize_filename::sanitize;
use sasa::{AudioClip, Frame, Music, MusicParams};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    any::Any,
    borrow::Cow,
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Cursor, Seek, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc, Arc, Mutex, Weak,
    },
    thread_local,
};
use tap::Tap;
use tracing::{error, warn};
use uuid::Uuid;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

// Things that need to be reloaded for chart info updates
type LocalTuple = (String, ChartInfo, AudioClip, Illustration);

fn chart_updates(local: &BriefChartInfo, remote: &Chart) -> (bool, bool) {
    (
        remote.updated > local.updated.or(local.created).unwrap_or(remote.created),
        remote.chart_updated > local.chart_updated.or(local.created).unwrap_or(remote.created),
    )
}

fn apply_remote_metadata(info: &mut ChartInfo, chart: &Chart) {
    info.id = Some(chart.id);
    info.created = Some(chart.created);
    info.updated = Some(chart.updated);
    info.uploader = Some(chart.uploader.id);
    info.name.clone_from(&chart.name);
    info.level.clone_from(&chart.level);
    info.difficulty = chart.difficulty;
    info.intro = chart.description.clone().unwrap_or_default();
    info.charter.clone_from(&chart.charter);
    info.composer.clone_from(&chart.composer);
    info.illustrator.clone_from(&chart.illustrator);
    info.tags.clone_from(&chart.tags);
}

#[cfg(test)]
#[test]
fn metadata_sync_clears_the_prompt_without_changing_local_files() {
    let created = DateTime::from_timestamp(10, 0).unwrap();
    let updated = DateTime::from_timestamp(20, 0).unwrap();
    let remote: Chart = serde_json::from_value(json!({
        "id": 1, "name": "Updated title", "level": "IN Lv.12", "difficulty": 12,
        "charter": "", "composer": "", "illustrator": "",
        "ranked": false, "reviewed": false, "stable": false, "stableRequest": false,
        "illustration": "", "preview": "", "file": "",
        "uploader": 1, "created": created, "updated": updated, "chartUpdated": created,
    })).unwrap();
    let mut local = ChartInfo { created: Some(created), chart_updated: Some(created), ..Default::default() };
    assert_eq!(chart_updates(&local.clone().into(), &remote), (true, false));
    let music = local.music.clone();
    apply_remote_metadata(&mut local, &remote);
    assert_eq!(local.name, remote.name);
    assert_eq!(local.music, music);
    assert_eq!(local.chart_updated, Some(created));
    let persisted: ChartInfo = serde_yaml::from_str(&serde_yaml::to_string(&local).unwrap()).unwrap();
    assert_eq!(chart_updates(&persisted.into(), &remote), (false, false));
}

static CONFIRM_CKSUM: AtomicBool = AtomicBool::new(false);
static UPLOAD_NOT_SAVED: AtomicBool = AtomicBool::new(false);
static CONFIRM_OVERWRITE: AtomicBool = AtomicBool::new(false);
static CONFIRM_UPLOAD: AtomicBool = AtomicBool::new(false);
static CONFIRM_AUTOCOMPLETE: AtomicBool = AtomicBool::new(false);
static SKIP_AUTOCOMPLETE: AtomicBool = AtomicBool::new(false);
pub static RECORD_ID: AtomicI32 = AtomicI32::new(-1);

/// Matches any `@name#id (role)` or `@name#id` or `@name (role)` or `@name`.
/// Parentheses may be ASCII `()` or fullwidth `（）`; whitespace before `(` is optional.
/// Groups: 1=name, 2=id (optional), 3=role (optional)
static MENTION_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"@([^\s#@(（]+)(?:#(\d+))?(?:\s*[（(]([^)）]+)[)）])?").unwrap());

/// Parse all `@name#id` resolved collaborator mentions and return `(id, role)` pairs.
fn parse_collaborators(intro: &str) -> BTreeMap<i32, (Option<String>, RectButton)> {
    use std::collections::btree_map::Entry;

    let mut result = BTreeMap::new();
    for (id, role) in MENTION_RE.captures_iter(intro).filter_map(|cap| {
        let id: i32 = cap.get(2)?.as_str().parse().ok()?;
        let role = cap.get(3).map(|m| m.as_str().to_owned());
        Some((id, role))
    }) {
        match result.entry(id) {
            Entry::Vacant(e) => {
                e.insert((role, RectButton::new()));
            }
            Entry::Occupied(mut e) => {
                if e.get().0.is_none() && role.is_some() {
                    e.insert((role, RectButton::new()));
                }
            }
        }
    }
    result
}

/// Find all unresolved `@name` or `@name (role)` mentions (those missing `#id`).
/// Returns `(start, end, name)` byte-offset pairs into `intro`.
/// Processing right-to-left preserves earlier offsets during replacement.
fn find_unresolved_mentions(intro: &str) -> Vec<(usize, usize, String)> {
    MENTION_RE
        .captures_iter(intro)
        .filter_map(|cap| {
            if cap.get(2).is_some() {
                // Already has #id — resolved
                return None;
            }
            let m = cap.get(0)?;
            let name = cap.get(1)?.as_str().to_owned();
            Some((m.start(), m.end(), name))
        })
        .collect()
}

fn fade_in_time() -> Option<f32> {
    if get_data().prefer_reduced_motion {
        None
    } else {
        Some(0.3)
    }
}

fn edit_transit() -> Option<f32> {
    if get_data().prefer_reduced_motion {
        None
    } else {
        Some(0.32)
    }
}

fn create_music(clip: AudioClip) -> Result<Music> {
    let amplifier = get_data().config.music_amplifier(&clip, get_data().config.volume_music * 0.7);
    let mut music = UI_AUDIO.with(|it| {
        it.borrow_mut().create_music(
            clip,
            MusicParams {
                amplifier,
                loop_mix_time: 0.,
                ..Default::default()
            },
        )
    })?;
    music.play()?;
    Ok(music)
}

fn with_effects((mut frames, sample_rate): (Vec<Frame>, u32), range: Option<(f32, f32)>) -> Result<AudioClip> {
    if let Some((begin, end)) = range {
        let start = ((begin * sample_rate as f32) as usize).min(frames.len());
        let end = ((end * sample_rate as f32) as usize).clamp(start, frames.len());
        frames.truncate(end);
        frames.drain(..start);
    }
    anyhow::ensure!(!frames.is_empty(), "empty song preview");
    let len = (0.8 * sample_rate as f64) as usize;
    let len = len.min(frames.len() / 2);
    for (i, frame) in frames[..len].iter_mut().enumerate() {
        let s = i as f32 / len as f32;
        frame.0 *= s;
        frame.1 *= s;
    }
    let st = frames.len() - len;
    for (i, frame) in frames[st..].iter_mut().rev().enumerate() {
        let s = i as f32 / len as f32;
        frame.0 *= s;
        frame.1 *= s;
    }
    Ok(AudioClip::from_raw(frames, sample_rate))
}

async fn load_local_tuple(local_path: &str, def_illu: SafeTexture, info: ChartInfo) -> Result<LocalTuple> {
    let dir = prpr::dir::Dir::new(format!("{}/{local_path}", dir::charts()?))?;
    let bytes = dir.read(&info.music)?;
    let (frames, sample_rate) = AudioClip::decode(bytes)?;
    let length = frames.len() as f32 / sample_rate as f32;
    if info.preview_end.unwrap_or(info.preview_start + 1.) > length {
        tl!(bail "edit-preview-invalid");
    }
    let preview = with_effects((frames, sample_rate), Some((info.preview_start, info.preview_end.unwrap_or(info.preview_start + 15.))))?;
    let illu = local_illustration(local_path.to_owned(), def_illu, true);
    illu.notify.notify_one();

    Ok((local_path.to_owned(), info, preview, illu))
}

pub struct Downloading {
    info: BriefChartInfo,
    local_path: Option<String>,
    loading_last: f32,
    cancel_download_btn: DRectButton,
    status: Arc<Mutex<Cow<'static, str>>>,
    prog: Arc<Mutex<Option<f32>>>,
    atomicity: Arc<Mutex<()>>,
    task: Task<Result<(LocalChart, LocalTuple)>>,
}

impl Downloading {
    pub fn touch(&mut self, touch: &Touch, t: f32) -> bool {
        self.cancel_download_btn.touch(touch, t)
    }

    pub fn render(&mut self, ui: &mut Ui, t: f32) {
        ui.fill_rect(ui.screen_rect(), semi_black(0.6));
        ui.loading(0., -0.06, t, WHITE, (*self.prog.lock().unwrap(), &mut self.loading_last));
        ui.text(self.status.lock().unwrap().clone())
            .pos(0., 0.02)
            .anchor(0.5, 0.)
            .size(0.6)
            .draw();
        let size = 0.7;
        let r = ui.text(tl!("dl-cancel")).pos(0., 0.12).anchor(0.5, 0.).size(size).measure().feather(0.02);
        self.cancel_download_btn.render_text(ui, r, t, tl!("dl-cancel"), 0.6, true);
    }

    pub fn check(&mut self) -> Result<Option<Option<LocalTuple>>> {
        if let Some(res) = self.task.take() {
            match res {
                Err(err) => {
                    show_error(err.context(tl!("dl-failed")));
                    Ok(Some(None))
                }
                Ok((chart, tuple)) => {
                    self.info = chart.info.clone();
                    if let Some(local_path) = &self.local_path {
                        // update
                        SongScene::global_update_chart_info(local_path, self.info.clone())?;
                    } else {
                        NEED_UPDATE.store(true, Ordering::Relaxed);
                        self.local_path = Some(chart.local_path.clone());
                        get_data_mut().charts.push(chart);
                    }
                    save_data()?;
                    show_message(tl!("dl-success")).ok();
                    Ok(Some(Some(tuple)))
                }
            }
        } else {
            Ok(None)
        }
    }
}

enum SideContent {
    Edit,
    Leaderboard,
    Info,
    Mods,
}

impl SideContent {
    fn width(&self) -> f32 {
        match self {
            Self::Edit => 0.9,
            Self::Leaderboard => 1.16,
            Self::Info => 0.75,
            Self::Mods => 0.8,
        }
    }
}

#[derive(Deserialize)]
struct StableR {
    status: i8,
}

struct LdbItem {
    pub inner: Record,
    pub rank: Option<u32>,
    pub origin: Origin,
    pub btn: RectButton,
}

#[path = "../leaderboard.rs"]
mod leaderboard;
use leaderboard::{BoardSource, Origin, RankState};
#[path = "../leaderboard_view.rs"]
mod leaderboard_view;

pub struct SongScene {
    illu: Illustration,

    first_in: bool,

    back_btn: RectButton,
    play_btn: DRectButton,

    icons: Arc<Icons>,

    next_scene: Option<NextScene>,

    preview: Option<Music>,
    preview_task: Option<Task<Result<AudioClip>>>,

    load_task: Option<Task<Result<Option<Arc<Chart>>>>>,
    entity: Option<Chart>,
    ppsr_analysis_task: LocalTask<Result<crate::plugins::SelectedOutput>>,
    ppsr_analysis_started: bool,
    ppsr_collapsed: bool,
    ppsr_toggle: DRectButton,
    ppsr_panel: crate::plugins::PpsrPanelState,
    info: BriefChartInfo,
    local_path: Option<String>,

    downloading: Option<Downloading>,
    loading_last: f32,

    rank_icons: [SafeTexture; 8],
    record: Option<SimpleRecord>,

    fetch_best_task: Option<Task<Result<SimpleRecord>>>,

    menu: Popup,
    menu_btn: RectButton,
    need_show_menu: bool,
    should_delete: Arc<AtomicBool>,
    menu_options: Vec<&'static str>,

    info_edit: Option<ChartInfoEdit>,
    edit_btn: RectButton,
    edit_scroll: Scroll,

    mods: Mods,
    selection_only_detail: bool,
    mod_btn: RectButton,
    mod_scroll: Scroll,
    mod_btns: Vec<(DRectButton, bool)>,

    side_content: SideContent,
    side_enter_time: f32,

    save_task: Option<Task<Result<LocalTuple>>>,
    upload_task: Option<Task<Result<BriefChartInfo>>>,

    ldb: Vec<LdbItem>,
    ldb_official: Option<Vec<Record>>,
    ldb_pro: Option<Vec<Record>>,
    ldb_official_task: Option<Task<Result<Vec<Record>>>>,
    ldb_pro_task: Option<Task<Result<Vec<Record>>>>,
    ldb_official_rank_task: Option<Task<Result<RankState>>>,
    ldb_rank_task: Option<Task<Result<Option<u32>>>>,
    ldb_official_rank: RankState,
    ldb_pro_rank: RankState,
    ldb_official_failed: bool,
    ldb_pro_failed: bool,
    ldb_source: BoardSource,
    ldb_controls: leaderboard_view::Controls,
    ldb_account: Option<i32>,
    ldb_btn: RectButton,
    ldb_scroll: Scroll,
    ldb_fader: Fader,
    /// 排序指标：0=分数 1=无瑕度 2=准度；榜源独立切换。
    ldb_mode: u8,
    /// 本地记录榜单。
    ldb_local: Vec<(history::Record, RectButton)>,
    ldb_local_revision: u64,
    replay_manage_btn: DRectButton,
    replay_filter_btn: DRectButton,
    replay_filter: u8,
    replay_rules_btn: DRectButton,
    replay_rules: Vec<(String, String)>,
    replay_rule: Option<String>,
    /// 上次同步黑名单时的版本号；黑名单增删后据此重新拉取榜单。
    ldb_bl_ver: u32,

    info_btn: RectButton,
    info_scroll: Scroll,

    fav_btn: RectButton,
    fav_long_touch: LongTouchState,
    fav_menu: Popup,
    fav_menu_options: Vec<Uuid>,
    need_show_fav_menu: bool,

    review_task: Option<Task<Result<String>>>,
    chart_should_delete: Arc<AtomicBool>,
    should_review_approve: Arc<AtomicBool>,

    edit_tags_task: Option<Task<Result<()>>>,
    tags: TagsDialog,

    rate_dialog: RateDialog,
    rate_task: Option<Task<Result<crate::client::ChartRating>>>,

    should_update: Arc<AtomicBool>,

    my_rating_task: Option<Task<Result<crate::client::ChartRating>>>,
    pro_rating_average: Option<(f64, u64)>,
    my_rate_score: Option<i16>,

    stabilize_task: Option<Task<Result<()>>>,
    should_stabilize: Arc<AtomicBool>,
    should_stabilize_approve: Arc<AtomicBool>,
    should_stabilize_approve_ranked: Arc<AtomicBool>,

    scene_task: LocalTask<Result<NextScene>>,

    uploader_btn: RectButton,

    sf: SFader,
    fade_start: f32,

    background: Arc<Mutex<Option<SafeTexture>>>,
    tr_start: f32,

    open_web_btn: DRectButton,

    // Imported chart for overwriting
    overwrite_from: Option<String>,
    overwrite_task: Option<Task<Result<LocalTuple>>>,

    update_cksum_passed: Option<bool>,
    update_cksum_task: Option<Task<Result<bool>>>,
    chart_type: ChartType,

    is_fav: Option<bool>,
    toggle_fav_task: Option<Task<Result<(Collection, bool)>>>,

    confirm_cancel_edit: Arc<AtomicBool>,

    collaborators: BTreeMap<i32, (Option<String>, RectButton)>,
    autocomplete_task: Option<Task<Result<String>>>,

    export_task: Option<mpsc::Receiver<Result<()>>>,
    export_pass_rate: Option<std::path::PathBuf>,
    pack_view: Option<pack::PackView>,
}

impl SongScene {
    pub fn new(mut chart: ChartItem, local_path: Option<String>, icons: Arc<Icons>, rank_icons: [SafeTexture; 8], mods: Mods) -> Self {
        if let Some(path) = &local_path {
            if let Some(local) = get_data().charts.iter().find(|local| &local.local_path == path) {
                chart.info = local.info.clone();
            }
            if let Some(id) = path.strip_prefix("download/") {
                chart.info.id = Some(id.parse().unwrap());
            }
        }
        let illu = if let Some(path) = &chart.local_path {
            let illu = local_illustration(path.clone(), chart.illu.texture.1.clone(), true);
            illu.notify.notify_one();
            illu
        } else if let Some(id) = chart.info.id {
            Illustration {
                texture: chart.illu.texture.clone(),
                notify: Arc::default(),
                task: Some(Task::new({
                    async move {
                        let chart = Ptr::<Chart>::new(id).load().await?;
                        let image = chart.illustration.load_image().await?;
                        Ok((image, None))
                    }
                })),
                loaded: Arc::default(),
                load_time: f32::NAN,
            }
        } else {
            chart.illu
        };
        let record = get_data()
            .charts
            .iter()
            .find(|it| Some(&it.local_path) == local_path.as_ref())
            .and_then(|it| it.record.clone())
            .or_else(|| local_path.as_ref().and_then(|path| get_data().local_records.get(path).cloned().flatten()));
        let fetch_best_task = if get_data().me.is_some() {
            chart.info.id.map(|id| Task::new(Client::best_record(id)))
        } else {
            None
        };
        let id = chart.info.id;
        let offline_mode = get_data().config.offline_mode;
        let icon_star = icons.star.clone();
        Self {
            illu,

            first_in: true,
            pack_view: None,

            back_btn: RectButton::new(),
            play_btn: DRectButton::new(),

            icons,

            next_scene: None,

            preview: None,
            preview_task: Some(Task::new({
                let local_path = local_path.clone();
                async move {
                    if let Some(path) = local_path {
                        let mut fs = fs_from_path(&path)?;
                        let info = fs::load_info(fs.as_mut()).await?;
                        with_effects(
                            AudioClip::decode(fs.load_file(&info.music).await?)?,
                            Some((info.preview_start, info.preview_end.unwrap_or(info.preview_start + 15.))),
                        )
                    } else {
                        preview::load_remote(id.context("missing chart id")?).await
                    }
                }
            })),

            load_task: if offline_mode {
                None
            } else {
                id.map(|it| Task::new(async move { Ptr::new(it).fetch_opt().await }))
            },
            entity: None,
            ppsr_analysis_task: None,
            ppsr_analysis_started: false,
            ppsr_collapsed: false,
            ppsr_toggle: DRectButton::new(),
            ppsr_panel: crate::plugins::PpsrPanelState::default(),
            info: chart.info,
            local_path,

            downloading: None,
            loading_last: 0.,

            rank_icons,
            record,

            fetch_best_task,

            menu: Popup::new(),
            menu_btn: RectButton::new(),
            need_show_menu: false,
            should_delete: Arc::new(AtomicBool::default()),
            menu_options: Vec::new(),

            info_edit: None,
            edit_btn: RectButton::new(),
            edit_scroll: Scroll::new(),

            mods,
            selection_only_detail: false,
            mod_btn: RectButton::new(),
            mod_scroll: Scroll::new(),
            mod_btns: Vec::new(),

            side_content: SideContent::Edit,
            side_enter_time: f32::INFINITY,

            save_task: None,
            upload_task: None,

            ldb: Vec::new(),
            ldb_official: None,
            ldb_pro: None,
            ldb_official_task: None,
            ldb_pro_task: None,
            ldb_official_rank_task: None,
            ldb_rank_task: None,
            ldb_official_rank: RankState::Loading,
            ldb_pro_rank: RankState::Loading,
            ldb_official_failed: false,
            ldb_pro_failed: false,
            ldb_source: if id.is_none() { BoardSource::Local } else { BoardSource::Pro },
            ldb_controls: leaderboard_view::Controls::default(),
            ldb_account: get_data().me.as_ref().map(|it| it.id),
            ldb_btn: RectButton::new(),
            ldb_scroll: Scroll::new(),
            ldb_fader: Fader::new().with_distance(0.12),
            ldb_mode: 0,
            ldb_local: Vec::new(),
            ldb_local_revision: u64::MAX,
            replay_manage_btn: DRectButton::new(),
            replay_filter_btn: DRectButton::new(),
            replay_filter: 0,
            replay_rules_btn: DRectButton::new(),
            replay_rules: Vec::new(),
            replay_rule: None,
            ldb_bl_ver: crate::blacklist::version(),

            info_btn: RectButton::new(),
            info_scroll: Scroll::new(),

            fav_btn: RectButton::new(),
            fav_long_touch: LongTouchState::default(),
            fav_menu: Popup::new().tap_mut(|it| it.set_auto_dismiss(false)),
            fav_menu_options: Vec::new(),
            need_show_fav_menu: false,

            review_task: None,
            chart_should_delete: Arc::default(),
            should_review_approve: Arc::default(),

            edit_tags_task: None,
            tags: TagsDialog::new(false),

            rate_dialog: RateDialog::new(icon_star, false),
            rate_task: None,

            should_update: Arc::default(),

            my_rating_task: if offline_mode {
                None
            } else {
                id.map(|id| {
                    let signed_in = get_data().me.is_some();
                    Task::new(crate::client::pro_chart_rating(id, signed_in))
                })
            },
            pro_rating_average: None,
            my_rate_score: None,

            stabilize_task: None,
            should_stabilize: Arc::default(),
            should_stabilize_approve: Arc::default(),
            should_stabilize_approve_ranked: Arc::default(),

            scene_task: None,

            uploader_btn: RectButton::new(),

            sf: SFader::new(),
            fade_start: 0.,

            tr_start: f32::NAN,
            background: Arc::default(),

            open_web_btn: DRectButton::new(),

            overwrite_from: None,
            overwrite_task: None,

            update_cksum_passed: None,
            update_cksum_task: None,
            chart_type: chart.chart_type,

            is_fav: None,
            toggle_fav_task: None,

            confirm_cancel_edit: Arc::default(),

            collaborators: BTreeMap::new(),
            autocomplete_task: None,

            export_task: None,
            export_pass_rate: None,
        }
    }

    pub(crate) fn prevent_play(&mut self) {
        self.selection_only_detail = true;
    }

    fn start_ppsr_analysis(&mut self) {
        if self.ppsr_analysis_started || !crate::plugins::chart_selected_needed() {
            return;
        }
        let Some(path) = self.local_path.clone() else { return };
        self.ppsr_analysis_started = true;
        let job = crate::plugins::begin_chart_selected();
        let chart_set = if matches!(self.chart_type, ChartType::Integrated) {
            "phigros"
        } else {
            "phira"
        };
        let root = dir::charts();
        self.ppsr_analysis_task = Some(Box::pin(async move {
            let source = if path.starts_with(':') {
                // Platform-bundled assets are read through the platform loader.
                // Parsing, feature extraction and the model still run off-thread.
                let mut fs = fs_from_path(&path)?;
                let info = fs::load_info(fs.as_mut()).await?;
                let bytes = GameScene::load_chart_bytes(fs.as_mut(), &info).await?;
                crate::plugins::SelectedSource::Embedded { info, bytes }
            } else {
                crate::plugins::SelectedSource::Local(std::path::PathBuf::from(root?).join(path))
            };
            crate::plugins::run_selected(job, source, chart_set).await
        }));
    }

    fn start_download(&mut self) -> Result<()> {
        let chart = self.info.clone();
        let Some(entity) = self.entity.clone() else {
            show_message(tl!("still-loading")).error();
            return Ok(());
        };
        self.loading_last = 0.;
        self.downloading = Some(Self::global_start_download(chart, entity, self.local_path.clone())?);
        Ok(())
    }

    pub fn global_start_download(chart: BriefChartInfo, entity: Chart, local_path: Option<String>) -> Result<Downloading> {
        let progress = Arc::new(Mutex::new(None));
        let prog_wk = Arc::downgrade(&progress);
        let status = Arc::new(Mutex::new(tl!("dl-status-fetch")));
        let status_shared = Arc::clone(&status);
        let atomicity = Arc::new(Mutex::new(()));
        Ok(Downloading {
            info: chart.clone(),
            local_path,
            loading_last: 0.,
            cancel_download_btn: DRectButton::new(),
            prog: progress,
            status: status_shared,
            atomicity: atomicity.clone(),
            task: Task::new({
                let path = format!("{}/{}", dir::downloaded_charts()?, Uuid::new_v4());
                let def_illu = BLACK_TEXTURE.clone();
                async move {
                    let path = std::path::Path::new(&path);
                    tokio::fs::create_dir(path).await?;
                    let dir = prpr::dir::Dir::new(path)?;

                    let chart = chart;
                    async fn download(mut file: impl Write, url: &str, prog_wk: &Weak<Mutex<Option<f32>>>) -> Result<()> {
                        let Some(prog) = prog_wk.upgrade() else { return Ok(()) };
                        *prog.lock().unwrap() = None;
                        let req = basic_client_builder().build().unwrap().get(url);
                        let req = if let Some(token) = CLIENT_TOKEN.load().as_ref() {
                            req.header("Authorization", format!("Bearer {token}"))
                        } else {
                            req
                        };
                        let res = send_raw(req).await.with_context(|| tl!("request-failed"))?.error_for_status()?;
                        let size = res.content_length();
                        let mut stream = res.bytes_stream();
                        let mut count = 0;
                        while let Some(chunk) = stream.next().await {
                            let chunk = chunk?;
                            file.write_all(&chunk)?;
                            count += chunk.len() as u64;
                            if let Some(size) = size {
                                *prog.lock().unwrap() = Some(count.min(size) as f32 / size as f32);
                            }
                            if prog_wk.strong_count() == 1 {
                                // cancelled
                                break;
                            }
                        }
                        Ok(())
                    }

                    *status.lock().unwrap() = tl!("dl-status-chart");
                    let mut bytes = Vec::new();
                    download(Cursor::new(&mut bytes), &entity.file.url, &prog_wk).await?;
                    *status.lock().unwrap() = tl!("dl-status-extract");
                    if prog_wk.strong_count() != 0 {
                        unzip_into(Cursor::new(bytes), &dir, false)?;
                    }
                    *status.lock().unwrap() = tl!("dl-status-saving");
                    if let Some(prog) = prog_wk.upgrade() {
                        *prog.lock().unwrap() = None;
                    }
                    let mut info: ChartInfo = serde_yaml::from_reader(dir.open("info.yml")?)?;
                    apply_remote_metadata(&mut info, &entity);
                    info.chart_updated = Some(entity.chart_updated);
                    serde_yaml::to_writer(dir.create("info.yml")?, &info)?;

                    if prog_wk.strong_count() == 0 {
                        // cancelled
                        drop(dir);
                        tokio::fs::remove_dir_all(&path).await?;
                    }

                    let local_path = format!("download/{}", chart.id.unwrap());
                    let to_path = format!("{}/{local_path}", dir::charts()?);
                    let to_path = Path::new(&to_path);
                    {
                        let _guard = atomicity.lock().unwrap();
                        if to_path.exists() {
                            if to_path.is_file() {
                                std::fs::remove_file(to_path)?;
                            } else {
                                std::fs::remove_dir_all(to_path)?;
                            }
                        }
                        std::fs::rename(path, to_path)?;
                    }

                    let tuple = load_local_tuple(&local_path, def_illu, info).await?;

                    Ok((
                        LocalChart {
                            info: tuple.1.clone().into(),
                            local_path,
                            record: None,
                            mods: Mods::default(),
                            played_unlock: false,
                        },
                        tuple,
                    ))
                }
            }),
        })
    }

    fn load_ldb(&mut self) {
        let me = get_data().me.as_ref().map(|it| it.id);
        self.ldb_account = me;
        self.ldb_official_task = None;
        self.ldb_pro_task = None;
        self.ldb_official_rank_task = None;
        self.ldb_rank_task = None;
        self.ldb_official = None;
        self.ldb_pro = None;
        self.ldb_official_failed = false;
        self.ldb_pro_failed = false;
        self.ldb.clear();
        let Some(id) = self.info.id else {
            self.ldb_official_rank = RankState::NoRecord;
            self.ldb_pro_rank = RankState::NoRecord;
            return;
        };
        if get_data().config.offline_mode {
            self.ldb_official_rank = RankState::Offline;
            self.ldb_pro_rank = RankState::Offline;
            return;
        }
        let mode = self.ldb_mode;
        self.ldb_official_rank = match (me, mode) {
            (None, _) => RankState::SignIn,
            (_, 2) => RankState::Unsupported,
            _ => RankState::Loading,
        };
        self.ldb_official_task = Some(Task::new(leaderboard::load(id, mode, Origin::Official, me)));
        self.ldb_pro_rank = match (me, mode) {
            (None, _) => RankState::SignIn,
            (_, 2) => RankState::Unsupported,
            _ => RankState::Loading,
        };
        if let Some(me) = me {
            if mode != 2 {
                self.ldb_official_rank_task = Some(Task::new(leaderboard::load_official_rank(id, mode, me)));
            }
            self.ldb_pro_task = Some(Task::new(leaderboard::load(id, mode, Origin::Pro, Some(me))));
            if mode != 2 {
                let metric = if mode == 1 { "stdScore" } else { "score" };
                self.ldb_rank_task = Some(Task::new(crate::client::pro_player_rank(id, me, metric)));
            }
        }
    }

    fn rebuild_online_ldb(&mut self) {
        self.ldb = leaderboard::select(
            self.ldb_official.as_deref().unwrap_or_default(),
            self.ldb_pro.as_deref().unwrap_or_default(),
            self.ldb_source,
            self.ldb_mode,
            self.ldb_account,
        );
        self.ldb.retain(|it| !crate::blacklist::contains(it.inner.player.id));
        for item in &self.ldb {
            UserManager::request(item.inner.player.id);
        }
        self.ldb_bl_ver = crate::blacklist::version();
    }

    fn ldb_rank_text(state: RankState) -> String {
        match state {
            RankState::Ranked(rank) => format!("#{rank}"),
            RankState::Loading => tl!("ldb-loading").into_owned(),
            RankState::NoRecord => tl!("ldb-no-record").into_owned(),
            RankState::Unavailable => tl!("ldb-unavailable").into_owned(),
            RankState::SignIn => tl!("ldb-sign-in").into_owned(),
            RankState::Offline => tl!("ldb-offline").into_owned(),
            RankState::Unsupported => tl!("ldb-rank-unsupported").into_owned(),
        }
    }

    /// 重建「本地记录」榜单（仅当前谱面的历史成绩，按分数降序、准度平局取高）。
    fn rebuild_local_ldb(&mut self) {
        let key = if let Some(id) = self.info.id {
            format!("id:{id}")
        } else if let Some(p) = &self.local_path {
            format!("local:{p}")
        } else {
            return;
        };
        let mut recs = crate::replay::library::board_records(&key);
        self.replay_rules.clear();
        for rec in &recs {
            let key = rec.replay_rules.clone().unwrap_or_else(|| "unknown".into());
            if !self.replay_rules.iter().any(|(k, _)| k == &key) {
                let label = format!(
                    "{} · {}",
                    rec.replay_mode.as_deref().unwrap_or("Rules not recorded"),
                    rec.replay_speed.map_or("Speed not recorded".into(), |s| format!("{s:.2}×"))
                );
                self.replay_rules.push((key, label));
            }
        }
        let labels: Vec<_> = self.replay_rules.iter().map(|(_, label)| label.clone()).collect();
        for (i, (_, label)) in self.replay_rules.iter_mut().enumerate() {
            if labels.iter().filter(|other| *other == &labels[i]).count() > 1 {
                *label = format!("{} · config {}", labels[i], i + 1);
            }
        }
        recs.retain(|r| {
            self.replay_rule
                .as_ref()
                .is_none_or(|key| r.replay_rules.as_deref().unwrap_or("unknown") == key)
        });
        recs.retain(|r| self.replay_filter == 0 || (self.replay_filter == 2) == r.replay_imported);
        recs.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(b.accuracy.partial_cmp(&a.accuracy).unwrap_or(std::cmp::Ordering::Equal))
        });
        self.ldb_local = recs.into_iter().map(|r| (r, RectButton::new())).collect();
    }

    fn update_record(&mut self, new_rec: SimpleRecord) -> Result<()> {
        // 本地成绩历史：每一局都记一条（和「最佳成绩」的更新逻辑互相独立）。
        if new_rec.num_of_notes > 0 {
            let _ = crate::history::record_play(
                self.info.id,
                self.local_path.as_deref(),
                &self.info.name,
                &self.info.level,
                self.info.difficulty,
                new_rec.score.max(0) as u32,
                new_rec.accuracy as f64,
                new_rec.max_combo,
                new_rec.num_of_notes,
                new_rec.counts,
                new_rec.grade_counts,
                new_rec.grading,
                &new_rec.hist,
                new_rec.std,
                true,
            );
        }
        if new_rec.grading.is_some_and(|g| g.detailed) {
            return Ok(());
        }
        let rec = get_data_mut()
            .charts
            .iter_mut()
            .find(|it| Some(&it.local_path) == self.local_path.as_ref())
            .map(|it| &mut it.record)
            .or_else(|| {
                self.local_path
                    .clone()
                    .map(|path| get_data_mut().local_records.entry(path).or_insert(None))
            });
        let Some(rec) = rec else {
            if let Some(rec) = &mut self.record {
                rec.update(&new_rec);
            } else {
                self.record = Some(new_rec);
            }
            return Ok(());
        };
        if let Some(rec) = rec {
            if rec.update(&new_rec) {
                save_data()?;
            }
        } else {
            *rec = Some(new_rec);
            save_data()?;
        }
        self.record = rec.clone();
        Ok(())
    }

    fn update_menu(&mut self) {
        self.menu_options.clear();
        if self.local_path.as_ref().is_some_and(|it| !it.starts_with(':')) {
            self.menu_options.push("delete");
        }
        if self.info.id.is_some() {
            self.menu_options.push("rate");
        }
        if let Some(local_path) = &self.local_path {
            self.menu_options.push("exercise");
            self.menu_options.push("offset");
            self.menu_options.push("pass-rate-edit");
            self.menu_options.push("pass-rate-export");
            if get_data()
                .charts
                .iter()
                .find(|it| it.local_path == *local_path)
                .is_some_and(|it| it.info.has_unlock && it.played_unlock)
            {
                self.menu_options.push("unlock");
            }
        }
        let perms = get_data().me.as_ref().map(|it| it.perms()).unwrap_or_default();
        let is_uploader = get_data()
            .me
            .as_ref()
            .is_some_and(|it| Some(it.id) == self.info.uploader.as_ref().map(|it| it.id));
        if self.info.id.is_some() && (perms.contains(Permissions::REVIEW) || perms.contains(Permissions::REVIEW_PECJAM)) {
            if self.entity.as_ref().is_some_and(|it| !it.reviewed && !it.stable_request) {
                self.menu_options.push("review-approve");
                self.menu_options.push("review-deny");
            }
            self.menu_options.push("review-edit-tags");
        }
        if self.info.id.is_some() && is_uploader && self.entity.as_ref().is_some_and(|it| !it.stable && !it.stable_request) {
            self.menu_options.push("stabilize");
        }
        if self.info.id.is_some() && self.entity.as_ref().is_some_and(|it| it.stable_request) && perms.contains(Permissions::STABILIZE_CHART) {
            self.menu_options.push("stabilize-approve");
            self.menu_options.push("stabilize-approve-ranked");
            self.menu_options.push("stabilize-comment");
            self.menu_options.push("stabilize-deny");
        }
        if self.info.id.is_some()
            && self.entity.as_ref().is_some_and(|it| {
                if it.stable {
                    perms.contains(Permissions::DELETE_STABLE)
                } else {
                    is_uploader || perms.contains(Permissions::DELETE_UNSTABLE)
                }
            })
        {
            self.menu_options.push("review-del");
        }
        if self.local_path.as_ref().is_some_and(|it| !it.starts_with(':')) {
            self.menu_options.push("export");
        }
        self.menu.set_options(self.menu_options.iter().map(|it| tl!(*it).into_owned()).collect());
    }

    fn launch(&mut self, mode: GameMode, force_unlock: bool) -> Result<()> {
        if self.selection_only_detail {
            show_message("Go back to the song list and choose a chart").warn();
            return Ok(());
        }
        let local_path = self.local_path.as_ref().unwrap();
        let is_unlock = force_unlock || (mode == GameMode::Normal && Self::needs_unlock(local_path));

        // 登记本次谱面元信息，供回放录制写入（下载 URL 内容寻址，可定位到当前版本）。
        crate::replay::set_next_chart_meta(
            self.entity.as_ref().map(|it| it.file.url.clone()),
            self.info.chart_updated.map(|it| it.timestamp_millis()),
        );

        self.scene_task =
            Self::global_launch(self.info.id, local_path, self.mods, mode, Some(self.background.clone()), self.record.clone(), is_unlock)?;

        Ok(())
    }

    fn needs_unlock(path: &str) -> bool {
        get_data()
            .charts
            .iter()
            .find(|it| it.local_path == path)
            .is_some_and(|it| it.info.has_unlock && !it.played_unlock)
    }

    /// Direct menu launch uses the same chart mods, normal play, unlock, upload,
    /// replay and local record pipeline as the native detail page.
    pub(crate) fn launch_from_library(chart: &crate::data::LocalChart, mods: Option<Mods>) -> Result<LocalSceneTask> {
        let path = &chart.local_path;
        let id = path.strip_prefix("download/").and_then(|id| id.parse().ok()).or(chart.info.id);
        let record = chart.record.clone().or_else(|| get_data().local_records.get(path).cloned().flatten());
        crate::replay::set_next_chart_meta(None, chart.info.chart_updated.map(|it| it.timestamp_millis()));
        Self::global_launch(id, path, mods.unwrap_or(chart.mods), GameMode::Normal, None, record, Self::needs_unlock(path))
    }

    #[must_use = "futures do nothing unless you `.await` or poll them"]
    #[allow(clippy::too_many_arguments)]
    pub fn global_launch(
        id: Option<i32>,
        local_path: &str,
        mods: Mods,
        mode: GameMode,
        background_output: Option<Arc<Mutex<Option<SafeTexture>>>>,
        record: Option<SimpleRecord>,
        is_unlock: bool,
    ) -> Result<LocalSceneTask> {
        // Preset judgement mods must survive the per-chart mod assignment below.
        let mods = get_data().config.chart_mods(mods);
        let run_config = get_data().config.clone();
        let mut fs = fs_from_path(local_path)?;
        let can_rated = id.is_some() || local_path.starts_with(':');
        #[cfg(feature = "video")]
        let local_path = local_path.to_owned();
        // 是否计入成绩：与上传闸门同口径——本局未改动判定 / 玩法（`is_official_play`）、
        // 非离线、且谱面可计成绩。
        let rated = {
            let config = &run_config;
            !config.offline_mode && can_rated && config.is_official_play(mods)
        };
        if !rated && can_rated && mode == GameMode::Normal {
            show_message(tl!("warn-unrated")).warn();
        }
        // Phira Pro：回放录制。仅在正常游玩（非自动）时挂载。
        let replay_rec = if matches!(mode, GameMode::Normal) && !run_config.autoplay() {
            let chart = match id {
                Some(id) => Some(crate::replay::ChartRef::Id(id)),
                None => Some(crate::replay::ChartRef::Local(local_path.to_owned())),
            };
            let cfg = run_config.clone();
            Some(crate::replay::recorder(chart, cfg.offset, cfg.speed, mods.bits() as u32))
        } else {
            None
        };
        let update_fn: Option<UpdateFn> = replay_rec;

        let save_fn: Option<SaveFn> = Some(Box::new({
            let local_path = local_path.to_string();
            let chart_id = id;
            move |new_rec, rated| -> Result<()> {
                crate::plugins::result(&new_rec);
                // 本地成绩历史：每一局都记一条（与「最佳成绩」的更新互相独立）。
                if new_rec.num_of_notes > 0 {
                    let (name, level, difficulty) = get_data()
                        .charts
                        .iter()
                        .find(|it| it.local_path == local_path)
                        .map(|it| (it.info.name.clone(), it.info.level.clone(), it.info.difficulty))
                        .unwrap_or_else(|| (local_path.clone(), String::new(), 0.));
                    let time = crate::history::record_play(
                        chart_id,
                        Some(local_path.as_str()),
                        &name,
                        &level,
                        difficulty,
                        new_rec.score.max(0) as u32,
                        new_rec.accuracy as f64,
                        new_rec.max_combo,
                        new_rec.num_of_notes,
                        new_rec.counts,
                        new_rec.grade_counts,
                        new_rec.grading,
                        &new_rec.hist,
                        new_rec.std,
                        rated,
                    )
                    .ok();
                    // 回放落盘：与成绩历史用同一时间戳命名，详情页据此按 key+time 命中。
                    if let Some(time) = time {
                        let key = crate::replay::key_for(chart_id, Some(local_path.as_str()));
                        if let Some(path) = crate::replay::save_recording(&key, time) {
                            crate::history::attach_replay(&key, time, &path)?;
                        }
                    } else {
                        crate::replay::discard_recording();
                    }
                } else {
                    crate::replay::discard_recording();
                }
                if new_rec.grading.is_some_and(|g| g.detailed) {
                    return Ok(());
                }
                // Unrated plays keep their history and replay, but never touch PB.
                if !rated {
                    return Ok(());
                }
                let rec = get_data_mut()
                    .charts
                    .iter_mut()
                    .find(|it| it.local_path == local_path)
                    .map(|it| &mut it.record)
                    .or_else(|| Some(get_data_mut().local_records.entry(local_path.clone()).or_insert(None)))
                    .unwrap();
                if let Some(rec) = rec {
                    if rec.update(&new_rec) {
                        save_data()?;
                    }
                } else {
                    *rec = Some(new_rec);
                    save_data()?;
                }
                Ok(())
            }
        }));

        let practice_source = local_path.to_owned();
        Ok(Some(Box::pin(async move {
            let mut info = fs::load_info(fs.as_mut()).await?;
            info.id = id;
            if update_fn.is_some() {
                crate::replay::library::record_identity(fs.as_mut(), &info).await?;
            }
            let mut config = run_config;
            config.practice_local_path = Some(practice_source);
            if matches!(mode, GameMode::Normal | GameMode::PassRate) {
                config.pass_rate_path = Some(crate::pass_rate::path(config.practice_local_path.as_deref().unwrap())?);
            }
            config.player_name = get_data()
                .me
                .as_ref()
                .map(|it| it.name.clone())
                .unwrap_or_else(|| tl!("guest").into_owned());
            config.res_pack_path = get_data().selected_respack_path()?;
            config.mods = mods;
            let preload = LoadingScene::load(fs.as_mut(), &info.illustration).await?;
            if let Some(output) = background_output {
                *output.lock().unwrap() = Some(preload.1.clone());
            }
            let player = get_data().me.as_ref().map(|it| BasicPlayer {
                avatar: UserManager::get_avatar(it.id).flatten(),
                id: it.id,
                rks: it.rks,
                historic_best: record.map_or(0, |it| it.score as u32),
            });
            let upload_fn: Option<UploadFn> = Some(Arc::new(move |score: UploadScore| {
                Task::new(async move {
                    let resp = crate::client::pro_upload_score(&score).await?;
                    leaderboard::invalidate(id.unwrap_or(score.chart));
                    RECORD_ID.store(resp.id as i32, Ordering::Relaxed);
                    Ok(RecordUpdateState {
                        best: resp.new_best,
                        improvement: resp.improvement,
                    })
                })
            }));
            // 上传门槛：需要有登录账号（未登录不产生上传任务）；能否上传最终由 prpr 侧的
            // `Config::is_official_play` 决定——改动过判定 / 玩法的对局一律不上传。
            let upload_fn = upload_fn.filter(|_| get_data().me.is_some() && !config.mods.contains(Mods::PERFECT_SOUND));
            if is_unlock {
                #[cfg(not(feature = "video"))]
                {
                    warn!("this build does not support unlock video.");
                    LoadingScene::new(mode, info, config, fs, player, upload_fn, update_fn, save_fn, Some(preload))
                        .await
                        .map(|it| NextScene::Overlay(Box::new(it)))
                }
                #[cfg(feature = "video")]
                {
                    let chart = get_data_mut().charts.iter_mut().find(|it| it.local_path == local_path).unwrap();
                    if !chart.played_unlock {
                        chart.played_unlock = true;
                        save_data()?;
                    }

                    UnlockScene::new(mode, info, config, fs, player, upload_fn, update_fn, save_fn, Some(preload))
                        .await
                        .map(|it| NextScene::Overlay(Box::new(it)))
                }
            } else {
                LoadingScene::new(mode, info, config, fs, player, upload_fn, update_fn, save_fn, Some(preload))
                    .await
                    .map(|it| NextScene::Overlay(Box::new(it)))
            }
        })))
    }

    fn is_owner(&self) -> bool {
        self.info.id.is_none()
            || (self.info.created.is_some() && self.info.uploader.as_ref().map(|it| it.id) == get_data().me.as_ref().map(|it| it.id))
    }

    fn hide_side(&mut self, rt: f32) {
        self.side_enter_time = -rt;
    }

    fn side_chart_info(&mut self, ui: &mut Ui, rt: f32) -> Result<()> {
        let h = 0.11;
        let pad = 0.03;
        let width = self.side_content.width() - pad;

        let is_owner = self.is_owner();
        let online = self.info.id.is_some();
        let vpad = 0.02;
        let hpad = 0.01;
        let dx = width / if is_owner { 3. } else { 2. };
        let mut r = Rect::new(hpad, ui.top * 2. - h + vpad, dx - hpad * 2., h - vpad * 2.);
        if ui.button("cancel", r, tl!("edit-cancel")) {
            if self.info_edit.as_ref().is_some_and(|it| it.updated) {
                confirm_dialog(tl!("warn"), tl!("cancel-not-saved"), self.confirm_cancel_edit.clone());
            } else {
                self.hide_side(rt);
            }
        }
        if is_owner {
            r.x += dx;
            if ui.button(
                "upload",
                r,
                if self.info.id.is_none() {
                    tl!("edit-upload")
                } else {
                    tl!("edit-update")
                },
            ) {
                if self.info_edit.as_ref().unwrap().updated && !UPLOAD_NOT_SAVED.load(Ordering::SeqCst) {
                    Dialog::simple(tl!("upload-not-saved"))
                        .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                        .listener(|_dialog, pos| {
                            if pos == 1 {
                                UPLOAD_NOT_SAVED.store(true, Ordering::SeqCst);
                            }
                            false
                        })
                        .show();
                } else {
                    let path = self.local_path.as_ref().unwrap();
                    if get_data().me.is_none() {
                        show_message(tl!("upload-login-first"));
                    } else if path.starts_with(':') {
                        show_message(tl!("upload-builtin"));
                    } else {
                        self.update_cksum_passed = None;
                        Dialog::plain(tl!("upload-rules"), tl!("upload-rules-content"))
                            .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                            .listener(|_dialog, pos| {
                                if pos == 1 {
                                    CONFIRM_UPLOAD.store(true, Ordering::SeqCst);
                                }
                                pos == -2
                            })
                            .show();
                    }
                }
            }
        }
        r.x += dx;
        if ui.button("save", r, tl!("edit-save")) {
            self.try_save_with_autocomplete();
        }

        ui.ensure_touches()
            .retain(|it| !matches!(it.phase, TouchPhase::Started) || self.edit_scroll.contains(it));

        self.edit_scroll.size((width, ui.top * 2. - h));
        self.edit_scroll.render(ui, |ui| {
            let (w, mut h) = render_chart_info(ui, self.info_edit.as_mut().unwrap(), width);
            h += 0.06;
            ui.dy(h);
            let mut r = Rect::new(0.04, 0., 0.23, 0.07);
            if ui.button("edit_tags", r, tl!("edit-tags")) {
                self.tags.set(self.info_edit.as_ref().unwrap().info.tags.clone());
                self.tags.enter(rt);
            }
            if is_owner && online {
                r.x += r.w + 0.01;
                if ui.button("overwrite", r, tl!("edit-overwrite")) {
                    request_file("overwrite");
                }
            }
            (w, h + 0.1)
        });
        Ok(())
    }

    fn side_ldb(&mut self, ui: &mut Ui, rt: f32) {
        let width = self.side_content.width();
        let height = ui.top * 2.;
        let local = self.ldb_source == BoardSource::Local;
        if local && self.ldb_local_revision != history::revision().wrapping_add(crate::replay::library::revision()) {
            self.rebuild_local_ldb();
            self.ldb_local_revision = history::revision().wrapping_add(crate::replay::library::revision());
        }
        let source = match self.ldb_source {
            BoardSource::Pro => 0,
            BoardSource::Mixed => 1,
            BoardSource::Local => 2,
        };
        let layout = leaderboard_view::header(ui, width, height, &self.info.name, source, self.ldb_mode, rt, &mut self.ldb_controls);
        if local {
            self.replay_manage_btn
                .render_text(ui, Rect::new(0.035, layout.metric_y, (width - 0.09) / 3., 0.055), rt, "Import / manage replays", 0.34, false);
            self.replay_filter_btn.render_text(
                ui,
                Rect::new(0.045 + (width - 0.09) / 3., layout.metric_y, (width - 0.09) / 3., 0.055),
                rt,
                ["All", "Mine", "Imported"][self.replay_filter as usize],
                0.34,
                false,
            );
            let rule_label = self
                .replay_rule
                .as_ref()
                .and_then(|key| self.replay_rules.iter().find(|(k, _)| k == key))
                .map_or("All rules", |(_, label)| label.as_str());
            self.replay_rules_btn.render_text(
                ui,
                Rect::new(0.055 + 2. * (width - 0.09) / 3., layout.metric_y, (width - 0.09) / 3., 0.055),
                rt,
                rule_label,
                0.30,
                self.replay_rule.is_some(),
            );
            leaderboard_view::note(ui, width, layout.ranks_y, &tl!("ldb-local-count", "count" => self.ldb_local.len().to_string()));
        } else {
            leaderboard_view::rank_lines(
                ui,
                Rect::new(0.035, layout.ranks_y, width - 0.07, 0.135),
                &tl!("ldb-my-ranks"),
                &Self::ldb_rank_text(self.ldb_official_rank),
                &Self::ldb_rank_text(self.ldb_pro_rank),
            );
        }
        let pro_pending = self.ldb_pro_task.is_some();
        let official_pending = self.ldb_official_task.is_some();
        let pending = match self.ldb_source {
            BoardSource::Pro => pro_pending,
            BoardSource::Mixed => pro_pending || official_pending,
            BoardSource::Local => false,
        };
        let note = if local {
            tl!("ldb-local-hint")
        } else if get_data().config.offline_mode {
            tl!("ldb-offline-hint")
        } else if self.ldb_mode == 2 {
            tl!("ldb-accuracy-hint")
        } else if self.ldb_source == BoardSource::Mixed && (self.ldb_pro_failed || self.ldb_official_failed) {
            tl!("ldb-partial-hint")
        } else if pending {
            tl!("ldb-loading")
        } else if self.ldb_source == BoardSource::Mixed {
            tl!("ldb-mixed-hint")
        } else {
            tl!("ldb-pro-hint")
        };
        leaderboard_view::note(ui, width, layout.note_y, &note);
        let list_height = (height - layout.list_y - 0.02).max(0.12);
        let list_width = width - 0.06;
        self.ldb_scroll.size((list_width, list_height));
        let off = self.ldb_scroll.y_scroller.offset;
        ui.scope(|ui| {
            ui.dx(0.03);
            ui.dy(layout.list_y);
            let empty = if local { self.ldb_local.is_empty() } else { self.ldb.is_empty() };
            if empty {
                let message = if local {
                    tl!("ldb-local-empty")
                } else if pending {
                    tl!("ldb-loading")
                } else if get_data().config.offline_mode {
                    tl!("ldb-offline-hint")
                } else if self.ldb_source == BoardSource::Pro && self.ldb_account.is_none() {
                    tl!("ldb-sign-in-hint")
                } else if (self.ldb_source == BoardSource::Pro && self.ldb_pro_failed)
                    || (self.ldb_source == BoardSource::Mixed && (self.ldb_official_failed || self.ldb_pro_failed))
                {
                    tl!("ldb-load-failed")
                } else {
                    tl!("ldb-empty")
                };
                // Keep a valid scroll hit area even for empty or failed boards, so pull-to-refresh works.
                self.ldb_scroll.render(ui, |ui| {
                    render_release_to_refresh(ui, list_width / 2., off);
                    leaderboard_view::empty(ui, list_width, list_height, &message, pending, rt);
                    (list_width, list_height)
                });
                return;
            }
            let me = self.ldb_account;
            self.ldb_scroll.render(ui, |ui| {
                render_release_to_refresh(ui, list_width / 2., off);
                let row_height = layout.row_height;
                let mut y = 0.;
                self.ldb_fader.reset();
                self.ldb_fader.for_sub(|fader| {
                    if local {
                        for (rec, btn) in &mut self.ldb_local {
                            if y + row_height < off || y > off + list_height {
                                *btn = RectButton::new();
                            } else {
                                let (name, color) = me
                                    .and_then(UserManager::name_and_color)
                                    .unwrap_or_else(|| (tl!("guest").into_owned(), WHITE));
                                fader.render(ui, rt, |ui| {
                                    leaderboard_view::row(
                                        ui,
                                        list_width,
                                        row_height,
                                        rt,
                                        leaderboard_view::Row {
                                            rank: None,
                                            name: rec.replay_player.clone().unwrap_or_else(|| {
                                                if rec.replay_imported {
                                                    "Not recorded".into()
                                                } else {
                                                    name
                                                }
                                            }),
                                            name_color: if rec.replay_imported { WHITE } else { color },
                                            avatar: if rec.replay_imported {
                                                Err(self.icons.user.clone())
                                            } else {
                                                me.map_or_else(|| Err(self.icons.user.clone()), |id| UserManager::opt_avatar(id, &self.icons.user))
                                            },
                                            metric: if rec.replay_result_unknown {
                                                "Score not recorded".into()
                                            } else {
                                                format!("{:07}", rec.score)
                                            },
                                            detail: format!(
                                                "{} · {} · {} · {}",
                                                rec.replay_mode.as_deref().unwrap_or("Rules not recorded"),
                                                rec.replay_speed.map_or("Speed not recorded".into(), |s| format!("{s:.2}×")),
                                                if rec.replay_result_unknown {
                                                    "Score not recorded".into()
                                                } else {
                                                    format!("{:.2}%", rec.accuracy * 100.)
                                                },
                                                if rec.time > 0 { rec.time_text() } else { "Time not recorded".into() }
                                            ),
                                            source: if rec.replay_imported {
                                                "Import replay".into()
                                            } else {
                                                tl!("ldb-local").into_owned()
                                            },
                                            pro: false,
                                            me: !rec.replay_imported,
                                            btn,
                                        },
                                    )
                                });
                            }
                            ui.dy(row_height);
                            y += row_height;
                        }
                    } else {
                        for item in &mut self.ldb {
                            if y + row_height < off || y > off + list_height {
                                item.btn = RectButton::new();
                            } else {
                                let rec = &item.inner;
                                let (name, color) =
                                    UserManager::name_and_color(rec.player.id).unwrap_or_else(|| (format!("ID {}", rec.player.id), WHITE));
                                let metric = match self.ldb_mode {
                                    1 => format!("{:07}", rec.std_score.unwrap_or(0.) as i64),
                                    2 => format!("{:.2}%", rec.accuracy * 100.),
                                    _ => format!("{:07}", rec.score),
                                };
                                let detail = match self.ldb_mode {
                                    1 => format!("{:.2}ms · {:.2}%", rec.std.unwrap_or(0.) * 1000., rec.accuracy * 100.),
                                    2 => format!("{:07}", rec.score),
                                    _ => format!("{:.2}%{}", rec.accuracy * 100., if rec.full_combo { " · FC" } else { "" }),
                                };
                                let pro = item.origin == Origin::Pro;
                                fader.render(ui, rt, |ui| {
                                    leaderboard_view::row(
                                        ui,
                                        list_width,
                                        row_height,
                                        rt,
                                        leaderboard_view::Row {
                                            rank: item.rank,
                                            name,
                                            name_color: color,
                                            avatar: UserManager::opt_avatar(rec.player.id, &self.icons.user),
                                            metric,
                                            detail,
                                            source: if pro { tl!("ldb-pro-server") } else { tl!("ldb-official-server") }.into_owned(),
                                            pro,
                                            me: me == Some(rec.player.id),
                                            btn: &mut item.btn,
                                        },
                                    )
                                });
                            }
                            ui.dy(row_height);
                            y += row_height;
                        }
                    }
                });
                (list_width, y)
            });
        });
    }

    fn side_info(&mut self, ui: &mut Ui, rt: f32) {
        let pad = 0.03;
        ui.dx(pad);
        ui.dy(0.03);
        let width = self.side_content.width() - pad;
        self.info_scroll.size((width - pad, ui.top * 2. - 0.06));
        self.info_scroll.render(ui, |ui| {
            let mut h = 0.;
            macro_rules! dy {
                ($e:expr) => {{
                    let dy = $e;
                    h += dy;
                    ui.dy(dy);
                }};
            }
            let mw = width - pad * 3.;
            if self.info.id.is_some() {
                let r = Rect::new(0.03, 0., mw, 0.12).nonuniform_feather(-0.03, -0.01);
                self.open_web_btn.render_text(ui, r, rt, ttl!("open-in-web"), 0.6, true);
                dy!(r.h + 0.04);
            }
            if let Some(uploader) = &self.info.uploader {
                let c = 0.06;
                let s = 0.05;
                let r = ui.avatar(c, c, s, rt, UserManager::opt_avatar(uploader.id, &self.icons.user));
                self.uploader_btn.set(ui, Rect::new(c - s, c - s, s * 2., s * 2.));
                if let Some((name, color)) = UserManager::name_and_color(uploader.id) {
                    ui.text(name)
                        .pos(r.right() + 0.02, r.center().y)
                        .anchor(0., 0.5)
                        .no_baseline()
                        .max_width(width - 0.15)
                        .size(0.6)
                        .color(color)
                        .draw();
                }
                dy!(0.14);
            }
            if !self.collaborators.is_empty() {
                dy!(ui.text(tl!("info-collaborators")).size(0.4).color(semi_white(0.7)).draw().h + 0.02);
                for (collab_id, (role, btn)) in &mut self.collaborators {
                    let c = 0.06;
                    let s = 0.05;
                    let r = ui.avatar(c, c, s, rt, UserManager::opt_avatar(*collab_id, &self.icons.user));
                    btn.set(ui, Rect::new(c - s, c - s, s * 2., s * 2.));
                    if let Some((name, color)) = UserManager::name_and_color(*collab_id) {
                        let name_r = ui
                            .text(name)
                            .pos(r.right() + 0.02, r.center().y - if role.is_some() { 0.01 } else { 0. })
                            .anchor(0., 0.5)
                            .no_baseline()
                            .max_width(width - 0.15)
                            .size(0.5)
                            .color(color)
                            .draw();
                        if let Some(role_text) = role {
                            ui.text(role_text.as_str())
                                .pos(r.right() + 0.02, name_r.bottom() + 0.005)
                                .size(0.35)
                                .color(semi_white(0.6))
                                .draw();
                        }
                    }
                    dy!(0.14);
                }
            }

            let mut item = |title: Cow<'_, str>, content: Cow<'_, str>| {
                dy!(ui.text(title).size(0.4).color(semi_white(0.7)).draw().h + 0.02);
                dy!(ui.text(content).pos(pad, 0.).size(0.6).multiline().max_width(mw).draw().h + 0.03);
            };
            item(tl!("info-name"), self.info.name.as_str().into());
            item(tl!("info-composer"), self.info.composer.as_str().into());
            item(tl!("info-charter"), self.info.charter.as_str().into());
            item(tl!("info-difficulty"), format!("{} ({:.1})", self.info.level, self.info.difficulty).into());
            item(tl!("info-desc"), self.info.intro.as_str().into());
            if let Some((average, count)) = self.pro_rating_average {
                item(format!("{} (Pro)", tl!("info-rating")).into(), format!("{:.2} / 5.00 ({count})", average / 2.).into());
            }
            if let Some(entity) = &self.entity {
                if let Some(rating) = entity.rating {
                    item(format!("{} (Phira)", tl!("info-rating")).into(), format!("{:.2} / 5.00", rating * 5.).into());
                }
                item(
                    tl!("info-type"),
                    format!(
                        "{}{}",
                        if entity.reviewed { tl!("reviewed") } else { tl!("unreviewed") },
                        match (entity.stable, entity.ranked) {
                            (true, true) => ttl!("chart-ranked"),
                            (true, false) => ttl!("chart-special"),
                            (false, _) => ttl!("chart-unstable"),
                        }
                    )
                    .into(),
                );
                item(tl!("info-tags"), entity.tags.iter().map(|it| format!("#{it}")).join(" ").into());
            }
            if let Some(id) = self.info.id {
                item("ID".into(), id.to_string().into());
            }
            (width, h)
        });
    }

    fn side_mods(&mut self, ui: &mut Ui, rt: f32) {
        let pad = 0.03;
        ui.dx(pad);
        ui.dy(0.03);
        let width = self.side_content.width() - pad;
        self.mod_scroll.size((width - pad, ui.top * 2. - 0.06));
        self.mod_scroll.render(ui, |ui| {
            const ITEM_HEIGHT: f32 = 0.15;
            let mut h = 0.;
            macro_rules! dy {
                ($e:expr) => {{
                    let dy = $e;
                    h += dy;
                    ui.dy(dy);
                }};
            }
            dy!(ui.text(tl!("mods")).size(0.9).draw_using(&BOLD_FONT).h + 0.02);
            let rh = ITEM_HEIGHT * 3. / 5.;
            let mut index = 0;
            let mut item = |title: Cow<'_, str>, subtitle: Option<Cow<'_, str>>, flag: Mods| {
                const TITLE_SIZE: f32 = 0.6;
                const SUBTITLE_SIZE: f32 = 0.35;
                const LEFT: f32 = 0.03;
                const PAD: f32 = 0.01;
                const SUB_MAX_WIDTH: f32 = 0.46;
                let mut row_height = ITEM_HEIGHT;
                if let Some(subtitle) = subtitle {
                    let r1 = ui
                        .text(Cow::clone(&title))
                        .no_baseline()
                        .size(TITLE_SIZE)
                        .max_width(SUB_MAX_WIDTH)
                        .measure();
                    let r2 = ui
                        .text(Cow::clone(&subtitle))
                        .size(SUBTITLE_SIZE)
                        .max_width(SUB_MAX_WIDTH)
                        .multiline()
                        .no_baseline()
                        .measure();
                    let h = r1.h + PAD + r2.h;
                    row_height = row_height.max(h + 0.04);
                    ui.text(subtitle)
                        .pos(LEFT, (row_height + h) / 2. - r2.h)
                        .size(SUBTITLE_SIZE)
                        .max_width(SUB_MAX_WIDTH)
                        .multiline()
                        .no_baseline()
                        .color(semi_white(0.6))
                        .draw();
                    ui.text(title)
                        .pos(LEFT, (row_height - h) / 2.)
                        .no_baseline()
                        .size(TITLE_SIZE)
                        .max_width(SUB_MAX_WIDTH)
                        .draw();
                } else {
                    ui.text(title)
                        .pos(LEFT, ITEM_HEIGHT / 2.)
                        .anchor(0., 0.5)
                        .no_baseline()
                        .size(TITLE_SIZE)
                        .max_width(SUB_MAX_WIDTH)
                        .draw();
                }
                if self.mod_btns.len() <= index {
                    self.mod_btns.push(Default::default());
                }
                let (btn, clicked) = &mut self.mod_btns[index];
                if *clicked {
                    *clicked = false;
                    if flag == Mods::NOTE_BEHAVIOR {
                        self.mods.cycle_note_behavior();
                    } else {
                        self.mods.toggle_mod(flag);
                    }
                    // Phira Pro Flash（轻量版）：开启「自动游玩」后本局成绩不可上传
                    // （自动游玩属于 UNRATED），并把所有会影响上传的设置恢复成官方默认。
                    #[cfg(flash)]
                    {
                        if flag == Mods::AUTOPLAY && self.mods.contains(Mods::AUTOPLAY) {
                            get_data_mut().config.sanitize_on_autoplay();
                            let _ = save_data();
                            show_message(tl!("flash-autoplay-unrated")).warn();
                        }
                    }
                }
                let on = self.mods.intersects(flag);
                let rr = Rect::new(width - 0.24, (row_height - rh) / 2., 0.2, rh);
                let oh = rr.h;
                btn.build(ui, rt, rr, |ui, path| {
                    let ct = rr.center();
                    ui.fill_path(&path, if on { WHITE } else { ui.background() });
                    let label = if flag == Mods::NOTE_BEHAVIOR {
                        match self.mods.note_behavior() {
                            prpr::practice::NoteBehavior::Original => tl!("mods-note-original"),
                            prpr::practice::NoteBehavior::Tap => "Tap".into(),
                            prpr::practice::NoteBehavior::Drag => "Drag".into(),
                            prpr::practice::NoteBehavior::Flick => "Flick".into(),
                        }
                    } else if on {
                        ttl!("switch-on")
                    } else {
                        ttl!("switch-off")
                    };
                    ui.text(label)
                        .pos(ct.x, ct.y)
                        .anchor(0.5, 0.5)
                        .no_baseline()
                        .size(0.5 * (1. - (1. - rr.h / oh).powf(1.3)))
                        .max_width(rr.w)
                        .color(if on { Color::new(0.3, 0.3, 0.3, 1.) } else { WHITE })
                        .draw();
                });
                dy!(row_height);
                index += 1;
            };
            if self.selection_only_detail {
                item(tl!("mods-flip-x"), Some(tl!("mods-flip-x-sub")), Mods::FLIP_X);
                item(tl!("mods-fade-in"), Some(tl!("mods-fade-in-sub")), Mods::FADE_IN);
                item(tl!("mods-fade-out"), Some(tl!("mods-fade-out-sub")), Mods::FADE_OUT);
                item(tl!("mods-rainbow"), Some(tl!("mods-rainbow-sub")), Mods::RAINBOW);
            } else {
                item(tl!("mods-autoplay"), Some(tl!("mods-autoplay-sub")), Mods::AUTOPLAY);
                item(tl!("mods-perfect-sound"), Some(tl!("mods-perfect-sound-sub")), Mods::PERFECT_SOUND);
                item(tl!("mods-flip-x"), Some(tl!("mods-flip-x-sub")), Mods::FLIP_X);
                item(tl!("mods-fade-in"), Some(tl!("mods-fade-in-sub")), Mods::FADE_IN);
                item(tl!("mods-fade-out"), Some(tl!("mods-fade-out-sub")), Mods::FADE_OUT);
                item(tl!("mods-nightcore"), Some(tl!("mods-nightcore-sub")), Mods::NIGHTCORE);
                item(tl!("mods-rainbow"), Some(tl!("mods-rainbow-sub")), Mods::RAINBOW);
                item(tl!("mods-instant-death-ap"), Some(tl!("mods-instant-death-ap-sub")), Mods::INSTANT_DEATH_AP);
                item(tl!("mods-instant-death-fc"), Some(tl!("mods-instant-death-fc-sub")), Mods::INSTANT_DEATH_FC);
                // Phira Pro Flash（轻量版）：**所有改判 / 降难度 Mod 一律不提供**
                // （严格判定会改判定窗口，全屏判定改判定范围，无失败 / 去连击分改判定与计分规则）。
                if !cfg!(flash) {
                    item(
                        tl!("mods-strict-judge"),
                        Some(if get_data().config.mods.contains(Mods::STRICT_JUDGE) {
                            tl!("mods-strict-global-on")
                        } else {
                            tl!("mods-strict-judge-sub")
                        }),
                        Mods::STRICT_JUDGE,
                    );
                    item(tl!("mods-fullscreen-judge"), Some(tl!("mods-fullscreen-judge-sub")), Mods::FULLSCREEN_JUDGE);
                    item(tl!("mods-milthm"), Some(tl!("mods-milthm-sub")), Mods::MILTHM);
                    item(tl!("mods-no-fail"), Some(tl!("mods-no-fail-sub")), Mods::NO_FAIL);
                    item(tl!("mods-no-combo-score"), Some(tl!("mods-no-combo-score-sub")), Mods::NO_COMBO_SCORE);
                }
                item(tl!("mods-no-shader"), Some(tl!("mods-no-shader-sub")), Mods::NO_SHADER);
                if !cfg!(flash) {
                    item(tl!("mods-note-behavior"), Some(tl!("mods-note-behavior-sub")), Mods::NOTE_BEHAVIOR);
                }
            }
            (width, h + 0.2)
        });
    }

    fn save_edit(&mut self) {
        let Some(edit) = &self.info_edit else { unreachable!() };
        let info = edit.info.clone();
        // Offline moderation of locally-edited chart metadata. Cloud uploads are
        // checked server-side, but this text is written to the local info.yml.
        {
            let mut texts = vec![
                info.name.as_str(),
                info.level.as_str(),
                info.charter.as_str(),
                info.composer.as_str(),
                info.illustrator.as_str(),
                info.intro.as_str(),
            ];
            if let Some(tip) = &info.tip {
                texts.push(tip.as_str());
            }
            texts.extend(info.tags.iter().map(String::as_str));
            if let Err(err) = crate::censor::check_texts(texts) {
                show_message(err.to_string()).error();
                return;
            }
        }
        let path = self.local_path.clone().unwrap();
        let edit = edit.clone();
        let is_owner = self.is_owner();
        let def_illu = self.illu.texture.1.clone();
        self.save_task = Some(Task::new(async move {
            let dir = prpr::dir::Dir::new(format!("{}/{path}", dir::charts()?))?;
            let patches = edit.to_patches().await.with_context(|| tl!("edit-load-file-failed"))?;
            if !is_owner && patches.contains_key(&info.chart) {
                bail!(tl!("edit-downloaded"));
            }
            for (name, bytes) in patches.into_iter() {
                dir.create(name)?.write_all(&bytes)?;
            }
            let _ = std::fs::remove_file(thumbnail_path(&path)?);
            load_local_tuple(&path, def_illu, info).await
        }));
    }

    fn try_save_with_autocomplete(&mut self) {
        let intro = &self.info_edit.as_ref().unwrap().info.intro;
        let unresolved = find_unresolved_mentions(intro);
        if unresolved.is_empty() {
            self.save_edit();
        } else {
            let mentions_list = unresolved
                .iter()
                .map(|(start, end, _)| &intro[*start..*end])
                .collect::<Vec<_>>()
                .join(", ");
            let content = tl!("collab-autocomplete-content", "mentions" => mentions_list);
            Dialog::plain(tl!("collab-autocomplete-title"), content)
                .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                .listener(|_dialog, pos| {
                    if pos == 1 {
                        CONFIRM_AUTOCOMPLETE.store(true, Ordering::SeqCst);
                    } else if pos == 0 {
                        SKIP_AUTOCOMPLETE.store(true, Ordering::SeqCst);
                    }
                    false
                })
                .show();
        }
    }

    fn start_autocomplete(&mut self) {
        let intro = self.info_edit.as_ref().unwrap().info.intro.clone();
        self.autocomplete_task = Some(Task::new(async move {
            let unresolved = find_unresolved_mentions(&intro);
            // Resolve each mention (bail on first failure), then apply right-to-left
            // so earlier byte offsets stay valid.
            let mut resolved: Vec<(usize, usize, String)> = Vec::new();
            for (start, end, name) in unresolved {
                let name_owned = name.clone();
                let (users, _) = Client::query::<User>().search(name_owned).send().await?;
                let matched = users.into_iter().find(|u| u.name == name && !crate::blacklist::contains(u.id));
                let Some(user) = matched else {
                    bail!(tl!("collab-autocomplete-failed", "name" => name));
                };
                // Replacement: insert `#id` right after `@name`, keep the rest of
                // the original match (bracket/role if any).
                let suffix = &intro[start + 1 + name.len()..end];
                let new_text = format!("@{}#{}{}", name, user.id, suffix);
                resolved.push((start, end, new_text));
            }
            // Apply right-to-left so replacement lengths don't shift pending offsets.
            let mut result = intro.into_bytes();
            for (start, end, new_text) in resolved.into_iter().rev() {
                result.splice(start..end, new_text.into_bytes());
            }
            Ok(String::from_utf8(result).unwrap())
        }));
    }

    fn update_chart_info(&self) -> Result<()> {
        Self::global_update_chart_info(self.local_path.as_ref().unwrap(), self.info.clone())
    }

    fn global_update_chart_info(local_path: &str, info: BriefChartInfo) -> Result<()> {
        let _ = std::fs::remove_file(thumbnail_path(local_path)?);
        get_data_mut().charts[get_data().find_chart_by_path(local_path).unwrap()].info = info;
        NEED_UPDATE.store(true, Ordering::Relaxed);
        save_data()?;
        Ok(())
    }

    fn load_tuple(&mut self, (local_path, info, preview, illu): LocalTuple) -> Result<()> {
        self.local_path = Some(local_path);
        if let Some(preview) = &mut self.preview {
            preview.pause()?;
        }
        self.preview = Some(create_music(preview)?);
        self.info = info.into();
        self.illu = illu;
        self.update_chart_info()?;
        self.ppsr_analysis_task = None;
        self.ppsr_analysis_started = false;
        self.start_ppsr_analysis();

        Ok(())
    }

    fn to_bare_chart_ref(&self) -> ChartRef {
        ChartRef::new_bare(self.info.id, self.local_path.as_deref())
    }

    fn toggle_in(&mut self, uuid: Uuid) {
        let data = get_data();
        let col = data.collection_info(&uuid).as_ref().clone();
        let mut chart_ref = self.to_bare_chart_ref();
        if self.info.id.is_some() {
            let Some(entity) = self.entity.clone() else {
                show_message(tl!("still-loading")).error();
                return;
            };
            chart_ref.info = Some(Box::new(ChartRefChartInfo::from_chart(&entity)));
        }
        let add = col.charts.iter().all(|it| it != &chart_ref);
        match col.update(uuid, &[chart_ref], add) {
            CollectionUpdate::Unchanged => {}
            CollectionUpdate::Updated { sync_task, add } => {
                if let Some(task) = sync_task {
                    self.toggle_fav_task = Some(task);
                } else {
                    self.is_fav = None;
                    FAV_UPDATED.store(true, Ordering::SeqCst);
                    if add {
                        show_message(tl!("fav-added")).duration(1.5).ok();
                    }
                }
            }
        }
    }

    /// 构建收藏夹菜单的选项列表。
    /// 已或包含该谱面的条目会以“\u2713 前缀标记。
    fn get_fav_menu_options(&mut self) -> Vec<String> {
        let data = get_data();
        let mut options = Vec::new();
        self.fav_menu_options.clear();
        let chart_ref = self.to_bare_chart_ref();
        for uuid in data.collection_uuids() {
            let col = data.collection_info(uuid);
            if !col.is_owned() {
                continue;
            }
            self.fav_menu_options.push(*uuid);
            let contains = col.charts.iter().any(|it| it == &chart_ref);
            options.push(format!("{} {}", if contains { '\u{2713}' } else { ' ' }, col.name));
        }
        options
    }
}

impl SongScene {
    fn busy(&self) -> bool {
        self.scene_task.is_some()
            || self.save_task.is_some()
            || self.upload_task.is_some()
            || self.review_task.is_some()
            || self.edit_tags_task.is_some()
            || self.rate_task.is_some()
            || self.overwrite_task.is_some()
            || self.update_cksum_task.is_some()
            || self.toggle_fav_task.is_some()
            || self.export_task.is_some()
            || self.autocomplete_task.is_some()
    }
}

impl Scene for SongScene {
    fn plugin_overlay(&self, _tm: &TimeManager) -> Option<prpr::extensions::Overlay> {
        (self.tr_start.is_nan()
            && !self.side_enter_time.is_finite()
            && !self.sf.transiting()
            && !self.busy()
            && self.downloading.is_none()
            && !self.menu.showing()
            && !self.fav_menu.showing()
            && !self.rate_dialog.showing()
            && !self.tags.showing())
        .then_some(prpr::extensions::Overlay::Song)
    }

    fn on_result(&mut self, tm: &mut TimeManager, res: Box<dyn Any>) -> Result<()> {
        if let Some(&overrides) = res.downcast_ref::<prpr::practice::Overrides>() {
            if get_data().config.practice_overrides != overrides {
                get_data_mut().config.practice_overrides = overrides;
                save_data()?;
            }
            return Ok(());
        }
        let res = match res.downcast::<SimpleRecord>() {
            Err(res) => res,
            Ok(rec) => {
                self.fade_start = tm.now() as f32 + fade_in_time().unwrap_or_default();
                if get_data().me.is_some() && self.my_rate_score == Some(0) && thread_rng().gen_ratio(2, 5) {
                    self.rate_dialog.enter(tm.real_time() as _);
                }
                if let Some(record) = &mut self.record {
                    record.update(&rec);
                } else {
                    self.record = Some(*rec);
                }
                self.load_ldb();
                return Ok(());
            }
        };
        let res = match res.downcast::<anyhow::Error>() {
            Ok(error) => {
                show_error(error.context(tl!("load-chart-failed")));
                return Ok(());
            }
            Err(res) => res,
        };
        let _res = match res.downcast::<Option<f32>>() {
            Ok(offset) => {
                if let Some(offset) = *offset {
                    let dir = format!("{}/{}", dir::charts()?, self.local_path.as_ref().unwrap().replace(':', "_"));
                    let path = std::path::Path::new(&dir);
                    if !path.exists() {
                        std::fs::create_dir_all(path)?;
                    }
                    let dir = prpr::dir::Dir::new(dir)?;
                    match self.chart_type {
                        ChartType::Integrated => {
                            dir.create("offset")?.write_all(&offset.to_be_bytes())?;
                            if let Ok(Some(info)) = ASSET_CHART_INFO.lock().as_deref_mut() {
                                info.offset = offset;
                            }
                        }
                        _ => {
                            let mut info: ChartInfo = serde_yaml::from_reader(&dir.open("info.yml")?)?;
                            info.offset = offset;
                            dir.create("info.yml")?.write_all(serde_yaml::to_string(&info)?.as_bytes())?;
                            let path = thumbnail_path(self.local_path.as_ref().unwrap())?;
                            if path.exists() {
                                std::fs::remove_file(path)?;
                            }
                        }
                    }
                    show_message(tl!("edit-saved")).ok();
                }
                return Ok(());
            }
            Err(res) => res,
        };
        Ok(())
    }

    fn pause(&mut self, _tm: &mut TimeManager) -> Result<()> {
        if let Some(preview) = &mut self.preview {
            preview.pause()?;
        }
        Ok(())
    }

    fn resume(&mut self, _tm: &mut TimeManager) -> Result<()> {
        if let Some(preview) = &mut self.preview {
            preview.play()?;
        }
        Ok(())
    }

    fn enter(&mut self, tm: &mut TimeManager, _target: Option<RenderTarget>) -> Result<()> {
        if self.first_in {
            self.first_in = false;
            tm.seek_to(-fade_in_time().unwrap_or_default() as _);
            self.load_ldb();
        } else if self
            .local_path
            .as_ref()
            .is_some_and(|path| !path.starts_with(':') && get_data().find_chart_by_path(path).is_none())
        {
            // A nested song scene may have deleted this chart while we were covered.
            self.local_path = None;
            if let Some(preview) = &mut self.preview {
                preview.pause()?;
            }
            self.preview = None;
            self.illu.task = None;
            self.preview_task = self.info.id.map(|id| Task::new(preview::load_remote(id)));
            self.record = None;
            self.fetch_best_task = if get_data().me.is_some() {
                self.info.id.map(|id| Task::new(Client::best_record(id)))
            } else {
                None
            };
            self.mods = Mods::default();
            self.mod_btns.clear();
            self.info_edit = None;
            if matches!(self.side_content, SideContent::Edit | SideContent::Mods) {
                self.side_enter_time = f32::INFINITY;
            }
            self.should_update.store(false, Ordering::Relaxed);
            if let Some(entity) = &self.entity {
                self.info = entity.to_info();
            } else if self.load_task.is_none() && !get_data().config.offline_mode {
                // The entity was never loaded (the first fetch failed, or the
                // scene was opened in offline mode). Fetch it again so the
                // chart can be re-downloaded instead of leaving the play
                // button stuck on "still-loading" forever.
                self.load_task = self.info.id.map(|id| Task::new(async move { Ptr::new(id).fetch_opt().await }));
            }
        }
        self.start_ppsr_analysis();
        if let Some(music) = &mut self.preview {
            music.seek_to(0.)?;
            music.play()?;
        }
        self.update_menu();
        Ok(())
    }

    fn touch(&mut self, tm: &mut TimeManager, touch: &Touch) -> Result<bool> {
        let t = tm.now() as f32;
        if self.busy() {
            return Ok(true);
        }
        if let Some(dl) = &mut self.downloading {
            if dl.touch(touch, t) {
                let atomicity = dl.atomicity.clone();
                let _guard = atomicity.lock().unwrap();
                self.downloading = None;
                return Ok(true);
            }
            return Ok(false);
        }
        let rt = tm.real_time() as f32;
        if self.tags.touch(touch, rt) {
            return Ok(true);
        }
        if self.rate_dialog.touch(touch, rt) {
            return Ok(true);
        }
        if self.menu.showing() {
            self.menu.touch(touch, t);
            return Ok(true);
        }
        if self.fav_menu.showing() {
            self.fav_menu.touch(touch, t);
            return Ok(true);
        }
        if self.ppsr_panel.touch(touch) {
            return Ok(true);
        }
        if self.ppsr_toggle.touch(touch, t) {
            self.ppsr_collapsed = !self.ppsr_collapsed;
            button_hit();
            return Ok(true);
        }
        if self.side_enter_time.is_finite() {
            if self.side_enter_time > 0. && tm.real_time() as f32 > self.side_enter_time + edit_transit().unwrap_or_default() {
                if touch.position.x < 1. - self.side_content.width() && touch.phase == TouchPhase::Started && self.save_task.is_none() {
                    if matches!(self.side_content, SideContent::Mods) {
                        if let Some(index) = get_data().find_chart_by_path(self.local_path.as_deref().unwrap()) {
                            let chart = &mut get_data_mut().charts[index];
                            if chart.mods != self.mods {
                                chart.mods = self.mods;
                                save_data()?;
                            }
                        }
                    }
                    if matches!(self.side_content, SideContent::Edit) && self.info_edit.as_ref().is_some_and(|it| it.updated) {
                        confirm_dialog(tl!("warn"), tl!("cancel-not-saved"), self.confirm_cancel_edit.clone());
                    } else {
                        self.hide_side(rt);
                    }
                    return Ok(true);
                }
                match self.side_content {
                    SideContent::Edit => {
                        if self.edit_scroll.touch(touch, t) {
                            return Ok(true);
                        }
                    }
                    SideContent::Leaderboard => {
                        if let Some(action) = self.ldb_controls.touch(touch, rt) {
                            match action {
                                leaderboard_view::Action::Source(index) => {
                                    let source = match index {
                                        0 => BoardSource::Pro,
                                        1 => BoardSource::Mixed,
                                        _ => BoardSource::Local,
                                    };
                                    if self.ldb_source != source {
                                        self.ldb_source = source;
                                        self.ldb_scroll.y_scroller.reset();
                                        self.rebuild_online_ldb();
                                        self.ldb_fader.sub(rt);
                                    }
                                }
                                leaderboard_view::Action::Metric(mode) => {
                                    if self.ldb_source != BoardSource::Local && self.ldb_mode != mode {
                                        self.ldb_mode = mode;
                                        self.ldb_scroll.y_scroller.reset();
                                        self.load_ldb();
                                    }
                                }
                                leaderboard_view::Action::Refresh => {
                                    if self.ldb_source == BoardSource::Local {
                                        self.ldb_local_revision = u64::MAX;
                                    } else {
                                        if let Some(id) = self.info.id {
                                            leaderboard::invalidate(id);
                                        }
                                        self.load_ldb();
                                    }
                                    self.ldb_scroll.y_scroller.reset();
                                }
                            }
                            return Ok(true);
                        }
                        if self.ldb_source == BoardSource::Local {
                            if self.replay_manage_btn.touch(touch, t) {
                                let key = crate::replay::key_for(self.info.id, self.local_path.as_deref());
                                self.sf.goto(t, crate::page::replays::ReplayManager::new(Some(key), true));
                                return Ok(true);
                            }
                            if self.replay_rules_btn.touch(touch, t) {
                                self.replay_rule = match &self.replay_rule {
                                    None => self.replay_rules.first().map(|(key, _)| key.clone()),
                                    Some(key) => self
                                        .replay_rules
                                        .iter()
                                        .position(|(k, _)| k == key)
                                        .and_then(|i| self.replay_rules.get(i + 1))
                                        .map(|(key, _)| key.clone()),
                                };
                                self.ldb_local_revision = u64::MAX;
                                return Ok(true);
                            }
                            if self.replay_filter_btn.touch(touch, t) {
                                self.replay_filter = (self.replay_filter + 1) % 3;
                                self.ldb_local_revision = u64::MAX;
                                return Ok(true);
                            }
                        }
                        if self.ldb_scroll.touch(touch, t) {
                            for item in &mut self.ldb {
                                item.btn.cancel();
                            }
                            for (_, btn) in &mut self.ldb_local {
                                btn.cancel();
                            }
                            return Ok(true);
                        }
                        // A partially clipped row must not receive taps on the fixed header.
                        if !self.ldb_scroll.contains(touch) {
                            for item in &mut self.ldb {
                                item.btn.cancel();
                            }
                            for (_, btn) in &mut self.ldb_local {
                                btn.cancel();
                            }
                            return Ok(true);
                        }
                        if self.ldb_source == BoardSource::Local {
                            for (rec, btn) in &mut self.ldb_local {
                                if btn.touch(touch) {
                                    button_hit();
                                    self.sf.goto(t, RecordDetailScene::new(rec.clone(), self.rank_icons.clone()));
                                    return Ok(true);
                                }
                            }
                        } else {
                            for item in &mut self.ldb {
                                if item.btn.touch(touch) {
                                    button_hit();
                                    self.sf
                                        .goto(t, ProfileScene::new(item.inner.player.id, self.icons.clone(), self.rank_icons.clone()));
                                    return Ok(true);
                                }
                            }
                        }
                    }
                    SideContent::Info => {
                        if self.info_scroll.touch(touch, t) {
                            return Ok(true);
                        }
                        if self.uploader_btn.touch(touch) {
                            button_hit();
                            self.sf
                                .goto(t, ProfileScene::new(self.info.uploader.as_ref().unwrap().id, self.icons.clone(), self.rank_icons.clone()));
                            return Ok(true);
                        }
                        for (id, (_, btn)) in &mut self.collaborators {
                            if btn.touch(touch) {
                                button_hit();
                                self.sf.goto(t, ProfileScene::new(*id, self.icons.clone(), self.rank_icons.clone()));
                                return Ok(true);
                            }
                        }
                        if self.open_web_btn.touch(touch, rt) {
                            open_url(&format!("{}/chart/{}", crate::client::web_url(), self.info.id.unwrap()))?;
                            return Ok(true);
                        }
                    }
                    SideContent::Mods => {
                        if self.mod_scroll.touch(touch, t) {
                            return Ok(true);
                        }
                        let rt = tm.real_time() as _;
                        for (btn, clicked) in &mut self.mod_btns {
                            if btn.touch(touch, rt) {
                                *clicked = true;
                                return Ok(true);
                            }
                        }
                    }
                }
            }
            return Ok(false);
        }
        if self.back_btn.touch(touch) {
            button_hit();
            self.next_scene = Some(NextScene::PopWithResult(Box::new(false)));
            return Ok(true);
        }
        if let Some(pack) = &mut self.pack_view {
            if pack.view.touch(touch, t, tm.real_time() as _)? {
                return Ok(true);
            }
        }
        if self.scene_task.is_none() && self.next_scene.is_none() && self.play_btn.touch(touch, t) {
            if self.selection_only_detail {
                show_message("Go back to the song list and choose a chart").warn();
                return Ok(true);
            }
            if self.local_path.is_some() {
                self.launch(GameMode::Normal, false)?;
            } else {
                self.start_download()?;
            }
            return Ok(true);
        }
        if !self.menu_options.is_empty() && self.menu_btn.touch(touch) {
            button_hit();
            self.need_show_menu = true;
            return Ok(true);
        }
        if self.fav_btn.touch(touch) {
            self.fav_long_touch.reset();
            button_hit();
            let data = get_data();
            if let Some(uuid) = data.collection_uuids().iter().find(|uuid| data.collection_info(uuid).is_default) {
                self.toggle_in(*uuid);
            }
            return Ok(true);
        }
        if self.fav_btn.long_touch(touch, t, &mut self.fav_long_touch) {
            button_hit();
            let options = self.get_fav_menu_options();
            self.fav_menu.set_options(options);
            self.need_show_fav_menu = true;
            return Ok(true);
        }
        if let Some(path) = &self.local_path {
            if self.edit_btn.touch(touch) {
                button_hit();
                let mut info: ChartInfo = serde_yaml::from_str(&std::fs::read_to_string(format!("{}/{path}/info.yml", dir::charts()?))?)?;
                info.id = self.info.id;
                UPLOAD_NOT_SAVED.store(false, Ordering::SeqCst);
                self.info_edit = Some(ChartInfoEdit::new(info));
                self.side_content = SideContent::Edit;
                self.side_enter_time = tm.real_time() as _;
                return Ok(true);
            }
            if self.mod_btn.touch(touch) {
                button_hit();
                self.side_content = SideContent::Mods;
                self.side_enter_time = tm.real_time() as _;
                return Ok(true);
            }
        }
        if self.ldb_btn.touch(touch) {
            button_hit();
            self.side_content = SideContent::Leaderboard;
            self.side_enter_time = tm.real_time() as _;
        }
        if self.info_btn.touch(touch) {
            button_hit();
            if let Some(uploader) = &self.info.uploader {
                UserManager::request(uploader.id);
            }
            self.collaborators = parse_collaborators(&self.info.intro);
            for id in self.collaborators.keys() {
                UserManager::request(*id);
            }
            self.side_content = SideContent::Info;
            self.side_enter_time = tm.real_time() as _;
            return Ok(true);
        }

        Ok(false)
    }

    fn update(&mut self, tm: &mut TimeManager) -> Result<()> {
        self.update_pack(tm)?;
        let t = tm.now() as f32;
        self.menu.update(t);
        self.fav_menu.update(t);
        let ppsr_result = self.ppsr_analysis_task.as_mut().and_then(|task| poll_future(task.as_mut()));
        if let Some(result) = ppsr_result {
            self.ppsr_analysis_task = None;
            match result {
                Ok(output) => {
                    crate::plugins::publish_selected(output);
                }
                Err(err) => {
                    warn!(?err, "failed to analyze selected chart with plugins");
                    show_error(err.context("Chart plugin analysis failed"));
                }
            }
        }
        if self.fav_btn.update_long_touch(t, &mut self.fav_long_touch) {
            button_hit();
            let options = self.get_fav_menu_options();
            self.fav_menu.set_options(options);
            self.need_show_fav_menu = true;
        }
        self.illu.settle(t);
        let rt = tm.real_time() as f32;
        self.tags.update(rt);
        self.rate_dialog.update(rt);
        if self.tags.confirmed.take() == Some(true) {
            let mut tags = self.tags.tags.tags().to_vec();
            tags.push(self.tags.division.to_owned());
            if self.side_enter_time.is_finite() && matches!(self.side_content, SideContent::Edit) {
                let edit = self.info_edit.as_mut().unwrap();
                edit.info.tags = tags;
                edit.updated = true;
            } else {
                let id = self.info.id.unwrap();
                self.entity.as_mut().unwrap().tags = tags.clone();
                self.edit_tags_task = Some(Task::new(async move {
                    recv_raw(Client::post(
                        format!("/chart/{id}/edit-tags"),
                        &json!({
                            "tags": tags,
                        }),
                    ))
                    .await?;
                    Ok(())
                }));
            }
        }
        if self.rate_dialog.confirmed.take() == Some(true) && self.rate_task.is_none() {
            if let Some(id) = self.info.id {
                let score = self.rate_dialog.rate.score;
                self.rate_task = Some(Task::new(crate::client::pro_rate_chart(id, score)));
            }
        }
        if self.side_enter_time < 0. && -tm.real_time() as f32 + edit_transit().unwrap_or_default() < self.side_enter_time {
            self.side_enter_time = f32::INFINITY;
        }
        if CONFIRM_AUTOCOMPLETE.fetch_and(false, Ordering::SeqCst) {
            self.start_autocomplete();
        }
        if SKIP_AUTOCOMPLETE.fetch_and(false, Ordering::SeqCst) {
            self.save_edit();
        }
        if let Some(task) = &mut self.autocomplete_task {
            if let Some(res) = task.take() {
                self.autocomplete_task = None;
                match res {
                    Err(err) => {
                        show_error(err);
                    }
                    Ok(new_intro) => {
                        if let Some(edit) = self.info_edit.as_mut() {
                            edit.info.intro = new_intro;
                            edit.updated = true;
                        }
                        show_message(tl!("collab-autocomplete-done")).duration(1.).ok();
                        self.save_edit();
                    }
                }
            }
        }
        if let Some(task) = &mut self.load_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("load-charts-failed")));
                    }
                    Ok(chart) => {
                        if let Some(chart) = chart {
                            self.entity = Some(chart.as_ref().clone());
                            let (metadata_updated, chart_updated) = chart_updates(&self.info, &chart);
                            if (metadata_updated || chart_updated) && self.local_path.is_some() {
                                confirm_dialog(
                                    tl!("need-update"),
                                    if chart_updated {
                                        tl!("need-update-content")
                                    } else {
                                        tl!("need-update-info-only-content")
                                    },
                                    Arc::clone(&self.should_update),
                                );
                            }
                        } else if let Some(local) = &self.local_path {
                            let conf = format!("{}/{}/info.yml", dir::charts()?, local);
                            let mut info: ChartInfo = serde_yaml::from_reader(File::open(&conf)?)?;
                            info.id = None;
                            info.uploader = None;
                            info.created = None;
                            info.updated = None;
                            info.chart_updated = None;
                            serde_yaml::to_writer(File::create(conf)?, &info)?;
                            self.info = info.into();
                            self.update_chart_info()?;
                        }
                        self.update_menu();
                    }
                }
                self.load_task = None;
            }
        }
        if let Some(task) = &mut self.preview_task {
            if let Some(result) = task.take() {
                match result {
                    Err(err) => {
                        show_error(err.context(tl!("load-preview-failed")));
                    }
                    Ok(clip) => {
                        self.preview = Some(create_music(clip)?);
                    }
                }
                self.preview_task = None;
            }
        }
        if let Some(dl) = &mut self.downloading {
            if let Some(tuple) = dl.check()? {
                self.local_path = dl.local_path.take();
                self.downloading = None;
                if let Some(tuple) = tuple {
                    self.load_tuple(tuple)?;
                }
                self.update_menu();
            }
        }
        if let Some(task) = &mut self.scene_task {
            if let Some(res) = poll_future(task.as_mut()) {
                match res {
                    Err(err) => {
                        error!(?err, "failed to play");
                        *self.background.lock().unwrap() = None;
                        self.tr_start = f32::NAN;
                        let error = format!("{err:?}");
                        Dialog::plain(tl!("failed-to-play"), error)
                            .buttons(vec![tl!("play-cancel").into_owned(), tl!("play-switch-to-offline").into_owned()])
                            .listener(move |_dialog, pos| {
                                if pos == 1 {
                                    get_data_mut().config.offline_mode = true;
                                    let _ = save_data();
                                    show_message(tl!("switched-to-offline")).ok();
                                }
                                false
                            })
                            .show();
                    }
                    Ok(scene) => self.next_scene = Some(scene),
                }
                self.scene_task = None;
            }
        }
        if let Some(task) = &mut self.fetch_best_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!(?err, "failed to fetch best record");
                    }
                    Ok(rec) => {
                        self.update_record(rec)?;
                    }
                }
                self.fetch_best_task = None;
            }
        }
        if self.menu.changed() {
            let option = self.menu_options[self.menu.selected()];
            match option {
                "delete" => {
                    confirm_delete(self.should_delete.clone());
                }
                "rate" => {
                    self.rate_dialog.rate.score = self.my_rate_score.unwrap_or(0);
                    self.rate_dialog.enter(tm.real_time() as _);
                }
                "exercise" => {
                    self.launch(GameMode::Exercise, false)?;
                }
                "offset" => {
                    self.launch(GameMode::TweakOffset, false)?;
                }
                "pass-rate-edit" => {
                    self.launch(GameMode::PassRate, false)?;
                }
                "pass-rate-export" => {
                    let path = crate::pass_rate::path(self.local_path.as_deref().unwrap())?;
                    if path.is_file() {
                        if request_export(format!("{}.passrate", sanitize(&self.info.name))) {
                            self.export_pass_rate = Some(path);
                        }
                    } else {
                        show_message(tl!("pass-rate-no-layout")).warn();
                    }
                }
                "unlock" => {
                    self.launch(GameMode::Normal, true)?;
                }
                "review-approve" => {
                    confirm_dialog(tl!("warn"), tl!("review-approve-confirm"), Arc::clone(&self.should_review_approve));
                }
                "review-deny" => {
                    request_input("deny-reason", InputBox::new().mode(InputMode::Multiline));
                }
                "review-del" => {
                    confirm_delete(self.chart_should_delete.clone());
                }
                "review-edit-tags" => {
                    let Some(entity) = self.entity.as_ref() else {
                        show_message(tl!("review-not-loaded")).warn();
                        return Ok(());
                    };
                    self.tags.set(entity.tags.clone());
                    self.tags.enter(tm.real_time() as _);
                }
                "stabilize" => {
                    confirm_dialog(tl!("stabilize"), tl!("stabilize-warn"), Arc::clone(&self.should_stabilize));
                }
                "stabilize-approve" => {
                    confirm_dialog(tl!("warn"), tl!("stabilize-approve-confirm"), Arc::clone(&self.should_stabilize_approve));
                }
                "stabilize-approve-ranked" => {
                    confirm_dialog(tl!("warn"), tl!("stabilize-approve-confirm"), Arc::clone(&self.should_stabilize_approve_ranked));
                }
                "stabilize-comment" => {
                    request_input("stabilize-comment", InputBox::new().mode(InputMode::Multiline));
                }
                "stabilize-deny" => {
                    request_input("stabilize-deny-reason", InputBox::new().mode(InputMode::Multiline));
                }
                "export" => {
                    self.export_pass_rate = None;
                    request_export(format!("{}.zip", sanitize(&self.info.name)));
                }
                _ => {}
            }
        }
        if let Some(config) = take_export() {
            let pass_rate = self.export_pass_rate.take();
            fn export_inner(path: String, output: File) -> Result<()> {
                let charts = dir::charts()?;
                compress_folder(Path::new(&format!("{charts}/{path}")), &mut BufWriter::new(output))?;
                Ok(())
            }

            match config {
                Err(err) => show_error(err.into()),
                Ok(config) => {
                    let path = self.local_path.clone().unwrap();
                    let (tx, rx) = mpsc::sync_channel(1);
                    std::thread::spawn(move || {
                        let mut output = config.file;
                        let result = match pass_rate {
                            Some(path) => File::open(path)
                                .and_then(|mut source| std::io::copy(&mut source, &mut output))
                                .map(|_| ())
                                .map_err(Into::into),
                            None => export_inner(path, output),
                        };
                        if result.is_err() {
                            if let Err(err) = (config.deleter)() {
                                warn!("failed to delete export file: {:?}", err);
                            }
                        }
                        let _ = tx.send(result);
                    });
                    self.export_task = Some(rx);
                }
            }
        }
        if let Some(rx) = &mut self.export_task {
            match rx.try_recv() {
                Ok(Err(err)) => {
                    show_error(err);
                    self.export_task = None;
                }
                Ok(Ok(())) => {
                    resolve_export();
                    self.export_task = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    show_error(Error::msg("Export thread panicked"));
                    self.export_task = None;
                }
            }
        }
        if self.should_delete.fetch_and(false, Ordering::Relaxed) {
            if !self.delete_pack_chart(tm)? {
                // SongScene owns `local_path`, so it deletes the chart itself:
                // every entry point that can pop this scene (library, profile
                // history, messages, deeplinks) then gets a real deletion instead
                // of silently dropping the `true` result.
                if let Some(path) = &self.local_path {
                    delete_local_chart(path)?;
                }
                self.next_scene = Some(NextScene::PopWithResult(Box::new(true)));
            }
        }
        if self.fav_menu.changed() {
            let selected = self.fav_menu.selected();
            self.fav_menu.set_selected(usize::MAX);
            self.toggle_in(self.fav_menu_options[selected]);
            let _ = save_data();
            let options = self.get_fav_menu_options();
            self.fav_menu.set_options(options);
        }
        if self.chart_should_delete.fetch_and(false, Ordering::Relaxed) {
            let id = self.info.id.unwrap();
            self.review_task = Some(Task::new(async move {
                recv_raw(Client::delete(format!("/chart/{id}"))).await?;
                Ok(tl!("review-deleted").into_owned())
            }));
        }
        if self.should_review_approve.fetch_and(false, Ordering::Relaxed) {
            let id = self.info.id.unwrap();
            self.review_task = Some(Task::new(async move {
                #[derive(Deserialize)]
                struct Resp {
                    passed: bool,
                }
                let resp: Resp = recv_raw(Client::post(
                    format!("/chart/{id}/review"),
                    &json!({
                        "approve": true
                    }),
                ))
                .await?
                .json()
                .await?;
                Ok((if resp.passed { tl!("review-passed") } else { tl!("review-approved") }).into_owned())
            }));
        }
        if self.should_stabilize_approve.fetch_and(false, Ordering::Relaxed) {
            let id = self.info.id.unwrap();
            self.review_task = Some(Task::new(async move {
                let resp: StableR = recv_raw(Client::post(
                    format!("/chart/{id}/stabilize"),
                    &json!({
                        "kind": 0,
                    }),
                ))
                .await?
                .json()
                .await?;
                Ok((if resp.status == 0 {
                    tl!("stabilize-approved")
                } else {
                    tl!("stabilize-approved-passed")
                })
                .into())
            }));
        }
        if self.should_stabilize_approve_ranked.fetch_and(false, Ordering::Relaxed) {
            let id = self.info.id.unwrap();
            self.review_task = Some(Task::new(async move {
                let resp: StableR = recv_raw(Client::post(
                    format!("/chart/{id}/stabilize"),
                    &json!({
                        "kind": 1,
                    }),
                ))
                .await?
                .json()
                .await?;
                Ok((if resp.status == 0 {
                    tl!("stabilize-approved")
                } else {
                    tl!("stabilize-approved-passed")
                })
                .into())
            }));
        }
        if self.should_stabilize.fetch_and(false, Ordering::Relaxed) {
            let id = self.info.id.unwrap();
            self.stabilize_task = Some(Task::new(async move {
                recv_raw(Client::post(format!("/chart/{id}/req-stabilize"), &())).await?;
                Ok(())
            }));
        }
        if let Some(task) = &mut self.save_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("edit-save-failed")));
                    }
                    Ok(tuple) => {
                        self.info_edit.as_mut().unwrap().updated = false;
                        self.load_tuple(tuple)?;
                        show_message(tl!("edit-saved")).duration(1.).ok();
                    }
                }
                self.save_task = None;
            }
        }
        if let Some(task) = &mut self.upload_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("upload-failed")));
                    }
                    Ok(info) => {
                        show_message(tl!("upload-success")).ok();
                        self.info = info;
                        self.update_chart_info()?;
                        self.side_enter_time = -tm.real_time() as _;
                    }
                }
                self.upload_task = None;
            }
        }
        match self.side_content {
            SideContent::Edit => {
                self.edit_scroll.update(t);
            }
            SideContent::Leaderboard => {
                if self.ldb_source != BoardSource::Local {
                    // 黑名单若在别处（比如玩家主页）被改动过，就把榜单重新拉一遍，
                    // 否则会一直显示已经加载好的旧列表。
                    if crate::blacklist::version() != self.ldb_bl_ver {
                        self.ldb_bl_ver = crate::blacklist::version();
                        self.rebuild_online_ldb();
                    }
                    if self.ldb_scroll.y_scroller.pulled {
                        self.ldb_scroll.y_scroller.reset();
                        if let Some(id) = self.info.id {
                            leaderboard::invalidate(id);
                        }
                        self.load_ldb();
                    }
                }
                // 本地记录榜单在渲染时重建（见 side_ldb），避免每帧换新按钮导致命中区丢失。
                self.ldb_scroll.update(t);
            }
            SideContent::Info => {
                self.info_scroll.update(t);
            }
            SideContent::Mods => {
                self.mod_scroll.update(t);
            }
        }
        if CONFIRM_UPLOAD.fetch_and(false, Ordering::Relaxed) {
            let local_path = self.local_path.clone().unwrap();
            let id = self.info.id;
            self.update_cksum_task = Some(Task::new(async move {
                if let Some(id) = id {
                    use hex::ToHex;
                    let mut fs = fs_from_path(&local_path)?;
                    let info = prpr::fs::load_info(fs.as_mut()).await?;
                    let chart = fs.load_file(&info.chart).await?;
                    let cksum: String = Sha256::digest(&chart).encode_hex();
                    #[derive(Deserialize)]
                    struct VerifyR {
                        ok: bool,
                    }
                    let resp: VerifyR = recv_raw(Client::get(format!("/chart/{id}/verify-cksum?checksum={cksum}")))
                        .await?
                        .json()
                        .await?;
                    Ok(resp.ok)
                } else {
                    Ok(true)
                }
            }));
        }
        if let Some(task) = &mut self.update_cksum_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("upload-failed")));
                    }
                    Ok(ok) => {
                        if ok {
                            CONFIRM_CKSUM.store(true, Ordering::Relaxed);
                        } else {
                            Dialog::simple(tl!("upload-confirm-clear-ldb"))
                                .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                                .listener(move |_dialog, pos| {
                                    if pos == 1 {
                                        CONFIRM_CKSUM.store(true, Ordering::Relaxed);
                                    }
                                    false
                                })
                                .show();
                        }
                    }
                }
                self.update_cksum_task = None;
            }
        }
        if CONFIRM_CKSUM.fetch_and(false, Ordering::Relaxed) {
            let path = self.local_path.clone().unwrap();
            let info = self.info.clone();
            self.upload_task = Some(Task::new(async move {
                let root = format!("{}/{path}", dir::charts()?);
                let root = Path::new(&root);
                let mut chart_bytes = Vec::new();
                compress_folder(root, &mut Cursor::new(&mut chart_bytes))?;
                let file = Client::upload_file("chart.zip", chart_bytes)
                    .await
                    .with_context(|| tl!("upload-chart-failed"))?;
                if let Some(id) = info.id {
                    #[derive(Deserialize)]
                    #[serde(rename_all = "camelCase")]
                    struct Resp {
                        updated: DateTime<Utc>,
                        chart_updated: DateTime<Utc>,
                    }
                    let resp: Resp = recv_raw(Client::request(Method::PATCH, format!("/chart/{id}")).json(&json!({
                        "file": file,
                        "created": info.created.unwrap(),
                    })))
                    .await?
                    .json()
                    .await?;
                    let conf = root.join("info.yml");
                    let mut info: ChartInfo = serde_yaml::from_reader(File::open(&conf)?)?;
                    info.updated = Some(resp.updated);
                    info.chart_updated = Some(resp.chart_updated);
                    serde_yaml::to_writer(File::create(conf)?, &info)?;
                    Ok(info.into())
                } else {
                    #[derive(Deserialize)]
                    struct Resp {
                        id: i32,
                        created: DateTime<Utc>,
                    }
                    let resp: Resp = recv_raw(Client::post(
                        "/chart/upload",
                        &json!({
                            "file": file,
                        }),
                    ))
                    .await?
                    .json()
                    .await?;
                    let conf = root.join("info.yml");
                    let mut info: ChartInfo = serde_yaml::from_reader(File::open(&conf)?)?;
                    info.id = Some(resp.id);
                    info.created = Some(resp.created);
                    info.updated = Some(resp.created);
                    info.chart_updated = Some(resp.created);
                    info.uploader = Some(get_data().me.as_ref().unwrap().id);
                    serde_yaml::to_writer(File::create(conf)?, &info)?;
                    Ok(info.into())
                }
            }));
        }
        if self.ldb_account != get_data().me.as_ref().map(|it| it.id) {
            self.load_ldb();
        }
        let mut board_changed = false;
        if let Some(res) = self.ldb_official_task.as_mut().and_then(|task| task.take()) {
            self.ldb_official_task = None;
            match res {
                Ok(records) => {
                    self.ldb_official = Some(records);
                }
                Err(err) => {
                    warn!(?err, "official leaderboard unavailable");
                    self.ldb_official_failed = true;
                }
            }
            board_changed = true;
        }
        if let Some(res) = self.ldb_pro_task.as_mut().and_then(|task| task.take()) {
            self.ldb_pro_task = None;
            match res {
                Ok(records) => self.ldb_pro = Some(records),
                Err(err) => {
                    warn!(?err, "Pro leaderboard unavailable");
                    self.ldb_pro_failed = true;
                }
            }
            board_changed = true;
        }
        if let Some(res) = self.ldb_official_rank_task.as_mut().and_then(|task| task.take()) {
            self.ldb_official_rank_task = None;
            self.ldb_official_rank = match res {
                Ok(rank) => rank,
                Err(err) => {
                    warn!(?err, "official player rank unavailable");
                    RankState::Unavailable
                }
            };
        }
        if let Some(res) = self.ldb_rank_task.as_mut().and_then(|task| task.take()) {
            self.ldb_rank_task = None;
            self.ldb_pro_rank = match res {
                Ok(Some(rank)) => RankState::Ranked(rank),
                Ok(None) => RankState::NoRecord,
                Err(err) => {
                    warn!(?err, "Pro player rank unavailable");
                    RankState::Unavailable
                }
            };
        }
        if board_changed {
            self.rebuild_online_ldb();
            self.ldb_fader.sub(tm.real_time() as _);
        }
        if let Some((id, text)) = take_input() {
            match id.as_str() {
                "deny-reason" => {
                    let id = self.info.id.unwrap();
                    self.review_task = Some(Task::new(async move {
                        recv_raw(Client::post(
                            format!("/chart/{id}/review"),
                            &json!({
                                "approve": false,
                                "reason": text,
                            }),
                        ))
                        .await?;
                        Ok(tl!("review-denied").into_owned())
                    }));
                }
                "stabilize-comment" => {
                    let id = self.info.id.unwrap();
                    self.review_task = Some(Task::new(async move {
                        recv_raw(Client::post(
                            format!("/chart/{id}/stabilize-comment"),
                            &json!({
                                "comment": text,
                            }),
                        ))
                        .await?;
                        Ok(tl!("stabilize-commented").into())
                    }));
                }
                "stabilize-deny-reason" => {
                    let id = self.info.id.unwrap();
                    self.review_task = Some(Task::new(async move {
                        let resp: StableR = recv_raw(Client::post(
                            format!("/chart/{id}/stabilize"),
                            &json!({
                                "kind": -1,
                                "reason": text,
                            }),
                        ))
                        .await?
                        .json()
                        .await?;
                        Ok((if resp.status == 0 {
                            tl!("stabilize-denied")
                        } else {
                            tl!("stabilize-denied-passed")
                        })
                        .into())
                    }));
                }
                _ => return_input(id, text),
            }
        }
        if let Some((id, file)) = take_file() {
            if id == "overwrite" {
                self.overwrite_from = Some(file);
                CONFIRM_OVERWRITE.store(false, Ordering::SeqCst);
                Dialog::simple(tl!("edit-overwrite-confirm"))
                    .buttons(vec![ttl!("cancel").into_owned(), ttl!("confirm").into_owned()])
                    .listener(move |_dialog, pos| {
                        if pos == 1 {
                            CONFIRM_OVERWRITE.store(true, Ordering::SeqCst);
                        }
                        false
                    })
                    .show();
            } else {
                return_file(id, file);
            }
        }
        if CONFIRM_OVERWRITE.fetch_and(false, Ordering::Relaxed) {
            let path = self.overwrite_from.take().unwrap();
            let local_path = self.local_path.clone().unwrap();
            let def_illu = self.illu.texture.1.clone();
            let chart_id = self.info.id.unwrap();
            let owner = self.info.uploader.as_ref().unwrap().id;
            self.overwrite_task = Some(Task::new(async move {
                let (dir, id) = gen_custom_dir()?;
                let to_path = format!("{}/{}/", dir::charts()?, local_path);
                let file = File::open(path).context("cannot open file")?;
                if let Err(err) = import_chart_to(&dir, format!("custom/{id}"), file).await {
                    std::fs::remove_dir_all(dir)?;
                    return Err(err);
                }
                let mut fs = prpr::fs::fs_from_file(&dir)?;
                let mut info = prpr::fs::load_info(fs.as_mut()).await?;
                drop(fs);
                info.id = Some(chart_id);
                info.uploader = Some(owner);
                serde_yaml::to_writer(File::create(dir.join("info.yml"))?, &info)?;

                std::fs::remove_dir_all(&to_path)?;
                std::fs::rename(&dir, &to_path)?;

                load_local_tuple(&local_path, def_illu, info).await
            }));
        }
        if let Some(task) = &mut self.overwrite_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("edit-overwrite-failed")));
                    }
                    Ok(tuple) => {
                        self.load_tuple(tuple)?;
                        show_message(tl!("edit-overwrite-success")).ok();
                    }
                }
                self.overwrite_task = None;
            }
        }
        if let Some(task) = &mut self.review_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("review-action-failed")));
                    }
                    Ok(msg) => {
                        show_message(msg).ok();
                    }
                }
                self.review_task = None;
            }
        }
        if let Some(task) = &mut self.stabilize_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("stabilize-failed")));
                    }
                    Ok(_) => {
                        show_message(tl!("stabilize-requested")).ok();
                    }
                }
                self.review_task = None;
            }
        }
        if let Some(task) = &mut self.edit_tags_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err.context(tl!("review-edit-tags-failed")));
                    }
                    Ok(_) => {
                        show_message(tl!("review-edit-tags-done")).ok();
                    }
                }
                self.edit_tags_task = None;
            }
        }
        if let Some(task) = &mut self.rate_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        if err.downcast_ref::<crate::client::ErrorCode>() == Some(&crate::client::ErrorCode::PRO_SCORE_REQUIRED) {
                            show_message(tl!("rate-pro-score-required")).warn();
                        } else {
                            show_error(err.context(tl!("rate-failed")));
                        }
                    }
                    Ok(rating) => {
                        self.my_rating_task = None;
                        self.my_rate_score = Some(rating.score);
                        self.rate_dialog.rate.score = rating.score;
                        self.pro_rating_average = rating.average.map(|average| (average, rating.count));
                        show_message(tl!("rate-done")).ok();
                    }
                }
                self.rate_dialog.dismiss(rt);
                self.rate_task = None;
            }
        }
        if self.should_update.fetch_and(false, Ordering::Relaxed) {
            if let (Some(local), Some(chart)) = (&self.local_path, &self.entity) {
                let (metadata_updated, chart_updated) = chart_updates(&self.info, chart);
                if chart_updated {
                    self.start_download()?;
                } else if metadata_updated {
                    let path = Path::new(&dir::charts()?).join(local).join("info.yml");
                    let mut info: ChartInfo = serde_yaml::from_reader(File::open(&path)?)?;
                    apply_remote_metadata(&mut info, chart);
                    crate::transfer::write_atomic(&path, serde_yaml::to_string(&info)?.as_bytes())?;
                    self.info = info.into();
                    self.update_chart_info()?;
                }
            }
        }
        if let Some(task) = &mut self.my_rating_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        warn!(?err, "failed to fetch my rating status");
                    }
                    Ok(rating) => {
                        // A slow GET must not replace a vote being edited.
                        if !self.rate_dialog.showing() {
                            self.rate_dialog.rate.score = rating.score;
                        }
                        self.my_rate_score = Some(rating.score);
                        self.pro_rating_average = rating.average.map(|average| (average, rating.count));
                    }
                }
                self.my_rating_task = None;
            }
        }
        if let Some(task) = &mut self.scene_task {
            if let Some(res) = poll_future(task.as_mut()) {
                self.next_scene = Some(res?);
                self.scene_task = None;
            }
        }
        if let Some(task) = &mut self.toggle_fav_task {
            if let Some(res) = task.take() {
                match res {
                    Err(err) => {
                        show_error(err);
                    }
                    Ok((col, added)) => {
                        let data = get_data();
                        if let Some(uuid) = data.collection_uuids().iter().find(|it| data.collection_info(it).id == Some(col.id)) {
                            let uuid = *uuid;
                            let local = data.collection_info(&uuid);
                            data.set_collection_info(&uuid, local.merge(&col))?;
                        }
                        if added {
                            show_message(tl!("fav-added")).duration(1.5).ok();
                        }
                        FAV_UPDATED.store(true, Ordering::SeqCst);
                        self.is_fav = None;
                    }
                }
                self.toggle_fav_task = None;
            }
        }
        if self.confirm_cancel_edit.swap(false, Ordering::Relaxed) {
            self.hide_side(rt);
        }
        if self.tr_start.is_nan() && self.background.lock().unwrap().is_some() && !get_data().prefer_reduced_motion {
            self.tr_start = rt;
        }
        self.sync_pack_card();
        Ok(())
    }

    fn render(&mut self, tm: &mut TimeManager, ui: &mut Ui) -> Result<()> {
        set_camera(&ui.camera());
        let t = tm.now() as f32;
        if let Some(pack) = &self.pack_view {
            if let Some(previous) = &pack.old_background {
                ui.fill_rect(ui.screen_rect(), (**previous, ui.screen_rect()));
                let fade = if get_data().prefer_reduced_motion {
                    1.
                } else {
                    ((t - pack.background_time) / 0.35).clamp(0., 1.)
                };
                ui.alpha(fade, |ui| ui.fill_rect(ui.screen_rect(), (*pack.background, ui.screen_rect())));
            } else {
                ui.fill_rect(ui.screen_rect(), (*pack.background, ui.screen_rect()));
            }
        } else {
            ui.fill_rect(ui.screen_rect(), (*self.illu.texture.1, ui.screen_rect()));
        }
        ui.fill_rect(ui.screen_rect(), semi_black(0.55));

        let r = ui.back_rect();
        self.back_btn.set(ui, r);
        ui.fill_rect(r, (*self.icons.back, r, ScaleType::Fit));
        let has_chart_actions = self.local_path.as_ref().is_none_or(|path| !path.starts_with(':'));
        let toolbar_size = 0.08;
        let toolbar_gap = 0.03;
        let toolbar_right = 1. - 0.03;
        let toolbar_slots = if has_chart_actions { 5. } else { 3. };
        let toolbar_left = toolbar_right - toolbar_slots * toolbar_size - (toolbar_slots - 1.) * toolbar_gap;
        let title_left = r.right() + 0.02;
        let title_right = if self.pack_view.is_some() { 0.40 } else { toolbar_left - toolbar_gap };

        let alpha = fade_in_time().map_or(1., |tt| ((t - self.fade_start) / tt).clamp(-1., 0.) + 1.);
        ui.alpha::<Result<()>>(if self.pack_view.is_some() { 1. } else { alpha }, |ui| {
            let r = ui
                .text(self.pack_view.as_ref().map_or(self.info.name.as_str(), |p| p.title.as_str()))
                .max_width(title_right - title_left)
                .size(1.2)
                .pos(title_left, r.y)
                .draw();
            if self.pack_view.is_none() {
                ui.text(&self.info.composer)
                    .size(0.5)
                    .max_width(title_right - title_left)
                    .pos(title_left, r.bottom() + 0.03)
                    .color(semi_white(0.8))
                    .draw();
            }
            if self.pack_view.is_some() {
                self.render_pack_body(ui, t);
            }

            // bottom bar
            let pack_scale = if self.pack_view.is_some() { pack::scale(ui.top) } else { 1. };
            let s = 0.25;
            let s = if self.pack_view.is_some() { 0.20 * pack_scale } else { s };
            let r = Rect::new(if self.pack_view.is_some() { 0.015 } else { -0.94 }, ui.top - s - 0.06, s, s);
            let icon = self.record.as_ref().map_or(0, |it| icon_index(it.score as _, it.full_combo));
            ui.fill_rect(r, (*self.rank_icons[icon], r, ScaleType::Fit));
            let score = self.record.as_ref().map(|it| it.score).unwrap_or_default();
            let accuracy = self.record.as_ref().map(|it| it.accuracy).unwrap_or_default();
            let r = ui
                .text(format!("{score:07}"))
                .pos(r.right() + 0.01, r.center().y)
                .anchor(0., 1.)
                .size(if self.pack_view.is_some() { 0.95 * pack_scale } else { 1.2 })
                .draw();
            ui.text(format!("{:.2}%", accuracy * 100.))
                .pos(r.x, r.bottom() + 0.01)
                .anchor(0., 0.)
                .size(0.7 * pack_scale)
                .color(semi_white(0.7))
                .draw();

            if self.pack_view.is_some() {
                self.ldb_btn.set(ui, Rect::new(0.015, ui.top - s - 0.06, 0.65, s + 0.01));
            } else if self.info.id.is_some() {
                let entry = Rect::new(r.x, r.y - 0.135, 0.41, 0.115);
                leaderboard_view::rank_lines(ui, entry, "", &Self::ldb_rank_text(self.ldb_official_rank), &Self::ldb_rank_text(self.ldb_pro_rank));
                self.ldb_btn.set(ui, entry);
            } else {
                let entry = Rect::new(r.x, r.y - 0.09, 0.3, 0.075);
                ui.fill_path(&entry.rounded(0.012), semi_white(0.07));
                ui.text(tl!("ldb-local-title"))
                    .pos(entry.center().x, entry.center().y)
                    .anchor(0.5, 0.5)
                    .no_baseline()
                    .size(0.42)
                    .max_width(entry.w - 0.04)
                    .draw();
                self.ldb_btn.set(ui, entry);
            }

            // play button
            let w = if self.pack_view.is_some() { 0.20 * pack_scale } else { 0.26 };
            let pad = 0.08;
            let r = Rect::new(1. - pad - w, ui.top - pad - w, w, w);
            self.play_btn.render_shadow(ui, r, t, |ui, path| {
                ui.fill_path(&path, semi_white(0.3));
                let r = r.feather(-0.04);
                ui.fill_rect(
                    r,
                    (
                        if self.local_path.is_some() {
                            *self.icons.play
                        } else {
                            *self.icons.download
                        },
                        r,
                        ScaleType::Fit,
                        WHITE,
                    ),
                );
            });

            ui.scope(|ui| {
                ui.dx(toolbar_right);
                ui.dy(-ui.top + 0.03);
                let s = toolbar_size;
                let r = Rect::new(-s, 0., s, s);
                let cc = semi_white(0.4);
                ui.fill_rect(r, (*self.icons.menu, r, ScaleType::Fit, if self.menu_options.is_empty() { cc } else { WHITE }));
                self.menu_btn.set(ui, r);
                if self.need_show_menu {
                    self.need_show_menu = false;
                    self.menu.set_bottom(true);
                    self.menu.set_selected(usize::MAX);
                    let d = 0.28;
                    let h = self.menu_options.len().min(5) as f32 * 0.1;
                    self.menu.show(ui, t, Rect::new(r.x - d, r.bottom() + 0.02, r.w + d, h));
                }
                ui.dx(-r.w - toolbar_gap);
                ui.fill_rect(r, (*self.icons.info, r, ScaleType::Fit));
                self.info_btn.set(ui, r);
                ui.dx(-r.w - toolbar_gap);

                if has_chart_actions {
                    // 收藏按钮 || Favorites button
                    // TODO cache
                    let is_fav = if let Some(fav) = self.is_fav {
                        fav
                    } else {
                        let chart_ref = self.to_bare_chart_ref();
                        let fav = get_data().collections().any(|col| col.charts.iter().any(|it| it == &chart_ref));
                        self.is_fav = Some(fav);
                        fav
                    };
                    let fav_icon = if is_fav { &self.icons.star } else { &self.icons.star_outline };
                    ui.fill_rect(r, (**fav_icon, r, ScaleType::Fit));
                    self.fav_btn.set(ui, r);
                    if self.need_show_fav_menu {
                        self.need_show_fav_menu = false;
                        self.fav_menu.set_bottom(true);
                        self.fav_menu.set_selected(usize::MAX);
                        let d = 0.28;
                        let h = self.fav_menu_options.len().min(5) as f32 * 0.1;
                        self.fav_menu.show(ui, t, Rect::new(r.x - d, r.bottom() + 0.02, r.w + d, h));
                    }
                    ui.dx(-r.w - toolbar_gap);

                    ui.fill_rect(r, (*self.icons.edit, r, ScaleType::Fit, if self.local_path.is_some() { WHITE } else { cc }));
                    self.edit_btn.set(ui, r);
                    ui.dx(-r.w - toolbar_gap);
                }
                ui.fill_rect(r, (*self.icons.r#mod, r, ScaleType::Fit, if self.local_path.is_some() { WHITE } else { cc }));
                self.mod_btn.set(ui, r);
            });

            if let Some(dl) = &mut self.downloading {
                dl.render(ui, t);
            }

            let rt = tm.real_time() as f32;
            if self.side_enter_time.is_finite() {
                let p = edit_transit().map_or(1., |t| ((rt - self.side_enter_time.abs()) / t).min(1.));
                let p = 1. - (1. - p).powi(3);
                let p = if self.side_enter_time < 0. { 1. - p } else { p };
                let leaderboard = matches!(self.side_content, SideContent::Leaderboard);
                ui.fill_rect(ui.screen_rect(), semi_black(p * if leaderboard { 0.22 } else { 0.6 }));
                let w = self.side_content.width();
                let lf = f32::tween(&1.04, &(1. - w), p);
                ui.scope(|ui| {
                    ui.dx(lf);
                    ui.dy(-ui.top);
                    if !leaderboard {
                        let r = Rect::new(-0.2, 0., 0.2 + w, ui.top * 2.);
                        ui.fill_rect(r, (Color::default(), (r.x, r.y), Color::new(0., 0., 0., p * 0.7), (r.right(), r.y)));
                    }

                    match self.side_content {
                        SideContent::Edit => self.side_chart_info(ui, rt),
                        SideContent::Leaderboard => {
                            self.side_ldb(ui, rt);
                            Ok(())
                        }
                        SideContent::Info => {
                            self.side_info(ui, rt);
                            Ok(())
                        }
                        SideContent::Mods => {
                            self.side_mods(ui, rt);
                            Ok(())
                        }
                    }
                })?;
            }

            Ok(())
        })?;

        self.menu.render(ui, t, 1.);
        self.fav_menu.render(ui, t, 1.);

        if self.save_task.is_some() {
            ui.full_loading(tl!("edit-saving"), t);
        }
        if self.upload_task.is_some() {
            ui.full_loading(tl!("uploading"), t);
        }
        if self.review_task.is_some() {
            ui.full_loading(tl!("review-doing"), t);
        }
        if self.export_task.is_some() {
            ui.full_loading(tl!("exporting"), t);
        }
        if self.edit_tags_task.is_some()
            || self.rate_task.is_some()
            || self.overwrite_task.is_some()
            || self.update_cksum_task.is_some()
            || self.toggle_fav_task.is_some()
            || self.autocomplete_task.is_some()
        {
            ui.full_loading_simple(t);
        }
        let rt = tm.real_time() as f32;
        self.tags.render(ui, rt);
        self.rate_dialog.render(ui, rt);

        if !self.tr_start.is_nan() {
            let p = ((rt - self.tr_start - 0.2) / 0.4).clamp(0., 1.);
            if p >= 1. {
                self.tr_start = f32::NAN;
            }
            let p = 1. - (1. - p).powi(3);
            let mut r = ui.screen_rect();
            r.y += r.h * (1. - p);
            rect_shadow(r, 0.01, 0.5);
            ui.fill_rect(r, (**self.background.lock().unwrap().as_ref().unwrap(), r));
            ui.fill_rect(r, semi_black(0.3));
        }

        crate::plugins::render_plugin_difficulty_panel(ui, t, *self.illu.texture.0, self.ppsr_collapsed, &mut self.ppsr_toggle, &mut self.ppsr_panel);
        self.sf.render(ui, t);

        Ok(())
    }

    fn next_scene(&mut self, tm: &mut TimeManager) -> NextScene {
        if !self.tr_start.is_nan() {
            return NextScene::None;
        }
        if let Some(scene) = self.next_scene.take().or_else(|| self.sf.next_scene(tm.now() as _)) {
            *self.background.lock().unwrap() = None;
            if let Some(music) = &mut self.preview {
                let _ = music.pause();
            }
            scene
        } else {
            NextScene::None
        }
    }
}

pub fn compress_folder<W: Write + Seek>(src: &Path, dst: &mut W) -> Result<()> {
    let mut zip = ZipWriter::new(dst);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o755);
    for entry in WalkDir::new(src) {
        let entry = entry?;
        let path = entry.path();
        let name = path.strip_prefix(src)?;
        let mod_time = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(|t| DateTime::<Utc>::from(t).naive_utc())
            .unwrap_or_else(|| Utc::now().naive_utc());
        if path.is_file() {
            zip.start_file_from_path(name, options.last_modified_time(mod_time.try_into().unwrap_or_default()))?;
            let mut f = File::open(path)?;
            std::io::copy(&mut f, &mut zip)?;
        } else if !name.as_os_str().is_empty() {
            zip.add_directory_from_path(name, options.last_modified_time(mod_time.try_into().unwrap_or_default()))?;
        }
    }
    zip.finish()?;
    Ok(())
}

//! Categorized chart-video settings and export task coordination.
use super::{Page, SharedState};
use super::replays::{RenderReplay, ReplayManager};
use anyhow::Result;
use macroquad::{prelude::*, window::get_internal_gl};
use prpr::{
    chart_video::{ChartVideoRenderer, VideoOptions},
    ui::{DRectButton, Scroll},
};
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    time::{Duration, Instant},
};

mod config;
mod controller;
#[cfg(any(target_os = "windows", target_os = "android"))]
mod ffmpeg;
mod layout;
mod resource_pack;
#[cfg(all(test, target_os = "windows"))]
mod qa;
mod settings;
mod view;
use config::*;

type BoxFut<T> = Pin<Box<dyn Future<Output = T>>>;
const FPS_CHOICES: [u32; 4] = [30, 60, 120, 240];
const BUDGET: Duration = Duration::from_millis(45);

struct Selected {
    local_path: String,
    chart_id: Option<i32>,
    name: String,
    subtitle: String,
    difficulty: f32,
}
enum Job {
    Idle,
    Loading(BoxFut<Result<ChartVideoRenderer>>),
    Rendering { renderer: ChartVideoRenderer, started: Instant },
    Done { path: String, frames: u64, secs: f64 },
    Failed(String),
}
pub struct RenderPage {
    prefs: Prefs,
    selected: Option<Selected>,
    replay: Option<RenderReplay>,
    pick_replay_request: bool,
    pick_request: bool,
    category: settings::Category,
    scroll: Scroll,
    status_scroll: Scroll,
    tabs: [DRectButton; settings::CATEGORIES.len()],
    resource_packs: Vec<resource_pack::Choice>,
    resolution_selector: crate::popup::ChooseButton,
    resource_pack_selector: crate::popup::ChooseButton,
    fields: Vec<DRectButton>,
    pick: DRectButton,
    pick_replay: DRectButton,
    clear_replay: DRectButton,
    start: DRectButton,
    open: DRectButton,
    encoder_button: DRectButton,
    #[cfg(any(target_os = "windows", target_os = "android"))]
    ffmpeg: ffmpeg::Ffmpeg,
    job: Job,
}

fn pretty_path(path: &std::path::Path) -> String {
    path.display().to_string()
}

/// 渲染完成后把文件交给系统：桌面端原样返回路径，Android 复制进「下载」目录
/// （渲染时的临时文件直接清掉）。
fn publish_output(path: PathBuf) -> String {
    #[cfg(target_os = "android")]
    {
        let name = path.file_name().and_then(|it| it.to_str()).unwrap_or("render.mp4").to_owned();
        match crate::android_publish_video(&path.display().to_string(), &name) {
            Ok(saved) if !saved.is_empty() => {
                let _ = std::fs::remove_file(&path);
                saved
            }
            Ok(_) => format!("{} (couldn't copy to Downloads; the file stays in the app cache)", pretty_path(&path)),
            Err(err) => format!("{} (failed to save to Downloads: {err:#})", pretty_path(&path)),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        pretty_path(&path)
    }
}

/// 用系统文件管理器打开目录。
fn open_in_file_manager(path: &std::path::Path) -> Result<(), std::io::Error> {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    let cmd = "open";
    std::process::Command::new(cmd)
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

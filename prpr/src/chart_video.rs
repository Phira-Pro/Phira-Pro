//! Deterministic chart-video exports with independent presentation and extension stages.
#[cfg(target_os = "android")]
use std::path::Path;
use std::path::PathBuf;

mod audio;
#[cfg_attr(target_os = "ios", path = "chart_video/encoder_ios.rs")]
mod encoder;
pub mod extensions;
mod options;
pub mod presentation;
mod session;
mod timeline;

pub use options::*;
pub use session::{ChartVideoRenderer, ReplayVideoSource};
pub use timeline::{FrameContext, RenderStage, RenderTimeline, Segment};

/// Installed system or app encoders take priority over the downloaded copy.
pub fn ffmpeg_candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(path) = std::env::var_os("PHIRA_FFMPEG") {
        list.push(PathBuf::from(path));
    }
    list.push("ffmpeg".into());
    #[cfg(target_os = "android")]
    if let Some((native, _)) = ANDROID_DIRS.get() {
        let package = native.join("libffmpeg.so");
        if package.is_file() {
            list.push(package.clone());
            if let Ok(copy) = bundled_copy(&package) {
                list.push(copy);
            }
        }
    }
    #[cfg(any(target_os = "windows", target_os = "android"))]
    list.push(managed_ffmpeg_path());
    list.dedup();
    list
}

#[cfg(target_os = "windows")]
pub fn managed_ffmpeg_path() -> PathBuf {
    PathBuf::from("data/tools/ffmpeg/ffmpeg.exe")
}

#[cfg(target_os = "android")]
static ANDROID_DIRS: std::sync::OnceLock<(PathBuf, PathBuf)> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_android_ffmpeg_dirs(native_libs: PathBuf, files: PathBuf) {
    let _ = ANDROID_DIRS.set((native_libs, files));
}

#[cfg(target_os = "android")]
pub fn managed_ffmpeg_path() -> PathBuf {
    ANDROID_DIRS.get()
        .map_or_else(std::env::temp_dir, |(_, files)| files.clone())
        .join("tools/ffmpeg/ffmpeg")
}

#[cfg(target_os = "android")]
fn bundled_copy(source: &Path) -> std::io::Result<PathBuf> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let path = managed_ffmpeg_path().with_file_name("ffmpeg-bundled");
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut fs::File::open(source)?, staged.as_file_mut())?;
    staged.as_file().set_permissions(fs::Permissions::from_mode(0o700))?;
    staged.persist(&path).map_err(|err| err.error)?;
    Ok(path)
}

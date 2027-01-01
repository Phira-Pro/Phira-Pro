//! Local song packs are references to library charts, independent of favourites.
use crate::{data::LocalChart, dir};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zip::{result::ZipError, write::SimpleFileOptions, ZipArchive, ZipWriter};

const MANIFEST: &str = "info.txt";
const PACK_FORMAT: &str = "phira-pro-songpack-v1";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct PackInfo {
    format: String,
    name: String,
    count: usize,
    charts: Vec<String>,
}

fn read_pack_info(zip: &mut ZipArchive<File>) -> Result<Option<PackInfo>> {
    let entry = match zip.by_name(MANIFEST) {
        Ok(entry) if entry.is_file() => entry,
        Ok(_) | Err(ZipError::FileNotFound) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let mut bytes = Vec::new();
    entry.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    if bytes.iter().copied().find(|byte| !byte.is_ascii_whitespace()) != Some(b'{') {
        return Ok(None); // The legacy chart info.txt uses plain key/value lines.
    }
    ensure!(bytes.len() as u64 <= MAX_MANIFEST_BYTES, "Pack info.txt exceeds the size limit");
    let mut info: PackInfo = serde_json::from_slice(bytes).context("Invalid pack info.txt format")?;
    ensure!(info.format == PACK_FORMAT, "Unsupported pack format");
    info.name = validated_name(&info.name)?;
    ensure!(info.count > 0 && info.count == info.charts.len(), "Pack chart count doesn't match the manifest");
    let mut names = std::collections::HashSet::new();
    for name in &info.charts {
        let valid = !name.contains(['/', '\\', ':', '\0'])
            && Path::new(name)
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pez") || ext.eq_ignore_ascii_case("zip"));
        ensure!(valid, "The pack manifest must list .pez or .zip file names in the ZIP root");
        ensure!(names.insert(name.to_lowercase()), "The pack manifest contains duplicate chart file names");
    }
    for name in &info.charts {
        ensure!(zip.by_name(name).with_context(|| format!("Pack is missing chart {name}"))?.is_file(), "{name} inside the pack is not a file");
    }
    ensure!(zip.len() == info.count + 1, "The pack contains files or folders that aren't in the manifest");
    Ok(Some(info))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SongPack {
    pub id: Uuid,
    pub name: String,
    pub charts: Vec<String>,
}
pub fn load() -> Result<Vec<SongPack>> {
    let path = PathBuf::from(dir::root()?).join("songpacks.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}
pub fn save(packs: &[SongPack]) -> Result<()> {
    let path = PathBuf::from(dir::root()?).join("songpacks.json");
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(packs)?)?;
    std::fs::rename(temporary, path)?;
    Ok(())
}
pub fn create(name: String, charts: Vec<String>) -> Result<SongPack> {
    let pack = SongPack {
        id: Uuid::new_v4(),
        name: validated_name(&name)?,
        charts: validated_charts(charts)?,
    };
    let mut packs = load()?;
    packs.push(pack.clone());
    save(&packs)?;
    Ok(pack)
}

fn validated_charts(charts: Vec<String>) -> Result<Vec<String>> {
    let mut seen = std::collections::HashSet::new();
    let charts: Vec<_> = charts.into_iter().filter(|p| seen.insert(p.clone())).collect();
    if charts.is_empty() {
        bail!("Select at least one chart");
    }
    Ok(charts)
}

fn validated_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Enter a collection name");
    }
    Ok(name.chars().take(80).collect())
}

fn edit(id: Uuid, change: impl FnOnce(&mut SongPack) -> Result<()>) -> Result<()> {
    if id.is_nil() {
        bail!("Official collections can't be edited");
    }
    let mut packs = load()?;
    let pack = packs.iter_mut().find(|pack| pack.id == id).context("The collection no longer exists; refresh and try again")?;
    change(pack)?;
    save(&packs)
}

pub fn rename(id: Uuid, name: String) -> Result<()> {
    edit(id, |pack| {
        pack.name = validated_name(&name)?;
        Ok(())
    })
}

pub fn set_charts(id: Uuid, charts: Vec<String>) -> Result<()> {
    edit(id, |pack| {
        pack.charts = validated_charts(charts)?;
        Ok(())
    })
}

/// Remove only the group from the index. Chart files and library entries are independent.
pub fn remove(id: Uuid) -> Result<()> {
    if id.is_nil() {
        bail!("Official collections can't be deleted");
    }
    let mut packs = load()?;
    let index = packs.iter().position(|pack| pack.id == id).context("The collection no longer exists; refresh and try again")?;
    packs.remove(index);
    save(&packs)?;
    Ok(())
}

pub fn paths_for_refs(charts: &[crate::client::ChartRef]) -> Result<Vec<String>> {
    charts
        .iter()
        .map(|chart| {
            chart
                .find_local_path()?
                .map(|p| p.into_owned())
                .context("A selected chart is no longer local; refresh and try again")
        })
        .collect()
}

/// Prepare a portable archive before writing to a platform save destination.
pub fn export(pack: &SongPack) -> Result<File> {
    ensure!(!pack.id.is_nil() && !pack.charts.is_empty(), "The pack has no charts to export");
    let name = validated_name(&pack.name)?;
    let library = PathBuf::from(dir::charts()?).canonicalize()?;
    let sources = pack
        .charts
        .iter()
        .enumerate()
        .map(|(index, path)| -> Result<PathBuf> {
            let path = library.join(path).canonicalize().with_context(|| format!("Chart {} in the pack is no longer available locally", index + 1))?;
            ensure!(path != library && path.starts_with(&library) && path.is_dir(), "Invalid path for chart {} in the pack", index + 1);
            Ok(path)
        })
        .collect::<Result<Vec<_>>>()?;
    let info = PackInfo {
        format: PACK_FORMAT.into(),
        name,
        count: sources.len(),
        charts: (1..=sources.len()).map(|index| format!("{index:04}.pez")).collect(),
    };
    let manifest = serde_json::to_vec_pretty(&info)?;
    ensure!(manifest.len() as u64 <= MAX_MANIFEST_BYTES, "Pack info.txt exceeds the size limit");
    let mut output = ZipWriter::new(tempfile::tempfile()?);
    output.start_file(MANIFEST, SimpleFileOptions::default())?;
    output.write_all(&manifest)?;
    for (index, (source, filename)) in sources.into_iter().zip(&info.charts).enumerate() {
        for entry in walkdir::WalkDir::new(&source) {
            ensure!(!entry?.file_type().is_symlink(), "Chart {} contains a symlink and can't be exported safely", index + 1);
        }
        let mut chart = tempfile::tempfile()?;
        crate::scene::compress_folder(&source, &mut chart).with_context(|| format!("Couldn't package chart {}", index + 1))?;
        chart.rewind()?;
        output.start_file(filename, SimpleFileOptions::default().large_file(true))?;
        std::io::copy(&mut chart, &mut output)?;
    }
    let mut file = output.finish()?;
    file.rewind()?;
    Ok(file)
}

/// Import each nested chart through the production importer; returned charts are
/// registered on the UI thread only after the entire archive has succeeded.
pub struct ImportResult {
    pub name: String,
    pub charts: Vec<LocalChart>,
    pub warnings: Vec<String>,
}
pub async fn import(path: PathBuf) -> Result<ImportResult> {
    let mut zip = ZipArchive::new(File::open(&path)?)?;
    if let Some(info) = read_pack_info(&mut zip)? {
        let packages = info.charts.into_iter().map(|name| {
            let mut file = tempfile::tempfile()?;
            std::io::copy(&mut zip.by_name(&name)?, &mut file)?;
            file.rewind()?;
            Ok((file, name))
        });
        return import_packages(info.name, packages).await;
    }
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("New collection").to_owned();
    let stage = tempfile::tempdir()?;
    let directory = prpr::dir::Dir::new(stage.path())?;
    prpr::ext::unzip_into(zip.into_inner(), &directory, false)?;
    let packages = legacy_packages(stage.path())?;
    import_packages(name, packages.into_iter().map(Ok)).await
}

fn legacy_packages(stage: &Path) -> Result<Vec<(File, String)>> {
    let mut archives = Vec::new();
    let mut roots = std::collections::BTreeSet::new();
    let mut raw = Vec::new();
    for entry in walkdir::WalkDir::new(stage) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        let file = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if matches!(ext.as_str(), "pez" | "zip") {
            archives.push(path.to_owned());
        } else if matches!(file, "info.yml" | "info.yaml" | "info.txt" | "info.csv") {
            roots.insert(path.parent().unwrap().to_owned());
        } else if ext == "pec" {
            raw.push(path.to_owned());
        } else if ext == "json" {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&std::fs::read(path)?) {
                if value.get("judgeLineList").is_some() {
                    raw.push(path.to_owned());
                }
            }
        }
    }
    let mut packages: Vec<(File, String)> = Vec::new();
    archives.sort();
    for archive in archives {
        packages.push((File::open(&archive)?, archive.file_name().unwrap().to_string_lossy().into_owned()));
    }
    // Prefer explicit chart metadata; do not import its chart JSON a second time.
    let roots: Vec<_> = roots
        .iter()
        .filter(|p| !roots.iter().any(|parent| parent != *p && p.starts_with(parent)))
        .cloned()
        .collect();
    for root in &roots {
        let mut file = tempfile::tempfile()?;
        crate::scene::compress_folder(root, &mut file)?;
        file.rewind()?;
        packages.push((file, root.file_name().unwrap_or_default().to_string_lossy().into_owned()));
    }
    for chart in raw.into_iter().filter(|p| !roots.iter().any(|r| p.starts_with(r))) {
        let root = chart.parent().unwrap();
        let find = |extensions: &[&str]| -> Result<String> {
            let mut candidates = Vec::new();
            for entry in std::fs::read_dir(root)? {
                let entry = entry?;
                let p = entry.path();
                if p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| extensions.contains(&e.to_ascii_lowercase().as_str()))
                {
                    candidates.push(p);
                }
            }
            let stem = chart.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let exact = candidates
                .iter()
                .find(|p| p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(stem)));
            let chosen = exact.or_else(|| (candidates.len() == 1).then(|| &candidates[0]));
            if let Some(path) = chosen {
                return Ok(path.file_name().unwrap().to_string_lossy().into_owned());
            }
            bail!("{} is missing or ambiguously matched with its music or jacket; use same-name media files, a separate chart folder, or info.yml", chart.display())
        };
        let info = prpr::info::ChartInfo {
            name: chart.file_stem().unwrap().to_string_lossy().into_owned(),
            chart: chart.file_name().unwrap().to_string_lossy().into_owned(),
            music: find(&["ogg", "mp3", "wav", "flac", "m4a"])?,
            illustration: find(&["png", "jpg", "jpeg", "webp"])?,
            ..Default::default()
        };
        let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for entry in walkdir::WalkDir::new(root) {
            let entry = entry?;
            if entry.file_type().is_file() {
                output.start_file(entry.path().strip_prefix(root)?.to_string_lossy().replace('\\', "/"), zip::write::SimpleFileOptions::default())?;
                std::io::copy(&mut File::open(entry.path())?, &mut output)?;
            }
        }
        output.start_file("info.yml", zip::write::SimpleFileOptions::default())?;
        output.write_all(serde_yaml::to_string(&info)?.as_bytes())?;
        let bytes = output.finish()?.into_inner();
        let mut file = tempfile::tempfile()?;
        file.write_all(&bytes)?;
        file.rewind()?;
        packages.push((file, info.name));
    }
    Ok(packages)
}

async fn import_packages(name: String, packages: impl IntoIterator<Item = Result<(File, String)>>) -> Result<ImportResult> {
    let mut charts: Vec<LocalChart> = Vec::new();
    let mut notices = std::collections::BTreeSet::new();
    for package in packages {
        let result = match package {
            Ok((file, source)) => crate::scene::import_chart(file).await.with_context(|| format!("Couldn't import {source} in the collection")),
            Err(err) => Err(err),
        };
        match result {
            Ok((chart, warnings)) => {
                if let Some(message) = crate::scene::parse_warnings_to_string(&warnings) {
                    notices.insert(message);
                }
                charts.push(chart);
            }
            Err(err) => {
                // Only remove new UUID directories allocated by this operation.
                for chart in &charts {
                    let custom = PathBuf::from(dir::charts()?).join("custom").canonicalize()?;
                    let target = Path::new(&dir::charts()?).join(&chart.local_path).canonicalize()?;
                    if target.starts_with(&custom) && target != custom {
                        let _ = std::fs::remove_dir_all(target);
                    }
                }
                return Err(err);
            }
        }
    }
    ensure!(!charts.is_empty(), "No importable charts found in the archive");
    Ok(ImportResult {
        name,
        charts,
        warnings: notices.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_nested_archives_register_persist_and_reject_traversal() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let root = tempfile::tempdir().unwrap();
        let previous = crate::DATA_PATH.lock().unwrap().replace(root.path().to_string_lossy().into_owned());
        rt.block_on(async {
            let chart = serde_json::json!({"formatVersion":3,"offset":0,"numOfNotes":0,"judgeLineList":[]});
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let info = prpr::info::ChartInfo {
                name: "Pack importer QA".into(),
                music: "song.wav".into(),
                ..Default::default()
            };
            for (name, bytes) in [
                ("info.yml", serde_yaml::to_string(&info).unwrap().into_bytes()),
                ("chart.json", serde_json::to_vec(&chart).unwrap()),
                ("song.wav", vec![0; 4]),
                ("background.png", include_bytes!("../../assets/icon.png").to_vec()),
            ] {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            let inner = zip.finish().unwrap().into_inner();
            let input = root.path().join("测试曲包.zip");
            let mut outer = zip::ZipWriter::new(File::create(&input).unwrap());
            for name in ["wrapper/one.pez", "wrapper/two.zip"] {
                outer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                outer.write_all(&inner).unwrap();
            }
            outer.finish().unwrap();
            let ImportResult { name, charts, .. } = import(input).await.unwrap();
            assert_eq!(name, "测试曲包");
            assert_eq!(charts.len(), 2);
            let paths: Vec<_> = charts.iter().map(|c| c.local_path.clone()).collect();
            assert_ne!(paths[0], paths[1]);
            let pack = create(name, vec![paths[0].clone(), paths[1].clone(), paths[0].clone()]).unwrap();
            assert_eq!(pack.charts, paths);
            assert_eq!(load().unwrap()[0].charts, paths);

            let library = PathBuf::from(dir::charts().unwrap());
            let titles = ["Pack QA First", "Pack QA Second"];
            for (path, title) in paths.iter().zip(titles) {
                let info_file = library.join(path).join("info.yml");
                let mut info: prpr::info::ChartInfo = serde_yaml::from_slice(&std::fs::read(&info_file).unwrap()).unwrap();
                info.name = title.into();
                std::fs::write(info_file, serde_yaml::to_string(&info).unwrap()).unwrap();
            }
            let share = SongPack {
                id: pack.id,
                name: "可分享的曲包".into(),
                charts: paths.iter().rev().cloned().collect(),
            };
            let exported = export(&share).unwrap();
            let mut archive = ZipArchive::new(exported).unwrap();
            assert_eq!(archive.len(), 3);
            let info = read_pack_info(&mut archive).unwrap().unwrap();
            assert_eq!(info.name, share.name);
            assert_eq!(info.count, 2);
            assert_eq!(info.charts, ["0001.pez", "0002.pez"]);

            // Archive order and file names can disagree with the published order.
            let input = root.path().join("重命名的曲包文件.zip");
            let mut outer = ZipWriter::new(File::create(&input).unwrap());
            let reordered = PackInfo { charts: vec!["z.pez".into(), "a.zip".into()], ..info };
            outer.start_file(MANIFEST, SimpleFileOptions::default()).unwrap();
            serde_json::to_writer(&mut outer, &reordered).unwrap();
            for (name, source) in [("a.zip", "0002.pez"), ("z.pez", "0001.pez")] {
                outer.start_file(name, SimpleFileOptions::default()).unwrap();
                std::io::copy(&mut archive.by_name(source).unwrap(), &mut outer).unwrap();
            }
            outer.finish().unwrap();
            let reimported = import(input).await.unwrap();
            assert_eq!(reimported.name, share.name);
            assert_eq!(reimported.charts.iter().map(|chart| chart.info.name.as_str()).collect::<Vec<_>>(), [titles[1], titles[0]]);
            assert!(export(&SongPack { charts: vec!["custom/missing".into()], ..share }).is_err());

            let bad = root.path().join("bad.zip");
            let mut zip = zip::ZipWriter::new(File::create(&bad).unwrap());
            zip.start_file("../../escape.pez", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&inner).unwrap();
            zip.finish().unwrap();
            assert!(import(bad).await.is_err());
            assert!(paths.iter().all(|p| Path::new(&dir::charts().unwrap()).join(p).exists()));
            let raw = root.path().join("raw.zip");
            let mut zip = zip::ZipWriter::new(File::create(&raw).unwrap());
            for (name, bytes) in [
                ("raw/map.pec", b"0\nbp 0 120\nn1 0 2 1024 1 0\n".to_vec()),
                ("raw/song.wav", vec![0; 4]),
                ("raw/bg.png", include_bytes!("../../assets/icon.png").to_vec()),
            ] {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap();
            let imported = import(raw).await.unwrap();
            assert_eq!(imported.charts.len(), 1);
            let failed = root.path().join("partial.zip");
            let mut zip = zip::ZipWriter::new(File::create(&failed).unwrap());
            for (name, bytes) in [("01.pez", inner.clone()), ("02.pez", vec![1, 2, 3])] {
                zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(&bytes).unwrap();
            }
            zip.finish().unwrap();
            let custom = PathBuf::from(dir::charts().unwrap()).join("custom");
            let before = std::fs::read_dir(&custom).unwrap().count();
            assert!(import(failed).await.is_err());
            assert_eq!(std::fs::read_dir(custom).unwrap().count(), before);

            let other = create("另一个曲包".into(), paths.clone()).unwrap();
            rename(pack.id, "  重命名曲包  ".into()).unwrap();
            assert_eq!(load().unwrap()[0].name, "重命名曲包");
            assert!(rename(pack.id, " \n ".into()).is_err());
            assert_eq!(load().unwrap()[0].name, "重命名曲包");
            set_charts(pack.id, vec![paths[1].clone(), paths[1].clone()]).unwrap();
            assert_eq!(load().unwrap()[0].charts, vec![paths[1].clone()]);
            assert!(set_charts(pack.id, Vec::new()).is_err());
            assert_eq!(load().unwrap()[0].charts, vec![paths[1].clone()]);
            assert!(remove(Uuid::nil()).is_err());
            assert!(rename(Uuid::nil(), "Official collections".into()).is_err());
            assert!(set_charts(Uuid::nil(), paths.clone()).is_err());
            let files: Vec<_> = paths
                .iter()
                .map(|path| Path::new(&dir::charts().unwrap()).join(path).join("chart.json"))
                .map(|path| std::fs::read(path).unwrap())
                .collect();
            remove(pack.id).unwrap();
            assert!(remove(pack.id).is_err());
            let remaining = load().unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].id, other.id);
            assert_eq!(remaining[0].charts, paths);
            for (path, bytes) in paths.iter().zip(files) {
                let chart = Path::new(&dir::charts().unwrap()).join(path);
                assert_eq!(std::fs::read(chart.join("chart.json")).unwrap(), bytes);
                assert!(chart.join("song.wav").is_file());
                assert!(chart.join("background.png").is_file());
            }
        });
        *crate::DATA_PATH.lock().unwrap() = previous;
    }
}

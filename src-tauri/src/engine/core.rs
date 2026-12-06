use crate::engine::models::*;
use crate::engine::platform::{disk_space, is_symlink_or_reparse, publish_without_overwrite};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};
use uuid::Uuid;

const PHOTOS: &[&str] = &[
    "JPG", "JPEG", "PNG", "HEIC", "TIF", "TIFF", "ARW", "DNG", "CR2", "CR3", "NEF", "RAF", "RW2",
    "ORF",
];
const VIDEOS: &[&str] = &["MP4", "MOV", "MTS", "M2TS", "MXF", "AVI", "INSV"];
const SIDECARS: &[&str] = &["XML", "SRT", "XMP", "THM"];

pub fn classify(relative: &Path) -> Option<&'static str> {
    let ext = relative
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    if ext == "LRF" {
        return Some("proxy");
    }
    if VIDEOS.contains(&ext.as_str()) {
        for comp in relative.components() {
            if let Component::Normal(s) = comp {
                let upper = s.to_string_lossy().to_ascii_uppercase();
                if upper == "SUB" || upper == "PROXY" {
                    return Some("proxy");
                }
            }
        }
        return Some("video");
    }
    if PHOTOS.contains(&ext.as_str()) {
        return Some("photo");
    }
    if SIDECARS.contains(&ext.as_str()) {
        return Some("sidecar");
    }
    None
}

/// Matches full path segments PRIVATE/M4ROOT/THMBNL case-insensitively across both `/` and `\`.
pub fn is_ignored_thumbnail_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let segments: Vec<String> = raw
        .split(|c| c == '/' || c == '\\')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase())
        .collect();
    segments.windows(3).any(|w| w[0] == "PRIVATE" && w[1] == "M4ROOT" && w[2] == "THMBNL")
}

pub fn safe_segment(value: &str) -> String {
    let mut clean: String = value
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();
    while clean.ends_with('.') || clean.ends_with(' ') {
        clean.pop();
    }
    if clean.chars().count() > 110 {
        clean = clean.chars().take(110).collect();
    }
    let upper = clean.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    let reserved = matches!(
        stem,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        clean = format!("_{clean}");
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        "_".to_string()
    } else {
        clean
    }
}

fn date_label(source: &str) -> String {
    match source {
        "exif" => "EXIF 拍摄时间".into(),
        "quicktime" => "QuickTime 创建时间".into(),
        "related" => "关联主素材拍摄时间".into(),
        _ => "文件修改时间（备用）".into(),
    }
}

fn format_date_ms(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "1970-01-01".into())
}

fn format_time_hms(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%H%M%S").to_string())
        .unwrap_or_else(|| "000000".into())
}

fn format_clock(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%H:%M").to_string())
        .unwrap_or_else(|| "00:00".into())
}

fn read_photo_metadata(path: &Path) -> (Option<i64>, Option<String>) {
    let Ok(file) = File::open(path) else {
        return (None, None);
    };
    let mut prefix = Vec::new();
    if file.take(2 * 1024 * 1024).read_to_end(&mut prefix).is_err() {
        return (None, None);
    }
    let mut cursor = io::Cursor::new(&prefix);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut cursor) else {
        return (None, None);
    };
    let date_field = exif
        .get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)
        .or_else(|| exif.get_field(exif::Tag::DateTimeDigitized, exif::In::PRIMARY));
    let ms = date_field.and_then(|f| {
        let s = f.display_value().to_string();
        let trimmed = s.trim().trim_matches('"');
        NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S")
            .or_else(|_| NaiveDateTime::parse_from_str(trimmed, "%Y:%m:%d %H:%M:%S"))
            .ok()
            .and_then(|ndt| Local.from_local_datetime(&ndt).single())
            .map(|dt| dt.timestamp_millis())
    });
    let model = exif
        .get_field(exif::Tag::Model, exif::In::PRIMARY)
        .map(|f| f.display_value().to_string().trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty());
    (ms, model)
}

fn read_quicktime_date(path: &Path, size: u64) -> Option<i64> {
    let mut file = File::open(path).ok()?;
    fn search(file: &mut File, start: u64, end: u64, depth: u8) -> Option<i64> {
        if depth > 3 {
            return None;
        }
        let mut offset = start;
        for _ in 0..5000 {
            if offset + 8 > end {
                break;
            }
            file.seek(SeekFrom::Start(offset)).ok()?;
            let mut buf = [0u8; 32];
            let to_read = (end - offset).min(32) as usize;
            file.read_exact(&mut buf[..to_read]).ok()?;
            let raw_len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as u64;
            let atom_type = &buf[4..8];
            let (length, header) = if raw_len == 1 {
                if to_read < 16 {
                    break;
                }
                let ext_len = u64::from_be_bytes([
                    buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
                ]);
                (ext_len, 16u64)
            } else if raw_len == 0 {
                (end - offset, 8u64)
            } else {
                (raw_len, 8u64)
            };
            if length < header || offset + length > end {
                break;
            }
            if atom_type == b"moov" {
                if let Some(found) = search(file, offset + header, offset + length, depth + 1) {
                    return Some(found);
                }
            }
            if atom_type == b"mvhd" && to_read >= (header as usize) + 12 {
                let h = header as usize;
                let version = buf[h];
                let secs = match version {
                    0 => u32::from_be_bytes([buf[h + 4], buf[h + 5], buf[h + 6], buf[h + 7]]) as i64,
                    1 if to_read >= h + 12 => i64::from_be_bytes([
                        buf[h + 4], buf[h + 5], buf[h + 6], buf[h + 7], buf[h + 8], buf[h + 9],
                        buf[h + 10], buf[h + 11],
                    ]),
                    _ => return None,
                };
                if secs > 0 {
                    let ms = (secs - 2_082_844_800i64) * 1000;
                    let max_ms = Local::now().timestamp_millis() + 366 * 86_400_000;
                    if ms >= 0 && ms < max_ms {
                        return Some(ms);
                    }
                }
            }
            offset += length;
        }
        None
    }
    search(&mut file, 0, size, 0)
}

pub struct ScanOutput {
    pub root: String,
    pub files: Vec<MediaFile>,
    pub warnings: Vec<String>,
}

pub fn scan_media<F>(
    source: &str,
    cancel: &AtomicBool,
    mut on_activity: F,
) -> Result<ScanOutput, String>
where
    F: FnMut(TransferActivity),
{
    let source_path = Path::new(source.trim());
    if !source_path.exists() || !source_path.is_dir() {
        return Err(format!("无法读取素材来源：目录不存在或不可访问（{}）", source));
    }
    if is_symlink_or_reparse(source_path) {
        return Err("来源路径包含符号链接或目录联接，请选择真实目录".into());
    }
    let root_path = fs::canonicalize(source_path).unwrap_or_else(|_| source_path.to_path_buf());
    let root_str = strip_verbatim(&root_path);
    let root_clean = PathBuf::from(&root_str);

    let mut files: Vec<MediaFile> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut last_emit = Instant::now();

    fn walk<F: FnMut(TransferActivity)>(
        dir: &Path,
        root: &Path,
        cancel: &AtomicBool,
        files: &mut Vec<MediaFile>,
        warnings: &mut Vec<String>,
        last_emit: &mut Instant,
        on_activity: &mut F,
    ) -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("任务已取消".into());
        }
        if is_ignored_thumbnail_dir(dir) {
            return Ok(());
        }
        let entries = match fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) => {
                if dir == root {
                    return Err(format!("无法扫描素材来源：{}", e));
                }
                warnings.push(format!("无法读取目录 {}：{}", dir.display(), e));
                return Ok(());
            }
        };
        for item in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return Err("任务已取消".into());
            }
            let path = item.path();
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.')
                || name.eq_ignore_ascii_case("System Volume Information")
                || name.eq_ignore_ascii_case("$RECYCLE.BIN")
                || is_symlink_or_reparse(&path)
            {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, root, cancel, files, warnings, last_emit, on_activity)?;
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let relative_path = path.strip_prefix(root).unwrap_or(&path);
            let Some(category) = classify(relative_path) else {
                continue;
            };
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let mut captured_ms = modified_ms;
            let mut date_source = "modified".to_string();
            let mut model: Option<String> = None;

            if category == "photo" {
                let (exif_ms, exif_model) = read_photo_metadata(&path);
                model = exif_model;
                if let Some(ms) = exif_ms {
                    captured_ms = ms;
                    date_source = "exif".into();
                }
            } else {
                let ext_lower = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(ext_lower.as_str(), "mp4" | "mov" | "lrf") {
                    if let Some(ms) = read_quicktime_date(&path, meta.len()) {
                        captured_ms = ms;
                        date_source = "quicktime".into();
                    }
                }
            }

            let src_str = strip_verbatim(&path);
            let mut hasher = Sha256::new();
            hasher.update(src_str.as_bytes());
            let id = hex::encode(hasher.finalize())[..24].to_string();

            files.push(MediaFile {
                id,
                source: src_str.clone(),
                relative: relative_path.to_string_lossy().to_string(),
                name,
                size: meta.len(),
                captured_ms,
                date: format_date_ms(captured_ms),
                date_label: date_label(&date_source),
                date_source,
                category: category.into(),
                model,
            });

            if last_emit.elapsed().as_millis() > 120 {
                on_activity(TransferActivity {
                    kind: "scan".into(),
                    label: "正在扫描素材".into(),
                    current: src_str,
                    count: files.len(),
                    ..Default::default()
                });
                *last_emit = Instant::now();
            }
            if files.len() > 150_000 {
                return Err("单次最多扫描 150,000 个素材，请缩小来源目录".into());
            }
        }
        Ok(())
    }

    walk(
        &root_clean,
        &root_clean,
        cancel,
        &mut files,
        &mut warnings,
        &mut last_emit,
        &mut on_activity,
    )?;

    // Propagate primary media timestamp to related proxy/sidecar files.
    let mut primary_map: HashMap<String, i64> = HashMap::new();
    for f in &files {
        if f.date_source != "modified" && (f.category == "photo" || f.category == "video") {
            primary_map.insert(related_key(&f.source), f.captured_ms);
        }
    }
    for f in &mut files {
        if f.date_source == "modified" && (f.category == "proxy" || f.category == "sidecar") {
            if let Some(&ms) = primary_map.get(&related_key(&f.source)) {
                f.captured_ms = ms;
                f.date = format_date_ms(ms);
                f.date_source = "related".into();
                f.date_label = date_label("related");
            }
        }
    }

    files.sort_by(|a, b| {
        a.captured_ms
            .cmp(&b.captured_ms)
            .then_with(|| a.relative.cmp(&b.relative))
    });

    Ok(ScanOutput {
        root: root_str,
        files,
        warnings,
    })
}

fn related_key(source: &str) -> String {
    let p = Path::new(source);
    let parent = p.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    format!("{parent}/{stem}").to_ascii_lowercase()
}

pub fn strip_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }
    s
}

pub fn build_batches(files: &[MediaFile], gap_minutes: i32) -> Vec<MediaBatch> {
    let gap_ms = (gap_minutes.max(1) as i64) * 60_000;
    let mut batches: Vec<MediaBatch> = Vec::new();
    let mut current: Vec<&MediaFile> = Vec::new();

    let flush = |group: &mut Vec<&MediaFile>, out: &mut Vec<MediaBatch>| {
        if group.is_empty() {
            return;
        }
        let first = group.first().unwrap();
        let last = group.last().unwrap();
        let total: u64 = group.iter().map(|f| f.size).sum();
        out.push(MediaBatch {
            id: format!("{}-{}-{}", first.date, out.len(), first.id),
            date: first.date.clone(),
            start: format_clock(first.captured_ms),
            end: format_clock(last.captured_ms),
            bytes: total,
            ids: group.iter().map(|f| f.id.clone()).collect(),
        });
        group.clear();
    };

    for file in files {
        if let Some(prev) = current.last() {
            if prev.date != file.date || (file.captured_ms - prev.captured_ms).abs() > gap_ms {
                flush(&mut current, &mut batches);
            }
        }
        current.push(file);
    }
    flush(&mut current, &mut batches);
    batches
}

fn output_relative(file: &MediaFile, settings: &AppSettings) -> Result<PathBuf, String> {
    let rules = &settings.rules;
    let file_path = Path::new(&file.name);
    let ext_upper = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    let rename_lrf = rules.rename_lrf && ext_upper == "LRF";
    let extension = if rename_lrf {
        ".mp4".to_string()
    } else {
        file_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default()
    };
    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file.name);
    let original = if rename_lrf {
        format!("{stem}_LRF")
    } else {
        stem.to_string()
    };

    let tmpl = rules.filename.trim();
    let raw_name = if tmpl.is_empty() {
        original
    } else {
        let model = file.model.as_deref().unwrap_or(settings.device.as_str());
        let replaced = tmpl
            .replace("{date}", &file.date)
            .replace("{time}", &format_time_hms(file.captured_ms))
            .replace("{model}", model)
            .replace("{device}", &settings.device)
            .replace("{original}", &original);
        if replaced.contains('{') || replaced.contains('}') {
            return Err("文件名模板仅支持 {date}、{time}、{model}、{device}、{original}".into());
        }
        replaced
    };
    let filename = format!("{}{}", safe_segment(&raw_name), extension);

    let format_dir = match file.category.as_str() {
        "photo" => if rules.separate_photos { ext_upper.clone() } else { "PHOTO".into() },
        "video" => "VIDEO".into(),
        "proxy" => if rules.separate_sidecars {
            if ext_upper == "LRF" { "LRF".into() } else { "PROXY".into() }
        } else {
            "VIDEO".into()
        },
        _ => if rules.separate_sidecars { ext_upper.clone() } else { "OTHER".into() },
    };

    let rel_parent = Path::new(&file.relative).parent().unwrap_or(Path::new(""));
    let original_parts: Vec<String> = rel_parent
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(safe_segment(&s.to_string_lossy())),
            _ => None,
        })
        .collect();

    let mut out = PathBuf::new();
    if rules.mode == "original" {
        out.push(safe_segment(&settings.project));
        out.push(safe_segment(&settings.device));
        for p in &original_parts {
            out.push(p);
        }
        out.push(&filename);
        return Ok(out);
    }

    for layer in &rules.layers {
        match layer.as_str() {
            "project" => out.push(safe_segment(&settings.project)),
            "device" => out.push(safe_segment(&settings.device)),
            "date" => out.push(&file.date),
            "original" => {
                for p in &original_parts {
                    out.push(p);
                }
            }
            "format" => out.push(&format_dir),
            _ => {}
        }
    }
    if !rules.layers.iter().any(|l| l == "format") {
        out.push(&format_dir);
    }
    out.push(&filename);
    Ok(out)
}

fn nearest_existing_dir(target: &Path) -> Result<PathBuf, String> {
    let mut cur = target.to_path_buf();
    while !cur.exists() {
        match cur.parent() {
            Some(p) if p != cur => cur = p.to_path_buf(),
            _ => return Err(format!("找不到目标磁盘或网络共享：{}", target.display())),
        }
    }
    if !cur.is_dir() {
        return Err(format!("目标路径的已有部分不是文件夹：{}", cur.display()));
    }
    Ok(cur)
}

fn is_overlapping(a: &Path, b: &Path) -> bool {
    let sa = strip_verbatim(a).replace('\\', "/").to_ascii_lowercase();
    let sb = strip_verbatim(b).replace('\\', "/").to_ascii_lowercase();
    let sa = sa.trim_end_matches('/');
    let sb = sb.trim_end_matches('/');
    sa == sb || sb.starts_with(&format!("{sa}/")) || sa.starts_with(&format!("{sb}/"))
}

fn suffixed_path(path: &Path, number: usize) -> PathBuf {
    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    parent.join(format!("{stem}_{number}{ext}"))
}

pub fn build_plan(
    source: &str,
    files: &[MediaFile],
    settings: &AppSettings,
) -> Result<ArchivePlan, String> {
    let dest_trimmed = settings.destination.trim();
    let dest_path = PathBuf::from(dest_trimmed);
    if dest_trimmed.is_empty() || !dest_path.is_absolute() {
        return Err("请选择绝对路径作为目标素材库".into());
    }
    if settings.project.trim().is_empty() || settings.device.trim().is_empty() {
        return Err("请填写项目名称和设备名称".into());
    }
    if files.is_empty() {
        return Err("请至少选择一个素材".into());
    }
    let src_path = PathBuf::from(source);
    let existing_dest = nearest_existing_dir(&dest_path)?;
    if is_overlapping(&src_path, &dest_path) {
        return Err("素材来源与目标不能相同或互相包含".into());
    }

    let mut entries = Vec::with_capacity(files.len());
    let mut warnings = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if safe_segment(&settings.project) != settings.project.trim()
        || safe_segment(&settings.device) != settings.device.trim()
    {
        warnings.push("项目名或设备名中的无效路径字符已替换为下划线".into());
    }

    for file in files {
        let rel = output_relative(file, settings)?;
        let preferred = dest_path.join(&rel);
        let mut candidate = preferred.clone();
        let mut suffix = 2usize;
        while seen.contains(&candidate.to_string_lossy().to_ascii_lowercase()) {
            candidate = suffixed_path(&preferred, suffix);
            suffix += 1;
        }
        seen.insert(candidate.to_string_lossy().to_ascii_lowercase());
        if candidate != preferred {
            if let Some(name) = candidate.file_name().and_then(|n| n.to_str()) {
                warnings.push(format!("同批同名文件已分配序号：{name}"));
            }
        }
        let rel_out = candidate
            .strip_prefix(&dest_path)
            .unwrap_or(&rel)
            .to_string_lossy()
            .to_string();
        entries.push(PlanEntry {
            id: file.id.clone(),
            source: file.source.clone(),
            destination: candidate.to_string_lossy().to_string(),
            relative: rel_out,
            size: file.size,
        });
    }

    let total_bytes: u64 = entries.iter().map(|e| e.size).sum();
    let free_bytes = disk_space(&existing_dest).map(|s| s.0);
    if let Some(free) = free_bytes {
        if total_bytes.saturating_add(1024 * 1024) > free {
            return Err("目标磁盘空间不足，请更换目标目录或减少素材".into());
        }
    } else {
        warnings.push("无法获取可用空间，写入时仍会检测空间不足".into());
    }

    Ok(ArchivePlan {
        id: Uuid::new_v4().simple().to_string(),
        root: dest_path.to_string_lossy().to_string(),
        free_bytes,
        total_bytes,
        warnings,
        entries,
    })
}

pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("无法打开文件校验：{}", e))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("任务已取消".into());
        }
        let n = file.read(&mut buf).map_err(|e| format!("校验读取失败：{}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn execute_import<F>(
    plan: &ArchivePlan,
    manifests_dir: &Path,
    cancel: &AtomicBool,
    mut on_activity: F,
) -> ImportReport
where
    F: FnMut(TransferActivity),
{
    let started: DateTime<Local> = Local::now();
    let report_id = Uuid::new_v4().simple().to_string();
    let count = plan.entries.len();
    let total_bytes = plan.total_bytes;
    let mut done_bytes: u64 = 0;
    let start_instant = Instant::now();
    let mut results: Vec<ReportEntry> = Vec::with_capacity(count);

    for (idx, entry) in plan.entries.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            results.push(ReportEntry {
                source: entry.source.clone(),
                destination: entry.destination.clone(),
                size: entry.size,
                status: "cancelled".into(),
                sha256: String::new(),
                error: "任务已取消".into(),
            });
            continue;
        }

        let src_path = Path::new(&entry.source);
        let mut target_path = PathBuf::from(&entry.destination);

        if let Some(parent) = target_path.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: entry.destination.clone(),
                    size: entry.size,
                    status: "failed".into(),
                    sha256: String::new(),
                    error: format!("创建目标目录失败：{}", e),
                });
                continue;
            }
        }

        // Never silently overwrite: if target exists, verify content hash first.
        let mut skipped_hash: Option<String> = None;
        if target_path.exists() {
            let src_hash = hash_file(src_path, cancel);
            let dst_hash = hash_file(&target_path, cancel);
            match (src_hash, dst_hash) {
                (Ok(sh), Ok(dh)) if sh == dh => {
                    skipped_hash = Some(sh);
                }
                (Ok(_), Ok(_)) => {
                    let mut n = 2usize;
                    let base = target_path.clone();
                    while target_path.exists() {
                        target_path = suffixed_path(&base, n);
                        n += 1;
                    }
                }
                (Err(e), _) | (_, Err(e)) => {
                    let status = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
                    results.push(ReportEntry {
                        source: entry.source.clone(),
                        destination: target_path.to_string_lossy().to_string(),
                        size: entry.size,
                        status: status.into(),
                        sha256: String::new(),
                        error: e,
                    });
                    continue;
                }
            }
        }

        if let Some(hash) = skipped_hash {
            done_bytes = done_bytes.saturating_add(entry.size);
            on_activity(TransferActivity {
                kind: "verify".into(),
                label: "正在校验重复文件".into(),
                current: entry.relative.clone(),
                index: idx + 1,
                count,
                file_bytes: entry.size,
                file_total: entry.size,
                done_bytes,
                total_bytes,
                speed: speed_bps(done_bytes, start_instant),
                progress: ratio(done_bytes, total_bytes),
                message: Some(format!("一致，已跳过：{}", entry.relative)),
            });
            results.push(ReportEntry {
                source: entry.source.clone(),
                destination: target_path.to_string_lossy().to_string(),
                size: entry.size,
                status: "skipped".into(),
                sha256: hash,
                error: String::new(),
            });
            continue;
        }

        // Stream copy to a unique temp file in the target folder, computing source SHA-256 on the fly.
        let parent = target_path.parent().unwrap_or(Path::new("."));
        let temp_path = parent.join(format!(".cam-tmp-{}", Uuid::new_v4().simple()));

        let copy_result = (|| -> Result<String, String> {
            let mut reader = File::open(src_path).map_err(|e| format!("无法打开源文件：{}", e))?;
            let mut writer = File::create(&temp_path).map_err(|e| format!("无法创建暂存文件：{}", e))?;
            let mut src_hasher = Sha256::new();
            let mut buf = vec![0u8; 512 * 1024];
            let mut file_done: u64 = 0;
            let mut last_emit = Instant::now();

            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("任务已取消".into());
                }
                let n = reader.read(&mut buf).map_err(|e| format!("读取源文件失败：{}", e))?;
                if n == 0 {
                    break;
                }
                writer.write_all(&buf[..n]).map_err(|e| format!("写入目标失败：{}", e))?;
                src_hasher.update(&buf[..n]);
                file_done += n as u64;
                if last_emit.elapsed().as_millis() > 100 {
                    let overall = done_bytes.saturating_add(file_done);
                    on_activity(TransferActivity {
                        kind: "copy".into(),
                        label: "正在复制素材".into(),
                        current: entry.relative.clone(),
                        index: idx + 1,
                        count,
                        file_bytes: file_done,
                        file_total: entry.size,
                        done_bytes: overall,
                        total_bytes,
                        speed: speed_bps(overall, start_instant),
                        progress: ratio(overall, total_bytes),
                        message: None,
                    });
                    last_emit = Instant::now();
                }
            }
            writer.sync_all().map_err(|e| format!("刷盘失败：{}", e))?;
            drop(writer);

            // Re-read the written temp file to verify byte-for-byte SHA-256 integrity.
            on_activity(TransferActivity {
                kind: "verify".into(),
                label: "正在校验 SHA-256".into(),
                current: entry.relative.clone(),
                index: idx + 1,
                count,
                file_bytes: entry.size,
                file_total: entry.size,
                done_bytes: done_bytes.saturating_add(entry.size),
                total_bytes,
                speed: speed_bps(done_bytes.saturating_add(entry.size), start_instant),
                progress: ratio(done_bytes.saturating_add(entry.size), total_bytes),
                message: None,
            });
            let expected_hash = hex::encode(src_hasher.finalize());
            let written_hash = hash_file(&temp_path, cancel)?;
            if written_hash != expected_hash {
                return Err("SHA-256 校验不一致，已清理暂存文件".into());
            }

            // Atomically commit without overwriting; retry with suffix on concurrent creation.
            let mut commit_target = target_path.clone();
            let mut n = 2usize;
            loop {
                match publish_without_overwrite(&temp_path, &commit_target) {
                    Ok(()) => {
                        target_path = commit_target;
                        return Ok(written_hash);
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        commit_target = suffixed_path(&target_path, n);
                        n += 1;
                    }
                    Err(e) => return Err(format!("安全提交目标文件失败：{}", e)),
                }
            }
        })();

        match copy_result {
            Ok(hash) => {
                done_bytes = done_bytes.saturating_add(entry.size);
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: target_path.to_string_lossy().to_string(),
                    size: entry.size,
                    status: "success".into(),
                    sha256: hash,
                    error: String::new(),
                });
            }
            Err(err) => {
                let _ = fs::remove_file(&temp_path);
                let status = if cancel.load(Ordering::Relaxed) { "cancelled" } else { "failed" };
                results.push(ReportEntry {
                    source: entry.source.clone(),
                    destination: target_path.to_string_lossy().to_string(),
                    size: entry.size,
                    status: status.into(),
                    sha256: String::new(),
                    error: err,
                });
            }
        }
    }

    let has_failed = results.iter().any(|r| r.status == "failed");
    let has_cancelled = results.iter().any(|r| r.status == "cancelled");
    let status = if has_cancelled {
        "cancelled"
    } else if has_failed {
        "partial"
    } else {
        "completed"
    };

    let _ = fs::create_dir_all(manifests_dir);
    let manifest_path = manifests_dir.join(format!("{report_id}.json"));
    let report = ImportReport {
        id: report_id,
        status: status.into(),
        started: started.to_rfc3339(),
        finished: Local::now().to_rfc3339(),
        root: plan.root.clone(),
        engine: "dart".into(),
        manifest_path: manifest_path.to_string_lossy().to_string(),
        entries: results,
    };
    if let Ok(json) = serde_json::to_string_pretty(&report) {
        let _ = fs::write(&manifest_path, json);
    }
    report
}

fn speed_bps(done: u64, start: Instant) -> f64 {
    let secs = start.elapsed().as_secs_f64().max(0.001);
    (done as f64) / secs
}

fn ratio(done: u64, total: u64) -> f64 {
    if total == 0 {
        1.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_private_m4root_thmbnl_case_insensitively() {
        assert!(is_ignored_thumbnail_dir(Path::new("/card/PRIVATE/M4ROOT/THMBNL")));
        assert!(is_ignored_thumbnail_dir(Path::new("E:\\private\\m4root\\thmbnl\\sub")));
        assert!(!is_ignored_thumbnail_dir(Path::new("/card/PRIVATE/M4ROOT/CLIP")));
    }

    #[test]
    fn publish_without_overwrite_refuses_existing_target() {
        let dir = std::env::temp_dir().join(format!("cam-test-atomic-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tmp.bin");
        let dst = dir.join("target.bin");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"existing").unwrap();

        let err = publish_without_overwrite(&src, &dst).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&dst).unwrap(), b"existing");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_scan_plan_import_verify_and_skip_duplicate() {
        let base = std::env::temp_dir().join(format!("cam-test-e2e-{}", Uuid::new_v4().simple()));
        let src = base.join("card");
        let dst = base.join("library");
        let manifests = base.join("manifests");
        fs::create_dir_all(src.join("DCIM")).unwrap();
        fs::create_dir_all(src.join("PRIVATE/M4ROOT/THMBNL")).unwrap();
        fs::write(src.join("DCIM/IMG_0001.JPG"), b"sample-jpg-bytes").unwrap();
        fs::write(src.join("PRIVATE/M4ROOT/THMBNL/T01.JPG"), b"ignored-thumb").unwrap();

        let cancel = AtomicBool::new(false);
        let scan = scan_media(src.to_str().unwrap(), &cancel, |_| {}).unwrap();
        assert_eq!(scan.files.len(), 1);
        assert_eq!(scan.files[0].name, "IMG_0001.JPG");

        let settings = AppSettings {
            destination: dst.to_string_lossy().to_string(),
            project: "Demo".into(),
            device: "A7M4".into(),
            ..Default::default()
        };
        let plan = build_plan(&scan.root, &scan.files, &settings).unwrap();
        assert_eq!(plan.entries.len(), 1);

        let report1 = execute_import(&plan, &manifests, &cancel, |_| {});
        assert_eq!(report1.status, "completed");
        assert_eq!(report1.entries[0].status, "success");
        assert!(!report1.entries[0].sha256.is_empty());

        // Second run with identical content must skip rather than overwrite.
        let report2 = execute_import(&plan, &manifests, &cancel, |_| {});
        assert_eq!(report2.status, "completed");
        assert_eq!(report2.entries[0].status, "skipped");
        assert_eq!(report2.entries[0].sha256, report1.entries[0].sha256);

        // Source file must always remain untouched.
        assert_eq!(fs::read(src.join("DCIM/IMG_0001.JPG")).unwrap(), b"sample-jpg-bytes");

        let _ = fs::remove_dir_all(&base);
    }
}

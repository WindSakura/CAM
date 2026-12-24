mod mhl;
mod pdf;
mod xxhash64;

use crate::engine::core::strip_verbatim;
use crate::engine::models::ImportReport;
#[cfg(test)]
use crate::engine::models::ReportEntry;
use crate::engine::platform::{Directory, StagedFile};
use chrono::{DateTime, SecondsFormat, Utc};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const READ_BUFFER_BYTES: usize = 128 * 1024;

struct PreparedEntry {
    relative: String,
    path: PathBuf,
    size: u64,
    sha256: String,
}

struct ReportEntryView {
    relative: String,
    size: u64,
    status: String,
    sha256: String,
    physical: usize,
}

struct PreparedReport {
    views: Vec<ReportEntryView>,
    files: Vec<PreparedEntry>,
}

pub(super) struct HashedEntry {
    relative: String,
    size: u64,
    sha256: String,
    xxhash64: u64,
    modified: DateTime<Utc>,
}

pub fn export(report: &ImportReport, cancel: &AtomicBool) -> Result<String, String> {
    check_cancel(cancel)?;
    let root_path = validate_report(report)?;
    let prepared = prepare_entries(report)?;
    let zero_count = prepared.files.iter().filter(|entry| entry.size == 0).count();
    if zero_count == prepared.files.len() {
        return Err("报告仅包含零字节文件，MHL 1.1 XSD 要求至少一条大小大于 0 的记录，无法生成 MHL；未发布任何报告文件".into());
    }
    check_cancel(cancel)?;
    let root = Arc::new(
        Directory::open(&root_path, false)
            .map_err(|error| format!("无法安全打开报告主盘根目录：{error}"))?,
    );
    let entries = hash_entries(&root, &prepared.files, cancel)?;
    check_cancel(cancel)?;

    let generated_at = Utc::now();
    let txt = render_txt(report, &prepared.views, &entries, zero_count, generated_at)?;
    let sha_list = render_sha256_list(&entries);
    let mhl_xml = mhl::render(report, &entries, generated_at, zero_count)?;
    let pdf_bytes = render_pdf(report, &prepared.views, &entries, zero_count, generated_at)?;
    check_cancel(cancel)?;

    let contents: [(&str, Vec<u8>); 4] = [
        ("-report.txt", txt.into_bytes()),
        ("-sha256.txt", sha_list.into_bytes()),
        ("-report.mhl", mhl_xml.into_bytes()),
        ("-report.pdf", pdf_bytes),
    ];
    publish_reports(report, &root_path, root, &contents, cancel, entries.len(), zero_count)
}

fn validate_report(report: &ImportReport) -> Result<PathBuf, String> {
    if report.status != "completed" {
        return Err(format!(
            "仅已完成的导入报告可导出（当前状态：{}）",
            if report.status.is_empty() { "未知" } else { report.status.as_str() }
        ));
    }
    if report.id.is_empty()
        || report.id.len() > 80
        || !report
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err("报告编号不合法，无法生成本地输出文件名".into());
    }
    if has_control(&report.root) || report.root.trim().is_empty() {
        return Err("报告主盘根目录为空或包含非法控制字符".into());
    }
    if has_control(&report.manifest_path) {
        return Err("报告清单路径包含非法控制字符".into());
    }
    let stripped_root = strip_verbatim(Path::new(&report.root));
    let root_path = PathBuf::from(stripped_root);
    if !root_path.is_absolute() || path_parts(&root_path).is_err() {
        return Err("报告主盘根目录不是合法绝对路径".into());
    }
    let started = DateTime::parse_from_rfc3339(&report.started)
        .map_err(|error| format!("报告开始时间不合法：{error}"))?;
    let finished = DateTime::parse_from_rfc3339(&report.finished)
        .map_err(|error| format!("报告完成时间不合法：{error}"))?;
    if finished < started {
        return Err("报告完成时间早于开始时间".into());
    }
    if report.entries.is_empty() {
        return Err("报告没有文件条目，无法导出".into());
    }
    Ok(root_path)
}

fn prepare_entries(report: &ImportReport) -> Result<PreparedReport, String> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut views = Vec::with_capacity(report.entries.len());
    let mut files: Vec<PreparedEntry> = Vec::new();
    for (index, entry) in report.entries.iter().enumerate() {
        let (relative, path) = relative_under_root(&report.root, &entry.destination)
            .map_err(|error| format!("第 {} 条记录路径不合法：{error}", index + 1))?;
        if !matches!(entry.status.as_str(), "success" | "skipped") {
            return Err(format!(
                "第 {} 条记录状态不是成功或跳过，无法写入报告：{}",
                index + 1,
                if entry.status.is_empty() { "未知" } else { entry.status.as_str() }
            ));
        }
        let sha256 = normalize_sha256(&entry.sha256)
            .map_err(|error| format!("第 {} 条记录 SHA-256 不合法：{error}", index + 1))?;
        let key = comparison_key(&relative);
        let physical = match by_key.get(&key) {
            Some(&physical) => {
                let existing = &files[physical];
                if existing.size != entry.size || existing.sha256 != sha256 {
                    return Err(format!(
                        "第 {} 条记录与同一目标路径的先前记录元数据冲突（{}）：大小或 SHA-256 不一致",
                        index + 1,
                        existing.relative
                    ));
                }
                physical
            }
            None => {
                let physical = files.len();
                files.push(PreparedEntry {
                    relative: relative.clone(),
                    path,
                    size: entry.size,
                    sha256: sha256.clone(),
                });
                by_key.insert(key, physical);
                physical
            }
        };
        views.push(ReportEntryView {
            relative,
            size: entry.size,
            status: entry.status.clone(),
            sha256,
            physical,
        });
    }
    Ok(PreparedReport { views, files })
}

fn hash_entries(
    root: &Arc<Directory>,
    prepared: &[PreparedEntry],
    cancel: &AtomicBool,
) -> Result<Vec<HashedEntry>, String> {
    let mut buffer = vec![0u8; READ_BUFFER_BYTES];
    let mut hashed = Vec::with_capacity(prepared.len());
    for entry in prepared {
        check_cancel(cancel)?;
        let parent = entry.path.parent().unwrap_or(Path::new(""));
        let name = entry
            .path
            .file_name()
            .ok_or_else(|| format!("文件目标路径缺少文件名：{}", entry.relative))?;
        let directory = root
            .descend_existing(parent)
            .map_err(|error| format!("无法安全进入目标目录（{}）：{error}", entry.relative))?;
        let mut file = directory
            .read_regular(name)
            .map_err(|error| format!("目标文件不是可读取的普通文件或为链接（{}）：{error}", entry.relative))?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("读取目标文件元数据失败（{}）：{error}", entry.relative))?;
        if metadata.len() != entry.size {
            return Err(format!(
                "目标文件大小与清单不一致（{}）：清单 {} 字节，实际 {} 字节",
                entry.relative,
                entry.size,
                metadata.len()
            ));
        }
        let modified_system = metadata
            .modified()
            .map_err(|error| format!("读取目标文件修改时间失败（{}）：{error}", entry.relative))?;
        let modified: DateTime<Utc> = DateTime::<Utc>::from(modified_system);
        let mut digest = Sha256::new();
        let mut xxhash = xxhash64::XxHash64::new(0);
        let mut total = 0u64;
        loop {
            check_cancel(cancel)?;
            let read = match file.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => result.map_err(|error| format!("读取目标文件失败（{}）：{error}", entry.relative))?,
            };
            if read == 0 {
                break;
            }
            digest.update(&buffer[..read]);
            xxhash.update(&buffer[..read]);
            total = total
                .checked_add(read as u64)
                .ok_or_else(|| format!("目标文件读取字节数溢出：{}", entry.relative))?;
        }
        check_cancel(cancel)?;
        let actual_sha256 = hex::encode(digest.finalize());
        if total != entry.size {
            return Err(format!(
                "目标文件读取大小与清单不一致（{}）：清单 {} 字节，读取 {} 字节",
                entry.relative, entry.size, total
            ));
        }
        if actual_sha256 != entry.sha256 {
            return Err(format!(
                "目标文件 SHA-256 校验不一致（{}）：清单 {}，实际 {}",
                entry.relative, entry.sha256, actual_sha256
            ));
        }
        hashed.push(HashedEntry {
            relative: entry.relative.clone(),
            size: entry.size,
            sha256: actual_sha256,
            xxhash64: xxhash.finish(),
            modified,
        });
    }
    Ok(hashed)
}

fn publish_reports(
    report: &ImportReport,
    root_path: &Path,
    root: Arc<Directory>,
    contents: &[(&str, Vec<u8>); 4],
    cancel: &AtomicBool,
    physical_count: usize,
    zero_count: usize,
) -> Result<String, String> {
    let base = format!("CAM-{}", report.id);
    for attempt in 0usize..=1000 {
        check_cancel(cancel)?;
        let prefix = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{}", attempt + 1)
        };
        let names: Vec<String> = contents
            .iter()
            .map(|(suffix, _)| format!("{prefix}{suffix}"))
            .collect();
        let mut occupied = false;
        for name in &names {
            if path_occupied(&root_path.join(name))? {
                occupied = true;
                break;
            }
        }
        if occupied {
            continue;
        }
        let mut staged: Vec<(String, StagedFile, bool)> = Vec::with_capacity(contents.len());
        let mut stage_error = None;
        for (index, (_, bytes)) in contents.iter().enumerate() {
            let mut file = match StagedFile::create(Arc::clone(&root)) {
                Ok(file) => file,
                Err(error) => {
                    stage_error = Some(format!("创建报告临时文件失败：{error}"));
                    break;
                }
            };
            if let Err(error) = file
                .file_mut()
                .write_all(bytes)
                .and_then(|()| file.file_mut().sync_all())
            {
                stage_error = Some(format!("写入报告临时文件失败：{error}"));
                break;
            }
            staged.push((names[index].clone(), file, false));
        }
        if let Some(error) = stage_error {
            drop(staged);
            return Err(error);
        }
        if let Err(error) = check_cancel(cancel) {
            drop(staged);
            return Err(error);
        }
        let mut published = Vec::new();
        let mut collision = false;
        let mut failure = None;
        for (name, file, published_flag) in staged.iter_mut() {
            if let Err(error) = check_cancel(cancel) {
                failure = Some(error);
                break;
            }
            match file.publish(root_path, OsStr::new(name)) {
                Ok(()) => {
                    *published_flag = true;
                    published.push(root_path.join(name));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    collision = true;
                    break;
                }
                Err(error) => {
                    failure = Some(format!("发布报告文件失败（{name}）：{error}"));
                    break;
                }
            }
        }
        if collision {
            drop(staged);
            cleanup_published(&published);
            continue;
        }
        if let Some(error) = failure {
            drop(staged);
            cleanup_published(&published);
            return Err(error);
        }
        if let Err(error) = check_cancel(cancel) {
            drop(staged);
            cleanup_published(&published);
            return Err(error);
        }
        drop(staged);
        let mut message = format!(
            "报告已导出到 {}（前缀 {}）：{}",
            root_path.display(),
            prefix,
            names.join("、")
        );
        let success = contents_success_count(report);
        let skipped = report.entries.len().saturating_sub(success);
        let duplicate_count = report.entries.len().saturating_sub(physical_count);
        let _ = write!(
            &mut message,
            "；共 {} 条文件记录（成功 {}，跳过 {}），物理文件 {} 个",
            report.entries.len(),
            success,
            skipped,
            physical_count
        );
        if duplicate_count > 0 {
            let _ = write!(
                &mut message,
                "；{} 条重复记录与先前记录共用同一物理文件，已按物理文件去重且仅读取一次",
                duplicate_count
            );
        }
        if zero_count > 0 {
            let _ = write!(
                &mut message,
                "；{} 个物理零字节文件因 MHL 1.1 XSD 的 size 须为正整数未写入 MHL，已在 TXT/PDF 与 MHL log 中提示",
                zero_count
            );
        }
        return Ok(message);
    }
    Err("无法找到不覆盖同名文件的报告输出前缀".into())
}

fn contents_success_count(report: &ImportReport) -> usize {
    report.entries.iter().filter(|entry| entry.status == "success").count()
}


fn path_occupied(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("检查同名文件失败（{}）：{error}", path.display())),
    }
}

fn cleanup_published(paths: &[PathBuf]) {
    for path in paths {
        let _ = fs::remove_file(path);
    }
}

fn render_txt(
    report: &ImportReport,
    views: &[ReportEntryView],
    entries: &[HashedEntry],
    zero_count: usize,
    generated_at: DateTime<Utc>,
) -> Result<String, String> {
    let success = views.iter().filter(|entry| entry.status == "success").count();
    let skipped = views.len() - success;
    let total_bytes = total_bytes(entries)?;
    let duplicate_count = views.len().saturating_sub(entries.len());
    let mut out = String::new();
    out.push_str("CAM 导入报告\n");
    let _ = writeln!(&mut out, "报告编号: {}", report.id);
    let _ = writeln!(&mut out, "状态: completed（已完成）");
    let _ = writeln!(&mut out, "开始时间: {}", report.started);
    let _ = writeln!(&mut out, "完成时间: {}", report.finished);
    let _ = writeln!(&mut out, "主盘根目录: {}", report.root);
    let _ = writeln!(&mut out, "导入引擎: {}", report.engine);
    let _ = writeln!(&mut out, "原始 JSON 清单（保持不变）: {}", report.manifest_path);
    let _ = writeln!(&mut out, "导出时间（UTC）: {}", generated_at.to_rfc3339_opts(SecondsFormat::Millis, true));
    let _ = writeln!(
        &mut out,
        "文件条目总数: {}（成功 {}，跳过 {}）",
        views.len(),
        success,
        skipped
    );
    let _ = writeln!(&mut out, "物理文件数: {}", entries.len());
    let _ = writeln!(&mut out, "物理文件总大小: {} 字节", total_bytes);
    if duplicate_count > 0 {
        let _ = writeln!(
            &mut out,
            "重复目标提示: {} 条重复记录与先前记录指向同一物理文件（路径、大小与 SHA-256 一致）；该物理文件仅读取、校验一次，SHA-256 清单与 MHL 各收录一次，下列仍保留全部条目。",
            duplicate_count
        );
    }
    if zero_count > 0 {
        let _ = writeln!(
            &mut out,
            "零字节提示: {} 个零字节物理文件仍列入 TXT、SHA-256 与 PDF；因 MHL 1.1 XSD 的 size 要求为正整数，未写入 MHL。",
            zero_count
        );
    }
    out.push_str("说明: 每个物理文件仅从报告主盘根目录顺序读取一次，同时计算 SHA-256 与 xxHash64（seed 0）；MHL 使用 xxhash64be 的 16 位小写十六进制大端表示。未访问原卡。\n");
    out.push_str("\n文件清单:\n");
    for (index, view) in views.iter().enumerate() {
        let entry = &entries[view.physical];
        let _ = writeln!(&mut out, "[{}] {}", index + 1, view.relative);
        let _ = writeln!(&mut out, "    状态: {}  大小: {} 字节", view.status, view.size);
        let _ = writeln!(&mut out, "    SHA-256: {}", view.sha256);
        let _ = writeln!(&mut out, "    xxHash64BE: {:016x}", entry.xxhash64);
        if view.size == 0 {
            out.push_str("    提示: 零字节文件，因 MHL 1.1 XSD 的 size 要求为正整数，未写入 MHL。\n");
        }
    }
    Ok(out)
}

fn render_sha256_list(entries: &[HashedEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        out.push_str(&entry.sha256);
        out.push_str("  ");
        out.push_str(&entry.relative);
        out.push('\n');
    }
    out
}

fn render_pdf(
    report: &ImportReport,
    views: &[ReportEntryView],
    entries: &[HashedEntry],
    zero_count: usize,
    generated_at: DateTime<Utc>,
) -> Result<Vec<u8>, String> {
    let success = views.iter().filter(|entry| entry.status == "success").count();
    let skipped = views.len() - success;
    let total_bytes = total_bytes(entries)?;
    let duplicate_count = views.len().saturating_sub(entries.len());
    let mut lines = vec![
        pdf::Line { text: "CAM 导入报告".into(), size: 16.0 },
        pdf::Line { text: format!("报告编号: {}", report.id), size: 9.0 },
        pdf::Line { text: "状态: completed（已完成）".into(), size: 9.0 },
        pdf::Line { text: format!("开始时间: {}", report.started), size: 9.0 },
        pdf::Line { text: format!("完成时间: {}", report.finished), size: 9.0 },
        pdf::Line { text: format!("主盘根目录: {}", report.root), size: 9.0 },
        pdf::Line { text: format!("导入引擎: {}", report.engine), size: 9.0 },
        pdf::Line { text: format!("原始 JSON 清单（保持不变）: {}", report.manifest_path), size: 9.0 },
        pdf::Line {
            text: format!("导出时间（UTC）: {}", generated_at.to_rfc3339_opts(SecondsFormat::Millis, true)),
            size: 9.0,
        },
        pdf::Line {
            text: format!(
                "文件条目总数: {}（成功 {}，跳过 {}）  物理文件数: {}",
                views.len(),
                success,
                skipped,
                entries.len()
            ),
            size: 9.0,
        },
        pdf::Line { text: format!("物理文件总大小: {} 字节", total_bytes), size: 9.0 },
    ];
    if duplicate_count > 0 {
        lines.push(pdf::Line {
            text: format!(
                "重复目标提示: {} 条重复记录与先前记录指向同一物理文件（路径、大小与 SHA-256 一致）；该物理文件仅读取、校验一次，SHA-256 清单与 MHL 各收录一次，下列仍保留全部条目。",
                duplicate_count
            ),
            size: 9.0,
        });
    }
    if zero_count > 0 {
        lines.push(pdf::Line {
            text: format!(
                "零字节提示: {} 个零字节物理文件仍列入 TXT、SHA-256 与 PDF；因 MHL 1.1 XSD 的 size 要求为正整数，未写入 MHL。",
                zero_count
            ),
            size: 9.0,
        });
    }
    lines.push(pdf::Line {
        text: "说明: 每个物理文件仅从报告主盘根目录顺序读取一次，同时计算 SHA-256 与 xxHash64（seed 0）；MHL 使用 xxhash64be 的 16 位小写十六进制大端表示。未访问原卡。".into(),
        size: 9.0,
    });
    lines.push(pdf::Line { text: String::new(), size: 9.0 });
    lines.push(pdf::Line { text: "文件清单:".into(), size: 11.0 });
    for (index, view) in views.iter().enumerate() {
        let entry = &entries[view.physical];
        lines.push(pdf::Line { text: format!("[{}] {}", index + 1, view.relative), size: 9.0 });
        lines.push(pdf::Line {
            text: format!("  状态: {}  大小: {} 字节", view.status, view.size),
            size: 9.0,
        });
        lines.push(pdf::Line { text: format!("  SHA-256: {}", view.sha256), size: 9.0 });
        lines.push(pdf::Line { text: format!("  xxHash64BE: {:016x}", entry.xxhash64), size: 9.0 });
        if view.size == 0 {
            lines.push(pdf::Line {
                text: "  提示: 零字节文件，因 MHL 1.1 XSD 的 size 要求为正整数，未写入 MHL。".into(),
                size: 9.0,
            });
        }
    }
    pdf::render(&lines)
}

fn total_bytes(entries: &[HashedEntry]) -> Result<u64, String> {
    let mut total = 0u64;
    for entry in entries {
        total = total
            .checked_add(entry.size)
            .ok_or_else(|| "报告条目总大小溢出".to_string())?;
    }
    Ok(total)
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("报告导出已取消".into());
    }
    Ok(())
}

fn normalize_sha256(value: &str) -> Result<String, String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("应为 64 位十六进制字符串".into());
    }
    Ok(value.to_ascii_lowercase())
}

fn has_control(value: &str) -> bool {
    value.chars().any(|character| character < ' ' || character == '\u{7f}')
}

#[derive(Clone)]
enum PathPart {
    Prefix(String),
    Root,
    Normal(String),
}

fn fold(value: &str) -> String {
    #[cfg(any(windows, target_os = "macos"))]
    {
        value.to_lowercase()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        value.to_string()
    }
}

fn comparison_key(value: &str) -> String {
    fold(value)
}

fn path_parts(path: &Path) -> Result<Vec<PathPart>, String> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                parts.push(PathPart::Prefix(prefix.as_os_str().to_string_lossy().into_owned()));
            }
            Component::RootDir => parts.push(PathPart::Root),
            Component::CurDir => return Err("路径包含当前目录段".into()),
            Component::ParentDir => return Err("路径包含上级目录段".into()),
            Component::Normal(name) => {
                let text = name
                    .to_str()
                    .ok_or_else(|| "路径包含非 UTF-8 文件名".to_string())?;
                validate_segment(text)?;
                parts.push(PathPart::Normal(text.to_string()));
            }
        }
    }
    Ok(parts)
}

fn validate_segment(text: &str) -> Result<(), String> {
    if text.is_empty() || text == "." || text == ".." || has_control(text) {
        return Err("路径段为空、为相对跳转或包含控制字符".into());
    }
    #[cfg(windows)]
    {
        if text.contains(':') || text.ends_with('.') || text.ends_with(' ') {
            return Err(format!("路径段在 Windows 上不合法：{text}"));
        }
        let stem = text.split('.').next().unwrap_or("").to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL"
                | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
                | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
        ) {
            return Err(format!("路径段是 Windows 保留设备名：{text}"));
        }
    }
    Ok(())
}

fn part_matches(left: &PathPart, right: &PathPart) -> bool {
    match (left, right) {
        (PathPart::Root, PathPart::Root) => true,
        (PathPart::Prefix(left), PathPart::Prefix(right)) => fold(left) == fold(right),
        (PathPart::Normal(left), PathPart::Normal(right)) => fold(left) == fold(right),
        _ => false,
    }
}

fn relative_under_root(root: &str, destination: &str) -> Result<(String, PathBuf), String> {
    if root.trim().is_empty() || destination.trim().is_empty() {
        return Err("根目录或目标路径为空".into());
    }
    if has_control(root) || has_control(destination) {
        return Err("路径包含控制字符".into());
    }
    let root_stripped = strip_verbatim(Path::new(root));
    let destination_stripped = strip_verbatim(Path::new(destination));
    let root_path = Path::new(&root_stripped);
    let destination_path = Path::new(&destination_stripped);
    if !root_path.is_absolute() || !destination_path.is_absolute() {
        return Err("根目录与目标路径都必须是绝对路径".into());
    }
    let root_parts = path_parts(root_path)?;
    let destination_parts = path_parts(destination_path)?;
    if root_parts.len() >= destination_parts.len() {
        return Err("目标路径位于根目录本身或超出根目录".into());
    }
    for (root_part, destination_part) in root_parts.iter().zip(destination_parts.iter()) {
        if !part_matches(root_part, destination_part) {
            return Err("目标路径超出报告主盘根目录".into());
        }
    }
    let mut relative_parts = Vec::new();
    let mut relative_path = PathBuf::new();
    for part in &destination_parts[root_parts.len()..] {
        match part {
            PathPart::Normal(name) => {
                relative_parts.push(name.clone());
                relative_path.push(name);
            }
            _ => return Err("目标路径超出报告主盘根目录".into()),
        }
    }
    if relative_parts.is_empty() {
        return Err("目标路径缺少相对文件名".into());
    }
    Ok((relative_parts.join("/"), relative_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use uuid::Uuid;

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "cam-reports-{label}-{}-{}",
                std::process::id(),
                Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn join_rel(root: &Path, relative: &str) -> PathBuf {
        let mut path = root.to_path_buf();
        for part in relative.split('/') {
            path.push(part);
        }
        path
    }

    fn write_file(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn sha256(data: &[u8]) -> String {
        hex::encode(Sha256::digest(data))
    }

    fn entry(source: &str, destination: String, data: &[u8]) -> ReportEntry {
        ReportEntry {
            source: source.into(),
            destination,
            size: data.len() as u64,
            status: "success".into(),
            sha256: sha256(data),
            error: String::new(),
        }
    }

    fn base_report(root: &Path, id: &str, manifest: &Path, entries: Vec<ReportEntry>) -> ImportReport {
        let started = DateTime::parse_from_rfc3339("2026-12-16T10:00:00.000000000+08:00").unwrap();
        let finished = started + chrono::Duration::seconds(2);
        ImportReport {
            id: id.into(),
            status: "completed".into(),
            started: started.to_rfc3339(),
            finished: finished.to_rfc3339(),
            root: root.to_string_lossy().into_owned(),
            engine: "dart".into(),
            manifest_path: manifest.to_string_lossy().into_owned(),
            entries,
        }
    }

    fn assert_no_report_outputs(root: &Path) {
        for item in fs::read_dir(root).unwrap() {
            let name = item.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with("CAM-") && !name.starts_with(".cam-tmp-"),
                "unexpected report output left behind: {name}"
            );
        }
    }

    fn report_files(root: &Path, prefix: &str) -> Vec<String> {
        ["-report.txt", "-sha256.txt", "-report.mhl", "-report.pdf"]
            .iter()
            .map(|suffix| root.join(format!("{prefix}{suffix}")).to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn exports_real_files_with_known_xxhash_vectors_chinese_xml_and_pagination() {
        let temp = TempRoot::new("e2e");
        let root = temp.path.join("library");
        fs::create_dir_all(&root).unwrap();
        let manifest = temp.path.join("manifest.json");
        fs::write(&manifest, br#"{"unchanged":true}"#).unwrap();
        let s63 = b"Call me Ishmael. Some years ago--never mind how long precisely-";
        let large = vec![0x5au8; READ_BUFFER_BYTES * 2 + 17];
        let mut files: Vec<(String, Vec<u8>)> = vec![
            ("中文目录/第一 & '步'.bin".into(), b"a".to_vec()),
            ("中文目录/abc.bin".into(), b"abc".to_vec()),
            ("中文目录/白鲸.txt".into(), s63.to_vec()),
            ("零字节.bin".into(), Vec::new()),
            ("跨块.bin".into(), large.clone()),
        ];
        for index in 0..70 {
            files.push((
                format!("分页目录/第{index:02}_条 & 长路径文件名称_用于确认分页和中文路径可读.txt"),
                format!("第{index}条内容").into_bytes(),
            ));
        }
        let mut entries = Vec::new();
        for (relative, data) in &files {
            let path = join_rel(&root, relative);
            write_file(&path, data);
            let destination = path.to_string_lossy().into_owned();
            let source = temp.path.join("card-does-not-exist").join("source.bin");
            entries.push(entry(&source.to_string_lossy(), destination, data));
        }
        let report = base_report(&root, "abc123", &manifest, entries);
        let cancel = AtomicBool::new(false);
        let message = export(&report, &cancel).expect("export should succeed");
        assert!(message.contains(&root.to_string_lossy().into_owned()));
        assert!(message.contains("CAM-abc123"));
        assert!(message.contains("零字节"));
        assert_eq!(fs::read(&manifest).unwrap(), br#"{"unchanged":true}"#);
        let prefix = "CAM-abc123";
        for file in report_files(&root, prefix) {
            assert!(Path::new(&file).is_file(), "missing {file}");
        }
        let names: Vec<_> = fs::read_dir(&root).unwrap().map(|item| item.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(!names.iter().any(|name| name.starts_with(".cam-tmp-")));

        let txt = fs::read_to_string(root.join(format!("{prefix}-report.txt"))).unwrap();
        assert!(txt.contains("中文目录/第一 & '步'.bin"));
        assert!(txt.contains("原始 JSON 清单（保持不变）"));
        assert!(txt.contains("零字节提示"));
        assert!(txt.contains("未访问原卡"));

        let sha_list = fs::read_to_string(root.join(format!("{prefix}-sha256.txt"))).unwrap();
        assert_eq!(sha_list.lines().count(), files.len());
        assert!(sha_list.contains(&format!("{}  零字节.bin", sha256(b""))));
        assert!(sha_list.contains(&format!("{}  中文目录/第一 & '步'.bin", sha256(b"a"))));
        assert!(sha_list.contains(&format!("{}  跨块.bin", sha256(&large))));

        let mhl = fs::read_to_string(root.join(format!("{prefix}-report.mhl"))).unwrap();
        assert!(mhl.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<hashlist version=\"1.1\">\n"));
        assert!(mhl.contains("<file>中文目录/第一 &amp; &apos;步&apos;.bin</file>"));
        assert!(mhl.contains("<xxhash64be>d24ec4f1a98c6e5b</xxhash64be>"));
        assert!(mhl.contains("<xxhash64be>44bc2cf5ad770999</xxhash64be>"));
        assert!(mhl.contains("<xxhash64be>02a2e85470d6fd96</xxhash64be>"));
        assert!(mhl.contains("<log>零字节文件因 MediaHashList 1.1 XSD 的 size 要求为正整数未列入本清单：1 个"));
        assert!(!mhl.contains("<file>零字节.bin</file>"));
        let file_pos = mhl.find("<file>中文目录/abc.bin</file>").unwrap();
        let size_pos = mhl.find("<size>3</size>").unwrap();
        let modified_pos = mhl[file_pos..].find("<lastmodificationdate>").unwrap() + file_pos;
        let xx_pos = mhl[file_pos..].find("<xxhash64be>").unwrap() + file_pos;
        let hash_date_pos = mhl[file_pos..].find("<hashdate>").unwrap() + file_pos;
        assert!(size_pos > file_pos && modified_pos > size_pos && xx_pos > modified_pos && hash_date_pos > xx_pos);
        let creator_pos = mhl.find("<creatorinfo>").unwrap();
        let username_pos = mhl.find("<username>").unwrap();
        let hostname_pos = mhl.find("<hostname>").unwrap();
        let tool_pos = mhl.find("<tool>").unwrap();
        let source_pos = mhl.find("<source>").unwrap();
        let start_pos = mhl.find("<startdate>").unwrap();
        let finish_pos = mhl.find("<finishdate>").unwrap();
        let log_pos = mhl.find("<log>").unwrap();
        assert!(creator_pos < username_pos && username_pos < hostname_pos && hostname_pos < tool_pos
            && tool_pos < source_pos && source_pos < start_pos && start_pos < finish_pos && finish_pos < log_pos);

        let pdf = fs::read(root.join(format!("{prefix}-report.pdf"))).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let pdf_text = String::from_utf8_lossy(&pdf);
        let page_count: usize = pdf_text
            .split("/Count ")
            .nth(1)
            .and_then(|tail| tail.split_whitespace().next())
            .and_then(|value| value.parse().ok())
            .unwrap();
        assert!(page_count >= 2, "page_count={page_count}");
        assert_eq!(pdf_text.matches("/Type /Page ").count(), page_count);
        assert!(pdf_text.contains("/Subtype /Type0"));
        assert!(pdf_text.contains("/Encoding /UniGB-UCS2-H"));
        assert!(pdf_text.contains("/ToUnicode 7 0 R"));
        let zero_hex: String = "零字节".encode_utf16().map(|unit| format!("{unit:04X}")).collect();
        assert!(pdf_text.contains(&zero_hex));
        for page in 1..=page_count {
            let footer = format!("第 {} / {} 页", page, page_count);
            let hex: String = footer.encode_utf16().map(|unit| format!("{unit:04X}")).collect();
            assert!(pdf_text.contains(&hex), "missing footer page {page}");
        }
    }

    #[test]
    fn multiple_sources_skipped_to_same_numbered_copy_deduplicate_physical_file() {
        let temp = TempRoot::new("duplicate-target");
        let root = temp.path.join("library");
        fs::create_dir_all(&root).unwrap();
        let manifest = temp.path.join("manifest.json");
        fs::write(&manifest, br#"{"unchanged":true}"#).unwrap();
        let shared_rel = "原档案/2026-12-16/DSC0001_2.JPG";
        let unique_rel = "原档案/2026-12-16/DSC0002.JPG";
        let shared_data = b"same existing numbered copy bytes";
        let unique_data = b"unique copied file";
        let shared_path = join_rel(&root, shared_rel);
        let unique_path = join_rel(&root, unique_rel);
        write_file(&shared_path, shared_data);
        write_file(&unique_path, unique_data);
        let shared_sha = sha256(shared_data);
        let unique_sha = sha256(unique_data);
        let shared_dest = shared_path.to_string_lossy().into_owned();
        let unique_dest = unique_path.to_string_lossy().into_owned();
        let skipped_entry = |source: &str| ReportEntry {
            source: source.into(),
            destination: shared_dest.clone(),
            size: shared_data.len() as u64,
            status: "skipped".into(),
            sha256: shared_sha.clone(),
            error: String::new(),
        };
        let mut entries = vec![
            skipped_entry(r"D:\cardA\DCIM\DSC0001.JPG"),
            skipped_entry(r"D:\cardB\DCIM\DSC0001.JPG"),
            skipped_entry(r"D:\cardC\DCIM\DSC0001.JPG"),
        ];
        let success_entry = entry(r"D:\cardD\DCIM\DSC0002.JPG", unique_dest, unique_data);
        entries.push(success_entry);
        let report = base_report(&root, "dup123", &manifest, entries);
        let cancel = AtomicBool::new(false);

        let mut conflict_sha = report.clone();
        let mut second = report.entries[0].clone();
        second.sha256 = "00".repeat(32);
        conflict_sha.entries.push(second);
        let error = export(&conflict_sha, &cancel).unwrap_err();
        assert!(error.contains("冲突"), "{error}");
        assert_no_report_outputs(&root);

        let mut conflict_size = report.clone();
        let mut second = report.entries[0].clone();
        second.size += 1;
        conflict_size.entries.push(second);
        let error = export(&conflict_size, &cancel).unwrap_err();
        assert!(error.contains("冲突"), "{error}");
        assert_no_report_outputs(&root);

        let message = export(&report, &cancel).expect("duplicate skipped targets should export");
        assert!(message.contains("物理文件 2 个"), "{message}");
        assert!(message.contains("2 条重复记录"), "{message}");
        assert_eq!(fs::read(&manifest).unwrap(), br#"{"unchanged":true}"#);
        assert_eq!(fs::read(&shared_path).unwrap(), shared_data);
        assert_eq!(fs::read(&unique_path).unwrap(), unique_data);
        let prefix = "CAM-dup123";
        for file in report_files(&root, prefix) {
            assert!(Path::new(&file).is_file(), "missing {file}");
        }

        let txt = fs::read_to_string(root.join(format!("{prefix}-report.txt"))).unwrap();
        assert!(txt.contains("文件条目总数: 4（成功 1，跳过 3）"), "{txt}");
        assert!(txt.contains("物理文件数: 2"), "{txt}");
        assert!(txt.contains("重复目标提示: 2 条重复记录"), "{txt}");
        assert_eq!(txt.matches(shared_rel).count(), 3, "{txt}");
        assert_eq!(txt.matches("状态: skipped").count(), 3, "{txt}");
        assert_eq!(txt.matches("状态: success").count(), 1, "{txt}");

        let sha_list = fs::read_to_string(root.join(format!("{prefix}-sha256.txt"))).unwrap();
        let sha_lines: Vec<_> = sha_list.lines().collect();
        assert_eq!(sha_lines, vec![
            format!("{shared_sha}  {shared_rel}"),
            format!("{unique_sha}  {unique_rel}"),
        ]);

        let mhl = fs::read_to_string(root.join(format!("{prefix}-report.mhl"))).unwrap();
        assert_eq!(mhl.matches("<hash>").count(), 2, "{mhl}");
        assert_eq!(mhl.matches(&format!("<file>{shared_rel}</file>")).count(), 1, "{mhl}");
        assert!(mhl.contains(&format!("<file>{unique_rel}</file>")));

        let pdf = fs::read(root.join(format!("{prefix}-report.pdf"))).unwrap();
        let pdf_text = String::from_utf8_lossy(&pdf);
        let utf16_hex = |text: &str| -> String {
            text.encode_utf16().map(|unit| format!("{unit:04X}")).collect()
        };
        assert!(pdf_text.contains(&utf16_hex("文件条目总数: 4（成功 1，跳过 3）  物理文件数: 2")));
        assert!(pdf_text.contains(&utf16_hex("重复目标提示: 2 条重复记录")));

        let mut skip_only = report.clone();
        skip_only.id = "dupSkip".into();
        skip_only.entries.truncate(3);
        let message = export(&skip_only, &cancel).expect("all-skipped duplicate report should export");
        assert!(message.contains("物理文件 1 个"), "{message}");
        assert!(message.contains("共 3 条文件记录（成功 0，跳过 3）"), "{message}");
        let skip_sha = fs::read_to_string(root.join("CAM-dupSkip-sha256.txt")).unwrap();
        assert_eq!(skip_sha, format!("{shared_sha}  {shared_rel}\n"));
        let skip_txt = fs::read_to_string(root.join("CAM-dupSkip-report.txt")).unwrap();
        assert!(skip_txt.contains("文件条目总数: 3（成功 0，跳过 3）"));
        assert!(skip_txt.contains("物理文件数: 1"));
        let skip_mhl = fs::read_to_string(root.join("CAM-dupSkip-report.mhl")).unwrap();
        assert_eq!(skip_mhl.matches("<hash>").count(), 1);
    }

    fn make_simple(temp: &TempRoot, content: &[u8]) -> (PathBuf, ImportReport) {
        let root = temp.path.join("library");
        fs::create_dir_all(&root).unwrap();
        let relative = "简单文件.bin";
        write_file(&join_rel(&root, relative), content);
        let destination = join_rel(&root, relative).to_string_lossy().into_owned();
        let manifest = temp.path.join("manifest.json");
        fs::write(&manifest, b"{\"id\":\"keep\"}").unwrap();
        let report = base_report(
            &root,
            "valid-id_1",
            &manifest,
            vec![entry("Z:/card/never.bin", destination, content)],
        );
        (root, report)
    }

    #[test]
    fn validation_failures_publish_nothing() {
        let temp = TempRoot::new("invalid");
        let (root, report) = make_simple(&temp, b"abc");
        let cancel = AtomicBool::new(false);

        let mut unfinished = report.clone();
        unfinished.status = "partial".into();
        assert!(export(&unfinished, &cancel).unwrap_err().contains("仅已完成"));
        assert_no_report_outputs(&root);

        let mut failed_entry = report.clone();
        failed_entry.entries[0].status = "failed".into();
        assert!(export(&failed_entry, &cancel).unwrap_err().contains("状态"));
        assert_no_report_outputs(&root);

        let mut bad_sha = report.clone();
        bad_sha.entries[0].sha256 = "00".repeat(32);
        let error = export(&bad_sha, &cancel).unwrap_err();
        assert!(error.contains("SHA-256"), "{error}");
        assert_no_report_outputs(&root);

        let mut bad_size = report.clone();
        bad_size.entries[0].size = 99;
        assert!(export(&bad_size, &cancel).unwrap_err().contains("大小"));
        assert_no_report_outputs(&root);

        let mut bad_hash = report.clone();
        bad_hash.entries[0].sha256 = "not-hex".into();
        assert!(export(&bad_hash, &cancel).unwrap_err().contains("SHA-256"));
        assert_no_report_outputs(&root);

        let mut escape = report.clone();
        escape.entries[0].destination = temp.path.join("outside.bin").to_string_lossy().into_owned();
        assert!(export(&escape, &cancel).unwrap_err().contains("超出"));
        assert_no_report_outputs(&root);

        let mut upward = report.clone();
        upward.entries[0].destination = root.join("..").join("outside.bin").to_string_lossy().into_owned();
        let error = export(&upward, &cancel).unwrap_err();
        assert!(error.contains("上级") || error.contains("超出"), "{error}");
        assert_no_report_outputs(&root);

        let mut bad_id = report.clone();
        bad_id.id = "../evil".into();
        assert!(export(&bad_id, &cancel).unwrap_err().contains("报告编号"));
        assert_no_report_outputs(&root);

        let mut bad_root = report.clone();
        bad_root.root = "relative/root".into();
        assert!(export(&bad_root, &cancel).unwrap_err().contains("绝对路径"));
        assert_no_report_outputs(&root);

        let mut bad_time = report.clone();
        bad_time.started = "not-a-date".into();
        assert!(export(&bad_time, &cancel).unwrap_err().contains("时间"));
        assert_no_report_outputs(&root);

        let mut conflict_sha = report.clone();
        let mut second = conflict_sha.entries[0].clone();
        second.sha256 = "00".repeat(32);
        conflict_sha.entries.push(second);
        let error = export(&conflict_sha, &cancel).unwrap_err();
        assert!(error.contains("冲突"), "{error}");
        assert_no_report_outputs(&root);

        let mut conflict_size = report.clone();
        let mut second = conflict_size.entries[0].clone();
        second.size += 1;
        conflict_size.entries.push(second);
        let error = export(&conflict_size, &cancel).unwrap_err();
        assert!(error.contains("冲突"), "{error}");
        assert_no_report_outputs(&root);

        let cancelled = AtomicBool::new(true);
        let error = export(&report, &cancelled).unwrap_err();
        assert!(error.contains("取消"), "{error}");
        assert_no_report_outputs(&root);
    }

    #[test]
    fn zero_byte_only_report_is_rejected_without_publishing() {
        let temp = TempRoot::new("zero");
        let (root, report) = make_simple(&temp, b"");
        let cancel = AtomicBool::new(false);
        let error = export(&report, &cancel).unwrap_err();
        assert!(error.contains("零字节"), "{error}");
        assert!(error.contains("MHL"), "{error}");
        assert_no_report_outputs(&root);
    }

    #[test]
    fn existing_same_name_files_are_preserved_and_new_prefix_is_used() {
        let temp = TempRoot::new("preserve");
        let (root, report) = make_simple(&temp, b"abc");
        let cancel = AtomicBool::new(false);
        let base = "CAM-valid-id_1";
        fs::write(root.join(format!("{base}-report.txt")), b"keep-existing").unwrap();
        let message = export(&report, &cancel).expect("export");
        assert!(message.contains(&format!("{base}-2")), "{message}");
        assert_eq!(fs::read(root.join(format!("{base}-report.txt"))).unwrap(), b"keep-existing");
        for suffix in ["-report.txt", "-sha256.txt", "-report.mhl", "-report.pdf"] {
            assert!(root.join(format!("{base}-2{suffix}")).is_file());
        }
        let first_sha = fs::read(root.join(format!("{base}-2-sha256.txt"))).unwrap();
        let message2 = export(&report, &cancel).expect("second export");
        assert!(message2.contains(&format!("{base}-3")), "{message2}");
        assert_eq!(fs::read(root.join(format!("{base}-2-sha256.txt"))).unwrap(), first_sha);
        for suffix in ["-report.txt", "-sha256.txt", "-report.mhl", "-report.pdf"] {
            assert!(root.join(format!("{base}-3{suffix}")).is_file());
        }
        assert_eq!(fs::read(root.join(format!("{base}-report.txt"))).unwrap(), b"keep-existing");
        assert_eq!(fs::read(join_rel(&root, "简单文件.bin")).unwrap(), b"abc");
    }

    #[test]
    fn links_and_junctions_are_rejected_without_publishing() {
        let temp = TempRoot::new("links");
        let (root, report) = make_simple(&temp, b"abc");
        let cancel = AtomicBool::new(false);
        let outside = temp.path.join("outside");
        fs::create_dir_all(&outside).unwrap();
        write_file(&outside.join("secret.bin"), b"abc");
        let link = root.join("linked-dir");
        crate::engine::platform::test_directory_link(&outside, &link);
        let mut linked_entry = report.clone();
        linked_entry.entries[0].destination = link.join("secret.bin").to_string_lossy().into_owned();
        let error = export(&linked_entry, &cancel).unwrap_err();
        assert!(error.contains("目录") || error.contains("链接"), "{error}");
        assert_no_report_outputs(&root);
        remove_directory_link(&link);

        let root_link = temp.path.join("root-link");
        crate::engine::platform::test_directory_link(&root, &root_link);
        let mut linked_root = report.clone();
        linked_root.root = root_link.to_string_lossy().into_owned();
        assert!(export(&linked_root, &cancel).is_err());
        remove_directory_link(&root_link);
        assert_no_report_outputs(&root);
    }

    #[cfg(windows)]
    fn remove_directory_link(path: &Path) {
        fs::remove_dir(path).unwrap();
    }

    #[cfg(unix)]
    fn remove_directory_link(path: &Path) {
        fs::remove_file(path).unwrap();
    }

}

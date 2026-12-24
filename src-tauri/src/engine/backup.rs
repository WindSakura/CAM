use crate::engine::core::{comparison_path, nearest_existing_dir};
use crate::engine::models::{ImportReport, TransferActivity};
use crate::engine::platform::{
    advise_uncached_read, disk_space, metadata_is_symlink_or_reparse, Directory, FileIdentity,
    StagedFile,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const COPY_BUFFER_BYTES: usize = 1024 * 1024;
const SPACE_MARGIN: u64 = 1024 * 1024;

struct BackupEntry {
    parent: PathBuf,
    file_name: String,
    display: String,
    size: u64,
    sha256: String,
}

struct DirectoryIndex {
    directory: Arc<Directory>,
    path: PathBuf,
    names: HashMap<String, OsString>,
    variants: HashMap<String, BTreeMap<usize, OsString>>,
    batch_created: HashSet<String>,
}

impl DirectoryIndex {
    fn candidates(&self, base: &str) -> Vec<(usize, OsString)> {
        let key = filename_key(base);
        let mut found = Vec::new();
        if let Some(name) = self.names.get(&key) {
            found.push((1usize, name.clone()));
        }
        if let Some(variants) = self.variants.get(&key) {
            for (ordinal, name) in variants {
                found.push((*ordinal, name.clone()));
            }
        }
        found.sort_by_key(|(ordinal, _)| *ordinal);
        found
    }

    fn has_name(&self, key: &str) -> bool {
        self.names.contains_key(key)
    }

    fn record_name(&mut self, name: &str) {
        let key = filename_key(name);
        self.names.entry(key).or_insert_with(|| OsString::from(name));
        if let Some((base_key, ordinal)) = parse_variant(name) {
            self.variants.entry(base_key).or_default().insert(ordinal, OsString::from(name));
        }
    }

    fn mark_created(&mut self, name: &str) {
        self.record_name(name);
        self.batch_created.insert(filename_key(name));
    }

    fn is_batch_created(&self, key: &str) -> bool {
        self.batch_created.contains(key)
    }
}

struct BatchReservations {
    owners: HashMap<PathBuf, HashMap<String, Vec<usize>>>,
}

impl BatchReservations {
    fn new(entries: &[BackupEntry]) -> Self {
        let mut owners: HashMap<PathBuf, HashMap<String, Vec<usize>>> = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            owners.entry(entry.parent.clone()).or_default()
                .entry(filename_key(&entry.file_name)).or_default().push(index);
        }
        Self { owners }
    }

    fn reserved_by_other(&self, parent: &Path, name_key: &str, current: usize) -> bool {
        self.owners.get(parent).and_then(|names| names.get(name_key))
            .is_some_and(|indices| indices.iter().any(|&owner| owner != current))
    }
}

struct Prepared {
    root: PathBuf,
    destination: PathBuf,
    entries: Vec<BackupEntry>,
    total_bytes: u64,
}

enum Fail {
    Cancelled,
    Message(String),
}

impl Fail {
    fn message(message: impl Into<String>) -> Self {
        Fail::Message(message.into())
    }
}

struct BackupProgress<F: FnMut(TransferActivity)> {
    send: F,
    last_emit: Option<Instant>,
    started: Instant,
    base_done: u64,
    total: u64,
    count: usize,
}

impl<F: FnMut(TransferActivity)> BackupProgress<F> {
    fn emit(&mut self, label: &str, current: &str, index: usize, file_bytes: u64, file_total: u64,
        message: Option<String>, force: bool) {
        if !force && self.last_emit.is_some_and(|last| last.elapsed() < Duration::from_millis(100)) {
            return;
        }
        self.last_emit = Some(Instant::now());
        let done = self.base_done.saturating_add(file_bytes).min(self.total);
        let elapsed = self.started.elapsed().as_secs_f64();
        let speed = if elapsed > 0.0 { done as f64 / elapsed } else { 0.0 };
        let progress = if self.total == 0 { 1.0 } else { (done as f64 / self.total as f64).min(1.0) };
        (self.send)(TransferActivity {
            kind: "backup".into(),
            operation_id: 0,
            label: label.into(),
            current: current.into(),
            index,
            count: self.count,
            file_bytes,
            file_total,
            done_bytes: done,
            total_bytes: self.total,
            speed,
            progress,
            message,
        });
    }
}

pub fn run<F: FnMut(TransferActivity)>(
    report: &ImportReport,
    destination: &str,
    cancel: &AtomicBool,
    on_activity: F,
) -> Result<String, String> {
    run_with_space_probe(report, destination, cancel, on_activity, |path| {
        disk_space(path).map(|space| space.0)
    })
}

fn run_with_space_probe<F: FnMut(TransferActivity), S: Fn(&Path) -> Option<u64>>(
    report: &ImportReport,
    destination: &str,
    cancel: &AtomicBool,
    on_activity: F,
    free_space: S,
) -> Result<String, String> {
    let prepared = validate(report, destination, cancel).map_err(|fail| finish_failure(fail, 0, 0))?;
    let dest_display = prepared.destination.to_string_lossy().into_owned();
    let mut progress = BackupProgress {
        send: on_activity,
        last_emit: None,
        started: Instant::now(),
        base_done: 0,
        total: prepared.total_bytes,
        count: prepared.entries.len(),
    };
    progress.emit("正在准备备份", "", 0, 0, 0, None, true);
    let source_root = Arc::new(Directory::open(&prepared.root, false)
        .map_err(|error| format!("无法打开主素材库：{}（{error}）", prepared.root.display()))?);
    for entry in &prepared.entries {
        if let Err(fail) = check_cancel(cancel) {
            return Err(finish_failure(fail, 0, 0));
        }
        let (file, size) = open_source(&source_root, entry).map_err(|fail| finish_failure(fail, 0, 0))?;
        drop(file);
        if size != entry.size {
            return Err(format!(
                "主盘文件大小已变化，已拒绝备份：{}（记录 {} 字节，当前 {} 字节）",
                entry.display, entry.size, size
            ));
        }
    }
    let destination_root = Arc::new(Directory::open(&prepared.destination, true)
        .map_err(|error| format!("无法创建备份目标目录：{}（{error}）", prepared.destination.display()))?);
    let reservations = BatchReservations::new(&prepared.entries);
    let mut directory_indexes: HashMap<PathBuf, DirectoryIndex> = HashMap::new();
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    let mut copied = 0usize;
    let mut skipped = 0usize;
    for (index, entry) in prepared.entries.iter().enumerate() {
        if let Err(fail) = check_cancel(cancel) {
            return Err(finish_failure(fail, copied, skipped));
        }
        progress.emit("正在备份素材", &entry.display, index + 1, 0, entry.size, None, true);
        if let Err(fail) = check_cancel(cancel) {
            return Err(finish_failure(fail, copied, skipped));
        }
        if !directory_indexes.contains_key(&entry.parent) {
            let built = build_directory_index(&destination_root, &prepared.destination, &entry.parent, cancel)
                .map_err(|fail| finish_failure(fail, copied, skipped))?;
            directory_indexes.insert(entry.parent.clone(), built);
        }
        let directory_index = directory_indexes.get_mut(&entry.parent)
            .expect("directory index inserted above");
        match process_entry(
            &source_root,
            &prepared.destination,
            entry,
            index,
            cancel,
            &mut progress,
            &mut buffer,
            directory_index,
            &reservations,
            &free_space,
        ) {
            Ok(true) => copied += 1,
            Ok(false) => skipped += 1,
            Err(fail) => return Err(finish_failure(fail, copied, skipped)),
        }
        progress.base_done = progress.base_done.saturating_add(entry.size);
    }
    Ok(format!(
        "备份完成：新增 {copied} 个，跳过 {skipped} 个，共 {} 字节，目标：{dest_display}",
        prepared.total_bytes
    ))
}

fn finish_failure(fail: Fail, copied: usize, skipped: usize) -> String {
    match fail {
        Fail::Cancelled => format!("备份已取消：已完成 {copied} 个，跳过 {skipped} 个"),
        Fail::Message(message) => message,
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), Fail> {
    if cancel.load(Ordering::Relaxed) {
        Err(Fail::Cancelled)
    } else {
        Ok(())
    }
}

fn validate(report: &ImportReport, destination: &str, cancel: &AtomicBool) -> Result<Prepared, Fail> {
    check_cancel(cancel)?;
    if report.status != "completed" {
        return Err(Fail::message("只能备份已完成的导入记录"));
    }
    let root = report.root.trim();
    if root.is_empty() || !Path::new(root).is_absolute() {
        return Err(Fail::message("导入记录缺少有效的素材库路径"));
    }
    let root_path = PathBuf::from(root);
    if report.entries.is_empty() {
        return Err(Fail::message("导入记录中没有可备份的素材"));
    }
    let destination_trimmed = destination.trim();
    if destination_trimmed.is_empty() {
        return Err(Fail::message("请选择独立的备份目标文件夹"));
    }
    let destination_raw = Path::new(destination_trimmed);
    if !destination_raw.is_absolute() {
        return Err(Fail::message("备份目标必须是绝对路径"));
    }
    let destination_path = normalize_destination(destination_raw).map_err(Fail::message)?;

    let root_metadata = fs::metadata(&root_path)
        .map_err(|error| Fail::message(format!("无法访问主素材库：{}（{error}）", root_path.display())))?;
    if !root_metadata.is_dir() {
        return Err(Fail::message(format!("主素材库不是文件夹：{}", root_path.display())));
    }
    if fs::symlink_metadata(&root_path)
        .map_err(|error| Fail::message(format!("无法访问主素材库：{error}")))
        .is_ok_and(|meta| metadata_is_symlink_or_reparse(&meta)) {
        return Err(Fail::message(format!("主素材库路径是链接或重解析点：{}", root_path.display())));
    }
    let root_resolved = fs::canonicalize(&root_path)
        .map_err(|error| Fail::message(format!("无法解析主素材库路径：{error}")))?;

    let existing = nearest_existing_dir(&destination_path).map_err(Fail::message)?;
    let existing_meta = fs::symlink_metadata(&existing)
        .map_err(|error| Fail::message(format!("无法访问备份目标路径：{}（{error}）", existing.display())))?;
    if metadata_is_symlink_or_reparse(&existing_meta) {
        return Err(Fail::message(format!("备份目标路径包含链接或重解析点：{}", existing.display())));
    }
    let resolved_existing = fs::canonicalize(&existing)
        .map_err(|error| Fail::message(format!("无法解析备份目标路径：{error}")))?;
    let suffix = destination_path.strip_prefix(&existing).unwrap_or(Path::new(""));
    let mut destination_resolved = resolved_existing;
    for component in suffix.components() {
        match component {
            Component::Normal(part) => destination_resolved.push(part),
            Component::CurDir => {}
            _ => return Err(Fail::message(format!("备份目标路径无效：{}", destination_path.display()))),
        }
    }
    if is_overlapping(&root_path, &destination_path) || is_overlapping(&root_resolved, &destination_resolved) {
        return Err(Fail::message("备份目标不能与主素材库相同或互相包含"));
    }

    let mut entries = Vec::with_capacity(report.entries.len());
    let mut total_bytes = 0u64;
    for entry in &report.entries {
        check_cancel(cancel)?;
        if entry.status != "success" && entry.status != "skipped" {
            return Err(Fail::message(format!("导入记录包含未完成条目：{}", entry.source)));
        }
        let sha256 = valid_sha256(&entry.sha256)
            .ok_or_else(|| Fail::message(format!("导入记录条目缺少有效的 SHA-256：{}", entry.destination)))?;
        let destination_entry = Path::new(entry.destination.trim());
        if !destination_entry.is_absolute() {
            return Err(Fail::message(format!("导入记录路径不是绝对路径：{}", entry.destination)));
        }
        let relative = destination_entry.strip_prefix(&root_path)
            .map_err(|_| Fail::message(format!("导入记录路径超出主素材库：{}", entry.destination)))?
            .to_path_buf();
        if relative.as_os_str().is_empty()
            || !relative.components().all(|component| matches!(component, Component::Normal(_))) {
            return Err(Fail::message(format!("导入记录路径包含无效目录或越界：{}", entry.destination)));
        }
        let parent = relative.parent().unwrap_or(Path::new("")).to_path_buf();
        let file_name = relative.file_name().and_then(|name| name.to_str())
            .ok_or_else(|| Fail::message(format!("备份条目文件名无效：{}", entry.destination)))?
            .to_owned();
        total_bytes = total_bytes.checked_add(entry.size)
            .ok_or_else(|| Fail::message("导入记录总大小超出范围"))?;
        entries.push(BackupEntry {
            display: relative.to_string_lossy().into_owned(),
            parent,
            file_name,
            size: entry.size,
            sha256,
        });
    }

    Ok(Prepared { root: root_path, destination: destination_path, entries, total_bytes })
}

fn normalize_destination(path: &Path) -> Result<PathBuf, String> {
    let mut normalized = PathBuf::new();
    let mut has_root = false;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => {
                normalized.push(Component::RootDir.as_os_str());
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => return Err("备份目标路径不能包含 .. 上级目录".into()),
            Component::Normal(part) => normalized.push(part),
        }
    }
    if !has_root {
        return Err("备份目标必须是绝对路径".into());
    }
    Ok(normalized)
}

fn valid_sha256(value: &str) -> Option<String> {
    (value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn is_overlapping(a: &Path, b: &Path) -> bool {
    let a = comparison_path(a);
    let b = comparison_path(b);
    a.starts_with(&b) || b.starts_with(&a)
}

fn open_source(root: &Arc<Directory>, entry: &BackupEntry) -> Result<(File, u64), Fail> {
    let directory = root.descend_existing(&entry.parent)
        .map_err(|error| Fail::message(format!("无法访问主盘目录（{}）：{error}", entry.display)))?;
    let file = directory.read_regular(OsStr::new(entry.file_name.as_str()))
        .map_err(|error| Fail::message(format!("无法读取主盘文件（{}）：{error}", entry.display)))?;
    let size = file.metadata()
        .map_err(|error| Fail::message(format!("无法读取主盘文件信息（{}）：{error}", entry.display)))?
        .len();
    Ok((file, size))
}

fn build_directory_index(
    destination_root: &Arc<Directory>,
    destination_path: &Path,
    parent: &Path,
    cancel: &AtomicBool,
) -> Result<DirectoryIndex, Fail> {
    let directory = destination_root.descend(parent)
        .map_err(|error| Fail::message(format!("无法创建备份目标目录（{}）：{error}", parent.display())))?;
    let listing = Arc::clone(&directory);
    let mut names = HashMap::new();
    let mut variants: HashMap<String, BTreeMap<usize, OsString>> = HashMap::new();
    listing.for_each_name(|name| {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "任务已取消"));
        }
        if let Some(text) = name.to_str() {
            let key = filename_key(text);
            names.insert(key, name.to_os_string());
            if let Some((base_key, ordinal)) = parse_variant(text) {
                variants.entry(base_key).or_default().insert(ordinal, name.to_os_string());
            }
        }
        Ok(())
    }).map_err(|error| {
        if error.kind() == io::ErrorKind::Interrupted && cancel.load(Ordering::Relaxed) {
            Fail::Cancelled
        } else {
            Fail::message(format!("无法读取备份目标目录：{error}"))
        }
    })?;
    Ok(DirectoryIndex {
        directory,
        path: destination_path.join(parent),
        names,
        variants,
        batch_created: HashSet::new(),
    })
}

fn process_entry<F: FnMut(TransferActivity), S: Fn(&Path) -> Option<u64>>(
    source_root: &Arc<Directory>,
    destination_path: &Path,
    entry: &BackupEntry,
    entry_index: usize,
    cancel: &AtomicBool,
    progress: &mut BackupProgress<F>,
    buffer: &mut [u8],
    directory_index: &mut DirectoryIndex,
    reservations: &BatchReservations,
    free_space: &S,
) -> Result<bool, Fail> {
    check_cancel(cancel)?;
    let (mut source, source_size) = open_source(source_root, entry)?;
    if source_size != entry.size {
        return Err(Fail::message(format!(
            "主盘文件大小已变化，已拒绝备份：{}（记录 {} 字节，当前 {} 字节）",
            entry.display, entry.size, source_size
        )));
    }
    check_cancel(cancel)?;
    let base_name = entry.file_name.as_str();
    let target_directory_identity = directory_index.directory.identity()
        .map_err(|error| Fail::message(format!("无法读取备份目标目录身份（{}）：{error}", entry.display)))?;
    for (ordinal, name) in directory_index.candidates(base_name) {
        check_cancel(cancel)?;
        let name_text = name.to_str()
            .ok_or_else(|| Fail::message(format!("备份目标文件名无效：{}", entry.display)))?;
        let name_key = filename_key(name_text);
        if ordinal >= 2
            && (reservations.reserved_by_other(&entry.parent, &name_key, entry_index)
                || directory_index.is_batch_created(&name_key)) {
            continue;
        }
        let mut file = match directory_index.directory.read_regular(&name) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(Fail::message(format!(
                "备份目标存在链接、目录或无法访问的文件（{}）：{error}", entry.display
            ))),
        };
        let size = file.metadata()
            .map_err(|error| Fail::message(format!("无法读取备份目标文件信息（{}）：{error}", entry.display)))?
            .len();
        if size != entry.size {
            continue;
        }
        let file_identity = FileIdentity::read(&file)
            .map_err(|error| Fail::message(format!("无法读取备份目标文件身份（{}）：{error}", entry.display)))?;
        progress.emit("正在校验已有备份文件", &entry.display, entry_index + 1, 0, entry.size, None, true);
        check_cancel(cancel)?;
        let existing_hash = read_hash(&mut file, entry.size, cancel, "备份目标已有文件", buffer, |bytes| {
            progress.emit("正在校验已有备份文件", &entry.display, entry_index + 1, bytes, entry.size, None, false);
        })?;
        if existing_hash != entry.sha256 {
            continue;
        }
        source.seek(SeekFrom::Start(0))
            .map_err(|error| Fail::message(format!("无法定位主盘文件（{}）：{error}", entry.display)))?;
        let source_hash = read_hash(&mut source, entry.size, cancel, "主盘文件", buffer, |_| {})?;
        if source_hash != entry.sha256 {
            return Err(Fail::message(format!("主盘文件内容已变化，已拒绝备份：{}", entry.display)));
        }
        check_cancel(cancel)?;
        if !skip_target_unchanged(
            destination_path,
            &entry.parent,
            &target_directory_identity,
            &file_identity,
            &name,
            entry.size,
            entry,
        )? {
            continue;
        }
        progress.emit("已有相同文件，已跳过", &entry.display, entry_index + 1, entry.size, entry.size, Some(format!("相同，已跳过：{}", entry.display)), true);
        return Ok(false);
    }

    source.seek(SeekFrom::Start(0))
        .map_err(|error| Fail::message(format!("无法定位主盘文件（{}）：{error}", entry.display)))?;
    check_cancel(cancel)?;
    if entry.size > 0 {
        let required = entry.size.saturating_add(SPACE_MARGIN);
        if free_space(&directory_index.path).is_some_and(|free| free < required) {
            return Err(Fail::message("备份目标磁盘空间不足，请更换目标目录或释放空间"));
        }
    }
    let mut staged = StagedFile::create(Arc::clone(&directory_index.directory))
        .map_err(|error| Fail::message(format!("无法创建备份暂存文件：{error}")))?;
    let mut hasher = Sha256::new();
    let mut file_done = 0u64;
    loop {
        check_cancel(cancel)?;
        let read = match source.read(buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Fail::message(format!("读取主盘文件失败（{}）：{error}", entry.display))),
        };
        if read == 0 {
            break;
        }
        file_done = file_done.saturating_add(read as u64);
        if file_done > entry.size {
            return Err(Fail::message(format!("主盘文件在备份期间发生变化：{}", entry.display)));
        }
        staged.file_mut().write_all(&buffer[..read])
            .map_err(|error| Fail::message(format!("写入备份暂存文件失败（{}）：{error}", entry.display)))?;
        hasher.update(&buffer[..read]);
        progress.emit("正在备份素材", &entry.display, entry_index + 1, file_done, entry.size, None, false);
    }
    if file_done != entry.size {
        return Err(Fail::message(format!("主盘文件大小在备份期间发生变化，已拒绝备份：{}", entry.display)));
    }
    let current_size = source.metadata()
        .map_err(|error| Fail::message(format!("无法读取主盘文件信息（{}）：{error}", entry.display)))?
        .len();
    if current_size != entry.size {
        return Err(Fail::message(format!("主盘文件大小在备份期间发生变化，已拒绝备份：{}", entry.display)));
    }
    if hex::encode(hasher.finalize()) != entry.sha256 {
        return Err(Fail::message(format!("主盘文件内容已变化，已拒绝备份：{}", entry.display)));
    }
    check_cancel(cancel)?;

    let writer = staged.file_mut();
    writer.sync_data()
        .map_err(|error| Fail::message(format!("同步备份暂存文件失败（{}）：{error}", entry.display)))?;
    advise_uncached_read(writer);
    writer.rewind()
        .map_err(|error| Fail::message(format!("无法定位备份暂存文件（{}）：{error}", entry.display)))?;
    let mut verify = Sha256::new();
    let mut verified = 0u64;
    loop {
        check_cancel(cancel)?;
        let read = match writer.read(buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Fail::message(format!("校验备份暂存文件失败（{}）：{error}", entry.display))),
        };
        if read == 0 {
            break;
        }
        verified = verified.saturating_add(read as u64);
        if verified > entry.size {
            return Err(Fail::message(format!("备份暂存文件校验不一致：{}", entry.display)));
        }
        verify.update(&buffer[..read]);
    }
    if verified != entry.size || hex::encode(verify.finalize()) != entry.sha256 {
        return Err(Fail::message(format!("备份暂存文件 SHA-256 校验不一致：{}", entry.display)));
    }

    let parent_path = directory_index.path.clone();
    let mut ordinal = 1usize;
    loop {
        check_cancel(cancel)?;
        let candidate = candidate_name(base_name, ordinal)?;
        let key = filename_key(&candidate);
        if ordinal >= 2 && reservations.reserved_by_other(&entry.parent, &key, entry_index) {
            ordinal += 1;
            continue;
        }
        if directory_index.has_name(&key) {
            ordinal += 1;
            continue;
        }
        match staged.publish(&parent_path, OsStr::new(candidate.as_str())) {
            Ok(()) => {
                directory_index.mark_created(&candidate);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                directory_index.record_name(&candidate);
                ordinal += 1;
            }
            Err(error) => return Err(Fail::message(format!("发布备份文件失败（{}）：{error}", entry.display))),
        }
    }
    progress.emit("已备份素材", &entry.display, entry_index + 1, entry.size, entry.size, None, true);
    Ok(true)
}

fn skip_target_unchanged(
    destination_path: &Path,
    parent: &Path,
    directory_identity: &FileIdentity,
    file_identity: &FileIdentity,
    name: &OsStr,
    size: u64,
    entry: &BackupEntry,
) -> Result<bool, Fail> {
    let reopened_directory = Directory::open(destination_path, false)
        .and_then(|directory| Arc::new(directory).descend_existing(parent));
    let reopened_directory = match reopened_directory {
        Ok(directory) if directory.identity().is_ok_and(|identity| identity == *directory_identity) => directory,
        _ => return Err(Fail::message(format!("备份目标目录在校验期间发生变化：{}", entry.display))),
    };
    let reopened = match reopened_directory.read_regular(name) {
        Ok(file) => file,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => return Ok(false),
        #[cfg(unix)]
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Ok(false),
        Err(error) => return Err(Fail::message(format!("无法重新打开备份目标文件（{}）：{error}", entry.display))),
    };
    let current_identity = FileIdentity::read(&reopened)
        .map_err(|error| Fail::message(format!("无法读取备份目标文件身份（{}）：{error}", entry.display)))?;
    if current_identity != *file_identity {
        return Ok(false);
    }
    let current_size = reopened.metadata()
        .map_err(|error| Fail::message(format!("无法读取备份目标文件信息（{}）：{error}", entry.display)))?
        .len();
    Ok(current_size == size)
}

fn read_hash(
    file: &mut File,
    size: u64,
    cancel: &AtomicBool,
    what: &str,
    buffer: &mut [u8],
    mut progress: impl FnMut(u64),
) -> Result<String, Fail> {
    let mut hasher = Sha256::new();
    let mut done = 0u64;
    loop {
        check_cancel(cancel)?;
        let read = match file.read(buffer) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Fail::message(format!("{what}读取失败：{error}"))),
        };
        if read == 0 {
            break;
        }
        done = done.saturating_add(read as u64);
        if done > size {
            return Err(Fail::message(format!("{what}大小在读取期间发生变化")));
        }
        hasher.update(&buffer[..read]);
        progress(done);
    }
    if done != size || file.metadata().map_err(|error| Fail::message(format!("{what}信息读取失败：{error}")))?.len() != size {
        return Err(Fail::message(format!("{what}大小在读取期间发生变化")));
    }
    Ok(hex::encode(hasher.finalize()))
}

fn filename_key(name: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

fn parse_variant(name: &str) -> Option<(String, usize)> {
    let path = Path::new(name);
    let stem = path.file_stem()?.to_str()?;
    let extension = path.extension().and_then(|ext| ext.to_str());
    let (base_stem, suffix) = stem.rsplit_once('_')?;
    if base_stem.is_empty() || suffix.is_empty() || suffix.starts_with('0')
        || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let ordinal = suffix.parse::<usize>().ok()?;
    if ordinal < 2 {
        return None;
    }
    let base_name = match extension {
        Some(extension) => format!("{base_stem}.{extension}"),
        None => base_stem.to_owned(),
    };
    Some((filename_key(&base_name), ordinal))
}

fn candidate_name(base: &str, ordinal: usize) -> Result<String, Fail> {
    if ordinal <= 1 {
        return Ok(base.to_owned());
    }
    let path = Path::new(base);
    let stem = path.file_stem().and_then(|stem| stem.to_str())
        .ok_or_else(|| Fail::message("备份条目文件名无效"))?;
    let extension = path.extension().and_then(|ext| ext.to_str());
    let name = match extension {
        Some(extension) => format!("{stem}_{ordinal}.{extension}"),
        None => format!("{stem}_{ordinal}"),
    };
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::models::ReportEntry;

    fn temp_base(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("cam-backup-{label}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn sha_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        hex::encode(hasher.finalize())
    }

    fn write_file(base: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = base.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn report_entry(source: &str, destination: &Path, bytes: &[u8], status: &str) -> ReportEntry {
        ReportEntry {
            source: source.into(),
            destination: destination.to_string_lossy().into_owned(),
            size: bytes.len() as u64,
            status: status.into(),
            sha256: sha_hex(bytes),
            error: String::new(),
        }
    }

    fn report_for(root: &Path, entries: Vec<ReportEntry>) -> ImportReport {
        ImportReport {
            id: "backup-test".into(),
            status: "completed".into(),
            started: String::new(),
            finished: String::new(),
            root: root.to_string_lossy().into_owned(),
            engine: "dart".into(),
            manifest_path: String::new(),
            entries,
        }
    }

    fn run_backup(report: &ImportReport, destination: &Path) -> Result<String, String> {
        run(report, &destination.to_string_lossy(), &AtomicBool::new(false), |_| {})
    }

    fn all_files(root: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    all_files(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
    }

    fn relative_files(root: &Path) -> Vec<String> {
        let mut files = Vec::new();
        all_files(root, &mut files);
        files.into_iter().map(|path| {
            path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/")
        }).collect()
    }

    #[test]
    fn backup_skips_identical_conflict_keeps_numbered_copy_and_rerun_skips() {
        let base = temp_base("conflict");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"alpha-bytes";
        let main_file = write_file(&main, "proj/cam/2026/a.bin", bytes);
        let target = destination.join("proj/cam/2026/a.bin");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"different-existing").unwrap();
        let report = report_for(&main, vec![report_entry("card/DCIM/a.bin", &main_file, bytes, "success")]);

        let first = run_backup(&report, &destination).unwrap();
        assert!(first.contains("新增 1"), "{first}");
        assert!(first.contains("跳过 0"), "{first}");
        assert_eq!(fs::read(&target).unwrap(), b"different-existing");
        assert_eq!(fs::read(target.with_file_name("a_2.bin")).unwrap(), bytes);
        assert_eq!(relative_files(&destination).len(), 2);

        let second = run_backup(&report, &destination).unwrap();
        assert!(second.contains("新增 0"), "{second}");
        assert!(second.contains("跳过 1"), "{second}");
        assert_eq!(relative_files(&destination).len(), 2);
        assert!(!destination.join("proj/cam/2026/a_3.bin").exists());
        assert!(relative_files(&destination).iter().all(|name| !name.contains(".cam-tmp-")));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_skips_same_target_without_original_card_access() {
        let base = temp_base("offline");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"offline-card-content";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);
        let target = destination.join("proj/cam/a.bin");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, bytes).unwrap();
        let card_path = base.join("missing-card/DCIM/a.bin");
        assert!(!card_path.exists());
        let report = report_for(&main, vec![report_entry(
            &card_path.to_string_lossy(), &main_file, bytes, "skipped"
        )]);

        let result = run_backup(&report, &destination).unwrap();
        assert!(result.contains("跳过 1"), "{result}");
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert_eq!(relative_files(&destination), vec!["proj/cam/a.bin".to_string()]);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_rejects_changed_main_content_and_size_and_leaves_no_partial_file() {
        let base = temp_base("changed");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"alpha";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);
        let report = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);

        fs::write(&main_file, b"omega").unwrap();
        let error = run_backup(&report, &destination).unwrap_err();
        assert!(error.contains("主盘文件内容已变化"), "{error}");
        assert!(relative_files(&destination).is_empty());

        fs::write(&main_file, b"alphabet").unwrap();
        let error = run_backup(&report, &destination).unwrap_err();
        assert!(error.contains("主盘文件大小已变化"), "{error}");
        assert!(relative_files(&destination).is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_rejects_main_content_change_even_when_target_already_matches() {
        let base = temp_base("changed-rerun");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"alpha";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);
        let report = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);

        assert!(run_backup(&report, &destination).is_ok());
        fs::write(&main_file, b"alphb").unwrap();
        let error = run_backup(&report, &destination).unwrap_err();
        assert!(error.contains("主盘文件内容已变化"), "{error}");
        assert_eq!(fs::read(destination.join("proj/cam/a.bin")).unwrap(), bytes);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_rejects_overlap_traversal_and_invalid_report_entries() {
        let base = temp_base("valid");
        let main = base.join("main");
        let bytes = b"data";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);

        let report = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);
        let inside = run_backup(&report, &main.join("nested")).unwrap_err();
        assert!(inside.contains("互相包含"), "{inside}");
        let parent = run_backup(&report, base.as_path()).unwrap_err();
        assert!(parent.contains("互相包含"), "{parent}");
        let parent_component = run_backup(&report, &base.join("..").join("cam-backup-outside")).unwrap_err();
        assert!(parent_component.contains(".."), "{parent_component}");

        let escape_destination = main.join("..").join("escape.bin");
        let mut escape_entry = report_entry("card/a.bin", &main_file, bytes, "success");
        escape_entry.destination = escape_destination.to_string_lossy().into_owned();
        let escape = run_backup(&report_for(&main, vec![escape_entry]), &base.join("dest")).unwrap_err();
        assert!(escape.contains("越界"), "{escape}");

        let outside = base.join("outside.bin");
        fs::write(&outside, bytes).unwrap();
        let outside_entry = report_entry("card/a.bin", &outside, bytes, "success");
        let outside_error = run_backup(&report_for(&main, vec![outside_entry]), &base.join("dest")).unwrap_err();
        assert!(outside_error.contains("超出主素材库"), "{outside_error}");

        let mut bad_hash = report_entry("card/a.bin", &main_file, bytes, "success");
        bad_hash.sha256 = "not-a-sha".into();
        let hash_error = run_backup(&report_for(&main, vec![bad_hash]), &base.join("dest")).unwrap_err();
        assert!(hash_error.contains("SHA-256"), "{hash_error}");

        let mut failed_entry = report_entry("card/a.bin", &main_file, bytes, "failed");
        failed_entry.status = "failed".into();
        let status_error = run_backup(&report_for(&main, vec![failed_entry]), &base.join("dest")).unwrap_err();
        assert!(status_error.contains("未完成条目"), "{status_error}");

        let mut partial = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);
        partial.status = "partial".into();
        let partial_error = run_backup(&partial, &base.join("dest")).unwrap_err();
        assert!(partial_error.contains("已完成"), "{partial_error}");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_rejects_links_in_source_and_destination() {
        let base = temp_base("links");
        let main = base.join("main");
        let outside = base.join("outside");
        fs::create_dir_all(&main).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let bytes = b"linked";
        fs::write(outside.join("a.bin"), bytes).unwrap();
        let link = main.join("linked");
        crate::engine::platform::test_directory_link(&outside, &link);
        let linked_destination = link.join("a.bin");
        let report = report_for(&main, vec![report_entry("card/a.bin", &linked_destination, bytes, "success")]);
        let error = run_backup(&report, &base.join("dest")).unwrap_err();
        assert!(error.contains("无法访问主盘目录") || error.contains("无法读取主盘文件") || error.contains("链接"), "{error}");

        let linked_target_root = base.join("dest-link");
        crate::engine::platform::test_directory_link(&outside, &linked_target_root);
        let real_main = write_file(&main, "proj/cam/real.bin", bytes);
        let valid_report = report_for(&main, vec![report_entry("card/real.bin", &real_main, bytes, "success")]);
        let target_error = run_backup(&valid_report, &linked_target_root).unwrap_err();
        assert!(target_error.contains("链接"), "{target_error}");

        #[cfg(unix)]
        {
            let _ = fs::remove_file(&linked_target_root);
            let _ = fs::remove_file(&link);
        }
        #[cfg(windows)]
        {
            let _ = fs::remove_dir(&linked_target_root);
            let _ = fs::remove_dir(&link);
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mixed_img_jpg_and_img_2_conflict_respects_reservations_on_retry() {
        let base = temp_base("mixed-img");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes_a = b"alpha-image-bytes";
        let bytes_b = b"bravo-image-bytes";
        let file_a = write_file(&main, "proj/cam/IMG.JPG", bytes_a);
        let file_b = write_file(&main, "proj/cam/IMG_2.JPG", bytes_b);
        let target_a = destination.join("proj/cam/IMG.JPG");
        let reserved_b = destination.join("proj/cam/IMG_2.JPG");
        fs::create_dir_all(target_a.parent().unwrap()).unwrap();
        fs::write(&target_a, b"existing-main-conflict").unwrap();
        fs::write(&reserved_b, bytes_a).unwrap();
        let report = report_for(&main, vec![
            report_entry("offline-card/DCIM/IMG.JPG", &file_a, bytes_a, "success"),
            report_entry("offline-card/DCIM/IMG_2.JPG", &file_b, bytes_b, "success"),
        ]);

        let cancel = AtomicBool::new(false);
        let error = run(&report, &destination.to_string_lossy(), &cancel, |activity| {
            if activity.kind == "backup"
                && activity.current.ends_with("IMG_2.JPG")
                && activity.file_bytes == 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        }).unwrap_err();
        assert!(error.contains("已取消"), "{error}");
        assert_eq!(fs::read(&target_a).unwrap(), b"existing-main-conflict");
        assert_eq!(fs::read(&reserved_b).unwrap(), bytes_a);
        let copied_a = destination.join("proj/cam/IMG_3.JPG");
        assert_eq!(fs::read(&copied_a).unwrap(), bytes_a);
        assert!(!destination.join("proj/cam/IMG_2_2.JPG").exists());
        assert_eq!(relative_files(&destination).len(), 3);

        let resumed = run_backup(&report, &destination).unwrap();
        assert!(resumed.contains("跳过 1"), "{resumed}");
        assert!(resumed.contains("新增 1"), "{resumed}");
        assert_eq!(fs::read(&reserved_b).unwrap(), bytes_a);
        let copied_b = destination.join("proj/cam/IMG_2_2.JPG");
        assert_eq!(fs::read(&copied_b).unwrap(), bytes_b);
        assert_eq!(relative_files(&destination).len(), 4);

        let repeated = run_backup(&report, &destination).unwrap();
        assert!(repeated.contains("新增 0"), "{repeated}");
        assert!(repeated.contains("跳过 2"), "{repeated}");
        assert_eq!(relative_files(&destination).len(), 4);
        assert!(!destination.join("proj/cam/IMG_4.JPG").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn backup_rechecks_target_identity_and_size_before_skip() {
        let base = temp_base("skip-recheck");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"identical-image-bytes";
        let main_file = write_file(&main, "proj/cam/IMG.JPG", bytes);
        let target = destination.join("proj/cam/IMG.JPG");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, bytes).unwrap();
        let report = report_for(&main, vec![report_entry("card/IMG.JPG", &main_file, bytes, "success")]);
        let displaced = destination.join("proj/cam/IMG_moved.JPG");
        let mut replaced = false;
        let result = run(&report, &destination.to_string_lossy(), &AtomicBool::new(false), |activity| {
            if !replaced && activity.kind == "backup"
                && activity.label == "正在校验已有备份文件"
                && activity.current.ends_with("IMG.JPG")
                && activity.file_bytes == 0 {
                replaced = true;
                fs::rename(&target, &displaced).unwrap();
                fs::write(&target, bytes).unwrap();
            }
        }).unwrap();
        assert!(replaced);
        assert!(result.contains("新增 1"), "{result}");
        assert!(result.contains("跳过 0"), "{result}");
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert_eq!(fs::read(&displaced).unwrap(), bytes);
        assert_eq!(fs::read(destination.join("proj/cam/IMG_2.JPG")).unwrap(), bytes);
        assert_eq!(relative_files(&destination).len(), 3);
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn backup_rechecks_target_directory_identity_before_skip() {
        let base = temp_base("skip-dir-recheck");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"directory-identity-bytes";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);
        let target = destination.join("proj/cam/a.bin");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, bytes).unwrap();
        let report = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);
        let parent = destination.join("proj/cam");
        let moved_parent = destination.join("proj/cam_moved");
        let mut moved = false;
        let error = run(&report, &destination.to_string_lossy(), &AtomicBool::new(false), |activity| {
            if !moved && activity.kind == "backup"
                && activity.label == "正在校验已有备份文件"
                && activity.current.ends_with("a.bin")
                && activity.file_bytes == 0 {
                moved = true;
                fs::rename(&parent, &moved_parent).unwrap();
            }
        }).unwrap_err();
        assert!(moved);
        assert!(error.contains("备份目标目录在校验期间发生变化"), "{error}");
        assert_eq!(fs::read(moved_parent.join("a.bin")).unwrap(), bytes);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn resume_skips_numbered_copy_without_space_and_checks_space_only_before_write() {
        let base = temp_base("space");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes = b"numbered-resume-bytes";
        let main_file = write_file(&main, "proj/cam/a.bin", bytes);
        let report = report_for(&main, vec![report_entry("card/a.bin", &main_file, bytes, "success")]);
        let target = destination.join("proj/cam/a.bin");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"different-existing").unwrap();
        assert!(run_backup(&report, &destination).unwrap().contains("新增 1"));
        assert_eq!(fs::read(destination.join("proj/cam/a_2.bin")).unwrap(), bytes);

        let resumed = run_with_space_probe(
            &report,
            &destination.to_string_lossy(),
            &AtomicBool::new(false),
            |_| {},
            |_| Some(0u64),
        ).unwrap();
        assert!(resumed.contains("跳过 1"), "{resumed}");
        assert!(resumed.contains("新增 0"), "{resumed}");
        assert_eq!(fs::read(&target).unwrap(), b"different-existing");
        assert_eq!(fs::read(destination.join("proj/cam/a_2.bin")).unwrap(), bytes);

        let fresh = base.join("fresh");
        let error = run_with_space_probe(
            &report,
            &fresh.to_string_lossy(),
            &AtomicBool::new(false),
            |_| {},
            |_| Some(0u64),
        ).unwrap_err();
        assert!(error.contains("空间不足"), "{error}");
        assert!(relative_files(&fresh).is_empty());

        let needed = bytes.len() as u64 + SPACE_MARGIN;
        let written = run_with_space_probe(
            &report,
            &fresh.to_string_lossy(),
            &AtomicBool::new(false),
            |_| {},
            move |_| Some(needed),
        ).unwrap();
        assert!(written.contains("新增 1"), "{written}");
        assert_eq!(fs::read(fresh.join("proj/cam/a.bin")).unwrap(), bytes);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn directory_enumeration_and_hash_verification_respond_to_cancel() {
        let base = temp_base("cancel-loop");
        let destination = base.join("dest");
        fs::create_dir_all(destination.join("sub")).unwrap();
        fs::write(destination.join("sub/a.bin"), b"x").unwrap();
        let root = Arc::new(Directory::open(&destination, false).unwrap());
        let cancelled = AtomicBool::new(true);
        let result = build_directory_index(&root, &destination, Path::new("sub"), &cancelled);
        assert!(matches!(result, Err(Fail::Cancelled)));

        let large = destination.join("large.bin");
        fs::write(&large, vec![7u8; COPY_BUFFER_BYTES + 3]).unwrap();
        let mut file = File::open(&large).unwrap();
        let size = file.metadata().unwrap().len();
        let cancel = AtomicBool::new(false);
        let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
        let result = read_hash(&mut file, size, &cancel, "测试文件", &mut buffer, |_| {
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(matches!(result, Err(Fail::Cancelled)));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cancelled_backup_leaves_no_partial_file_and_rerun_resumes_skipping() {
        let base = temp_base("cancel");
        let main = base.join("main");
        let destination = base.join("backup");
        let bytes_a = b"first-entry-bytes";
        let bytes_b = b"second-entry-bytes";
        let file_a = write_file(&main, "proj/cam/a.bin", bytes_a);
        let file_b = write_file(&main, "proj/cam/b.bin", bytes_b);
        let report = report_for(&main, vec![
            report_entry("card/a.bin", &file_a, bytes_a, "success"),
            report_entry("card/b.bin", &file_b, bytes_b, "success"),
        ]);
        let cancel = AtomicBool::new(false);
        let error = run(&report, &destination.to_string_lossy(), &cancel, |activity| {
            if activity.kind == "backup" && activity.current.contains("b.bin") && activity.file_bytes == 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        }).unwrap_err();
        assert!(error.contains("已取消"), "{error}");
        assert_eq!(relative_files(&destination), vec!["proj/cam/a.bin".to_string()]);
        assert_eq!(fs::read(destination.join("proj/cam/a.bin")).unwrap(), bytes_a);
        assert!(!destination.join("proj/cam/b.bin").exists());

        let resumed = run_backup(&report, &destination).unwrap();
        assert!(resumed.contains("跳过 1"), "{resumed}");
        assert!(resumed.contains("新增 1"), "{resumed}");
        assert_eq!(fs::read(destination.join("proj/cam/b.bin")).unwrap(), bytes_b);
        assert_eq!(relative_files(&destination).len(), 2);

        let already_cancelled = AtomicBool::new(true);
        let cancelled = run(&report, &destination.to_string_lossy(), &already_cancelled, |_| {}).unwrap_err();
        assert!(cancelled.contains("已取消"), "{cancelled}");
        assert_eq!(relative_files(&destination).len(), 2);
        fs::remove_dir_all(base).unwrap();
    }
}

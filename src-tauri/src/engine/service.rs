use crate::engine::core::{build_batches, build_plan_refs, comparison_path, execute_import, nearest_existing_dir, scan_media};
use crate::engine::models::*;
use crate::engine::platform::{atomic_write_json, data_directory, disk_space, list_drives, write_new_json, Directory};
use chrono::Local;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const HISTORY_LIMIT: usize = 100;
const LOG_LIMIT: usize = 500;

#[derive(Default)]
struct CamServiceInner {
    settings: AppSettings,
    drives: Arc<Vec<DriveInfo>>,
    files: Arc<Vec<MediaFile>>,
    batches: Arc<Vec<MediaBatch>>,
    scan_warnings: Arc<Vec<String>>,
    scanned: bool,
    selected_ids: HashSet<String>,
    selected_count: usize,
    selected_bytes: u64,
    plan: Option<Arc<ArchivePlan>>,
    last_plan: Option<Arc<ArchivePlan>>,
    report: Option<Arc<ImportReport>>,
    unsaved_reports: Vec<Arc<ImportReport>>,
    unsaved_meta: HashMap<String, ImportSummaryContext>,
    history: Arc<Vec<ImportSummary>>,
    history_persist_blocked: bool,
    legacy_reports: Vec<Arc<ImportReport>>,
    logs: VecDeque<String>,
    source: String,
    operation: String,
    operation_id: u64,
    cancel_requested: bool,
    shutdown_waiters: usize,
    close_ready: bool,
    error: Option<String>,
    sequence: u64,
}

#[derive(Clone)]
pub struct CamService {
    data_dir: Arc<PathBuf>,
    inner: Arc<Mutex<CamServiceInner>>,
    mutations: Arc<Mutex<()>>,
    idle: Arc<Condvar>,
    window_connected: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
}

impl CamService {
    pub fn new() -> Self {
        Self {
            data_dir: Arc::new(data_directory()),
            inner: Arc::default(),
            mutations: Arc::default(),
            idle: Arc::default(),
            window_connected: Arc::default(),
            busy: Arc::default(),
            cancel_flag: Arc::default(),
        }
    }

    fn lock_inner(&self) -> MutexGuard<'_, CamServiceInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn mutation(&self) -> MutexGuard<'_, ()> {
        self.mutations.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(&self) -> EngineState {
        let mut g = self.lock_inner();
        g.sequence += 1;
        EngineState {
            version: APP_VERSION.into(),
            protocol: 1,
            os: std::env::consts::OS.into(),
            data_directory: self.data_dir.to_string_lossy().into_owned(),
            sequence: g.sequence,
            settings: g.settings.clone(),
            source: g.source.clone(),
            operation: g.operation.clone(),
            operation_id: g.operation_id,
            cancel_requested: g.cancel_requested,
            error: g.error.clone(),
            scanned: g.scanned,
            scan_warnings: Arc::clone(&g.scan_warnings),
            files: Arc::clone(&g.files),
            selected_ids: g.selected_ids.iter().cloned().collect(),
            selected_count: g.selected_count,
            selected_bytes: g.selected_bytes,
            batches: Arc::clone(&g.batches),
            drives: Arc::clone(&g.drives),
            plan: g.plan.clone(),
            report: g.report.clone(),
            history: if g.unsaved_reports.is_empty() {
                Arc::clone(&g.history)
            } else {
                let mut combined = Vec::with_capacity(g.unsaved_reports.len() + g.history.len());
                combined.extend(g.unsaved_reports.iter().map(|report| {
                    ImportSummary::unsaved(report, g.unsaved_meta.get(&report.id))
                }));
                combined.extend(g.history.iter().cloned());
                Arc::new(combined)
            },
            logs: g.logs.iter().cloned().collect(),
        }
    }

    fn publish(&self, app: &AppHandle) {
        if let Ok(payload) = serde_json::to_string(&self.snapshot()) {
            let _ = app.emit_str("cam://state", payload);
        }
    }

    pub fn connect_window(&self) {
        self.window_connected.store(true, Ordering::Release);
    }

    pub fn needs_shutdown(&self) -> bool {
        self.window_connected.load(Ordering::Acquire) && !self.can_close()
    }

    fn emit_activity(&self, app: &AppHandle, mut activity: TransferActivity) {
        activity.operation_id = self.lock_inner().operation_id;
        let _ = app.emit("cam://activity", activity);
    }

    pub fn initialize(&self) -> EngineState {
        let _mutation = self.mutation();
        let settings_path = self.data_dir.join("settings.json");
        let settings = read_config(&settings_path, |raw| serde_json::from_slice::<AppSettings>(raw));
        let history_path = self.data_dir.join("history.json");
        let history = read_config(&history_path, |raw| {
            serde_json::from_slice::<Vec<ImportReport>>(raw)
                .map(|reports| if reports.is_empty() { StoredHistory::Summaries(Vec::new()) } else { StoredHistory::Legacy(reports) })
                .or_else(|_| serde_json::from_slice(raw).map(StoredHistory::Summaries))
        });
        let (mut history, legacy_reports, persist_blocked, history_error) = match history {
            Ok(Some(StoredHistory::Summaries(history))) => (history, Vec::new(), false, None),
            Ok(Some(StoredHistory::Legacy(mut reports))) => {
                reports.truncate(HISTORY_LIMIT);
                match self.migrate_history(&history_path, &reports) {
                    Ok(summaries) => (summaries, Vec::new(), false, None),
                    Err(error) => (
                        reports.iter().map(ImportSummary::from).collect(),
                        reports.into_iter().map(Arc::new).collect(),
                        true,
                        Some(format!("导入记录迁移失败，已保留原记录：{error}")),
                    ),
                }
            }
            Ok(None) => (Vec::new(), Vec::new(), false, None),
            Err(error) => {
                let blocked = error.preserve_original;
                let action = if blocked { "已停用历史文件写入" } else { "已备份原文件" };
                (Vec::new(), Vec::new(), blocked, Some(format!("导入记录读取失败，{action}：{}", error.message)))
            }
        };
        history.truncate(HISTORY_LIMIT);
        let drives = Arc::new(list_drives());
        {
            let mut g = self.lock_inner();
            match settings {
                Ok(Some(mut settings)) => {
                    settings.copy_mode = "dart".into();
                    g.settings = settings;
                }
                Ok(None) => {}
                Err(error) => g.error = Some(format!("设置读取失败，已载入默认值：{}", error.message)),
            }
            if let Some(error) = history_error {
                g.log(error);
            }
            g.history = Arc::new(history);
            g.history_persist_blocked = persist_blocked;
            g.legacy_reports = legacy_reports;
            g.drives = drives;
        }
        self.snapshot()
    }

    fn migrate_history(&self, path: &Path, reports: &[ImportReport]) -> Result<Vec<ImportSummary>, String> {
        let manifests = self.manifests_dir();
        let mut summaries = Vec::with_capacity(reports.len());
        for report in reports {
            if self.read_manifest(&report.manifest_path, &report.id).is_ok_and(|existing| &existing == report) {
                summaries.push(ImportSummary::from(report));
                continue;
            }
            let name = format!("{}.json", uuid::Uuid::new_v4().simple());
            let mut rebuilt = report.clone();
            rebuilt.manifest_path = manifests.join(&name).to_string_lossy().into_owned();
            write_new_json(&manifests, name.as_ref(), &rebuilt).map_err(|error| error.to_string())?;
            if self.read_manifest(&rebuilt.manifest_path, &report.id)? != rebuilt {
                return Err("重建的导入清单与原记录不一致".into());
            }
            summaries.push(ImportSummary::from(&rebuilt));
        }
        atomic_write_json(path, &summaries).map_err(|error| error.to_string())?;
        Ok(summaries)
    }

    pub fn refresh_drives(&self) -> EngineState {
        let drives = Arc::new(list_drives());
        self.lock_inner().drives = drives;
        self.snapshot()
    }

    pub fn update_settings(&self, mut next: AppSettings) -> Result<EngineState, String> {
        let _mutation = self.mutation();
        next.copy_mode = "dart".into();
        atomic_write_json(&self.data_dir.join("settings.json"), &next)
            .map_err(|error| format!("设置写入失败：{error}"))?;
        let batch_input = {
            let mut g = self.lock_inner();
            let changed_gap = g.settings.gap_minutes != next.gap_minutes;
            g.settings = next;
            changed_gap.then(|| (Arc::clone(&g.files), g.settings.gap_minutes))
        };
        if let Some((files, gap)) = batch_input {
            let batches = Arc::new(build_batches(&files, gap));
            self.lock_inner().batches = batches;
        }
        self.recompute_plan(false);
        Ok(self.snapshot())
    }

    pub fn select(&self, ids: Vec<String>, checked: bool) -> EngineState {
        let _mutation = self.mutation();
        {
            let mut g = self.lock_inner();
            for id in ids {
                if checked {
                    g.selected_ids.insert(id);
                } else {
                    g.selected_ids.remove(&id);
                }
            }
        }
        self.recompute_plan(false);
        self.snapshot()
    }

    pub fn start_scan(&self, app: AppHandle, source: String) -> Result<(), String> {
        let _mutation = self.mutation();
        {
            let mut g = self.lock_inner();
            self.begin(&mut g, "scan")?;
            g.source = source.clone();
            g.files = Arc::default();
            g.batches = Arc::default();
            g.selected_ids.clear();
            g.selected_count = 0;
            g.selected_bytes = 0;
            g.scan_warnings = Arc::default();
            g.scanned = false;
            g.plan = None;
            g.log(format!("{} 开始扫描：{source}", Local::now().to_rfc3339()));
        }
        self.spawn_task(app, "扫描", move |svc, app| {
            let out = match scan_media(&source, &svc.cancel_flag, |activity| {
                svc.emit_activity(app, activity);
            }) {
                Ok(out) => out,
                Err(error) => {
                    let _mutation = svc.mutation();
                    let mut g = svc.lock_inner();
                    g.log(format!("{} 扫描中断：{error}", Local::now().to_rfc3339()));
                    g.error = Some(error);
                    return;
                }
            };
            let drives = Arc::new(list_drives());
            let _mutation = svc.mutation();
            let settings = svc.lock_inner().settings.clone();
            let batches = Arc::new(build_batches(&out.files, settings.gap_minutes));
            let selected_ids = out.files.iter().map(|f| f.id.clone()).collect();
            let (next_settings, scan_note) = scan_settings_update(
                &settings,
                bound_device(&out.root, &drives, &settings).cloned(),
                crate::engine::core::detected_camera(&out.files),
            );
            let saved = next_settings.as_ref().map(|settings| {
                atomic_write_json(&svc.data_dir.join("settings.json"), settings)
            });
            let count = out.files.len();
            let mut g = svc.lock_inner();
            g.drives = drives;
            g.source = out.root;
            g.selected_ids = selected_ids;
            g.files = Arc::new(out.files);
            g.batches = batches;
            g.scan_warnings = Arc::new(out.warnings);
            g.scanned = true;
            if let Some(note) = scan_note {
                g.log(format!("{} {note}", Local::now().to_rfc3339()));
            }
            if let Some(settings) = next_settings {
                g.settings = settings;
            }
            if let Some(Err(error)) = saved {
                g.log(format!("设置写入失败：{error}"));
            }
            g.log(format!("{} 扫描完成：{count} 个素材", Local::now().to_rfc3339()));
        });
        Ok(())
    }

    pub fn start_import(&self, app: AppHandle, plan_id: String) -> Result<(), String> {
        let _mutation = self.mutation();
        let plan = self.lock_inner().plan.clone().ok_or("请先生成目录预览")?;
        if plan.id != plan_id {
            return Err("预览已过期，请等待预览刷新后再开始导入".into());
        }
        self.run_import(app, plan)
    }

    fn begin(&self, g: &mut CamServiceInner, operation: &str) -> Result<(), String> {
        if g.close_ready || g.shutdown_waiters > 0 {
            return Err("应用正在退出".into());
        }
        if self.is_busy() {
            return Err("任务进行中，请等待或取消当前任务".into());
        }
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.busy.store(true, Ordering::Release);
        g.operation = operation.into();
        g.operation_id += 1;
        g.cancel_requested = false;
        g.error = None;
        g.report = None;
        Ok(())
    }

    fn run_import(&self, app: AppHandle, plan: Arc<ArchivePlan>) -> Result<(), String> {
        let context = {
            let mut g = self.lock_inner();
            self.begin(&mut g, "import")?;
            g.last_plan = Some(Arc::clone(&plan));
            g.log(format!("{} 开始导入：{} 个素材", Local::now().to_rfc3339(), plan.entries.len()));
            import_summary_context(&g, plan.total_bytes)
        };
        self.spawn_task(app, "导入", move |svc, app| {
            let (report, manifest_result) = execute_import(&plan, &svc.manifests_dir(), &svc.cancel_flag, |activity| {
                svc.emit_activity(app, activity);
            });
            svc.record_import(report, manifest_result, context);
        });
        Ok(())
    }

    fn record_import(&self, mut report: ImportReport, manifest_result: io::Result<()>, context: ImportSummaryContext) {
        let _mutation = self.mutation();
        let persisted_history = {
            let mut g = self.lock_inner();
            if let Err(error) = manifest_result {
                g.log(format!("导入清单写入失败（{}）：{error}", report.manifest_path));
                if report.status == "completed" { report.status = "manifest_failed".into(); }
                let report = Arc::new(report);
                g.unsaved_reports.retain(|existing| existing.id != report.id);
                g.unsaved_meta.insert(report.id.clone(), context);
                g.unsaved_reports.insert(0, Arc::clone(&report));
                g.report = Some(report);
                return;
            }
            g.log(format!("{} 导入结束：{}", Local::now().to_rfc3339(), report.status));
            let summary = ImportSummary::recorded(&report, &context);
            g.unsaved_meta.remove(&report.id);
            g.report = Some(Arc::new(report));
            let history = Arc::make_mut(&mut g.history);
            history.retain(|entry| entry.id != summary.id);
            history.insert(0, summary);
            history.truncate(HISTORY_LIMIT);
            if g.history_persist_blocked {
                g.log("历史文件写入已停用，新的导入清单已单独保存".into());
                return;
            }
            Arc::clone(&g.history)
        };
        if let Err(error) = atomic_write_json(&self.data_dir.join("history.json"), &persisted_history) {
            self.lock_inner().log(format!("导入记录写入失败：{error}"));
        }
    }

    pub fn save_unsaved_manifest(&self, id: &str) -> Result<EngineState, String> {
        let _mutation = self.mutation();
        let (report, context) = {
            let g = self.lock_inner();
            let report = g.unsaved_reports.iter().find(|entry| entry.id == id).cloned()
                .ok_or_else(|| "未找到待保存的导入清单".to_string())?;
            let context = g.unsaved_meta.get(&report.id).cloned();
            (report, context)
        };
        let manifests = self.manifests_dir();
        let name = format!("{}.json", uuid::Uuid::new_v4().simple());
        let mut saved = (*report).clone();
        if saved.status == "manifest_failed" {
            saved.status = "completed".into();
        }
        saved.manifest_path = manifests.join(&name).to_string_lossy().into_owned();
        write_new_json(&manifests, name.as_ref(), &saved)
            .map_err(|error| format!("导入清单保存失败：{error}"))?;
        if self.read_manifest(&saved.manifest_path, &saved.id)? != saved {
            return Err("保存后的导入清单内容校验不一致".into());
        }
        let persisted_history = {
            let mut g = self.lock_inner();
            g.unsaved_reports.retain(|entry| entry.id != saved.id);
            g.unsaved_meta.remove(&saved.id);
            let summary = match context.as_ref() {
                Some(context) => ImportSummary::recorded(&saved, context),
                None => ImportSummary::from(&saved),
            };
            let saved = Arc::new(saved);
            if g.report.as_ref().is_some_and(|current| current.id == saved.id) {
                g.report = Some(Arc::clone(&saved));
            }
            let history = Arc::make_mut(&mut g.history);
            history.retain(|entry| entry.id != saved.id);
            history.insert(0, summary);
            history.truncate(HISTORY_LIMIT);
            g.log(format!("导入清单已补存：{}", saved.manifest_path));
            if g.history_persist_blocked {
                None
            } else {
                Some(Arc::clone(&g.history))
            }
        };
        if let Some(history) = persisted_history {
            if let Err(error) = atomic_write_json(&self.data_dir.join("history.json"), &history) {
                self.lock_inner().log(format!("导入记录写入失败：{error}"));
            }
        }
        Ok(self.snapshot())
    }

    fn spawn_task<F>(&self, app: AppHandle, name: &'static str, task: F)
    where
        F: FnOnce(&Self, &AppHandle) + Send + 'static,
    {
        let svc = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                svc.publish(&app);
                task(&svc, &app);
            }));
            let _mutation = svc.mutation();
            let result = result.and_then(|()| catch_unwind(AssertUnwindSafe(|| svc.recompute_plan(true))));
            {
                let mut g = svc.lock_inner();
                if let Err(panic) = result {
                    let detail = panic.downcast_ref::<String>().map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("未知错误");
                    let error = format!("{name}任务异常中断：{detail}");
                    g.log(format!("{} {error}", Local::now().to_rfc3339()));
                    g.error = Some(error);
                }
                g.operation.clear();
                g.cancel_requested = false;
                svc.busy.store(false, Ordering::Release);
                svc.idle.notify_all();
            }
            svc.publish(&app);
        });
    }

    fn recompute_plan(&self, finishing_task: bool) {
        let g = self.lock_inner();
        if !g.scanned || (self.is_busy() && !finishing_task) {
            return;
        }
        let files = Arc::clone(&g.files);
        let chosen: Vec<_> = files.iter().filter(|file| {
            g.selected_ids.contains(&file.id) && g.settings.categories.contains(&file.category)
        }).collect();
        let settings = g.settings.clone();
        let source = g.source.clone();
        drop(g);
        let total_bytes = chosen.iter().map(|file| file.size).sum();
        let plan = if chosen.is_empty() || settings.destination.trim().is_empty()
            || settings.project.trim().is_empty() || settings.device.trim().is_empty() {
            Ok(None)
        } else {
            build_plan_refs(&source, &chosen, &settings).map(|plan| Some(Arc::new(plan)))
        };
        let mut g = self.lock_inner();
        g.selected_count = chosen.len();
        g.selected_bytes = total_bytes;
        match plan {
            Ok(plan) => {
                g.plan = plan;
                g.error = None;
            }
            Err(error) => {
                g.plan = None;
                g.error = Some(error);
            }
        }
    }

    pub fn retry(&self, app: AppHandle) -> Result<(), String> {
        let _mutation = self.mutation();
        let (last, report) = {
            let g = self.lock_inner();
            if self.is_busy() {
                return Err("任务进行中，请等待或取消当前任务".into());
            }
            (g.last_plan.clone().ok_or("没有可重试的导入任务")?,
             g.report.clone().ok_or("没有可重试的导入记录")?)
        };
        let failed_sources: HashSet<_> = report.entries.iter()
            .filter(|e| e.status == "failed" || e.status == "cancelled")
            .map(|e| e.source.as_str()).collect();
        let entries: Vec<_> = last.entries.iter()
            .filter(|e| failed_sources.contains(e.source.as_str())).cloned().collect();
        if entries.is_empty() {
            return Err("没有需要重试的未完成文件".into());
        }
        let total_bytes = entries.iter().map(|e| e.size).sum::<u64>();
        let root = nearest_existing_dir(Path::new(&last.root))?;
        let free_bytes = disk_space(&root).map(|space| space.0);
        if free_bytes.is_some_and(|free| free < total_bytes.saturating_add(1024 * 1024)) {
            return Err("目标磁盘空间不足，请更换目标目录或减少素材".into());
        }
        let plan = ArchivePlan {
            id: uuid::Uuid::new_v4().simple().to_string(),
            root: last.root.clone(),
            free_bytes,
            total_bytes,
            warnings: Vec::new(),
            entries,
        };
        self.run_import(app, Arc::new(plan))
    }

    fn begin_aux_task(&self, operation: &str, log_line: String) -> Result<(), String> {
        let _mutation = self.mutation();
        let mut g = self.lock_inner();
        self.begin_aux(&mut g, operation)?;
        g.log(log_line);
        Ok(())
    }

    fn begin_aux(&self, g: &mut CamServiceInner, operation: &str) -> Result<(), String> {
        if g.close_ready || g.shutdown_waiters > 0 {
            return Err("应用正在退出".into());
        }
        if self.is_busy() {
            return Err("任务进行中，请等待或取消当前任务".into());
        }
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.busy.store(true, Ordering::Release);
        g.operation = operation.into();
        g.operation_id += 1;
        g.cancel_requested = false;
        g.error = None;
        Ok(())
    }

    fn finish_aux_result(&self, name: &str, result: Result<String, String>) -> Result<String, String> {
        let _mutation = self.mutation();
        {
            let mut g = self.lock_inner();
            match &result {
                Ok(message) => g.log(format!("{} {name}完成：{message}", Local::now().to_rfc3339())),
                Err(error) => {
                    g.log(format!("{} {name}失败：{error}", Local::now().to_rfc3339()));
                    g.error = Some(error.clone());
                }
            }
            g.operation.clear();
            g.cancel_requested = false;
            self.busy.store(false, Ordering::Release);
            self.idle.notify_all();
        }
        result
    }

    pub fn backup(&self, app: AppHandle, id: String, destination: String) -> Result<String, String> {
        self.begin_aux_task("backup", format!("{} 开始备份：{id}", Local::now().to_rfc3339()))?;
        self.publish(&app);
        self.emit_activity(&app, TransferActivity {
            kind: "backup".into(), label: "正在准备备份".into(), ..Default::default()
        });
        let result = catch_aux("备份", || {
            let report = self.history_detail(&id)?;
            crate::engine::backup::run(&report, &destination, self.cancel_flag.as_ref(), |activity| {
                self.emit_activity(&app, activity)
            })
        });
        let result = self.finish_aux_result("备份", result);
        self.publish(&app);
        result
    }

    pub fn export_reports(&self, app: AppHandle, id: String) -> Result<String, String> {
        self.begin_aux_task("reports", format!("{} 开始导出传输报告：{id}", Local::now().to_rfc3339()))?;
        self.publish(&app);
        self.emit_activity(&app, TransferActivity {
            kind: "reports".into(), label: "正在导出传输报告".into(), ..Default::default()
        });
        let result = catch_aux("报告导出", || {
            let report = self.history_detail(&id)?;
            crate::engine::reports::export(&report, self.cancel_flag.as_ref())
        });
        let result = self.finish_aux_result("报告导出", result);
        self.publish(&app);
        result
    }

    pub fn cancel(&self, app: &AppHandle) {
        {
            let mut g = self.lock_inner();
            if self.is_busy() {
                self.cancel_flag.store(true, Ordering::Relaxed);
                g.cancel_requested = true;
            }
        }
        self.publish(app);
    }

    pub fn clear_error(&self, app: &AppHandle) {
        self.lock_inner().error = None;
        self.publish(app);
    }

    pub fn shutdown(&self, timeout: Duration) -> Result<(), String> {
        let mut g = self.lock_inner();
        g.shutdown_waiters += 1;
        if self.is_busy() {
            self.cancel_flag.store(true, Ordering::Relaxed);
            g.cancel_requested = true;
        }
        let (mut g, _) = self.idle.wait_timeout_while(g, timeout, |_| self.is_busy())
            .unwrap_or_else(|e| e.into_inner());
        g.shutdown_waiters -= 1;
        if self.is_busy() {
            return Err("任务仍在清理或保存，请稍后再次退出".into());
        }
        g.close_ready = true;
        Ok(())
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub fn can_close(&self) -> bool {
        self.lock_inner().close_ready && !self.is_busy()
    }

    pub fn manifests_dir(&self) -> PathBuf {
        self.data_dir.join("manifests")
    }

    pub fn history_detail(&self, id: &str) -> Result<ImportReport, String> {
        let path = {
            let g = self.lock_inner();
            if let Some(report) = g.unsaved_reports.iter().find(|report| report.id == id)
                .or_else(|| g.legacy_reports.iter().find(|report| report.id == id)) {
                return Ok((**report).clone());
            }
            g.history.iter().find(|entry| entry.id == id)
                .ok_or("导入记录不存在")?.manifest_path.clone()
        };
        self.read_manifest(&path, id)
    }

    fn read_manifest(&self, path: &str, id: &str) -> Result<ImportReport, String> {
        let manifests = self.manifests_dir();
        let relative = Path::new(path).strip_prefix(&manifests).map_err(|_| "导入清单路径超出清单目录")?;
        let filename = relative.to_str().filter(|name| {
            !name.is_empty() && *name != "." && *name != ".." && !name.ends_with(['.', ' '])
                && !name.contains(['/', '\\', ':']) && !name.chars().any(char::is_control)
        }).ok_or("导入清单文件名无效")?;
        let file = Directory::open(&manifests, false).and_then(|directory| directory.read_regular(filename.as_ref()))
            .map_err(|error| format!("无法读取导入清单：{error}"))?;
        let report: ImportReport = serde_json::from_reader(io::BufReader::new(file))
            .map_err(|error| format!("无法解析导入清单：{error}"))?;
        if report.id != id {
            return Err("导入清单与所选记录不一致".into());
        }
        Ok(report)
    }
}

impl CamServiceInner {
    fn log(&mut self, line: String) {
        if self.logs.len() == LOG_LIMIT {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }
}

fn scan_settings_update(
    settings: &AppSettings,
    bound: Option<String>,
    detected: Option<String>,
) -> (Option<AppSettings>, Option<String>) {
    let bound = bound.map(|device| device.trim().to_owned()).filter(|device| !device.is_empty());
    let detected = detected.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty());
    match (bound, detected) {
        (Some(device), detected) => {
            let note = match detected {
                Some(candidate) if candidate != device => format!(
                    "已按卷序列号自动匹配相机：{device}；检测到的相机名称：{candidate} 未覆盖卷绑定"
                ),
                _ => format!("已按卷序列号自动匹配相机：{device}"),
            };
            (Some(AppSettings { device, ..settings.clone() }), Some(note))
        }
        (None, Some(candidate)) if settings.device.trim().is_empty() => (
            Some(AppSettings { device: candidate.clone(), ..settings.clone() }),
            Some(format!("未找到卷绑定，已自动识别并填写相机名称：{candidate}")),
        ),
        (None, Some(candidate)) if settings.device.trim() != candidate => (
            None,
            Some(format!("检测到相机名称建议：{candidate}，已保留当前相机名称：{}", settings.device.trim())),
        ),
        _ => (None, None),
    }
}

fn catch_aux(name: &str, task: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    match catch_unwind(AssertUnwindSafe(task)) {
        Ok(result) => result,
        Err(panic) => {
            let detail = panic.downcast_ref::<String>().map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("未知错误");
            Err(format!("{name}任务异常中断：{detail}"))
        }
    }
}

fn import_summary_context(g: &CamServiceInner, total_bytes: u64) -> ImportSummaryContext {
    let source = g.source.trim();
    let source = if source.is_empty() {
        let camera = g.settings.device.trim();
        (!camera.is_empty()).then(|| camera.to_string())
    } else {
        Some(source.to_string())
    };
    ImportSummaryContext { source, total_bytes }
}

fn bound_device<'a>(source: &str, drives: &[DriveInfo], settings: &'a AppSettings) -> Option<&'a String> {
    let root = comparison_path(Path::new(source));
    let drive = drives.iter().filter(|drive| !drive.network && !drive.serial.is_empty())
        .map(|drive| (comparison_path(Path::new(&drive.path)), drive))
        .filter(|(path, _)| root.starts_with(path))
        .max_by_key(|(path, _)| path.components().count())?;
    settings.bindings.get(&drive.1.serial)
}

enum StoredHistory {
    Summaries(Vec<ImportSummary>),
    Legacy(Vec<ImportReport>),
}

struct ConfigReadError {
    message: String,
    preserve_original: bool,
}

fn read_config<T>(path: &Path, decode: impl FnOnce(&[u8]) -> serde_json::Result<T>) -> Result<Option<T>, ConfigReadError> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ConfigReadError { message: error.to_string(), preserve_original: true }),
    };
    match decode(&raw) {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            let backup = path.with_extension(format!("json.corrupt.{}.bak", Local::now().timestamp_nanos_opt().unwrap_or_default()));
            let failure = fs::rename(path, &backup).err();
            Err(ConfigReadError {
                preserve_original: failure.is_some(),
                message: failure.map_or_else(|| error.to_string(), |backup_error| format!("{error}，备份失败：{backup_error}")),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_binding_uses_the_local_drive_with_the_longest_matching_path() {
        let mut settings = AppSettings::default();
        settings.bindings = [("CARD".into(), "相机".into()), ("NET".into(), "网络设备".into())].into();
        let base = std::env::temp_dir();
        let drive = |name: &str, serial: &str, network: bool| DriveInfo {
            path: base.join(name).to_string_lossy().into_owned(),
            label: String::new(), serial: serial.into(), removable: !network,
            network, free: None, total: None,
        };
        let drives = vec![drive("Card", "CARD", false), drive("Network", "NET", true)];
        for name in ["Network", "Card-backup"] {
            let source = base.join(name).join("DCIM");
            assert!(bound_device(&source.to_string_lossy(), &drives, &settings).is_none());
        }
        let directory = if cfg!(any(windows, target_os = "macos")) { "cARD" } else { "Card" };
        let source = base.join(directory).join("DCIM");
        assert_eq!(bound_device(&source.to_string_lossy(), &drives, &settings).map(String::as_str), Some("相机"));
    }

    fn test_service() -> (CamService, PathBuf) {
        let mut service = CamService::new();
        let base = std::env::temp_dir().join(format!("cam-test-history-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&base).unwrap();
        service.data_dir = Arc::new(base.clone());
        (service, base)
    }

    fn test_report(id: &str, manifest: &Path) -> ImportReport {
        ImportReport {
            id: id.into(), status: "completed".into(), root: String::new(), started: String::new(),
            finished: String::new(), engine: "dart".into(), manifest_path: manifest.to_string_lossy().into_owned(), entries: vec![ReportEntry {
                source: "clip.mp4".into(), destination: "archived.mp4".into(), size: 42,
                status: "success".into(), sha256: String::new(), error: String::new(),
            }],
        }
    }

    fn test_context(source: &str, total_bytes: u64) -> ImportSummaryContext {
        ImportSummaryContext {
            source: (!source.is_empty()).then(|| source.to_string()),
            total_bytes,
        }
    }

    fn mixed_report(id: &str, manifest: &Path) -> ImportReport {
        let entry = |index: usize, status: &str| ReportEntry {
            source: format!("card/source-{index}.bin"),
            destination: format!("dest/target-{index}.bin"),
            size: 10 + index as u64,
            status: status.into(), sha256: String::new(), error: String::new(),
        };
        ImportReport {
            id: id.into(), status: "partial".into(), root: "dest".into(), started: String::new(),
            finished: String::new(), engine: "dart".into(),
            manifest_path: manifest.to_string_lossy().into_owned(),
            entries: vec![
                entry(0, "success"), entry(1, "skipped"), entry(2, "success"),
                entry(3, "failed"), entry(4, "cancelled"),
            ],
        }
    }

    #[test]
    fn summary_context_counts_published_and_verified_without_staging_or_old_inference() {
        let report = mixed_report("mixed", Path::new("unused.json"));
        let legacy = ImportSummary::from(&report);
        assert_eq!(legacy.success_count, 2);
        assert_eq!(legacy.skipped_count, 1);
        assert_eq!(legacy.failed_count, 1);
        assert_eq!(legacy.cancelled_count, 1);
        assert_eq!(legacy.copied_count, None);
        assert_eq!(legacy.verified_count, None);
        assert_eq!(legacy.source, None);
        assert_eq!(legacy.total_bytes, None);

        let context = test_context("card-root", 777);
        let recorded = ImportSummary::recorded(&report, &context);
        assert!(recorded.manifest_saved);
        assert_eq!(recorded.copied_count, Some(2));
        assert_eq!(recorded.verified_count, Some(3));
        assert_eq!(recorded.source.as_deref(), Some("card-root"));
        assert_eq!(recorded.total_bytes, Some(777));
        let json = serde_json::to_value(&recorded).unwrap();
        assert_eq!(json["copiedCount"], 2);
        assert_eq!(json["verifiedCount"], 3);
        assert_eq!(json["source"], "card-root");
        assert_eq!(json["totalBytes"], 777);
        let legacy_json = serde_json::to_value(&legacy).unwrap();
        assert!(legacy_json["copiedCount"].is_null());
        assert!(legacy_json["verifiedCount"].is_null());
        assert!(legacy_json["source"].is_null());
        assert!(legacy_json["totalBytes"].is_null());

        let unsaved = ImportSummary::unsaved(&report, Some(&context));
        assert!(!unsaved.manifest_saved);
        assert_eq!(unsaved.copied_count, Some(2));
        assert_eq!(unsaved.verified_count, Some(3));
        assert_eq!(unsaved.source.as_deref(), Some("card-root"));
        assert_eq!(unsaved.total_bytes, Some(777));
        let unwrapped = ImportSummary::unsaved(&report, None);
        assert_eq!(unwrapped.copied_count, None);
        assert_eq!(unwrapped.source, None);
    }

    #[test]
    fn import_summary_context_prefers_source_root_then_camera_name() {
        let mut g = CamServiceInner::default();
        g.source = " /card/DCIM ".into();
        g.settings.device = "A7C2".into();
        assert_eq!(import_summary_context(&g, 99), ImportSummaryContext {
            source: Some("/card/DCIM".into()), total_bytes: 99,
        });
        g.source = "  ".into();
        assert_eq!(import_summary_context(&g, 42).source.as_deref(), Some("A7C2"));
        g.settings.device = String::new();
        assert_eq!(import_summary_context(&g, 0).source, None);
    }

    #[test]
    fn old_summaries_load_without_import_context_or_inferred_counts() {
        let (service, base) = test_service();
        let history = base.join("history.json");
        fs::write(&history, br#"[{"id":"old","status":"completed","started":"","finished":"","root":"dest","engine":"dart","manifestPath":"old.json","entryCount":3,"successCount":2,"skippedCount":1,"failedCount":0,"cancelledCount":0}]"#).unwrap();
        let snapshot = service.initialize();
        let summary = &snapshot.history[0];
        assert_eq!(summary.id, "old");
        assert!(summary.manifest_saved);
        assert_eq!(summary.copied_count, None);
        assert_eq!(summary.verified_count, None);
        assert_eq!(summary.source, None);
        assert_eq!(summary.total_bytes, None);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn unsaved_and_save_retry_preserve_import_context() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        fs::write(&manifests, b"blocks manifest directory creation").unwrap();
        let report = mixed_report("job", &manifests.join("job.json"));
        service.record_import(
            report,
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "disk readonly")),
            test_context("card-root", 777),
        );
        {
            let mut g = service.lock_inner();
            g.source = "/other-source".into();
            g.settings.device = "OtherCam".into();
        }
        let snapshot = service.snapshot();
        let summary = snapshot.history.iter().find(|entry| entry.id == "job").unwrap();
        assert!(!summary.manifest_saved);
        assert_eq!(summary.status, "partial");
        assert_eq!(summary.copied_count, Some(2));
        assert_eq!(summary.verified_count, Some(3));
        assert_eq!(summary.source.as_deref(), Some("card-root"));
        assert_eq!(summary.total_bytes, Some(777));

        assert!(service.save_unsaved_manifest("job").is_err());
        let snapshot = service.snapshot();
        let summary = snapshot.history.iter().find(|entry| entry.id == "job").unwrap();
        assert_eq!(summary.source.as_deref(), Some("card-root"));
        assert_eq!(summary.total_bytes, Some(777));

        fs::remove_file(&manifests).unwrap();
        let saved_state = service.save_unsaved_manifest("job").unwrap();
        let summary = saved_state.history.iter().find(|entry| entry.id == "job").unwrap();
        assert!(summary.manifest_saved);
        assert_eq!(summary.status, "partial");
        assert_eq!(summary.copied_count, Some(2));
        assert_eq!(summary.verified_count, Some(3));
        assert_eq!(summary.source.as_deref(), Some("card-root"));
        assert_eq!(summary.total_bytes, Some(777));

        let detail = service.history_detail("job").unwrap();
        let manifest_json = fs::read_to_string(&detail.manifest_path).unwrap();
        assert!(!manifest_json.contains("copiedCount"));
        assert!(!manifest_json.contains("verifiedCount"));
        assert!(!manifest_json.contains("totalBytes"));

        let reloaded = service.initialize();
        let summary = &reloaded.history[0];
        assert_eq!(summary.id, "job");
        assert_eq!(summary.copied_count, Some(2));
        assert_eq!(summary.verified_count, Some(3));
        assert_eq!(summary.source.as_deref(), Some("card-root"));
        assert_eq!(summary.total_bytes, Some(777));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn legacy_history_rebuilds_corrupt_missing_and_mismatched_manifests() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        fs::create_dir(&manifests).unwrap();
        let corrupt = manifests.join("corrupt.json");
        let wrong = manifests.join("wrong.json");
        let missing = manifests.join("missing.json");
        fs::write(&corrupt, b"invalid JSON").unwrap();
        atomic_write_json(&wrong, &test_report("someone-else", &wrong)).unwrap();
        let incomplete_path = manifests.join("incomplete.json");
        let complete = test_report("same-id", &incomplete_path);
        let incomplete = ImportReport { entries: Vec::new(), ..complete.clone() };
        atomic_write_json(&incomplete_path, &incomplete).unwrap();
        let complete_path = manifests.join("complete.json");
        let exact = test_report("exact", &complete_path);
        atomic_write_json(&complete_path, &exact).unwrap();
        let reports = [test_report("old", &corrupt), test_report("mismatched", &wrong), test_report("missing", &missing), complete, exact];
        let history_path = base.join("history.json");
        atomic_write_json(&history_path, &reports).unwrap();
        let snapshot = service.initialize();
        for (summary, original) in snapshot.history.iter().zip(&reports) {
            assert_eq!(summary.success_count, 1);
            assert_eq!(summary.copied_count, None);
            assert_eq!(summary.verified_count, None);
            assert_eq!(summary.source, None);
            assert_eq!(summary.total_bytes, None);
            assert_eq!(summary.manifest_path == original.manifest_path, original.id == "exact");
            let mut rebuilt = service.history_detail(&summary.id).unwrap();
            rebuilt.manifest_path.clone_from(&original.manifest_path);
            assert_eq!(&rebuilt, original);
        }
        assert!(!fs::read_to_string(&history_path).unwrap().contains("entries"));
        fs::write(base.join("settings.json"), b"broken JSON").unwrap();
        assert!(service.initialize().error.is_some());
        assert!(fs::read_dir(&base).unwrap().flatten().any(|entry| {
            entry.file_name().to_string_lossy().contains("settings.json.corrupt.")
        }));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn failed_manifest_writes_keep_legacy_history_and_import_detail() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        fs::write(&manifests, b"blocks manifest directory creation").unwrap();
        let history = base.join("history.json");
        atomic_write_json(&history, &[test_report("old", &manifests.join("old.json"))]).unwrap();
        let original = fs::read(&history).unwrap();
        let snapshot = service.initialize();
        assert_eq!(snapshot.history.len(), 1);
        assert!(snapshot.logs.iter().any(|line| line.contains("迁移失败")));
        assert_eq!(service.history_detail("old").unwrap().entries[0].size, 42);
        let plan = ArchivePlan { id: String::new(), root: base.to_string_lossy().into_owned(), free_bytes: None,
            total_bytes: 0, warnings: Vec::new(), entries: Vec::new() };
        let (report, written) = execute_import(&plan, &manifests, &service.cancel_flag, |_| {});
        let id = report.id.clone();
        assert!(written.is_err());
        service.record_import(report, written, test_context("card-root", 0));
        assert_eq!(fs::read(&history).unwrap(), original);
        let snapshot = service.snapshot();
        assert_eq!(snapshot.history.len(), 2);
        assert!(!snapshot.history[0].manifest_saved);
        assert_eq!(snapshot.history[0].status, "manifest_failed");
        assert_eq!(service.history_detail(&id).unwrap().status, "manifest_failed");
        assert!(snapshot.logs.iter().any(|line| line.contains("导入清单写入失败")));

        // Starting another task must not discard the unsaved report, and retrying save recovers it.
        service.begin(&mut service.lock_inner(), "scan").unwrap();
        service.busy.store(false, Ordering::Release);
        service.lock_inner().operation.clear();
        assert_eq!(service.history_detail(&id).unwrap().status, "manifest_failed");
        fs::remove_file(&manifests).unwrap();
        let saved_state = service.save_unsaved_manifest(&id).unwrap();
        let saved_summary = saved_state.history.iter().find(|entry| entry.id == id).unwrap();
        assert!(saved_summary.manifest_saved);
        assert_eq!(saved_summary.status, "completed");
        assert_eq!(service.history_detail(&id).unwrap().status, "completed");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn unsaved_manifests_do_not_evict_saved_history_or_drop_past_limit_or_reinitialize() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        fs::create_dir(&manifests).unwrap();
        let mut saved_summaries = Vec::with_capacity(HISTORY_LIMIT);
        for index in 0..HISTORY_LIMIT {
            let id = format!("saved-{index:03}");
            let path = manifests.join(format!("{id}.json"));
            let report = test_report(&id, &path);
            atomic_write_json(&path, &report).unwrap();
            saved_summaries.push(ImportSummary::from(&report));
        }
        atomic_write_json(&base.join("history.json"), &saved_summaries).unwrap();
        assert_eq!(service.initialize().history.len(), HISTORY_LIMIT);

        for index in 0..(HISTORY_LIMIT + 1) {
            let id = format!("unsaved-{index:03}");
            let report = test_report(&id, &manifests.join(format!("{id}.json")));
            service.record_import(report, Err(io::Error::new(io::ErrorKind::PermissionDenied, "disk readonly")), test_context("card-root", 0));
        }

        // Re-initializing must keep all unsaved reports visible and all 100 saved summaries intact.
        let snapshot = service.initialize();
        assert_eq!(snapshot.history.len(), 2 * HISTORY_LIMIT + 1);
        assert_eq!(snapshot.history.iter().filter(|entry| !entry.manifest_saved).count(), HISTORY_LIMIT + 1);
        assert_eq!(snapshot.history.iter().filter(|entry| entry.manifest_saved).count(), HISTORY_LIMIT);
        assert_eq!(service.history_detail("unsaved-000").unwrap().status, "manifest_failed");
        assert_eq!(service.history_detail("saved-099").unwrap().entries[0].size, 42);

        let recovered = service.save_unsaved_manifest("unsaved-000").unwrap();
        assert_eq!(recovered.history.iter().filter(|entry| !entry.manifest_saved).count(), HISTORY_LIMIT);
        assert_eq!(recovered.history.iter().filter(|entry| entry.manifest_saved).count(), HISTORY_LIMIT);
        assert!(recovered.history.iter().any(|entry| entry.id == "unsaved-000" && entry.manifest_saved && entry.status == "completed"));
        fs::remove_dir_all(base).unwrap();
    }

    fn store_new_test_report(service: &CamService) {
        let directory = service.manifests_dir();
        let name = "fresh.json";
        let report = test_report("fresh", &directory.join(name));
        let written = write_new_json(&directory, name.as_ref(), &report);
        assert!(written.is_ok(), "{written:?}");
        service.record_import(report, written, test_context("card-root", 42));
        assert_eq!(service.history_detail("fresh").unwrap().entries[0].size, 42);
    }

    #[cfg(windows)]
    #[test]
    fn failed_history_backup_preserves_existing_data_after_unlock() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let (service, base) = test_service();
        let history = base.join("history.json");
        let original = b"invalid history with recoverable bytes";
        fs::write(&history, original).unwrap();
        let locked = fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(&history).unwrap();
        let snapshot = service.initialize();
        assert!(snapshot.logs.iter().any(|line| line.contains("备份失败") && line.contains("已停用历史文件写入")));
        drop(locked);
        store_new_test_report(&service);
        assert_eq!(fs::read(&history).unwrap(), original);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn history_read_io_error_blocks_later_overwrite() {
        let (service, base) = test_service();
        let history = base.join("history.json");
        fs::create_dir(&history).unwrap();
        let snapshot = service.initialize();
        assert!(snapshot.logs.iter().any(|line| line.contains("已停用历史文件写入")));
        fs::remove_dir(&history).unwrap();
        let recovered = b"data recovered by another process";
        fs::write(&history, recovered).unwrap();
        store_new_test_report(&service);
        assert_eq!(fs::read(&history).unwrap(), recovered);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn successfully_backed_up_history_allows_new_history() {
        let (service, base) = test_service();
        let history = base.join("history.json");
        let original = b"invalid history with recoverable bytes";
        fs::write(&history, original).unwrap();
        let snapshot = service.initialize();
        assert!(snapshot.logs.iter().any(|line| line.contains("已备份原文件")));
        store_new_test_report(&service);
        let summaries: Vec<ImportSummary> = serde_json::from_slice(&fs::read(&history).unwrap()).unwrap();
        assert_eq!(summaries[0].id, "fresh");
        let backup = fs::read_dir(&base).unwrap().flatten().find(|item| item.file_name().to_string_lossy().starts_with("history.json.corrupt.")).unwrap();
        assert_eq!(fs::read(backup.path()).unwrap(), original);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn history_rejects_paths_outside_manifests_and_linked_directory() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        let outside = base.join("outside");
        fs::create_dir(&outside).unwrap();
        let real = outside.join("one.json");
        atomic_write_json(&real, &test_report("outside", &real)).unwrap();
        for path in [real, manifests.join("..").join("outside").join("one.json"), manifests.join("nested\\one.json")] {
            let report = test_report("outside", &path);
            service.lock_inner().history = Arc::new(vec![ImportSummary::from(&report)]);
            assert!(service.history_detail("outside").is_err());
        }
        crate::engine::platform::test_directory_link(&outside, &manifests);
        let report = test_report("outside", &manifests.join("one.json"));
        service.lock_inner().history = Arc::new(vec![ImportSummary::from(&report)]);
        assert!(service.history_detail("outside").is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn history_rejects_manifest_file_symlink() {
        let (service, base) = test_service();
        let manifests = service.manifests_dir();
        fs::create_dir(&manifests).unwrap();
        let linked = manifests.join("linked.json");
        let real = base.join("real.json");
        let report = test_report("linked", &linked);
        atomic_write_json(&real, &report).unwrap();
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        service.lock_inner().history = Arc::new(vec![ImportSummary::from(&report)]);
        assert!(service.history_detail("linked").is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn scan_camera_suggestion_prefers_volume_binding_and_only_fills_blank_name() {
        let mut settings = AppSettings::default();
        settings.device = "旧相机".into();
        let (update, note) = scan_settings_update(&settings, Some("绑定相机".into()), Some("识别相机".into()));
        assert_eq!(update.as_ref().unwrap().device, "绑定相机");
        assert!(note.unwrap().contains("未覆盖卷绑定"));

        let mut blank = AppSettings::default();
        blank.device = "  ".into();
        let (update, note) = scan_settings_update(&blank, None, Some(" 识别相机 ".into()));
        assert_eq!(update.as_ref().unwrap().device, "识别相机");
        assert!(note.unwrap().contains("已自动识别并填写相机名称"));

        let mut named = AppSettings::default();
        named.device = "我的相机".into();
        let (update, note) = scan_settings_update(&named, None, Some("识别相机".into()));
        assert!(update.is_none());
        let note = note.unwrap();
        assert!(note.contains("识别相机") && note.contains("已保留当前相机名称：我的相机"), "{note}");

        let (update, note) = scan_settings_update(&named, Some("  ".into()), Some("我的相机".into()));
        assert!(update.is_none());
        assert!(note.is_none());
    }

    #[test]
    fn auxiliary_tasks_keep_report_and_retry_source_and_always_clear_busy() {
        let (service, base) = test_service();
        let report = Arc::new(mixed_report("previous", Path::new("unused.json")));
        let plan = Arc::new(ArchivePlan {
            id: "previous-plan".into(), root: "dest".into(), free_bytes: None,
            total_bytes: 0, warnings: Vec::new(), entries: Vec::new(),
        });
        {
            let mut g = service.lock_inner();
            g.report = Some(Arc::clone(&report));
            g.last_plan = Some(Arc::clone(&plan));
            g.operation_id = 7;
        }
        service.begin_aux_task("backup", "start backup".into()).unwrap();
        {
            let g = service.lock_inner();
            assert_eq!(g.operation, "backup");
            assert_eq!(g.operation_id, 8);
            assert!(g.report.is_some());
            assert!(g.last_plan.is_some());
            assert!(!g.cancel_requested);
        }
        assert!(service.is_busy());
        assert!(service.begin_aux_task("reports", "conflict".into()).is_err());
        let panicked = catch_aux("备份", || -> Result<String, String> { panic!("boom") });
        assert!(panicked.as_ref().unwrap_err().contains("异常中断"));
        assert!(service.finish_aux_result("备份", panicked).is_err());
        {
            let g = service.lock_inner();
            assert!(!service.is_busy());
            assert!(g.operation.is_empty());
            assert!(!g.cancel_requested);
            assert!(g.error.as_deref().unwrap().contains("异常中断"));
            assert_eq!(g.report.as_ref().unwrap().id, "previous");
            assert_eq!(g.last_plan.as_ref().unwrap().id, "previous-plan");
            assert!(g.logs.iter().any(|line| line.contains("备份失败")));
        }
        service.begin_aux_task("reports", "start reports".into()).unwrap();
        {
            let g = service.lock_inner();
            assert_eq!(g.operation, "reports");
            assert!(g.report.is_some());
            assert!(g.last_plan.is_some());
        }
        let finished = service.finish_aux_result("报告导出", Ok("exported".into())).unwrap();
        assert_eq!(finished, "exported");
        {
            let g = service.lock_inner();
            assert!(!service.is_busy());
            assert!(g.operation.is_empty());
            assert!(g.error.is_none());
            assert_eq!(g.report.as_ref().unwrap().id, "previous");
            assert_eq!(g.last_plan.as_ref().unwrap().id, "previous-plan");
        }
        service.begin_aux_task("backup", "shutdown".into()).unwrap();
        {
            let mut g = service.lock_inner();
            g.shutdown_waiters = 1;
        }
        assert!(service.finish_aux_result("备份", Err("取消".into())).is_err());
        {
            let mut g = service.lock_inner();
            g.shutdown_waiters = 0;
        }
        assert!(!service.is_busy());
        assert!(service.lock_inner().operation.is_empty());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn first_shutdown_timeout_preserves_another_waiters_close_cycle() {
        let service = CamService::new();
        service.begin(&mut service.lock_inner(), "scan").unwrap();
        std::thread::scope(|scope| {
            let second = scope.spawn(|| service.shutdown(Duration::from_secs(3)));
            let start = std::time::Instant::now();
            while service.lock_inner().shutdown_waiters == 0 {
                assert!(start.elapsed() < Duration::from_secs(2));
                std::thread::yield_now();
            }
            assert!(service.shutdown(Duration::ZERO).is_err());
            {
                let mut state = service.lock_inner();
                assert_eq!(state.shutdown_waiters, 1);
                service.busy.store(false, Ordering::Release);
                assert!(service.begin(&mut state, "import").is_err());
                service.idle.notify_all();
            }
            second.join().unwrap().unwrap();
            assert!(service.can_close());
        });
    }
}

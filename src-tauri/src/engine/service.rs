use crate::engine::core::{build_batches, build_plan_refs, execute_import, scan_media};
use crate::engine::models::*;
use crate::engine::platform::{data_directory, list_drives};
use chrono::Local;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub struct CamServiceInner {
    pub data_dir: PathBuf,
    pub settings: AppSettings,
    pub drives: Vec<DriveInfo>,
    pub files: Vec<MediaFile>,
    pub scan_warnings: Vec<String>,
    pub scanned: bool,
    pub selected_ids: HashSet<String>,
    pub plan: Option<ArchivePlan>,
    pub last_plan: Option<ArchivePlan>,
    pub report: Option<ImportReport>,
    pub history: Vec<ImportReport>,
    pub logs: Vec<String>,
    pub source: String,
    pub operation: String,
    pub cancel_requested: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct CamService {
    pub inner: Arc<Mutex<CamServiceInner>>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl CamService {
    pub fn new() -> Self {
        let data_dir = data_directory();
        Self {
            inner: Arc::new(Mutex::new(CamServiceInner {
                data_dir,
                settings: AppSettings::default(),
                drives: Vec::new(),
                files: Vec::new(),
                scan_warnings: Vec::new(),
                scanned: false,
                selected_ids: HashSet::new(),
                plan: None,
                last_plan: None,
                report: None,
                history: Vec::new(),
                logs: Vec::new(),
                source: String::new(),
                operation: String::new(),
                cancel_requested: false,
                error: None,
            })),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn snapshot(&self) -> EngineState {
        let g = self.inner.lock().unwrap();
        let chosen: Vec<&MediaFile> = g
            .files
            .iter()
            .filter(|f| g.selected_ids.contains(&f.id) && g.settings.categories.contains(&f.category))
            .collect();
        let selected_count = chosen.len();
        let selected_bytes: u64 = chosen.iter().map(|f| f.size).sum();
        let batches = build_batches(&g.files, g.settings.gap_minutes);

        EngineState {
            version: APP_VERSION.into(),
            protocol: 1,
            os: std::env::consts::OS.into(),
            data_directory: g.data_dir.to_string_lossy().to_string(),
            settings: g.settings.clone(),
            source: g.source.clone(),
            operation: g.operation.clone(),
            cancel_requested: g.cancel_requested,
            error: g.error.clone(),
            scanned: g.scanned,
            scan_warnings: g.scan_warnings.clone(),
            files: g.files.clone(),
            selected_ids: g.selected_ids.iter().cloned().collect(),
            selected_count,
            selected_bytes,
            batches,
            drives: g.drives.clone(),
            plan: g.plan.clone(),
            report: g.report.clone(),
            history: g.history.clone(),
            logs: g.logs.clone(),
        }
    }

    pub fn publish_snapshot(&self, app: &AppHandle) -> EngineState {
        let snap = self.snapshot();
        let _ = app.emit("cam://state", &snap);
        snap
    }

    pub fn publish(&self, app: &AppHandle) {
        let _ = self.publish_snapshot(app);
    }

    pub fn initialize(&self, app: &AppHandle) -> EngineState {
        {
            let mut g = self.inner.lock().unwrap();
            let _ = fs::create_dir_all(&g.data_dir);
            let settings_path = g.data_dir.join("settings.json");
            if let Ok(raw) = fs::read_to_string(&settings_path) {
                match serde_json::from_str::<AppSettings>(&raw) {
                    Ok(mut s) => {
                        if cfg!(not(windows)) && s.copy_mode != "dart" {
                            s.copy_mode = "dart".into();
                        }
                        g.settings = s;
                    }
                    Err(e) => {
                        g.error = Some(format!("设置读取失败，已载入默认值：{}", e));
                    }
                }
            }
            let history_path = g.data_dir.join("history.json");
            if let Ok(raw) = fs::read_to_string(&history_path) {
                if let Ok(h) = serde_json::from_str::<Vec<ImportReport>>(&raw) {
                    g.history = h;
                }
            }
            g.drives = list_drives();
        }
        self.publish_snapshot(app)
    }

    pub fn refresh_drives(&self, app: &AppHandle) -> EngineState {
        {
            let mut g = self.inner.lock().unwrap();
            g.drives = list_drives();
        }
        self.publish_snapshot(app)
    }

    pub fn update_settings(&self, app: &AppHandle, mut next: AppSettings) -> EngineState {
        {
            let mut g = self.inner.lock().unwrap();
            if cfg!(not(windows)) && next.copy_mode != "dart" {
                next.copy_mode = "dart".into();
            }
            g.settings = next.clone();
            let _ = fs::create_dir_all(&g.data_dir);
            if let Ok(json) = serde_json::to_string_pretty(&next) {
                let _ = fs::write(g.data_dir.join("settings.json"), json);
            }
        }
        self.recompute_plan();
        self.publish_snapshot(app)
    }

    pub fn select(&self, app: &AppHandle, ids: Vec<String>, checked: bool) -> EngineState {
        {
            let mut g = self.inner.lock().unwrap();
            for id in ids {
                if checked {
                    g.selected_ids.insert(id);
                } else {
                    g.selected_ids.remove(&id);
                }
            }
        }
        self.recompute_plan();
        self.publish_snapshot(app)
    }

    pub fn recompute_plan(&self) {
        let mut g = self.inner.lock().unwrap();
        g.plan = None;
        if !g.scanned {
            return;
        }
        // Destination, project, and device being blank is a normal "pending configuration" step
        // already guided by ImportJourney & TransferDock — do not surface as an error banner.
        if g.settings.destination.trim().is_empty()
            || g.settings.project.trim().is_empty()
            || g.settings.device.trim().is_empty()
        {
            g.error = None;
            return;
        }
        let chosen: Vec<&MediaFile> = g
            .files
            .iter()
            .filter(|f| g.selected_ids.contains(&f.id) && g.settings.categories.contains(&f.category))
            .collect();
        if chosen.is_empty() {
            g.error = None;
            return;
        }
        match build_plan_refs(&g.source, &chosen, &g.settings) {
            Ok(p) => {
                g.plan = Some(p);
                g.error = None;
            }
            Err(e) => {
                g.error = Some(e);
            }
        }
    }

    pub fn start_scan(&self, app: AppHandle, source: String) -> Result<(), String> {
        {
            let mut g = self.inner.lock().unwrap();
            if !g.operation.is_empty() {
                return Err("任务进行中，请等待或取消当前任务".into());
            }
            g.operation = "scan".into();
            g.cancel_requested = false;
            g.error = None;
            g.source = source.clone();
            g.plan = None;
            g.report = None;
            g.logs.push(format!("{} 开始扫描：{}", Local::now().to_rfc3339(), source));
        }
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.publish(&app);

        let svc = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let app_emit = app.clone();
            let res = scan_media(&source, &svc.cancel_flag, move |act| {
                let _ = app_emit.emit("cam://activity", &act);
            });
            {
                let mut g = svc.inner.lock().unwrap();
                match res {
                    Ok(out) => {
                        g.source = out.root;
                        g.selected_ids = out.files.iter().map(|f| f.id.clone()).collect();
                        g.files = out.files;
                        g.scan_warnings = out.warnings;
                        g.scanned = true;
                        g.error = None;
                        let count = g.files.len();
                        g.logs.push(format!("{} 扫描完成：{} 个素材", Local::now().to_rfc3339(), count));
                    }
                    Err(e) => {
                        g.error = Some(e.clone());
                        g.logs.push(format!("{} 扫描中断：{}", Local::now().to_rfc3339(), e));
                    }
                }
                g.operation.clear();
                g.cancel_requested = false;
            }
            svc.recompute_plan();
            svc.publish(&app);
        });
        Ok(())
    }

    pub fn start_import(&self, app: AppHandle, plan_id: String) -> Result<(), String> {
        let (plan, manifests_dir) = {
            let mut g = self.inner.lock().unwrap();
            if !g.operation.is_empty() {
                return Err("任务进行中，请等待或取消当前任务".into());
            }
            let Some(plan) = g.plan.clone() else {
                return Err("请先生成目录预览".into());
            };
            if plan.id != plan_id {
                return Err("预览已过期，请等待预览刷新后再开始导入".into());
            }
            g.operation = "import".into();
            g.cancel_requested = false;
            g.error = None;
            g.report = None;
            g.last_plan = Some(plan.clone());
            g.logs.push(format!("{} 开始导入：{} 个素材", Local::now().to_rfc3339(), plan.entries.len()));
            (plan, g.data_dir.join("manifests"))
        };
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.publish(&app);

        let svc = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let app_emit = app.clone();
            let report = execute_import(&plan, &manifests_dir, &svc.cancel_flag, move |act| {
                let _ = app_emit.emit("cam://activity", &act);
            });
            {
                let mut g = svc.inner.lock().unwrap();
                g.logs.push(format!("{} 导入结束：{}", Local::now().to_rfc3339(), report.status));
                g.report = Some(report.clone());
                g.history.insert(0, report);
                g.history.truncate(100);
                if let Ok(json) = serde_json::to_string_pretty(&g.history) {
                    let _ = fs::write(g.data_dir.join("history.json"), json);
                }
                g.operation.clear();
                g.cancel_requested = false;
            }
            svc.publish(&app);
        });
        Ok(())
    }

    pub fn retry(&self, app: AppHandle) -> Result<(), String> {
        let retry_plan = {
            let g = self.inner.lock().unwrap();
            if !g.operation.is_empty() {
                return Err("任务进行中，请等待或取消当前任务".into());
            }
            let Some(last) = &g.last_plan else {
                return Err("没有可重试的导入任务".into());
            };
            let Some(rep) = &g.report else {
                return Err("没有可重试的导入记录".into());
            };
            let failed_sources: HashSet<&str> = rep
                .entries
                .iter()
                .filter(|e| e.status == "failed" || e.status == "cancelled")
                .map(|e| e.source.as_str())
                .collect();
            let entries: Vec<PlanEntry> = last
                .entries
                .iter()
                .filter(|e| failed_sources.contains(e.source.as_str()))
                .cloned()
                .collect();
            if entries.is_empty() {
                return Err("没有需要重试的未完成文件".into());
            }
            let total_bytes = entries.iter().map(|e| e.size).sum();
            ArchivePlan {
                id: uuid::Uuid::new_v4().simple().to_string(),
                root: last.root.clone(),
                free_bytes: last.free_bytes,
                total_bytes,
                warnings: Vec::new(),
                entries,
            }
        };
        let pid = retry_plan.id.clone();
        {
            let mut g = self.inner.lock().unwrap();
            g.plan = Some(retry_plan);
        }
        self.start_import(app, pid)
    }

    pub fn cancel(&self, app: &AppHandle) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        {
            let mut g = self.inner.lock().unwrap();
            if !g.operation.is_empty() {
                g.cancel_requested = true;
            }
        }
        self.publish(app);
    }

    pub fn clear_error(&self, app: &AppHandle) {
        {
            let mut g = self.inner.lock().unwrap();
            g.error = None;
        }
        self.publish(app);
    }

    pub fn is_busy(&self) -> bool {
        !self.inner.lock().unwrap().operation.is_empty()
    }
}

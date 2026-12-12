use crate::engine::core::{build_batches, build_plan_refs, comparison_path, execute_import, scan_media};
use crate::engine::models::*;
use crate::engine::platform::{atomic_write_json, data_directory, list_drives};
use chrono::Local;
use std::collections::HashSet;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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

    fn lock_inner(&self) -> MutexGuard<'_, CamServiceInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> EngineState {
        let g = self.lock_inner();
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

    pub fn publish(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit("cam://state", &snap);
    }

    pub fn initialize(&self) -> EngineState {
        {
            let mut g = self.lock_inner();
            let _ = fs::create_dir_all(&g.data_dir);
            let settings_path = g.data_dir.join("settings.json");
            if let Ok(raw) = fs::read_to_string(&settings_path) {
                match serde_json::from_str::<AppSettings>(&raw) {
                    Ok(mut s) => {
                        s.copy_mode = "dart".into();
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
        self.snapshot()
    }

    pub fn refresh_drives(&self) -> EngineState {
        self.lock_inner().drives = list_drives();
        self.snapshot()
    }

    pub fn update_settings(&self, mut next: AppSettings) -> EngineState {
        {
            let mut g = self.lock_inner();
            next.copy_mode = "dart".into();
            g.settings = next;
            g.save_settings();
            g.recompute_plan();
        }
        self.snapshot()
    }

    pub fn select(&self, ids: Vec<String>, checked: bool) -> EngineState {
        {
            let mut g = self.lock_inner();
            for id in ids {
                if checked {
                    g.selected_ids.insert(id);
                } else {
                    g.selected_ids.remove(&id);
                }
            }
            g.recompute_plan();
        }
        self.snapshot()
    }

    pub fn start_scan(&self, app: AppHandle, source: String) -> Result<(), String> {
        {
            let mut g = self.lock_inner();
            if !g.operation.is_empty() {
                return Err("任务进行中，请等待或取消当前任务".into());
            }
            self.cancel_flag.store(false, Ordering::Relaxed);
            g.operation = "scan".into();
            g.cancel_requested = false;
            g.error = None;
            g.source = source.clone();
            g.files.clear();
            g.selected_ids.clear();
            g.scan_warnings.clear();
            g.scanned = false;
            g.plan = None;
            g.report = None;
            g.logs.push(format!("{} 开始扫描：{}", Local::now().to_rfc3339(), source));
        }

        self.spawn_task(app, "扫描", move |svc, app| {
            let res = scan_media(&source, &svc.cancel_flag, |act| {
                let _ = app.emit("cam://activity", &act);
            });
            let fresh_drives = if res.is_ok() { Some(list_drives()) } else { None };
            let mut g = svc.lock_inner();
            match res {
                Ok(out) => {
                    if let Some(drives) = fresh_drives {
                        g.drives = drives;
                    }
                    g.source = out.root;
                    g.selected_ids = out.files.iter().map(|f| f.id.clone()).collect();
                    g.files = out.files;
                    g.scan_warnings = out.warnings;
                    g.scanned = true;
                    g.apply_device_binding();
                    g.recompute_plan();
                    let count = g.files.len();
                    g.logs.push(format!("{} 扫描完成：{} 个素材", Local::now().to_rfc3339(), count));
                }
                Err(e) => {
                    g.error = Some(e.clone());
                    g.logs.push(format!("{} 扫描中断：{}", Local::now().to_rfc3339(), e));
                }
            }
        });
        Ok(())
    }

    pub fn start_import(&self, app: AppHandle, plan_id: String) -> Result<(), String> {
        let g = self.lock_inner();
        if !g.operation.is_empty() {
            return Err("任务进行中，请等待或取消当前任务".into());
        }
        let Some(plan) = g.plan.clone() else {
            return Err("请先生成目录预览".into());
        };
        if plan.id != plan_id {
            return Err("预览已过期，请等待预览刷新后再开始导入".into());
        }
        self.run_import(app, g, plan);
        Ok(())
    }

    fn run_import(&self, app: AppHandle, mut g: MutexGuard<'_, CamServiceInner>, plan: ArchivePlan) {
        self.cancel_flag.store(false, Ordering::Relaxed);
        g.operation = "import".into();
        g.cancel_requested = false;
        g.error = None;
        g.report = None;
        g.last_plan = Some(plan.clone());
        g.logs.push(format!("{} 开始导入：{} 个素材", Local::now().to_rfc3339(), plan.entries.len()));
        let manifests_dir = g.data_dir.join("manifests");
        drop(g);

        self.spawn_task(app, "导入", move |svc, app| {
            let (report, manifest_result) = execute_import(&plan, &manifests_dir, &svc.cancel_flag, |act| {
                let _ = app.emit("cam://activity", &act);
            });
            let mut g = svc.lock_inner();
            if let Err(e) = manifest_result {
                g.logs.push(format!("导入清单写入失败（{}）：{}", report.manifest_path, e));
            }
            g.logs.push(format!("{} 导入结束：{}", Local::now().to_rfc3339(), report.status));
            g.report = Some(report.clone());
            g.history.insert(0, report);
            g.history.truncate(100);
            if let Err(e) = atomic_write_json(&g.data_dir.join("history.json"), &g.history) {
                g.logs.push(format!("导入记录写入失败：{}", e));
            }
            if g.scanned {
                g.recompute_plan();
            }
        });
    }

    fn spawn_task<F>(&self, app: AppHandle, name: &'static str, task: F)
    where
        F: FnOnce(&Self, &AppHandle) + Send + 'static,
    {
        self.publish(&app);
        let svc = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let result = catch_unwind(AssertUnwindSafe(|| task(&svc, &app)));
            {
                let mut g = svc.lock_inner();
                if let Err(panic) = result {
                    let detail = panic.downcast_ref::<String>().map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("未知错误");
                    let error = format!("{}任务异常中断：{}", name, detail);
                    g.logs.push(format!("{} {}", Local::now().to_rfc3339(), error));
                    g.error = Some(error);
                }
                g.operation.clear();
                g.cancel_requested = false;
                svc.cancel_flag.store(false, Ordering::Relaxed);
            }
            svc.publish(&app);
        });
    }

    pub fn retry(&self, app: AppHandle) -> Result<(), String> {
        let g = self.lock_inner();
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
        let retry_plan = ArchivePlan {
            id: uuid::Uuid::new_v4().simple().to_string(),
            root: last.root.clone(),
            free_bytes: last.free_bytes,
            total_bytes: entries.iter().map(|e| e.size).sum(),
            warnings: Vec::new(),
            entries,
        };
        self.run_import(app, g, retry_plan);
        Ok(())
    }

    pub fn cancel(&self, app: &AppHandle) {
        {
            let mut g = self.lock_inner();
            if !g.operation.is_empty() {
                self.cancel_flag.store(true, Ordering::Relaxed);
                g.cancel_requested = true;
            }
        }
        self.publish(app);
    }

    pub fn clear_error(&self, app: &AppHandle) {
        {
            let mut g = self.lock_inner();
            g.error = None;
        }
        self.publish(app);
    }

    pub fn is_busy(&self) -> bool {
        !self.lock_inner().operation.is_empty()
    }
}

impl CamServiceInner {
    fn save_settings(&mut self) {
        if let Err(e) = atomic_write_json(&self.data_dir.join("settings.json"), &self.settings) {
            self.logs.push(format!("设置写入失败：{}", e));
        }
    }

    fn apply_device_binding(&mut self) {
        let root = comparison_path(Path::new(&self.source));
        let drive = self.drives.iter()
            .filter(|drive| !drive.network && !drive.serial.is_empty())
            .map(|drive| (comparison_path(Path::new(&drive.path)), drive))
            .filter(|(path, _)| root.starts_with(path))
            .max_by_key(|(path, _)| path.components().count());
        let Some(device) = drive.and_then(|(_, drive)| self.settings.bindings.get(&drive.serial)) else {
            return;
        };
        self.settings.device = device.clone();
        self.logs.push(format!("{} 已按卷序列号自动匹配设备：{}", Local::now().to_rfc3339(), device));
        self.save_settings();
    }

    fn recompute_plan(&mut self) {
        self.plan = None;
        if !self.scanned {
            return;
        }
        self.error = None;
        if self.settings.destination.trim().is_empty()
            || self.settings.project.trim().is_empty()
            || self.settings.device.trim().is_empty()
        {
            return;
        }
        let chosen: Vec<&MediaFile> = self
            .files
            .iter()
            .filter(|f| self.selected_ids.contains(&f.id) && self.settings.categories.contains(&f.category))
            .collect();
        if chosen.is_empty() {
            return;
        }
        match build_plan_refs(&self.source, &chosen, &self.settings) {
            Ok(p) => self.plan = Some(p),
            Err(e) => self.error = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_applies_and_persists_volume_binding_only_for_local_drives() {
        let svc = CamService::new();
        let mut g = svc.lock_inner();
        let base = std::env::temp_dir().join(format!("cam-test-binding-{}", uuid::Uuid::new_v4().simple()));
        g.data_dir = base.join("config");
        g.settings.device = "手动设备".into();
        g.settings.bindings = [
            ("CARD".into(), "相机".into()),
            ("NET".into(), "网络设备".into()),
            (String::new(), "无序列号设备".into()),
        ].into();
        let drive = |name: &str, serial: &str, network: bool| DriveInfo {
            path: base.join(name).to_string_lossy().into_owned(),
            label: String::new(),
            serial: serial.into(),
            removable: !network,
            network,
            free: None,
            total: None,
        };
        g.drives = vec![drive("Card", "CARD", false), drive("Network", "NET", true), drive("NoSerial", "", false)];

        for name in ["Network", "NoSerial", "Card-backup"] {
            g.source = base.join(name).join("DCIM").to_string_lossy().into_owned();
            g.apply_device_binding();
            assert_eq!(g.settings.device, "手动设备");
        }
        let directory = if cfg!(windows) { "cARD" } else { "Card" };
        g.source = base.join(directory).join("DCIM").to_string_lossy().into_owned();
        g.apply_device_binding();
        assert_eq!(g.settings.device, "相机");
        assert_eq!(g.logs.len(), 1);
        assert!(g.logs[0].contains("已按卷序列号自动匹配设备：相机"));
        let saved: AppSettings = serde_json::from_slice(&fs::read(g.data_dir.join("settings.json")).unwrap()).unwrap();
        assert_eq!(saved.device, "相机");
        assert_eq!(saved.bindings, g.settings.bindings);
        fs::remove_dir_all(base).unwrap();
    }
}

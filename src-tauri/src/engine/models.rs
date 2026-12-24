use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const APP_VERSION: &str = "4.2.2";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveRules {
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_layers")]
    pub layers: Vec<String>,
    #[serde(default = "default_true")]
    pub separate_photos: bool,
    #[serde(default = "default_true")]
    pub separate_sidecars: bool,
    #[serde(default)]
    pub rename_lrf: bool,
    #[serde(default)]
    pub filename: String,
    #[serde(default = "default_true")]
    pub preserve_sequences: bool,
    #[serde(default)]
    pub flatten_proxies: bool,
}

impl Default for ArchiveRules {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            layers: default_layers(),
            separate_photos: true,
            separate_sidecars: true,
            rename_lrf: false,
            filename: String::new(),
            preserve_sequences: true,
            flatten_proxies: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub device: String,
    #[serde(default = "default_gap")]
    pub gap_minutes: i32,
    #[serde(default = "default_categories")]
    pub categories: Vec<String>,
    #[serde(default)]
    pub rules: ArchiveRules,
    #[serde(default = "default_true")]
    pub sound: bool,
    #[serde(default)]
    pub bindings: BTreeMap<String, String>,
    #[serde(default = "default_copy_mode")]
    pub copy_mode: String,
    #[serde(default)]
    pub external_fast_copy_path: String,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
    #[serde(default)]
    pub watch_cards: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            destination: String::new(),
            project: String::new(),
            device: String::new(),
            gap_minutes: 90,
            categories: default_categories(),
            rules: ArchiveRules::default(),
            sound: true,
            bindings: BTreeMap::new(),
            copy_mode: default_copy_mode(),
            external_fast_copy_path: String::new(),
            theme_mode: default_theme_mode(),
            watch_cards: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFile {
    pub id: String,
    pub source: String,
    pub relative: String,
    pub name: String,
    pub size: u64,
    pub captured_ms: i64,
    pub date: String,
    pub date_source: String,
    pub date_label: String,
    pub category: String,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaBatch {
    pub id: String,
    pub date: String,
    pub start: String,
    pub end: String,
    pub bytes: u64,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub path: String,
    pub label: String,
    pub serial: String,
    pub removable: bool,
    pub network: bool,
    pub free: Option<u64>,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DestinationSpace {
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanEntry {
    pub id: String,
    pub source: String,
    pub destination: String,
    pub relative: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePlan {
    pub id: String,
    pub root: String,
    pub free_bytes: Option<u64>,
    pub total_bytes: u64,
    pub warnings: Vec<String>,
    pub entries: Vec<PlanEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReportEntry {
    pub source: String,
    pub destination: String,
    pub size: u64,
    pub status: String,
    pub sha256: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub id: String,
    pub status: String,
    pub started: String,
    pub finished: String,
    pub root: String,
    pub engine: String,
    pub manifest_path: String,
    pub entries: Vec<ReportEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub id: String,
    pub status: String,
    pub started: String,
    pub finished: String,
    pub root: String,
    pub engine: String,
    pub manifest_path: String,
    #[serde(default = "default_true")]
    pub manifest_saved: bool,
    pub entry_count: usize,
    pub success_count: usize,
    pub skipped_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    #[serde(default)]
    pub copied_count: Option<usize>,
    #[serde(default)]
    pub verified_count: Option<usize>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummaryContext {
    pub source: Option<String>,
    pub total_bytes: u64,
}

impl ImportSummary {
    pub fn unsaved(report: &ImportReport, context: Option<&ImportSummaryContext>) -> Self {
        let mut summary = Self::from(report);
        summary.manifest_saved = false;
        if let Some(context) = context {
            summary.apply_context(context);
        }
        summary
    }

    pub fn recorded(report: &ImportReport, context: &ImportSummaryContext) -> Self {
        let mut summary = Self::from(report);
        summary.apply_context(context);
        summary
    }

    fn apply_context(&mut self, context: &ImportSummaryContext) {
        self.copied_count = Some(self.success_count);
        self.verified_count = Some(self.success_count + self.skipped_count);
        self.source = context.source.clone();
        self.total_bytes = Some(context.total_bytes);
    }
}

impl From<&ImportReport> for ImportSummary {
    fn from(report: &ImportReport) -> Self {
        let mut summary = Self {
            id: report.id.clone(),
            status: report.status.clone(),
            started: report.started.clone(),
            finished: report.finished.clone(),
            root: report.root.clone(),
            engine: report.engine.clone(),
            manifest_path: report.manifest_path.clone(),
            manifest_saved: true,
            entry_count: report.entries.len(),
            success_count: 0,
            skipped_count: 0,
            failed_count: 0,
            cancelled_count: 0,
            copied_count: None,
            verified_count: None,
            source: None,
            total_bytes: None,
        };
        for entry in &report.entries {
            match entry.status.as_str() {
                "success" => summary.success_count += 1,
                "skipped" => summary.skipped_count += 1,
                "failed" => summary.failed_count += 1,
                "cancelled" => summary.cancelled_count += 1,
                _ => {}
            }
        }
        summary
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TransferActivity {
    pub kind: String,
    pub operation_id: u64,
    pub label: String,
    pub current: String,
    pub index: usize,
    pub count: usize,
    pub file_bytes: u64,
    pub file_total: u64,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub speed: f64,
    pub progress: f64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineState {
    pub version: String,
    pub protocol: i32,
    pub os: String,
    pub data_directory: String,
    pub sequence: u64,
    pub settings: AppSettings,
    pub source: String,
    pub operation: String,
    pub operation_id: u64,
    pub cancel_requested: bool,
    pub error: Option<String>,
    pub scanned: bool,
    pub scan_warnings: Arc<Vec<String>>,
    pub files: Arc<Vec<MediaFile>>,
    pub selected_ids: Vec<String>,
    pub selected_count: usize,
    pub selected_bytes: u64,
    pub batches: Arc<Vec<MediaBatch>>,
    pub drives: Arc<Vec<DriveInfo>>,
    pub plan: Option<Arc<ArchivePlan>>,
    pub report: Option<Arc<ImportReport>>,
    pub history: Arc<Vec<ImportSummary>>,
    pub logs: Vec<String>,
}

fn default_mode() -> String { "organized".into() }
fn default_layers() -> Vec<String> { vec!["project".into(), "device".into(), "date".into()] }
fn default_true() -> bool { true }
fn default_gap() -> i32 { 90 }
fn default_categories() -> Vec<String> { vec!["photo".into(), "video".into(), "proxy".into(), "sidecar".into()] }
fn default_copy_mode() -> String { "dart".into() }
fn default_theme_mode() -> String { "system".into() }

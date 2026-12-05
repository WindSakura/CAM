mod engine;

use engine::models::{AppSettings, EngineState};
use engine::service::CamService;
use std::path::Path;
use tauri::{AppHandle, Emitter, State, WindowEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
fn cam_initialize(app: AppHandle, service: State<'_, CamService>) -> EngineState {
    service.initialize(&app)
}

#[tauri::command]
fn cam_refresh_drives(app: AppHandle, service: State<'_, CamService>) -> EngineState {
    service.refresh_drives(&app)
}

#[tauri::command]
fn cam_settings(app: AppHandle, service: State<'_, CamService>, settings: AppSettings) -> EngineState {
    service.update_settings(&app, settings)
}

#[tauri::command]
fn cam_select(
    app: AppHandle,
    service: State<'_, CamService>,
    ids: Vec<String>,
    checked: bool,
) -> EngineState {
    service.select(&app, ids, checked)
}

#[tauri::command]
fn cam_scan(app: AppHandle, service: State<'_, CamService>, source: String) -> Result<(), String> {
    service.start_scan(app, source)
}

#[tauri::command]
fn cam_import(app: AppHandle, service: State<'_, CamService>, plan_id: String) -> Result<(), String> {
    service.start_import(app, plan_id)
}

#[tauri::command]
fn cam_retry(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    service.retry(app)
}

#[tauri::command]
fn cam_cancel(app: AppHandle, service: State<'_, CamService>) {
    service.cancel(&app);
}

#[tauri::command]
fn cam_clear_error(app: AppHandle, service: State<'_, CamService>) {
    service.clear_error(&app);
}

#[tauri::command]
fn cam_shutdown(app: AppHandle, service: State<'_, CamService>) {
    service.cancel(&app);
}

#[tauri::command]
async fn cam_choose_directory(app: AppHandle, title: String) -> Result<String, String> {
    let picked = app.dialog().file().set_title(&title).blocking_pick_folder();
    Ok(picked.map(|p| p.to_string()).unwrap_or_default())
}

#[tauri::command]
async fn cam_choose_file(
    app: AppHandle,
    title: String,
    filter_name: String,
    extensions: Vec<String>,
) -> Result<String, String> {
    let ext_refs: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
    let mut dialog = app.dialog().file().set_title(&title);
    if !ext_refs.is_empty() {
        dialog = dialog.add_filter(&filter_name, &ext_refs);
    }
    let picked = dialog.blocking_pick_file();
    Ok(picked.map(|p| p.to_string()).unwrap_or_default())
}

#[tauri::command]
async fn cam_save_text_file(
    app: AppHandle,
    title: String,
    default_name: String,
    content: String,
) -> Result<String, String> {
    let picked = app
        .dialog()
        .file()
        .set_title(&title)
        .set_file_name(&default_name)
        .blocking_save_file();
    if let Some(fp) = picked {
        let path_str = fp.to_string();
        std::fs::write(&path_str, content.as_bytes()).map_err(|e| format!("保存失败：{}", e))?;
        Ok(path_str)
    } else {
        Ok(String::new())
    }
}

#[tauri::command]
fn cam_open_directory(app: AppHandle, path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.is_dir() {
        return Err(format!("目录尚不存在：{}", path));
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| format!("打开目录失败：{}", e))
}

#[tauri::command]
fn cam_copy_clipboard(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard()
        .write_text(text)
        .map_err(|e| format!("复制到剪贴板失败：{}", e))
}

#[tauri::command]
fn cam_apply_theme(window: tauri::WebviewWindow, dark: bool) {
    #[cfg(windows)]
    engine::platform::apply_windows_titlebar_theme(&window, dark);
    #[cfg(not(windows))]
    {
        let _ = (window, dark);
    }
}

#[tauri::command]
fn cam_close_window(app: AppHandle) {
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let service = CamService::new();
    let close_guard = service.clone();

    tauri::Builder::default()
        .manage(service)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if close_guard.is_busy() {
                    api.prevent_close();
                    let _ = window.emit("cam://close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            cam_initialize,
            cam_refresh_drives,
            cam_settings,
            cam_select,
            cam_scan,
            cam_import,
            cam_retry,
            cam_cancel,
            cam_clear_error,
            cam_shutdown,
            cam_choose_directory,
            cam_choose_file,
            cam_save_text_file,
            cam_open_directory,
            cam_copy_clipboard,
            cam_apply_theme,
            cam_close_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running CAM Tauri application");
}

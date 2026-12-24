mod engine;

use engine::models::AppSettings;
use engine::platform::atomic_write_file;
use engine::service::CamService;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, RunEvent, State, WindowEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

async fn blocking<T: Send + 'static>(task: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task).await.map_err(|error| error.to_string())?
}

fn json_response(value: impl serde::Serialize) -> Result<Response, String> {
    serde_json::to_vec(&value).map(Response::new).map_err(|error| error.to_string())
}

#[tauri::command]
async fn cam_initialize(service: State<'_, CamService>) -> Result<Response, String> {
    service.connect_window();
    let svc = service.inner().clone();
    blocking(move || json_response(svc.initialize())).await
}

#[tauri::command]
async fn cam_refresh_drives(service: State<'_, CamService>) -> Result<Response, String> {
    let svc = service.inner().clone();
    blocking(move || json_response(svc.refresh_drives())).await
}

#[tauri::command]
async fn cam_poll_cards() -> Result<Response, String> {
    blocking(|| json_response(engine::cards::poll_cards())).await
}

#[tauri::command]
fn cam_show_window(window: tauri::WebviewWindow) -> Result<(), String> {
    window.show().map_err(|error| format!("显示窗口失败：{error}"))?;
    window.unminimize().map_err(|error| format!("恢复窗口失败：{error}"))?;
    window.set_focus().map_err(|error| format!("聚焦窗口失败：{error}"))?;
    Ok(())
}

#[tauri::command]
async fn cam_destination_space(path: String) -> Result<Response, String> {
    blocking(move || json_response(engine::core::destination_space(&path)?)).await
}

#[tauri::command]
async fn cam_archive_examples(settings: AppSettings) -> Result<Response, String> {
    blocking(move || json_response(engine::core::archive_examples(settings)?)).await
}

#[tauri::command]
async fn cam_settings(service: State<'_, CamService>, settings: AppSettings) -> Result<Response, String> {
    let svc = service.inner().clone();
    blocking(move || json_response(svc.update_settings(settings)?)).await
}

#[tauri::command]
async fn cam_select(service: State<'_, CamService>, ids: Vec<String>, checked: bool) -> Result<Response, String> {
    let svc = service.inner().clone();
    blocking(move || json_response(svc.select(ids, checked))).await
}

#[tauri::command]
async fn cam_history_detail(service: State<'_, CamService>, id: String) -> Result<Response, String> {
    let svc = service.inner().clone();
    blocking(move || json_response(svc.history_detail(&id)?)).await
}

#[tauri::command]
async fn cam_save_manifest(service: State<'_, CamService>, id: String) -> Result<Response, String> {
    let svc = service.inner().clone();
    blocking(move || json_response(svc.save_unsaved_manifest(&id)?)).await
}

#[tauri::command]
async fn cam_scan(app: AppHandle, service: State<'_, CamService>, source: String) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || svc.start_scan(app, source)).await
}

#[tauri::command]
async fn cam_import(app: AppHandle, service: State<'_, CamService>, plan_id: String) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || svc.start_import(app, plan_id)).await
}

#[tauri::command]
async fn cam_retry(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || svc.retry(app)).await
}

#[tauri::command]
async fn cam_backup(
    app: AppHandle,
    service: State<'_, CamService>,
    id: String,
    destination: String,
) -> Result<String, String> {
    let svc = service.inner().clone();
    blocking(move || svc.backup(app, id, destination)).await
}

#[tauri::command]
async fn cam_export_reports(
    app: AppHandle,
    service: State<'_, CamService>,
    id: String,
) -> Result<String, String> {
    let svc = service.inner().clone();
    blocking(move || svc.export_reports(app, id)).await
}

#[tauri::command]
async fn cam_cancel(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || { svc.cancel(&app); Ok(()) }).await
}

#[tauri::command]
async fn cam_clear_error(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || { svc.clear_error(&app); Ok(()) }).await
}

#[tauri::command]
async fn cam_shutdown(service: State<'_, CamService>) -> Result<(), String> {
    let svc = service.inner().clone();
    blocking(move || svc.shutdown(Duration::from_secs(15))).await
}

#[tauri::command]
async fn cam_choose_directory(app: AppHandle, title: String) -> Result<String, String> {
    blocking(move || {
        let picked = app.dialog().file().set_title(&title).blocking_pick_folder();
        Ok(picked.map(|p| p.to_string()).unwrap_or_default())
    }).await
}

#[tauri::command]
async fn cam_choose_file(
    app: AppHandle,
    title: String,
    filter_name: String,
    extensions: Vec<String>,
) -> Result<String, String> {
    blocking(move || {
        let ext_refs: Vec<_> = extensions.iter().map(String::as_str).collect();
        let mut dialog = app.dialog().file().set_title(&title);
        if !ext_refs.is_empty() {
            dialog = dialog.add_filter(&filter_name, &ext_refs);
        }
        Ok(dialog.blocking_pick_file().map(|p| p.to_string()).unwrap_or_default())
    }).await
}

#[tauri::command]
async fn cam_save_text_file(
    app: AppHandle,
    title: String,
    default_name: String,
    content: String,
) -> Result<String, String> {
    blocking(move || {
        let picked = app.dialog().file().set_title(&title).set_file_name(&default_name).blocking_save_file();
        let Some(path) = picked else { return Ok(String::new()); };
        let path = path.into_path().map_err(|e| format!("无效的本地文件路径：{e}"))?;
        atomic_write_file(&path, content.as_bytes()).map_err(|e| format!("保存失败：{e}"))?;
        Ok(path.to_string_lossy().into_owned())
    }).await
}

fn open_directory(app: &AppHandle, path: PathBuf) -> Result<(), String> {
    if !path.is_dir() {
        return Err(format!("目录尚不存在：{}", path.display()));
    }
    app.opener().open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("打开目录失败：{e}"))
}

#[tauri::command]
async fn cam_open_directory(app: AppHandle, path: String) -> Result<(), String> {
    blocking(move || open_directory(&app, Path::new(&path).to_path_buf())).await
}

#[tauri::command]
async fn cam_open_manifests_directory(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    let path = service.manifests_dir();
    blocking(move || {
        std::fs::create_dir_all(&path).map_err(|e| format!("创建清单目录失败：{e}"))?;
        open_directory(&app, path)
    }).await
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
fn cam_close_window(app: AppHandle, service: State<'_, CamService>) -> Result<(), String> {
    if !service.can_close() {
        return Err("请等待任务退出与设置保存完成".into());
    }
    app.exit(0);
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let service = CamService::new();
    let window_guard = service.clone();
    let exit_guard = service.clone();
    tauri::Builder::default()
        .manage(service)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window_guard.needs_shutdown() {
                    api.prevent_close();
                    let _ = window.emit("cam://close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            cam_initialize,
            cam_refresh_drives,
            cam_poll_cards,
            cam_show_window,
            cam_destination_space,
            cam_archive_examples,
            cam_settings,
            cam_select,
            cam_history_detail,
            cam_save_manifest,
            cam_scan,
            cam_import,
            cam_retry,
            cam_backup,
            cam_export_reports,
            cam_cancel,
            cam_clear_error,
            cam_shutdown,
            cam_choose_directory,
            cam_choose_file,
            cam_save_text_file,
            cam_open_directory,
            cam_open_manifests_directory,
            cam_copy_clipboard,
            cam_apply_theme,
            cam_close_window,
        ])
        .build(tauri::generate_context!())
        .expect("error while building CAM Tauri application")
        .run(move |app, event| {
            if let RunEvent::ExitRequested { api, .. } = event {
                if exit_guard.needs_shutdown() {
                    api.prevent_exit();
                    let _ = app.emit("cam://close-requested", ());
                }
            }
        });
}

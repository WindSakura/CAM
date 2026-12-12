use crate::engine::models::DriveInfo;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub fn data_directory() -> PathBuf {
    if let Ok(custom) = std::env::var("CAM_COUI_DATA").or_else(|_| std::env::var("CAM_MIUIX_DATA")) {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    if let Some(base) = dirs::data_local_dir() {
        return base.join("CAM-COUI");
    }
    std::env::temp_dir().join("CAM-COUI")
}

pub fn metadata_is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

pub fn is_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    metadata_is_symlink_or_reparse(&meta)
}

#[cfg(windows)]
fn move_file(source: &Path, destination: &Path, flags: u32) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let src: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), flags) };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn atomic_write_file(path: &Path, content: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp_path = parent.join(format!(".cam-write-{}", uuid::Uuid::new_v4().simple()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)?;
    let result = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING;
            move_file(&temp_path, path, MOVEFILE_REPLACE_EXISTING)
        }
        #[cfg(unix)]
        {
            fs::rename(&temp_path, path)
        }
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

pub fn atomic_write_json(path: &Path, value: &impl serde::Serialize) -> io::Result<()> {
    atomic_write_file(path, &serde_json::to_vec_pretty(value)?)
}

/// Atomically publishes `temp_file` to `destination` without ever overwriting an existing file.
pub fn publish_without_overwrite(temp_file: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        move_file(temp_file, destination, 0)
    }

    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let src = CString::new(temp_file.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid source path"))?;
        let dst = CString::new(destination.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid destination path"))?;
        // RENAME_EXCL guarantees atomic failure (EEXIST) if destination already exists on APFS/HFS+.
        let rc = unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_EXCL) };
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::fs::hard_link(temp_file, destination)?;
        let _ = std::fs::remove_file(temp_file);
        Ok(())
    }
}

pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free_avail: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut total_free,
            )
        };
        if ok != 0 {
            Some((free_avail, total))
        } else {
            None
        }
    }

    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc == 0 {
            let block = stat.f_frsize as u64;
            let free = (stat.f_bavail as u64).saturating_mul(block);
            let total = (stat.f_blocks as u64).saturating_mul(block);
            Some((free, total))
        } else {
            None
        }
    }
}

pub fn list_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        const DRIVE_REMOTE: u32 = 4;

        let mask = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();
        for bit in 0..26u32 {
            if (mask & (1 << bit)) == 0 {
                continue;
            }
            let letter = (b'A' + bit as u8) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = std::ffi::OsStr::new(&root).encode_wide().chain(Some(0)).collect();
            let dtype = unsafe { GetDriveTypeW(wide.as_ptr()) };
            if dtype != DRIVE_REMOVABLE && dtype != DRIVE_FIXED && dtype != DRIVE_REMOTE {
                continue;
            }
            let mut vol_buf = [0u16; 261];
            let mut serial: u32 = 0;
            let ok = unsafe {
                GetVolumeInformationW(
                    wide.as_ptr(),
                    vol_buf.as_mut_ptr(),
                    vol_buf.len() as u32,
                    &mut serial,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                )
            };
            let label = if ok != 0 {
                let len = vol_buf.iter().position(|&c| c == 0).unwrap_or(0);
                String::from_utf16_lossy(&vol_buf[..len])
            } else {
                String::new()
            };
            let serial_str = if ok != 0 && serial != 0 {
                format!("{:08X}", serial)
            } else {
                String::new()
            };
            let space = disk_space(Path::new(&root));
            drives.push(DriveInfo {
                path: root,
                label,
                serial: serial_str,
                removable: dtype == DRIVE_REMOVABLE,
                network: dtype == DRIVE_REMOTE,
                free: space.map(|s| s.0),
                total: space.map(|s| s.1),
            });
        }
        drives
    }

    #[cfg(target_os = "macos")]
    {
        let mut drives = Vec::new();
        let Ok(entries) = std::fs::read_dir("/Volumes") else {
            return drives;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink_or_reparse(&path) {
                continue;
            }
            let label = entry.file_name().to_string_lossy().to_string();
            let space = disk_space(&path);
            drives.push(DriveInfo {
                path: path.to_string_lossy().to_string(),
                label,
                serial: String::new(),
                removable: true,
                network: false,
                free: space.map(|s| s.0),
                total: space.map(|s| s.1),
            });
        }
        drives
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
pub fn apply_windows_titlebar_theme(window: &tauri::WebviewWindow, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    if let Ok(hwnd) = window.hwnd() {
        let value: i32 = if dark { 1 } else { 0 };
        unsafe {
            // DWMWA_USE_IMMERSIVE_DARK_MODE = 20
            DwmSetWindowAttribute(
                hwnd.0 as _,
                20,
                &value as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_existing_file_and_cleans_temporary_files() {
        let dir = std::env::temp_dir().join(format!("cam-test-write-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, b"old").unwrap();
        atomic_write_file(&path, b"new settings").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new settings");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        let directory_target = dir.join("directory");
        fs::create_dir(&directory_target).unwrap();
        assert!(atomic_write_file(&directory_target, b"data").is_err());
        assert!(directory_target.is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}

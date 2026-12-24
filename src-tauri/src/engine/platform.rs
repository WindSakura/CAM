use crate::engine::models::DriveInfo;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::ffi::OsStr;
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::sync::Arc;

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
            for delay in [10, 25, 50] {
                match move_file(&temp_path, path, MOVEFILE_REPLACE_EXISTING) {
                    Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) => {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                    }
                    result => return result,
                }
            }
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
    atomic_write_file(path, &serde_json::to_vec(value)?)
}

#[cfg(unix)]
fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid path"))
}

pub(super) struct Directory {
    file: fs::File,
    #[cfg(windows)]
    path: PathBuf,
    #[cfg(windows)]
    _parent: Option<Arc<Self>>,
}

impl Directory {
    pub(super) fn open(path: &Path, create: bool) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        #[cfg(target_os = "macos")]
        let path = ["/tmp", "/var"].iter().find_map(|alias| {
            path.strip_prefix(alias).ok().map(|tail| Path::new("/private").join(alias.trim_start_matches('/')).join(tail))
        }).unwrap_or(path);
        let mut parts = path.components().peekable();
        let mut base = PathBuf::new();
        while matches!(parts.peek(), Some(Component::Prefix(_) | Component::RootDir)) {
            base.push(parts.next().unwrap().as_os_str());
        }
        let mut dir = Self {
            file: open_directory_root(&base)?,
            #[cfg(windows)]
            path: base,
            #[cfg(windows)]
            _parent: None,
        };
        for part in parts {
            let Component::Normal(name) = part else { return Err(io::ErrorKind::InvalidInput.into()); };
            dir = dir.child(name, create)?;
        }
        Ok(dir)
    }

    pub(super) fn descend(self: &std::sync::Arc<Self>, path: &Path) -> io::Result<std::sync::Arc<Self>> {
        self.descend_with(path, true)
    }

    pub(super) fn descend_existing(self: &std::sync::Arc<Self>, path: &Path) -> io::Result<std::sync::Arc<Self>> {
        self.descend_with(path, false)
    }

    fn descend_with(self: &std::sync::Arc<Self>, path: &Path, create: bool) -> io::Result<std::sync::Arc<Self>> {
        let mut current = std::sync::Arc::clone(self);
        for component in path.components() {
            let Component::Normal(name) = component else { return Err(io::ErrorKind::InvalidInput.into()); };
            current = std::sync::Arc::new(current.child(name, create)?);
        }
        Ok(current)
    }

    pub(super) fn identity(&self) -> io::Result<FileIdentity> {
        FileIdentity::read(&self.file)
    }

    #[cfg(unix)]
    fn child(&self, name: &OsStr, create: bool) -> io::Result<Self> {
        let fd = self.file.as_raw_fd();
        let name = c_path(Path::new(name))?;
        let open = || open_at(fd, &name, libc::O_RDONLY | libc::O_DIRECTORY, 0);
        let file = match open() {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                let rc = unsafe { libc::mkdirat(fd, name.as_ptr(), 0o777) };
                if rc != 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
                }
                open()?
            }
            result => result?,
        };
        Ok(Self { file })
    }

    #[cfg(windows)]
    fn child(&self, name: &OsStr, create: bool) -> io::Result<Self> {
        let path = self.path.join(name);
        let file = match open_directory_root(&path) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                if let Err(error) = fs::create_dir(&path) {
                    if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
                }
                open_directory_root(&path)?
            }
            result => result?,
        };
        Ok(Self { file, path, _parent: Some(Arc::new(self.try_clone()?)) })
    }

    #[cfg(windows)]
    fn try_clone(&self) -> io::Result<Self> {
        Ok(Self { file: self.file.try_clone()?, path: self.path.clone(), _parent: self._parent.clone() })
    }

    #[cfg(windows)]
    pub(super) fn regular_size(&self, name: &OsStr) -> io::Result<Option<u64>> {
        match fs::symlink_metadata(self.path.join(name)) {
            Ok(meta) => Ok((meta.is_file() && !metadata_is_symlink_or_reparse(&meta)).then(|| meta.len())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    #[cfg(unix)]
    pub(super) fn regular_size(&self, name: &OsStr) -> io::Result<Option<u64>> {
        let name = c_path(Path::new(name))?;
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        let rc = unsafe { libc::fstatat(self.file.as_raw_fd(), name.as_ptr(), stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) };
        if rc != 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(error) };
        }
        let stat = unsafe { stat.assume_init() };
        Ok((stat.st_mode & libc::S_IFMT == libc::S_IFREG).then_some(stat.st_size as u64))
    }

    pub(super) fn read_regular(&self, name: &OsStr) -> io::Result<fs::File> {
        let file = self.open_file(name, false)?;
        let meta = file.metadata()?;
        if !meta.is_file() || metadata_is_symlink_or_reparse(&meta) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "目标不是普通文件或是链接"));
        }
        Ok(file)
    }

    #[cfg(unix)]
    fn open_file(&self, name: &OsStr, create: bool) -> io::Result<fs::File> {
        let name = c_path(Path::new(name))?;
        let flags = if create { libc::O_RDWR | libc::O_CREAT | libc::O_EXCL } else { libc::O_RDONLY | libc::O_NONBLOCK };
        open_at(self.file.as_raw_fd(), &name, flags, 0o666)
    }

    #[cfg(windows)]
    fn open_file(&self, name: &OsStr, create: bool) -> io::Result<fs::File> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
        use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        let mut options = fs::File::options();
        if create {
            options.write(true).access_mode(GENERIC_READ | GENERIC_WRITE | DELETE).share_mode(FILE_SHARE_READ).create_new(true);
        } else {
            options.read(true);
        }
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(self.path.join(name))
    }

    #[cfg(unix)]
    pub(super) fn for_each_name(&self, mut visit: impl FnMut(&OsStr) -> io::Result<()>) -> io::Result<()> {
        use std::os::fd::IntoRawFd;
        use std::os::unix::ffi::OsStrExt;
        struct Entries(*mut libc::DIR);
        impl Drop for Entries {
            fn drop(&mut self) { unsafe { libc::closedir(self.0); } }
        }
        let fd = open_at(self.file.as_raw_fd(), c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
        let entries = unsafe { libc::fdopendir(fd.as_raw_fd()) };
        if entries.is_null() { return Err(io::Error::last_os_error()); }
        let _ = fd.into_raw_fd();
        let entries = Entries(entries);
        loop {
            #[cfg(target_os = "macos")]
            let errno = unsafe { libc::__error() };
            #[cfg(not(target_os = "macos"))]
            let errno = unsafe { libc::__errno_location() };
            let item = unsafe { *errno = 0; libc::readdir(entries.0) };
            if item.is_null() {
                let errno = unsafe { *errno };
                return if errno == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(errno)) };
            }
            let name = unsafe { std::ffi::CStr::from_ptr((&raw const (*item).d_name).cast()) };
            visit(OsStr::from_bytes(name.to_bytes()))?;
        }
    }

    #[cfg(windows)]
    pub(super) fn for_each_name(&self, mut visit: impl FnMut(&OsStr) -> io::Result<()>) -> io::Result<()> {
        for item in fs::read_dir(&self.path)? { visit(&item?.file_name())?; }
        Ok(())
    }

    #[cfg(unix)]
    pub(super) fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        let name = c_path(Path::new(name))?;
        let rc = unsafe { libc::unlinkat(self.file.as_raw_fd(), name.as_ptr(), 0) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    #[cfg(unix)]
    fn remove_directory(&self, name: &OsStr) -> io::Result<()> {
        let name = c_path(Path::new(name))?;
        let rc = unsafe { libc::unlinkat(self.file.as_raw_fd(), name.as_ptr(), libc::AT_REMOVEDIR) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct FileIdentity(u64, u64);

impl FileIdentity {
    #[cfg(unix)]
    pub(super) fn read(file: &fs::File) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        Ok(Self(metadata.dev(), metadata.ino()))
    }

    #[cfg(windows)]
    pub(super) fn read(file: &fs::File) -> io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let info = unsafe { info.assume_init() };
        Ok(Self(u64::from(info.dwVolumeSerialNumber), (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)))
    }
}

pub(super) struct StagedFile {
    directory: Arc<Directory>,
    directory_identity: FileIdentity,
    file_identity: FileIdentity,
    name: String,
    file: fs::File,
    #[cfg(windows)]
    published: bool,
    #[cfg(unix)]
    staging: Directory,
}

impl StagedFile {
    pub(super) fn create(directory: Arc<Directory>) -> io::Result<Self> {
        let directory_identity = FileIdentity::read(&directory.file)?;
        let name = format!(".cam-tmp-{}", uuid::Uuid::new_v4().simple());
        #[cfg(unix)]
        let (staging, file) = {
            // Exclusive rename takes a name on Unix, so keep that name inside a private directory.
            let encoded = c_path(Path::new(&name))?;
            let rc = unsafe { libc::mkdirat(directory.file.as_raw_fd(), encoded.as_ptr(), 0o700) };
            if rc != 0 { return Err(io::Error::last_os_error()); }
            let opened = directory.child(name.as_ref(), false)
                .and_then(|staging| Ok((staging.open_file(OsStr::new("copy"), true)?, staging)));
            match opened {
                Ok((file, staging)) => (staging, file),
                Err(error) => {
                    let _ = directory.remove_directory(name.as_ref());
                    return Err(error);
                }
            }
        };
        #[cfg(windows)]
        let file = directory.open_file(name.as_ref(), true)?;
        let file_identity = match FileIdentity::read(&file) {
            Ok(identity) => identity,
            Err(error) => {
                #[cfg(unix)]
                {
                    let _ = staging.remove_file(OsStr::new("copy"));
                    let _ = directory.remove_directory(name.as_ref());
                }
                #[cfg(windows)]
                let _ = delete_open_file(&file);
                return Err(error);
            }
        };
        Ok(Self { directory, directory_identity, file_identity, name, file, #[cfg(unix)] staging, #[cfg(windows)] published: false })
    }

    pub(super) fn file_mut(&mut self) -> &mut fs::File {
        &mut self.file
    }

    fn source(&self) -> (&Directory, &OsStr) {
        #[cfg(unix)]
        return (&self.staging, OsStr::new("copy"));
        #[cfg(windows)]
        return (&self.directory, self.name.as_ref());
    }

    pub(super) fn publish(&mut self, parent: &Path, target: &OsStr) -> io::Result<()> {
        self.check_directory(parent)?;
        let (source, name) = self.source();
        if !self.matches(source, name) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "暂存文件身份发生变化"));
        }
        #[cfg(unix)]
        publish_unix(source, name, &self.directory, target)?;
        #[cfg(windows)]
        publish_windows(&self.file, &self.directory.path.join(target))?;
        let checked = self.check_directory(parent).and_then(|()| {
            #[cfg(unix)]
            let expected = &self.file_identity;
            #[cfg(windows)]
            let expected = &FileIdentity::read(&self.file)?; // Directory-entry-based file IDs can change on rename.
            let target_id = self.directory.read_regular(target).and_then(|file| FileIdentity::read(&file));
            if target_id.is_ok_and(|identity| &identity == expected) { Ok(()) }
            else { Err(io::Error::new(io::ErrorKind::InvalidData, "发布后的文件身份与暂存文件不一致")) }
        });
        // On Unix, never unlink the public target by name after an identity mismatch because another writer may own that name.
        #[cfg(windows)]
        { self.published = checked.is_ok(); }
        checked
    }

    fn check_directory(&self, parent: &Path) -> io::Result<()> {
        let current = Directory::open(parent, false).and_then(|dir| FileIdentity::read(&dir.file));
        if current.is_ok_and(|current| current == self.directory_identity) { return Ok(()); }
        Err(io::Error::new(io::ErrorKind::InvalidInput, "目标目录在复制期间发生变化"))
    }

    fn matches(&self, directory: &Directory, name: &OsStr) -> bool {
        directory.read_regular(name).and_then(|file| FileIdentity::read(&file))
            .is_ok_and(|identity| identity == self.file_identity)
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let _ = self.staging.remove_file(OsStr::new("copy"));
            let _ = self.directory.remove_directory(self.name.as_ref());
        }
        #[cfg(windows)]
        if !self.published {
            let _ = delete_open_file(&self.file);
        }
    }
}

#[cfg(unix)]
fn atomic_publish_unsupported(code: i32) -> bool {
    [libc::ENOSYS, libc::ENOTSUP, libc::EOPNOTSUPP, libc::EPERM].contains(&code)
}

#[cfg(unix)]
fn publish_unix(staging: &Directory, name: &OsStr, destination: &Directory, target: &OsStr) -> io::Result<()> {
    let source_fd = staging.file.as_raw_fd();
    let target_fd = destination.file.as_raw_fd();
    let source = c_path(Path::new(name))?;
    let target = c_path(Path::new(target))?;
    #[cfg(target_os = "linux")]
    let rc = unsafe { libc::syscall(libc::SYS_renameat2, source_fd, source.as_ptr(), target_fd, target.as_ptr(), libc::RENAME_NOREPLACE) };
    #[cfg(target_os = "macos")]
    let rc = unsafe { libc::renameatx_np(source_fd, source.as_ptr(), target_fd, target.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        if rc == 0 { return Ok(()); }
        let error = io::Error::last_os_error();
        if !error.raw_os_error().is_some_and(|code| code == libc::EINVAL || atomic_publish_unsupported(code)) {
            return Err(error);
        }
    }
    let rc = unsafe { libc::linkat(source_fd, source.as_ptr(), target_fd, target.as_ptr(), 0) };
    if rc == 0 { return Ok(()); }
    let error = io::Error::last_os_error();
    if error.raw_os_error().is_some_and(atomic_publish_unsupported) {
        return Err(io::Error::new(io::ErrorKind::Unsupported, format!("目标文件系统无法原子发布且保留已有文件：{error}")));
    }
    Err(error)
}

#[cfg(windows)]
fn publish_windows(file: &fs::File, destination: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle};
    let path: Vec<u16> = destination.as_os_str().encode_wide().collect();
    let path_bytes = std::mem::size_of_val(path.as_slice());
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let len = (offset + path_bytes + std::mem::size_of::<u16>()).max(std::mem::size_of::<FILE_RENAME_INFO>());
    let mut buffer = vec![0usize; len.div_ceil(std::mem::size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    let ok = unsafe {
        // The zeroed rename flags require the destination to be absent.
        (*info).FileNameLength = path_bytes as u32;
        std::ptr::copy_nonoverlapping(path.as_ptr(), (&raw mut (*info).FileName).cast(), path.len());
        SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, info.cast(), len as u32)
    };
    if ok != 0 { return Ok(()); }
    let error = io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(5 | 32)) && fs::symlink_metadata(destination).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Err(error)
}

#[cfg(windows)]
fn delete_open_file(file: &fs::File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle};
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    let ok = unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo, (&raw const info).cast(), std::mem::size_of_val(&info) as u32)
    };
    if ok != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(unix)]
fn open_at(fd: RawFd, path: &std::ffi::CStr, flags: i32, mode: libc::mode_t) -> io::Result<fs::File> {
    let fd = unsafe { libc::openat(fd, path.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, libc::c_uint::from(mode)) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

#[cfg(unix)]
fn open_directory_root(path: &Path) -> io::Result<fs::File> {
    open_at(libc::AT_FDCWD, &c_path(path)?, libc::O_RDONLY | libc::O_DIRECTORY, 0)
}

#[cfg(windows)]
fn open_directory_root(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ};
    // Retain handles without write or delete sharing so ancestors cannot be swapped during path-based Win32 I/O.
    let file = fs::File::options().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || metadata_is_symlink_or_reparse(&meta) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "目标目录是链接、重解析点或非目录"));
    }
    Ok(file)
}

pub(super) fn write_new_json(directory: &Path, name: &OsStr, value: &impl serde::Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    let mut staged = StagedFile::create(Arc::new(Directory::open(directory, true)?))?;
    staged.file_mut().write_all(&data)?;
    staged.file_mut().sync_all()?;
    staged.publish(directory, name)
}

pub fn advise_uncached_read(_file: &fs::File) {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        unsafe { libc::posix_fadvise(_file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED); }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        unsafe { libc::fcntl(_file.as_raw_fd(), libc::F_NOCACHE, 1); }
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
        let c_path = c_path(path).ok()?;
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
            if ok == 0 && dtype == DRIVE_REMOVABLE {
                continue;
            }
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
        let volumes = fs::read_dir("/Volumes").into_iter().flatten().flatten().map(|entry| entry.path());
        std::iter::once(PathBuf::from("/")).chain(volumes).filter_map(mac_drive).collect()
    }

    #[cfg(target_os = "linux")]
    {
        let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
        linux_mounts(&mounts).map(|(device, path, network)| {
            let path = PathBuf::from(decode_mount_field(path));
            let label = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let device = decode_mount_field(device);
            let removable = path.starts_with("/media") || path.starts_with("/run/media")
                || (device.starts_with("/dev/") && path.starts_with("/mnt"));
            let (free, total) = disk_space(&path).unzip();
            DriveInfo {
                path: path.to_string_lossy().into_owned(), label, serial: String::new(),
                removable: removable && !network, network, free, total,
            }
        }).collect()
    }

    #[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
    Vec::new()
}

pub fn list_removable_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };
        const DRIVE_REMOVABLE: u32 = 2;

        let mask = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();
        for bit in 0..26u32 {
            if (mask & (1 << bit)) == 0 {
                continue;
            }
            let letter = (b'A' + bit as u8) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = std::ffi::OsStr::new(&root).encode_wide().chain(Some(0)).collect();
            if unsafe { GetDriveTypeW(wide.as_ptr()) } != DRIVE_REMOVABLE {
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
            if ok == 0 {
                continue;
            }
            let len = vol_buf.iter().position(|&c| c == 0).unwrap_or(0);
            let label = String::from_utf16_lossy(&vol_buf[..len]);
            let serial_str = if serial != 0 { format!("{:08X}", serial) } else { String::new() };
            let space = disk_space(Path::new(&root));
            drives.push(DriveInfo {
                path: root,
                label,
                serial: serial_str,
                removable: true,
                network: false,
                free: space.map(|s| s.0),
                total: space.map(|s| s.1),
            });
        }
        drives
    }

    #[cfg(target_os = "macos")]
    {
        mac_removable_drives()
    }

    #[cfg(target_os = "linux")]
    {
        let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
        linux_mounts(&mounts).filter_map(|(device, path, network)| {
            if network {
                return None;
            }
            let path = PathBuf::from(decode_mount_field(path));
            let device = decode_mount_field(device);
            let removable = path.starts_with("/media") || path.starts_with("/run/media")
                || (device.starts_with("/dev/") && path.starts_with("/mnt"));
            if !removable {
                return None;
            }
            let label = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let (free, total) = disk_space(&path).unzip();
            Some(DriveInfo {
                path: path.to_string_lossy().into_owned(), label, serial: String::new(),
                removable: true, network: false, free, total,
            })
        }).collect()
    }

    #[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
    Vec::new()
}

#[cfg(target_os = "macos")]
fn mac_removable_drives() -> Vec<DriveInfo> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;
    let mut mounts: *mut libc::statfs = std::ptr::null_mut();
    let count = unsafe { libc::getmntinfo(&mut mounts, libc::MNT_NOWAIT) };
    if count <= 0 || mounts.is_null() {
        return Vec::new();
    }
    let mounts = unsafe { std::slice::from_raw_parts(mounts, count as usize) };
    mounts.iter()
        .filter(|mount| mount.f_flags & libc::MNT_LOCAL as u32 != 0)
        .filter_map(|mount| {
            let bytes = unsafe { CStr::from_ptr(mount.f_mntonname.as_ptr()) }.to_bytes();
            if bytes != b"/" && !bytes.starts_with(b"/Volumes/") {
                return None;
            }
            mac_drive(PathBuf::from(OsStr::from_bytes(bytes)))
        })
        .filter(|drive| drive.removable && !drive.network)
        .collect()
}

#[cfg(target_os = "macos")]
fn mac_drive(path: PathBuf) -> Option<DriveInfo> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;
    if is_symlink_or_reparse(&path) {
        return None;
    }
    let encoded = c_path(&path).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(encoded.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    let mount = unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) };
    if mount.to_bytes() != path.as_os_str().as_bytes() {
        return None;
    }
    let network = stat.f_flags & libc::MNT_LOCAL as u32 == 0;
    let removable = !network && path.starts_with("/Volumes") && stat.f_flags & libc::MNT_DONTBROWSE as u32 == 0;
    let block = u64::from(stat.f_bsize);
    let mut attributes: libc::attrlist = unsafe { std::mem::zeroed() };
    attributes.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    attributes.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
    let mut uuid = [0u8; 20];
    let serial = if !network && unsafe {
        libc::getattrlist(encoded.as_ptr(), (&mut attributes as *mut libc::attrlist).cast(), uuid.as_mut_ptr().cast(), uuid.len(), 0)
    } == 0 && uuid[4..].iter().any(|&byte| byte != 0) {
        hex::encode(&uuid[4..])
    } else {
        String::new()
    };
    Some(DriveInfo {
        label: path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(), serial, removable, network,
        free: Some(stat.f_bavail.saturating_mul(block)), total: Some(stat.f_blocks.saturating_mul(block)),
    })
}

#[cfg(any(target_os = "linux", test))]
fn linux_mounts(contents: &str) -> impl Iterator<Item = (&str, &str, bool)> {
    contents.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let device = fields.next()?;
        let path = fields.next()?;
        let fs_type = fields.next()?;
        let network = matches!(fs_type, "cifs" | "smb3" | "nfs" | "nfs4" | "9p" | "ceph" | "fuse.sshfs" | "fuse.rclone");
        (path == "/" || (device.starts_with("/dev/") && fs_type != "devtmpfs") || network
            || path.starts_with("/run/media/") || path.starts_with("/media/")).then_some((device, path, network))
    })
}

#[cfg(any(target_os = "linux", test))]
fn decode_mount_field(field: &str) -> String {
    let mut decoded = Vec::with_capacity(field.len());
    let mut chars = field.as_bytes().iter().copied().peekable();
    while let Some(byte) = chars.next() {
        if byte == b'\\' && chars.peek().is_some_and(|c| matches!(c, b'0'..=b'3')) {
            let escape = [chars.next(), chars.next(), chars.next()];
            if let [Some(a @ b'0'..=b'3'), Some(b @ b'0'..=b'7'), Some(c @ b'0'..=b'7')] = escape {
                decoded.push(((a - b'0') << 6) | ((b - b'0') << 3) | (c - b'0'));
                continue;
            }
            decoded.push(byte);
            decoded.extend(escape.into_iter().flatten());
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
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
pub(super) fn test_directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd.exe").args(["/d", "/c", "mklink", "/J"])
            .arg(link).arg(target).output().unwrap();
        assert!(output.status.success(), "{:?}", output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_mounts_keep_storage_and_decode_octal_paths() {
        let mounts = "/dev/sda1 / ext4 rw 0 0\nproc /proc proc rw 0 0\nserver:/srv /mnt/Raw\\040Files nfs4 rw 0 0\n";
        let parsed: Vec<_> = linux_mounts(mounts).collect();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1], ("server:/srv", "/mnt/Raw\\040Files", true));
        assert_eq!(decode_mount_field(parsed[1].1), "/mnt/Raw Files");
    }

    #[test]
    fn concurrent_publish_preserves_existing_bytes() {
        let root = std::env::temp_dir().join(format!("cam-test-publish-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let dir = Arc::new(Directory::open(&root, false).unwrap());
        let target = OsStr::new("target");
        let publish = |bytes: &[u8]| {
            let mut staged = StagedFile::create(Arc::clone(&dir)).unwrap();
            staged.file_mut().write_all(bytes).unwrap();
            staged.publish(&root, target)
        };
        std::thread::scope(|scope| {
            let left = scope.spawn(|| publish(b"left"));
            let right = publish(b"right");
            let left = left.join().unwrap();
            let (winner, loser) = if left.is_ok() { ("left", right) } else { ("right", left) };
            assert_eq!(loser.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(root.join(target)).unwrap(), winner.as_bytes());
        });
        drop(dir);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_distinct_unsupported_codes_use_atomic_fallback() {
        assert_eq!(libc::ENOTSUP, 45);
        assert_ne!(libc::ENOTSUP, libc::EOPNOTSUPP);
        assert!(atomic_publish_unsupported(libc::ENOTSUP));
        assert!(atomic_publish_unsupported(libc::EOPNOTSUPP));
        assert!(!atomic_publish_unsupported(libc::EEXIST));
    }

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

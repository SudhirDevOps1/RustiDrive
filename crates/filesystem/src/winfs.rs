//! Windows adapter using WinFSP (delay-loaded; the app runs without WinFsp installed and
//! simply reports that the drive cannot be mounted).
//!
//! WinFsp callbacks are bridged to the Tokio runtime with a handle captured at mount time.
//! Each callback waits for its async operation on a WinFsp dispatcher thread; WinFsp bounds
//! its dispatcher pool, which bounds in-flight network work. (An `async-io` WinFsp path is the
//! planned upgrade for higher concurrency; see ROADMAP.md.)

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Arc, Mutex};

use rustidrive_app_core::{RustDriveError, Result};
use tokio::runtime::Handle;
use winfsp::filesystem::{DirBuffer, DirInfo, DirMarker, FileSystemContext, FileInfo, FileSecurity, OpenFileInfo};
use winfsp::host::{FileSystemHost, VolumeParams};
use winfsp::U16CStr;

use crate::backend::DriveBackend;
use crate::VirtualFilesystem;
use crate::{MountStatus, MountedFs, SharedBackend};

const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;

pub struct FileCtx {
    path: String,
    is_dir: bool,
    delete_on_close: bool,
    written: bool,
    dir: Option<Arc<DirBuffer>>,
}

pub struct WinFs {
    backend: SharedBackend,
    rt: Handle,
}

fn to_path(name: &U16CStr) -> String {
    let s: Vec<u16> = name.as_slice().to_vec();
    let s = String::from_utf16_lossy(&s);
    let s = s.replace('\\', "/");
    if s.starts_with('/') {
        s
    } else {
        format!("/{s}")
    }
}

fn nt_status(e: &RustDriveError) -> windows::Win32::Foundation::NTSTATUS {
    use windows::Win32::Foundation::*;
    match e {
        RustDriveError::NotFound(_) => STATUS_OBJECT_NAME_NOT_FOUND,
        RustDriveError::AlreadyExists(_) => STATUS_OBJECT_NAME_COLLISION,
        RustDriveError::InvalidArgument(_) => STATUS_INVALID_PARAMETER,
        RustDriveError::PermissionDenied(_) | RustDriveError::VaultLocked => STATUS_ACCESS_DENIED,
        RustDriveError::Offline | RustDriveError::Network(_) | RustDriveError::Timeout(_) => STATUS_HOST_UNREACHABLE,
        _ => STATUS_INTERNAL_ERROR,
    }
}

fn fill_info(info: &mut FileInfo, node: &rustidrive_metadata_store::Node) {
    info.file_size = node.size;
    info.allocation_size = node.size.div_ceil(4096) * 4096;
    info.file_attributes = if node.is_dir() { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE };
    info.creation_time = nt_time(node.ctime);
    info.last_access_time = nt_time(node.mtime);
    info.last_write_time = nt_time(node.mtime);
    info.change_time = nt_time(node.ctime);
    info.index_number = node.id as u64;
    info.hard_links = 1;
}

/// Unix ms → Windows FILETIME (100 ns since 1601).
fn nt_time(ms: i64) -> u64 {
    const EPOCH_DIFF: i64 = 116_444_736_000_000_000 / 10_000;
    ((ms + EPOCH_DIFF).max(0)) as u64 * 10_000
}

impl WinFs {
    fn new(backend: SharedBackend) -> Self {
        Self { backend, rt: Handle::current() }
    }

    fn run<T>(&self, fut: impl std::future::Future<Output = Result<T>>) -> std::result::Result<T, windows::Win32::Foundation::NTSTATUS> {
        self.rt.block_on(fut).map_err(|e| nt_status(&e))
    }

    fn node(&self, path: &str) -> std::result::Result<rustidrive_metadata_store::Node, windows::Win32::Foundation::NTSTATUS> {
        let p = path.to_string();
        let n = self.run(async { self.backend.repo.resolve(&p).await })?;
        n.ok_or(windows::Win32::Foundation::STATUS_OBJECT_NAME_NOT_FOUND)
    }

    fn build_dir_buffer(&self, path: &str, dir_ino: u64) -> std::result::Result<Arc<DirBuffer>, windows::Win32::Foundation::NTSTATUS> {
        let entries = self.run(async { self.backend.list_dir(path).await })?;
        let buf = Arc::new(DirBuffer::new());
        {
        let lock = buf.acquire(true, Some(64 * 1024)).map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        for (name, ino, is_dir) in [(".".to_string(), dir_ino, true), ("..".to_string(), 0, true)].into_iter().chain(entries.into_iter().map(|e| {
            let child = format!("{}/{}", path.trim_end_matches('/'), e.name);
            let ino = self.node(&child).map(|n| n.id as u64).unwrap_or(0);
            (e.name, ino, e.is_dir)
        })) {
            let mut di = DirInfo::<512>::new();
            {
                let info = di.file_info_mut();
                info.file_attributes = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE };
                info.index_number = ino;
                info.hard_links = 1;
            }
            use winfsp::filesystem::WideNameInfo;
            di.set_name(&name).map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
            lock.write(&mut di).map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        }
        }
        Ok(buf)
    }
}

impl FileSystemContext for WinFs {
    type FileContext = Arc<Mutex<FileCtx>>;

    fn get_security_by_name(
        &self,
        file_name: &U16CStr,
        _security_descriptor: Option<&mut [std::ffi::c_void]>,
        _reparse_point_resolver: impl FnOnce(&U16CStr) -> Option<FileSecurity>,
    ) -> winfsp::Result<FileSecurity> {
        let path = to_path(file_name);
        let node = self.node(&path)?;
        Ok(FileSecurity { reparse: false, sz_security_descriptor: 0, attributes: if node.is_dir() { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_ARCHIVE } })
    }

    fn open(&self, file_name: &U16CStr, _create_options: u32, granted_access: u32, file_info: &mut OpenFileInfo) -> winfsp::Result<Self::FileContext> {
        let path = to_path(file_name);
        let node = self.node(&path)?;
        fill_info(file_info.as_mut(), &node);
        let writable = granted_access & 0x4001_1776 != 0; // FILE_WRITE_DATA | APPEND | WRITE_ATTRIBUTES...
        if !node.is_dir() && writable {
            self.run(async { self.backend.open_for_write(&path).await })?;
        }
        Ok(Arc::new(Mutex::new(FileCtx { path, is_dir: node.is_dir(), delete_on_close: false, written: false, dir: None })))
    }

    fn close(&self, context: Self::FileContext) {
        let ctx = context.lock().map(|c| (c.path.clone(), c.is_dir, c.written)).ok();
        if let Some((path, is_dir, written)) = ctx {
            if !is_dir && written {
                let _ = self.run(async { self.backend.release(&path, true).await });
            }
        }
    }

    fn create(
        &self,
        file_name: &U16CStr,
        _create_options: u32,
        _granted_access: u32,
        file_attributes: u32,
        _security_descriptor: Option<&[std::ffi::c_void]>,
        _allocation_size: u64,
        _extra_buffer: Option<&[u8]>,
        _extra_buffer_is_reparse_point: bool,
        file_info: &mut OpenFileInfo,
    ) -> winfsp::Result<Self::FileContext> {
        let path = to_path(file_name);
        let is_dir = file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
        if is_dir {
            self.run(async { self.backend.mkdir(&path).await })?;
        } else {
            self.run(async { self.backend.create_file(&path).await })?;
        }
        let node = self.node(&path)?;
        fill_info(file_info.as_mut(), &node);
        Ok(Arc::new(Mutex::new(FileCtx { path, is_dir, delete_on_close: false, written: false, dir: None })))
    }

    fn cleanup(&self, context: &Self::FileContext, _file_name: Option<&U16CStr>, _flags: u32) {
        if let Ok(c) = context.lock() {
            if c.delete_on_close {
                let path = c.path.clone();
                let _ = self.run(async { self.backend.remove(&path).await });
            }
        }
    }

    fn get_file_info(&self, context: &Self::FileContext, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let path = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.path.clone();
        let node = self.node(&path)?;
        fill_info(file_info, &node);
        Ok(())
    }

    fn overwrite(&self, context: &Self::FileContext, _file_attributes: u32, _replace_file_attributes: bool, allocation_size: u64, _extra_buffer: Option<&[u8]>, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let mut c = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        if allocation_size == 0 {
            c.written = true;
        }
        file_info.file_size = 0;
        Ok(())
    }

    fn read_directory(&self, context: &Self::FileContext, _pattern: Option<&U16CStr>, marker: DirMarker, buffer: &mut [u8]) -> winfsp::Result<u32> {
        let mut c = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        if c.dir.is_none() {
            let ino = self.node(&c.path).map(|n| n.id as u64).unwrap_or(0);
            c.dir = Some(self.build_dir_buffer(&c.path, ino)?);
        }
        let dir = c.dir.as_ref().ok_or(windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.clone();
        drop(c);
        Ok(dir.read(marker, buffer))
    }

    fn rename(&self, context: &Self::FileContext, _file_name: &U16CStr, new_file_name: &U16CStr, replace_if_exists: bool) -> winfsp::Result<()> {
        let path = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.path.clone();
        let target = to_path(new_file_name);
        if !replace_if_exists && self.node(&target).is_ok() {
            return Err(windows::Win32::Foundation::STATUS_OBJECT_NAME_COLLISION.into());
        }
        Ok(self.run(async { self.backend.rename(&path, &target).await })?)
    }

    fn set_basic_info(&self, context: &Self::FileContext, _file_attributes: u32, _creation_time: u64, _last_access_time: u64, last_write_time: u64, _last_change_time: u64, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let path = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.path.clone();
        if last_write_time != 0 && last_write_time != u64::MAX {
            let ms = (last_write_time / 10_000) as i64 - 116_444_736_000_000_000i64 / 10_000;
            self.run(async { self.backend.set_mtime(&path, ms).await })?;
        }
        let node = self.node(&path)?;
        fill_info(file_info, &node);
        Ok(())
    }

    fn set_delete(&self, context: &Self::FileContext, _file_name: &U16CStr, delete_file: bool) -> winfsp::Result<()> {
        context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.delete_on_close = delete_file;
        Ok(())
    }

    fn set_file_size(&self, context: &Self::FileContext, new_size: u64, _set_allocation_size: bool, file_info: &mut FileInfo) -> winfsp::Result<()> {
        let mut c = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        c.written = true;
        file_info.file_size = new_size;
        file_info.allocation_size = new_size.div_ceil(4096) * 4096;
        Ok(())
    }

    fn read(&self, context: &Self::FileContext, buffer: &mut [u8], offset: u64) -> winfsp::Result<u32> {
        let path = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?.path.clone();
        let data = self.run(async { self.backend.read_at(&path, offset, buffer.len() as u64).await })?;
        let n = data.len().min(buffer.len());
        buffer[..n].copy_from_slice(&data[..n]);
        Ok(n as u32)
    }

    fn write(&self, context: &Self::FileContext, buffer: &[u8], offset: u64, _write_to_eof: bool, _constrained_io: bool, file_info: &mut FileInfo) -> winfsp::Result<u32> {
        let mut c = context.lock().map_err(|_| windows::Win32::Foundation::STATUS_INTERNAL_ERROR)?;
        c.written = true;
        let path = c.path.clone();
        let n = self.run(async { self.backend.write_at(&path, offset, buffer).await })?;
        let node = self.node(&path)?;
        file_info.file_size = node.size.max(offset + n as u64);
        file_info.allocation_size = file_info.file_size.div_ceil(4096) * 4096;
        Ok(n)
    }

    fn get_volume_info(&self, out_volume_info: &mut winfsp::filesystem::VolumeInfo) -> winfsp::Result<()> {
        let stats = self.run(async { self.backend.repo.stats().await })?;
        out_volume_info.total_size = 1 << 40;
        out_volume_info.free_size = (1 << 40) - stats.bytes.min(1 << 39);
        out_volume_info.set_volume_label("RustiDrive");
        Ok(())
    }
}

pub struct WinMount {
    host: Option<FileSystemHost<WinFs>>,
}

impl WinMount {
    pub fn unmount(&mut self) {
        if let Some(mut h) = self.host.take() {
            h.unmount();
        }
    }
}

pub const WINFSP_MISSING: &str = "WinFsp is not installed. Install it from https://winfsp.dev/rel/ and try again; the file manager works without it, only the drive letter needs it.";

fn winfsp_dll_name() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "winfsp-a64.dll"
    } else {
        "winfsp-x64.dll"
    }
}

/// Installs the WinFsp runtime into `out` from `HKLM\\<subkey>` (`InstallDir`).
fn install_dir(subkey: &str, out: &mut Vec<std::path::PathBuf>) {
    use windows::core::{PCWSTR, w};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 260];
    let mut size = (buf.len() * 2) as u32;
    let subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), w!("InstallDir"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    if status.is_ok() {
        let len = (size as usize / 2).saturating_sub(1);
        if let Ok(s) = String::from_utf16(&buf[..len.min(buf.len())]) {
            out.push(std::path::PathBuf::from(s).join("bin").join(winfsp_dll_name()));
        }
    }
}

/// Where the WinFsp runtime lives, or `None` when it is not installed. Checked without
/// loading anything: next to the executable, `System32`, the default install folders and the
/// `InstallDir` registry value written by the WinFsp installer.
pub fn winfsp_dll_path() -> Option<std::path::PathBuf> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(winfsp_dll_name()));
        }
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        candidates.push(std::path::PathBuf::from(root).join("System32").join(winfsp_dll_name()));
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(var) {
            candidates.push(std::path::PathBuf::from(base).join("WinFsp").join("bin").join(winfsp_dll_name()));
        }
    }
    install_dir("SOFTWARE\\WOW6432Node\\WinFsp", &mut candidates);
    install_dir("SOFTWARE\\WinFsp", &mut candidates);
    candidates.into_iter().find(|p| p.is_file())
}

/// True when the WinFsp runtime is installed.
pub fn winfsp_installed() -> bool {
    winfsp_dll_path().is_some()
}

/// Loads the WinFsp runtime by its full path before the first delayed call into it. The DLL
/// is delay-linked, so without this the first WinFsp function used would abort the process.
fn load_winfsp() -> Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    let path = winfsp_dll_path().ok_or_else(|| RustDriveError::Mount(WINFSP_MISSING.into()))?;
    let wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().chain(Some(0)).collect();
    unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.map(|_| ()).map_err(|e| RustDriveError::Mount(format!("WinFsp is installed but could not be loaded: {e}")))
}

/// Mounts `letter:` (e.g. "T"). Fails clearly when WinFsp is missing or the mount is refused.
pub fn mount(backend: SharedBackend, letter: &str) -> Result<MountedFs> {
    load_winfsp()?;
    let mut params = VolumeParams::default();
    params.prefix("RustiDrive").filesystem_name("RustiDrive").sector_size(4096).file_info_timeout(1000).case_sensitive_search(false).volume_serial_number(0x5255_5354);
    let mut host = FileSystemHost::new(params, WinFs::new(Arc::clone(&backend))).map_err(|e| RustDriveError::Mount(format!("WinFsp could not start: {e}")))?;
    let mount_point = format!("{letter}:");
    host.mount(mount_point.as_str()).map_err(|e| RustDriveError::Mount(format!("could not mount {mount_point}: {e}")))?;
    winfsp::host::FileSystemHost::<WinFs, winfsp::host::FineGuard>::start(&mut host).map_err(|e| RustDriveError::Mount(format!("WinFsp dispatcher failed: {e}")))?;
    Ok(MountedFs { win: Some(Mutex::new(WinMount { host: Some(host) })), status: MountStatus { mounted: true, mount_point: format!("{mount_point}\\"), backend: "winfsp".into(), error: None } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_convert() {
        let wide: Vec<u16> = "\\Docs\\a.txt".encode_utf16().collect();
        let c = winfsp::U16CString::from_vec_truncate(wide);
        assert_eq!(to_path(&c), "/Docs/a.txt");
    }

    #[test]
    fn filetime_epoch_is_positive() {
        assert!(nt_time(0) > 0);
        assert!(nt_time(-1) > 0);
    }

    #[test]
    fn errors_map_to_ntstatus() {
        assert_eq!(nt_status(&RustDriveError::NotFound("x".into())), windows::Win32::Foundation::STATUS_OBJECT_NAME_NOT_FOUND);
    }
}

//! Linux (FUSE3 via fusermount) and macOS (macFUSE) adapter built on `fuser`.
//!
//! Kernel requests arrive on fuser's worker threads; each one is bridged to the Tokio runtime
//! with a handle captured at mount time, so filesystem callbacks never block a runtime worker
//! and the kernel's own request concurrency bounds in-flight work.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

use fuser::{
    FileAttr, FileType, FileHandle, Generation, INodeNo, MountOption, OpenFlags, ReplyAttr, ReplyCreate, ReplyData,
    ReplyDirectory, ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs, ReplyWrite, Request,
};
use rustidrive_app_core::{RustDriveError, Result};
use tokio::runtime::Handle;

use crate::backend::DriveBackend;
use crate::{MountStatus, MountedFs, SharedBackend};

const TTL: Duration = Duration::from_secs(1);
const ROOT_INO: u64 = 1;

fn errno(e: RustDriveError) -> fuser::Errno {
    let code = e.errno();
    if code == 0 {
        fuser::Errno::EIO
    } else {
        fuser::Errno::from_i32(code)
    }
}

fn push(reply: &mut ReplyDirectory, idx: &mut u64, ino: INodeNo, kind: FileType, name: &str) -> bool {
    let ok = reply.add(ino, *idx, kind, name);
    *idx += 1;
    ok
}

fn ms_to_time(ms: i64) -> SystemTime2 {
    let base = std::time::UNIX_EPOCH;
    if ms >= 0 {
        base + Duration::from_millis(ms as u64)
    } else {
        base - Duration::from_millis(ms.unsigned_abs())
    }
}

type SystemTime2 = std::time::SystemTime;

fn attr_for(node: &rustidrive_metadata_store::Node) -> FileAttr {
    let mtime = DriveBackend::mtime_of(node);
    let kind = if node.is_dir() { FileType::Directory } else { FileType::RegularFile };
    FileAttr {
        ino: INodeNo(node.id as u64),
        size: node.size,
        blocks: node.size.div_ceil(512),
        atime: mtime,
        mtime,
        ctime: ms_to_time(node.ctime),
        crtime: mtime,
        kind,
        perm: if node.is_dir() { 0o755 } else { 0o644 },
        nlink: 1,
        uid: 0,
        gid: 0,
        rdev: 0,
        blksize: 4096,
        flags: 0,
    }
}

pub struct FuseFs {
    backend: SharedBackend,
    rt: Handle,
    /// Handles opened for writing: fh -> path.
    writers: std::sync::Mutex<std::collections::HashMap<u64, String>>,
    next_fh: std::sync::atomic::AtomicU64,
}

impl FuseFs {
    pub fn new(backend: SharedBackend) -> Self {
        Self { backend, rt: Handle::current(), writers: std::sync::Mutex::new(std::collections::HashMap::new()), next_fh: std::sync::atomic::AtomicU64::new(2) }
    }

    fn run<T>(&self, fut: impl std::future::Future<Output = Result<T>>) -> Result<T> {
        self.rt.block_on(fut)
    }

    fn path_of(&self, ino: INodeNo) -> Result<String> {
        if ino.0 == ROOT_INO {
            return Ok("/".into());
        }
        self.run(async { self.backend.repo.node_path(ino.0 as i64).await })
    }

    fn attr(&self, ino: INodeNo) -> Result<FileAttr> {
        let path = self.path_of(ino)?;
        self.attr_by_path(&path)
    }

    fn attr_by_path(&self, path: &str) -> Result<FileAttr> {
        let p = path.to_string();
        let node = self.run(async { self.backend.repo.resolve(&p).await })?.ok_or_else(|| RustDriveError::NotFound(p))?;
        Ok(attr_for(&node))
    }
}

fn is_writable(flags: OpenFlags) -> bool {
    flags.0 & 3 != 0
}

impl fuser::Filesystem for FuseFs {
    fn lookup(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let parent_path = match self.path_of(parent) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        let child = match rustidrive_metadata_store::join_path(&parent_path, &name.to_string_lossy()) {
            Some(c) => c,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        match self.attr_by_path(&child) {
            Ok(a) => reply.entry(&TTL, &a, Generation(0)),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn getattr(&self, _req: &Request<'_>, ino: INodeNo, _fh: Option<FileHandle>, reply: ReplyAttr) {
        match self.attr(ino) {
            Ok(a) => reply.attr(&TTL, &a),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn opendir(&self, _req: &Request<'_>, _ino: INodeNo, _flags: OpenFlags, reply: ReplyOpen) {
        reply.opened(FileHandle(0), fuser::FopenFlags::empty());
    }

    fn releasedir(&self, _req: &Request<'_>, _ino: INodeNo, _fh: FileHandle, _flags: OpenFlags, reply: ReplyEmpty) {
        reply.ok();
    }

    fn readdir(&self, _req: &Request<'_>, ino: INodeNo, _fh: FileHandle, offset: u64, mut reply: ReplyDirectory) {
        let path = match self.path_of(ino) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        let entries = match self.run(async { self.backend.list_dir(&path).await }) {
            Ok(e) => e,
            Err(e) => return reply.error(errno(e)),
        };
        let mut idx: u64 = 0;
        push(&mut reply, &mut idx, ino, FileType::Directory, ".");
        push(&mut reply, &mut idx, ino, FileType::Directory, "..");
        for e in entries {
            if idx < offset {
                idx += 1;
                continue;
            }
            let child = match rustidrive_metadata_store::join_path(&path, &e.name) {
                Some(c) => c,
                None => continue,
            };
            let Ok(a) = self.attr_by_path(&child) else { continue };
            if !push(&mut reply, &mut idx, a.ino, if e.is_dir { FileType::Directory } else { FileType::RegularFile }, &e.name) {
                break;
            }
        }
        reply.ok();
    }

    fn open(&self, _req: &Request<'_>, ino: INodeNo, flags: OpenFlags, _kill_suid_gid: bool, reply: ReplyOpen) {
        let path = match self.path_of(ino) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        let fh = self.next_fh.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if is_writable(flags) {
            if let Err(e) = self.run(async { self.backend.open_for_write(&path).await }) {
                return reply.error(errno(e));
            }
            self.writers.lock().expect("writers").insert(fh, path);
        }
        reply.opened(FileHandle(fh), fuser::FopenFlags::empty());
    }

    fn read(&self, _req: &Request<'_>, ino: INodeNo, _fh: FileHandle, offset: u64, size: u32, _flags: OpenFlags, _lock_owner: Option<fuser::LockOwner>, reply: ReplyData) {
        let path = match self.path_of(ino) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        match self.run(async { self.backend.read_at(&path, offset, size as u64).await }) {
            Ok(d) => reply.data(&d),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn write(&self, _req: &Request<'_>, ino: INodeNo, fh: FileHandle, offset: u64, data: &[u8], _write_flags: fuser::WriteFlags, _flags: OpenFlags, _lock_owner: Option<fuser::LockOwner>, reply: ReplyWrite) {
        let path = match self.writers.lock().expect("writers").get(&fh.0).cloned().or_else(|| self.path_of(ino).ok()) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::ENOENT),
        };
        match self.run(async { self.backend.write_at(&path, offset, data).await }) {
            Ok(n) => reply.written(n),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn flush(&self, _req: &Request<'_>, _ino: INodeNo, _fh: FileHandle, _lock_owner: fuser::LockOwner, reply: ReplyEmpty) {
        reply.ok();
    }

    fn release(&self, _req: &Request<'_>, _ino: INodeNo, fh: FileHandle, _flags: OpenFlags, _lock_owner: Option<fuser::LockOwner>, _flush: bool, reply: ReplyEmpty) {
        let writer = self.writers.lock().expect("writers").remove(&fh.0);
        if let Some(path) = writer {
            if let Err(e) = self.run(async { self.backend.release(&path, true).await }) {
                return reply.error(errno(e));
            }
        }
        reply.ok();
    }

    fn create(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, _mode: fuser::Mode, _umask: fuser::Mode, _flags: OpenFlags, _kill_suid_gid: bool, _owner: fuser::Owner, _security_contexts: &[fuser::SecurityContext<'_>], reply: ReplyCreate) {
        let parent_path = match self.path_of(parent) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        let path = match rustidrive_metadata_store::join_path(&parent_path, &name.to_string_lossy()) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        if let Err(e) = self.run(async { self.backend.create_file(&path).await }) {
            return reply.error(errno(e));
        }
        let fh = self.next_fh.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.writers.lock().expect("writers").insert(fh, path.clone());
        match self.attr_by_path(&path) {
            Ok(a) => reply.created(&TTL, &a, Generation(0), FileHandle(fh), fuser::FopenFlags::empty()),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn mkdir(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, _mode: fuser::Mode, _umask: fuser::Mode, _owner: fuser::Owner, _security_contexts: &[fuser::SecurityContext<'_>], reply: ReplyEntry) {
        let parent_path = match self.path_of(parent) {
            Ok(p) => p,
            Err(e) => return reply.error(errno(e)),
        };
        let path = match rustidrive_metadata_store::join_path(&parent_path, &name.to_string_lossy()) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        if let Err(e) = self.run(async { self.backend.mkdir(&path).await }) {
            return reply.error(errno(e));
        }
        match self.attr_by_path(&path) {
            Ok(a) => reply.entry(&TTL, &a, Generation(0)),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn unlink(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        self.remove_common(parent, name, reply);
    }

    fn rmdir(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        self.remove_common(parent, name, reply);
    }

    fn rename(&self, _req: &Request<'_>, parent: INodeNo, name: &OsStr, newparent: INodeNo, newname: &OsStr, _flags: fuser::RenameFlags, _owner: Option<fuser::Owner>, reply: ReplyEmpty) {
        let from = match self.path_of(parent).ok().and_then(|p| rustidrive_metadata_store::join_path(&p, &name.to_string_lossy())) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        let to = match self.path_of(newparent).ok().and_then(|p| rustidrive_metadata_store::join_path(&p, &newname.to_string_lossy())) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        match self.run(async { self.backend.rename(&from, &to).await }) {
            Ok(()) => reply.ok(),
            Err(e) => reply.error(errno(e)),
        }
    }

    fn statfs(&self, _req: &Request<'_>, _ino: INodeNo, reply: ReplyStatfs) {
        let stats = self.run(async { self.backend.repo.stats().await }).unwrap_or_default();
        let blocks = stats.bytes.div_ceil(4096).max(1024);
        reply.statfs(blocks, u64::MAX / 4096, u64::MAX / 4096, stats.files + stats.folders + 1, u64::MAX, 4096, 255, 4096);
    }
}

impl FuseFs {
    fn remove_common(&self, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let path = match self.path_of(parent).ok().and_then(|p| rustidrive_metadata_store::join_path(&p, &name.to_string_lossy())) {
            Some(p) => p,
            None => return reply.error(fuser::Errno::EINVAL),
        };
        match self.run(async { self.backend.remove(&path).await }) {
            Ok(()) => reply.ok(),
            Err(e) => reply.error(errno(e)),
        }
    }
}

/// Mounts the drive at `mountpoint` and returns once the kernel confirms the mount.
pub fn mount(backend: SharedBackend, mountpoint: &Path) -> Result<MountedFs> {
    if !mountpoint.exists() {
        std::fs::create_dir_all(mountpoint)?;
    }
    let mut config = fuser::Config::default();
    config.mount_options = vec![MountOption::AutoUnmount, MountOption::FsName("rustidrive".into())];
    let session = fuser::spawn_mount(FuseFs::new(Arc::clone(&backend)), mountpoint, &config)?;
    Ok(MountedFs { fuse: Some(session), status: MountStatus { mounted: true, mount_point: mountpoint.display().to_string(), backend: "fuse".into(), error: None } })
}


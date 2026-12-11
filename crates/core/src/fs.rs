//! Writing a file whole or not at all (DECISIONS D16).
//!
//! A [`TempFile`] is a new file next to the output, which is written and
//! then published under the output's name, so that the output is always
//! either absent, the old file or the whole new one. It is removed if it
//! is dropped unpublished, on an error or a panic. It is published one of
//! two ways:
//!
//! * [`TempFile::persist_replace`] renames it onto the output, replacing a
//!   regular file there: `inject`, `Mp4Writer`, and `spherecut frame
//!   --overwrite`.
//! * [`TempFile::persist_new`] publishes it only if nothing is there, with
//!   `renameat2(RENAME_NOREPLACE)`, which fails with `EEXIST` if anything
//!   has turned up at the output since it was checked, so an existing
//!   output is never replaced: `spherecut frame` without `--overwrite`,
//!   renders, new projects. Where the filesystem doesn't take the flag it
//!   uses `link(2)`, which refuses the same way, and on one without hard
//!   links either it creates the output with `O_CREAT | O_EXCL` and copies
//!   the file into it.
//!
//! A temporary file holds an exclusive `flock` for its life, so that
//! [`sweep_temp_files`] can tell one a killed writer left (whose lock the
//! kernel let go) from one that is still being written: it removes only
//! those whose lock it can take and that are more than [`SWEEP_AGE`] old.
//!
//! [`open_regular`], the one helper here for reading, opens a file without
//! waiting on a pipe or a device, and only when it is a regular file of at
//! most a given size.

use std::fs::{File, OpenOptions, Permissions, TryLockError};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Seek, SeekFrom};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rustix::fs::OFlags;

use crate::blocking::may_block;
use crate::brand::APP_SLUG;

/// How many names [`TempFile::create`] tries before giving up.
pub const TEMP_ATTEMPTS: usize = 16;

/// How long ago a temporary file must last have been written for
/// [`sweep_temp_files`] to take it, besides its lock being free: far
/// longer than the moment between a file's creation and its lock, which
/// is all the age guards (60 s until A2.4, D58).
pub const SWEEP_AGE: Duration = Duration::from_secs(10);

/// A name for a temporary file: hidden, recognisably ours, the same short
/// length whatever the output is called, and random, so that a file left
/// by a killed run (whose pid may well come round again) is not in the way.
fn temp_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    // RandomState is seeded from the OS's random source.
    let r = RandomState::new().hash_one((std::process::id(), n));
    format!(".{APP_SLUG}-{r:016x}.tmp")
}

/// Whether `name` is a temporary file's name, as [`TempFile::create`]
/// makes them: for tests that check none is left behind.
pub fn is_temp_name(name: &str) -> bool {
    name.strip_prefix(&format!(".{APP_SLUG}-"))
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The file that writing to `path` would write: `path` itself, or the file
/// a symlink there points to, through any chain of links. A dangling link
/// gives the file that writing through it would create.
pub fn follow_links(path: &Path) -> io::Result<PathBuf> {
    may_block("reading symbolic links");
    let mut p = path.to_path_buf();
    // The kernel's own limit for one lookup.
    for _ in 0..40 {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.file_type().is_symlink() => {
                let target = std::fs::read_link(&p)?;
                // Relative targets are relative to the link's directory.
                p = match p.parent() {
                    Some(dir) => dir.join(target),
                    None => target,
                };
            }
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(p),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// The file at `path` where the kernel finds it, in its real folder: a
/// project file's own place (the project review's F031). Links at the
/// path's end are followed as [`follow_links`] follows them, but each
/// from the real folder of the link, and the folder that holds the file
/// is resolved physically (`realpath`), so a `..` in a link's target or
/// in the path is taken where the kernel takes it, never lexically
/// across a linked folder. A project's media paths are made relative to
/// the folder this gives once each is named nearest it ([`name_near`],
/// R8), and read back lexically from it (D47). The
/// file itself need not exist, as when a project is saved for the first
/// time, but its folder must.
pub fn real_file(path: &Path) -> io::Result<PathBuf> {
    may_block("resolving a file's folder");
    let mut p = std::path::absolute(path)?;
    // The kernel's own limit for one lookup, as in `follow_links`.
    for _ in 0..40 {
        let Some(name) = p.file_name() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path names no file",
            ));
        };
        let folder = std::fs::canonicalize(p.parent().unwrap_or(Path::new("/")))?;
        let here = folder.join(name);
        match std::fs::symlink_metadata(&here) {
            // A relative target is relative to the link's real folder;
            // an absolute one replaces it.
            Ok(m) if m.file_type().is_symlink() => p = folder.join(std::fs::read_link(&here)?),
            Ok(_) => return Ok(here),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(here),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// `path` (absolute and lexical) named as near `folder` (a real folder,
/// as [`real_file`] names a project's) as the kernel lets it be: of the
/// names of it that one of its folders gives, named physically with the
/// rest of `path` kept as it is, the one that shares the most of
/// `folder`, and of those the one that resolves least, `path` itself
/// first. Its own name is never resolved, so a linked clip keeps its
/// name, and a folder that is missing (media offline) gives no name. So
/// a media named through a linked ancestor of the project's folder is
/// stored from the folder it is really in, not by a path that climbs to
/// the root and back down (the M3.9 review's R8), and one in a linked
/// folder within the project's (footage on another disk) keeps the
/// link's name, so the folder moved with its link keeps its media (that
/// fix's review). Each name is the same file, as `path` holds no `..`.
pub fn name_near(path: &Path, folder: &Path) -> PathBuf {
    may_block("resolving a file's folders");
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    let shared = |p: &Path| {
        p.components()
            .zip(folder.components())
            .take_while(|(a, b)| a == b)
            .count()
    };
    let mut best = (shared(path), path.to_path_buf());
    // From the root down, so that a tie keeps the name resolved least.
    let mut ancestors: Vec<&Path> = parent.ancestors().collect();
    ancestors.reverse();
    for a in ancestors {
        // A folder that is missing has none below it either.
        let Ok(real) = std::fs::canonicalize(a) else {
            break;
        };
        let Ok(rest) = path.strip_prefix(a) else {
            continue;
        };
        let named = real.join(rest);
        let n = shared(&named);
        if n > best.0 {
            best = (n, named);
        }
    }
    best.1
}

/// What is at `dest`, if it is a regular file that a rename may replace;
/// `None` if nothing is. Anything else is refused: a rename over a
/// directory fails, but only once all the work is done, and one over a
/// pipe, device or socket (`/dev/null`, say) replaces the node instead of
/// writing to it. Links are followed.
pub fn replaceable(dest: &Path) -> io::Result<Option<std::fs::Metadata>> {
    may_block("reading a file's metadata");
    match std::fs::metadata(dest) {
        Ok(m) if m.is_dir() => Err(io::ErrorKind::IsADirectory.into()),
        Ok(m) if !m.is_file() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "it is not a regular file (a pipe, device or socket, say), so it would be \
             replaced rather than written",
        )),
        Ok(m) => Ok(Some(m)),
        // Missing; any other error shows when the file is created or renamed.
        Err(_) => Ok(None),
    }
}

/// Why a publish ([`TempFile::publish_replace_with`],
/// [`TempFile::publish_new_with`]) failed: before the file was in place,
/// or after, when only the folder's flush failed. The public `persist_*`
/// give either as their `io::Error`.
#[derive(Debug)]
pub(crate) enum PublishError {
    /// Nothing was published: the output is as it was.
    Failed(io::Error),
    /// The file is in place under its name, with `meta`, but the folder
    /// couldn't be flushed after (`EIO`, `ENOSPC`, `EDQUOT`), so a crash
    /// before the disk catches up may lose the name (the M3.9 review's
    /// R3). A caller that keeps what it wrote takes it as published.
    /// (Boxed, as the metadata is large beside an `io::Error`.)
    NotFlushed {
        meta: Box<std::fs::Metadata>,
        source: io::Error,
    },
}

impl PublishError {
    /// The error alone, as the public `persist_*` give it.
    fn into_io(self) -> io::Error {
        match self {
            PublishError::Failed(e) | PublishError::NotFlushed { source: e, .. } => e,
        }
    }
}

impl From<io::Error> for PublishError {
    fn from(e: io::Error) -> PublishError {
        PublishError::Failed(e)
    }
}

/// A new file next to `dest`, published onto it by
/// [`TempFile::persist_replace`] or [`TempFile::persist_new`], and removed
/// if dropped before that (on an error or a panic). `dest` itself is
/// written, so follow links first ([`follow_links`]) to write through
/// them; it must be a regular file or nothing.
#[derive(Debug)]
pub struct TempFile {
    path: PathBuf,
    dest: PathBuf,
    file: File,
    persisted: bool,
}

impl TempFile {
    /// A temporary file for `dest`, in its directory. When `dest` is a
    /// regular file it would replace, the new file has its permission
    /// bits (not its owner, ACLs or extended attributes), and until they
    /// are set it is private, so a private output is never readable while
    /// it is written.
    pub fn create(dest: &Path) -> io::Result<Self> {
        Self::create_named(dest, temp_name)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn dest(&self) -> &Path {
        &self.dest
    }

    pub fn file(&self) -> &File {
        &self.file
    }

    pub fn file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    /// [`TempFile::create`] with names from `name`. A name that is taken
    /// (by another writer, or left over from a killed one) is skipped for
    /// the next, since `create_new` never opens an existing file.
    fn create_named(dest: &Path, mut name: impl FnMut() -> String) -> io::Result<Self> {
        may_block("creating a file");
        if dest.file_name().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "output path has no file name",
            ));
        }
        let keep = replaceable(dest)?.map(|m| m.permissions().mode() & 0o777);
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create_new(true);
        if keep.is_some() {
            opts.mode(0o600);
        }
        for _ in 0..TEMP_ATTEMPTS {
            let path = dest.with_file_name(name());
            match opts.open(&path) {
                Ok(file) => {
                    // A sweep that opened it first holds the lock for a
                    // moment, and this waits that out. Where there are no
                    // locks (some network filesystems) a sweep can't take
                    // one either, so it leaves the file alone.
                    if let Err(e) = file.lock() {
                        tracing::debug!("no lock on {}: {e}", path.display());
                    }
                    let tmp = TempFile {
                        path,
                        dest: dest.to_path_buf(),
                        file,
                        persisted: false,
                    };
                    if let Some(mode) = keep {
                        tmp.file.set_permissions(Permissions::from_mode(mode))?;
                    }
                    return Ok(tmp);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("no free temporary file name in {TEMP_ATTEMPTS} tries"),
        ))
    }

    /// Flush to disk and rename onto `dest`, replacing the regular file
    /// there, if any, then flush the folder (D16). A failed flush of the
    /// folder is an error too, though the file is in place by then.
    pub fn persist_replace(self) -> io::Result<()> {
        self.persist_replace_with(sync_folder)
    }

    /// [`TempFile::persist_replace`], syncing the folder with `sync`,
    /// which tests count.
    pub(crate) fn persist_replace_with(
        self,
        sync: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<()> {
        self.publish_replace_with(sync)
            .map(drop)
            .map_err(PublishError::into_io)
    }

    /// [`TempFile::persist_replace`], giving the published file's metadata,
    /// and telling a failed flush of the folder after the rename apart
    /// ([`PublishError::NotFlushed`]). The metadata is taken before the
    /// rename, which keeps the file (its device, inode, size and mtime),
    /// so that nothing after it can fail as though nothing was published.
    pub(crate) fn publish_replace_with(
        mut self,
        sync: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<std::fs::Metadata, PublishError> {
        may_block("writing a file to disk");
        self.file.sync_all()?;
        let meta = self.file.metadata()?;
        // Something may have turned up at `dest` while the file was written.
        replaceable(&self.dest)?;
        std::fs::rename(&self.path, &self.dest)?;
        self.persisted = true;
        self.synced(sync, meta)
    }

    /// Flush to disk and publish as `dest` only if nothing is there, not
    /// even a dangling symlink: an error of kind
    /// [`AlreadyExists`](io::ErrorKind::AlreadyExists) otherwise, which
    /// leaves what is there alone, whenever it turned up. The temp file is
    /// gone either way. Once published, the folder is flushed too (D16).
    pub fn persist_new(self) -> io::Result<()> {
        self.publish_new().map(drop).map_err(PublishError::into_io)
    }

    /// [`TempFile::persist_new`], giving the published file's metadata:
    /// the temporary file's own where it was renamed or linked in (taken
    /// before, as the rename and the link keep the file), the copy's
    /// where it was copied, which is another file (the project review's
    /// F032); a failed flush of the folder after the publish is
    /// [`PublishError::NotFlushed`], with it.
    pub(crate) fn publish_new(self) -> Result<std::fs::Metadata, PublishError> {
        self.publish_new_with(
            rename_new,
            |from, to| std::fs::hard_link(from, to),
            sync_folder,
        )
    }

    /// [`TempFile::publish_new`] as the public [`TempFile::persist_new`]
    /// gives it, for tests.
    #[cfg(test)]
    pub(crate) fn persist_new_with(
        self,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
        link: impl FnOnce(&Path, &Path) -> io::Result<()>,
        sync: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<std::fs::Metadata> {
        self.publish_new_with(rename, link, sync)
            .map_err(PublishError::into_io)
    }

    /// [`TempFile::publish_new`], publishing with `rename` or else `link`,
    /// which tests make refuse as filesystems without them do, and
    /// syncing the folder with `sync`, which tests count.
    pub(crate) fn publish_new_with(
        mut self,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
        link: impl FnOnce(&Path, &Path) -> io::Result<()>,
        sync: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<std::fs::Metadata, PublishError> {
        may_block("writing a file to disk");
        self.file.sync_all()?;
        // Before the publish, so that nothing after it can fail as though
        // nothing was published: a rename or a link keeps the file.
        let meta = self.file.metadata()?;
        // One step that leaves nothing at the temporary name and is never
        // a part of the file at the output, as the copy below can be.
        match rename(&self.path, &self.dest) {
            Ok(()) => {
                self.persisted = true;
                return self.synced(sync, meta);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e.into()),
            // The filesystem doesn't take the flag (EINVAL), or the kernel
            // is older than it (ENOSYS); any other refusal the link meets
            // too.
            Err(e) => tracing::debug!(
                "no rename without replacing to {} ({e}); linking instead",
                self.dest.display()
            ),
        }
        let copy = match link(&self.path, &self.dest) {
            Ok(()) => None,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e.into()),
            // No hard links here (EPERM on FAT, EOPNOTSUPP or ENOSYS on
            // some network filesystems), or another refusal, which the
            // exclusive create then meets too and reports.
            Err(e) => {
                tracing::debug!(
                    "no hard link to {} ({e}); copying instead",
                    self.dest.display()
                );
                Some(self.copy_to_new()?)
            }
        };
        // `dest` holds the file now, under its own name too; the temp
        // name goes, as on a drop.
        self.persisted = true;
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!("could not remove {}: {e}", self.path.display());
        }
        self.synced(sync, copy.unwrap_or(meta))
    }

    /// After a publish of the file with `meta`, flush the folder `dest` is
    /// in with `sync`, so that the name survives a crash as the bytes do
    /// (the project review's F033). Best effort: what says the folder
    /// can't be synced here ([`cannot_sync`]) passes, logged; a failed
    /// sync is [`PublishError::NotFlushed`], the file in place.
    fn synced(
        &self,
        sync: impl FnOnce(&Path) -> io::Result<()>,
        meta: std::fs::Metadata,
    ) -> Result<std::fs::Metadata, PublishError> {
        if sync_left_out() {
            return Ok(meta);
        }
        let folder = match self.dest.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        match sync(folder) {
            Ok(()) => Ok(meta),
            Err(e) if cannot_sync(&e) => {
                tracing::debug!("{} can't be synced here: {e}", folder.display());
                Ok(meta)
            }
            Err(source) => Err(PublishError::NotFlushed {
                meta: Box::new(meta),
                source,
            }),
        }
    }

    /// Create `dest` exclusively, copy the file into it and flush it,
    /// removing it again if the copy fails: what [`persist_new`]
    /// does without hard links. The copy's metadata, once flushed.
    ///
    /// [`persist_new`]: TempFile::persist_new
    fn copy_to_new(&mut self) -> io::Result<std::fs::Metadata> {
        let mode = self.file.metadata()?.permissions().mode() & 0o777;
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&self.dest)?;
        let copied = (|| {
            self.file.seek(SeekFrom::Start(0))?;
            io::copy(&mut self.file, &mut out)?;
            out.sync_all()?;
            out.metadata()
        })();
        if copied.is_err() {
            // The exclusive create made it ours, so it is ours to remove.
            drop(out);
            if let Err(r) = std::fs::remove_file(&self.dest) {
                tracing::warn!("could not remove {}: {r}", self.dest.display());
            }
        }
        copied
    }
}

#[cfg(test)]
thread_local! {
    /// Tests' switch that leaves a publish's folder sync out, for the
    /// control that shows the count of syncs sees one go missing.
    static LEAVE_SYNC_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a test has left the folder sync out.
fn sync_left_out() -> bool {
    #[cfg(test)]
    {
        LEAVE_SYNC_OUT.get()
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// Flush `folder` to disk: `fsync` on the folder, which makes the names
/// in it durable as the file's own `fsync` makes its bytes (D16).
pub(crate) fn sync_folder(folder: &Path) -> io::Result<()> {
    OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::DIRECTORY.bits() as i32)
        .open(folder)?
        .sync_all()
}

/// Whether `e`, from [`sync_folder`], says this folder can't be synced
/// here rather than that its sync failed, so that the publish stands:
/// `EINVAL`, `EOPNOTSUPP` and `ENOSYS` (a filesystem without `fsync` on a
/// folder, as some FUSE and network ones are), `EBADF` (one that won't
/// sync a folder opened only for reading), and `EACCES` and `EPERM` (a
/// folder that may be written but not opened, mode 0300 say). Anything
/// else (`EIO`, `ENOSPC`, `EDQUOT`) says the name may not be on disk.
fn cannot_sync(e: &io::Error) -> bool {
    use rustix::io::Errno;
    // EOPNOTSUPP is ENOTSUP on Linux.
    matches!(
        Errno::from_io_error(e),
        Some(
            Errno::INVAL
                | Errno::OPNOTSUPP
                | Errno::NOSYS
                | Errno::BADF
                | Errno::ACCESS
                | Errno::PERM
        )
    )
}

/// Rename `from` to `to` unless something is at `to`, even a dangling
/// link: `renameat2` with `RENAME_NOREPLACE`.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(io::Error::from)
}

/// Remove the temporary files that killed writers left in `dir` (D16):
/// those named as [`TempFile::create`] names them whose lock can be
/// taken, so that nothing holds them open any more, and that were last
/// written more than `older_than` ago ([`SWEEP_AGE`]). Anything else is
/// left: a file being written, another program's, a link, a pipe. The
/// paths removed; a file that can't be looked at is skipped.
pub fn sweep_temp_files(dir: &Path, older_than: Duration) -> io::Result<Vec<PathBuf>> {
    may_block("sweeping temporary files");
    let mut removed = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        if !entry.file_name().to_str().is_some_and(is_temp_name) {
            continue;
        }
        let path = entry.path();
        match sweep(&path, older_than) {
            Ok(true) => removed.push(path),
            Ok(false) => {}
            Err(e) => tracing::debug!("not sweeping {}: {e}", path.display()),
        }
    }
    Ok(removed)
}

/// Remove `path` if it is a regular file whose lock is free and that is
/// older than `older_than`: whether it was removed.
fn sweep(path: &Path, older_than: Duration) -> io::Result<bool> {
    // Never through a link, nor waiting on a pipe given a temp name.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Ok(false);
    }
    match file.try_lock() {
        Ok(()) => {}
        // Its writer is alive.
        Err(TryLockError::WouldBlock) => return Ok(false),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    // A time to come (another machine's clock) counts as now.
    let age = meta.modified()?.elapsed().unwrap_or(Duration::ZERO);
    if age <= older_than {
        return Ok(false);
    }
    // The name still names the file locked.
    let now = std::fs::symlink_metadata(path)?;
    if (now.dev(), now.ino()) != (meta.dev(), meta.ino()) {
        return Ok(false);
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

/// Bytes free to an unprivileged writer on the filesystem holding `path`
/// (`statvfs`'s available blocks).
pub fn free_space(path: &Path) -> io::Result<u64> {
    may_block("reading a filesystem's free space");
    let s = rustix::fs::statvfs(path)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

/// `path` opened to read, without waiting on what it names, and only when
/// it is a regular file of at most `max` bytes (M3 plan 17: a stitch
/// profile's load is its first caller, since camera has no rustix).
///
/// It calls [`may_block`] first, as [`free_space`] does, so that a call on
/// the UI thread panics (DECISIONS D62, D34). It opens with `O_NONBLOCK`,
/// as the project file's load does, so that a FIFO with no writer is
/// refused at once and never waited on, and it follows a symbolic link as
/// any open does. What isn't a regular file is refused with
/// [`io::ErrorKind::InvalidInput`] and a file of more than `max` bytes with
/// [`io::ErrorKind::FileTooLarge`], both judged on the opened file's
/// metadata and never by the path again. A caller still caps its read at
/// `max`, since a file may grow after the check: the project file's load
/// takes the cap and one byte more.
pub fn open_regular(path: &Path, max: u64) -> io::Result<File> {
    may_block("opening a file");
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NONBLOCK.bits() as i32)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file (a folder, a pipe or a device, say)",
        ));
    }
    if meta.len() > max {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!("larger than {max} bytes"),
        ));
    }
    Ok(file)
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.persisted
            && let Err(e) = std::fs::remove_file(&self.path)
        {
            tracing::warn!("could not remove {}: {e}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    use super::*;

    /// A test's own directory in the system's temp dir, removed with what
    /// it holds when dropped, so also when the test fails.
    struct TempDir(PathBuf);

    impl std::ops::Deref for TempDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Writing a file can block, so the UI thread may not (M1 plan
    /// section 8.6): marked as the UI thread, a thread that makes a
    /// temporary file panics before anything is created.
    #[test]
    fn the_ui_thread_may_not_write_files() {
        let dir = tmpdir("ui-thread");
        let dest = dir.join("out.png");
        let e = std::thread::spawn(move || {
            crate::blocking::mark_ui_thread_with(crate::blocking::OnBlock::Panic);
            TempFile::create(&dest)
        })
        .join()
        .unwrap_err();
        let message = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(
            message.starts_with("creating a file would block the UI thread"),
            "{message}"
        );
        assert_eq!(listing(&dir), Vec::<String>::new());
        // Unmarked, the same call goes ahead.
        TempFile::create(&dir.join("out.png")).unwrap();
    }

    fn tmpdir(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("spherecut-fs-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// File names in `dir`, sorted; temp files show up here.
    fn listing(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
    }

    impl TempFile {
        /// The same file, published at `dest` instead: as when something
        /// turns up at an output after its temp file was made.
        fn aimed_at(mut self, dest: &Path) -> TempFile {
            self.dest = dest.to_path_buf();
            self
        }
    }

    fn written(dest: &Path, bytes: &[u8]) -> TempFile {
        let mut t = TempFile::create(dest).unwrap();
        t.file_mut().write_all(bytes).unwrap();
        t
    }

    /// Make a unix socket at `p`; it stays when its listener is closed.
    fn socket(p: &Path) {
        std::os::unix::net::UnixListener::bind(p).map(drop).unwrap();
    }

    #[test]
    fn temp_names_are_short_and_fresh() {
        let dir = tmpdir("temp-names");
        // The longest legal name: the temp name must not grow with it.
        let dest = dir.join("o".repeat(251) + ".mp4");
        let a = TempFile::create(&dest).unwrap();
        let b = TempFile::create(&dest).unwrap();
        assert_ne!(a.path, b.path);
        for t in [&a, &b] {
            assert_eq!(t.path.parent(), dest.parent());
            let name = t.path.file_name().unwrap().to_str().unwrap();
            assert!(
                name.starts_with(".spherecut-") && name.ends_with(".tmp") && name.len() == 31,
                "{name}"
            );
            assert!(is_temp_name(name), "{name}");
        }
        assert!(!is_temp_name(".spherecut-0123.tmp"));
        assert!(!is_temp_name("out.png"));
        drop((a, b));
        assert!(listing(&dir).is_empty());
    }

    #[test]
    fn taken_temp_names_are_skipped() {
        // A killed run leaves its temp file behind, and a later one may
        // come up with the same name (pid-based names used to, every time).
        let dir = tmpdir("temp-taken");
        let dest = dir.join("out.mp4");
        for n in [".left-0.tmp", ".left-1.tmp"] {
            std::fs::write(dir.join(n), b"leftover").unwrap();
        }
        let mut names = [".left-0.tmp", ".left-1.tmp", ".fresh.tmp"].into_iter();
        let t = TempFile::create_named(&dest, || names.next().unwrap().into()).unwrap();
        assert_eq!(t.path, dir.join(".fresh.tmp"));
        t.persist_replace().unwrap();
        assert_eq!(std::fs::read(dir.join(".left-0.tmp")).unwrap(), b"leftover");
        assert_eq!(listing(&dir), [".left-0.tmp", ".left-1.tmp", "out.mp4"]);

        // It gives up after a bounded number of tries.
        let mut tries = 0;
        let r = TempFile::create_named(&dest, || {
            tries += 1;
            ".left-0.tmp".into()
        });
        assert_eq!(
            r.err().map(|e| e.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert_eq!(tries, TEMP_ATTEMPTS);
        assert_eq!(listing(&dir), [".left-0.tmp", ".left-1.tmp", "out.mp4"]);
    }

    #[test]
    fn persist_replace_replaces_and_keeps_permissions() {
        let dir = tmpdir("replace");
        let out = dir.join("out.png");
        for m in [0o600, 0o640, 0o755, 0o444] {
            std::fs::remove_file(&out).ok();
            std::fs::write(&out, b"old").unwrap();
            std::fs::set_permissions(&out, Permissions::from_mode(m)).unwrap();
            // The temp file has them from the start.
            let tmp = written(&out, b"new");
            assert_eq!(mode(tmp.path()), m);
            tmp.persist_replace().unwrap();
            assert_eq!(mode(&out), m, "{m:o}");
            assert_eq!(std::fs::read(&out).unwrap(), b"new");
        }
        assert_eq!(listing(&dir), ["out.png"]);
    }

    #[test]
    fn persist_replace_refuses_what_turns_up_that_is_not_a_file() {
        // A directory, or a socket, that turns up while the file is
        // written makes the rename fail, and the temp file goes too.
        let dir = tmpdir("late");
        let late = dir.join("late.png");
        let tmp = written(&late, b"new");
        std::fs::create_dir(&late).unwrap();
        assert_eq!(
            tmp.persist_replace().unwrap_err().kind(),
            io::ErrorKind::IsADirectory
        );
        let sock = dir.join("sock.png");
        let tmp = written(&sock, b"new");
        socket(&sock);
        let e = tmp.persist_replace().unwrap_err();
        assert!(e.to_string().contains("not a regular file"), "{e}");
        assert!(sock.metadata().unwrap().file_type().is_socket());
        assert!(late.is_dir());
        assert_eq!(listing(&dir), ["late.png", "sock.png"]);
    }

    /// What `renameat2` says where the filesystem doesn't take
    /// `RENAME_NOREPLACE`.
    fn no_flag(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(22))
    }

    #[test]
    fn persist_new_publishes_with_a_rename_or_else_a_link() {
        let dir = tmpdir("new");
        let out = dir.join("out.png");
        let tmp = written(&out, b"picture");
        let (made, ino) = (mode(tmp.path()), tmp.file().metadata().unwrap().ino());
        tmp.persist_new().unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"picture");
        assert_eq!(mode(&out), made);
        let meta = std::fs::metadata(&out).unwrap();
        assert_eq!(
            (meta.ino(), meta.nlink()),
            (ino, 1),
            "the file itself, once"
        );
        assert_eq!(listing(&dir), ["out.png"]);

        let out = dir.join("linked.png");
        let tmp = written(&out, b"linked");
        tmp.persist_new_with(
            no_flag,
            |from, to| std::fs::hard_link(from, to),
            sync_folder,
        )
        .unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"linked");
        // One name left: the temp name was removed after the link.
        assert_eq!(std::fs::metadata(&out).unwrap().nlink(), 1);
        assert_eq!(listing(&dir), ["linked.png", "out.png"]);
        let tmp = written(&out, b"again");
        let e = tmp
            .persist_new_with(
                no_flag,
                |from, to| std::fs::hard_link(from, to),
                sync_folder,
            )
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&out).unwrap(), b"linked");
        assert_eq!(listing(&dir), ["linked.png", "out.png"]);
    }

    #[test]
    fn persist_new_refuses_an_existing_output() {
        let dir = tmpdir("exists");
        // A file, a directory, a socket, and links to a file and to
        // nothing: none is touched, and each is AlreadyExists.
        let file = dir.join("file.png");
        std::fs::write(&file, b"old").unwrap();
        let sub = dir.join("dir.png");
        std::fs::create_dir(&sub).unwrap();
        let sock = dir.join("sock.png");
        socket(&sock);
        let link = dir.join("link.png");
        std::os::unix::fs::symlink("file.png", &link).unwrap();
        let dangling = dir.join("dangling.png");
        std::os::unix::fs::symlink("nothing.png", &dangling).unwrap();
        for out in [&file, &sub, &sock, &link, &dangling] {
            // Created before or after the temp file, it is refused.
            let tmp = TempFile::create(&dir.join("x.png")).unwrap().aimed_at(out);
            let e = tmp.persist_new().unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::AlreadyExists, "{}", out.display());
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
        assert!(sub.is_dir());
        assert!(dangling.symlink_metadata().unwrap().is_symlink());
        assert!(!dir.join("nothing.png").exists());
        assert_eq!(
            listing(&dir),
            [
                "dangling.png",
                "dir.png",
                "file.png",
                "link.png",
                "sock.png"
            ]
        );
    }

    #[test]
    fn persist_new_loses_a_race_with_eexist() {
        // The output is checked, the file written, and meanwhile another
        // writer creates the output: the publish fails and leaves theirs.
        let dir = tmpdir("race");
        let out = dir.join("out.png");
        assert!(replaceable(&out).unwrap().is_none());
        let tmp = written(&out, b"ours");
        std::fs::write(&out, b"theirs").unwrap();
        let e = tmp.persist_new().unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&out).unwrap(), b"theirs");
        assert_eq!(listing(&dir), ["out.png"]);
    }

    #[test]
    fn persist_new_copies_where_hard_links_are_refused() {
        let dir = tmpdir("no-links");
        let out = dir.join("out.png");
        let refuse = |_: &Path, _: &Path| -> io::Result<()> {
            // What link(2) says on FAT.
            Err(io::Error::from_raw_os_error(1))
        };
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let tmp = written(&out, &big);
        let made = mode(tmp.path());
        tmp.persist_new_with(no_flag, refuse, sync_folder).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), big);
        assert_eq!(mode(&out), made);
        assert_eq!(listing(&dir), ["out.png"]);

        // The exclusive create still refuses an output that turned up.
        let tmp = written(&out, b"ours");
        let e = tmp
            .persist_new_with(no_flag, refuse, sync_folder)
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&out).unwrap(), big);
        assert_eq!(listing(&dir), ["out.png"]);

        // And a refusal the create meets too is reported, leaving nothing.
        let nowhere = dir.join("no-such-dir").join("out.png");
        let tmp = written(&out, b"ours").aimed_at(&nowhere);
        let e = tmp
            .persist_new_with(no_flag, refuse, sync_folder)
            .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        assert_eq!(listing(&dir), ["out.png"]);
    }

    #[test]
    fn dropped_temp_files_are_removed() {
        let dir = tmpdir("drop");
        let tmp = written(&dir.join("out.png"), b"half");
        drop(tmp);
        let r = std::panic::catch_unwind(|| {
            let _tmp = written(&dir.join("out.png"), b"half");
            panic!("mid-write");
        });
        assert!(r.is_err());
        assert!(listing(&dir).is_empty());
    }

    /// Make `p`'s last write `secs` seconds ago.
    fn age(p: &Path, secs: u64) {
        let f = OpenOptions::new().write(true).open(p).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn a_sweep_takes_only_old_temp_files_that_nothing_holds() {
        use rustix::fs::{CWD, FileType, Mode, mknodat};
        let dir = tmpdir("sweep");
        // A writer's file, locked, however old.
        let live = written(&dir.join("live.mp4"), b"being written");
        age(live.path(), 600);
        // What a killed writer left: our name, and no lock.
        let left = dir.join(temp_name());
        std::fs::write(&left, b"left").unwrap();
        age(&left, 600);
        // Left a moment ago: its writer may be about to take the lock.
        let fresh = dir.join(temp_name());
        std::fs::write(&fresh, b"new").unwrap();
        // Not ours, though old.
        let other = dir.join(".other.tmp");
        std::fs::write(&other, b"theirs").unwrap();
        age(&other, 600);
        // A link and a pipe given our names: never opened through, nor
        // waited on.
        let target = dir.join("target.mp4");
        std::fs::write(&target, b"target").unwrap();
        age(&target, 600);
        let link = dir.join(temp_name());
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let pipe = dir.join(temp_name());
        mknodat(CWD, &pipe, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();

        let gone = sweep_temp_files(&dir, SWEEP_AGE).unwrap();
        assert_eq!(gone, std::slice::from_ref(&left));
        assert!(left.symlink_metadata().is_err());
        for p in [live.path(), &fresh, &other, &target, &link, &pipe] {
            assert!(p.symlink_metadata().is_ok(), "{} was swept", p.display());
        }
        // The writer still publishes its file.
        live.persist_new().unwrap();
        assert_eq!(
            std::fs::read(dir.join("live.mp4")).unwrap(),
            b"being written"
        );
        // A second sweep finds nothing more to take.
        assert_eq!(
            sweep_temp_files(&dir, SWEEP_AGE).unwrap(),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn free_space_is_the_filesystems() {
        let dir = tmpdir("free");
        assert!(free_space(&dir).unwrap() > 0);
        let e = free_space(&dir.join("no-such-dir")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn links_are_followed_to_the_file_they_name() {
        use std::os::unix::fs::symlink;
        let dir = tmpdir("links");
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("target.png"), b"").unwrap();
        symlink("sub/hop.png", dir.join("link.png")).unwrap();
        symlink("target.png", sub.join("hop.png")).unwrap();
        symlink("sub/new.png", dir.join("dangling.png")).unwrap();
        assert_eq!(
            follow_links(&dir.join("link.png")).unwrap(),
            dir.join("sub").join("target.png")
        );
        assert_eq!(
            follow_links(&dir.join("dangling.png")).unwrap(),
            dir.join("sub/new.png")
        );
        let plain = dir.join("plain.png");
        assert_eq!(follow_links(&plain).unwrap(), plain);
        symlink("loop-b", dir.join("loop-a")).unwrap();
        symlink("loop-a", dir.join("loop-b")).unwrap();
        let e = follow_links(&dir.join("loop-a")).unwrap_err();
        assert!(e.to_string().contains("symbolic links"), "{e}");
    }

    /// R8 and its review: `name_near` names a media path as near the
    /// project's real folder (`real/trip`) as its folders' real paths let
    /// it be. Through the linked ancestor `alias`, a clip in the folder is
    /// named in it and one in a sibling folder from their shared parent;
    /// a folder linked within the project's (`footage`) keeps its name,
    /// as does a clip's own link (`clip.mp4`); a folder that is missing
    /// has the folders that are there resolved and the rest kept.
    ///
    /// Controls: the R8 fix's first rule, the media's whole folder named
    /// physically, names the footage by the link's target; `canonicalize`
    /// follows the clip's own link.
    #[test]
    fn a_media_path_is_named_nearest_its_projects_folder() {
        use std::os::unix::fs::symlink;

        use spherecut_testkit::control::must_fail;
        let tmp = tmpdir("name-near");
        let dir = std::fs::canonicalize(&*tmp).unwrap();
        for d in ["real/trip", "real/clips", "nas/footage"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("real/trip/take.mp4"), b"").unwrap();
        symlink("real", dir.join("alias")).unwrap();
        symlink("take.mp4", dir.join("real/trip/clip.mp4")).unwrap();
        symlink(dir.join("nas/footage"), dir.join("real/trip/footage")).unwrap();
        let folder = dir.join("real/trip");
        let named = |p: &str| name_near(&dir.join(p), &folder);
        for (given, near) in [
            ("alias/trip/clip.mp4", "real/trip/clip.mp4"),
            ("alias/trip/new.mp4", "real/trip/new.mp4"),
            ("alias/clips/c.mp4", "real/clips/c.mp4"),
            ("real/trip/footage/f.mp4", "real/trip/footage/f.mp4"),
            ("alias/trip/footage/f.mp4", "real/trip/footage/f.mp4"),
            ("alias/gone/deeper/clip.mp4", "real/gone/deeper/clip.mp4"),
            ("nowhere/clip.mp4", "nowhere/clip.mp4"),
            ("nas/footage/f.mp4", "nas/footage/f.mp4"),
        ] {
            assert_eq!(named(given), dir.join(near), "{given}");
        }
        let whole = |p: &str| {
            let p = dir.join(p);
            std::fs::canonicalize(p.parent().unwrap())
                .unwrap()
                .join(p.file_name().unwrap())
        };
        must_fail(
            "the media's whole folder named physically",
            whole("real/trip/footage/f.mp4") == dir.join("real/trip/footage/f.mp4"),
        );
        must_fail(
            "the clip's own link followed",
            std::fs::canonicalize(dir.join("alias/trip/clip.mp4")).unwrap()
                == dir.join("real/trip/clip.mp4"),
        );
    }

    /// F033: each atomic publish syncs its folder once, as best it can: a
    /// folder that can't be synced (EINVAL) still publishes. Control: with the
    /// sync left out the count is 0.
    #[test]
    fn publish_syncs_its_folder() {
        use std::cell::RefCell;

        use spherecut_testkit::control::must_fail;
        let dir = tmpdir("sync");
        let seen = &RefCell::new(Vec::<PathBuf>::new());
        // A sync that notes the folder and answers with `errno`, if any.
        let sync = |errno: Option<i32>| {
            move |folder: &Path| -> io::Result<()> {
                seen.borrow_mut().push(folder.to_path_buf());
                errno.map_or(Ok(()), |e| Err(io::Error::from_raw_os_error(e)))
            }
        };
        let link = |from: &Path, to: &Path| std::fs::hard_link(from, to);
        let no_links = |_: &Path, _: &Path| Err(io::Error::from_raw_os_error(1));
        let out = |name: &str| dir.join(name);

        // Each way to publish: a rename over, a rename without replacing,
        // a link, a copy. One sync each, of the output's folder.
        written(&out("a.png"), b"a")
            .persist_replace_with(sync(None))
            .unwrap();
        written(&out("b.png"), b"b")
            .persist_new_with(rename_new, link, sync(None))
            .unwrap();
        written(&out("c.png"), b"c")
            .persist_new_with(no_flag, link, sync(None))
            .unwrap();
        written(&out("d.png"), b"d")
            .persist_new_with(no_flag, no_links, sync(None))
            .unwrap();
        assert_eq!(*seen.borrow(), vec![dir.to_path_buf(); 4]);

        // A folder that can't be synced here: published all the same.
        written(&out("a.png"), b"a2")
            .persist_replace_with(sync(Some(22)))
            .unwrap();
        written(&out("e.png"), b"e")
            .persist_new_with(rename_new, link, sync(Some(95)))
            .unwrap();
        assert_eq!(std::fs::read(out("a.png")).unwrap(), b"a2");
        assert_eq!(std::fs::read(out("e.png")).unwrap(), b"e");
        // A sync that failed (EIO) is the publish's error, with the file
        // in place and no temporary file left.
        let e = written(&out("a.png"), b"a3")
            .persist_replace_with(sync(Some(5)))
            .unwrap_err();
        assert_eq!(e.raw_os_error(), Some(5));
        assert_eq!(std::fs::read(out("a.png")).unwrap(), b"a3");
        assert_eq!(listing(&dir), ["a.png", "b.png", "c.png", "d.png", "e.png"]);
        assert_eq!(seen.borrow().len(), 7);
        // The real sync, on a real folder.
        written(&out("a.png"), b"a4").persist_replace().unwrap();
        sync_folder(&dir).unwrap();

        seen.borrow_mut().clear();
        LEAVE_SYNC_OUT.set(true);
        let left_out = written(&out("a.png"), b"a5").persist_replace_with(sync(None));
        LEAVE_SYNC_OUT.set(false);
        left_out.unwrap();
        must_fail(
            "a publish with its folder's sync left out",
            seen.borrow().len() == 1,
        );

        // Told apart for a caller that keeps what it wrote (R3): the
        // published file's metadata comes with the failed sync.
        match written(&out("a.png"), b"a6").publish_replace_with(sync(Some(5))) {
            Err(PublishError::NotFlushed { meta, source }) => {
                assert_eq!(source.raw_os_error(), Some(5));
                assert_eq!(meta.ino(), std::fs::metadata(out("a.png")).unwrap().ino());
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read(out("a.png")).unwrap(), b"a6");
        match written(&out("f.png"), b"f").publish_new_with(no_flag, no_links, sync(Some(5))) {
            Err(PublishError::NotFlushed { meta, .. }) => {
                assert_eq!(meta.ino(), std::fs::metadata(out("f.png")).unwrap().ino());
            }
            other => panic!("{other:?}"),
        }
    }

    /// `open_regular` (M3 plan 17's stitch profile load): a regular file
    /// of at most `max` bytes opens, through a link too, and reads back;
    /// one byte past `max` is refused `FileTooLarge`, a folder and a FIFO
    /// with no writer `InvalidInput`, the FIFO at once on a thread held
    /// to a deadline, and a missing name is `NotFound`; on the UI thread
    /// it panics before it opens anything. Controls: the refusal check
    /// run on a plain `File::open`, which opens the folder and the large
    /// file, fails; so does the panic check on a thread not marked.
    #[test]
    fn open_regular_opens_a_file_and_refuses_a_fifo_a_folder_and_a_large_file_without_waiting() {
        use std::io::Read;
        use std::sync::mpsc;

        use rustix::fs::{CWD, FileType, Mode, mknodat};
        use spherecut_testkit::control::must_fail;

        use crate::blocking::{OnBlock, mark_ui_thread_with};

        /// The check: `opened` is refused with `kind`.
        fn refused(opened: io::Result<File>, kind: io::ErrorKind) -> Result<(), String> {
            match opened {
                Err(e) if e.kind() == kind => Ok(()),
                Err(e) => Err(format!("refused otherwise: {e}")),
                Ok(_) => Err("opened".into()),
            }
        }

        const MAX: u64 = 64;
        let dir = tmpdir("open-regular");
        let exact = dir.join("exact");
        std::fs::write(&exact, [7u8; 64]).unwrap();
        let mut bytes = Vec::new();
        open_regular(&exact, MAX)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, [7u8; 64]);
        let link = dir.join("link");
        std::os::unix::fs::symlink(&exact, &link).unwrap();
        open_regular(&link, MAX).unwrap();

        let large = dir.join("large");
        std::fs::write(&large, [7u8; 65]).unwrap();
        refused(open_regular(&large, MAX), io::ErrorKind::FileTooLarge).unwrap();
        refused(open_regular(&dir, MAX), io::ErrorKind::InvalidInput).unwrap();
        refused(
            open_regular(&dir.join("missing"), MAX),
            io::ErrorKind::NotFound,
        )
        .unwrap();
        // The controls: Linux's plain open opens a folder, and a file of
        // any size.
        must_fail(
            "File::open of a folder",
            refused(File::open(&*dir), io::ErrorKind::InvalidInput),
        );
        must_fail(
            "File::open of a file past the bound",
            refused(File::open(&large), io::ErrorKind::FileTooLarge),
        );

        // A FIFO with no writer, refused at once.
        let fifo = dir.join("fifo");
        mknodat(CWD, &fifo, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
        let (tx, rx) = mpsc::channel();
        let at = fifo.clone();
        std::thread::spawn(move || {
            tx.send(refused(open_regular(&at, MAX), io::ErrorKind::InvalidInput))
                .ok();
        });
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(r) => r.unwrap(),
            Err(_) => {
                // Let the stuck open go before failing.
                OpenOptions::new().write(true).open(&fifo).ok();
                panic!("opening a FIFO waited for a writer for 1 s");
            }
        }

        // On a thread marked as the UI thread, a panic first.
        let on_thread = |marked: bool| {
            let path = exact.clone();
            std::thread::spawn(move || {
                if marked {
                    mark_ui_thread_with(OnBlock::Panic);
                }
                open_regular(&path, MAX).map(drop)
            })
            .join()
        };
        let e = on_thread(true).unwrap_err();
        let message = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(
            message.starts_with("opening a file would block the UI thread"),
            "{message}"
        );
        // The control: on a thread not marked, the same call returns.
        must_fail(
            "open_regular on a thread not marked",
            on_thread(false).is_err(),
        );
    }
}

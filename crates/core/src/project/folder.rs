//! A project's folder (a2-plan section 3, D57): the project file, the
//! undo history beside it and its lock, each opened through the folder's
//! descriptor.
//!
//! The GUI opens the folder by its path; `spherecut mcp` gets it from its
//! roots, beneath the write root (D45). From there the code is the same:
//! the three files are opened with `openat(O_NOFOLLOW)`, so they are what
//! is in that folder and never what a link there points to, and written
//! through `/proc/self/fd/N`, so a write lands in the folder that was
//! opened whatever has happened to its path since. The descriptor is for
//! I/O only: media paths are made relative to, and read against, the
//! folder's path (D47), which is the folder the kernel finds, for the
//! GUI, the CLI and agents alike. The GUI's folder, from
//! [`ProjectFolder::of_file`], is named by its real path (F031), and its
//! saves name each media path as near it as its folders' real paths let
//! it be before making it relative (R8), as `file::save` does. An
//! agent's, from [`ProjectFolder::from_fd`], is named by its roots: the
//! root as it was given joined with the folder's real path below the
//! root's (the M3.9 review's R1). Its media paths are made relative as
//! the agent's tools named them when they added them, as near the folder
//! as the real paths of their folders beneath the root let them be (the
//! review of R1's fix), since nothing outside the roots is resolved. A
//! folder opened by [`ProjectFolder::open`] is named as given, lexically.
//!
//! ```text
//! trip.spherecut            the project (D47)
//! .trip.spherecut.history   its undo history, written after each save
//! .trip.spherecut.lock      flock'd by whoever writes the project
//! .trip.spherecut.autosave  the window's copy of unsaved work (D129)
//! ```
//!
//! A history is kept only while it matches its project: the revision and
//! a hash of the file's bytes it was written with must be the project's.
//! Any other writer (a text editor, `git checkout`, an older build) makes
//! it stale, and a stale history is never applied (a2-plan 3.3).

use std::ffi::{OsStr, OsString};
use std::fs::{File, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::fs::{AtFlags, FileType, Mode, OFlags};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Project;
use super::autosave::{self, Autosave, Base};
use super::file::{self, FileError, MAX_FILE_BYTES, fnv1a64};
use super::history::History;
use crate::blocking::may_block;
use crate::fs::{PublishError, TempFile};

/// The `format` a history file names.
pub const HISTORY_FORMAT: &str = concat!(crate::brand::slug!(), ".history");
/// The history schema this build writes, and the newest it reads.
pub const HISTORY_SCHEMA: u64 = 1;
/// The most a history file may take; the oldest steps go first to fit.
pub const MAX_HISTORY_BYTES: usize = 16 << 20;
/// How often a lock held by another call is tried again.
pub const LOCK_POLL: Duration = Duration::from_millis(20);

/// What failed, with the file it was about.
#[derive(Debug, Error)]
pub enum FolderError {
    #[error("{}: {source}", .path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// A symbolic link where the project, its history or its lock goes:
    /// a rename would replace the link and leave its target as it was.
    #[error("{} is a symbolic link; give the path of the file it points to", .path.display())]
    Link { path: PathBuf },
    #[error("{} is not a regular file", .path.display())]
    NotAFile { path: PathBuf },
    /// The project file itself: not there, not a project, invalid.
    #[error(transparent)]
    File(#[from] FileError),
    /// A new project's file name is taken.
    #[error("{} is there already; nothing was replaced", .path.display())]
    Exists { path: PathBuf },
    /// Another writer holds the project's lock.
    #[error("{} is being written by {}", .path.display(), .holder.as_ref().map_or("another program".to_owned(), Holder::to_string))]
    Locked {
        path: PathBuf,
        holder: Option<Holder>,
    },
    /// The file isn't what was loaded: someone else wrote it since.
    #[error("{} changed on disk since it was loaded; nothing was saved", .path.display())]
    Changed { path: PathBuf },
}

/// Who holds a project's lock, as the holder wrote it in the lock file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holder {
    pub by: By,
    pub pid: u32,
}

/// Which of Spherecut's writers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The GUI, which holds the lock while the project is open.
    Gui,
    /// `spherecut mcp`, for one call.
    Mcp,
}

impl std::fmt::Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.by {
            By::Gui => write!(f, "Spherecut's window (pid {})", self.pid),
            By::Mcp => write!(f, "an agent's call (pid {})", self.pid),
        }
    }
}

/// What a project file was when it was loaded or saved: changed if any of
/// these differ (a2-plan 3.4). The hash catches a rewrite in place within
/// one tick of the clock that leaves the size alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: (i64, i64),
    /// FNV-1a 64 of the file's bytes.
    hash: u64,
}

impl Identity {
    fn of(meta: &std::fs::Metadata, bytes: &[u8]) -> Identity {
        Identity {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.size(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            hash: fnv1a64(bytes),
        }
    }

    /// The file's size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// FNV-1a 64 of the file's bytes: what an autosave records of the
    /// file it was made over (D129).
    pub fn hash(&self) -> u64 {
        self.hash
    }
}

/// The history found beside a project.
#[derive(Debug, Clone, PartialEq)]
pub enum Kept {
    /// No history file: a project from before A2, or one whose history
    /// was removed. An empty history, not a stale one.
    Missing,
    Kept(History),
    /// Written with the project at another revision, or with other bytes:
    /// something else wrote the project since. `revision` is the one the
    /// history was written with.
    Stale {
        revision: u64,
    },
    /// There, but not a history this build reads.
    Unreadable(String),
}

impl Kept {
    /// The history to go on with: the kept one, or a fresh one.
    pub fn into_history(self) -> History {
        match self {
            Kept::Kept(h) => h,
            _ => History::new(),
        }
    }
}

/// A project read from its folder.
#[derive(Debug)]
pub struct Loaded {
    pub project: Project,
    pub identity: Identity,
    pub history: Kept,
}

/// A save's outcome beyond the project file itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub identity: Identity,
    /// Oldest steps dropped to keep the history under
    /// [`MAX_HISTORY_BYTES`].
    pub dropped: usize,
    /// Why the history couldn't be put in place, if it couldn't (its
    /// temporary file is written before the project is, so this is only
    /// the last rename failing): the project is saved, and its history
    /// reads as stale next time.
    pub history_error: Option<String>,
    /// Why the folder couldn't be flushed to disk once the project (or
    /// its history) was in place, if it couldn't (`EIO`, `ENOSPC`): the
    /// save stands, and `identity` is the new file's, but a crash before
    /// the disk catches up may lose it (the M3.9 review's R3).
    pub flush_error: Option<String>,
}

#[derive(Serialize)]
struct HistoryOut<'a> {
    format: &'static str,
    schema: u64,
    project_revision: u64,
    project_hash: String,
    history: &'a History,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryIn {
    format: String,
    schema: u64,
    project_revision: u64,
    project_hash: String,
    history: History,
}

/// The folder a project is in.
#[derive(Debug)]
pub struct ProjectFolder {
    /// `O_PATH | O_DIRECTORY`.
    fd: OwnedFd,
    /// Its path as named, absolute and lexical (D47): what media paths
    /// are made relative to and read against.
    path: PathBuf,
    /// `/proc/self/fd/N`, what writes go through.
    proc: PathBuf,
    /// Whether `path` is the folder's real path ([`ProjectFolder::of_file`]),
    /// so that a save names each media path as near it as it can (R8).
    real: bool,
}

/// A project's lock, held until dropped.
#[derive(Debug)]
pub struct ProjectLock {
    _file: File,
}

impl ProjectFolder {
    /// The folder at `path`, opened by its path (the GUI's way).
    pub fn open(path: &Path) -> Result<ProjectFolder, FolderError> {
        may_block("opening a project's folder");
        let named = std::path::absolute(path).map_err(|source| FolderError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let fd = rustix::fs::open(
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| FolderError::Io {
            path: path.to_path_buf(),
            source: e.into(),
        })?;
        Ok(ProjectFolder::from_fd(fd, &named))
    }

    /// A folder opened already (`O_PATH | O_DIRECTORY`), as an agent's
    /// roots open one beneath the write root, named `path` (absolute).
    pub fn from_fd(fd: OwnedFd, path: &Path) -> ProjectFolder {
        let proc = PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()));
        ProjectFolder {
            fd,
            path: file::lexical(path),
            proc,
            real: false,
        }
    }

    /// The folder the project at `path` is in, and the project's name: a
    /// link at `path` is followed, so the project is written where it
    /// points and its paths are from that folder (D47), and its lock is
    /// the one an agent takes there. The folder is the one the kernel
    /// finds the file in, its path resolved physically
    /// ([`crate::fs::real_file`], F031), so a `..` across a linked folder
    /// names the folder the file is really in, and its saves name each
    /// media path as near it as its folders' real paths let it be before
    /// making it relative (R8), as `file::save` does.
    pub fn of_file(path: &Path) -> Result<(ProjectFolder, OsString), FolderError> {
        let io = |source| FolderError::Io {
            path: path.to_path_buf(),
            source,
        };
        let path = crate::fs::real_file(path).map_err(io)?;
        let name = path
            .file_name()
            .ok_or_else(|| io(io::Error::new(io::ErrorKind::InvalidInput, "no file name")))?
            .to_os_string();
        let parent = path.parent().unwrap_or(Path::new("/"));
        let folder = ProjectFolder {
            real: true,
            ..ProjectFolder::open(parent)?
        };
        Ok((folder, name))
    }

    /// `project`'s text for a file in this folder: its media paths named
    /// near it first when the folder's path is real (R8).
    fn text(&self, project: &Project) -> Result<String, FileError> {
        if self.real {
            file::to_json_from_real_folder(project, &self.path)
        } else {
            file::to_json(project, &self.path)
        }
    }

    /// The folder's path as named.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `name` in the folder, as a path to show.
    pub fn path_of(&self, name: &OsStr) -> PathBuf {
        self.path.join(name)
    }

    /// Load the project `name` and the history beside it.
    pub fn load(&self, name: &OsStr) -> Result<Loaded, FolderError> {
        may_block("loading a project");
        self.check_name(name)?;
        let path = self.path_of(name);
        let Some((meta, bytes)) = self.read(name, MAX_FILE_BYTES)? else {
            return Err(FileError::Io {
                path,
                source: io::ErrorKind::NotFound.into(),
            }
            .into());
        };
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(FileError::TooLarge { path }.into());
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| FileError::NotProject("it isn't UTF-8 text".into()))?;
        let (project, schema) = file::from_json_of_schema(text, &self.path)?;
        let identity = Identity::of(&meta, &bytes);
        let history = self.read_history(name, &project, &identity, schema);
        Ok(Loaded {
            project,
            identity,
            history,
        })
    }

    /// Take the lock for writing `name`, waiting up to `wait` for another
    /// call that holds it. The GUI's hold is never waited for: it lasts
    /// until Pat closes the project. But the GUI waits for its own, as for
    /// a call's: its autosave worker finishing an op for a project the
    /// window has let go of.
    pub fn lock(&self, name: &OsStr, by: By, wait: Duration) -> Result<ProjectLock, FolderError> {
        may_block("taking a project's lock");
        self.check_name(name)?;
        let lock_name = side(name, "lock");
        let path = self.path_of(&lock_name);
        let io = |source| FolderError::Io {
            path: path.clone(),
            source,
        };
        let until = Instant::now() + wait;
        let mut seen_gui = false;
        let mut file = loop {
            let fd = self
                .openat(
                    &lock_name,
                    OFlags::RDWR
                        | OFlags::CREATE
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC
                        | OFlags::NONBLOCK,
                    Mode::RUSR | Mode::WUSR,
                )
                .map_err(|e| self.refusal(&lock_name, e))?;
            let mut file = File::from(fd);
            let meta = file.metadata().map_err(io)?;
            if !meta.is_file() {
                return Err(FolderError::NotAFile { path });
            }
            match file.try_lock() {
                Ok(()) => {
                    // A lock file removed (by `git clean`, say) or replaced
                    // while its holder held it: the name now names another
                    // file, which a writer after us would lock instead.
                    let now = rustix::fs::statat(&self.fd, &lock_name, AtFlags::SYMLINK_NOFOLLOW);
                    match now {
                        Ok(st) if (st.st_dev, st.st_ino) == (meta.dev(), meta.ino()) => {
                            break file;
                        }
                        _ if Instant::now() < until => continue,
                        _ => {
                            return Err(FolderError::Locked { path, holder: None });
                        }
                    }
                }
                Err(TryLockError::WouldBlock) => {
                    let holder = read_holder(&mut file);
                    // To the window, its own hold is a moment's: its
                    // autosave finishing a write or removal for a project
                    // it has let go of (the M5.8 review's third finding).
                    // It is waited for as a call's is.
                    let own = by == By::Gui;
                    let gui = holder
                        .as_ref()
                        .is_some_and(|h| h.by == By::Gui && !(own && h.pid == std::process::id()));
                    // A reader's look at the lock ([`ProjectFolder::holder`])
                    // holds it for a moment under a line a closed window
                    // left: the GUI's hold is refused once seen twice.
                    if (gui && seen_gui) || Instant::now() >= until {
                        return Err(FolderError::Locked { path, holder });
                    }
                    seen_gui |= gui;
                    std::thread::sleep(LOCK_POLL);
                }
                Err(TryLockError::Error(e)) => return Err(io(e)),
            }
        };
        let line = serde_json::to_string(&Holder {
            by,
            pid: std::process::id(),
        })
        .map_err(|e| io(io::Error::other(e)))?;
        file.set_len(0).map_err(io)?;
        file.seek(SeekFrom::Start(0)).map_err(io)?;
        file.write_all(format!("{line}\n").as_bytes()).map_err(io)?;
        Ok(ProjectLock { _file: file })
    }

    /// Who holds the lock for writing `name` now, without taking it:
    /// `None` when no one does, `Some(None)` when someone does without
    /// saying who. It takes a shared lock for a moment to find out, which
    /// a writer trying then sees as held and tries again.
    pub fn holder(&self, name: &OsStr) -> Result<Option<Option<Holder>>, FolderError> {
        may_block("reading a project's lock");
        self.check_name(name)?;
        let lock_name = side(name, "lock");
        let fd = match self.openat(
            &lock_name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(self.refusal(&lock_name, e)),
        };
        let mut file = File::from(fd);
        match file.try_lock_shared() {
            Ok(()) => Ok(None),
            Err(TryLockError::WouldBlock) => Ok(Some(read_holder(&mut file))),
            Err(TryLockError::Error(source)) => Err(FolderError::Io {
                path: self.path_of(&lock_name),
                source,
            }),
        }
    }

    /// Save `project` as `name` and `history` beside it. With `expect`,
    /// refused if the file there isn't what was loaded or last saved
    /// ([`FolderError::Changed`]); without, a file there is replaced. The
    /// project goes first, so a history never claims a project it wasn't
    /// written with; both are written to temporary files before either is
    /// renamed into place, so a history that can't be written (a full
    /// disk) leaves the project as it was. Once the project is in place
    /// the save stands: a folder that can't be flushed after is
    /// [`Saved::flush_error`], not an error.
    pub fn save(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
        expect: Option<&Identity>,
    ) -> Result<Saved, FolderError> {
        self.save_with(name, project, history, expect, crate::fs::sync_folder)
    }

    /// [`ProjectFolder::save`], flushing the folder with `sync`, which
    /// tests make fail.
    fn save_with(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
        expect: Option<&Identity>,
        sync: impl Fn(&Path) -> io::Result<()>,
    ) -> Result<Saved, FolderError> {
        may_block("saving a project");
        self.check_name(name)?;
        let text = self.text(project)?;
        let check = || -> Result<(), FolderError> {
            let now = self.identity(name)?;
            match expect {
                Some(e) if now.as_ref() != Some(e) => Err(FolderError::Changed {
                    path: self.path_of(name),
                }),
                _ => Ok(()),
            }
        };
        check()?;
        let (tmp, identity) = self.write_temp(name, text.as_bytes(), None)?;
        let (side, dropped) = self.history_temp(name, project, history, &identity, &tmp)?;
        check()?;
        // A rename keeps the file, so the identity is the temporary
        // file's, taken above.
        let not_flushed = match tmp.publish_replace_with(&sync) {
            Ok(_) => None,
            Err(PublishError::NotFlushed { source, .. }) => Some(source),
            Err(PublishError::Failed(source)) => {
                return Err(FolderError::Io {
                    path: self.path_of(name),
                    source,
                });
            }
        };
        Ok(publish_history(
            side,
            identity,
            dropped,
            &self.path_of(name),
            not_flushed,
            &sync,
        ))
    }

    /// Save a new project as `name`, refused if anything is there
    /// ([`FolderError::Exists`]), and `history` beside it; nothing is
    /// there if the history can't be written. As with
    /// [`ProjectFolder::save`], a folder that can't be flushed once the
    /// project is in place is [`Saved::flush_error`].
    pub fn create(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
    ) -> Result<Saved, FolderError> {
        self.create_with(
            name,
            project,
            history,
            TempFile::publish_new,
            crate::fs::sync_folder,
        )
    }

    /// [`ProjectFolder::create`], publishing with `publish`, which tests
    /// make take `persist_new`'s other ways, and flushing the folder after
    /// the history with `sync`, which tests make fail.
    fn create_with(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
        publish: impl FnOnce(TempFile) -> Result<std::fs::Metadata, PublishError>,
        sync: impl Fn(&Path) -> io::Result<()>,
    ) -> Result<Saved, FolderError> {
        may_block("saving a project");
        self.check_name(name)?;
        let path = self.path_of(name);
        let text = self.text(project)?;
        if self.identity(name)?.is_some() {
            return Err(FolderError::Exists { path });
        }
        let (tmp, identity) = self.write_temp(name, text.as_bytes(), None)?;
        let (side, dropped) = self.history_temp(name, project, history, &identity, &tmp)?;
        let (published, not_flushed) = match publish(tmp) {
            Ok(meta) => (meta, None),
            Err(PublishError::NotFlushed { meta, source }) => (*meta, Some(source)),
            Err(PublishError::Failed(source)) if source.kind() == io::ErrorKind::AlreadyExists => {
                return Err(FolderError::Exists { path });
            }
            Err(PublishError::Failed(source)) => return Err(FolderError::Io { path, source }),
        };
        // The published file's, which the copy fallback makes another file
        // than the temporary one (F032), with the same bytes.
        let identity = Identity::of(&published, text.as_bytes());
        Ok(publish_history(
            side,
            identity,
            dropped,
            &path,
            not_flushed,
            &sync,
        ))
    }

    /// What is at `name` now: `None` if nothing is.
    pub fn identity(&self, name: &OsStr) -> Result<Option<Identity>, FolderError> {
        Ok(self
            .read(name, MAX_FILE_BYTES)?
            .map(|(meta, bytes)| Identity::of(&meta, &bytes)))
    }

    /// The file `name`, read whole up to `limit` bytes and one more (so a
    /// larger one shows), with its metadata; `None` if nothing is there.
    fn read(
        &self,
        name: &OsStr,
        limit: u64,
    ) -> Result<Option<(std::fs::Metadata, Vec<u8>)>, FolderError> {
        let path = self.path_of(name);
        let fd = match self.openat(
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(self.refusal(name, e)),
        };
        let file = File::from(fd);
        let io = |source| FolderError::Io {
            path: path.clone(),
            source,
        };
        let meta = file.metadata().map_err(io)?;
        if !meta.is_file() {
            return Err(FolderError::NotAFile { path });
        }
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes).map_err(io)?;
        Ok(Some((meta, bytes)))
    }

    /// A project's name is one name in the folder, short enough for its
    /// history's name beside it (`.` + name + `.history`) to fit in 255
    /// bytes. Its autosave's name is a byte longer: [`autosave_fits`] says
    /// whether it has one.
    fn check_name(&self, name: &OsStr) -> Result<(), FolderError> {
        const ROOM: usize = 255 - ".".len() - ".history".len();
        if name.len() > ROOM {
            return Err(FolderError::Io {
                path: self.path_of(name),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "a project's name may take at most {ROOM} bytes, so that its history fits beside it"
                    ),
                ),
            });
        }
        Ok(())
    }

    /// [`ProjectFolder::check_name`], and room for the autosave's name
    /// beside it too.
    fn check_autosave_name(&self, name: &OsStr) -> Result<(), FolderError> {
        self.check_name(name)?;
        if !autosave_fits(name) {
            return Err(FolderError::Io {
                path: self.path_of(name),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "the project's name is too long for an autosave beside it (at most {AUTOSAVE_ROOM} bytes)"
                    ),
                ),
            });
        }
        Ok(())
    }

    fn openat(&self, name: &OsStr, flags: OFlags, mode: Mode) -> Result<OwnedFd, Errno> {
        if name.is_empty() || name.as_bytes().contains(&b'/') || name == ".." || name == "." {
            return Err(Errno::INVAL);
        }
        rustix::fs::openat(&self.fd, name, flags, mode)
    }

    fn refusal(&self, name: &OsStr, e: Errno) -> FolderError {
        let path = self.path_of(name);
        match e {
            Errno::LOOP => FolderError::Link { path },
            Errno::INVAL => FolderError::Io {
                path,
                source: io::Error::new(io::ErrorKind::InvalidInput, "not a file name in a folder"),
            },
            e => FolderError::Io {
                path,
                source: e.into(),
            },
        }
    }

    /// `bytes` written to a temporary file beside `name` and flushed to
    /// disk, so that publishing it is a rename, with the identity it will
    /// have once published.
    /// With `mode`, the file has those permission bits before anything is
    /// written to it.
    fn write_temp(
        &self,
        name: &OsStr,
        bytes: &[u8],
        mode: Option<u32>,
    ) -> Result<(TempFile, Identity), FolderError> {
        let dest = self.proc.join(name);
        let io = |source| FolderError::Io {
            path: self.path_of(name),
            source,
        };
        let mut tmp = TempFile::create(&dest).map_err(io)?;
        if let Some(mode) = mode {
            tmp.file()
                .set_permissions(std::fs::Permissions::from_mode(mode))
                .map_err(io)?;
        }
        tmp.file_mut().write_all(bytes).map_err(io)?;
        tmp.file().sync_all().map_err(io)?;
        let meta = tmp.file().metadata().map_err(io)?;
        Ok((tmp, Identity::of(&meta, bytes)))
    }

    /// The history file for `project` saved as `identity`, written beside
    /// `name` but not yet published, with the oldest steps dropped to fit
    /// (the newest steps are kept, or none), with how many were. It has
    /// the permission bits of `project_tmp`, the project's own temporary
    /// file: a private project's history holds its edits too.
    fn history_temp(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
        identity: &Identity,
        project_tmp: &TempFile,
    ) -> Result<(TempFile, usize), FolderError> {
        let side = side(name, "history");
        // A link where the history goes is refused, as one at the
        // project's name or the lock's is: the rename would replace the
        // link and leave its target as it was (F036). Anything else there
        // that isn't a file the temporary file's own checks refuse.
        if let Ok(st) = rustix::fs::statat(&self.fd, &side, AtFlags::SYMLINK_NOFOLLOW)
            && FileType::from_raw_mode(st.st_mode) == FileType::Symlink
        {
            return Err(FolderError::Link {
                path: self.path_of(&side),
            });
        }
        let mut history = history.clone();
        // Its patch paths relative to the folder, as the project's are.
        file::history_paths_out(&mut history, &self.path, self.real);
        // Room for the envelope around the history.
        let dropped = history.keep_bytes(MAX_HISTORY_BYTES - 256);
        let out = HistoryOut {
            format: HISTORY_FORMAT,
            schema: HISTORY_SCHEMA,
            project_revision: project.revision(),
            project_hash: format!("{:016x}", identity.hash),
            history: &history,
        };
        let io = |source| FolderError::Io {
            path: self.path_of(&side),
            source,
        };
        let text = serde_json::to_string(&out)
            .map_err(|e| io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        let mode = project_tmp
            .file()
            .metadata()
            .map_err(io)?
            .permissions()
            .mode()
            & 0o777;
        let (tmp, _) = self.write_temp(&side, text.as_bytes(), Some(mode))?;
        Ok((tmp, dropped))
    }

    fn read_history(
        &self,
        name: &OsStr,
        project: &Project,
        identity: &Identity,
        schema: u64,
    ) -> Kept {
        let side = side(name, "history");
        let (_, bytes) = match self.read(&side, MAX_HISTORY_BYTES as u64) {
            Ok(Some(found)) => found,
            Ok(None) => return Kept::Missing,
            Err(e) => return Kept::Unreadable(e.to_string()),
        };
        if bytes.len() > MAX_HISTORY_BYTES {
            return Kept::Unreadable(format!("larger than {MAX_HISTORY_BYTES} bytes"));
        }
        let h: HistoryIn = match serde_json::from_slice(&bytes) {
            Ok(h) => h,
            Err(e) => return Kept::Unreadable(e.to_string()),
        };
        if h.format != HISTORY_FORMAT {
            return Kept::Unreadable(format!("its format is {:?}", h.format));
        }
        if h.schema > HISTORY_SCHEMA {
            return Kept::Unreadable(format!(
                "written by a newer Spherecut (schema {})",
                h.schema
            ));
        }
        if h.project_revision != project.revision()
            || h.project_hash != format!("{:016x}", identity.hash)
        {
            return Kept::Stale {
                revision: h.project_revision,
            };
        }
        let mut history = h.history;
        file::history_paths_in(&mut history, &self.path);
        if schema < 6 {
            file::history_before_6(&mut history, project);
        }
        Kept::Kept(history)
    }
}

impl ProjectFolder {
    /// Write `project` and `history` as the autosave beside `name`
    /// (`.<name>.autosave`, D129), made over `base` (none for an untitled
    /// project) at `saved_ms`: to a temporary file, flushed, and renamed
    /// over the one there, as a save writes the project file, which this
    /// never touches. `_lock` is the project's lock, which the caller
    /// holds: the window's, taken when it opened or saved the project, or
    /// for an untitled project the one it took for the autosave's name.
    /// The file has the project file's permission bits where that is
    /// there, since it holds the project too, and is private where it
    /// isn't. The history keeps its newest steps within
    /// [`MAX_HISTORY_BYTES`], as the history file does. A folder that
    /// can't be flushed after the rename is no error: the copy is in
    /// place, and the next is a minute off.
    pub fn write_autosave(
        &self,
        name: &OsStr,
        project: &Project,
        history: &History,
        base: Option<&Base>,
        saved_ms: u64,
        _lock: &ProjectLock,
    ) -> Result<(), FolderError> {
        may_block("writing a project's autosave");
        self.check_autosave_name(name)?;
        let side = side(name, autosave::SIDE);
        self.refuse_link(&side)?;
        let text = self.text(project)?;
        let mut history = history.clone();
        file::history_paths_out(&mut history, &self.path, self.real);
        history.keep_bytes(MAX_HISTORY_BYTES - 256);
        let path = self.path_of(&side);
        let io = |source| FolderError::Io {
            path: path.clone(),
            source,
        };
        let bytes = autosave::to_bytes(&text, &history, base, saved_ms)
            .map_err(|e| io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        let mode = match rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) if FileType::from_raw_mode(st.st_mode) == FileType::RegularFile => {
                st.st_mode & 0o777
            }
            _ => 0o600,
        };
        let (tmp, _) = self.write_temp(&side, &bytes, Some(mode))?;
        match tmp.publish_replace_with(crate::fs::sync_folder) {
            Ok(_) => Ok(()),
            Err(PublishError::NotFlushed { source, .. }) => {
                tracing::warn!(
                    "{}'s autosave is written, but its folder couldn't be flushed to disk: {source}",
                    self.path_of(name).display()
                );
                Ok(())
            }
            Err(PublishError::Failed(source)) => Err(io(source)),
        }
    }

    /// The autosave beside `name`, read and loaded, its paths taken
    /// against this folder as the project file's are: `Ok(None)` when none
    /// is there, and in words why one that is there can't be read (not an
    /// autosave, written by a newer build, a project that doesn't load).
    pub fn read_autosave(&self, name: &OsStr) -> Result<Option<Autosave>, String> {
        may_block("reading a project's autosave");
        self.check_autosave_name(name).map_err(|e| e.to_string())?;
        self.read_copy(&side(name, autosave::SIDE))
    }

    /// The copy kept aside as `kept` ([`ProjectFolder::keep_autosave`]),
    /// read and loaded as [`ProjectFolder::read_autosave`] reads one.
    pub fn read_kept(&self, kept: &OsStr) -> Result<Autosave, String> {
        may_block("reading an autosave kept aside");
        self.read_copy(kept)?
            .ok_or_else(|| format!("{} isn't there any more", self.path_of(kept).display()))
    }

    fn read_copy(&self, file: &OsStr) -> Result<Option<Autosave>, String> {
        let (_, bytes) = match self.read(file, autosave::MAX_BYTES) {
            Ok(Some(found)) => found,
            Ok(None) => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        if bytes.len() as u64 > autosave::MAX_BYTES {
            return Err(format!("larger than {} bytes", autosave::MAX_BYTES));
        }
        let (saved_ms, base, project, mut history) = autosave::from_bytes(&bytes, &self.path)?;
        file::history_paths_in(&mut history, &self.path);
        Ok(Some(Autosave {
            saved_ms,
            base,
            project,
            history,
        }))
    }

    /// Keep the autosave beside `name` aside, under `_lock`, the project's
    /// lock the caller holds: renamed to [`kept_name`] with `stamp`, never
    /// over a file there, so that the project's next autosave doesn't
    /// take its place (D129: a copy not the project's holds work no file
    /// holds). Its name in the folder.
    pub fn keep_autosave(
        &self,
        name: &OsStr,
        stamp: &str,
        _lock: &ProjectLock,
    ) -> Result<OsString, FolderError> {
        may_block("keeping an autosave aside");
        self.check_autosave_name(name)?;
        let from = side(name, autosave::SIDE);
        let to = kept_name(name, stamp);
        if to.len() > 255 {
            return Err(FolderError::Io {
                path: self.path_of(&to),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the project's name is too long for a copy kept aside beside it",
                ),
            });
        }
        let renamed = rustix::fs::renameat_with(
            &self.fd,
            &from,
            &self.fd,
            &to,
            rustix::fs::RenameFlags::NOREPLACE,
        );
        let renamed = match renamed {
            // A filesystem without RENAME_NOREPLACE: nothing at the name,
            // looked at first.
            Err(Errno::INVAL) => {
                match rustix::fs::statat(&self.fd, &to, AtFlags::SYMLINK_NOFOLLOW) {
                    Err(Errno::NOENT) => rustix::fs::renameat(&self.fd, &from, &self.fd, &to),
                    Ok(_) => Err(Errno::EXIST),
                    Err(e) => Err(e),
                }
            }
            r => r,
        };
        renamed.map_err(|e| self.refusal(&to, e))?;
        if let Err(e) = crate::fs::sync_folder(&self.proc) {
            tracing::warn!(
                "{}'s autosave is kept aside, but its folder couldn't be flushed: {e}",
                self.path_of(name).display()
            );
        }
        Ok(to)
    }

    /// Remove the copy kept aside as `kept` beside `name`: whether it was
    /// there. No lock is needed: nothing writes a copy kept aside, and the
    /// window that keeps one aside removes it only once it has opened it
    /// and the user let it go.
    pub fn remove_kept(&self, name: &OsStr, kept: &OsStr) -> Result<bool, FolderError> {
        may_block("removing an autosave kept aside");
        self.check_name(name)?;
        let mut prefix = side(name, autosave::SIDE);
        prefix.push("-");
        if !kept.as_bytes().starts_with(prefix.as_bytes()) {
            return Err(FolderError::Io {
                path: self.path_of(kept),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "not a copy kept aside beside this project",
                ),
            });
        }
        match rustix::fs::unlinkat(&self.fd, kept, AtFlags::empty()) {
            Ok(()) => Ok(true),
            Err(Errno::NOENT) => Ok(false),
            Err(e) => Err(self.refusal(kept, e)),
        }
    }

    /// Remove the autosave beside `name`, under `_lock`, the project's
    /// lock the caller holds: whether one was there.
    pub fn remove_autosave(&self, name: &OsStr, _lock: &ProjectLock) -> Result<bool, FolderError> {
        may_block("removing a project's autosave");
        self.check_autosave_name(name)?;
        let side = side(name, autosave::SIDE);
        match rustix::fs::unlinkat(&self.fd, &side, AtFlags::empty()) {
            Ok(()) => {
                if let Err(e) = crate::fs::sync_folder(&self.proc) {
                    tracing::warn!(
                        "{}'s autosave is removed, but its folder couldn't be flushed: {e}",
                        self.path_of(name).display()
                    );
                }
                Ok(true)
            }
            Err(Errno::NOENT) => Ok(false),
            Err(e) => Err(self.refusal(&side, e)),
        }
    }

    /// The projects of this folder that have an autosave beside them, by
    /// name (`.<name>.autosave` gives `name`), sorted: the config folder's
    /// `autosave/`, listed for the untitled projects a crash left.
    pub fn autosaved(&self) -> Result<Vec<OsString>, FolderError> {
        may_block("listing a folder's autosaves");
        let io = |source| FolderError::Io {
            path: self.path.clone(),
            source,
        };
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&self.proc).map_err(io)? {
            let n = entry.map_err(io)?.file_name();
            let inner = n
                .as_bytes()
                .strip_prefix(b".")
                .and_then(|r| r.strip_suffix(b".autosave"));
            if let Some(inner) = inner.filter(|i| !i.is_empty()) {
                names.push(OsStr::from_bytes(inner).to_os_string());
            }
        }
        names.sort();
        Ok(names)
    }

    /// Remove the lock file beside `name` while `lock` holds it, then let
    /// it go: only for an untitled project's name in the config folder's
    /// `autosave/`, which no other project takes, once its autosave is
    /// gone, so that the folder doesn't fill with locks. A project file's
    /// lock is never removed (D57), since another writer may be waiting
    /// on it.
    pub fn remove_lock(&self, name: &OsStr, lock: ProjectLock) -> Result<(), FolderError> {
        may_block("removing an untitled project's lock");
        self.check_name(name)?;
        let lock_name = side(name, "lock");
        let removed = rustix::fs::unlinkat(&self.fd, &lock_name, AtFlags::empty());
        drop(lock);
        match removed {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(e) => Err(self.refusal(&lock_name, e)),
        }
    }

    /// A link at `side`, a file beside a project, refused: a rename would
    /// replace the link and leave its target as it was (F036).
    fn refuse_link(&self, side: &OsStr) -> Result<(), FolderError> {
        match rustix::fs::statat(&self.fd, side, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) if FileType::from_raw_mode(st.st_mode) == FileType::Symlink => {
                Err(FolderError::Link {
                    path: self.path_of(side),
                })
            }
            _ => Ok(()),
        }
    }
}

/// Publish the history written beside a project just published as
/// `identity`: after the project, so a history never claims a project it
/// wasn't written with, and only a crash between the two renames leaves
/// it stale. `not_flushed` is why the folder couldn't be flushed after
/// the project, if it couldn't; a history put in place whose flush fails
/// is saved too, and says so the same way.
fn publish_history(
    tmp: TempFile,
    identity: Identity,
    dropped: usize,
    project: &Path,
    not_flushed: Option<io::Error>,
    sync: impl Fn(&Path) -> io::Result<()>,
) -> Saved {
    let mut flush_error = not_flushed.map(|e| e.to_string());
    let history_error = match tmp.publish_replace_with(sync) {
        Ok(_) => None,
        Err(PublishError::NotFlushed { source, .. }) => {
            flush_error.get_or_insert_with(|| source.to_string());
            None
        }
        Err(PublishError::Failed(e)) => {
            tracing::warn!("{}'s history wasn't saved: {e}", project.display());
            Some(e.to_string())
        }
    };
    if let Some(e) = &flush_error {
        tracing::warn!(
            "{} is saved, but its folder couldn't be flushed to disk: {e}",
            project.display()
        );
    }
    Saved {
        identity,
        dropped,
        history_error,
        flush_error,
    }
}

/// `.<name>.<what>`: the history or lock file beside a project.
pub fn side(name: &OsStr, what: &str) -> OsString {
    let mut s = OsString::from(".");
    s.push(name);
    s.push(".");
    s.push(what);
    s
}

/// The longest project name with room for its autosave's name beside it
/// (`.` + name + `.autosave`, 255 bytes at most): a byte shorter than the
/// longest project name, whose history's name is a byte shorter.
pub const AUTOSAVE_ROOM: usize = 255 - ".".len() - ".autosave".len();

/// Whether a project named `name` has room for an autosave beside it.
/// Pure.
pub fn autosave_fits(name: &OsStr) -> bool {
    name.len() <= AUTOSAVE_ROOM
}

/// The name a copy not the project's is kept aside under beside it:
/// `.<name>.autosave-<stamp>`, which no listing of autosaves takes for
/// one. Pure.
pub fn kept_name(name: &OsStr, stamp: &str) -> OsString {
    let mut s = side(name, autosave::SIDE);
    s.push("-");
    s.push(stamp);
    s
}

fn read_holder(file: &mut File) -> Option<Holder> {
    let mut text = String::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(256).read_to_string(&mut text).ok()?;
    serde_json::from_str(text.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::testutil::{media, view};
    use crate::project::{Edit, Origin};

    fn temp_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "spherecut-folder-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn project() -> Project {
        Project::untitled(media("/clips/VID_1.mp4", 10), view()).unwrap()
    }

    fn rename(p: &mut Project, h: &mut History, name: &str) {
        let id = p.the_sequence().id.0;
        h.record(
            p,
            "Rename",
            Origin::Agent {
                name: "test".into(),
            },
            &[Edit::Rename {
                id,
                name: name.into(),
            }],
        )
        .unwrap();
    }

    #[test]
    fn saves_and_loads_with_its_history() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        let saved = folder.create(name, &p, &h).unwrap();
        assert_eq!(saved.history_error, None);
        let loaded = folder.load(name).unwrap();
        assert_eq!(loaded.project, p);
        assert_eq!(loaded.identity, saved.identity);
        assert_eq!(loaded.history, Kept::Kept(History::new()));
        rename(&mut p, &mut h, "b");
        let saved = folder.save(name, &p, &h, Some(&loaded.identity)).unwrap();
        let loaded = folder.load(name).unwrap();
        assert_eq!(loaded.identity, saved.identity);
        assert_eq!(loaded.history, Kept::Kept(h.clone()));
        // A second create of the same name is refused.
        let e = folder.create(name, &p, &h).unwrap_err();
        assert!(matches!(e, FolderError::Exists { .. }), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The history beside a private project is as private: it holds the
    /// project's edits too.
    #[test]
    fn a_private_projects_history_is_private() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        let saved = folder.create(name, &p, &h).unwrap();
        let path = dir.join("a.spherecut");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        // A new history file, not one whose bits would be kept.
        std::fs::remove_file(dir.join(".a.spherecut.history")).unwrap();
        rename(&mut p, &mut h, "b");
        folder.save(name, &p, &h, Some(&saved.identity)).unwrap();
        let mode = |f: &str| std::fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("a.spherecut"), 0o600);
        assert_eq!(mode(".a.spherecut.history"), 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A history that can't be written (here a folder where it goes; on a
    /// full disk, the same) stops the save before the project is touched,
    /// so the steps beside it still match it.
    #[test]
    fn a_history_that_cant_be_written_leaves_the_project_as_it_was() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let side = dir.join(".a.spherecut.history");
        let (mut p, mut h) = (project(), History::new());
        std::fs::create_dir(&side).unwrap();
        let e = folder.create(name, &p, &h).unwrap_err();
        assert!(matches!(e, FolderError::Io { .. }), "{e}");
        assert!(!dir.join("a.spherecut").exists());
        std::fs::remove_dir(&side).unwrap();

        rename(&mut p, &mut h, "b");
        let saved = folder.create(name, &p, &h).unwrap();
        let before = std::fs::read(dir.join("a.spherecut")).unwrap();
        std::fs::remove_file(&side).unwrap();
        std::fs::create_dir(&side).unwrap();
        rename(&mut p, &mut h, "c");
        let e = folder
            .save(name, &p, &h, Some(&saved.identity))
            .unwrap_err();
        assert!(matches!(e, FolderError::Io { .. }), "{e}");
        assert_eq!(std::fs::read(dir.join("a.spherecut")).unwrap(), before);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [".a.spherecut.history", "a.spherecut"],
            "no temporary file is left"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_land_in_the_folder_opened_whatever_its_path_does() {
        let dir = temp_dir();
        let sub = dir.join("p");
        std::fs::create_dir(&sub).unwrap();
        let folder = ProjectFolder::open(&sub).unwrap();
        std::fs::rename(&sub, dir.join("q")).unwrap();
        // A new folder where the old one was is not where writes go.
        std::fs::create_dir(&sub).unwrap();
        folder
            .create(OsStr::new("a.spherecut"), &project(), &History::new())
            .unwrap();
        assert!(dir.join("q/a.spherecut").exists());
        assert!(dir.join("q/.a.spherecut.history").exists());
        assert!(!sub.join("a.spherecut").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn media_paths_are_from_the_folder_as_named_not_from_proc() {
        let dir = temp_dir();
        // a/link is a symlink to real: `..` from it is a/, lexically, as
        // the GUI reads it (D47), not dir/ as the kernel would have it.
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("a/link")).unwrap();
        let folder = ProjectFolder::open(&dir.join("a/link")).unwrap();
        let mut m = media("/clips/VID_1.mp4", 10);
        m.path = dir.join("a/VID_1.mp4");
        let p = Project::untitled(m, view()).unwrap();
        let name = OsStr::new("p.spherecut");
        folder.create(name, &p, &History::new()).unwrap();
        let text = std::fs::read_to_string(dir.join("real/p.spherecut")).unwrap();
        assert!(text.contains("\"path\": \"../VID_1.mp4\""), "{text}");
        assert_eq!(folder.load(name).unwrap().project, p);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_gui_writes_through_a_link_where_it_points() {
        let dir = temp_dir();
        let real = ProjectFolder::open(&dir).unwrap();
        real.create(OsStr::new("real.spherecut"), &project(), &History::new())
            .unwrap();
        std::os::unix::fs::symlink(dir.join("real.spherecut"), dir.join("link.spherecut")).unwrap();
        let (folder, name) = ProjectFolder::of_file(&dir.join("link.spherecut")).unwrap();
        assert_eq!(name, "real.spherecut");
        assert_eq!(folder.path(), dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The longest name, 246 bytes, takes its history's name beside it;
    /// its autosave's name is a byte longer, so such a project opens,
    /// locks and saves as before M5.8 and has no autosave (the M5.8
    /// review's eleventh finding: the limit had moved to 245).
    #[test]
    fn a_name_too_long_for_its_history_is_refused() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let long = "x".repeat(247);
        let e = folder
            .create(OsStr::new(&long), &project(), &History::new())
            .unwrap_err();
        assert!(e.to_string().contains("at most 246 bytes"), "{e}");
        let name = OsStr::new(&long[1..]);
        folder.create(name, &project(), &History::new()).unwrap();
        let lock = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
        let loaded = folder.load(name).unwrap();
        assert!(folder.holder(name).unwrap().is_some());
        folder
            .save(
                name,
                &loaded.project,
                &History::new(),
                Some(&loaded.identity),
            )
            .unwrap();
        assert!(!autosave_fits(name));
        let e = folder
            .write_autosave(name, &loaded.project, &History::new(), None, 1, &lock)
            .unwrap_err();
        assert!(e.to_string().contains("too long for an autosave"), "{e}");
        assert_eq!(folder.read_autosave(name).map(|a| a.is_none()).ok(), None);
        let shorter = OsStr::new(&long[2..]);
        assert!(autosave_fits(shorter));
        folder.create(shorter, &project(), &History::new()).unwrap();
        let lock = folder.lock(shorter, By::Gui, Duration::ZERO).unwrap();
        folder
            .write_autosave(shorter, &project(), &History::new(), None, 1, &lock)
            .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_lock_file_removed_while_held_is_not_shared() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let held = folder.lock(name, By::Mcp, Duration::ZERO).unwrap();
        // `git clean` removes it while it is held. The next writer makes a
        // new one and gets in: a lock can't outlive its file. What keeps
        // the two from saving over each other then is the identity check
        // (a2-plan 3.4); this pins that the second holds the file now at
        // the name, so a third is refused.
        std::fs::remove_file(dir.join(".a.spherecut.lock")).unwrap();
        let second = folder.lock(name, By::Mcp, Duration::ZERO).unwrap();
        assert!(matches!(
            folder.lock(name, By::Mcp, Duration::ZERO),
            Err(FolderError::Locked { .. })
        ));
        drop((held, second));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_link_at_the_name_is_refused() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        folder
            .create(OsStr::new("real.spherecut"), &project(), &History::new())
            .unwrap();
        std::os::unix::fs::symlink("real.spherecut", dir.join("link.spherecut")).unwrap();
        let name = OsStr::new("link.spherecut");
        assert!(matches!(folder.load(name), Err(FolderError::Link { .. })));
        let e = folder
            .save(name, &project(), &History::new(), None)
            .unwrap_err();
        assert!(matches!(e, FolderError::Link { .. }), "{e}");
        // The link and its target are as they were.
        assert!(
            std::fs::symlink_metadata(dir.join("link.spherecut"))
                .unwrap()
                .is_symlink()
        );
        // Names that aren't one name in the folder are refused.
        for bad in ["", ".", "..", "a/b"] {
            assert!(folder.load(OsStr::new(bad)).is_err(), "{bad:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_changed_on_disk_is_not_saved_over() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        folder.create(name, &project(), &History::new()).unwrap();
        let loaded = folder.load(name).unwrap();
        // An editor rewrites it in place, the same size, at once.
        let path = dir.join("a.spherecut");
        let text = std::fs::read_to_string(&path).unwrap();
        let edited = text.replacen("VID_1", "VID_2", 1);
        assert_eq!(edited.len(), text.len());
        std::fs::write(&path, &edited).unwrap();
        let (mut p, mut h) = (loaded.project.clone(), History::new());
        rename(&mut p, &mut h, "b");
        let e = folder
            .save(name, &p, &h, Some(&loaded.identity))
            .unwrap_err();
        assert!(matches!(e, FolderError::Changed { .. }), "{e}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_history_is_kept_only_with_the_project_it_was_written_with() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        rename(&mut p, &mut h, "b");
        folder.create(name, &p, &h).unwrap();
        assert_eq!(folder.load(name).unwrap().history, Kept::Kept(h.clone()));
        let path = dir.join("a.spherecut");
        let text = std::fs::read_to_string(&path).unwrap();
        // A hand edit that leaves the revision alone.
        std::fs::write(&path, text.replacen("\"b\"", "\"c\"", 1)).unwrap();
        assert_eq!(
            folder.load(name).unwrap().history,
            Kept::Stale { revision: 1 }
        );
        // A project from before A2 has no history, which is no fault.
        std::fs::remove_file(dir.join(".a.spherecut.history")).unwrap();
        assert_eq!(folder.load(name).unwrap().history, Kept::Missing);
        std::fs::write(dir.join(".a.spherecut.history"), "{}").unwrap();
        assert!(matches!(
            folder.load(name).unwrap().history,
            Kept::Unreadable(_)
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_lock_is_one_writers_at_a_time() {
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        assert_eq!(folder.holder(name).unwrap(), None, "no lock file yet");
        let held = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
        let gui = Holder {
            by: By::Gui,
            pid: std::process::id(),
        };
        assert_eq!(folder.holder(name).unwrap(), Some(Some(gui.clone())));
        // Another descriptor's flock is refused, naming the holder; the
        // GUI's hold isn't waited for.
        let started = Instant::now();
        let e = folder
            .lock(name, By::Mcp, Duration::from_secs(5))
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(1));
        match e {
            FolderError::Locked { holder, .. } => assert_eq!(
                holder,
                Some(Holder {
                    by: By::Gui,
                    pid: std::process::id()
                })
            ),
            e => panic!("{e}"),
        }
        drop(held);
        // The line the window left is no hold.
        assert_eq!(folder.holder(name).unwrap(), None);
        let _again = folder.lock(name, By::Mcp, Duration::ZERO).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The M5.8 review's third finding: the window's own hold, which its
    /// autosave worker keeps for a moment after the window lets a project
    /// go, is waited for when the window opens the project again; a
    /// call's lock still isn't kept waiting by a GUI hold. Control: the
    /// GUI hold still refuses an agent's lock, at once.
    #[test]
    fn the_window_waits_for_its_own_hold_a_moment() {
        use spherecut_testkit::control::must_fail;
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let held = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
        let started = Instant::now();
        must_fail(
            "an agent's lock taken over the GUI's hold",
            folder.lock(name, By::Mcp, Duration::from_secs(5)).is_ok(),
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(held);
        });
        let started = Instant::now();
        let again = folder.lock(name, By::Gui, Duration::from_secs(5));
        assert!(again.is_ok(), "{:?}", again.err());
        assert!(started.elapsed() >= Duration::from_millis(100));
        release.join().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_history_too_large_loses_its_oldest_steps() {
        let mut p = project();
        let mut h = History::new();
        for i in 0..10 {
            rename(&mut p, &mut h, &format!("name {i}"));
        }
        let size = |s: &crate::project::Step| serde_json::to_string(s).unwrap().len() + 1;
        let last4: usize = h.steps()[6..].iter().map(size).sum();
        let mut kept = h.clone();
        assert_eq!(kept.keep_bytes(64 + last4), 6);
        assert_eq!(kept.steps(), &h.steps()[6..]);
        assert_eq!(kept.cursor(), 4);
        // With steps undone, dropping into them drops them all.
        let mut undone = h.clone();
        for _ in 0..8 {
            undone.undo(&mut p).unwrap();
        }
        assert_eq!(undone.cursor(), 2);
        assert_eq!(undone.keep_bytes(64 + last4), 10);
        assert!(undone.steps().is_empty());
        assert_eq!(undone.cursor(), 0);
    }

    /// F032: when `persist_new` publishes by its copy fallback, `create`
    /// takes its identity from the published file, not the temporary one.
    /// Control: the temporary file's identity fails the same check.
    #[test]
    fn create_names_the_published_file_after_a_copy() {
        use spherecut_testkit::control::must_fail;
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        // What renameat2 says without RENAME_NOREPLACE, and link(2) on FAT.
        let no_flag = |_: &Path, _: &Path| Err(io::Error::from_raw_os_error(22));
        let no_links = |_: &Path, _: &Path| Err(io::Error::from_raw_os_error(1));
        let mut temp = None;
        let saved = folder
            .create_with(
                name,
                &p,
                &h,
                |tmp| {
                    temp = Some(tmp.file().metadata()?);
                    tmp.publish_new_with(no_flag, no_links, crate::fs::sync_folder)
                },
                crate::fs::sync_folder,
            )
            .unwrap();
        let published = folder.identity(name).unwrap().unwrap();
        let temp = temp.unwrap();
        assert_ne!(
            temp.ino(),
            std::fs::metadata(dir.join(name)).unwrap().ino(),
            "the copy path"
        );
        assert_eq!(saved.identity, published);
        // So the next save, which expects what create saved, goes ahead,
        // and the history beside it is the one written with it.
        let loaded = folder.load(name).unwrap();
        assert_eq!(loaded.identity, saved.identity);
        assert_eq!(loaded.history, Kept::Kept(History::new()));
        rename(&mut p, &mut h, "b");
        folder.save(name, &p, &h, Some(&saved.identity)).unwrap();

        must_fail(
            "the temporary file's identity taken for the published file's",
            Identity::of(&temp, &std::fs::read(dir.join(name)).unwrap()) == published,
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// R3: a folder flush that fails (EIO) once the project is in place is
    /// no failed save: `save` and `create` take the published file's
    /// identity and say why the flush failed beside it, so the next save
    /// with that identity goes ahead rather than being refused as
    /// changed on disk. Control: the identity from before the save, which
    /// a caller told the save failed would still hold, is refused.
    #[test]
    fn a_failed_folder_flush_still_names_the_saved_file() {
        use spherecut_testkit::control::must_fail;
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        let eio = |_: &Path| -> io::Result<()> { Err(io::Error::from_raw_os_error(5)) };
        let link = |from: &Path, to: &Path| std::fs::hard_link(from, to);

        let created = folder
            .create_with(
                name,
                &p,
                &h,
                |tmp| tmp.publish_new_with(crate::fs::rename_new, link, eio),
                eio,
            )
            .unwrap();
        assert_eq!(folder.identity(name).unwrap(), Some(created.identity));
        assert!(
            created
                .flush_error
                .as_ref()
                .is_some_and(|e| e.contains("os error 5"))
        );
        assert_eq!(created.history_error, None);
        assert_eq!(folder.load(name).unwrap().history, Kept::Kept(h.clone()));

        rename(&mut p, &mut h, "b");
        let saved = folder
            .save_with(name, &p, &h, Some(&created.identity), eio)
            .unwrap();
        assert_eq!(folder.identity(name).unwrap(), Some(saved.identity));
        assert!(saved.flush_error.is_some());
        let loaded = folder.load(name).unwrap();
        assert_eq!(loaded.project, p);
        assert_eq!(loaded.history, Kept::Kept(h.clone()));

        // Control, right after the save whose flush failed, so that only
        // that save can have made the identity from before it stale.
        let (mut q, mut g) = (p.clone(), h.clone());
        rename(&mut q, &mut g, "d");
        let stale = folder.save(name, &q, &g, Some(&created.identity));
        must_fail(
            "a save with the identity from before a save whose flush failed",
            stale.as_ref().map(drop),
        );
        assert!(
            matches!(stale, Err(FolderError::Changed { .. })),
            "{stale:?}"
        );
        rename(&mut p, &mut h, "c");
        let again = folder.save(name, &p, &h, Some(&saved.identity)).unwrap();
        assert_eq!(again.flush_error, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// F036: a symbolic link at the history file's name is
    /// `FolderError::Link`, as one at the lock's or the project's is, and its
    /// target is left as it was. Control: a regular history file there is read
    /// and replaced.
    #[test]
    fn a_link_at_the_history_name_is_refused() {
        use spherecut_testkit::control::must_fail;
        let dir = temp_dir();
        let folder = ProjectFolder::open(&dir).unwrap();
        let name = OsStr::new("a.spherecut");
        let (mut p, mut h) = (project(), History::new());
        let saved = folder.create(name, &p, &h).unwrap();
        let history = dir.join(".a.spherecut.history");
        let target = dir.join("kept.txt");
        std::fs::write(&target, b"someone's file").unwrap();
        std::fs::remove_file(&history).unwrap();
        std::os::unix::fs::symlink("kept.txt", &history).unwrap();
        let is_link = |e: &FolderError| matches!(e, FolderError::Link { path } if path.ends_with(".a.spherecut.history"));

        // Read: no history, saying why.
        let loaded = folder.load(name).unwrap();
        let Kept::Unreadable(why) = &loaded.history else {
            panic!("{:?}", loaded.history)
        };
        assert!(why.contains("symbolic link"), "{why}");
        // Saved: refused before anything is written.
        rename(&mut p, &mut h, "b");
        let e = folder
            .save(name, &p, &h, Some(&saved.identity))
            .unwrap_err();
        assert!(is_link(&e), "{e}");
        assert_eq!(folder.identity(name).unwrap(), Some(saved.identity));
        // A new project beside such a link is refused too, and isn't made.
        std::fs::rename(dir.join(name), dir.join("moved.spherecut")).unwrap();
        let e = folder.create(name, &p, &h).unwrap_err();
        assert!(is_link(&e), "{e}");
        assert!(!dir.join(name).exists());
        // The link and its target are as they were.
        assert!(std::fs::symlink_metadata(&history).unwrap().is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"someone's file");

        // A regular history file there is read, and replaced by a save.
        std::fs::rename(dir.join("moved.spherecut"), dir.join(name)).unwrap();
        std::fs::remove_file(&history).unwrap();
        let (p0, h0) = (project(), History::new());
        let again = folder.save(name, &p0, &h0, None).unwrap();
        assert_eq!(folder.load(name).unwrap().history, Kept::Kept(h0));
        let saved = folder.save(name, &p, &h, Some(&again.identity));
        must_fail(
            "a regular history file refused as a link",
            saved.as_ref().is_err_and(is_link),
        );
        saved.unwrap();
        assert_eq!(folder.load(name).unwrap().history, Kept::Kept(h));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The D76 review's third finding: a `set_caps` step's patch path is
    /// written to the history relative to the folder and read against it,
    /// as the project file's are, so that after the folder is moved undo
    /// and redo of the step name the PNG in the folder where it now is.
    /// Control: the history written verbatim, its paths absolute as the
    /// step holds them, redoes the PNG at the folder's old path.
    #[test]
    fn a_moved_folders_history_names_its_patches_where_they_now_are() {
        use crate::project::Fingerprint;
        use crate::project::source::{Cap, CapMode, Caps};
        use spherecut_testkit::control::must_fail;
        let root = temp_dir();
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir(&a).unwrap();
        let name = OsStr::new("p.spherecut");
        let caps_in = |dir: &Path| Caps {
            nadir: Some(Box::new(Cap {
                mode: CapMode::Patch {
                    path: dir.join("logo.png"),
                    fingerprint: Fingerprint {
                        bytes: 3,
                        head: "0123456789abcdef".into(),
                    },
                },
                cap_deg: 20.0,
                edge_deg: 2.0,
                rotation_deg: 0.0,
            })),
            zenith: None,
        };
        let (mut p, mut h) = (project(), History::new());
        let id = p.media()[0].id;
        h.record(
            &mut p,
            "Set caps",
            Origin::User,
            &[Edit::SetCaps {
                media: id,
                caps: caps_in(&a),
            }],
        )
        .unwrap();
        ProjectFolder::open(&a)
            .unwrap()
            .create(name, &p, &h)
            .unwrap();
        std::fs::rename(&a, &b).unwrap();
        // Undo, then redo, in the folder moved.
        let moved = || -> Result<(), String> {
            let loaded = ProjectFolder::open(&b).unwrap().load(name).unwrap();
            let caps = |p: &Project| p.media()[0].caps.clone();
            if caps(&loaded.project) != caps_in(&b) {
                return Err(format!("loaded: {:?}", caps(&loaded.project)));
            }
            let Kept::Kept(mut h) = loaded.history else {
                return Err(format!("{:?}", loaded.history));
            };
            let mut p = loaded.project;
            h.undo(&mut p).unwrap().unwrap();
            if caps(&p) != Caps::default() {
                return Err(format!("undone: {:?}", caps(&p)));
            }
            h.redo(&mut p).unwrap().unwrap();
            if caps(&p) != caps_in(&b) {
                return Err(format!("redone: {:?}", caps(&p)));
            }
            Ok(())
        };
        moved().unwrap();
        // Control: the history as the step holds it, written over the
        // one the save wrote, for the same project bytes.
        let identity = ProjectFolder::open(&b)
            .unwrap()
            .identity(name)
            .unwrap()
            .unwrap();
        let verbatim = serde_json::to_string(&HistoryOut {
            format: HISTORY_FORMAT,
            schema: HISTORY_SCHEMA,
            project_revision: p.revision(),
            project_hash: format!("{:016x}", identity.hash),
            history: &h,
        })
        .unwrap();
        std::fs::write(b.join(".p.spherecut.history"), verbatim).unwrap();
        let e = must_fail("a history written verbatim", moved());
        assert!(e.contains(&a.display().to_string()), "{e}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

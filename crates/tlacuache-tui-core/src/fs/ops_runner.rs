//! Executes file operations (copy, move, trash, delete, rename, mkdir) with progress,
//! cancellation and interactive conflict resolution.
//!
//! Long operations run through [`run`] (synchronous, driven by an
//! [`OpContext`]) or [`spawn`] (a background thread talking over channels).
//! Rename and mkdir are quick and exposed as plain functions.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use uuid::Uuid;

use crate::ops::{
    ConflictAction, ConflictInfo, ConflictResolution, OperationKind, OperationProgress,
};

const CHUNK: usize = 1024 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// A long-running operation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpRequest {
    /// Copy `sources` into the directory `dest_dir`
    Copy {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
    },
    /// Move `sources` into the directory `dest_dir`
    Move {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
    },
    /// Send `sources` to the trash
    Trash { sources: Vec<PathBuf> },
    /// Permanently delete sources without following symlinks
    Delete { sources: Vec<PathBuf> },
}

impl OpRequest {
    pub fn kind(&self) -> OperationKind {
        match self {
            OpRequest::Copy { .. } => OperationKind::Copy,
            OpRequest::Move { .. } => OperationKind::Move,
            OpRequest::Trash { .. } => OperationKind::Trash,
            OpRequest::Delete { .. } => OperationKind::Delete,
        }
    }

    pub fn sources(&self) -> &[PathBuf] {
        match self {
            OpRequest::Copy { sources, .. }
            | OpRequest::Move { sources, .. }
            | OpRequest::Trash { sources }
            | OpRequest::Delete { sources } => sources,
        }
    }
}

/// Outcome of a finished operation
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpReport {
    /// Top-level items processed successfully
    pub done: usize,
    /// Top-level items skipped because of a conflict
    pub skipped: usize,
    /// One message per failure ("ruta: error")
    pub errors: Vec<String>,
    /// The operation was cancelled before finishing
    pub cancelled: bool,
    /// `(source, result)` of each finished top-level item, for undo: the new
    /// path for copies and moves (none when merged into an existing folder),
    /// the source itself for the trash
    pub done_paths: Vec<(PathBuf, PathBuf)>,
}

/// Callbacks used by [`run`]
pub trait OpContext {
    /// Progress update (throttled)
    fn progress(&mut self, progress: &OperationProgress);
    /// Ask how to handle an existing destination; blocks until answered
    fn conflict(&mut self, info: &ConflictInfo) -> ConflictResolution;
    /// Whether the user asked to cancel
    fn cancelled(&self) -> bool;
}

/// Messages sent by a spawned operation
#[derive(Debug, Clone)]
pub enum RunnerEvent {
    Progress(OperationProgress),
    /// Answer with [`OpHandle::resolve`]
    Conflict(ConflictInfo),
    Finished(OpReport),
}

/// Handle to an operation running in a background thread
pub struct OpHandle {
    pub events: Receiver<RunnerEvent>,
    resolve_tx: Sender<ConflictResolution>,
    cancel: Arc<AtomicBool>,
}

impl OpHandle {
    /// Answer a pending [`RunnerEvent::Conflict`]
    pub fn resolve(&self, resolution: ConflictResolution) {
        let _ = self.resolve_tx.send(resolution);
    }

    /// Request cancellation (a pending conflict is answered with Skip)
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let _ = self.resolve_tx.send(ConflictResolution {
            action: ConflictAction::Skip,
            new_name: None,
        });
    }
}

struct ChannelContext {
    events: Sender<RunnerEvent>,
    resolutions: Receiver<ConflictResolution>,
    cancel: Arc<AtomicBool>,
}

impl OpContext for ChannelContext {
    fn progress(&mut self, progress: &OperationProgress) {
        let _ = self.events.send(RunnerEvent::Progress(progress.clone()));
    }

    fn conflict(&mut self, info: &ConflictInfo) -> ConflictResolution {
        let skip = ConflictResolution {
            action: ConflictAction::Skip,
            new_name: None,
        };
        if self
            .events
            .send(RunnerEvent::Conflict(info.clone()))
            .is_err()
        {
            return skip;
        }
        self.resolutions.recv().unwrap_or(skip)
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Run `request` in a background thread
pub fn spawn(request: OpRequest) -> OpHandle {
    let (events_tx, events_rx) = mpsc::channel();
    let (resolve_tx, resolve_rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut ctx = ChannelContext {
        events: events_tx.clone(),
        resolutions: resolve_rx,
        cancel: cancel.clone(),
    };
    std::thread::spawn(move || {
        let report = run(&request, &mut ctx);
        let _ = events_tx.send(RunnerEvent::Finished(report));
    });
    OpHandle {
        events: events_rx,
        resolve_tx,
        cancel,
    }
}

/// Run `request` synchronously
pub fn run(request: &OpRequest, ctx: &mut dyn OpContext) -> OpReport {
    // Strip trailing separators and "." so metadata does not follow a final directory symlink.
    let normalized;
    let request = if let OpRequest::Delete { sources } = request {
        normalized = OpRequest::Delete {
            sources: sources
                .iter()
                .map(|source| source.components().collect())
                .collect(),
        };
        &normalized
    } else {
        request
    };
    if let OpRequest::Delete { sources } = request {
        let errors: Vec<_> = sources
            .iter()
            .filter_map(|source| {
                validate_delete(source)
                    .err()
                    .map(|e| format!("{}: {}", source.display(), e))
            })
            .collect();
        if !errors.is_empty() {
            return OpReport {
                errors,
                ..Default::default()
            };
        }
    }
    let mut runner = Runner::new(ctx, request.sources());
    match request {
        OpRequest::Copy { sources, dest_dir } => runner.transfer(sources, dest_dir, false),
        OpRequest::Move { sources, dest_dir } => runner.transfer(sources, dest_dir, true),
        OpRequest::Trash { sources } => runner.trash(sources),
        OpRequest::Delete { sources } => runner.delete(sources),
    }
    runner.ctx.progress(&runner.progress);
    runner.report
}

struct Runner<'a> {
    ctx: &'a mut dyn OpContext,
    progress: OperationProgress,
    report: OpReport,
    /// "Apply to all" answer for conflicts
    sticky: Option<ConflictAction>,
    last_emit: Instant,
    started: Instant,
}

/// What to do with one top-level item after checking the destination
enum Plan {
    Write(PathBuf),
    /// Directory into an existing directory: merge, overwriting files
    Merge(PathBuf),
    Skip,
}

impl<'a> Runner<'a> {
    fn new(ctx: &'a mut dyn OpContext, sources: &[PathBuf]) -> Self {
        let (total_bytes, total_files) = sources.iter().fold((0, 0), |(b, f), s| {
            let (sb, sf) = tree_size(s);
            (b + sb, f + sf)
        });
        Self {
            ctx,
            progress: OperationProgress {
                total_bytes,
                total_files,
                ..Default::default()
            },
            report: OpReport::default(),
            sticky: None,
            last_emit: Instant::now() - PROGRESS_INTERVAL,
            started: Instant::now(),
        }
    }

    fn check_cancel(&mut self) -> bool {
        if self.ctx.cancelled() {
            self.report.cancelled = true;
        }
        self.report.cancelled
    }

    fn emit(&mut self, force: bool) {
        if !force && self.last_emit.elapsed() < PROGRESS_INTERVAL {
            return;
        }
        let secs = self.started.elapsed().as_secs_f64();
        if secs > 0.0 {
            self.progress.speed_bytes_per_sec = self.progress.completed_bytes as f64 / secs;
            let remaining = self
                .progress
                .total_bytes
                .saturating_sub(self.progress.completed_bytes);
            self.progress.eta_seconds = (self.progress.speed_bytes_per_sec > 0.0)
                .then(|| (remaining as f64 / self.progress.speed_bytes_per_sec) as u64);
        }
        self.last_emit = Instant::now();
        self.ctx.progress(&self.progress);
    }

    fn error(&mut self, path: &Path, err: impl std::fmt::Display) {
        self.report
            .errors
            .push(format!("{}: {}", path.display(), err));
    }

    fn transfer(&mut self, sources: &[PathBuf], dest_dir: &Path, is_move: bool) {
        for source in sources {
            if self.check_cancel() {
                return;
            }
            let Some(name) = source.file_name() else {
                self.error(source, "ruta sin nombre");
                continue;
            };
            if is_inside(dest_dir, source) {
                self.error(
                    source,
                    "no se puede copiar o mover una carpeta dentro de sí misma",
                );
                continue;
            }

            let target = dest_dir.join(name);
            if is_move && same_path(source, &target) {
                self.report.skipped += 1;
                continue;
            }

            let plan = match self.plan(source, &target) {
                Ok(plan) => plan,
                Err(e) => {
                    self.error(source, e);
                    continue;
                }
            };
            let merged = matches!(plan, Plan::Merge(_));
            let target = match plan {
                Plan::Skip => {
                    self.report.skipped += 1;
                    self.skip_progress(source);
                    continue;
                }
                Plan::Write(t) | Plan::Merge(t) => t,
            };

            self.progress.current_file = Some(source.clone());
            let errors_before = self.report.errors.len();

            // A move within one filesystem is a rename (unless merging into an existing dir)
            if is_move && !target.exists() {
                match fs::rename(source, &target) {
                    Ok(()) => {
                        let (bytes, files) = tree_size(&target);
                        self.progress.completed_bytes += bytes;
                        self.progress.completed_files += files;
                        self.report.done += 1;
                        self.report.done_paths.push((source.clone(), target));
                        self.emit(false);
                        continue;
                    }
                    Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
                    Err(e) => {
                        self.error(source, e);
                        continue;
                    }
                }
            }

            self.copy_tree(source, &target);
            if self.report.cancelled {
                return;
            }
            if self.report.errors.len() == errors_before {
                if is_move {
                    let removed = if fs::symlink_metadata(source)
                        .map(|m| m.is_dir())
                        .unwrap_or(false)
                    {
                        fs::remove_dir_all(source)
                    } else {
                        fs::remove_file(source)
                    };
                    if let Err(e) = removed {
                        self.error(
                            source,
                            format!("copiado, pero no se pudo borrar el original: {}", e),
                        );
                        continue;
                    }
                }
                self.report.done += 1;
                if !merged {
                    self.report.done_paths.push((source.clone(), target));
                }
            }
        }
    }

    /// Decide where `source` goes, asking the user when `target` exists
    fn plan(&mut self, source: &Path, target: &Path) -> io::Result<Plan> {
        let Ok(dest_meta) = fs::symlink_metadata(target) else {
            return Ok(Plan::Write(target.to_path_buf()));
        };
        let source_meta = fs::symlink_metadata(source)?;
        // Copying into its own folder (paste in place) always makes "name (2)"
        if same_path(source, target) {
            return Ok(Plan::Write(unique_name(target)));
        }

        let resolution = match self.sticky {
            Some(action) => ConflictResolution {
                action,
                new_name: None,
            },
            None => {
                let info = ConflictInfo {
                    operation_id: Uuid::nil(),
                    source: source.to_path_buf(),
                    destination: target.to_path_buf(),
                    destination_exists: true,
                    is_directory: source_meta.is_dir(),
                    source_size: source_meta.len(),
                    dest_size: dest_meta.len(),
                    source_modified: source_meta
                        .modified()
                        .map(OffsetDateTime::from)
                        .unwrap_or(OffsetDateTime::UNIX_EPOCH),
                    dest_modified: dest_meta
                        .modified()
                        .map(OffsetDateTime::from)
                        .unwrap_or(OffsetDateTime::UNIX_EPOCH),
                };
                let resolution = self.ctx.conflict(&info);
                if self.ctx.cancelled() {
                    self.report.cancelled = true;
                    return Ok(Plan::Skip);
                }
                resolution
            }
        };

        let action = match resolution.action {
            ConflictAction::OverwriteAll => {
                self.sticky = Some(ConflictAction::Overwrite);
                ConflictAction::Overwrite
            }
            ConflictAction::SkipAll => {
                self.sticky = Some(ConflictAction::Skip);
                ConflictAction::Skip
            }
            ConflictAction::RenameAll => {
                self.sticky = Some(ConflictAction::Rename);
                ConflictAction::Rename
            }
            action => action,
        };

        Ok(match action {
            ConflictAction::Skip => Plan::Skip,
            ConflictAction::Rename => {
                let parent = target.parent().unwrap_or(Path::new("/"));
                let new_target = match resolution.new_name {
                    Some(name) => {
                        validate_name(&name)
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
                        parent.join(name)
                    }
                    None => unique_name(target),
                };
                if new_target.exists() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "el nuevo nombre también existe",
                    ));
                }
                Plan::Write(new_target)
            }
            _ => {
                if same_path(source, target) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "origen y destino son el mismo",
                    ));
                }
                if source_meta.is_dir() && dest_meta.is_dir() {
                    Plan::Merge(target.to_path_buf())
                } else {
                    // Replace whatever is there
                    if dest_meta.is_dir() {
                        fs::remove_dir_all(target)?;
                    } else {
                        fs::remove_file(target)?;
                    }
                    Plan::Write(target.to_path_buf())
                }
            }
        })
    }

    fn skip_progress(&mut self, source: &Path) {
        let (bytes, files) = tree_size(source);
        self.progress.total_bytes = self.progress.total_bytes.saturating_sub(bytes);
        self.progress.total_files = self.progress.total_files.saturating_sub(files);
    }

    /// Copy `source` (file, symlink or directory) to `target`, overwriting files inside existing dirs
    fn copy_tree(&mut self, source: &Path, target: &Path) {
        if self.check_cancel() {
            return;
        }
        let meta = match fs::symlink_metadata(source) {
            Ok(m) => m,
            Err(e) => return self.error(source, e),
        };
        let file_type = meta.file_type();

        if file_type.is_symlink() {
            let result = fs::read_link(source).and_then(|link| {
                if fs::symlink_metadata(target).is_ok() {
                    fs::remove_file(target)?;
                }
                std::os::unix::fs::symlink(link, target)
            });
            if let Err(e) = result {
                self.error(source, e);
            }
            self.progress.completed_files += 1;
        } else if file_type.is_dir() {
            if !target.is_dir()
                && let Err(e) = fs::create_dir(target)
            {
                return self.error(target, e);
            }
            let entries = match fs::read_dir(source) {
                Ok(r) => r,
                Err(e) => return self.error(source, e),
            };
            for entry in entries.flatten() {
                self.copy_tree(&entry.path(), &target.join(entry.file_name()));
                if self.report.cancelled {
                    return;
                }
            }
            let _ = fs::set_permissions(target, meta.permissions());
        } else if file_type.is_file() {
            self.progress.current_file = Some(source.to_path_buf());
            self.progress.current_file_size = meta.len();
            self.progress.current_file_progress = 0;
            if let Err(e) = self.copy_file(source, target, &meta) {
                let _ = fs::remove_file(target);
                if !self.report.cancelled {
                    self.error(source, e);
                }
            }
            self.progress.completed_files += 1;
            self.emit(false);
        } else {
            self.error(source, "tipo de archivo especial no soportado");
        }
    }

    fn copy_file(&mut self, source: &Path, target: &Path, meta: &fs::Metadata) -> io::Result<()> {
        let mut input = File::open(source)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(target)?;
        let mut buffer = vec![0u8; CHUNK];
        loop {
            if self.check_cancel() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
            }
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n])?;
            self.progress.completed_bytes += n as u64;
            self.progress.current_file_progress += n as u64;
            self.emit(false);
        }
        fs::set_permissions(target, meta.permissions())?;
        Ok(())
    }

    fn delete(&mut self, sources: &[PathBuf]) {
        for source in sources {
            if self.check_cancel() {
                return;
            }
            let errors_before = self.report.errors.len();
            let device = match fs::symlink_metadata(source) {
                Ok(meta) => meta.dev(),
                Err(e) => {
                    self.error(source, e);
                    continue;
                }
            };
            self.delete_tree(source, device);
            if self.report.cancelled {
                return;
            }
            if self.report.errors.len() == errors_before {
                self.report.done += 1;
            }
        }
    }

    fn delete_tree(&mut self, path: &Path, root_device: u64) {
        if self.check_cancel() {
            return;
        }
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) => return self.error(path, e),
        };
        if meta.is_dir() {
            if let Err(e) = validate_delete_device(root_device, meta.dev()) {
                return self.error(path, e);
            }
            let entries = match fs::read_dir(path) {
                Ok(entries) => entries,
                Err(e) => return self.error(path, e),
            };
            let errors_before = self.report.errors.len();
            for entry in entries {
                match entry {
                    Ok(entry) => self.delete_tree(&entry.path(), root_device),
                    Err(e) => self.error(path, e),
                }
                if self.report.cancelled {
                    return;
                }
            }
            if self.check_cancel() || self.report.errors.len() != errors_before {
                return;
            }
            if let Err(e) = fs::remove_dir(path) {
                self.error(path, e);
            }
        } else {
            self.progress.current_file = Some(path.to_path_buf());
            let bytes = if meta.is_file() { meta.len() } else { 0 };
            self.progress.current_file_size = bytes;
            self.progress.current_file_progress = 0;
            match fs::remove_file(path) {
                Ok(()) => {
                    self.progress.completed_files += 1;
                    self.progress.completed_bytes += bytes;
                    self.progress.current_file_progress = bytes;
                    self.emit(false);
                }
                Err(e) => self.error(path, e),
            }
        }
    }

    fn trash(&mut self, sources: &[PathBuf]) {
        for source in sources {
            if self.check_cancel() {
                return;
            }
            self.progress.current_file = Some(source.clone());
            let (bytes, files) = tree_size(source);
            match trash_path(source) {
                Ok(()) => {
                    self.report.done += 1;
                    self.report
                        .done_paths
                        .push((source.clone(), source.clone()));
                }
                Err(e) => self.error(source, e),
            }
            self.progress.completed_bytes += bytes;
            self.progress.completed_files += files;
            self.emit(false);
        }
    }
}

/// Reject protected paths before scanning or deleting any source.
fn validate_delete(path: &Path) -> Result<(), String> {
    let home =
        dirs::home_dir().ok_or_else(|| "no se pudo determinar la carpeta personal".to_string())?;
    validate_delete_with_home(path, &home)
}

fn validate_delete_device(root_device: u64, device: u64) -> Result<(), String> {
    if device != root_device {
        return Err("está en otro sistema de archivos (punto de montaje)".into());
    }
    Ok(())
}

fn validate_delete_with_home(path: &Path, home: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("el borrado requiere una ruta absoluta no vacía".into());
    }
    // Resolve parent aliases, but never resolve the final symlink: only the link is deleted.
    let resolved = if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        path.parent()
            .and_then(|p| p.canonicalize().ok())
            .zip(path.file_name())
            .map(|(parent, name)| parent.join(name))
    } else {
        path.canonicalize().ok()
    }
    .unwrap_or_else(|| path.to_path_buf());
    let home: PathBuf = home.components().collect();
    let resolved_home = home.canonicalize().unwrap_or_else(|_| home.clone());
    if resolved == Path::new("/") || home.starts_with(path) || resolved_home.starts_with(&resolved)
    {
        return Err("no se puede borrar la raíz, la carpeta personal ni sus ancestros".into());
    }
    Ok(())
}

/// Total bytes and file count under `path` (symlinks are not followed)
pub fn tree_size(path: &Path) -> (u64, usize) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if !meta.is_dir() {
        return (if meta.is_file() { meta.len() } else { 0 }, 1);
    }
    let mut total = (0, 0);
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let (b, f) = tree_size(&entry.path());
            total.0 += b;
            total.1 += f;
        }
    }
    total
}

/// Whether `path` is `ancestor` or inside it
fn is_inside(path: &Path, ancestor: &Path) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let ancestor = ancestor
        .canonicalize()
        .unwrap_or_else(|_| ancestor.to_path_buf());
    path.starts_with(&ancestor)
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// "nombre (2).ext", "nombre (3).ext"... the first that does not exist
pub fn unique_name(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or(Path::new("/"));
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    // Keep the extension of files ("a.tar.gz" -> "a (2).tar.gz" is not attempted)
    let (stem, ext) = match file_name.rfind('.') {
        Some(i) if i > 0 && !target.is_dir() => (&file_name[..i], &file_name[i..]),
        _ => (file_name.as_str(), ""),
    };
    (2..)
        .map(|n| parent.join(format!("{} ({}){}", stem, n, ext)))
        .find(|p| fs::symlink_metadata(p).is_err())
        .expect("unbounded range always finds a free name")
}

/// Check that `name` is a valid single path component
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("el nombre está vacío".to_string());
    }
    if name == "." || name == ".." {
        return Err("nombre no válido".to_string());
    }
    if name.contains('/') || name.contains('\0') {
        return Err("el nombre no puede contener «/»".to_string());
    }
    Ok(())
}

/// Rename `path` to `new_name` in the same directory; returns the new path
pub fn rename_entry(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    validate_name(new_name)?;
    let parent = path.parent().ok_or("no se puede renombrar la raíz")?;
    let target = parent.join(new_name);
    if target == path {
        return Ok(target);
    }
    // Allow changing only the case of a name on case-insensitive filesystems
    let case_change =
        target.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
    if fs::symlink_metadata(&target).is_ok() && !case_change {
        return Err(format!("ya existe «{}»", new_name));
    }
    fs::rename(path, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Create the directory `parent/name`; returns its path
pub fn create_dir(parent: &Path, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let target = parent.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(format!("ya existe «{}»", name));
    }
    fs::create_dir(&target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Create an empty file at `parent/name` without replacing an existing entry
pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf, String> {
    validate_name(name)?;
    let target = parent.join(name);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                format!("ya existe «{}»", name)
            } else {
                e.to_string()
            }
        })?;
    Ok(target)
}

/// Send `path` to the trash: gio first (handles every mount), then the
/// freedesktop home trash as a fallback (ADR-007).
pub fn trash_path(path: &Path) -> Result<(), String> {
    use gio::prelude::FileExt;
    let gio_error = match gio::File::for_path(path).trash(gio::Cancellable::NONE) {
        Ok(()) => return Ok(()),
        Err(e) => e.to_string(),
    };
    let trash_dir = home_trash_dir().ok_or_else(|| gio_error.clone())?;
    trash_freedesktop(path, &trash_dir)
        .map(|_| ())
        .map_err(|e| format!("{} ({})", e, gio_error))
}

fn home_trash_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("Trash"))
}

/// Move `path` into `trash_dir/files` and write its `.trashinfo`
/// (freedesktop.org Trash specification 1.0). Only works within one filesystem.
pub fn trash_freedesktop(path: &Path, trash_dir: &Path) -> io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let files_dir = trash_dir.join("files");
    let info_dir = trash_dir.join("info");
    fs::create_dir_all(&files_dir)?;
    fs::create_dir_all(&info_dir)?;

    let name = absolute
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ruta sin nombre"))?
        .to_string_lossy()
        .to_string();
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let date = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        now.year(),
        now.month() as u8,
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let info_body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(&absolute),
        date
    );

    // Reserve a unique name by creating the .trashinfo atomically
    for n in 1.. {
        let candidate = if n == 1 {
            name.clone()
        } else {
            format!("{}.{}", name, n)
        };
        let info_path = info_dir.join(format!("{}.trashinfo", candidate));
        let mut info = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        info.write_all(info_body.as_bytes())?;
        let trashed = files_dir.join(&candidate);
        if let Err(e) = fs::rename(&absolute, &trashed) {
            let _ = fs::remove_file(&info_path);
            return Err(e);
        }
        return Ok(trashed);
    }
    unreachable!()
}

/// Percent-encode a path for `.trashinfo` (keeps `/` and unreserved characters)
fn percent_encode(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Context with a fixed conflict answer
    struct TestContext {
        answer: ConflictAction,
        conflicts: usize,
        cancel_on_progress: bool,
        cancelled: bool,
    }

    impl TestContext {
        fn new(answer: ConflictAction) -> Self {
            Self {
                answer,
                conflicts: 0,
                cancel_on_progress: false,
                cancelled: false,
            }
        }
    }

    impl OpContext for TestContext {
        fn progress(&mut self, _: &OperationProgress) {
            if self.cancel_on_progress {
                self.cancelled = true;
            }
        }
        fn conflict(&mut self, _: &ConflictInfo) -> ConflictResolution {
            self.conflicts += 1;
            ConflictResolution {
                action: self.answer,
                new_name: None,
            }
        }
        fn cancelled(&self) -> bool {
            self.cancelled
        }
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("carpeta/sub")).unwrap();
        fs::write(src.join("a.txt"), "aaa").unwrap();
        fs::write(src.join("carpeta/b.txt"), "bb").unwrap();
        fs::write(src.join("carpeta/sub/c.txt"), "c").unwrap();
        std::os::unix::fs::symlink("a.txt", src.join("enlace")).unwrap();
        fs::create_dir(dir.path().join("dst")).unwrap();
        dir
    }

    #[test]
    fn test_delete_files_nested_directory_and_symlink() {
        let dir = tree();
        let src = dir.path().join("src");
        let link = src.join("directory-link");
        std::os::unix::fs::symlink(src.join("carpeta"), &link).unwrap();
        let req = OpRequest::Delete {
            sources: vec![link.clone()],
        };
        assert_eq!(req.kind(), OperationKind::Delete);
        assert_eq!(req.sources(), std::slice::from_ref(&link));
        assert_eq!(
            run(&req, &mut TestContext::new(ConflictAction::Skip)).done,
            1
        );
        assert!(fs::symlink_metadata(link).is_err());
        assert!(src.join("carpeta/sub/c.txt").exists());

        struct ProgressContext(Vec<OperationProgress>);
        impl OpContext for ProgressContext {
            fn progress(&mut self, progress: &OperationProgress) {
                self.0.push(progress.clone());
            }
            fn conflict(&mut self, _: &ConflictInfo) -> ConflictResolution {
                panic!("delete has no conflicts")
            }
            fn cancelled(&self) -> bool {
                false
            }
        }
        let mut ctx = ProgressContext(Vec::new());
        let req = OpRequest::Delete {
            sources: vec![src.join("a.txt"), src.join("carpeta"), src.join("enlace")],
        };
        let report = run(&req, &mut ctx);
        assert_eq!((report.done, report.errors.len()), (3, 0));
        assert_eq!(fs::read_dir(src).unwrap().count(), 0);
        let progress = ctx.0.last().unwrap();
        assert_eq!((progress.total_bytes, progress.total_files), (6, 4));
        assert_eq!((progress.completed_bytes, progress.completed_files), (6, 4));
    }

    #[test]
    fn test_delete_directory_symlink_with_trailing_separator() {
        let dir = tree();
        let target = dir.path().join("src/carpeta");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let req = OpRequest::Delete {
            sources: vec![PathBuf::from(format!("{}/", link.display()))],
        };
        assert_eq!(
            run(&req, &mut TestContext::new(ConflictAction::Skip)).done,
            1
        );
        assert!(fs::symlink_metadata(link).is_err());
        assert_eq!(fs::read_to_string(target.join("sub/c.txt")).unwrap(), "c");
    }

    #[test]
    fn test_delete_protected_paths_with_temporary_home() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("users");
        let home = parent.join("developer");
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("sentinel"), "keep").unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&parent, &alias).unwrap();
        // Exercise validation only: no protected path is ever passed to deletion.
        let protected = [
            home.clone(),
            parent.clone(),
            dir.path().to_path_buf(),
            alias.join("developer"),
            home.join("."),
            home.join(".."),
        ];
        for path in protected {
            assert!(
                validate_delete_with_home(&path, &home).is_err(),
                "{:?}",
                path
            );
        }
        for path in [Path::new("/"), Path::new(""), Path::new("relative")] {
            assert!(
                validate_delete_with_home(path, &home).is_err(),
                "{:?}",
                path
            );
        }
        assert!(validate_delete_with_home(&home.join("sentinel"), &home).is_ok());
        assert!(validate_delete_with_home(&dir.path().join("other"), &home).is_ok());
        assert_eq!(fs::read_to_string(home.join("sentinel")).unwrap(), "keep");
    }

    #[test]
    fn test_delete_device_boundary() {
        assert_eq!(validate_delete_device(42, 42), Ok(()));
        assert_eq!(
            validate_delete_device(42, 99),
            Err("está en otro sistema de archivos (punto de montaje)".into())
        );
        assert!(validate_delete_device(99, 42).is_err());
        // The reference device belongs to each top-level source, not to the whole request.
        assert_eq!(validate_delete_device(99, 99), Ok(()));
    }

    #[test]
    fn test_delete_permission_error_continues() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tree();
        let parent = dir.path().join("locked");
        fs::create_dir(&parent).unwrap();
        let locked = parent.join("file");
        fs::write(&locked, "keep").unwrap();
        let permissions = fs::metadata(&parent).unwrap().permissions();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
        // Privileged test runners can bypass mode bits.
        let can_write = fs::write(parent.join("probe"), "").is_ok();
        let req = OpRequest::Delete {
            sources: vec![locked.clone(), dir.path().join("src/a.txt")],
        };
        let report = run(&req, &mut TestContext::new(ConflictAction::Skip));
        fs::set_permissions(&parent, permissions).unwrap();
        if !can_write {
            assert_eq!(report.done, 1);
            assert_eq!(report.errors.len(), 1);
            assert!(locked.exists());
        }
        assert!(!dir.path().join("src/a.txt").exists());
    }

    #[test]
    fn test_delete_cancel_between_nested_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        for name in ["a", "b", "c"] {
            fs::write(folder.join(name), "x").unwrap();
        }
        let mut ctx = TestContext::new(ConflictAction::Skip);
        ctx.cancel_on_progress = true;
        let report = run(
            &OpRequest::Delete {
                sources: vec![folder.clone()],
            },
            &mut ctx,
        );
        assert!(report.cancelled);
        assert_eq!(report.done, 0);
        assert!(report.errors.is_empty());
        assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    }

    #[test]
    fn test_copy_tree_with_symlink() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let req = OpRequest::Copy {
            sources: vec![src.join("a.txt"), src.join("carpeta"), src.join("enlace")],
            dest_dir: dst.clone(),
        };
        let report = run(&req, &mut TestContext::new(ConflictAction::Skip));
        assert_eq!(
            (report.done, report.skipped, report.errors.len()),
            (3, 0, 0)
        );
        assert_eq!(report.done_paths[0], (src.join("a.txt"), dst.join("a.txt")));
        assert_eq!(
            fs::read_to_string(dst.join("carpeta/sub/c.txt")).unwrap(),
            "c"
        );
        assert_eq!(
            fs::read_link(dst.join("enlace")).unwrap(),
            PathBuf::from("a.txt")
        );
        assert!(src.join("a.txt").exists());
    }

    #[test]
    fn test_move_removes_source() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let req = OpRequest::Move {
            sources: vec![src.join("carpeta")],
            dest_dir: dst.clone(),
        };
        let report = run(&req, &mut TestContext::new(ConflictAction::Skip));
        assert_eq!(report.done, 1);
        assert!(!src.join("carpeta").exists());
        assert!(dst.join("carpeta/sub/c.txt").exists());
    }

    #[test]
    fn test_conflict_skip_overwrite_rename() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::write(dst.join("a.txt"), "viejo").unwrap();
        let req = OpRequest::Copy {
            sources: vec![src.join("a.txt")],
            dest_dir: dst.clone(),
        };

        let mut ctx = TestContext::new(ConflictAction::Skip);
        assert_eq!(run(&req, &mut ctx).skipped, 1);
        assert_eq!(ctx.conflicts, 1);
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "viejo");

        run(&req, &mut TestContext::new(ConflictAction::Rename));
        assert_eq!(fs::read_to_string(dst.join("a (2).txt")).unwrap(), "aaa");

        run(&req, &mut TestContext::new(ConflictAction::Overwrite));
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "aaa");
    }

    #[test]
    fn test_overwrite_dir_merges() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir(dst.join("carpeta")).unwrap();
        fs::write(dst.join("carpeta/propio.txt"), "x").unwrap();
        fs::write(dst.join("carpeta/b.txt"), "viejo").unwrap();
        let req = OpRequest::Copy {
            sources: vec![src.join("carpeta")],
            dest_dir: dst.clone(),
        };
        run(&req, &mut TestContext::new(ConflictAction::Overwrite));
        assert!(dst.join("carpeta/propio.txt").exists());
        assert_eq!(fs::read_to_string(dst.join("carpeta/b.txt")).unwrap(), "bb");
    }

    #[test]
    fn test_apply_to_all_asks_once() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::write(dst.join("a.txt"), "1").unwrap();
        fs::write(dst.join("enlace"), "2").unwrap();
        let req = OpRequest::Copy {
            sources: vec![src.join("a.txt"), src.join("enlace")],
            dest_dir: dst,
        };
        let mut ctx = TestContext::new(ConflictAction::SkipAll);
        let report = run(&req, &mut ctx);
        assert_eq!((report.skipped, ctx.conflicts), (2, 1));
    }

    #[test]
    fn test_copy_into_itself_fails() {
        let dir = tree();
        let src = dir.path().join("src");
        let req = OpRequest::Copy {
            sources: vec![src.join("carpeta")],
            dest_dir: src.join("carpeta/sub"),
        };
        let report = run(&req, &mut TestContext::new(ConflictAction::Skip));
        assert_eq!(report.errors.len(), 1);
        assert!(!src.join("carpeta/sub/carpeta").exists());
    }

    #[test]
    fn test_copy_same_dir_rename_makes_copy() {
        let dir = tree();
        let src = dir.path().join("src");
        let req = OpRequest::Copy {
            sources: vec![src.join("a.txt")],
            dest_dir: src.clone(),
        };
        let mut ctx = TestContext::new(ConflictAction::Rename);
        let report = run(&req, &mut ctx);
        assert_eq!(report.done, 1);
        assert!(src.join("a (2).txt").exists());

        // Never asks (overwriting a file with itself would destroy it)
        let mut ctx = TestContext::new(ConflictAction::Overwrite);
        let report = run(&req, &mut ctx);
        assert_eq!((report.done, ctx.conflicts), (1, 0));
        assert_eq!(fs::read_to_string(src.join("a (3).txt")).unwrap(), "aaa");
        assert_eq!(fs::read_to_string(src.join("a.txt")).unwrap(), "aaa");
    }

    #[test]
    fn test_cancel_stops_and_cleans_partial_file() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::write(src.join("grande.bin"), vec![1u8; CHUNK * 3]).unwrap();
        let mut ctx = TestContext::new(ConflictAction::Skip);
        ctx.cancel_on_progress = true;
        let req = OpRequest::Copy {
            sources: vec![src.join("grande.bin"), src.join("a.txt")],
            dest_dir: dst.clone(),
        };
        let report = run(&req, &mut ctx);
        assert!(report.cancelled);
        assert!(!dst.join("grande.bin").exists());
        assert!(!dst.join("a.txt").exists());
    }

    #[test]
    fn test_spawn_with_conflict_roundtrip() {
        let dir = tree();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::write(dst.join("a.txt"), "viejo").unwrap();
        let handle = spawn(OpRequest::Copy {
            sources: vec![src.join("a.txt")],
            dest_dir: dst.clone(),
        });
        let report = loop {
            match handle.events.recv_timeout(Duration::from_secs(5)).unwrap() {
                RunnerEvent::Conflict(info) => {
                    assert_eq!(info.destination, dst.join("a.txt"));
                    handle.resolve(ConflictResolution {
                        action: ConflictAction::Rename,
                        new_name: Some("otro.txt".into()),
                    });
                }
                RunnerEvent::Progress(_) => {}
                RunnerEvent::Finished(report) => break report,
            }
        };
        assert_eq!(report.done, 1);
        assert_eq!(fs::read_to_string(dst.join("otro.txt")).unwrap(), "aaa");
    }

    #[test]
    fn test_rename_and_create_dir() {
        let dir = tree();
        let src = dir.path().join("src");
        assert!(rename_entry(&src.join("a.txt"), "carpeta").is_err());
        assert!(rename_entry(&src.join("a.txt"), "x/y").is_err());
        assert_eq!(
            rename_entry(&src.join("a.txt"), "z.txt").unwrap(),
            src.join("z.txt")
        );
        assert!(src.join("z.txt").exists());

        assert!(create_dir(&src, "carpeta").is_err());
        assert!(create_dir(&src, "").is_err());
        assert!(create_dir(&src, "nueva").unwrap().is_dir());
    }

    #[test]
    fn test_create_file_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = create_file(dir.path(), "notas.txt").unwrap();
        assert_eq!(path, dir.path().join("notas.txt"));
        assert!(path.is_file());
        assert_eq!(fs::metadata(path).unwrap().len(), 0);
    }

    #[test]
    fn test_create_file_preserves_existing_entries() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("file"), "original").unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        fs::write(dir.path().join("folder/child"), "child").unwrap();
        for name in ["file", "folder"] {
            assert_eq!(
                create_file(dir.path(), name),
                Err(format!("ya existe «{}»", name))
            );
        }
        assert_eq!(
            fs::read_to_string(dir.path().join("file")).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("folder/child")).unwrap(),
            "child"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_create_file_preserves_broken_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("link");
        let target = dir.path().join("missing");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            create_file(dir.path(), "link"),
            Err("ya existe «link»".into())
        );
        assert_eq!(fs::read_link(link).unwrap(), target);
        assert!(!target.exists());
    }

    #[test]
    fn test_create_file_rejects_invalid_names() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["", "   ", ".", "..", "x/y", "bad\0name"] {
            assert!(
                create_file(dir.path(), name).is_err(),
                "accepted invalid name: {:?}",
                name
            );
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn test_unique_name() {
        let dir = tree();
        let src = dir.path().join("src");
        assert_eq!(unique_name(&src.join("a.txt")), src.join("a (2).txt"));
        assert_eq!(unique_name(&src.join("carpeta")), src.join("carpeta (2)"));
        assert_eq!(unique_name(&src.join(".bashrc")), src.join(".bashrc (2)"));
    }

    #[test]
    fn test_trash_freedesktop() {
        let dir = tree();
        let src = dir.path().join("src");
        let trash = dir.path().join("Trash");
        fs::write(src.join("con espacio ñ.txt"), "x").unwrap();

        let trashed = trash_freedesktop(&src.join("con espacio ñ.txt"), &trash).unwrap();
        assert_eq!(trashed, trash.join("files/con espacio ñ.txt"));
        assert!(!src.join("con espacio ñ.txt").exists());
        let info = fs::read_to_string(trash.join("info/con espacio ñ.txt.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath=/"));
        assert!(info.contains("con%20espacio%20%C3%B1.txt\n"));
        assert!(info.contains("DeletionDate="));

        // Same name again gets a different slot
        fs::write(src.join("con espacio ñ.txt"), "y").unwrap();
        let second = trash_freedesktop(&src.join("con espacio ñ.txt"), &trash).unwrap();
        assert_eq!(second, trash.join("files/con espacio ñ.txt.2"));
    }
}

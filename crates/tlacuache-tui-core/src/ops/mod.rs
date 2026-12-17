//! Operation types and queue for file operations

pub mod queue;

use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use time::OffsetDateTime;
use uuid::Uuid;

/// Types of file operations
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Copy,
    Move,
    Trash,
    Delete,
    Mkdir,
    Rename,
    RenameMany,
    Symlink,
    Hardlink,
}

/// Current state of an operation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    Pending,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
    ConflictWaiting,
}

/// Action to take when a conflict occurs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictAction {
    Overwrite,
    Skip,
    Rename,
    OverwriteAll,
    SkipAll,
    RenameAll,
}

/// Conflict resolution result
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictResolution {
    pub action: ConflictAction,
    pub new_name: Option<String>, // For Rename/RenameAll
}

/// Information about a conflict
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictInfo {
    pub operation_id: Uuid,
    pub source: PathBuf,
    pub destination: PathBuf,
    pub destination_exists: bool,
    pub is_directory: bool,
    pub source_size: u64,
    pub dest_size: u64,
    pub source_modified: OffsetDateTime,
    pub dest_modified: OffsetDateTime,
}

/// A single file operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Operation {
    pub id: Uuid,
    pub kind: OperationKind,
    pub state: OperationState,
    pub sources: Vec<PathBuf>,
    pub destination: Option<PathBuf>,
    pub progress: OperationProgress,
    pub error: Option<String>,
    pub created_at: OffsetDateTime,
    pub started_at: Option<OffsetDateTime>,
    pub completed_at: Option<OffsetDateTime>,
    pub conflict_info: Option<ConflictInfo>,
    pub journal: Option<Journal>,
}

impl Operation {
    pub fn new(kind: OperationKind, sources: Vec<PathBuf>, destination: Option<PathBuf>) -> Self {
        let total_bytes = sources
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let total_files = sources.len();

        Self {
            id: Uuid::new_v4(),
            kind,
            state: OperationState::Pending,
            sources,
            destination,
            progress: OperationProgress {
                total_bytes,
                total_files,
                ..Default::default()
            },
            error: None,
            created_at: OffsetDateTime::now_utc(),
            started_at: None,
            completed_at: None,
            conflict_info: None,
            journal: None,
        }
    }

    pub fn copy(sources: Vec<PathBuf>, destination: PathBuf) -> Self {
        Self::new(OperationKind::Copy, sources, Some(destination))
    }

    pub fn move_(sources: Vec<PathBuf>, destination: PathBuf) -> Self {
        Self::new(OperationKind::Move, sources, Some(destination))
    }

    pub fn trash(sources: Vec<PathBuf>) -> Self {
        Self::new(OperationKind::Trash, sources, None)
    }

    pub fn delete(sources: Vec<PathBuf>) -> Self {
        Self::new(OperationKind::Delete, sources, None)
    }

    pub fn mkdir(path: PathBuf) -> Self {
        Self::new(OperationKind::Mkdir, vec![path], None)
    }

    pub fn rename(source: PathBuf, destination: PathBuf) -> Self {
        Self::new(OperationKind::Rename, vec![source], Some(destination))
    }

    pub fn symlink(target: PathBuf, link_path: PathBuf) -> Self {
        Self::new(OperationKind::Symlink, vec![target], Some(link_path))
    }

    pub fn hardlink(target: PathBuf, link_path: PathBuf) -> Self {
        Self::new(OperationKind::Hardlink, vec![target], Some(link_path))
    }

    pub fn is_completed(&self) -> bool {
        matches!(
            self.state,
            OperationState::Completed | OperationState::Failed | OperationState::Cancelled
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            OperationState::Running | OperationState::ConflictWaiting
        )
    }

    pub fn can_cancel(&self) -> bool {
        matches!(
            self.state,
            OperationState::Pending
                | OperationState::Running
                | OperationState::Paused
                | OperationState::ConflictWaiting
        )
    }
}

/// Progress tracking for an operation
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OperationProgress {
    pub total_bytes: u64,
    pub total_files: usize,
    pub completed_bytes: u64,
    pub completed_files: usize,
    pub current_file: Option<PathBuf>,
    pub current_file_progress: u64,
    pub current_file_size: u64,
    pub speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
}

impl OperationProgress {
    pub fn percent(&self) -> f64 {
        if self.total_bytes == 0 {
            100.0
        } else {
            (self.completed_bytes as f64 / self.total_bytes as f64) * 100.0
        }
    }

    pub fn file_percent(&self) -> f64 {
        if self.current_file_size == 0 {
            100.0
        } else {
            (self.current_file_progress as f64 / self.current_file_size as f64) * 100.0
        }
    }

    pub fn format_speed(&self) -> String {
        format_bytes(self.speed_bytes_per_sec as u64) + "/s"
    }

    pub fn format_eta(&self) -> String {
        match self.eta_seconds {
            Some(secs) if secs < 60 => format!("{}s", secs),
            Some(secs) if secs < 3600 => format!("{}m{}s", secs / 60, secs % 60),
            Some(secs) => format!("{}h{}m", secs / 3600, (secs % 3600) / 60),
            None => "Unknown".to_string(),
        }
    }
}

/// Journal entry for undo functionality
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub operation_kind: OperationKind,
    pub source: PathBuf,
    pub destination: Option<PathBuf>,
    pub timestamp: OffsetDateTime,
    pub metadata: JournalMetadata,
}

/// Additional metadata for journal entries
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalMetadata {
    pub source_size: u64,
    pub source_modified: OffsetDateTime,
    pub dest_existed: bool,
    pub dest_size: Option<u64>,
    pub dest_modified: Option<OffsetDateTime>,
    pub was_trash: bool,
    pub trash_path: Option<PathBuf>,
}

/// Journal for a completed operation (enables undo)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub operation_id: Uuid,
    pub operation_kind: OperationKind,
    pub entries: Vec<JournalEntry>,
    pub created_at: OffsetDateTime,
}

impl Journal {
    pub fn new(operation_id: Uuid, operation_kind: OperationKind) -> Self {
        Self {
            operation_id,
            operation_kind,
            entries: Vec::new(),
            created_at: OffsetDateTime::now_utc(),
        }
    }

    pub fn add_entry(&mut self, entry: JournalEntry) {
        self.entries.push(entry);
    }

    /// Generate the inverse operation for undo
    pub fn inverse_operation(&self) -> Option<Operation> {
        if self.entries.is_empty() {
            return None;
        }

        let inverse_kind = match self.operation_kind {
            OperationKind::Copy => OperationKind::Delete,
            OperationKind::Move => OperationKind::Move, // Move back
            OperationKind::Trash => OperationKind::Move, // Restore from trash
            OperationKind::Delete => return None,       // Cannot undo permanent delete
            OperationKind::Mkdir => OperationKind::Delete,
            OperationKind::Rename => OperationKind::Rename, // Rename back
            OperationKind::RenameMany => OperationKind::RenameMany, // Rename all back
            OperationKind::Symlink => OperationKind::Delete,
            OperationKind::Hardlink => OperationKind::Delete,
        };

        let sources: Vec<PathBuf> = self
            .entries
            .iter()
            .map(|e| {
                match self.operation_kind {
                    OperationKind::Copy => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::Move => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::Trash => e
                        .metadata
                        .trash_path
                        .clone()
                        .unwrap_or(e.destination.clone().unwrap_or(e.source.clone())),
                    OperationKind::Mkdir => e.source.clone(),
                    OperationKind::Rename => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::RenameMany => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::Symlink => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::Hardlink => e.destination.clone().unwrap_or(e.source.clone()),
                    OperationKind::Delete => PathBuf::new(), // Won't be used
                }
            })
            .collect();

        let destination = match self.operation_kind {
            OperationKind::Move | OperationKind::Rename => Some(self.entries[0].source.clone()),
            OperationKind::Trash => Some(self.entries[0].source.clone()),
            _ => None,
        };

        Some(Operation {
            id: Uuid::new_v4(),
            kind: inverse_kind,
            state: OperationState::Pending,
            sources,
            destination,
            progress: OperationProgress::default(),
            error: None,
            created_at: OffsetDateTime::now_utc(),
            started_at: None,
            completed_at: None,
            conflict_info: None,
            journal: None,
        })
    }
}

/// Channel for operation progress updates
pub type ProgressSender = Sender<OperationProgress>;
pub type ProgressReceiver = Receiver<OperationProgress>;

/// Channel for conflict resolution
pub type ConflictSender = Sender<ConflictResolution>;
pub type ConflictReceiver = Receiver<ConflictResolution>;

/// Conflict resolver trait
pub trait ConflictResolver: Send + Sync {
    fn resolve(&self, conflict: &ConflictInfo) -> ConflictResolution;
}

/// Default conflict resolver (interactive - would be implemented by UI)
pub struct InteractiveConflictResolver;

impl ConflictResolver for InteractiveConflictResolver {
    fn resolve(&self, _conflict: &ConflictInfo) -> ConflictResolution {
        // This would be implemented by the UI layer
        // For now, default to skip
        ConflictResolution {
            action: ConflictAction::Skip,
            new_name: None,
        }
    }
}

/// Automatic conflict resolver with a default policy
pub struct AutoConflictResolver {
    pub default_action: ConflictAction,
}

impl AutoConflictResolver {
    pub fn new(default_action: ConflictAction) -> Self {
        Self { default_action }
    }
}

impl ConflictResolver for AutoConflictResolver {
    fn resolve(&self, _conflict: &ConflictInfo) -> ConflictResolution {
        ConflictResolution {
            action: self.default_action,
            new_name: None,
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut size = bytes as f64;
    let mut unit_idx = 0;
    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }
    if unit_idx == 0 {
        format!("{} {}", bytes, UNITS[unit_idx])
    } else {
        format!("{:.1} {}", size, UNITS[unit_idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_operation_creation() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.txt");
        std::fs::write(&file, "content").unwrap();

        let op = Operation::copy(vec![file.clone()], dir.path().join("dest"));
        assert_eq!(op.kind, OperationKind::Copy);
        assert_eq!(op.state, OperationState::Pending);
        assert_eq!(op.sources.len(), 1);
        assert!(op.destination.is_some());
    }

    #[test]
    fn test_operation_progress() {
        let mut progress = OperationProgress {
            total_bytes: 1000,
            completed_bytes: 500,
            ..Default::default()
        };
        assert_eq!(progress.percent(), 50.0);

        progress.completed_bytes = 1000;
        assert_eq!(progress.percent(), 100.0);
    }

    #[test]
    fn test_journal_inverse() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("source.txt");
        let dst = dir.path().join("dest.txt");
        std::fs::write(&src, "content").unwrap();

        let mut journal = Journal::new(Uuid::new_v4(), OperationKind::Move);
        journal.add_entry(JournalEntry {
            operation_kind: OperationKind::Move,
            source: src.clone(),
            destination: Some(dst.clone()),
            timestamp: OffsetDateTime::now_utc(),
            metadata: JournalMetadata {
                source_size: 7,
                source_modified: OffsetDateTime::now_utc(),
                dest_existed: false,
                dest_size: None,
                dest_modified: None,
                was_trash: false,
                trash_path: None,
            },
        });

        let inverse = journal.inverse_operation().unwrap();
        assert_eq!(inverse.kind, OperationKind::Move);
        assert_eq!(inverse.sources[0], dst);
        assert_eq!(inverse.destination, Some(src));
    }

    #[test]
    fn test_cannot_undo_delete() {
        let journal = Journal::new(Uuid::new_v4(), OperationKind::Delete);
        assert!(journal.inverse_operation().is_none());
    }
}

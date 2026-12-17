//! Core data models for Tlacuache TUI

use serde::{Deserialize, Serialize};
use std::os::unix::fs::FileTypeExt;
use time::OffsetDateTime;
use uuid::Uuid;

/// Represents a file or directory entry with metadata
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    /// Unique identifier for this entry
    pub id: Uuid,
    /// File name (without path)
    pub name: String,
    /// Full path to the file
    pub path: String,
    /// File size in bytes
    pub size: u64,
    /// Last modification time
    pub modified: OffsetDateTime,
    /// Creation time (if available)
    pub created: Option<OffsetDateTime>,
    /// File type
    pub file_type: FileType,
    /// Whether the file is hidden
    pub is_hidden: bool,
    /// MIME type (if detected)
    pub mime_type: Option<String>,
    /// File permissions (Unix mode)
    pub mode: Option<u32>,
    /// Owner user name
    pub owner: Option<String>,
    /// Owner group name
    pub group: Option<String>,
    /// Inode number (Unix)
    pub inode: Option<u64>,
}

/// File type classification
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum FileType {
    /// Regular file
    File,
    /// Directory
    Directory,
    /// Symbolic link
    Symlink,
    /// Block device
    BlockDevice,
    /// Character device
    CharDevice,
    /// FIFO/pipe
    Fifo,
    /// Socket
    Socket,
    /// Unknown type
    Unknown,
}

impl FileType {
    /// Get the icon/glyph for this file type
    pub fn icon(&self) -> &'static str {
        match self {
            FileType::Directory => "",
            FileType::File => "",
            FileType::Symlink => "",
            FileType::BlockDevice => "",
            FileType::CharDevice => "",
            FileType::Fifo => "",
            FileType::Socket => "",
            FileType::Unknown => "",
        }
    }

    /// Check if this is a directory
    pub fn is_dir(&self) -> bool {
        matches!(self, FileType::Directory)
    }

    /// Check if this is a regular file
    pub fn is_file(&self) -> bool {
        matches!(self, FileType::File)
    }

    /// Convert from std::fs::FileType
    pub fn from_file_type(ft: std::fs::FileType) -> Self {
        if ft.is_file() {
            FileType::File
        } else if ft.is_dir() {
            FileType::Directory
        } else if ft.is_symlink() {
            FileType::Symlink
        } else if ft.is_block_device() {
            FileType::BlockDevice
        } else if ft.is_char_device() {
            FileType::CharDevice
        } else if ft.is_fifo() {
            FileType::Fifo
        } else if ft.is_socket() {
            FileType::Socket
        } else {
            FileType::Unknown
        }
    }
}

impl std::fmt::Display for FileType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self)
    }
}

impl FileEntry {
    /// Create a new file entry
    pub fn new(name: String, path: String, file_type: FileType) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            path,
            size: 0,
            modified: OffsetDateTime::now_utc(),
            created: None,
            file_type,
            is_hidden: false,
            mime_type: None,
            mode: None,
            owner: None,
            group: None,
            inode: None,
        }
    }

    /// Entry for `path` from its (not followed) metadata; symlinks to
    /// directories count as directories for sorting and navigation
    pub fn from_metadata(
        name: String,
        path: &std::path::Path,
        metadata: &std::fs::Metadata,
    ) -> Self {
        let file_type = FileType::from_file_type(metadata.file_type());
        let is_dir_link = file_type == FileType::Symlink && path.is_dir();
        Self {
            id: Uuid::new_v4(),
            is_hidden: path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.')),
            name,
            path: path.to_string_lossy().to_string(),
            size: if file_type == FileType::File {
                metadata.len()
            } else {
                0
            },
            modified: OffsetDateTime::from(
                metadata
                    .modified()
                    .unwrap_or_else(|_| std::time::SystemTime::now()),
            ),
            created: metadata.created().ok().map(OffsetDateTime::from),
            file_type: if is_dir_link {
                FileType::Directory
            } else {
                file_type
            },
            mime_type: None,
            mode: None,
            owner: None,
            group: None,
            inode: None,
        }
    }

    /// Get the file extension (if any)
    pub fn extension(&self) -> Option<&str> {
        if self.file_type.is_dir() {
            return None;
        }
        std::path::Path::new(&self.name)
            .extension()
            .and_then(|s| s.to_str())
    }

    /// Check if this entry matches a filter string (case-insensitive substring)
    pub fn matches_filter(&self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let filter_lower = filter.to_lowercase();
        self.name.to_lowercase().contains(&filter_lower)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_entry_creation() {
        let entry = FileEntry::new(
            "test.txt".to_string(),
            "/home/user/test.txt".to_string(),
            FileType::File,
        );
        assert_eq!(entry.name, "test.txt");
        assert_eq!(entry.file_type, FileType::File);
        assert!(entry.extension() == Some("txt"));
    }

    #[test]
    fn test_file_type_icons() {
        assert_eq!(FileType::Directory.icon(), "");
        assert_eq!(FileType::File.icon(), "");
    }

    #[test]
    fn test_matches_filter() {
        let entry = FileEntry::new(
            "test.txt".to_string(),
            "/home/user/test.txt".to_string(),
            FileType::File,
        );
        assert!(entry.matches_filter("test"));
        assert!(entry.matches_filter("TEST"));
        assert!(entry.matches_filter("txt"));
        assert!(!entry.matches_filter("pdf"));
    }
}

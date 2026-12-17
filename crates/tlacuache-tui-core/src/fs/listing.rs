//! Async directory listing with Gio or std::fs fallback

use crate::entry::{FileEntry, FileType};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use tokio::task;
use walkdir::WalkDir;

#[cfg(feature = "gio")]
use gio::prelude::*;

/// Directory listing result
#[derive(Debug, Clone)]
pub struct DirectoryListing {
    pub entries: Vec<FileEntry>,
    pub path: PathBuf,
    pub total_count: usize,
    pub truncated: bool,
}

/// Options for directory listing
#[derive(Debug, Clone, Default)]
pub struct ListingOptions {
    pub show_hidden: bool,
    pub max_entries: Option<usize>,
    pub follow_symlinks: bool,
}

/// Async directory listing using std::fs (fallback)
pub async fn list_directory_std(path: &Path, options: ListingOptions) -> Result<DirectoryListing> {
    let path = path.to_path_buf();
    let options = options.clone();

    task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let max_entries = options.max_entries.unwrap_or(usize::MAX);
        let mut truncated = false;

        let read_dir = std::fs::read_dir(&path)
            .with_context(|| format!("Failed to read directory: {}", path.display()))?;

        for entry in read_dir {
            if entries.len() >= max_entries {
                truncated = true;
                break;
            }

            let entry = entry?;
            let path = entry.path();

            if !options.show_hidden
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && name.starts_with('.')
            {
                continue;
            }

            if let Ok(file_entry) = file_entry_from_path(&path) {
                entries.push(file_entry);
            }
        }

        let total_count = entries.len();
        Ok(DirectoryListing {
            entries,
            path,
            total_count,
            truncated,
        })
    })
    .await
    .context("Blocking task panicked")?
}

/// Create FileEntry from std::fs metadata
fn file_entry_from_path(path: &Path) -> Result<FileEntry> {
    let metadata = path.metadata()?;
    let file_type = FileType::from_file_type(metadata.file_type());
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    let modified = metadata
        .modified()
        .ok()
        .map(OffsetDateTime::from)
        .unwrap_or_else(OffsetDateTime::now_utc);
    let created = metadata.created().ok().map(OffsetDateTime::from);

    let size = if file_type == FileType::File {
        metadata.len()
    } else {
        0
    };

    let is_hidden = name.starts_with('.');
    let _readonly = metadata.permissions().readonly();

    let mode = {
        use std::os::unix::fs::MetadataExt;
        Some(metadata.mode())
    };

    let inode = {
        use std::os::unix::fs::MetadataExt;
        Some(metadata.ino())
    };

    Ok(FileEntry {
        id: uuid::Uuid::new_v4(),
        name,
        path: path.to_string_lossy().to_string(),
        size,
        modified,
        created,
        file_type,
        is_hidden,
        mime_type: None,
        mode,
        owner: None,
        group: None,
        inode,
    })
}

/// Async directory listing using Gio (when available)
#[cfg(feature = "gio")]
pub async fn list_directory_gio(path: &Path, options: ListingOptions) -> Result<DirectoryListing> {
    use gio::File;
    use glib::MainContext;

    let path = path.to_path_buf();
    let options = options.clone();

    task::spawn_blocking(move || {
        let file = File::for_path(&path);
        let enumerator = file
            .enumerate_children(
                "standard::*,time::modified,time::created,unix::mode,owner::user,standard::content-type,standard::is-hidden,standard::size",
                gio::FileQueryInfoFlags::NONE,
                gio::Cancellable::NONE,
            )
            .context("Failed to create file enumerator")?;

        let mut entries = Vec::new();
        let max_entries = options.max_entries.unwrap_or(usize::MAX);
        let mut truncated = false;

        loop {
            if entries.len() >= max_entries {
                truncated = true;
                break;
            }

            let info = match enumerator.next_file(gio::Cancellable::NONE) {
                Ok(Some(info)) => info,
                Ok(None) => break,
                Err(e) => {
                    tracing::warn!("Error enumerating file: {}", e);
                    continue;
                }
            };

            let name = info.name().to_string();

            if !options.show_hidden && name.starts_with('.') {
                continue;
            }

            let child = file.resolve_relative_path(&name);
            let file_entry = file_entry_from_gio_info(&child, &info, name)?;

            entries.push(file_entry);
        }

        let total_count = entries.len();
        Ok(DirectoryListing {
            entries,
            path,
            total_count,
            truncated,
        })
    })
    .await
    .context("Blocking task panicked")?
}

/// Create FileEntry from Gio FileInfo
#[cfg(feature = "gio")]
fn file_entry_from_gio_info(
    file: &gio::File,
    info: &gio::FileInfo,
    name: String,
) -> Result<FileEntry> {
    let path = file
        .get_path()
        .context("Failed to get file path")?
        .to_path_buf();

    let file_type = match info.file_type() {
        gio::FileType::Regular => FileType::File,
        gio::FileType::Directory => FileType::Directory,
        gio::FileType::SymbolicLink => FileType::Symlink,
        gio::FileType::BlockDevice => FileType::BlockDevice,
        gio::FileType::CharacterDevice => FileType::CharDevice,
        gio::FileType::Fifo => FileType::Fifo,
        gio::FileType::Socket => FileType::Socket,
        _ => FileType::Unknown,
    };

    let size = if file_type == FileType::File {
        info.size()
    } else {
        0
    };

    let modified = info
        .modification_date_time()
        .map(|dt| OffsetDateTime::from_unix_timestamp(dt.to_unix()))
        .unwrap_or_else(|| OffsetDateTime::now_utc());

    let created = info
        .creation_date_time()
        .map(|dt| OffsetDateTime::from_unix_timestamp(dt.to_unix()));

    let is_hidden = info.is_hidden();
    let readonly = !info.attribute_boolean("access::can-write").unwrap_or(true);

    let mime_type = info.content_type().map(|s| s.to_string());

    let mode = info.attribute_uint32("unix::mode").ok();
    let inode = info.attribute_uint64("unix::inode").ok();

    let owner = info.attribute_string("owner::user").map(|s| s.to_string());

    Ok(FileEntry {
        id: uuid::Uuid::new_v4(),
        name,
        path: path.to_string_lossy().to_string(),
        size,
        modified,
        created,
        file_type,
        is_hidden,
        mime_type,
        mode,
        owner,
        group: None,
        inode,
    })
}

/// Unified directory listing function (uses Gio if available, otherwise std::fs)
pub async fn list_directory(path: &Path, options: ListingOptions) -> Result<DirectoryListing> {
    #[cfg(feature = "gio")]
    {
        if gio::is_initialized() {
            return list_directory_gio(path, options).await;
        }
    }

    list_directory_std(path, options).await
}

/// Recursive directory listing (for search, size calculation, etc.)
pub async fn list_directory_recursive(
    path: &Path,
    options: ListingOptions,
) -> Result<Vec<FileEntry>> {
    let path = path.to_path_buf();
    let options = options.clone();

    task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let max_entries = options.max_entries.unwrap_or(usize::MAX);

        let walker = WalkDir::new(&path)
            .follow_links(options.follow_symlinks)
            .into_iter();

        for entry in walker.filter_map(|e| e.ok()) {
            if entries.len() >= max_entries {
                break;
            }

            let entry_path = entry.path();

            if !options.show_hidden
                && let Some(name) = entry_path.file_name().and_then(|n| n.to_str())
                && name.starts_with('.')
            {
                continue;
            }

            if let Ok(file_entry) = file_entry_from_path(entry_path) {
                entries.push(file_entry);
            }
        }

        Ok(entries)
    })
    .await
    .context("Blocking task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_list_directory_basic() {
        let dir = tempdir().unwrap();
        let file1 = dir.path().join("file1.txt");
        let file2 = dir.path().join("file2.txt");
        std::fs::write(&file1, "content1").unwrap();
        std::fs::write(&file2, "content2").unwrap();

        let listing = list_directory(dir.path(), ListingOptions::default())
            .await
            .unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert_eq!(listing.path, dir.path());
    }

    #[tokio::test]
    async fn test_list_directory_hidden() {
        let dir = tempdir().unwrap();
        let visible = dir.path().join("visible.txt");
        let hidden = dir.path().join(".hidden");
        std::fs::write(&visible, "").unwrap();
        std::fs::write(&hidden, "").unwrap();

        let listing = list_directory(dir.path(), ListingOptions::default())
            .await
            .unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].name, "visible.txt");

        let listing = list_directory(
            dir.path(),
            ListingOptions {
                show_hidden: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(listing.entries.len(), 2);
    }

    #[tokio::test]
    async fn test_list_directory_subdir() {
        let dir = tempdir().unwrap();
        let subdir = dir.path().join("subdir");
        std::fs::create_dir(&subdir).unwrap();
        let file = subdir.join("file.txt");
        std::fs::write(&file, "").unwrap();

        let listing = list_directory(dir.path(), ListingOptions::default())
            .await
            .unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert!(listing.entries[0].file_type == FileType::Directory);
    }
}

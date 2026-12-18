//! Natural sorting and directory-first ordering. The name order is the
//! GUI's (`tlacuache_core::sort::natural_cmp`): accents sort with their base
//! letter and ñ between n and o.

use tlacuache_core::sort::natural_cmp;

use super::entry::FileEntry;

/// Sort files with natural ordering and directories first
pub fn sort_entries(entries: &mut [FileEntry], ascending: bool) {
    entries.sort_by(|a, b| {
        // Directories first
        let a_is_dir = a.file_type.is_dir();
        let b_is_dir = b.file_type.is_dir();

        match (a_is_dir, b_is_dir) {
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            _ => {}
        }

        // Natural string comparison
        let cmp = natural_cmp(&a.name, &b.name);
        if ascending { cmp } else { cmp.reverse() }
    });
}

/// Sort order direction
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

/// Sort criteria
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
    Created,
    Extension,
    Type,
}

impl SortBy {
    /// Get display name for UI
    pub fn display_name(&self) -> &'static str {
        match self {
            SortBy::Name => "Name",
            SortBy::Size => "Size",
            SortBy::Modified => "Modified",
            SortBy::Created => "Created",
            SortBy::Extension => "Extension",
            SortBy::Type => "Type",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{FileEntry, FileType};
    use time::OffsetDateTime;
    use uuid::Uuid;

    fn make_entry(name: &str, file_type: FileType) -> FileEntry {
        FileEntry {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: format!("/tmp/{}", name),
            size: 100,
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

    #[test]
    fn test_directories_first() {
        let mut entries = vec![
            make_entry("zebra.txt", FileType::File),
            make_entry("alpha.txt", FileType::File),
            make_entry("dir1", FileType::Directory),
            make_entry("dir0", FileType::Directory),
        ];
        sort_entries(&mut entries, true);
        assert_eq!(entries[0].name, "dir0");
        assert_eq!(entries[1].name, "dir1");
        assert_eq!(entries[2].name, "alpha.txt");
        assert_eq!(entries[3].name, "zebra.txt");
    }

    #[test]
    fn test_natural_sort() {
        let mut entries = vec![
            make_entry("file10.txt", FileType::File),
            make_entry("file2.txt", FileType::File),
            make_entry("file1.txt", FileType::File),
        ];
        sort_entries(&mut entries, true);
        assert_eq!(entries[0].name, "file1.txt");
        assert_eq!(entries[1].name, "file2.txt");
        assert_eq!(entries[2].name, "file10.txt");
    }

    /// Same order as the GUI: accents with their base letter, ñ between n
    /// and o, case ignored
    #[test]
    fn test_spanish_order_matches_the_gui() {
        let mut entries: Vec<FileEntry> = ["zeta", "Árbol", "ñu", "Nube", "oso"]
            .iter()
            .map(|n| make_entry(n, FileType::File))
            .collect();
        sort_entries(&mut entries, true);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Árbol", "Nube", "ñu", "oso", "zeta"]);
    }

    #[test]
    fn test_descending() {
        let mut entries = vec![
            make_entry("a.txt", FileType::File),
            make_entry("b.txt", FileType::File),
        ];
        sort_entries(&mut entries, false);
        assert_eq!(entries[0].name, "b.txt");
        assert_eq!(entries[1].name, "a.txt");
    }
}

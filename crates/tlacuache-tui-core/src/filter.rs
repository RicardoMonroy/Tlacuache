//! Quick filter (substring, case-insensitive, accent-insensitive)

use super::entry::FileEntry;

/// Filter entries by a query string
pub fn filter_entries(entries: &[FileEntry], query: &str) -> Vec<FileEntry> {
    if query.is_empty() {
        return entries.to_vec();
    }

    let query_normalized = normalize_string(query);
    entries
        .iter()
        .filter(|entry| {
            let name_normalized = normalize_string(&entry.name);
            name_normalized.contains(&query_normalized)
        })
        .cloned()
        .collect()
}

/// Normalize string for comparison (lowercase, remove accents)
pub(crate) fn normalize_string(s: &str) -> String {
    s.to_lowercase().chars().map(strip_accent).collect()
}

/// Map common accented Latin letters (already lowercased) to their base letter
fn strip_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{FileEntry, FileType};
    use time::OffsetDateTime;
    use uuid::Uuid;

    fn make_entry(name: &str) -> FileEntry {
        FileEntry {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: format!("/tmp/{}", name),
            size: 100,
            modified: OffsetDateTime::now_utc(),
            created: None,
            file_type: FileType::File,
            is_hidden: false,
            mime_type: None,
            mode: None,
            owner: None,
            group: None,
            inode: None,
        }
    }

    #[test]
    fn test_empty_query() {
        let entries = vec![make_entry("a.txt"), make_entry("b.txt")];
        let filtered = filter_entries(&entries, "");
        assert_eq!(filtered.len(), 2);
    }

    #[test]
    fn test_case_insensitive() {
        let entries = vec![make_entry("Test.txt"), make_entry("OTHER.txt")];
        let filtered = filter_entries(&entries, "test");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Test.txt");
    }

    #[test]
    fn test_accent_insensitive() {
        let entries = vec![
            make_entry("Música"),
            make_entry("Vídeos"),
            make_entry("año.txt"),
        ];
        assert_eq!(filter_entries(&entries, "musica")[0].name, "Música");
        assert_eq!(filter_entries(&entries, "VIDEO")[0].name, "Vídeos");
        assert_eq!(filter_entries(&entries, "ano")[0].name, "año.txt");
        assert_eq!(filter_entries(&entries, "mús").len(), 1);
    }

    #[test]
    fn test_substring() {
        let entries = vec![make_entry("document.pdf"), make_entry("image.png")];
        let filtered = filter_entries(&entries, "doc");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "document.pdf");
    }
}

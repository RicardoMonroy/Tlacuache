//! Recursive search by name or by content, on a background thread
//!
//! The walk never follows symbolic links nor crosses into other file
//! systems; hidden entries are skipped (and not descended) unless shown.
//! Matching is substring, case- and accent-insensitive, like the quick filter.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use walkdir::WalkDir;

use crate::entry::FileEntry;
use crate::filter::normalize_string;
use crate::preview::text::{looks_binary, sanitize_line};

/// Most results kept by a search
pub const MAX_RESULTS: usize = 5000;
/// Larger files are skipped by a content search
pub const MAX_CONTENT_BYTES: u64 = 4 * 1024 * 1024;
/// Characters kept of a matching line
const MAX_LINE_CHARS: usize = 200;
/// Results are sent when a batch is this big or this old
const BATCH_SIZE: usize = 200;
const BATCH_INTERVAL: Duration = Duration::from_millis(100);

/// What a search compares with the query
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    /// Entry names (files and folders)
    Name,
    /// Lines of text files
    Content,
}

/// Parameters of a search
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// Folder the walk starts from
    pub root: PathBuf,
    pub query: String,
    pub mode: SearchMode,
    pub show_hidden: bool,
    pub max_results: usize,
    pub max_file_bytes: u64,
}

impl SearchOptions {
    /// Options with the default limits
    pub fn new(root: PathBuf, query: String, mode: SearchMode, show_hidden: bool) -> Self {
        Self {
            root,
            query,
            mode,
            show_hidden,
            max_results: MAX_RESULTS,
            max_file_bytes: MAX_CONTENT_BYTES,
        }
    }
}

/// One match: an entry named by its path relative to the root (`path` is
/// absolute) and, for content searches, the first matching line
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub entry: FileEntry,
    /// Line number (from 1) and sanitized text
    pub line: Option<(usize, String)>,
}

/// Messages from a running search
#[derive(Debug, Clone)]
pub enum SearchEvent {
    Hits(Vec<SearchHit>),
    /// The walk ended; `truncated` if it stopped at the result limit
    Done {
        truncated: bool,
        cancelled: bool,
    },
}

/// Walk `options.root`, passing the matches to `emit` in batches, until done
/// or `cancel` is set. Returns true if it stopped at the result limit.
pub fn run_search(
    options: &SearchOptions,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Vec<SearchHit>),
) -> bool {
    let query = normalize_string(&options.query);
    let show_hidden = options.show_hidden;
    // The root itself is below min_depth, so the hidden filter never skips it
    let walker = WalkDir::new(&options.root)
        .min_depth(1)
        .follow_links(false)
        .same_file_system(true)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(move |e| show_hidden || !e.file_name().to_string_lossy().starts_with('.'));

    let mut batch = Vec::new();
    let mut found = 0;
    let mut last_sent = Instant::now();
    let mut truncated = false;
    // Unreadable folders and entries are skipped
    for entry in walker.flatten() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let line = match options.mode {
            SearchMode::Name => normalize_string(&entry.file_name().to_string_lossy())
                .contains(&query)
                .then_some(None),
            SearchMode::Content if entry.file_type().is_file() => {
                first_matching_line(entry.path(), &query, options.max_file_bytes).map(Some)
            }
            SearchMode::Content => None,
        };
        if let Some(line) = line {
            if found == options.max_results {
                truncated = true;
                break;
            }
            if let Ok(metadata) = entry.metadata() {
                found += 1;
                let name = entry
                    .path()
                    .strip_prefix(&options.root)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .to_string();
                batch.push(SearchHit {
                    entry: FileEntry::from_metadata(name, entry.path(), &metadata),
                    line,
                });
            }
        }
        if !batch.is_empty() && (batch.len() >= BATCH_SIZE || last_sent.elapsed() >= BATCH_INTERVAL)
        {
            emit(std::mem::take(&mut batch));
            last_sent = Instant::now();
        }
    }
    if !batch.is_empty() {
        emit(batch);
    }
    truncated
}

/// First line of a text file containing `query` (already normalized).
/// Binary, unreadable and too large files never match.
fn first_matching_line(path: &Path, query: &str, max_bytes: u64) -> Option<(usize, String)> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > max_bytes {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max_bytes).read_to_end(&mut bytes).ok()?;
    if looks_binary(&bytes) {
        return None;
    }
    String::from_utf8_lossy(&bytes)
        .lines()
        .enumerate()
        .find(|(_, line)| normalize_string(line).contains(query))
        .map(|(i, line)| {
            (
                i + 1,
                sanitize_line(line)
                    .trim()
                    .chars()
                    .take(MAX_LINE_CHARS)
                    .collect(),
            )
        })
}

/// A search running on its own thread; dropping it cancels the search
pub struct SearchHandle {
    events: mpsc::Receiver<SearchEvent>,
    cancel: Arc<AtomicBool>,
}

impl SearchHandle {
    pub fn spawn(options: SearchOptions) -> Self {
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            let truncated = run_search(&options, &flag, |hits| {
                let _ = tx.send(SearchEvent::Hits(hits));
            });
            let _ = tx.send(SearchEvent::Done {
                truncated,
                cancelled: flag.load(Ordering::Relaxed),
            });
        });
        Self { events, cancel }
    }

    /// Ask the walk to stop; a `Done` event follows
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Events received so far, without waiting
    pub fn poll(&self) -> Vec<SearchEvent> {
        self.events.try_iter().collect()
    }
}

impl Drop for SearchHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn search(
        root: &Path,
        query: &str,
        mode: SearchMode,
        show_hidden: bool,
    ) -> (Vec<SearchHit>, bool) {
        let options = SearchOptions::new(root.to_path_buf(), query.to_string(), mode, show_hidden);
        let mut hits = Vec::new();
        let truncated = run_search(&options, &AtomicBool::new(false), |batch| {
            hits.extend(batch)
        });
        (hits, truncated)
    }

    fn names(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|h| h.entry.name.as_str()).collect()
    }

    #[test]
    fn test_name_ignores_case_and_accents_and_hidden() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Música/rock")).unwrap();
        fs::create_dir_all(dir.path().join(".oculta")).unwrap();
        fs::write(dir.path().join("Música/rock/canción MUSICAL.txt"), "").unwrap();
        fs::write(dir.path().join(".oculta/musica.txt"), "").unwrap();
        fs::write(dir.path().join(".música"), "").unwrap();
        fs::write(dir.path().join("otro.txt"), "").unwrap();

        let (hits, truncated) = search(dir.path(), "MUSICA", SearchMode::Name, false);
        assert!(!truncated);
        assert_eq!(names(&hits), ["Música", "Música/rock/canción MUSICAL.txt"]);
        assert!(hits[0].entry.file_type.is_dir());
        assert_eq!(
            hits[1].entry.path,
            dir.path()
                .join("Música/rock/canción MUSICAL.txt")
                .to_string_lossy()
        );

        let (hits, _) = search(dir.path(), "música", SearchMode::Name, true);
        assert_eq!(
            names(&hits),
            [
                ".música",
                ".oculta/musica.txt",
                "Música",
                "Música/rock/canción MUSICAL.txt"
            ]
        );

        // A hidden root is still searched
        let (hits, _) = search(
            &dir.path().join(".oculta"),
            "musica",
            SearchMode::Name,
            false,
        );
        assert_eq!(names(&hits), ["musica.txt"]);
    }

    #[test]
    fn test_content_first_line_skips_binary_and_large_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("a.txt"),
            "uno\n\tla Canción\x1b[31m\ncanción otra vez\n",
        )
        .unwrap();
        fs::write(dir.path().join("b.bin"), b"cancion\0\x01\x02").unwrap();
        fs::write(dir.path().join("c.txt"), "nada").unwrap();
        fs::write(
            dir.path().join("grande.txt"),
            format!("cancion\n{}", "x".repeat(100)),
        )
        .unwrap();

        let mut options = SearchOptions::new(
            dir.path().to_path_buf(),
            "CANCION".into(),
            SearchMode::Content,
            false,
        );
        options.max_file_bytes = 64; // grande.txt has 108 bytes
        let mut hits = Vec::new();
        run_search(&options, &AtomicBool::new(false), |batch| {
            hits.extend(batch)
        });
        assert_eq!(names(&hits), ["a.txt"]);
        // Control characters are replaced
        assert_eq!(
            hits[0].line,
            Some((2, "la Canción\u{fffd}[31m".to_string()))
        );

        let (hits, _) = search(dir.path(), "cancion", SearchMode::Content, false);
        assert_eq!(names(&hits), ["a.txt", "grande.txt"]);
    }

    #[test]
    fn test_result_limit_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..10 {
            fs::write(dir.path().join(format!("f{i}.txt")), "").unwrap();
        }
        let mut options = SearchOptions::new(
            dir.path().to_path_buf(),
            "f".into(),
            SearchMode::Name,
            false,
        );
        options.max_results = 4;
        let mut hits = Vec::new();
        assert!(run_search(&options, &AtomicBool::new(false), |batch| hits
            .extend(batch)));
        assert_eq!(hits.len(), 4);

        // Exactly at the limit is not truncated
        options.max_results = 10;
        assert!(!run_search(&options, &AtomicBool::new(false), |_| {}));

        let mut hits = Vec::new();
        run_search(&options, &AtomicBool::new(true), |batch| hits.extend(batch));
        assert!(hits.is_empty());
    }

    #[test]
    fn test_handle_reports_done_and_cancels() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("x.txt"), "").unwrap();
        let options = SearchOptions::new(
            dir.path().to_path_buf(),
            "x".into(),
            SearchMode::Name,
            false,
        );

        let handle = SearchHandle::spawn(options.clone());
        let mut events = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !events.iter().any(|e| matches!(e, SearchEvent::Done { .. }))
            && Instant::now() < deadline
        {
            events.extend(handle.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(&events[0], SearchEvent::Hits(h) if h.len() == 1));
        assert!(matches!(
            events[1],
            SearchEvent::Done {
                truncated: false,
                cancelled: false
            }
        ));
    }

    #[test]
    fn test_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secreto.txt"), "secreto").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("enlace")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("secreto.txt"),
            dir.path().join("archivo"),
        )
        .unwrap();
        // A loop back to the root
        std::os::unix::fs::symlink(dir.path(), dir.path().join("bucle")).unwrap();

        let (hits, _) = search(dir.path(), "secreto", SearchMode::Name, false);
        assert!(hits.is_empty());
        let (hits, _) = search(dir.path(), "secreto", SearchMode::Content, false);
        assert!(hits.is_empty());
        // The link itself can match by name, and opens as a folder
        let (hits, _) = search(dir.path(), "enlace", SearchMode::Name, false);
        assert_eq!(names(&hits), ["enlace"]);
        assert!(hits[0].entry.file_type.is_dir());
    }
}

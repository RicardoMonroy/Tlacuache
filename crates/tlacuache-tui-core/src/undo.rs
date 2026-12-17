//! Undo for file operations: what a finished operation needs to be reverted,
//! and how to revert it without overwriting anything

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::bulk_rename::{self, Plan, PlanItem};

/// One revertible operation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoStep {
    /// Renames `(from, to)`: one for F2, several for a bulk rename
    Renamed(Vec<(PathBuf, PathBuf)>),
    /// New entries (copies, new folders and files): undone by trashing them
    Created(Vec<PathBuf>),
    /// Moves `(original, current)`
    Moved(Vec<(PathBuf, PathBuf)>),
    /// Originals sent to the trash
    Trashed(Vec<PathBuf>),
}

impl UndoStep {
    /// What undoing this does, for the status bar
    pub fn describe(&self) -> String {
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        let what = |n: usize, one: String| {
            if n == 1 {
                format!("«{}»", one)
            } else {
                format!("{} elementos", n)
            }
        };
        match self {
            UndoStep::Renamed(pairs) => match pairs.as_slice() {
                [(from, to)] => format!("renombrar «{}» → «{}»", name(to), name(from)),
                _ => format!("renombrado de {} elementos", pairs.len()),
            },
            UndoStep::Created(paths) => {
                format!(
                    "creación de {} (a la papelera)",
                    what(
                        paths.len(),
                        name(paths.first().map(PathBuf::as_path).unwrap_or(Path::new("")))
                    )
                )
            }
            UndoStep::Moved(pairs) => format!(
                "mover {}",
                what(
                    pairs.len(),
                    name(
                        pairs
                            .first()
                            .map(|p| p.0.as_path())
                            .unwrap_or(Path::new(""))
                    )
                )
            ),
            UndoStep::Trashed(paths) => format!(
                "enviar {} a la papelera",
                what(
                    paths.len(),
                    name(paths.first().map(PathBuf::as_path).unwrap_or(Path::new("")))
                )
            ),
        }
    }
}

/// Result of an undo: how many items were reverted and what could not be
#[derive(Debug, Default, PartialEq, Eq)]
pub struct UndoReport {
    pub done: usize,
    pub problems: Vec<String>,
}

/// Revert `step`. `trash` sends a path to the trash and `trash_dirs` lists
/// the trash directories that may hold a given original (both injected so
/// tests never touch the user's trash).
pub fn undo(
    step: &UndoStep,
    trash: &dyn Fn(&Path) -> Result<(), String>,
    trash_dirs: &dyn Fn(&Path) -> Vec<(PathBuf, PathBuf)>,
) -> UndoReport {
    let mut report = UndoReport::default();
    let mut problem = |path: &Path, why: &str| report_problem(&mut report.problems, path, why);
    match step {
        UndoStep::Renamed(pairs) => {
            let plan = Plan {
                items: pairs
                    .iter()
                    .map(|(from, to)| PlanItem {
                        source: to.clone(),
                        name: file_name(to),
                        new_name: file_name(from),
                        problem: (!to.exists() && fs::symlink_metadata(to).is_err())
                            .then(|| "ya no existe".to_string()),
                    })
                    .collect(),
                error: None,
            };
            match bulk_rename::apply(&plan) {
                Ok(paths) => report.done = paths.len(),
                Err(e) => problem(
                    pairs
                        .first()
                        .map(|p| p.1.as_path())
                        .unwrap_or(Path::new("")),
                    &e,
                ),
            }
        }
        UndoStep::Created(paths) => {
            for path in paths {
                if fs::symlink_metadata(path).is_err() {
                    problem(path, "ya no existe");
                } else {
                    match trash(path) {
                        Ok(()) => report.done += 1,
                        Err(e) => problem(path, &e),
                    }
                }
            }
        }
        UndoStep::Moved(pairs) => {
            for (original, current) in pairs {
                if fs::symlink_metadata(original).is_ok() {
                    problem(original, "ya existe algo con ese nombre");
                } else if fs::symlink_metadata(current).is_err() {
                    problem(current, "ya no existe");
                } else {
                    match fs::rename(current, original) {
                        Ok(()) => report.done += 1,
                        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => problem(
                            current,
                            "está en otro sistema de archivos; muévelo de vuelta con F6",
                        ),
                        Err(e) => problem(current, &e.to_string()),
                    }
                }
            }
        }
        UndoStep::Trashed(originals) => {
            for original in originals {
                if fs::symlink_metadata(original).is_ok() {
                    problem(original, "ya existe algo con ese nombre");
                    continue;
                }
                match find_trashed(original, &trash_dirs(original)) {
                    Some((file, info)) => match fs::rename(&file, original) {
                        Ok(()) => {
                            let _ = fs::remove_file(info);
                            report.done += 1;
                        }
                        Err(e) => problem(original, &e.to_string()),
                    },
                    None => problem(original, "no está en la papelera"),
                }
            }
        }
    }
    report
}

fn report_problem(problems: &mut Vec<String>, path: &Path, why: &str) {
    problems.push(format!("{}: {}", path.display(), why));
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Trash directories that may hold `original`, each with the folder its
/// relative `Path=` entries are relative to: the home trash, then the
/// `$topdir/.Trash/$uid` and `$topdir/.Trash-$uid` of its mount point
pub fn trash_dirs_for(original: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(data) = dirs::data_dir() {
        dirs.push((data.join("Trash"), PathBuf::from("/")));
    }
    let uid = fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
    if let Some(top) = original.parent().and_then(mount_point) {
        dirs.push((top.join(".Trash").join(uid.to_string()), top.clone()));
        dirs.push((top.join(format!(".Trash-{}", uid)), top));
    }
    dirs
}

/// Highest ancestor of `path` on the same device
fn mount_point(path: &Path) -> Option<PathBuf> {
    let dev = fs::metadata(path).ok()?.dev();
    let mut top = path.to_path_buf();
    for ancestor in path.ancestors().skip(1) {
        if fs::metadata(ancestor).map(|m| m.dev()).ok() != Some(dev) {
            break;
        }
        top = ancestor.to_path_buf();
    }
    Some(top)
}

/// The most recently trashed copy of `original`: `(files/<name>, info/<name>.trashinfo)`
pub fn find_trashed(
    original: &Path,
    trash_dirs: &[(PathBuf, PathBuf)],
) -> Option<(PathBuf, PathBuf)> {
    let mut best: Option<(String, PathBuf, PathBuf)> = None;
    for (trash, relative_to) in trash_dirs {
        let Ok(entries) = fs::read_dir(trash.join("info")) else {
            continue;
        };
        for entry in entries.flatten() {
            let info = entry.path();
            let Some(name) = info
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".trashinfo"))
            else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&info) else {
                continue;
            };
            let Some((path, date)) = parse_trashinfo(&text) else {
                continue;
            };
            let path = relative_to.join(path);
            let file = trash.join("files").join(name);
            if path == original
                && fs::symlink_metadata(&file).is_ok()
                && best.as_ref().is_none_or(|b| date > b.0)
            {
                best = Some((date, file, info));
            }
        }
    }
    best.map(|(_, file, info)| (file, info))
}

/// `Path=` (percent-decoded) and `DeletionDate=` of a `.trashinfo`
pub fn parse_trashinfo(text: &str) -> Option<(PathBuf, String)> {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    let path = percent_decode(value("Path=")?)?;
    let date = value("DeletionDate=").unwrap_or_default().to_string();
    Some((path, date))
}

fn percent_decode(text: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::ops_runner::trash_freedesktop;

    fn no_trash(_: &Path) -> Result<(), String> {
        panic!("this step must not trash anything")
    }

    #[test]
    fn rename_back_including_swaps_and_never_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, c) = (
            dir.path().join("a"),
            dir.path().join("b"),
            dir.path().join("c"),
        );
        fs::write(&a, "B").unwrap();
        fs::write(&b, "A").unwrap();
        // The bulk rename swapped a↔b; undo swaps them back
        let step = UndoStep::Renamed(vec![(a.clone(), b.clone()), (b.clone(), a.clone())]);
        assert_eq!(undo(&step, &no_trash, &|_| vec![]).done, 2);
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");

        // c was renamed to a… but a new «c» appeared since: nothing is overwritten
        fs::write(&c, "nuevo").unwrap();
        let report = undo(
            &UndoStep::Renamed(vec![(c.clone(), a.clone())]),
            &no_trash,
            &|_| vec![],
        );
        assert_eq!(report.done, 0);
        assert_eq!(report.problems.len(), 1);
        assert_eq!(fs::read_to_string(&c).unwrap(), "nuevo");
    }

    #[test]
    fn created_entries_go_to_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let (copy, gone) = (dir.path().join("copia"), dir.path().join("borrada"));
        fs::write(&copy, "x").unwrap();
        let trashed = std::cell::RefCell::new(Vec::new());
        let trash = |p: &Path| {
            trashed.borrow_mut().push(p.to_path_buf());
            Ok(())
        };
        let report = undo(
            &UndoStep::Created(vec![copy.clone(), gone]),
            &trash,
            &|_| vec![],
        );
        assert_eq!((report.done, report.problems.len()), (1, 1));
        assert_eq!(*trashed.borrow(), [copy]);
    }

    #[test]
    fn moves_go_back_unless_the_original_place_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("dst")).unwrap();
        let (orig, now) = (dir.path().join("a.txt"), dir.path().join("dst/a.txt"));
        fs::write(&now, "x").unwrap();
        let step = UndoStep::Moved(vec![(orig.clone(), now.clone())]);
        assert_eq!(undo(&step, &no_trash, &|_| vec![]).done, 1);
        assert!(orig.exists() && !now.exists());

        fs::write(&now, "otra").unwrap();
        let report = undo(&step, &no_trash, &|_| vec![]);
        assert_eq!(report.problems.len(), 1);
        assert_eq!(fs::read_to_string(&orig).unwrap(), "x");
    }

    #[test]
    fn trashed_entries_are_restored_from_the_newest_trash_copy() {
        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join("Trash");
        let original = dir.path().join("con espacio ñ.txt");
        // Trashed twice: the second (newer) copy comes back
        fs::write(&original, "viejo").unwrap();
        trash_freedesktop(&original, &trash).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(&original, "nuevo").unwrap();
        trash_freedesktop(&original, &trash).unwrap();

        let dirs = vec![(trash.clone(), PathBuf::from("/"))];
        let report = undo(
            &UndoStep::Trashed(vec![original.clone()]),
            &no_trash,
            &|_| dirs.clone(),
        );
        assert_eq!(
            report,
            UndoReport {
                done: 1,
                problems: vec![]
            }
        );
        assert_eq!(fs::read_to_string(&original).unwrap(), "nuevo");
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 1);

        // Something new took its place: not restored, nothing overwritten
        let report = undo(
            &UndoStep::Trashed(vec![original.clone()]),
            &no_trash,
            &|_| dirs.clone(),
        );
        assert_eq!(report.problems.len(), 1);
        assert_eq!(fs::read_to_string(&original).unwrap(), "nuevo");
    }

    #[test]
    fn trashinfo_paths_are_decoded_and_may_be_relative() {
        let (path, date) = parse_trashinfo(
            "[Trash Info]\nPath=/a%20b/%C3%B1.txt\nDeletionDate=2026-10-22T10:00:00\n",
        )
        .unwrap();
        assert_eq!(
            (path, date.as_str()),
            (PathBuf::from("/a b/ñ.txt"), "2026-10-22T10:00:00")
        );

        let dir = tempfile::tempdir().unwrap();
        let trash = dir.path().join(".Trash-1000");
        fs::create_dir_all(trash.join("info")).unwrap();
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::write(trash.join("files/x"), "").unwrap();
        fs::write(
            trash.join("info/x.trashinfo"),
            "[Trash Info]\nPath=docs/x\nDeletionDate=2026-01-01T00:00:00\n",
        )
        .unwrap();
        let found = find_trashed(
            &dir.path().join("docs/x"),
            &[(trash.clone(), dir.path().to_path_buf())],
        );
        assert_eq!(
            found,
            Some((trash.join("files/x"), trash.join("info/x.trashinfo")))
        );
    }

    #[test]
    fn descriptions() {
        let step = UndoStep::Renamed(vec![(PathBuf::from("/d/a"), PathBuf::from("/d/b"))]);
        assert_eq!(step.describe(), "renombrar «b» → «a»");
        assert_eq!(
            UndoStep::Trashed(vec!["/x".into(), "/y".into()]).describe(),
            "enviar 2 elementos a la papelera"
        );
    }
}

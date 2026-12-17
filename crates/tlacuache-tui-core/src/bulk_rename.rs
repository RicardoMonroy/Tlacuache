//! Bulk rename: regex rule with captures and counters, conflict detection and
//! a two-phase apply (through temporary names) that is safe with swaps and chains

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::{Captures, Regex};

use crate::fs::ops_runner::validate_name;

/// One entry of a bulk rename plan
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub source: PathBuf,
    /// Current name
    pub name: String,
    pub new_name: String,
    /// Why this entry can't be renamed, if it can't
    pub problem: Option<String>,
}

impl PlanItem {
    pub fn unchanged(&self) -> bool {
        self.name == self.new_name
    }
}

/// Result of applying a rule to a list of entries
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub items: Vec<PlanItem>,
    /// Invalid regex, if it is
    pub error: Option<String>,
}

impl Plan {
    /// Number of entries with a problem (the whole list if the regex is invalid)
    pub fn conflicts(&self) -> usize {
        if self.error.is_some() {
            return self.items.len().max(1);
        }
        self.items.iter().filter(|i| i.problem.is_some()).count()
    }

    pub fn changes(&self) -> usize {
        self.items.iter().filter(|i| !i.unchanged()).count()
    }
}

/// Replace `{n}` / `{n:3}` with the 1-based counter, leaving `${n}` (a named capture) alone
fn expand_counters(replace: &str, counter: usize) -> String {
    let re = Regex::new(r"(\$?)\{n(?::(\d+))?\}").expect("valid counter regex");
    re.replace_all(replace, |c: &Captures| {
        if !c[1].is_empty() {
            return c[0].to_string();
        }
        let width = c.get(2).and_then(|w| w.as_str().parse().ok()).unwrap_or(0);
        format!("{:0width$}", counter, width = width)
    })
    .into_owned()
}

/// Compute the new names: `find` is a regex (empty = the whole name), every match is
/// replaced with `replace` (`$1`, `${name}`, `{n}`, `{n:3}`); counters follow `sources` order
pub fn plan(sources: &[PathBuf], find: &str, replace: &str) -> Plan {
    let name_of = |p: &PathBuf| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let regex = if find.is_empty() {
        Regex::new(r"^(?s:.*)$")
    } else {
        Regex::new(find)
    };
    let regex = match regex {
        Ok(r) => r,
        Err(e) => {
            let items = sources
                .iter()
                .map(|s| PlanItem {
                    source: s.clone(),
                    name: name_of(s),
                    new_name: name_of(s),
                    problem: None,
                })
                .collect();
            let text = e.to_string();
            let message = text.lines().last().unwrap_or_default().trim();
            let message = message.strip_prefix("error: ").unwrap_or(message);
            return Plan {
                items,
                error: Some(format!("regex no válida: {}", message)),
            };
        }
    };

    let mut items: Vec<PlanItem> = sources
        .iter()
        .enumerate()
        .map(|(i, source)| {
            let name = name_of(source);
            let template = expand_counters(replace, i + 1);
            let new_name = regex.replace_all(&name, template.as_str()).into_owned();
            let problem = validate_name(&new_name).err();
            PlanItem {
                source: source.clone(),
                name,
                new_name,
                problem,
            }
        })
        .collect();

    let target = |item: &PlanItem| item.source.with_file_name(&item.new_name);
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    for item in &items {
        *counts.entry(target(item)).or_default() += 1;
    }
    let batch: HashSet<&PathBuf> = sources.iter().collect();
    let problems: Vec<Option<String>> = items
        .iter()
        .map(|item| {
            if item.problem.is_some() {
                return item.problem.clone();
            }
            let dest = target(item);
            if counts[&dest] > 1 {
                Some("destino duplicado".to_string())
            } else if !item.unchanged()
                && !batch.contains(&dest)
                && fs::symlink_metadata(&dest).is_ok()
            {
                Some("ya existe".to_string())
            } else {
                None
            }
        })
        .collect();
    for (item, problem) in items.iter_mut().zip(problems) {
        item.problem = problem;
    }
    Plan { items, error: None }
}

/// Undo `done` renames (from, to) in reverse order; returns the ones that failed
fn revert(done: &[(PathBuf, PathBuf)]) -> Vec<String> {
    done.iter()
        .rev()
        .filter_map(|(from, to)| {
            fs::rename(to, from)
                .err()
                .map(|e| format!("{}: {}", to.display(), e))
        })
        .collect()
}

fn temp_name(dir: &Path) -> PathBuf {
    dir.join(format!(".tlacuache-rename-{}", uuid::Uuid::new_v4()))
}

/// Rename every changed entry of a conflict-free plan; returns the new paths in
/// order. Goes through unique temporary names first, so swaps and chains work;
/// on failure it reverts what it can and reports.
pub fn apply(plan: &Plan) -> Result<Vec<PathBuf>, String> {
    if plan.conflicts() > 0 {
        return Err(format!("hay {} conflictos", plan.conflicts()));
    }
    let changed: Vec<&PlanItem> = plan.items.iter().filter(|i| !i.unchanged()).collect();
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let fail = |done: &[(PathBuf, PathBuf)], what: String| {
        let failed = revert(done);
        if failed.is_empty() {
            format!("{}; no se renombró nada", what)
        } else {
            format!("{}; no se pudo revertir: {}", what, failed.join(", "))
        }
    };

    let mut temps = Vec::with_capacity(changed.len());
    for item in &changed {
        let temp = temp_name(item.source.parent().unwrap_or(Path::new(".")));
        if let Err(e) = fs::rename(&item.source, &temp) {
            return Err(fail(&done, format!("«{}»: {}", item.name, e)));
        }
        done.push((item.source.clone(), temp.clone()));
        temps.push(temp);
    }

    let mut finals = Vec::with_capacity(changed.len());
    for (item, temp) in changed.iter().zip(&temps) {
        let dest = item.source.with_file_name(&item.new_name);
        // fs::rename replaces silently; something may have appeared since the preview
        let result = if fs::symlink_metadata(&dest).is_ok() {
            Err(format!("«{}»: ya existe «{}»", item.name, item.new_name))
        } else {
            fs::rename(temp, &dest).map_err(|e| format!("«{}»: {}", item.name, e))
        };
        if let Err(e) = result {
            return Err(fail(&done, e));
        }
        done.push((temp.clone(), dest.clone()));
        finals.push(dest);
    }
    Ok(finals)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(names: &[&str]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = names
            .iter()
            .map(|n| {
                let p = dir.path().join(n);
                fs::write(&p, n).unwrap();
                p
            })
            .collect();
        (dir, paths)
    }

    fn new_names(plan: &Plan) -> Vec<&str> {
        plan.items.iter().map(|i| i.new_name.as_str()).collect()
    }

    fn content(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    #[test]
    fn test_captures_and_named_groups() {
        let (_dir, paths) = setup(&["IMG_001.jpg", "IMG_002.jpg", "otro.txt"]);
        let p = plan(&paths, r"IMG_(\d+)\.(?<ext>\w+)", "foto-${1}.${ext}");
        assert_eq!(new_names(&p), ["foto-001.jpg", "foto-002.jpg", "otro.txt"]);
        assert_eq!(p.conflicts(), 0);
        assert_eq!(p.changes(), 2);
        assert!(p.items[2].unchanged());
    }

    #[test]
    fn test_counters_with_padding_and_empty_find() {
        let (_dir, paths) = setup(&["b", "a", "c"]);
        let p = plan(&paths, "", "foto {n:3} ($0) {n}");
        assert_eq!(
            new_names(&p),
            ["foto 001 (b) 1", "foto 002 (a) 2", "foto 003 (c) 3"]
        );
        assert_eq!(expand_counters("${n}-{n:2}", 7), "${n}-07");
    }

    #[test]
    fn test_invalid_regex() {
        let (_dir, paths) = setup(&["a"]);
        let p = plan(&paths, "(", "x");
        assert!(p.error.as_deref().unwrap().starts_with("regex no válida"));
        assert_eq!(p.conflicts(), 1);
        assert!(apply(&p).is_err());
        assert!(paths[0].exists());
    }

    #[test]
    fn test_invalid_names_and_duplicates() {
        let (_dir, paths) = setup(&["a1", "a2", "b"]);
        let p = plan(&paths, r"\d", "");
        assert_eq!(p.items[0].problem.as_deref(), Some("destino duplicado"));
        assert_eq!(p.items[1].problem.as_deref(), Some("destino duplicado"));
        // "b" stays and nobody targets it
        assert_eq!(p.items[2].problem, None);
        for (replace, expected) in [
            ("", "el nombre está vacío"),
            ("..", "nombre no válido"),
            ("x/y", "el nombre no puede contener «/»"),
        ] {
            let p = plan(&paths[2..], "", replace);
            assert_eq!(p.items[0].problem.as_deref(), Some(expected));
        }
        // Renaming onto an entry of the batch that keeps its name is a duplicate too
        let p = plan(&paths, "^a1$", "b");
        assert_eq!(p.conflicts(), 2);
    }

    #[test]
    fn test_destination_exists_outside_batch() {
        let (dir, paths) = setup(&["a", "fuera"]);
        let p = plan(&paths[..1], "", "fuera");
        assert_eq!(p.items[0].problem.as_deref(), Some("ya existe"));
        assert!(apply(&p).is_err());
        assert_eq!(content(dir.path(), "a"), "a");
    }

    #[test]
    fn test_swap() {
        let (dir, paths) = setup(&["1", "2", "3"]);
        // Counters follow the list order: 3→1, 2→2 (unchanged), 1→3 swaps 1 and 3
        let reversed: Vec<PathBuf> = paths.iter().rev().cloned().collect();
        let p = plan(&reversed, "", "{n}");
        assert_eq!(new_names(&p), ["1", "2", "3"]);
        assert_eq!(p.conflicts(), 0);
        assert_eq!(p.changes(), 2);
        assert_eq!(
            apply(&p).unwrap(),
            [dir.path().join("1"), dir.path().join("3")]
        );
        assert_eq!(content(dir.path(), "1"), "3");
        assert_eq!(content(dir.path(), "2"), "2");
        assert_eq!(content(dir.path(), "3"), "1");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn test_chain() {
        let (dir, paths) = setup(&["1", "2", "3"]);
        // 1→2, 2→3, 3→4: targets inside the batch don't count as existing
        let items = (1..=3)
            .map(|i| PlanItem {
                source: paths[i - 1].clone(),
                name: i.to_string(),
                new_name: (i + 1).to_string(),
                problem: None,
            })
            .collect();
        apply(&Plan { items, error: None }).unwrap();
        assert!(!dir.path().join("1").exists());
        for i in 2..=4 {
            assert_eq!(content(dir.path(), &i.to_string()), (i - 1).to_string());
        }
        // A target that another entry of the batch keeps is a collision
        let (_dir, paths) = setup(&["a", "b"]);
        let p = plan(&paths, "^a$", "b");
        assert_eq!(p.conflicts(), 2, "b keeps its name, so a→b collides");
        let p = plan(&paths, "^(a|b)$", "b{n}");
        assert_eq!(p.conflicts(), 0);
    }

    #[test]
    fn test_spaces_and_accents() {
        let (dir, paths) = setup(&["canción uno.mp3", "año nuevo.txt"]);
        let p = plan(&paths, " ", "_");
        assert_eq!(new_names(&p), ["canción_uno.mp3", "año_nuevo.txt"]);
        apply(&p).unwrap();
        assert_eq!(content(dir.path(), "canción_uno.mp3"), "canción uno.mp3");
        assert_eq!(content(dir.path(), "año_nuevo.txt"), "año nuevo.txt");
        let p = plan(&[dir.path().join("año_nuevo.txt")], r"^(\w+)_", "$1 ñ ");
        assert_eq!(new_names(&p), ["año ñ nuevo.txt"]);
    }

    #[test]
    fn test_failure_midway_reverts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let open = dir.path().join("abierta");
        let locked = dir.path().join("cerrada");
        fs::create_dir(&open).unwrap();
        fs::create_dir(&locked).unwrap();
        fs::write(open.join("a"), "a").unwrap();
        fs::write(locked.join("b"), "b").unwrap();
        let permissions = fs::metadata(&locked).unwrap().permissions();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        // Privileged test runners can bypass mode bits
        let can_write = fs::write(locked.join("probe"), "").is_ok();
        let p = plan(&[open.join("a"), locked.join("b")], "", "x{n}");
        assert_eq!(p.conflicts(), 0);
        let result = apply(&p);
        fs::set_permissions(&locked, permissions).unwrap();
        if !can_write {
            let error = result.unwrap_err();
            assert!(
                error.contains("«b»") && error.contains("no se renombró nada"),
                "{}",
                error
            );
            assert_eq!(content(&open, "a"), "a");
            assert_eq!(content(&locked, "b"), "b");
            assert_eq!(fs::read_dir(&open).unwrap().count(), 1);
        }
    }
}

//! Búsqueda recursiva (8.6, avanzada en 10.5). Recorre en profundidad sin
//! seguir enlaces simbólicos, se puede cancelar en cualquier momento y se
//! corta al llegar al tope de resultados. Se ejecuta en un hilo de trabajo.
//!
//! Criterios combinables (`Criteria`), revisados de más barato a más caro:
//! nombre, tipo, tamaño, fecha de modificación y, al final, contenido. El
//! nombre y el contenido ignoran mayúsculas y acentos (como el filtro
//! rápido); el nombre es una subcadena, o un patrón con `*` (cualquier
//! texto) y `?` (un carácter) que debe cubrir el nombre completo.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::filetype::FileCategory;
use crate::text::fold_for_search;

/// Archivos más grandes no se revisan por contenido.
pub const MAX_CONTENT_BYTES: u64 = 50 * 1024 * 1024;
/// Bytes que se leen a la vez al buscar en el contenido.
const CONTENT_CHUNK: usize = 64 * 1024;

/// Qué buscar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    Contains(String),
    Glob(Vec<char>),
}

impl Query {
    /// `None` si el texto está vacío (o solo tiene espacios).
    pub fn new(text: &str) -> Option<Self> {
        let folded = fold_for_search(text.trim());
        if folded.is_empty() {
            return None;
        }
        Some(if folded.contains(['*', '?']) {
            Self::Glob(folded.chars().collect())
        } else {
            Self::Contains(folded)
        })
    }

    pub fn matches(&self, name: &str) -> bool {
        let name = fold_for_search(name);
        match self {
            Self::Contains(needle) => name.contains(needle.as_str()),
            Self::Glob(pattern) => glob_match(pattern, &name.chars().collect::<Vec<_>>()),
        }
    }
}

/// `*` y `?` sobre el nombre completo. Solo se retrocede hasta el último
/// `*` visto, así que el costo es como mucho patrón × nombre.
fn glob_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let (mut star, mut star_t) = (None, 0);
    while t < text.len() {
        match pattern.get(p) {
            Some('?') => {
                p += 1;
                t += 1;
            }
            Some('*') => {
                star = Some(p);
                star_t = t;
                p += 1;
            }
            Some(&c) if c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some(s) => {
                    p = s + 1;
                    star_t += 1;
                    t = star_t;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Qué debe cumplir un resultado. Lo que es `None` no filtra.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Criteria {
    pub name: Option<Query>,
    /// Texto que debe aparecer dentro del archivo (ya plegado con
    /// `fold_for_search`; ver `Criteria::with_content`).
    pub content: Option<String>,
    pub category: Option<FileCategory>,
    /// Tamaño en bytes, inclusive (`(mínimo, máximo)`).
    pub size: Option<(u64, u64)>,
    /// Modificado hace como mucho esto.
    pub modified_within: Option<Duration>,
}

impl Criteria {
    /// Solo por nombre (`None` si `text` está vacío).
    pub fn name(text: &str) -> Option<Self> {
        Query::new(text).map(|name| Self {
            name: Some(name),
            ..Self::default()
        })
    }

    /// Añade el texto a buscar en el contenido (se ignora si está vacío).
    pub fn with_content(mut self, text: &str) -> Self {
        let folded = fold_for_search(text.trim());
        self.content = (!folded.is_empty()).then_some(folded);
        self
    }

    /// Sin ningún criterio no hay búsqueda (lo listaría todo).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Las carpetas no tienen contenido ni tamaño propio: con esos filtros
    /// solo cuentan archivos.
    fn files_only(&self) -> bool {
        self.content.is_some() || self.size.is_some()
    }

    fn matches(
        &self,
        path: &Path,
        name: &str,
        is_dir: bool,
        now: SystemTime,
        cancel: &AtomicBool,
        category_of: &dyn Fn(&Path, &str, bool) -> FileCategory,
    ) -> bool {
        if self.name.as_ref().is_some_and(|q| !q.matches(name)) {
            return false;
        }
        if is_dir && self.files_only() {
            return false;
        }
        if self
            .category
            .is_some_and(|c| category_of(path, name, is_dir) != c)
        {
            return false;
        }
        if self.size.is_some() || self.modified_within.is_some() {
            let Ok(meta) = std::fs::symlink_metadata(path) else {
                return false;
            };
            if self
                .size
                .is_some_and(|(min, max)| !(min..=max).contains(&meta.len()))
            {
                return false;
            }
            if let Some(within) = self.modified_within {
                let recent = meta
                    .modified()
                    .ok()
                    .and_then(|m| now.duration_since(m).ok().or(Some(Duration::ZERO)))
                    .is_some_and(|age| age <= within);
                if !recent {
                    return false;
                }
            }
        }
        match &self.content {
            Some(needle) => file_contains(path, needle, cancel),
            None => true,
        }
    }
}

/// ¿`path` contiene `needle` (ya plegado)? Lee por bloques y compara sin
/// mayúsculas ni acentos. Se salta los binarios (un byte 0 en el primer
/// bloque), los archivos de más de `MAX_CONTENT_BYTES` y los que no se
/// pueden leer.
pub fn file_contains(path: &Path, needle: &str, cancel: &AtomicBool) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    if file
        .metadata()
        .map_or(true, |m| !m.is_file() || m.len() > MAX_CONTENT_BYTES)
    {
        return false;
    }
    let mut reader = std::io::BufReader::new(file);
    let mut buf = vec![0; CONTENT_CHUNK];
    // Bytes de un carácter UTF-8 partido entre dos bloques.
    let mut carry: Vec<u8> = Vec::new();
    // Final del texto anterior, por si `needle` cruza el corte.
    let mut tail = String::new();
    let keep = needle.chars().count().saturating_sub(1);
    let mut first = true;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let Ok(read) = reader.read(&mut buf) else {
            return false;
        };
        if read == 0 {
            return false;
        }
        if first && buf[..read].contains(&0) {
            return false;
        }
        first = false;
        carry.extend_from_slice(&buf[..read]);
        let valid = match std::str::from_utf8(&carry) {
            Ok(text) => text.len(),
            // Un carácter incompleto al final se completa con el siguiente
            // bloque; un byte inválido en medio se reemplaza.
            Err(err) if err.error_len().is_none() => err.valid_up_to(),
            Err(_) => carry.len(),
        };
        let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
        carry.drain(..valid);
        let folded = format!("{tail}{}", fold_for_search(&text));
        if folded.contains(needle) {
            return true;
        }
        let skip = folded.chars().count().saturating_sub(keep);
        tail = folded.chars().skip(skip).collect();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Incluir archivos y carpetas ocultos (y entrar en ellas).
    pub show_hidden: bool,
    /// Tope de resultados.
    pub max_results: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            show_hidden: false,
            max_results: 10_000,
        }
    }
}

/// Un resultado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Cómo terminó una búsqueda.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub matches: usize,
    /// Carpetas recorridas.
    pub folders: usize,
    pub cancelled: bool,
    /// Se llegó al tope de resultados.
    pub truncated: bool,
}

/// Recorre `root` y llama a `on_match` por cada elemento que cumple
/// `criteria`. Las carpetas que no se pueden leer se omiten. `cancel` se
/// consulta en cada entrada. `category_of` da el tipo de un elemento (la app
/// usa el tipo MIME; solo se llama si se filtra por tipo).
pub fn walk(
    root: &Path,
    criteria: &Criteria,
    options: Options,
    cancel: &AtomicBool,
    category_of: &dyn Fn(&Path, &str, bool) -> FileCategory,
    mut on_match: impl FnMut(Found),
) -> Summary {
    let now = SystemTime::now();
    let mut summary = Summary::default();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        summary.folders += 1;
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                return summary;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !options.show_hidden && name.starts_with('.') {
                continue;
            }
            // Sin seguir enlaces: un enlace a carpeta no se recorre.
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            let path = entry.path();
            if criteria.matches(&path, &name, is_dir, now, cancel, category_of) {
                if summary.matches >= options.max_results {
                    summary.truncated = true;
                    return summary;
                }
                summary.matches += 1;
                on_match(Found {
                    path: path.clone(),
                    is_dir,
                });
            }
            if is_dir {
                pending.push(path);
            }
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_kinds_and_matching() {
        assert_eq!(Query::new("   "), None);
        let q = Query::new("Canción").unwrap();
        assert!(q.matches("mi CANCION favorita.mp3"));
        assert!(!q.matches("cantar.txt"));

        let glob = Query::new("*.RS").unwrap();
        assert!(matches!(glob, Query::Glob(_)));
        assert!(glob.matches("main.rs"));
        assert!(!glob.matches("main.rs.bak"));
        let q = Query::new("informe-202?.pdf").unwrap();
        assert!(q.matches("Informe-2026.PDF"));
        assert!(!q.matches("informe-20261.pdf"));
        assert!(Query::new("a*b*c").unwrap().matches("aXXbYYc"));
        assert!(!Query::new("a*b*c").unwrap().matches("aXXcYYb"));
        assert!(Query::new("*").unwrap().matches(""));
    }

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for sub in ["src/ui", "docs", ".git/objetos", "vacía"] {
            std::fs::create_dir_all(root.join(sub)).unwrap();
        }
        for file in [
            "src/main.rs",
            "src/ui/pane.rs",
            "docs/Guía.md",
            ".git/objetos/main.rs",
            ".oculto.rs",
            "README.md",
        ] {
            std::fs::write(root.join(file), b"x").unwrap();
        }
        std::os::unix::fs::symlink(root.join("src"), root.join("enlace-src")).unwrap();
        dir
    }

    /// Tipo por nombre (en las pruebas no hay tipos MIME).
    fn by_name(_: &Path, name: &str, is_dir: bool) -> FileCategory {
        crate::filetype::classify(None, name, is_dir, false)
    }

    fn names(root: &Path, query: &str, options: Options) -> (Vec<String>, Summary) {
        found_with(root, &Criteria::name(query).unwrap(), options)
    }

    fn found_with(root: &Path, criteria: &Criteria, options: Options) -> (Vec<String>, Summary) {
        let mut found = Vec::new();
        let summary = walk(
            root,
            criteria,
            options,
            &AtomicBool::new(false),
            &by_name,
            |f| {
                found.push(
                    f.path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            },
        );
        found.sort();
        (found, summary)
    }

    #[test]
    fn walks_recursively_without_hidden_or_symlinked_folders() {
        let dir = tree();
        let (found, summary) = names(dir.path(), "*.rs", Options::default());
        assert_eq!(found, ["src/main.rs", "src/ui/pane.rs"]);
        assert!(!summary.cancelled && !summary.truncated);

        let (found, _) = names(dir.path(), "guia", Options::default());
        assert_eq!(found, ["docs/Guía.md"]);
        // Las carpetas también coinciden (y el enlace aparece, sin recorrerse).
        let (found, _) = names(dir.path(), "src", Options::default());
        assert_eq!(found, ["enlace-src", "src"]);
    }

    #[test]
    fn hidden_on_request_and_result_limit() {
        let dir = tree();
        let all = Options {
            show_hidden: true,
            ..Options::default()
        };
        let (found, _) = names(dir.path(), "*.rs", all);
        assert_eq!(
            found,
            [
                ".git/objetos/main.rs",
                ".oculto.rs",
                "src/main.rs",
                "src/ui/pane.rs"
            ]
        );

        let limited = Options {
            show_hidden: true,
            max_results: 2,
        };
        let (found, summary) = names(dir.path(), "*.rs", limited);
        assert_eq!(found.len(), 2);
        assert!(summary.truncated);
    }

    #[test]
    fn cancel_stops_immediately() {
        let dir = tree();
        let cancel = AtomicBool::new(true);
        let mut count = 0;
        let summary = walk(
            dir.path(),
            &Criteria::name("*").unwrap(),
            Options::default(),
            &cancel,
            &by_name,
            |_| {
                count += 1;
            },
        );
        assert!(summary.cancelled);
        assert_eq!(count, 0);
    }

    #[test]
    fn content_search_ignores_case_accents_and_binaries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("notas")).unwrap();
        std::fs::write(root.join("notas/receta.txt"), "Mole POBLANO con chile").unwrap();
        std::fs::write(root.join("otra.md"), "nada que ver").unwrap();
        std::fs::write(root.join("binario.bin"), b"poblano\0\x01").unwrap();
        let criteria = Criteria::default().with_content("poblano");
        let (found, _) = found_with(root, &criteria, Options::default());
        assert_eq!(found, ["notas/receta.txt"]);
        // Con nombre y contenido deben cumplirse ambos.
        let criteria = Criteria::name("*.md").unwrap().with_content("poblano");
        assert!(found_with(root, &criteria, Options::default()).0.is_empty());
        assert!(Criteria::default().with_content("   ").is_empty());
    }

    /// El texto buscado puede quedar partido entre dos bloques de lectura,
    /// también en medio de un carácter de varios bytes.
    #[test]
    fn content_across_chunk_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("largo.txt");
        for pad in [CONTENT_CHUNK - 3, CONTENT_CHUNK - 1, CONTENT_CHUNK] {
            let mut text = "x".repeat(pad);
            text.push_str("año nuevo");
            std::fs::write(&path, &text).unwrap();
            let needle = fold_for_search("AÑO NUEVO");
            assert!(
                file_contains(&path, &needle, &AtomicBool::new(false)),
                "{pad}"
            );
        }
        assert!(!file_contains(&path, "ausente", &AtomicBool::new(false)));
    }

    #[test]
    fn size_date_and_type_filters() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("carpeta")).unwrap();
        std::fs::write(root.join("chico.rs"), "x").unwrap();
        std::fs::write(root.join("grande.rs"), vec![b'x'; 5000]).unwrap();
        std::fs::write(root.join("viejo.txt"), "x").unwrap();
        let old = SystemTime::now() - Duration::from_secs(10 * 24 * 3600);
        std::fs::File::options()
            .write(true)
            .open(root.join("viejo.txt"))
            .unwrap()
            .set_modified(old)
            .unwrap();

        let big = Criteria {
            size: Some((1000, u64::MAX)),
            ..Criteria::default()
        };
        assert_eq!(found_with(root, &big, Options::default()).0, ["grande.rs"]);

        let recent = Criteria {
            modified_within: Some(Duration::from_secs(24 * 3600)),
            ..Criteria::default()
        };
        assert_eq!(
            found_with(root, &recent, Options::default()).0,
            ["carpeta", "chico.rs", "grande.rs"]
        );

        let code_and_small = Criteria {
            category: Some(FileCategory::Code),
            size: Some((0, 100)),
            ..Criteria::default()
        };
        assert_eq!(
            found_with(root, &code_and_small, Options::default()).0,
            ["chico.rs"]
        );

        let folders = Criteria {
            category: Some(FileCategory::Folder),
            ..Criteria::default()
        };
        assert_eq!(
            found_with(root, &folders, Options::default()).0,
            ["carpeta"]
        );
    }
}

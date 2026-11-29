//! Archivos comprimidos (10.3 y 10.4): formatos, cuáles puede crear el
//! sistema y las órdenes de `bsdtar` (libarchive) que los crean y los
//! extraen. Sin E/S: la app ejecuta las órdenes en la cola de operaciones.

use std::ffi::OsString;
use std::path::Path;

/// Formatos que se ofrecen al comprimir, en el orden del menú.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZip,
    TarGz,
    TarXz,
    TarZst,
    Tar,
}

impl ArchiveFormat {
    pub const ALL: [Self; 6] = [
        Self::Zip,
        Self::SevenZip,
        Self::TarGz,
        Self::TarXz,
        Self::TarZst,
        Self::Tar,
    ];

    /// Extensión con punto (también es su nombre en el menú).
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::SevenZip => ".7z",
            Self::TarGz => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::TarZst => ".tar.zst",
            Self::Tar => ".tar",
        }
    }

    /// Formato según el final del nombre (`fotos.tar.gz` → `TarGz`).
    pub fn from_name(name: &str) -> Option<Self> {
        // `.tar` va al final de `ALL`, así `.tar.gz` gana a `.tar`.
        Self::ALL
            .into_iter()
            .find(|f| name.ends_with(f.extension()))
    }

    /// Opciones de `bsdtar -c` para este formato.
    fn bsdtar_flags(self) -> &'static [&'static str] {
        match self {
            Self::Zip => &["--format", "zip"],
            Self::SevenZip => &["--format", "7zip"],
            Self::TarGz => &["-z"],
            Self::TarXz => &["-J"],
            Self::TarZst => &["--zstd"],
            Self::Tar => &[],
        }
    }

    /// Biblioteca de compresión que necesita, tal como la nombra
    /// `bsdtar --version` (`zlib/1.3`, `liblzma/5.4`…).
    fn library(self) -> Option<&'static str> {
        match self {
            Self::Zip | Self::TarGz => Some("zlib/"),
            // 7z comprime con LZMA.
            Self::SevenZip | Self::TarXz => Some("liblzma/"),
            Self::TarZst => Some("libzstd/"),
            Self::Tar => None,
        }
    }
}

/// Formatos que puede crear el `bsdtar` instalado, según la salida de
/// `bsdtar --version` (lista las bibliotecas con que se compiló).
pub fn available_formats(bsdtar_version: &str) -> Vec<ArchiveFormat> {
    ArchiveFormat::ALL
        .into_iter()
        .filter(|f| f.library().is_none_or(|lib| bsdtar_version.contains(lib)))
        .collect()
}

/// Argumentos de `bsdtar` (sin el programa) para comprimir `names`, que
/// están en `parent`, en `archive`. Los nombres quedan relativos a
/// `parent` dentro del comprimido; `--` evita que uno que empiece con `-`
/// se tome como opción.
pub fn compress_args(
    format: ArchiveFormat,
    archive: &Path,
    parent: &Path,
    names: &[OsString],
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-c".into()];
    args.extend(format.bsdtar_flags().iter().map(OsString::from));
    args.extend([
        "-f".into(),
        archive.into(),
        "-C".into(),
        parent.into(),
        "--".into(),
    ]);
    args.extend(names.iter().cloned());
    args
}

/// Extensiones que se ofrecen para extraer (libarchive lee más formatos,
/// pero estos son los habituales). Las compuestas van antes que `.tar`.
const EXTRACTABLE: [&str; 14] = [
    ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tzst", ".tbz2", ".tbz", ".zip",
    ".7z", ".rar", ".tar", ".iso",
];

/// Si `name` es un comprimido que se puede extraer, su nombre sin la
/// extensión (para la carpeta de «Extraer en una carpeta»). Sin distinguir
/// mayúsculas (`FOTOS.ZIP`).
pub fn archive_stem(name: &str) -> Option<&str> {
    let lower = name.to_lowercase();
    EXTRACTABLE.iter().find_map(|ext| {
        let stem = name.get(..name.len().checked_sub(ext.len())?)?;
        (lower.ends_with(ext) && !stem.is_empty()).then_some(stem)
    })
}

/// Argumentos de `bsdtar` para extraer `archive` dentro de `into`. Por
/// defecto `bsdtar` rechaza rutas absolutas y con `..`, y no sigue enlaces
/// simbólicos al escribir: un comprimido no puede escribir fuera de `into`.
pub fn extract_args(archive: &Path, into: &Path) -> Vec<OsString> {
    vec![
        "-x".into(),
        "-f".into(),
        archive.into(),
        "-C".into(),
        into.into(),
    ]
}

/// Nombre (sin extensión) que se propone para el comprimido: el del único
/// elemento (sin su extensión si es un archivo) o, con varios, el de la
/// carpeta que los contiene.
pub fn default_stem(names: &[&str], single_is_dir: bool, folder: &str) -> String {
    match names {
        [only] if single_is_dir => (*only).to_owned(),
        [only] => match only.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
            _ => (*only).to_owned(),
        },
        _ => folder.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARCH: &str = "bsdtar 3.8.10 - libarchive 3.8.10 zlib/1.3.2 liblzma/5.8.4 bz2lib/1.0.8 liblz4/1.10.0 libzstd/1.5.7";

    #[test]
    fn formats_follow_the_compiled_libraries() {
        assert_eq!(available_formats(ARCH), ArchiveFormat::ALL);
        let minimal = "bsdtar 3.6.2 - libarchive 3.6.2 zlib/1.2.13";
        assert_eq!(
            available_formats(minimal),
            [ArchiveFormat::Zip, ArchiveFormat::TarGz, ArchiveFormat::Tar]
        );
        assert_eq!(available_formats(""), [ArchiveFormat::Tar]);
    }

    #[test]
    fn args_put_names_after_double_dash() {
        let args = compress_args(
            ArchiveFormat::Zip,
            Path::new("/tmp/a b.zip"),
            Path::new("/home/ana"),
            &["-rf".into(), "carpeta ñ".into()],
        );
        let args: Vec<&str> = args.iter().filter_map(|a| a.to_str()).collect();
        assert_eq!(
            args,
            [
                "-c",
                "--format",
                "zip",
                "-f",
                "/tmp/a b.zip",
                "-C",
                "/home/ana",
                "--",
                "-rf",
                "carpeta ñ"
            ]
        );
    }

    #[test]
    fn format_from_name() {
        for format in ArchiveFormat::ALL {
            let name = format!("a b{}", format.extension());
            assert_eq!(ArchiveFormat::from_name(&name), Some(format));
        }
        assert_eq!(ArchiveFormat::from_name("foto.jpg"), None);
    }

    #[test]
    fn archive_stem_cases() {
        assert_eq!(archive_stem("fotos.tar.gz"), Some("fotos"));
        assert_eq!(archive_stem("FOTOS.ZIP"), Some("FOTOS"));
        assert_eq!(archive_stem("v1.2.tgz"), Some("v1.2"));
        assert_eq!(archive_stem("respaldo.tar"), Some("respaldo"));
        assert_eq!(archive_stem("ñandú.7z"), Some("ñandú"));
        assert_eq!(archive_stem(".zip"), None);
        assert_eq!(archive_stem("foto.jpg"), None);
        assert_eq!(archive_stem("zip"), None);
    }

    #[test]
    fn default_stem_cases() {
        assert_eq!(default_stem(&["foto.jpg"], false, "Fotos"), "foto");
        assert_eq!(default_stem(&["informe.v2.pdf"], false, "x"), "informe.v2");
        assert_eq!(default_stem(&[".bashrc"], false, "x"), ".bashrc");
        assert_eq!(default_stem(&["sin_ext"], false, "x"), "sin_ext");
        assert_eq!(default_stem(&["proyecto.git"], true, "x"), "proyecto.git");
        assert_eq!(default_stem(&["a", "b"], false, "Fotos"), "Fotos");
    }

    /// Con `bsdtar` real: cada formato disponible crea un comprimido que
    /// contiene los nombres difíciles. Se omite si no está instalado.
    #[test]
    fn real_bsdtar_creates_every_format() {
        use std::process::Command;

        let Ok(version) = Command::new("bsdtar").arg("--version").output() else {
            return;
        };
        let version = String::from_utf8_lossy(&version.stdout).into_owned();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("carpeta ñ")).unwrap();
        std::fs::write(src.join("-rf"), "x").unwrap();
        std::fs::write(src.join("carpeta ñ").join("a b.txt"), "y").unwrap();
        for format in available_formats(&version) {
            let out = dir.path().join(format!("out{}", format.extension()));
            let args = compress_args(format, &out, &src, &["-rf".into(), "carpeta ñ".into()]);
            let status = Command::new("bsdtar").args(&args).status().unwrap();
            assert!(status.success(), "{format:?}");
            let list = Command::new("bsdtar")
                .arg("-tf")
                .arg(&out)
                .output()
                .unwrap();
            let list = String::from_utf8_lossy(&list.stdout);
            assert!(list.contains("-rf"), "{format:?}: {list}");
            assert!(list.contains("carpeta ñ/a b.txt"), "{format:?}: {list}");
        }
    }
}

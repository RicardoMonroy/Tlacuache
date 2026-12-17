//! File type detection and MIME type mapping

use mime_guess::MimeGuess;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// High-level file type categories for UI display (icons, colors, etc.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileTypeCategory {
    /// Directories
    Directory,
    /// Executable files
    Executable,
    /// Archive files (zip, tar, gz, etc.)
    Archive,
    /// Image files
    Image,
    /// Video files
    Video,
    /// Audio files
    Audio,
    /// Text files (source code, markdown, etc.)
    Text,
    /// Document files (pdf, doc, etc.)
    Document,
    /// Font files
    Font,
    /// Database files
    Database,
    /// System files (config, logs, etc.)
    System,
    /// Symbolic links
    Symlink,
    /// Other files
    Other,
}

impl FileTypeCategory {
    /// Get the default icon for this category
    pub fn icon(&self) -> &'static str {
        match self {
            FileTypeCategory::Directory => "",
            FileTypeCategory::Executable => "",
            FileTypeCategory::Archive => "",
            FileTypeCategory::Image => "",
            FileTypeCategory::Video => "",
            FileTypeCategory::Audio => "",
            FileTypeCategory::Text => "",
            FileTypeCategory::Document => "",
            FileTypeCategory::Font => "",
            FileTypeCategory::Database => "",
            FileTypeCategory::System => "",
            FileTypeCategory::Symlink => "",
            FileTypeCategory::Other => "",
        }
    }

    /// Get a human-readable name
    pub fn display_name(&self) -> &'static str {
        match self {
            FileTypeCategory::Directory => "Directory",
            FileTypeCategory::Executable => "Executable",
            FileTypeCategory::Archive => "Archive",
            FileTypeCategory::Image => "Image",
            FileTypeCategory::Video => "Video",
            FileTypeCategory::Audio => "Audio",
            FileTypeCategory::Text => "Text",
            FileTypeCategory::Document => "Document",
            FileTypeCategory::Font => "Font",
            FileTypeCategory::Database => "Database",
            FileTypeCategory::System => "System",
            FileTypeCategory::Symlink => "Symlink",
            FileTypeCategory::Other => "File",
        }
    }
}

/// Get the MIME type for a file path
pub fn get_mime_type(path: &Path) -> Option<String> {
    let mime = MimeGuess::from_path(path).first_or_octet_stream();
    Some(mime.to_string())
}

/// Get the high-level file type category for a file path
pub fn get_file_category(path: &Path) -> FileTypeCategory {
    use std::fs;

    // Check if it's a symlink first
    if path.symlink_metadata().is_ok() && fs::read_link(path).is_ok() {
        return FileTypeCategory::Symlink;
    }

    // Check if it's a directory
    if path.is_dir() {
        return FileTypeCategory::Directory;
    }

    // Get MIME type
    let mime = match get_mime_type(path) {
        Some(m) => m,
        None => return FileTypeCategory::Other,
    };

    categorize_mime(&mime, path)
}

/// Categorize a MIME type into a FileTypeCategory
pub fn categorize_mime(mime: &str, path: &Path) -> FileTypeCategory {
    let mime = mime.to_lowercase();

    // Check for executable first (by extension on Unix)
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(metadata) = path.metadata()
            && metadata.mode() & 0o111 != 0
        {
            // Has execute permission
            if mime.starts_with("application/") || mime.starts_with("text/") {
                return FileTypeCategory::Executable;
            }
        }
    }

    // Check by extension for common cases
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext = ext.to_lowercase();
        match ext.as_str() {
            // Archives
            "zip" | "tar" | "gz" | "bz2" | "xz" | "7z" | "rar" | "tgz" | "tbz2" | "txz" | "zst"
            | "lz4" | "lzma" | "cab" | "iso" | "dmg" | "pkg" | "deb" | "rpm" | "apk" | "jar"
            | "war" | "ear" | "aar" | "ipa" | "xpi" | "crx" => {
                return FileTypeCategory::Archive;
            }
            // Images
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tiff" | "tif" | "webp" | "svg" | "ico"
            | "heic" | "heif" | "avif" | "raw" | "cr2" | "nef" | "arw" | "dng" => {
                return FileTypeCategory::Image;
            }
            // Video
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "3gp" | "ogv" | "ts" | "mts" | "m2ts" | "vob" => {
                return FileTypeCategory::Video;
            }
            // Audio
            "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "wma" | "opus" | "aiff" | "alac"
            | "ape" | "mid" | "midi" => {
                return FileTypeCategory::Audio;
            }
            // Text/Source code
            "rs" | "py" | "js" | "jsx" | "tsx" | "html" | "css" | "scss" | "sass" | "json"
            | "yaml" | "yml" | "toml" | "xml" | "md" | "markdown" | "txt" | "log" | "ini"
            | "cfg" | "conf" | "config" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat"
            | "cmd" | "lua" | "go" | "java" | "kt" | "swift" | "cpp" | "cc" | "cxx" | "c" | "h"
            | "hpp" | "cs" | "rb" | "php" | "pl" | "pm" | "r" | "jl" | "nim" | "zig" | "v"
            | "vh" | "sv" | "svh" | "asm" | "s" | "clj" | "cljs" | "edn" | "ex" | "exs" | "erl"
            | "hrl" | "fs" | "fsx" | "fsi" | "ml" | "mli" | "re" | "rei" | "hs" | "lhs" | "elm"
            | "purs" | "dart" | "sol" | "vyper" | "move" | "cairo" => {
                return FileTypeCategory::Text;
            }
            // Documents
            "pdf" | "doc" | "docx" | "odt" | "rtf" | "tex" | "epub" | "mobi" | "azw" | "ppt"
            | "pptx" | "odp" | "xls" | "xlsx" | "ods" | "csv" => {
                return FileTypeCategory::Document;
            }
            // Fonts
            "ttf" | "otf" | "woff" | "woff2" | "eot" | "fon" | "pfb" | "pfm" => {
                return FileTypeCategory::Font;
            }
            // Databases
            "db" | "sqlite" | "sqlite3" | "db3" | "sql" | "mdb" | "accdb" => {
                return FileTypeCategory::Database;
            }
            // System
            "service" | "socket" | "timer" | "target" | "mount" | "automount" | "swap" | "path"
            | "slice" | "scope" | "rules" | "modprobe" | "sysctl" | "udev" => {
                return FileTypeCategory::System;
            }
            _ => {}
        }
    }

    // Fall back to MIME type categorization
    if mime.starts_with("inode/") {
        if mime == "inode/directory" {
            FileTypeCategory::Directory
        } else if mime == "inode/symlink" {
            FileTypeCategory::Symlink
        } else if mime == "inode/blockdevice" || mime == "inode/chardevice" {
            FileTypeCategory::System
        } else {
            FileTypeCategory::Other
        }
    } else if mime.starts_with("application/") {
        match mime.as_str() {
            "application/x-executable"
            | "application/x-sharedlib"
            | "application/x-pie-executable"
            | "application/x-mach-binary" => FileTypeCategory::Executable,
            "application/zip"
            | "application/x-tar"
            | "application/gzip"
            | "application/x-bzip2"
            | "application/x-xz"
            | "application/x-7z-compressed"
            | "application/x-rar"
            | "application/x-iso9660-image"
            | "application/vnd.debian.binary-package"
            | "application/x-rpm"
            | "application/java-archive"
            | "application/vnd.android.package-archive" => FileTypeCategory::Archive,
            "application/pdf" => FileTypeCategory::Document,
            "application/msword"
            | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.oasis.opendocument.text" => FileTypeCategory::Document,
            "application/vnd.ms-powerpoint"
            | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            | "application/vnd.oasis.opendocument.presentation" => FileTypeCategory::Document,
            "application/vnd.ms-excel"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/vnd.oasis.opendocument.spreadsheet" => FileTypeCategory::Document,
            "application/x-font-ttf"
            | "application/x-font-otf"
            | "application/font-woff"
            | "application/font-woff2" => FileTypeCategory::Font,
            "application/x-sqlite3" | "application/vnd.sqlite3" => FileTypeCategory::Database,
            _ => FileTypeCategory::Other,
        }
    } else if mime.starts_with("image/") {
        FileTypeCategory::Image
    } else if mime.starts_with("video/") {
        FileTypeCategory::Video
    } else if mime.starts_with("audio/") {
        FileTypeCategory::Audio
    } else if mime.starts_with("text/") {
        FileTypeCategory::Text
    } else if mime.starts_with("font/") {
        FileTypeCategory::Font
    } else {
        FileTypeCategory::Other
    }
}

/// Extended file type info for detailed display
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileTypeInfo {
    pub category: FileTypeCategory,
    pub mime_type: Option<String>,
    pub extension: Option<String>,
    pub description: String,
}

impl FileTypeInfo {
    pub fn from_path(path: &Path) -> Self {
        let category = get_file_category(path);
        let mime_type = get_mime_type(path);
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_string());
        let description = mime_type
            .clone()
            .unwrap_or_else(|| category.display_name().to_string());

        Self {
            category,
            mime_type,
            extension,
            description,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_category_directory() {
        let path = std::env::temp_dir();
        assert_eq!(get_file_category(&path), FileTypeCategory::Directory);
    }

    #[test]
    fn test_file_category_by_extension() {
        assert_eq!(
            get_file_category(Path::new("test.rs")),
            FileTypeCategory::Text
        );
        assert_eq!(
            get_file_category(Path::new("image.png")),
            FileTypeCategory::Image
        );
        assert_eq!(
            get_file_category(Path::new("video.mp4")),
            FileTypeCategory::Video
        );
        assert_eq!(
            get_file_category(Path::new("audio.mp3")),
            FileTypeCategory::Audio
        );
        assert_eq!(
            get_file_category(Path::new("archive.zip")),
            FileTypeCategory::Archive
        );
        assert_eq!(
            get_file_category(Path::new("document.pdf")),
            FileTypeCategory::Document
        );
        assert_eq!(
            get_file_category(Path::new("font.ttf")),
            FileTypeCategory::Font
        );
        assert_eq!(
            get_file_category(Path::new("database.sqlite")),
            FileTypeCategory::Database
        );
    }

    #[test]
    fn test_categorize_mime() {
        assert_eq!(
            categorize_mime("image/png", Path::new("test.png")),
            FileTypeCategory::Image
        );
        assert_eq!(
            categorize_mime("video/mp4", Path::new("test.mp4")),
            FileTypeCategory::Video
        );
        assert_eq!(
            categorize_mime("audio/mpeg", Path::new("test.mp3")),
            FileTypeCategory::Audio
        );
        assert_eq!(
            categorize_mime("text/plain", Path::new("test.txt")),
            FileTypeCategory::Text
        );
        assert_eq!(
            categorize_mime("application/pdf", Path::new("test.pdf")),
            FileTypeCategory::Document
        );
        assert_eq!(
            categorize_mime("application/zip", Path::new("test.zip")),
            FileTypeCategory::Archive
        );
        assert_eq!(
            categorize_mime("inode/directory", Path::new("test")),
            FileTypeCategory::Directory
        );
    }

    #[test]
    fn test_file_type_info() {
        let info = FileTypeInfo::from_path(Path::new("test.rs"));
        assert_eq!(info.category, FileTypeCategory::Text);
        assert_eq!(info.extension, Some("rs".to_string()));
    }
}

//! Volume/mount point detection (Gio or /proc/self/mounts fallback)

use crate::entry::{FileEntry, FileType};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Volume {
    pub id: String,
    pub name: String,
    pub mount_point: PathBuf,
    pub device_path: Option<PathBuf>,
    pub fs_type: Option<String>,
    pub total_space: Option<u64>,
    pub free_space: Option<u64>,
    pub available_space: Option<u64>,
    pub is_readonly: bool,
    pub is_removable: bool,
    pub is_ejectable: bool,
    pub kind: VolumeKind,
    pub icon: Option<String>,
    pub mount_options: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VolumeKind {
    HardDisk,
    SSD,
    Removable,
    Optical,
    Network,
    Virtual,
    Unknown,
}

impl Volume {
    pub fn display_name(&self) -> String {
        if self.name.is_empty() {
            self.mount_point
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Unknown")
                .to_string()
        } else {
            self.name.clone()
        }
    }

    pub fn usage_percent(&self) -> Option<f64> {
        let total = self.total_space?;
        let free = self.free_space?;
        if total == 0 {
            return None;
        }
        Some(((total - free) as f64 / total as f64) * 100.0)
    }

    pub fn free_formatted(&self) -> String {
        format_bytes(self.free_space.unwrap_or(0))
    }

    pub fn total_formatted(&self) -> String {
        format_bytes(self.total_space.unwrap_or(0))
    }
}

/// Format a byte count with binary units (e.g. "1.5 MB")
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut size = bytes as f64;
    let mut unit_idx = 0;
    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }
    if unit_idx == 0 {
        format!("{} {}", bytes, UNITS[unit_idx])
    } else {
        format!("{:.1} {}", size, UNITS[unit_idx])
    }
}

/// Get volumes using Gio (when available)
#[cfg(feature = "gio")]
pub async fn get_volumes_gio() -> Result<Vec<Volume>> {
    use gio::prelude::*;
    use glib::MainContext;

    tokio::task::spawn_blocking(move || {
        let volume_monitor = gio::VolumeMonitor::get();
        let mut volumes = Vec::new();

        for volume in volume_monitor.volumes() {
            let id = volume.identifier(gio::VolumeIdentifierKind::Uuid)
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("volume-{}", uuid::Uuid::new_v4()));

            let name = volume.name().to_string();
            let mount_point = volume
                .mount()
                .and_then(|m| m.root())
                .and_then(|f| f.get_path())
                .map(|p| p.to_path_buf());

            let device_path = volume
                .identifier(gio::VolumeIdentifierKind::UnixDevice)
                .map(|s| PathBuf::from(s.to_string()));

            let fs_type = volume
                .identifier(gio::VolumeIdentifierKind::UnixDevice)
                .map(|s| s.to_string());

            let total_space = None; // Would need mount info
            let free_space = None;
            let available_space = None;

            let is_readonly = false; // Would need mount info
            let is_removable = volume.is_removable();
            let is_ejectable = volume.can_eject();

            let kind = match (is_removable, is_ejectable) {
                (true, true) => VolumeKind::Removable,
                (true, false) => VolumeKind::Optical,
                _ => VolumeKind::HardDisk,
            };

            let icon = volume.icon().map(|i| i.to_string());
            let mount_options = Vec::new(); // Would need mount info

            if let Some(mount_point) = mount_point {
                volumes.push(Volume {
                    id,
                    name,
                    mount_point,
                    device_path,
                    fs_type,
                    total_space,
                    free_space,
                    available_space,
                    is_readonly,
                    is_removable,
                    is_ejectable,
                    kind,
                    icon,
                    mount_options,
                });
            }
        }

        Ok(volumes)
    })
    .await
    .context("Blocking task panicked")?
}

/// Get volumes by parsing /proc/self/mounts (Linux fallback)
pub async fn get_volumes_proc() -> Result<Vec<Volume>> {
    tokio::task::spawn_blocking(|| {
        let mut volumes = Vec::new();
        let content = std::fs::read_to_string("/proc/self/mounts")
            .context("Failed to read /proc/self/mounts")?;

        for line in content.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 4 {
                continue;
            }

            let device = parts[0];
            let mount_point = PathBuf::from(parts[1]);
            let fs_type = parts[2];
            let options = parts[3];

            // Skip virtual filesystems
            if matches!(
                fs_type,
                "proc" | "sysfs" | "devtmpfs" | "devpts" | "tmpfs" | "cgroup" |
                "cgroup2" | "pstore" | "bpf" | "tracefs" | "securityfs" |
                "configfs" | "debugfs" | "hugetlbfs" | "mqueue" | "rpc_pipefs" |
                "autofs" | "fuse.gvfsd-fuse" | "fuse.portal" | "nsfs"
            ) {
                continue;
            }

            // Skip non-root mounts that aren't interesting
            if !mount_point.is_absolute() || mount_point == Path::new("/") {
                // Include root and all absolute mounts
            } else if mount_point.components().count() > 5 {
                // Skip deep mount points
                continue;
            }

            let is_readonly = options.contains("ro");
            let is_removable = options.contains("removable") || device.contains("sd") || device.contains("mmc");
            let is_ejectable = is_removable;

            let kind = if fs_type.starts_with("nfs") || fs_type.starts_with("cifs") || fs_type.starts_with("smb") {
                VolumeKind::Network
            } else if device.starts_with("tmpfs") || device.starts_with("devtmpfs") || fs_type == "overlay" {
                VolumeKind::Virtual
            } else if is_removable {
                VolumeKind::Removable
            } else if fs_type == "iso9660" || fs_type == "udf" {
                VolumeKind::Optical
            } else {
                VolumeKind::HardDisk
            };

            // Try to get disk space
            let (total_space, free_space, available_space) = get_disk_space(&mount_point);

            volumes.push(Volume {
                id: format!("vol-{}", uuid::Uuid::new_v4()),
                name: mount_point
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Unknown")
                    .to_string(),
                mount_point,
                device_path: Some(PathBuf::from(device)),
                fs_type: Some(fs_type.to_string()),
                total_space,
                free_space,
                available_space,
                is_readonly,
                is_removable,
                is_ejectable,
                kind,
                icon: None,
                mount_options: options.split(',').map(|s| s.to_string()).collect(),
            });
        }

        Ok(volumes)
    })
    .await
    .context("Blocking task panicked")?
}

/// Get disk space for a mount point
fn get_disk_space(path: &Path) -> (Option<u64>, Option<u64>, Option<u64>) {
    #[cfg(target_os = "linux")]
    {
        use nix::sys::statvfs::statvfs;

        if let Ok(stat) = statvfs(path) {
            let total = stat.blocks() * stat.fragment_size() as u64;
            let free = stat.blocks_free() * stat.fragment_size() as u64;
            let available = stat.blocks_available() * stat.fragment_size() as u64;
            return (Some(total), Some(free), Some(available));
        }
    }

    (None, None, None)
}

/// Unified volume detection (uses Gio if available, otherwise /proc/self/mounts)
pub async fn get_volumes() -> Result<Vec<Volume>> {
    #[cfg(feature = "gio")]
    {
        if gio::is_initialized() {
            return get_volumes_gio().await;
        }
    }

    get_volumes_proc().await
}

/// Get the root volume
pub async fn get_root_volume() -> Result<Option<Volume>> {
    let volumes = get_volumes().await?;
    Ok(volumes.into_iter().find(|v| v.mount_point == Path::new("/")))
}

/// Create a FileEntry for a volume (for display in sidebar)
pub fn volume_to_file_entry(volume: &Volume) -> FileEntry {
    let modified = time::OffsetDateTime::now_utc();
    FileEntry::new(
        volume.display_name(),
        volume.mount_point.to_string_lossy().to_string(),
        FileType::Directory,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_volume_display_name() {
        let volume = Volume {
            id: "test".to_string(),
            name: "My Disk".to_string(),
            mount_point: PathBuf::from("/mnt/mydisk"),
            device_path: None,
            fs_type: Some("ext4".to_string()),
            total_space: Some(1000),
            free_space: Some(500),
            available_space: Some(500),
            is_readonly: false,
            is_removable: false,
            is_ejectable: false,
            kind: VolumeKind::HardDisk,
            icon: None,
            mount_options: vec![],
        };
        assert_eq!(volume.display_name(), "My Disk");

        let volume2 = Volume {
            name: "".to_string(),
            mount_point: PathBuf::from("/mnt/unnamed"),
            ..volume
        };
        assert_eq!(volume2.display_name(), "unnamed");
    }

    #[test]
    fn test_volume_usage_percent() {
        let volume = Volume {
            total_space: Some(1000),
            free_space: Some(250),
            ..Default::default()
        };
        assert_eq!(volume.usage_percent(), Some(75.0));

        let volume2 = Volume {
            total_space: Some(0),
            free_space: Some(0),
            ..Default::default()
        };
        assert_eq!(volume2.usage_percent(), None);
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
    }
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            mount_point: PathBuf::new(),
            device_path: None,
            fs_type: None,
            total_space: None,
            free_space: None,
            available_space: None,
            is_readonly: false,
            is_removable: false,
            is_ejectable: false,
            kind: VolumeKind::Unknown,
            icon: None,
            mount_options: Vec::new(),
        }
    }
}
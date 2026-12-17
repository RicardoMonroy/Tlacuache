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

    /// A cloud or network mount (OneDrive with onedriver, rclone, sshfs,
    /// NFS, SMB…), shown under «Nubes» instead of «Unidades». `fuseblk` is a
    /// local disk (NTFS with ntfs-3g)
    pub fn is_cloud(&self) -> bool {
        self.fs_type.as_deref().is_some_and(|t| {
            t.starts_with("fuse.")
                || matches!(
                    t,
                    "fuse" | "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "davfs" | "9p"
                )
        })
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
            let id = volume
                .identifier(gio::VolumeIdentifierKind::Uuid)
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
                "proc"
                    | "sysfs"
                    | "devtmpfs"
                    | "devpts"
                    | "tmpfs"
                    | "cgroup"
                    | "cgroup2"
                    | "pstore"
                    | "bpf"
                    | "tracefs"
                    | "securityfs"
                    | "configfs"
                    | "debugfs"
                    | "hugetlbfs"
                    | "mqueue"
                    | "rpc_pipefs"
                    | "autofs"
                    | "fuse.gvfsd-fuse"
                    | "fuse.portal"
                    | "nsfs"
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
            let is_removable =
                options.contains("removable") || device.contains("sd") || device.contains("mmc");
            let is_ejectable = is_removable;

            let kind = if fs_type.starts_with("nfs")
                || fs_type.starts_with("cifs")
                || fs_type.starts_with("smb")
            {
                VolumeKind::Network
            } else if device.starts_with("tmpfs")
                || device.starts_with("devtmpfs")
                || fs_type == "overlay"
            {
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
            let total = stat.blocks() * stat.fragment_size();
            let free = stat.blocks_free() * stat.fragment_size();
            let available = stat.blocks_available() * stat.fragment_size();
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
    Ok(volumes
        .into_iter()
        .find(|v| v.mount_point == Path::new("/")))
}

/// Create a FileEntry for a volume (for display in sidebar)
pub fn volume_to_file_entry(volume: &Volume) -> FileEntry {
    FileEntry::new(
        volume.display_name(),
        volume.mount_point.to_string_lossy().to_string(),
        FileType::Directory,
    )
}

/// One line of /proc/self/mountinfo
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountInfo {
    /// `major:minor` of the filesystem (shared by btrfs subvolumes and bind mounts)
    pub device: String,
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub source: String,
}

/// Filesystem types that are never shown as drives
const VIRTUAL_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "ramfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "bpf",
    "tracefs",
    "securityfs",
    "configfs",
    "debugfs",
    "hugetlbfs",
    "mqueue",
    "rpc_pipefs",
    "autofs",
    "binfmt_misc",
    "nsfs",
    "efivarfs",
    "fusectl",
    "squashfs",
    "overlay",
    "fuse.gvfsd-fuse",
    "fuse.portal",
];

/// Undo the octal escapes (`\040` = space) the kernel uses in mountinfo paths
fn unescape_mount_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            out.push(u8::from_str_radix(&raw[i + 1..i + 4], 8).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mount points under kernel/session trees that are never shown as drives
fn is_hidden_mount_point(path: &Path) -> bool {
    const HIDDEN_ROOTS: &[&str] = &[
        "/proc",
        "/sys",
        "/dev",
        "/run/credentials",
        "/var/lib/docker",
        "/var/lib/containers",
        "/snap",
    ];
    if HIDDEN_ROOTS.iter().any(|root| path.starts_with(root)) {
        return true;
    }
    // /run/user/<uid>/doc (document portal) and /run/user/<uid>/gvfs
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.len() >= 5
        && parts[1] == "run"
        && parts[2] == "user"
        && matches!(parts[4].as_str(), "doc" | "gvfs")
}

/// Parse mountinfo text into the drives worth showing: no virtual
/// filesystems, no kernel/session trees, one mount per device (the shortest
/// path wins), `/` first
pub fn parse_mountinfo(text: &str) -> Vec<MountInfo> {
    let mut mounts: Vec<MountInfo> = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        // id parent major:minor root mount_point options [optional...] - fs_type source super_options
        let Some(sep) = fields.iter().position(|f| *f == "-") else {
            continue;
        };
        if sep < 6 || sep + 1 >= fields.len() {
            continue;
        }
        let fs_type = fields[sep + 1];
        let mount_point = PathBuf::from(unescape_mount_path(fields[4]));
        if VIRTUAL_FS.contains(&fs_type) || is_hidden_mount_point(&mount_point) {
            continue;
        }
        let mount = MountInfo {
            device: fields[2].to_string(),
            mount_point,
            fs_type: fs_type.to_string(),
            source: fields
                .get(sep + 2)
                .map(|s| unescape_mount_path(s))
                .unwrap_or_default(),
        };
        match mounts.iter_mut().find(|m| m.device == mount.device) {
            Some(existing) => {
                let len = |p: &Path| p.as_os_str().len();
                if len(&mount.mount_point) < len(&existing.mount_point) {
                    *existing = mount;
                }
            }
            None => mounts.push(mount),
        }
    }
    // Stable sort keeps mountinfo order for the rest
    mounts.sort_by_key(|m| m.mount_point != Path::new("/"));
    mounts
}

/// Drives from /proc/self/mountinfo with their sizes; `/` is named "Sistema"
pub fn mounted_volumes() -> Vec<Volume> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut mounts = parse_mountinfo(&text);
    if !mounts.iter().any(|m| m.mount_point == Path::new("/")) {
        mounts.insert(
            0,
            MountInfo {
                device: String::new(),
                mount_point: PathBuf::from("/"),
                fs_type: String::new(),
                source: String::new(),
            },
        );
    }
    mounts
        .into_iter()
        .map(|m| {
            let (total_space, free_space, available_space) = get_disk_space(&m.mount_point);
            let name = if m.mount_point == Path::new("/") {
                "Sistema".to_string()
            } else {
                String::new()
            };
            Volume {
                id: m.mount_point.to_string_lossy().into_owned(),
                name,
                device_path: (!m.source.is_empty()).then(|| PathBuf::from(&m.source)),
                fs_type: (!m.fs_type.is_empty()).then_some(m.fs_type),
                mount_point: m.mount_point,
                total_space,
                free_space,
                available_space,
                ..Default::default()
            }
        })
        .collect()
}

/// Color level of a usage bar
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageLevel {
    Normal,
    /// ≥ 80 %
    Warning,
    /// ≥ 90 %
    Critical,
}

impl UsageLevel {
    pub fn from_percent(percent: f64) -> Self {
        if percent >= 90.0 {
            UsageLevel::Critical
        } else if percent >= 80.0 {
            UsageLevel::Warning
        } else {
            UsageLevel::Normal
        }
    }
}

/// Widest bar drawn, in cells
const MAX_BAR_CELLS: usize = 10;

/// Usage bar like `███░░ 45%` in at most `width` columns: the bar shrinks
/// to fit, below 3 cells only the percentage is left, and with fewer than 4
/// columns nothing is drawn
pub fn usage_bar(percent: f64, width: usize) -> String {
    let percent = percent.clamp(0.0, 100.0);
    let label = format!("{:.0}%", percent);
    if width < 4 {
        return String::new();
    }
    // Bar cells + space + label right-aligned in 4 columns
    let cells = width.saturating_sub(5).min(MAX_BAR_CELLS);
    if cells < 3 {
        return format!("{:>4}", label);
    }
    let filled = ((percent / 100.0) * cells as f64).round() as usize;
    format!(
        "{}{} {:>4}",
        "█".repeat(filled),
        "░".repeat(cells - filled),
        label
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_and_network_mounts_are_clouds() {
        let with = |t: &str| Volume {
            fs_type: Some(t.to_string()),
            ..Default::default()
        };
        for t in [
            "fuse.onedriver",
            "fuse.rclone",
            "fuse.sshfs",
            "nfs4",
            "cifs",
        ] {
            assert!(with(t).is_cloud(), "{t}");
        }
        for t in ["ext4", "btrfs", "vfat", "fuseblk"] {
            assert!(!with(t).is_cloud(), "{t}");
        }
        assert!(!Volume::default().is_cloud());
    }

    const MOUNTINFO: &str = "\
22 1 0:21 / /proc rw,nosuid shared:5 - proc proc rw
23 1 0:22 / /sys rw,nosuid shared:6 - sysfs sysfs rw
24 1 0:5 / /dev rw,nosuid shared:2 - devtmpfs devtmpfs rw
30 1 0:30 /@ / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,subvol=/@
31 30 0:30 /@home /home rw,relatime shared:30 - btrfs /dev/nvme0n1p2 rw,subvol=/@home
32 30 0:30 /@log /var/log rw,relatime shared:31 - btrfs /dev/nvme0n1p2 rw,subvol=/@log
33 30 259:1 / /boot rw,relatime shared:32 - vfat /dev/nvme0n1p1 rw
34 30 0:40 / /tmp rw shared:33 - tmpfs tmpfs rw
35 30 0:45 / /run/user/1000/doc rw shared:40 - fuse.portal portal rw
36 30 0:46 / /run/user/1000/doc rw shared:41 - fuse fuse rw
37 30 8:17 / /run/media/ana/Mi\\040USB rw shared:50 - exfat /dev/sdb1 rw
38 30 0:50 / /sys/fs/bpf rw shared:7 - ext4 /dev/loop0 rw
39 30 0:51 / /run/user/1000/gvfs rw shared:42 - fuse.gvfsd-fuse gvfsd-fuse rw
40 30 8:17 / /mnt/usb rw shared:51 - exfat /dev/sdb1 rw
";

    #[test]
    fn parse_mountinfo_filters_dedups_and_puts_root_first() {
        let mounts = parse_mountinfo(MOUNTINFO);
        let points: Vec<_> = mounts
            .iter()
            .map(|m| m.mount_point.to_string_lossy().into_owned())
            .collect();
        // Subvolumes of 0:30 collapse into /, USB keeps its shortest path
        assert_eq!(points, vec!["/", "/boot", "/mnt/usb"]);
        assert_eq!(mounts[0].fs_type, "btrfs");
        assert_eq!(mounts[0].source, "/dev/nvme0n1p2");
    }

    #[test]
    fn parse_mountinfo_unescapes_and_puts_root_first_when_listed_late() {
        let text = "37 30 8:17 / /run/media/ana/Mi\\040USB rw - exfat /dev/sdb1 rw\n30 1 0:30 / / rw - ext4 /dev/sda2 rw\n";
        let points: Vec<_> = parse_mountinfo(text)
            .into_iter()
            .map(|m| m.mount_point)
            .collect();
        assert_eq!(
            points,
            vec![PathBuf::from("/"), PathBuf::from("/run/media/ana/Mi USB")]
        );
        // Malformed lines are ignored
        assert!(parse_mountinfo("basura\n1 2 3\n").is_empty());
    }

    #[test]
    fn usage_level_thresholds() {
        assert_eq!(UsageLevel::from_percent(79.9), UsageLevel::Normal);
        assert_eq!(UsageLevel::from_percent(80.0), UsageLevel::Warning);
        assert_eq!(UsageLevel::from_percent(89.9), UsageLevel::Warning);
        assert_eq!(UsageLevel::from_percent(90.0), UsageLevel::Critical);
    }

    #[test]
    fn usage_bar_adapts_to_width() {
        assert_eq!(usage_bar(45.0, 10), "██░░░  45%");
        assert_eq!(usage_bar(100.0, 9), "████ 100%");
        // Never wider than MAX_BAR_CELLS cells of bar
        assert_eq!(usage_bar(50.0, 40), "█████░░░░░  50%");
        // Too narrow for a bar: only the percentage, then nothing
        assert_eq!(usage_bar(45.0, 7), " 45%");
        assert_eq!(usage_bar(45.0, 3), "");
        for width in 0..30 {
            assert!(usage_bar(73.0, width).chars().count() <= width);
        }
    }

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

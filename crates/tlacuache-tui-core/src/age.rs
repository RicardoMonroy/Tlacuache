//! Relative age calculation with color buckets

use super::entry::FileEntry;
use time::{Duration, OffsetDateTime};

/// Age bucket for coloring
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgeBucket {
    /// Just now (0-59 seconds)
    Now,
    /// Seconds (not produced yet: under a minute is `Now`)
    Seconds(u64),
    /// Minutes (1-59)
    Minutes(u64),
    /// Hours (1-23 hours)
    Hours(u64),
    /// Days (1-29 days)
    Days(u64),
    /// Months (1-11 months)
    Months(u64),
    /// Years (1+ years)
    Years(u64),
}

impl AgeBucket {
    /// Get the display string for this age bucket
    pub fn display(&self) -> String {
        match self {
            AgeBucket::Now => "ahora".to_string(),
            AgeBucket::Seconds(s) => format!("{}s", s),
            AgeBucket::Minutes(m) => format!("{}m", m),
            AgeBucket::Hours(h) => format!("{}h", h),
            AgeBucket::Days(d) => format!("{}d", d),
            AgeBucket::Months(m) => format!("{}M", m),
            AgeBucket::Years(y) => format!("{}a", y),
        }
    }

    /// Get the color index for theming (0-6)
    pub fn color_index(&self) -> usize {
        match self {
            AgeBucket::Now => 0,
            AgeBucket::Seconds(_) => 1,
            AgeBucket::Minutes(_) => 2,
            AgeBucket::Hours(_) => 3,
            AgeBucket::Days(_) => 4,
            AgeBucket::Months(_) => 5,
            AgeBucket::Years(_) => 6,
        }
    }
}

/// Calculate the age bucket for a file entry based on its modification time
pub fn calculate_age(entry: &FileEntry, now: OffsetDateTime) -> AgeBucket {
    let modified = entry.modified;
    let duration = now - modified;
    let seconds = duration.whole_seconds().max(0) as u64;

    match seconds {
        0..=59 => AgeBucket::Now,
        60..=3599 => AgeBucket::Minutes(seconds / 60),
        3600..=86399 => AgeBucket::Hours(seconds / 3600),
        86400..=2591999 => AgeBucket::Days(seconds / 86400),
        2592000..=31535999 => AgeBucket::Months(seconds / 2592000),
        _ => AgeBucket::Years(seconds / 31536000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{FileEntry, FileType};
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    fn make_entry(seconds_ago: i64) -> FileEntry {
        FileEntry {
            id: Uuid::new_v4(),
            name: "test.txt".to_string(),
            path: "/tmp/test.txt".to_string(),
            size: 100,
            modified: OffsetDateTime::now_utc() - Duration::seconds(seconds_ago),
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
    fn test_now() {
        let entry = make_entry(30);
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Now);
    }

    #[test]
    fn test_seconds() {
        let entry = make_entry(120);
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Minutes(2));
        assert_eq!(age.display(), "2m");
    }

    #[test]
    fn test_minutes() {
        let entry = make_entry(3600); // 1 hour = 60 minutes
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Hours(1));
    }

    #[test]
    fn test_hours() {
        let entry = make_entry(7200); // 2 hours
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Hours(2));
    }

    #[test]
    fn test_days() {
        let entry = make_entry(86400 * 3); // 3 days
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Days(3));
    }

    #[test]
    fn test_months() {
        let entry = make_entry(86400 * 30); // ~1 month
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Months(1));
    }

    #[test]
    fn test_years() {
        let entry = make_entry(86400 * 400); // >1 year
        let age = calculate_age(&entry, OffsetDateTime::now_utc());
        assert_eq!(age, AgeBucket::Years(1));
    }
}
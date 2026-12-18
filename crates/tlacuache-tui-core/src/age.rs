//! Relative age, shared with the GUI (ADR-018, 11.3): the same buckets
//! (`tlacuache_core::age`) and the same compact text.

use time::OffsetDateTime;

pub use tlacuache_core::age::{Age, AgeBucket, AgeUnit};

use super::entry::FileEntry;

/// Age of `entry` seen from `now`
pub fn calculate_age(entry: &FileEntry, now: OffsetDateTime) -> Age {
    Age::between(entry.modified.into(), now.into())
}

/// Compact text, as in the GUI: `ahora · 12min · 2h · 3d · 3M · 1a`
pub fn age_text(age: &Age) -> String {
    let n = age.amount;
    match age.unit {
        AgeUnit::Now => "ahora".to_owned(),
        AgeUnit::Minutes => format!("{n}min"),
        AgeUnit::Hours => format!("{n}h"),
        AgeUnit::Days => format!("{n}d"),
        AgeUnit::Months => format!("{n}M"),
        AgeUnit::Years => format!("{n}a"),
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

    /// Same text and buckets as the GUI
    #[test]
    fn text_and_buckets_match_the_gui() {
        const DAY: i64 = 86400;
        let now = OffsetDateTime::now_utc();
        for (secs, bucket, text) in [
            (30, AgeBucket::Hour, "ahora"),
            (120, AgeBucket::Hour, "2min"),
            (7200, AgeBucket::Hour, "2h"),
            (3 * DAY, AgeBucket::Day, "3d"),
            (12 * DAY, AgeBucket::Week, "12d"),
            (90 * DAY, AgeBucket::Month, "3M"),
            (400 * DAY, AgeBucket::Year, "1a"),
        ] {
            let mut entry = make_entry(0);
            entry.modified = now - Duration::seconds(secs);
            let age = calculate_age(&entry, now);
            assert_eq!(age.bucket, bucket, "{secs}");
            assert_eq!(age_text(&age), text, "{secs}");
        }
    }

    #[test]
    fn future_dates_count_as_now() {
        let now = OffsetDateTime::now_utc();
        let mut entry = make_entry(0);
        entry.modified = now + Duration::seconds(30);
        assert_eq!(age_text(&calculate_age(&entry, now)), "ahora");
    }
}

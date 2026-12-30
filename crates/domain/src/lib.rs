//! Rules used by the API and scheduled workers. All time is injected by the caller.
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;

pub mod journal;

pub const INVITE_LIMIT: i64 = 5;

pub fn day_at(now: DateTime<Utc>, zone: &str) -> Option<NaiveDate> {
    Some(now.with_timezone(&zone.parse::<Tz>().ok()?).date_naive())
}

/// Round up so that a timer never reaches zero before its persisted deadline.
pub fn remaining(end: DateTime<Utc>, now: DateTime<Utc>) -> i32 {
    let delta = end - now;
    let seconds = delta.num_seconds() + i64::from(delta.subsec_nanos() > 0);
    seconds.clamp(0, i32::MAX as i64) as i32
}

pub fn transition(status: &str, action: &str) -> Option<&'static str> {
    match (status, action) {
        ("active", "pause") => Some("paused"),
        ("paused", "resume") => Some("active"),
        ("paused" | "active", "skip") => Some("skipped"),
        ("paused" | "active", "cancel" | "reset") => Some("cancelled"),
        ("active", "complete") => Some("completed"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;

    #[test]
    fn user_day_does_not_follow_the_database_date() {
        let instant = "2026-12-31T16:05:00Z".parse().unwrap();
        assert_eq!(
            day_at(instant, "Asia/Kuala_Lumpur").unwrap().to_string(),
            "2027-01-01"
        );
        assert_eq!(
            day_at(instant, "America/New_York").unwrap().to_string(),
            "2026-12-31"
        );
        assert!(day_at(instant, "Moon").is_none());
    }

    #[test]
    fn a_late_wakeup_never_overcounts_or_wraps() {
        let end: DateTime<Utc> = "2026-12-31T16:05:00Z".parse().unwrap();
        assert_eq!(remaining(end, end - TimeDelta::milliseconds(5)), 1);
        assert_eq!(remaining(end, end - TimeDelta::seconds(100)), 100);
        assert_eq!(remaining(end, end), 0);
        assert_eq!(remaining(end, end + TimeDelta::hours(9)), 0);
    }

    #[test]
    fn skip_never_turns_into_a_completion() {
        assert_eq!(transition("active", "skip"), Some("skipped"));
        assert_eq!(transition("paused", "resume"), Some("active"));
        assert_eq!(transition("active", "reset"), Some("cancelled"));
        for terminal in ["cancelled", "skipped", "completed"] {
            assert_eq!(transition(terminal, "complete"), None);
        }
        assert_eq!(transition("paused", "pause"), None);
    }
}

pub fn default_presets() -> Vec<lumina_contracts::FocusPreset> {
    vec![lumina_contracts::FocusPreset {
        name: "Classic".into(),
        work_seconds: 25 * 60,
        short_seconds: 5 * 60,
        long_seconds: 15 * 60,
        interval: 4,
    }]
}

pub fn valid_settings(settings: &lumina_contracts::FocusSettings) -> bool {
    usize::try_from(settings.selected)
        .ok()
        .and_then(|i| settings.presets.get(i))
        .is_some()
        && settings.presets.iter().all(|p| {
            !p.name.trim().is_empty()
                && p.interval > 0
                && [p.work_seconds, p.short_seconds, p.long_seconds]
                    .into_iter()
                    .all(|s| (1..=14400).contains(&s))
        })
}

#[cfg(test)]
mod preset_tests {
    use super::*;
    #[test]
    fn reject_invalid_durations_and_selection() {
        let mut s = lumina_contracts::FocusSettings {
            presets: default_presets(),
            selected: 0,
            version: 1,
        };
        assert!(valid_settings(&s));
        s.selected = -1;
        assert!(!valid_settings(&s));
        s.selected = 0;
        s.presets[0].short_seconds = 14401;
        assert!(!valid_settings(&s));
    }
}

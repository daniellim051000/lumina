use lumina_contracts::{DaySummary, Entry, Focus, FocusSession, Profile, Project, Task};
use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub struct Snapshot {
    pub profile: Option<Profile>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub projects: Vec<Project>,
    pub focus: Option<Focus>,
    #[serde(default)]
    pub days: Vec<DaySummary>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub history: Vec<FocusSession>,
    #[serde(default)]
    pub today: String,
    #[serde(default)]
    pub date_label: String,
    #[serde(default)]
    pub ready: bool,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn visible(task: &Task, page: &str, today: &str, query: &str) -> bool {
    let matches = |s: &str| s.to_lowercase().contains(&query.to_lowercase());
    if !query.is_empty() {
        return matches(&task.title)
            || matches(&task.notes)
            || task.labels.iter().any(|s| matches(s));
    }
    let dates = [task.scheduled_on.as_deref(), task.due_on.as_deref()];
    match page {
        "Today" => {
            dates
                .into_iter()
                .flatten()
                .any(|d| d == today || (!task.completed && d < today))
                || task
                    .completed_at
                    .as_deref()
                    .is_some_and(|d| d.starts_with(today))
        }
        "Inbox" => task.scheduled_on.is_none() && task.project_id.is_none(),
        "Upcoming" => dates.into_iter().flatten().any(|d| d > today) && !task.completed,
        id => task.project_id.as_deref() == Some(id),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Task {
        serde_json::from_str(r#"{"id":"1","title":"Read brief","notes":"","labels":["Studio"],"completed":false,"priority":0,"recurrence":"none","version":1,"created_by":"u","due_on":"2026-05-10"}"#).unwrap()
    }
    #[test]
    fn overdue_and_done() {
        let mut t = sample();
        assert!(visible(&t, "Today", "2026-05-11", ""));
        t.completed = true;
        assert!(!visible(&t, "Today", "2026-05-11", ""));
    }
    #[test]
    fn search_and_scope() {
        let t = sample();
        assert!(visible(&t, "Inbox", "", "studio"));
        assert!(!visible(&t, "team", "", ""));
        assert!(visible(&t, "Upcoming", "2026-05-09", ""));
    }
}

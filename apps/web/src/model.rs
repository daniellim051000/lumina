#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate};
use lumina_contracts::{DaySummary, Focus, FocusSession, Profile, Project, Task};
use std::{cmp::Reverse, collections::BTreeSet};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub profile: Option<Profile>,
    pub tasks: Vec<Task>,
    pub projects: Vec<Project>,
    pub invites_left: i32,
    pub focus: Option<Focus>,
    pub days: Vec<DaySummary>,
    pub history: Vec<FocusSession>,
    pub today: String,
    pub date_label: String,
    pub ready: bool,
}

pub type GroupKey = (i32, String, String);
pub const STATUS: [&str; 3] = ["To do", "In progress", "Done"];
pub const PRIORITY: [&str; 5] = ["None", "Urgent", "High", "Medium", "Low"];
pub const GROUPS: [&str; 6] = ["Date", "Project", "Status", "Priority", "Assignee", "None"];
pub const SORTS: [&str; 5] = ["Date", "Deadline", "Priority", "Title", "Newest"];
pub const DATES: [&str; 7] = [
    "All",
    "Overdue",
    "Today",
    "Tomorrow",
    "Upcoming",
    "No date",
    "Custom range",
];
pub const STATES: [&str; 5] = [
    "All open",
    "To do",
    "In progress",
    "Done",
    "All including completed",
];

#[derive(Debug, Clone, PartialEq)]
pub struct TaskView {
    pub layout: &'static str,
    pub scope: String,
    pub search: String,
    pub status: &'static str,
    pub date: &'static str,
    pub start: String,
    pub end: String,
    pub priority: &'static str,
    pub assignee: String,
    pub labels: BTreeSet<String>,
    pub group: &'static str,
    pub sort: &'static str,
    pub collapsed: BTreeSet<GroupKey>,
    pub week: bool,
    pub anchor: Option<NaiveDate>,
    pub drawer: bool,
}
impl Default for TaskView {
    fn default() -> Self {
        Self {
            layout: "List",
            scope: String::new(),
            search: String::new(),
            status: STATES[0],
            date: DATES[0],
            start: String::new(),
            end: String::new(),
            priority: "All",
            assignee: String::new(),
            labels: BTreeSet::new(),
            group: GROUPS[0],
            sort: SORTS[0],
            collapsed: BTreeSet::new(),
            week: false,
            anchor: None,
            drawer: false,
        }
    }
}
pub fn status(t: &Task) -> &'static str {
    if t.completed {
        STATUS[2]
    } else if t.in_progress.unwrap_or(false) {
        STATUS[1]
    } else {
        STATUS[0]
    }
}
pub fn date(t: &Task) -> Option<&str> {
    [t.scheduled_on.as_deref(), t.due_on.as_deref()]
        .into_iter()
        .flatten()
        .min()
}
fn priority(t: &Task) -> i32 {
    if t.priority == 0 { 5 } else { t.priority }
}
fn last<T: Ord>(value: Option<T>) -> (bool, Option<T>) {
    (value.is_none(), value)
}

impl Snapshot {
    pub fn scope_name(&self, id: Option<&str>) -> String {
        id.map(|id| {
            self.projects
                .iter()
                .find(|p| p.id == id)
                .map_or_else(|| "Unavailable project".into(), |p| p.name.clone())
        })
        .unwrap_or_else(|| "Personal".into())
    }
    pub fn assignee(&self, t: &Task) -> String {
        self.projects
            .iter()
            .find(|p| Some(&p.id) == t.project_id.as_ref())
            .and_then(|p| {
                p.members
                    .iter()
                    .find(|m| Some(&m.id) == t.assignee_id.as_ref())
            })
            .map_or_else(|| "Unassigned".into(), |m| m.name.clone())
    }
    pub fn progress(&self) -> (i64, i64) {
        let done = self
            .days
            .iter()
            .find(|d| d.date == self.today)
            .map_or(0, |d| d.completed);
        (
            done,
            done + self
                .tasks
                .iter()
                .filter(|t| !t.completed && date(t).is_some_and(|d| d <= self.today.as_str()))
                .count() as i64,
        )
    }
}
impl TaskView {
    pub fn project(&self) -> Option<String> {
        (!matches!(self.scope.as_str(), "" | "personal")).then(|| self.scope.clone())
    }
    pub fn completed(&self) -> bool {
        matches!(self.status, "Done" | "All including completed")
    }
    pub fn filtered(&self) -> bool {
        self.status != STATES[0]
            || self.date != DATES[0]
            || self.priority != "All"
            || !self.assignee.is_empty()
            || !self.labels.is_empty()
    }
    pub fn items<'a>(&self, s: &'a Snapshot) -> Vec<&'a Task> {
        let today = s.today.as_str();
        let tomorrow = today
            .parse::<NaiveDate>()
            .ok()
            .and_then(|d| d.succ_opt())
            .map(|d| d.to_string());
        let query = self.search.trim().to_lowercase();
        let contains = |v: &str| v.to_lowercase().contains(&query);
        let mut items = s
            .tasks
            .iter()
            .filter(|t| {
                let d = date(t);
                (match self.scope.as_str() {
                    "" => true,
                    "personal" => t.project_id.is_none(),
                    id => t.project_id.as_deref() == Some(id),
                }) && (match self.status {
                    "All open" => !t.completed,
                    "All including completed" => true,
                    v => status(t) == v,
                }) && (match self.date {
                    "Overdue" => d.is_some_and(|v| v < today),
                    "Today" => d == Some(today),
                    "Tomorrow" => d == tomorrow.as_deref(),
                    "Upcoming" => d.is_some_and(|v| v > today),
                    "No date" => d.is_none(),
                    "Custom range" => d.is_some_and(|v| {
                        (self.start.is_empty() || v >= self.start.as_str())
                            && (self.end.is_empty() || v <= self.end.as_str())
                    }),
                    _ => true,
                }) && (self.priority == "All" || self.priority == PRIORITY[t.priority as usize])
                    && (match self.assignee.as_str() {
                        "" => true,
                        "unassigned" => t.assignee_id.is_none(),
                        "self" => s
                            .profile
                            .as_ref()
                            .is_some_and(|p| Some(&p.id) == t.assignee_id.as_ref()),
                        id => t.assignee_id.as_deref() == Some(id),
                    })
                    && (self.labels.is_empty() || t.labels.iter().any(|l| self.labels.contains(l)))
                    && (query.is_empty()
                        || contains(&t.title)
                        || contains(&t.notes)
                        || t.labels.iter().any(|l| contains(l)))
            })
            .collect::<Vec<_>>();
        // Stable secondary ordering applies to every sort, including missing values.
        items.sort_by_cached_key(|t| (t.title.to_lowercase(), &t.id));
        match self.sort {
            "Date" => items.sort_by_key(|t| last(date(t))),
            "Deadline" => items.sort_by_key(|t| last(t.due_on.as_deref())),
            "Priority" => items.sort_by_key(|t| priority(t)),
            "Newest" => items.sort_by_cached_key(|t| {
                Reverse(
                    t.created_at
                        .as_deref()
                        .and_then(|d| DateTime::parse_from_rfc3339(d).ok()),
                )
            }),
            _ => {}
        }
        items
    }
    pub fn group_key(&self, s: &Snapshot, t: &Task) -> GroupKey {
        let mut id = String::new();
        let (rank, name) = match self.group {
            "Date" => match date(t) {
                Some(d) if d < s.today.as_str() => (0, "Overdue".to_string()),
                Some(d) if d == s.today => (1, "Today".into()),
                Some(_) => (2, "Upcoming".into()),
                None => (3, "No date".into()),
            },
            "Project" => {
                id = t.project_id.clone().unwrap_or_default();
                (0, s.scope_name(t.project_id.as_deref()))
            }
            "Assignee" => {
                id = t.assignee_id.clone().unwrap_or_default();
                (0, s.assignee(t))
            }
            "Priority" => (priority(t), PRIORITY[t.priority as usize].into()),
            "Status" => (
                STATUS.iter().position(|v| *v == status(t)).unwrap() as i32,
                status(t).into(),
            ),
            _ => (0, "Tasks".into()),
        };
        (rank, name, id)
    }
    pub fn calendar(&self, s: &Snapshot) -> (NaiveDate, NaiveDate, i64) {
        let anchor = self
            .anchor
            .unwrap_or_else(|| s.today.parse().expect("profile date"));
        let first = if self.week {
            anchor
        } else {
            anchor.with_day(1).unwrap()
        };
        let start = s.profile.as_ref().map_or(1, |p| p.week_start) as i64;
        let offset = (i64::from(first.weekday().num_days_from_sunday()) - start).rem_euclid(7);
        let days = if self.week {
            7
        } else {
            ((first + Months::new(1) - first).num_days() + offset + 6) / 7 * 7
        };
        (anchor, first - Duration::days(offset), days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    fn fixture() -> (Snapshot, Value) {
        let f: Value =
            serde_json::from_str(include_str!("../../../contracts/fixtures/tasks-v1.json"))
                .unwrap();
        let s = Snapshot {
            today: f["today"].as_str().unwrap().into(),
            tasks: serde_json::from_value(f["tasks"].clone()).unwrap(),
            ..Default::default()
        };
        (s, f["expected"].clone())
    }
    #[test]
    fn shared_contract() {
        let (s, expected) = fixture();
        for (case, ids) in expected.as_object().unwrap() {
            let mut v = TaskView {
                group: "None",
                ..Default::default()
            };
            match case.as_str() {
                "today" => v.date = "Today",
                "upcoming" => v.date = "Upcoming",
                "overdue" => v.date = "Overdue",
                "no_date" => v.date = "No date",
                "in_progress" => v.status = "In progress",
                "done" => v.status = "Done",
                "personal" => v.scope = "personal".into(),
                "studio_field" | "studio_nursery" => {
                    v.scope = "studio".into();
                    v.search = case[7..].into()
                }
                other => {
                    v.sort = SORTS
                        .into_iter()
                        .find(|name| name.eq_ignore_ascii_case(other))
                        .unwrap()
                }
            }
            assert_eq!(
                serde_json::json!(v.items(&s).iter().map(|t| &t.id).collect::<Vec<_>>()),
                *ids,
                "{case}"
            );
        }
    }
    #[test]
    fn intersections_and_boundaries() {
        let (s, _) = fixture();
        let mut v = TaskView {
            date: "Custom range",
            start: s.today.clone(),
            end: "2026-12-31".into(),
            labels: ["Field".into(), "Writing".into()].into(),
            ..Default::default()
        };
        assert_eq!(v.items(&s)[0].id, "b");
        v.assignee = "unassigned".into();
        assert!(v.items(&s).is_empty());
        v.labels.clear();
        assert_eq!(v.items(&s)[0].id, "f");
        assert_eq!(s.progress(), (0, 3));
        v.week = true;
        assert_eq!(v.calendar(&s).1.to_string(), "2026-12-28");
    }

    #[test]
    fn old_payloads_and_equal_titles() {
        let (mut s, _) = fixture();
        s.tasks.truncate(2);
        s.tasks[0].title = "same".into();
        s.tasks[1].title = "Same".into();
        s.tasks[0].created_at = None;
        s.tasks[0].in_progress = None;
        s.tasks[1].scheduled_on = None;
        s.tasks[1].due_on = s.tasks[0].due_on.clone();
        s.tasks.reverse();
        let mut view = TaskView::default();
        assert_eq!(view.items(&s)[0].id, "a");
        view.sort = "Newest";
        let rows = view.items(&s);
        assert_eq!(rows[1].id, "a");
        assert_eq!(status(rows[1]), "To do");
        s.tasks[0].completed = true;
        assert_eq!(status(&s.tasks[0]), "Done");
    }
    #[test]
    fn month_spans_whole_weeks() {
        let (s, _) = fixture();
        let mut v = TaskView {
            anchor: "2026-08-31".parse().ok(),
            ..Default::default()
        };
        assert_eq!(v.calendar(&s).2, 42);
        v.anchor = "2027-02-14".parse().ok();
        assert_eq!(v.calendar(&s).2, 28);
    }
}

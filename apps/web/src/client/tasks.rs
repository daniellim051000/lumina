use super::{api, forms::*, state::Client};
use crate::model::visible;
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::*;
use wasm_bindgen::JsCast;

pub fn draft_key(id: Option<&str>, parent: Option<&str>) -> String {
    match (id, parent) {
        (Some(id), _) => format!("task.{id}"),
        (_, Some(parent)) => format!("task.child.{parent}"),
        _ => "task.new".into(),
    }
}
fn create(c: Client, title: String) -> TaskInput {
    let page = c.page.get_untracked();
    let (scheduled_on, project_id) = c.data.with_untracked(|s| {
        let date = match page.as_str() {
            "Today" => Some(s.today.clone()),
            "Upcoming" => s
                .today
                .parse::<chrono::NaiveDate>()
                .ok()
                .and_then(|d| d.succ_opt())
                .map(|d| d.to_string()),
            _ => None,
        };
        (
            date,
            s.projects
                .iter()
                .find(|p| p.id == page)
                .map(|p| p.id.clone()),
        )
    });
    TaskInput {
        title,
        notes: String::new(),
        completed: false,
        in_progress: None,
        project_id,
        assignee_id: None,
        parent_id: None,
        labels: vec![],
        priority: 0,
        scheduled_on,
        due_on: None,
        reminder_at: None,
        recurrence: "none".into(),
        version: None,
    }
}
fn input(t: &Task) -> TaskInput {
    TaskInput {
        title: t.title.clone(),
        notes: t.notes.clone(),
        completed: t.completed,
        in_progress: t.in_progress,
        project_id: t.project_id.clone(),
        assignee_id: t.assignee_id.clone(),
        parent_id: t.parent_id.clone(),
        labels: t.labels.clone(),
        priority: t.priority,
        scheduled_on: t.scheduled_on.clone(),
        due_on: t.due_on.clone(),
        reminder_at: t.reminder_at.clone(),
        recurrence: t.recurrence.clone(),
        version: Some(t.version),
    }
}
fn get(c: Client, id: &str) -> Option<TaskInput> {
    c.data
        .with_untracked(|s| s.tasks.iter().find(|t| t.id == id).map(input))
}
async fn save(id: Option<&str>, task: TaskInput) -> api::Result {
    let _: Task = match id {
        Some(id) => api::send("PUT", &format!("/tasks/{id}"), &task).await?,
        None => api::send("POST", "/tasks", &task).await?,
    };
    Ok(())
}
pub fn toggle(c: Client, id: &str) {
    let Some(mut task) = get(c, id) else { return };
    task.completed = !task.completed;
    let id = id.to_owned();
    c.submit(async move { save(Some(&id), task).await });
}
pub fn quick(c: Client, event: web_sys::SubmitEvent) {
    let f = Fields::submit(event);
    let title = f.get("title").trim().to_owned();
    if title.is_empty() {
        c.open(Panel::Task(None, None));
        return;
    }
    let key = format!("quick.{}", c.page.get_untracked());
    let task = create(c, title.clone());
    c.submit(async move {
        save(None, task).await?;
        if c.read::<String>(&key)
            .is_some_and(|text| text.trim() == title)
        {
            c.discard(&key)
        }
        Ok(())
    });
}
fn local_time(value: &str) -> String {
    let date = js_sys::Date::new(&value.into());
    if !date.get_time().is_finite() {
        return String::new();
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes()
    )
}
fn read(f: Fields, base: &TaskInput) -> TaskInput {
    let project_id = if base.version.is_some() || base.parent_id.is_some() {
        base.project_id.clone()
    } else {
        f.opt("project_id")
    };
    let reminder_at = f
        .opt("reminder_at")
        .map(|value| String::from(js_sys::Date::new(&value.into()).to_iso_string()));
    TaskInput {
        title: f.get("title").trim().into(),
        notes: f.get("notes"),
        assignee_id: f.opt("assignee_id"),
        project_id,
        labels: f.list("labels"),
        priority: f.number("priority"),
        scheduled_on: f.opt("scheduled_on"),
        due_on: f.opt("due_on"),
        reminder_at,
        recurrence: f.get("recurrence"),
        ..base.clone()
    }
}
pub fn editor(c: Client, id: Option<String>, parent: Option<String>) -> Content {
    let key = draft_key(id.as_deref(), parent.as_deref());
    let recovered = c.read::<TaskInput>(&key);
    let quick = format!("quick.{}", c.page.get_untracked());
    let initial = if let Some(id) = id.as_ref() {
        let Some(task) = get(c, id) else {
            return content("Task unavailable", "This task is no longer available.");
        };
        task
    } else if let Some(parent) = parent.as_ref() {
        let Some(task) = get(c, parent) else {
            return content(
                "Task unavailable",
                "This parent task is no longer available.",
            );
        };
        let mut child = create(c, String::new());
        child.project_id = task.project_id;
        child.parent_id = Some(parent.clone());
        child.scheduled_on = task.scheduled_on.or(child.scheduled_on);
        child
    } else {
        create(c, c.read(&quick).unwrap_or_default())
    };
    let saved = recovered.is_some();
    let task = recovered.unwrap_or(initial);
    let title = if id.is_some() {
        "Edit task"
    } else if parent.is_some() {
        "Add subtask"
    } else {
        "New task"
    };
    let locked = id.is_some() || parent.is_some();
    let projects = c.data.with_untracked(|s| s.projects.clone());
    let selected = RwSignal::new(task.project_id.clone().unwrap_or_default());
    let assignee = task.assignee_id.clone().unwrap_or_default();
    let fields = view! {
        <label>
            "Task name"
            <input autofocus name="title" prop:value=task.title.clone() required maxlength=500 />
        </label>
        <label>"Notes"<textarea name="notes" prop:value=task.notes.clone()></textarea></label>
        <div class="form-row">
            <label>
                "Scheduled"
                <input
                    type="date"
                    name="scheduled_on"
                    prop:value=task.scheduled_on.clone().unwrap_or_default()
                />
            </label>
            <label>
                "Due"
                <input
                    type="date"
                    name="due_on"
                    prop:value=task.due_on.clone().unwrap_or_default()
                />
            </label>
        </div>
        <details>
            <summary>"Project, priority and more"</summary>
            <label>
                "Project"
                <select
                    name="project_id"
                    disabled=locked
                    on:change=move |ev| selected.set(event_target_value(&ev))
                >
                    <option value="">"Personal"</option>
                    {projects
                        .iter()
                        .map(|p| {
                            view! {
                                <option
                                    value=p.id.clone()
                                    selected=task.project_id.as_ref() == Some(&p.id)
                                >
                                    {p.name.clone()}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
            </label>
            <label>
                "Assigned to"<select name="assignee_id" disabled=move || selected.get().is_empty()>
                    <option value="">"Unassigned"</option>
                    {move || {
                        let scope = selected.get();
                        projects
                            .iter()
                            .filter(|p| p.id == scope)
                            .flat_map(|p| p.members.iter())
                            .map(|m| {
                                view! {
                                    <option value=m.id.clone() selected=m.id == assignee>
                                        {m.name.clone()}
                                    </option>
                                }
                            })
                            .collect_view()
                    }}
                </select>
            </label>
            <label>
                "Priority"
                <select name="priority">
                    {["None", "Urgent", "High", "Medium", "Low"]
                        .into_iter()
                        .enumerate()
                        .map(|(n, label)| {
                            view! {
                                <option value=n selected=task.priority == n as i32>
                                    {label}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
            </label>
            <label>
                "Labels, separated by commas"
                <input name="labels" prop:value=task.labels.join(", ") />
            </label>
            <label>
                "Repeat"
                <select name="recurrence">
                    {["none", "daily", "weekly", "monthly"]
                        .into_iter()
                        .map(|value| {
                            view! {
                                <option value=value selected=task.recurrence == value>
                                    {value}
                                </option>
                            }
                        })
                        .collect_view()}
                </select>
            </label>
            <label>
                "Reminder (device time)"
                <input
                    type="datetime-local"
                    name="reminder_at"
                    prop:value=task.reminder_at.as_deref().map(local_time).unwrap_or_default()
                />
            </label>
        </details>
    };
    let actions = id.as_ref().map(|id| {
        let children = c.data.with_untracked(|s| {
            s.tasks
                .iter()
                .filter(|t| t.parent_id.as_ref() == Some(id))
                .cloned()
                .collect::<Vec<_>>()
        });
        view! {
            <div class="actions">
                {task
                    .parent_id
                    .is_none()
                    .then(|| link(c, "Add subtask", Panel::Task(None, Some(id.clone()))))}
                {link(c, "Comments", Panel::Comments(id.clone()))}
                {delete(
                    c,
                    "Delete task",
                    task.title.clone(),
                    format!("/tasks/{id}?version={}", task.version.unwrap_or_default()),
                    Some(key.clone()),
                )}
                {children
                    .into_iter()
                    .map(|t| link(
                        c,
                        format!("Subtask · {}", t.title),
                        Panel::Task(Some(t.id), None),
                    ))
                    .collect_view()}
            </div>
        }
    });
    let discard = saved.then(|| {
        let panel = Panel::Task(id.clone(), parent);
        let key = key.clone();
        view! {
            <small>"Recovered draft from this device."</small>
            <button
                class="link"
                on:click=move |_| {
                    c.discard(&key);
                    c.open(panel.clone())
                }
            >
                "Discard draft"
            </button>
        }
    });
    let draft = task.clone();
    let cache = key.clone();
    content(
        title,
        view! {
            <form
                on:input=move |e| c.store(&cache, &read(Fields::input(e), &draft))
                on:submit=move |event| {
                    let next = read(Fields::submit(event), &task);
                    let id = id.clone();
                    let key = key.clone();
                    let quick = quick.clone();
                    c.store(&key, &next);
                    c.submit(async move {
                        save(id.as_deref(), next).await?;
                        c.discard(&key);
                        if !locked {
                            c.discard(&quick)
                        }
                        Ok(())
                    })
                }
            >
                {fields}
                <button class="primary" disabled=move || c.busy.get()>
                    "Save task"
                </button>
            </form>
            {discard}
            {actions}
        },
    )
}
pub fn bulk(c: Client) -> Content {
    let query = c.query.get_untracked();
    let page = c.page.get_untracked();
    let rows = c.data.with_untracked(|s| {
        s.tasks
            .iter()
            .filter(|t| !t.completed && visible(t, &page, &s.today, &query))
            .cloned()
            .collect::<Vec<_>>()
    });
    if rows.is_empty() {
        return content("Complete tasks", "No open tasks in this view.");
    }
    let boxes = rows
        .iter()
        .map(|t| {
            view! {
                <label class="check-label">
                    <input type="checkbox" name=t.id.clone() />
                    {t.title.clone()}
                </label>
            }
        })
        .collect_view();
    content(
        "Complete tasks",
        form(c, "Complete selected", boxes, move |f| {
            let tasks = rows
                .iter()
                .filter(|t| f.0.has(&t.id))
                .map(|t| TaskRef {
                    id: t.id.clone(),
                    version: t.version,
                })
                .collect::<Vec<_>>();
            async move {
                if tasks.is_empty() {
                    return Err("Select at least one task.".into());
                }
                api::post(
                    "/tasks/bulk",
                    &BulkTasks {
                        tasks,
                        completed: true,
                    },
                )
                .await
            }
        }),
    )
}
pub fn comments(c: Client, id: String) -> Content {
    let load = id.clone();
    spawn_local(async move {
        if let Err(e) = c.load_comments(&load).await {
            c.fail(e)
        }
    });
    let body = view! {
        <div>
            {move || {
                let rows = c.comments.get();
                if rows.is_empty() {
                    return "No comments yet.".into_any();
                }
                rows.into_iter()
                    .map(|row| {
                        view! {
                            <div>
                                <strong>{row.author.name}</strong>
                                <p>{row.body}</p>
                            </div>
                        }
                    })
                    .collect_view()
                    .into_any()
            }}
        </div>
        <form on:submit=move |event: web_sys::SubmitEvent| {
            let node = event.target().unwrap().unchecked_into::<web_sys::HtmlFormElement>();
            let body = Fields::submit(event).get("body");
            let id = id.clone();
            if c.busy.get_untracked() {
                return;
            }
            c.busy.set(true);
            spawn_local(async move {
                let result = api::send::<
                    Comment,
                >("POST", &format!("/tasks/{id}/comments"), &TextInput { body })
                    .await;
                c.busy.set(false);
                match result {
                    Ok(_) => {
                        node.reset();
                        c.error.set(None);
                        c.schedule_sync()
                    }
                    Err(e) => c.fail(e),
                }
            });
        }>
            <label>"New comment"<textarea name="body" required maxlength=5000></textarea></label>
            <button class="primary" disabled=move || c.busy.get()>
                "Post comment"
            </button>
        </form>
    };
    content("Task comments", body)
}

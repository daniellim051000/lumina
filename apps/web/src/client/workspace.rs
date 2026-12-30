use super::{
    forms::{Content, Panel, content},
    icon::icon,
    planner,
    state::Client,
    tasks,
};
use crate::model::*;
use chrono::{Datelike, Duration, Months, NaiveDate};
use leptos::prelude::*;
use lumina_contracts::{Task, TaskInput};
use std::collections::{BTreeMap, BTreeSet};

pub fn actions(c: Client) -> impl IntoView {
    view! {
        <div class="task-actions">
            <div class="segments" role="group" aria-label="Task layout">
                {["List", "Board", "Calendar"]
                    .into_iter()
                    .map(|name| {
                        view! {
                            <button
                                data-layout=name
                                aria-pressed=move || c.view.with(|v| v.layout == name).to_string()
                                on:click=move |_| c.view.update(|v| v.layout = name)
                            >
                                {icon(name)}
                                {name}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
            <button
                class="primary"
                data-do="create"
                on:click=move |_| tasks::compose(c, None, false)
            >
                {icon("plus")}
                "New task"
            </button>
        </div>
    }
}

fn choices(
    c: Client,
    name: &'static str,
    options: &'static [&'static str],
    current: fn(&TaskView) -> &'static str,
    set: impl Fn(&mut TaskView, &'static str) + 'static,
) -> impl IntoView {
    view! {
        <label class="choice">
            {name}
            <select
                aria-label=name
                prop:value=move || c.view.with(current)
                on:change=move |e| {
                    let value = event_target_value(&e);
                    if let Some(&opt) = options.iter().find(|o| **o == value) {
                        c.view.update(|v| set(v, opt))
                    }
                }
            >
                {options.iter().map(|&o| view! { <option value=o>{o}</option> }).collect_view()}
            </select>
        </label>
    }
}

pub fn filters(c: Client) -> Content {
    let s = c.data.get_untracked();
    let mut labels = c.view.with_untracked(|v| v.labels.clone());
    labels.extend(s.tasks.iter().flat_map(|t| t.labels.iter().cloned()));
    let members = s
        .projects
        .iter()
        .flat_map(|p| p.members.iter())
        .map(|m| (&m.id, &m.name))
        .collect::<BTreeMap<_, _>>();
    content(
        "Filter tasks",
        view! {
            <div class="filters">
                <div class="form-row">
                    {choices(c, "Status", &STATES, |v| v.status, |v, x| v.status = x)}
                    {choices(c, "Date", &DATES, |v| v.date, move |v, x| {
                        v.date = x;
                        if x == "Custom range" {
                            if v.start.is_empty() { v.start = s.today.clone(); }
                            if v.end.is_empty() { v.end = s.today.clone(); }
                        }
                    })}
                </div>
                <div class="form-row" hidden=move || c.view.with(|v| v.date != "Custom range")>
                    <label>
                        "From"
                        <input
                            type="date"
                            prop:value=move || c.view.with(|v| v.start.clone())
                            on:change=move |e| c.view.update(|v| v.start = event_target_value(&e))
                        />
                    </label>
                    <label>
                        "Through"
                        <input
                            type="date"
                            prop:value=move || c.view.with(|v| v.end.clone())
                            on:change=move |e| c.view.update(|v| v.end = event_target_value(&e))
                        />
                    </label>
                </div>
                <small class="late" hidden=move || c.view.with(|v| {
                    v.date != "Custom range" || v.end.is_empty() || v.start <= v.end
                })>"End date must be on or after start."</small>
                <div class="form-row">
                    {choices(
                        c,
                        "Priority",
                        &["All", "None", "Urgent", "High", "Medium", "Low"],
                        |v| v.priority,
                        |v, x| v.priority = x,
                    )}
                    <label>
                        "Assignee"
                        <select
                            aria-label="Assignee"
                            prop:value=move || c.view.with(|v| v.assignee.clone())
                            on:change=move |e| {
                                c.view.update(|v| v.assignee = event_target_value(&e))
                            }
                        >
                            <option value="">"All"</option>
                            <option value="self">"Me"</option>
                            <option value="unassigned">"Unassigned"</option>
                            {members
                                .into_iter()
                                .map(|(id, name)| {
                                    view! { <option value=id.clone()>{name.clone()}</option> }
                                })
                                .collect_view()}
                        </select>
                    </label>
                </div>
                {(!labels.is_empty())
                    .then(|| {
                        view! {
                            <fieldset>
                                <legend>"Labels · match any"</legend>
                                {labels
                                    .into_iter()
                                    .map(|label| {
                                        let check = label.clone();
                                        let text = label.clone();
                                        view! {
                                            <label class="check-label">
                                                <input
                                                    type="checkbox"
                                                    prop:checked=move || {
                                                        c.view.with(|v| v.labels.contains(&check))
                                                    }
                                                    on:change=move |e| {
                                                        c.view
                                                            .update(|v| toggle(
                                                                &mut v.labels,
                                                                label.clone(),
                                                                event_target_checked(&e),
                                                            ))
                                                    }
                                                />
                                                {text}
                                            </label>
                                        }
                                    })
                                    .collect_view()}
                            </fieldset>
                        }
                    })}
                <button class="primary" on:click=move |_| c.close()>
                    "Show tasks"
                </button>
            </div>
        },
    )
}
fn toggle<T: Ord>(set: &mut BTreeSet<T>, key: T, on: bool) {
    if on {
        set.insert(key);
    } else {
        set.remove(&key);
    }
}
fn toolbar(c: Client, s: &Snapshot) -> impl IntoView {
    let list = Memo::new(move |_| c.view.with(|v| v.layout == "List"));
    let project = Memo::new(move |_| c.view.with(TaskView::project));
    view! {
        <div class="task-toolbar">
            <div class="task-search">
                {icon("search")}
                <input
                    id="search"
                    type="search"
                    autocomplete="off"
                    aria-label="Search tasks"
                    placeholder="Search tasks"
                    prop:value=move || c.view.with(|v| v.search.clone())
                    on:input=move |e| c.view.update(|v| v.search = event_target_value(&e))
                /> <kbd>"/"</kbd>
            </div>
            <label class="scope-select">
                {icon("folder")}
                <select
                    aria-label="Project scope"
                    prop:value=move || c.view.with(|v| v.scope.clone())
                    on:change=move |e| {
                        let value = event_target_value(&e);
                        if matches!(value.as_str(), "create" | "accept") {
                            event_target::<web_sys::HtmlSelectElement>(&e)
                                .set_value(&c.view.with_untracked(|v| v.scope.clone()));
                            c.open(if value == "create" { Panel::Project(None) } else { Panel::Accept });
                        } else {
                            c.view.update(|v| v.scope = value)
                        }
                    }
                >
                    <option value="">"All projects"</option>
                    <option value="personal">"Personal"</option>
                    {s
                        .projects
                        .iter()
                        .map(|p| view! { <option value=p.id.clone()>{p.name.clone()}</option> })
                        .collect_view()}
                    <option value="create">"+ Create project"</option>
                    <option value="accept">"Accept invitation"</option>
                </select>
            </label>
            {move || {
                project
                    .get()
                    .map(|id| {
                        view! {
                            <button
                                data-do="project"
                                class="quiet"
                                on:click=move |_| c.open(Panel::Manage(id.clone()))
                            >
                                {icon("settings")}
                                "Manage project"
                            </button>
                        }
                    })
            }}
            <button
                class="quiet"
                data-do="filter"
                class:applied=move || c.view.with(TaskView::filtered)
                on:click=move |_| c.open(Panel::Filters)
            >
                {icon("filter")}
                "Filter"
            </button>
            <div class="task-choice">
                {icon("sort")}{choices(c, "Sort", &SORTS, |v| v.sort, |v, x| v.sort = x)}
            </div>
            <div class="task-choice" hidden=move || !list.get()>
                {icon("group")}
                {choices(
                    c,
                    "Group",
                    &GROUPS,
                    |v| v.group,
                    |v, x| {
                        v.group = x;
                        v.collapsed.clear()
                    },
                )}
            </div>
        </div>
        <div class="task-options">
            <label>
                <input
                    type="checkbox"
                    prop:checked=move || c.view.with(TaskView::completed)
                    on:change=move |e| {
                        c.view
                            .update(|v| {
                                v.status = if event_target_checked(&e) {
                                    STATES[4]
                                } else {
                                    STATES[0]
                                };
                            })
                    }
                />
                "Show completed"
            </label>
            <button
                class="link"
                data-do="reset"
                on:click=move |_| {
                    c.view.set(TaskView::default());
                    c.tools.set(false)
                }
            >
                "Reset"
            </button>
            <button
                class="quiet"
                data-do="daily"
                aria-expanded=move || c.tools.get().to_string()
                on:click=move |_| c.tools.update(|x| *x = !*x)
            >
                {icon("Today")}
                "Daily tools"
                {icon("down")}
            </button>
        </div>
    }
}

fn recovery(c: Client, s: &Snapshot) -> impl IntoView {
    let mut drafts = Vec::new();
    let today = s.today.parse::<NaiveDate>().unwrap();
    for name in ["Today", "Inbox", "Upcoming"]
        .into_iter()
        .chain(s.projects.iter().map(|p| p.id.as_str()))
    {
        let quick = format!("quick.{name}");
        if c.read::<String>(&quick).is_none_or(|v| v.trim().is_empty()) {
            continue;
        }
        let day = match name {
            "Today" => Some(today),
            "Upcoming" => today.succ_opt(),
            _ => None,
        }
        .map(|d| d.to_string());
        let project = s.projects.iter().find(|p| p.id == name);
        let label = project.map_or(name, |p| &p.name).to_string();
        drafts.push((
            label,
            tasks::Compose {
                key: format!("task.recover.{name}"),
                project: project.map(|p| p.id.clone()),
                day,
                quick: Some(quick),
            },
        ));
    }
    if let Some(old) = c.read::<TaskInput>("task.new") {
        drafts.push((
            s.scope_name(old.project_id.as_deref()),
            tasks::Compose {
                key: "task.new".into(),
                project: old.project_id,
                day: None,
                quick: None,
            },
        ));
    }
    (!drafts.is_empty()).then(||view! {
        <div class="recovery">
            "Saved drafts"
            {drafts
                .into_iter()
                .map(|(label, seed)| {
                    view! {
                        <button class="link" on:click=move |_| c.open(Panel::Compose(seed.clone()))>
                            {format!("Recover · {label}")}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    })
}

pub fn render(c: Client, s: &Snapshot) -> AnyView {
    let snapshot = s.clone();
    let scope = Memo::new(move |_| c.view.with(TaskView::project));
    let list = Memo::new(move |_| c.view.with(|v| v.layout == "List"));
    let scopes = s.clone();
    view! {
        <section class="agenda">
            {toolbar(c, s)} {recovery(c, s)}
            <div class:day-layout=move || list.get() && c.tools.get()>
                <div class="task-feed">
                    {move || list.get().then(|| inline(c, &scopes, scope.get()))}
                    {move || {
                        let v = c.view.get();
                        let items = v.items(&snapshot);
                        match v.layout {
                            "Board" => board(c, &snapshot, &v, &items),
                            "Calendar" => calendar(c, &snapshot, &v, &items),
                            _ => groups(c, &snapshot, &v, &items),
                        }
                    }}
                </div>
                <div class="daily" hidden=move || !c.tools.get()>
                    <button
                        class="daily-close"
                        aria-label="Close daily tools"
                        on:click=move |_| c.tools.set(false)
                    >
                        "×"
                    </button>
                    {planner::daily(s)}
                </div>
            </div>
        </section>
    }
    .into_any()
}
fn inline(c: Client, s: &Snapshot, project: Option<String>) -> impl IntoView + use<> {
    let key = tasks::quick_key(project.as_deref());
    let scope = s.scope_name(project.as_deref());
    let draft = c.read::<String>(&key).unwrap_or_default();
    view! {
        <div class="quick-row">
            <form
                id="quick-add"
                class="add-inline"
                on:submit=move |e| tasks::quick(c, e, project.clone())
            >
                <button aria-label="Add task">{icon("plus")}</button>
                <input
                    id="quick-title"
                    name="title"
                    aria-label="New task"
                    placeholder=format!("Add a task to {scope}")
                    prop:value=draft
                    maxlength="500"
                    autocomplete="off"
                    on:input=move |e| c.store(&key, &event_target_value(&e))
                />
                <button
                    type="button"
                    aria-label="Add task details"
                    on:click=move |_| tasks::compose(c, None, true)
                >
                    {icon("settings")}
                </button>
            </form>
            <button
                class="quiet"
                data-do="bulk"
                aria-label="Select tasks for bulk completion"
                title="Complete multiple tasks"
                on:click=move |_| c.open(Panel::Bulk)
            >
                {icon("bulk")}
            </button>
        </div>
    }
}

fn groups(c: Client, s: &Snapshot, v: &TaskView, items: &[&Task]) -> AnyView {
    if items.is_empty() {
        return planner::empty(
            "leaf",
            "A little breathing room",
            "Add a task or reset your filters.",
        )
        .into_any();
    }
    let mut groups = BTreeMap::<GroupKey, Vec<&Task>>::new();
    for &t in items {
        groups.entry(v.group_key(s, t)).or_default().push(t)
    }
    groups.into_iter().map(|(key,tasks)|{
        let id=key.clone();
        let folded=v.collapsed.contains(&id);
        view! {
            <section class="group">
                <h3>
                    <button
                        aria-expanded=(!folded).to_string()
                        on:click=move |_| {
                            c.view.update(|v| toggle(&mut v.collapsed, id.clone(), !folded))
                        }
                    >
                        {icon(if folded { "chevron" } else { "down" })}
                        {key.1}
                        <span>{tasks.len()}</span>
                    </button>
                </h3>
                {(!folded).then(|| tasks.into_iter().map(|t| card(c, s, t, false)).collect_view())}
            </section>
        }
    }).collect_view().into_any()
}

fn short(d: &str) -> String {
    d.parse::<NaiveDate>()
        .map(|d| d.format("%b %-d").to_string())
        .unwrap_or_else(|_| d.to_owned())
}
fn open(c: Client, t: &Task) -> impl Fn(web_sys::MouseEvent) + use<> {
    let id = t.id.clone();
    move |_| c.open(Panel::Task(Some(id.clone()), None))
}
fn card(c: Client, s: &Snapshot, t: &Task, board: bool) -> impl IntoView + use<> {
    let project = s
        .projects
        .iter()
        .find(|p| Some(&p.id) == t.project_id.as_ref());
    let color = project.map_or_else(|| "var(--muted)".into(), |p| p.color.clone());
    let progress = status(t) == "In progress";
    let priority = PRIORITY[t.priority as usize];
    let complete = t.clone();
    let change = t.clone();
    let current = status(t);
    view! {
        <article
            class="task"
            class:done=t.completed
            class:started=progress
            data-task=t.id.clone()
            draggable=board.to_string()
            on:dragstart=drag(c, t)
            on:dragend=move |_| c.dragging.set_value(None)
        >
            <button
                class="complete"
                data-do="toggle"
                data-id=t.id.clone()
                aria-label=format!(
                    "{} {}",
                    if t.completed { "Reopen" } else { "Complete" },
                    t.title,
                )
                on:click=move |_| tasks::transition(
                    c,
                    &complete,
                    if complete.completed { "To do" } else { "Done" },
                )
            >
                {t.completed.then(|| icon("check"))}
            </button>
            <button class="task-body" data-do="task" data-id=t.id.clone() on:click=open(c, t)>
                <strong>{if t.parent_id.is_some() { "↳ " } else { "" }}{t.title.clone()}</strong>
                <span class="task-meta">
                    <span class="scope">
                        <i style:background=color></i>
                        {s.scope_name(t.project_id.as_deref())}
                    </span>
                    {(board || t.assignee_id.is_some())
                        .then(|| view! { <span>{s.assignee(t)}</span> })}
                    {(!board && progress)
                        .then(|| view! { <span class="started-label">"In progress"</span> })}
                    {t
                        .labels
                        .iter()
                        .map(|l| view! { <span class="tag">{l.clone()}</span> })
                        .collect_view()}
                    {t
                        .scheduled_on
                        .as_deref()
                        .map(|d| {
                            view! {
                                <span title=d
                                    .to_owned()>
                                    {if d == s.today { "Today".into() } else { short(d) }}
                                </span>
                            }
                        })}
                    {t
                        .due_on
                        .as_deref()
                        .filter(|d| Some(*d) != t.scheduled_on.as_deref())
                        .map(|d| {
                            view! {
                                <span
                                    class="due"
                                    class:late=d < s.today.as_str()
                                    title=d.to_owned()
                                >
                                    {format!("Due {}", short(d))}
                                </span>
                            }
                        })}
                    {(board && date(t).is_none()).then_some("No date")}
                </span>
            </button>
            {(board || t.priority != 0)
                .then(|| {
                    view! {
                        <span class=format!(
                            "priority p{}",
                            t.priority,
                        )>{icon("flag")}{priority}</span>
                    }
                })}
            {board
                .then(|| {
                    view! {
                        <select
                            class="move-status"
                            aria-label=format!("Status for {}", t.title)
                            on:change=move |e| {
                                let next = event_target_value(&e);
                                event_target::<web_sys::HtmlSelectElement>(&e).set_value(current);
                                tasks::transition(c, &change, &next)
                            }
                        >
                            {STATUS
                                .into_iter()
                                .map(|name| {
                                    view! { <option selected=name == current>{name}</option> }
                                })
                                .collect_view()}
                        </select>
                    }
                })}
        </article>
    }
}
fn drag(c: Client, t: &Task) -> impl Fn(web_sys::DragEvent) + use<> {
    let task = t.clone();
    move |e| {
        if let Some(data) = e.data_transfer() {
            data.set_effect_allowed("move");
            let _ = data.set_data("application/x-lumina-task", &task.id);
            c.dragging.set_value(Some(task.clone()))
        }
    }
}
fn drop_hint(e: &web_sys::DragEvent, active: bool) {
    use wasm_bindgen::JsCast;
    if let Some(el) = e
        .current_target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    {
        let _ = el.class_list().toggle_with_force("drop-here", active);
    }
}
fn drag_over(e: web_sys::DragEvent) {
    e.prevent_default();
    drop_hint(&e, true)
}
fn dragged(c: Client, e: web_sys::DragEvent) -> Option<Task> {
    e.prevent_default();
    drop_hint(&e, false);
    let t = c.dragging.get_value()?;
    c.dragging.set_value(None);
    if e.data_transfer()?
        .get_data("application/x-lumina-task")
        .ok()?
        != t.id
    {
        return None;
    }
    if !c.data.with_untracked(|s| {
        s.tasks
            .iter()
            .any(|current| current.id == t.id && current.version == t.version)
    }) {
        c.notify("Task changed. Try the move again.");
        return None;
    }
    Some(t)
}
fn board(c: Client, s: &Snapshot, v: &TaskView, items: &[&Task]) -> AnyView {
    view! {
        <div class="board">
            {STATUS
                .into_iter()
                .map(|name| {
                    let cards = items.iter().filter(|t| status(t) == name).collect::<Vec<_>>();
                    let empty = cards.is_empty();
                    view! {
                        <section
                            class="lane"
                            data-lane=name
                            aria-label=name
                            on:dragover=drag_over
                            on:dragleave=move |e| drop_hint(&e, false)
                            on:drop=move |e| {
                                if let Some(t) = dragged(c, e) {
                                    tasks::transition(c, &t, name)
                                }
                            }
                        >
                            <h3>
                                <i></i>
                                {name}
                                <span>{cards.len()}</span>
                            </h3>
                            {cards.into_iter().map(|t| card(c, s, t, true)).collect_view()}
                            {if name == "Done" && !v.completed() {
                                view! {
                                    <button
                                        class="reveal"
                                        on:click=move |_| c.view.update(|v| v.status = STATES[4])
                                    >
                                        "Show completed"
                                    </button>
                                }
                                    .into_any()
                            } else if empty {
                                view! { <p>"Drop tasks here"</p> }.into_any()
                            } else {
                                ().into_any()
                            }}
                        </section>
                    }
                })
                .collect_view()}
        </div>
    }
    .into_any()
}

fn chip(c: Client, t: &Task) -> impl IntoView {
    view! {
        <button
            class=format!("calendar-task p{}", t.priority)
            class:done=t.completed
            data-id=t.id.clone()
            title=t.title.clone()
            draggable="true"
            on:click=open(c, t)
            on:dragstart=drag(c, t)
            on:dragend=move |_| c.dragging.set_value(None)
        >
            {t.title.clone()}
            {t
                .due_on
                .as_deref()
                .filter(|d| Some(*d) != date(t))
                .map(|d| view! { <small>{format!("Due {}", short(d))}</small> })}
        </button>
    }
}
pub fn day_tasks(c: Client, day: NaiveDate) -> Content {
    let s = c.data.get_untracked();
    let v = c.view.get_untracked();
    let key = day.to_string();
    let rows = v
        .items(&s)
        .into_iter()
        .filter(|t| date(t) == Some(&key))
        .map(|t| card(c, &s, t, false))
        .collect_view();
    content(
        day.format("%A, %B %-d").to_string(),
        view! {
            {rows}
            <button
                class="primary day-add"
                on:click=move |_| tasks::compose(c, Some(key.clone()), false)
            >
                {icon("plus")}
                "New task"
            </button>
        },
    )
}

fn day_cell(
    c: Client,
    s: &Snapshot,
    anchor: NaiveDate,
    day: NaiveDate,
    items: &[&Task],
    week: bool,
) -> impl IntoView {
    let key = day.to_string();
    let tasks = items
        .iter()
        .filter(|t| date(t) == Some(&key))
        .collect::<Vec<_>>();
    let add = key.clone();
    let limit = if week { tasks.len() } else { 3 };
    view! {
        <div
            class="day"
            class:outside=!week && anchor.month() != day.month()
            class:today=key == s.today
            data-day=key.clone()
            on:dragover=drag_over
            on:dragleave=move |e| drop_hint(&e, false)
            on:drop=move |e| {
                if let Some(t) = dragged(c, e) {
                    tasks::schedule(c, &t, &key)
                }
            }
        >
            <button
                class="day-number"
                aria-label=format!("New task on {day}")
                on:click=move |_| tasks::compose(c, Some(add.clone()), false)
            >
                <span>{day.day()}</span>
                {week.then(|| view! { <b>{day.format("%a").to_string()}</b> })}
                {icon("plus")}
            </button>
            {(!week && !tasks.is_empty())
                .then(|| {
                    view! {
                        <button
                            class="day-count"
                            aria-label=format!("View {} tasks on {day}", tasks.len())
                            on:click=move |_| c.open(Panel::Day(day))
                        >
                            {tasks.len()}
                        </button>
                    }
                })}
            {tasks.iter().take(limit).map(|t| chip(c, t)).collect_view()}
            {(tasks.len() > limit)
                .then(|| {
                    view! {
                        <details>
                            <summary>{format!("+{} more", tasks.len() - limit)}</summary>
                            {tasks.iter().skip(limit).map(|t| chip(c, t)).collect_view()}
                        </details>
                    }
                })}
        </div>
    }
}
fn calendar(c: Client, s: &Snapshot, v: &TaskView, items: &[&Task]) -> AnyView {
    let (anchor, first, count) = v.calendar(s);
    let week = v.week;
    let undated = items
        .iter()
        .filter(|t| date(t).is_none())
        .collect::<Vec<_>>();
    let title = if week {
        format!(
            "{} – {}",
            first.format("%b %-d"),
            (first + Duration::days(6)).format("%b %-d, %Y")
        )
    } else {
        anchor.format("%B %Y").to_string()
    };
    view! {
        <section class="calendar">
            <div class="calendar-nav">
                <button
                    class="quiet"
                    aria-label="Previous period"
                    on:click=move |_| {
                        c.view
                            .update(|v| {
                                v.anchor = Some(
                                    if week {
                                        anchor - Duration::weeks(1)
                                    } else {
                                        anchor - Months::new(1)
                                    },
                                );
                            })
                    }
                >
                    {icon("back")}
                </button>
                <h2>{title}</h2>
                <button
                    class="quiet"
                    aria-label="Next period"
                    on:click=move |_| {
                        c.view
                            .update(|v| {
                                v.anchor = Some(
                                    if week {
                                        anchor + Duration::weeks(1)
                                    } else {
                                        anchor + Months::new(1)
                                    },
                                );
                            })
                    }
                >
                    {icon("chevron")}
                </button>
                <button class="quiet" on:click=move |_| c.view.update(|v| v.anchor = None)>
                    "Today"
                </button>
                <div class="segments" role="group" aria-label="Calendar period">
                    {["Month", "Week"]
                        .into_iter()
                        .map(|mode| {
                            view! {
                                <button
                                    aria-pressed=(week == (mode == "Week")).to_string()
                                    on:click=move |_| c.view.update(|v| v.week = mode == "Week")
                                >
                                    {mode}
                                </button>
                            }
                        })
                        .collect_view()}
                </div>
                <button
                    class="quiet"
                    data-do="drawer"
                    aria-expanded=v.drawer.to_string()
                    on:click=move |_| c.view.update(|v| v.drawer = !v.drawer)
                >
                    {format!("No date · {}", undated.len())}
                </button>
            </div>
            {v
                .drawer
                .then(|| {
                    view! {
                        <aside aria-label="No date tasks" class="undated">
                            {undated.is_empty().then_some("No unscheduled tasks.")}
                            {undated.iter().map(|t| chip(c, t)).collect_view()}
                        </aside>
                    }
                })}
            <div class="calendar-scroll" role="region" aria-label="Task calendar" tabindex="0">
                <div class="calendar-grid" class:week=week>
                    {(0..7)
                        .map(|i| {
                            view! {
                                <div class="weekday">
                                    {(first + Duration::days(i)).format("%a").to_string()}
                                </div>
                            }
                        })
                        .collect_view()}
                    {(0..count)
                        .map(|i| day_cell(c, s, anchor, first + Duration::days(i), items, week))
                        .collect_view()}
                </div>
            </div>
        </section>
    }
    .into_any()
}

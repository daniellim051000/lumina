use super::{focus as timer, forms::Panel, icon::icon, journal, state::Client, tasks};
use crate::model::{Snapshot, visible};
use leptos::prelude::*;
use lumina_contracts::Task;

pub fn body(s: &Snapshot, page: &str, query: RwSignal<String>) -> AnyView {
    let c = expect_context::<Client>();
    match page {
        "Journal" => {
            let entries = s.entries.clone();
            view! {
                <div class="journal-layout">
                    <section>
                        <div class="section-head">
                            <h2>"Journal entries"</h2>
                            <button
                                class="primary"
                                data-do="new-entry"
                                on:click=move |_| c.open(Panel::Entry(None))
                            >
                                {icon("plus")}
                                "Write entry"
                            </button>
                        </div>
                        {move || {
                            let q = query.get().to_lowercase();
                            let entries = entries
                                .iter()
                                .filter(|e| {
                                    e.body.to_lowercase().contains(&q)
                                        || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
                                })
                                .collect::<Vec<_>>();
                            if entries.is_empty() {
                                return empty(
                                        "Journal",
                                        "No entries here yet",
                                        "Write a private entry or adjust your search.",
                                    )
                                    .into_any();
                            }
                            entries
                                .into_iter()
                                .map(|e| {
                                    view! {
                                        <article class="entry">
                                            <div class="eyebrow">
                                                {e.created_at.split('T').next().unwrap_or("").to_string()}
                                            </div>
                                            <div class="markdown" inner_html=markdown(&e.body)></div>
                                            <div class="entry-footer">
                                                {e
                                                    .tags
                                                    .iter()
                                                    .map(|t| view! { <span class="tag">{t.clone()}</span> })
                                                    .collect_view()}
                                                <button
                                                    class="link"
                                                    data-do="entry"
                                                    on:click={
                                                        let id = e.id.clone();
                                                        move |_| c.open(Panel::Entry(Some(id.clone())))
                                                    }
                                                    data-id=e.id.clone()
                                                >
                                                    "Edit entry"
                                                </button>
                                            </div>
                                        </article>
                                    }
                                })
                                .collect_view()
                                .into_any()
                        }}
                    </section>
                    <aside>{mood(s)}</aside>
                </div>
            }.into_any()
        },
        "Focus" => view! {
            <div class="focus-layout">
                {focus(s)}<section>
                    <div class="section-head">
                        <h2>"Session history"</h2>
                        <button
                            class="quiet"
                            data-do="presets"
                            on:click=move |_| c.open(Panel::Presets)
                        >
                            {icon("settings")}
                            "Presets"
                        </button>
                    </div>
                    {if s.history.is_empty() {
                        empty(
                                "Focus",
                                "No sessions yet",
                                "Your finished sessions will appear here.",
                            )
                            .into_any()
                    } else {
                        s.history
                            .iter()
                            .map(|f| {
                                view! {
                                    <div class="history">
                                        <span>
                                            {f.started_at.split('T').next().unwrap_or("").to_string()}
                                        </span>
                                        <strong>{f.kind.replace('_', " ")}</strong>
                                        <span>
                                            {format!("{} min · {}", f.duration_seconds / 60, f.status)}
                                        </span>
                                    </div>
                                }
                            })
                            .collect_view()
                            .into_any()
                    }}
                </section>
            </div>
        }.into_any(),
        "Insights" => {
           let max=s.days.iter().map(|day|day.completed).max().unwrap_or(1).max(1);
           view! {
               <section class="insights">
                   <div class="section-head">
                       <h2>"Last 30 days"</h2>
                   </div>
                   <div class="metrics">
                       {[
                           (s.days.iter().map(|d| d.completed).sum::<i64>(), "Tasks completed"),
                           (
                               s.days.iter().map(|d| d.focus_seconds).sum::<i64>() / 60,
                               "Minutes focused",
                           ),
                           (
                               s.days.iter().filter(|d| d.mood.is_some()).count() as i64,
                               "Mood check-ins",
                           ),
                       ]
                           .into_iter()
                           .map(|(v, l)| {
                               view! {
                                   <div>
                                       <strong>{v}</strong>
                                       <small>{l}</small>
                                   </div>
                               }
                           })
                           .collect_view()}
                   </div>
                   <h3>"Daily activity"</h3>
                   <div
                       class="activity"
                       role="img"
                       aria-label="Daily completed tasks, oldest first"
                   >
                       {s
                           .days
                           .iter()
                           .map(|d| {
                               view! {
                                   <span
                                       title=format!("{} · {} completed", d.date, d.completed)
                                       style:height=format!("{}%", d.completed * 100 / max)
                                   ></span>
                               }
                           })
                           .collect_view()}
                   </div>
                   {s
                       .days
                       .iter()
                       .rev()
                       .map(|d| {
                           view! {
                               <div class="history">
                                   <strong>{d.date.clone()}</strong>
                                   <span>{format!("{} tasks", d.completed)}</span>
                                   <span>{format!("{} min", d.focus_seconds / 60)}</span>
                                   <span>
                                       {d.mood.map(|m| format!("Mood {m}")).unwrap_or_default()}
                                   </span>
                               </div>
                           }
                       })
                       .collect_view()}
               </section>
           }.into_any()
        },
        _ => agenda(s,page,query)
    }
}
fn agenda(s: &Snapshot, page: &str, query: RwSignal<String>) -> AnyView {
    let c = expect_context::<Client>();
    let quick_key = format!("quick.{page}");
    let draft = c.read::<String>(&quick_key).unwrap_or_default();
    let is_today = page == "Today";
    let page = page.to_string();
    let list = s.clone();
    view! {
        <div class=if is_today { "day-layout" } else { "list-layout" }>
            <section class="agenda">
                <div class="section-head">
                    <h2>{if is_today { "Your agenda" } else { "Tasks" }}</h2>
                    <button
                        data-do="bulk"
                        on:click=move |_| c.open(Panel::Bulk)
                        class="tool"
                        aria-label="Select tasks for bulk completion"
                        title="Select tasks"
                    >
                        {icon("bulk")}
                    </button>
                </div>
                <form
                    on:submit=move |event| tasks::quick(c, event)
                    id="quick-add"
                    class="add-inline"
                >
                    <button aria-label="Add task" type="submit">
                        {icon("plus")}
                    </button>
                    <input
                        name="title"
                        aria-label="New task"
                        id="quick-title"
                        maxlength="500"
                        placeholder="Add a task"
                        prop:value=draft
                        on:input=move |e| c.store(&quick_key, &event_target_value(&e))
                        autocomplete="off"
                    />
                    <button
                        type="button"
                        data-do="new-task"
                        on:click=move |_| c.open(Panel::Task(None, None))
                        title="Add task details"
                        aria-label="Add task details"
                    >
                        {icon("settings")}
                    </button>
                </form>
                {move || {
                    let q = query.get();
                    let mut items = list
                        .tasks
                        .iter()
                        .filter(|t| visible(t, &page, &list.today, &q))
                        .collect::<Vec<_>>();
                    if page == "Upcoming" && q.is_empty() {
                        items.sort_by_key(|t| t.scheduled_on.as_ref().or(t.due_on.as_ref()));
                    } else {
                        items.sort_by_key(|t| if t.priority == 0 { 5 } else { t.priority });
                    }
                    if items.is_empty() {
                        return empty(
                                "leaf",
                                "A little breathing room",
                                if q.is_empty() {
                                    "Add a task when you’re ready."
                                } else {
                                    "No tasks match your search."
                                },
                            )
                            .into_any();
                    }
                    [(0, "Priority"), (1, "To do"), (2, "Completed")]
                        .into_iter()
                        .filter_map(|(n, label)| {
                            let tasks = items
                                .iter()
                                .filter(|t| {
                                    if t.completed {
                                        n == 2
                                    } else if (1..=2).contains(&t.priority) {
                                        n == 0
                                    } else {
                                        n == 1
                                    }
                                })
                                .collect::<Vec<_>>();
                            (!tasks.is_empty())
                                .then(|| {
                                    view! {
                                        <div class="group">
                                            <h3>{label}<span>{tasks.len()}</span></h3>
                                            {tasks
                                                .into_iter()
                                                .map(|t| task_row(t, &list))
                                                .collect_view()}
                                        </div>
                                    }
                                })
                        })
                        .collect_view()
                        .into_any()
                }}
            </section>
            {is_today
                .then(|| {
                    view! { <aside class="rail">{focus(s)}{progress(s)}{mood(s)}</aside> }
                })}
        </div>
    }
    .into_any()
}
fn empty(icon_name: &str, title: &'static str, description: &'static str) -> impl IntoView {
    view! { <div class="empty">{icon(icon_name)}<h3>{title}</h3><p>{description}</p></div> }
}
fn task_row(t: &Task, s: &Snapshot) -> impl IntoView {
    let c = expect_context::<Client>();
    let project = s
        .projects
        .iter()
        .find(|p| Some(&p.id) == t.project_id.as_ref());
    let assignee = project
        .and_then(|p| {
            p.members
                .iter()
                .find(|m| Some(&m.id) == t.assignee_id.as_ref())
        })
        .map(|m| m.name.clone());
    let meta = project
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Personal".into());
    let priority = ["", "Urgent", "High", "Medium", "Low"]
        .get(t.priority as usize)
        .copied()
        .unwrap_or("");
    view! {
        <div class="task" class:done=t.completed>
            <button
                class="complete"
                data-do="toggle"
                on:click={
                    let id = t.id.clone();
                    move |_| tasks::toggle(c, &id)
                }
                data-id=t.id.clone()
                aria-label=format!(
                    "{} {}",
                    if t.completed { "Reopen" } else { "Complete" },
                    t.title,
                )
            >
                {t.completed.then(|| icon("check"))}
            </button>
            <button
                class="task-body"
                data-do="task"
                on:click={
                    let id = t.id.clone();
                    move |_| c.open(Panel::Task(Some(id.clone()), None))
                }
                data-id=t.id.clone()
            >
                <strong>{if t.parent_id.is_some() { "↳ " } else { "" }}{t.title.clone()}</strong>
                <span class="task-meta">
                    <span class="scope">
                        <i style:background=project
                            .map(|p| p.color.clone())
                            .unwrap_or_else(|| "var(--muted)".into())></i>
                        {meta}
                    </span>
                    {assignee.map(|name| view! { <span>{name}</span> })}
                    {t
                        .labels
                        .iter()
                        .take(2)
                        .map(|l| view! { <span class="tag">{l.clone()}</span> })
                        .collect_view()}
                    {t
                        .scheduled_on
                        .as_ref()
                        .filter(|d| *d != &s.today)
                        .map(|d| view! { <span>{d.clone()}</span> })}
                    {t
                        .due_on
                        .as_ref()
                        .filter(|d| *d != &s.today)
                        .map(|d| view! { <span>{format!("Due {d}")}</span> })}
                </span>
            </button>
            {(!t.completed && !priority.is_empty())
                .then(|| {
                    view! {
                        <span class=format!(
                            "priority p{}",
                            t.priority,
                        )>{icon("flag")}{priority}</span>
                    }
                })}
        </div>
    }
}
fn progress(s: &Snapshot) -> impl IntoView {
    let tasks = s
        .tasks
        .iter()
        .filter(|t| visible(t, "Today", &s.today, ""))
        .collect::<Vec<_>>();
    let done = tasks.iter().filter(|t| t.completed).count();
    let total = tasks.len();
    view! {
        <section class="progress">
            <div class="section-head">
                <h3>"Daily progress"</h3>
                <span>{format!("{done} / {total}")}</span>
            </div>
            <progress value=done max=total.max(1) aria-label="Tasks completed"></progress>
        </section>
    }
}
fn mood(s: &Snapshot) -> impl IntoView {
    let c = expect_context::<Client>();
    let current = s
        .days
        .iter()
        .find(|d| d.date == s.today)
        .and_then(|d| d.mood);
    view! {
        <section class="mood">
            <div class="section-head">
                <h3>"Daily check-in"</h3>
                {icon("leaf")}
            </div>
            <p>"How are you feeling?"</p>
            <div class="scores">
                {(1..=10)
                    .map(|i| {
                        view! {
                            <button
                                data-do="mood"
                                on:click=move |_| journal::mood(c, i)
                                data-id=i
                                class:selected=current == Some(i)
                                aria-pressed=(current == Some(i)).to_string()
                                aria-label=format!("Mood {i} of 10")
                            >
                                {i}
                            </button>
                        }
                    })
                    .collect_view()}
            </div>
            <div class="scale">
                <span>"Low"</span>
                <span>"Bright"</span>
            </div>
        </section>
    }
}
fn focus(s: &Snapshot) -> impl IntoView {
    let c = expect_context::<Client>();
    let f = s.focus.as_ref();
    let active = f
        .and_then(|f| f.session.as_ref())
        .filter(|v| matches!(v.status.as_str(), "active" | "paused"));
    let seconds = active.map(|a| a.remaining_seconds).or_else(|| {
        f.and_then(|f| f.settings.presets.get(f.settings.selected as usize))
            .map(|p| p.work_seconds)
    });
    let link = active
        .and_then(|a| a.task_id.as_ref())
        .and_then(|id| s.tasks.iter().find(|t| &t.id == id));
    let action = active
        .map(|a| {
            if a.status == "active" {
                "pause"
            } else {
                "resume"
            }
        })
        .unwrap_or("start");
    view! {
        <section class="focus-card">
            <div class="coast" role="img" aria-label="Illustrated coastal headlands">
                <span class="plate">{icon("Focus")}"Focus studio"</span>
            </div>
            <div class="focus-body">
                <div class="timer-row">
                    <div>
                        <div class="eyebrow">
                            {active
                                .map(|a| a.kind.replace('_', " "))
                                .unwrap_or_else(|| "Focus session".into())}
                        </div>
                        <lumina-timer class:running=action
                            == "pause">
                            {move || {
                                c.seconds
                                    .get()
                                    .or(seconds)
                                    .map(|n| format!("{:02}:{:02}", n / 60, n % 60))
                                    .unwrap_or_else(|| "—".into())
                            }}
                        </lumina-timer>
                    </div>
                    <button
                        class="round-tool"
                        data-do="focus-setup"
                        on:click=move |_| c.open(Panel::Setup)
                        aria-label="Focus settings"
                        title="Focus settings"
                    >
                        {icon("settings")}
                    </button>
                </div>
                {link.map(|t| view! { <p class="linked">{t.title.clone()}</p> })}
                <button
                    class="primary focus-start"
                    disabled=f.is_none()
                    data-do=action
                    on:click=move |_| {
                        if action == "start" {
                            c.submit(timer::start(c, None, "work".into()))
                        } else {
                            c.submit(timer::action(c, action))
                        }
                    }
                >
                    {icon(if action == "pause" { "pause" } else { "play" })}
                    {match action {
                        "pause" => "Pause session",
                        "resume" => "Resume session",
                        _ => "Start focus",
                    }}
                </button>
                {active
                    .map(|_| {
                        view! {
                            <div class="timer-actions">
                                <button
                                    class="link"
                                    data-do="skip"
                                    on:click=move |_| c.submit(timer::action(c, "skip"))
                                >
                                    "Skip"
                                </button>
                                <button
                                    class="link"
                                    data-do="cancel"
                                    on:click=move |_| c.submit(timer::action(c, "cancel"))
                                >
                                    "Cancel session"
                                </button>
                            </div>
                        }
                    })}
            </div>
        </section>
    }
}

fn markdown(body: &str) -> String {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd, html};
    let safe = Parser::new(body).filter_map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
        Event::Start(Tag::Link { .. } | Tag::Image { .. })
        | Event::End(TagEnd::Link | TagEnd::Image) => None,
        other => Some(other),
    });
    let mut out = String::new();
    html::push_html(&mut out, safe);
    out
}

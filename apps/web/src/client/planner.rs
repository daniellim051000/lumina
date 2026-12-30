use super::{focus as timer, forms::Panel, icon::icon, journal, state::Client, workspace};
use crate::model::Snapshot;
use leptos::prelude::*;

pub fn body(s: &Snapshot, page: &str) -> AnyView {
    let c = expect_context::<Client>();
    match page {
        "Journal" => journal::editor(c),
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
        _ => workspace::render(c,s)
    }
}
pub fn daily(s: &Snapshot) -> impl IntoView {
    view! {<aside class="rail" aria-label="Daily tools">{focus(s)}{progress(s)}{mood(s)}</aside>}
}
pub fn empty(icon_name: &str, title: &'static str, description: &'static str) -> impl IntoView {
    view! { <div class="empty">{icon(icon_name)}<h3>{title}</h3><p>{description}</p></div> }
}
fn progress(s: &Snapshot) -> impl IntoView {
    let (done, total) = s.progress();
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

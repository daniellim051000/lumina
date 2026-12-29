use super::{api, forms::*, state::Client};
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::*;
use web_sys::{Notification, NotificationOptions, NotificationPermission};

pub async fn start(c: Client, task_id: Option<String>, kind: String) -> api::Result {
    let pending = c
        .pending_start
        .get_value()
        .filter(|p| p.task_id == task_id && p.kind == kind);
    let input = match pending {
        Some(p) => p,
        None => FocusStart {
            kind,
            task_id,
            request_id: window().crypto()?.random_uuid(),
        },
    };
    c.pending_start.set_value(Some(input.clone()));
    let _: Focus = api::send("POST", "/focus", &input).await?;
    c.pending_start.set_value(None);
    Ok(())
}
pub async fn action(c: Client, action: &str) -> api::Result {
    let session = c
        .data
        .with_untracked(|s| s.focus.as_ref().and_then(|f| f.session.clone()))
        .ok_or("Session no longer active.")?;
    let _: Focus = api::send(
        "POST",
        &format!("/focus/{}/action", session.id),
        &FocusAction {
            action: action.into(),
            version: session.version,
        },
    )
    .await?;
    Ok(())
}
fn notify(c: Client, message: &'static str) {
    c.notify(message);
    if c.profile().is_some_and(|p| p.notifications)
        && js_sys::Reflect::has(&window(), &"Notification".into()).unwrap_or(false)
        && Notification::permission() == NotificationPermission::Granted
    {
        let options = NotificationOptions::new();
        options.set_body(message);
        let _ = Notification::new_with_options("Lumina", &options);
    }
}
pub fn tick(c: Client) {
    let active = c.data.with_untracked(|s| {
        s.focus
            .as_ref()
            .and_then(|f| f.session.as_ref())
            .filter(|s| s.status == "active")
            .cloned()
    });
    let Some(session) = active else {
        if c.seconds.get_untracked().is_some() {
            c.seconds.set(None)
        }
        return;
    };
    let Some(end) = session.ends_at else { return };
    let millis = js_sys::Date::parse(&end) - js_sys::Date::now() - c.clock_offset.get_value();
    if !millis.is_finite() {
        return;
    }
    let seconds = (millis / 1000.).ceil().max(0.) as i32;
    if c.seconds.get_untracked() != Some(seconds) {
        c.seconds.set(Some(seconds))
    }
    if seconds == 0 && c.completed.get_value().as_ref() != Some(&session.id) {
        c.completed.set_value(Some(session.id.clone()));
        notify(c, "Session finished.");
        spawn_local(async move {
            if let Err(error) = action(c, "complete").await {
                if error.status == 401 {
                    c.sign_out();
                    return;
                }
                set_timeout(
                    move || {
                        if c.completed.get_value().as_ref() == Some(&session.id) {
                            c.completed.set_value(None)
                        }
                    },
                    std::time::Duration::from_secs(8),
                );
            }
            c.schedule_sync();
        })
    }
}
pub fn reminders(c: Client) {
    let now = js_sys::Date::now();
    c.data.with_untracked(|s| {
        for task in &s.tasks {
            let Some(time) = &task.reminder_at else {
                continue;
            };
            if task.completed || !(0.0..60000.).contains(&(now - js_sys::Date::parse(time))) {
                continue;
            }
            let key = format!("{}:{time}", task.id);
            if !c.reminders.with_value(|seen| seen.contains(&key)) {
                c.reminders.update_value(|seen| {
                    seen.insert(key);
                });
                notify(c, "You have a task reminder.");
            }
        }
    })
}
pub fn setup(c: Client) -> Content {
    let snapshot = c.data.get_untracked();
    let current = snapshot.focus.and_then(|f| f.session);
    let body = if current.is_some_and(|s| matches!(s.status.as_str(), "active" | "paused")) {
        view! {
            <p>"A session is in progress."</p>
            <button class="quiet" on:click=move |_| c.submit(action(c, "reset"))>
                "Reset timer"
            </button>
        }
        .into_any()
    } else {
        form(
            c,
            "Start session",
            view! {
                <label>
                    "Link a task"<select name="task">
                        <option value="">"No linked task"</option>
                        {snapshot
                            .tasks
                            .into_iter()
                            .filter(|t| !t.completed)
                            .map(|t| view! { <option value=t.id>{t.title}</option> })
                            .collect_view()}
                    </select>
                </label>
                <label>
                    "Session"<select name="kind">
                        <option value="work">"Focus"</option>
                        <option value="short_break">"Short break"</option>
                        <option value="long_break">"Long break"</option>
                    </select>
                </label>
            },
            move |f| start(c, f.opt("task"), f.get("kind")),
        )
        .into_any()
    };
    content(
        "Focus settings",
        view! {
            {body}
            {link(c, "Manage presets", Panel::Presets)}
        },
    )
}
fn minutes(name: &'static str, label: &'static str, seconds: i32) -> impl IntoView {
    view! {
        <label>
            {label}
            <input name=name type="number" min="1" max="240" required prop:value=seconds / 60 />
        </label>
    }
}
pub fn presets(c: Client) -> Content {
    let Some(settings) = c
        .data
        .with_untracked(|s| s.focus.as_ref().map(|f| f.settings.clone()))
    else {
        return content("Focus presets", "Settings unavailable.");
    };
    let selected = RwSignal::new(settings.selected as usize);
    let choices = settings.presets.clone();
    let fields = view! {
        <label>
            "Current preset"
            <select
                name="selected"
                on:change=move |ev| {
                    selected.set(event_target_value(&ev).parse().unwrap_or_default())
                }
            >
                {choices
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        view! {
                            <option value=i selected=i == settings.selected as usize>
                                {p.name.clone()}
                            </option>
                        }
                    })
                    .collect_view()}
                <option value=choices.len()>"Add preset…"</option>
            </select>
        </label>
        {move || {
            let p = choices
                .get(selected.get())
                .cloned()
                .unwrap_or(FocusPreset {
                    name: String::new(),
                    work_seconds: 1500,
                    short_seconds: 300,
                    long_seconds: 900,
                    interval: 4,
                });
            view! {
                <label>"Name"<input name="name" prop:value=p.name required /></label>
                {minutes("work_seconds", "Focus minutes", p.work_seconds)}
                {minutes("short_seconds", "Short break minutes", p.short_seconds)}
                {minutes("long_seconds", "Long break minutes", p.long_seconds)}
                <label>
                    "Sessions before a long break"
                    <input
                        type="number"
                        name="interval"
                        min=1
                        max=20
                        required
                        prop:value=p.interval
                    />
                </label>
            }
        }}
    };
    content(
        "Focus presets",
        form(c, "Save preset", fields, move |f| {
            let mut next = settings.clone();
            async move {
                next.selected = f.number("selected");
                let p = FocusPreset {
                    name: f.get("name"),
                    work_seconds: f.number("work_seconds") * 60,
                    short_seconds: f.number("short_seconds") * 60,
                    long_seconds: f.number("long_seconds") * 60,
                    interval: f.number("interval"),
                };
                if let Some(slot) = next.presets.get_mut(next.selected as usize) {
                    *slot = p
                } else {
                    next.presets.push(p)
                }
                let _: Focus = api::send("PUT", "/focus/settings", &next).await?;
                Ok(())
            }
        }),
    )
}

mod account;
mod api;
mod auth;
mod focus;
mod forms;
mod icon;
mod journal;
mod planner;
mod projects;
mod state;
mod tasks;
mod workspace;

use forms::Panel;
use icon::icon;
use leptos::{ev, prelude::*};
use state::Client;
use std::time::Duration;
use wasm_bindgen::JsCast;

fn menu(open: bool) {
    if let Some(body) = document().body() {
        let _ = body.class_list().toggle_with_force("menu-open", open);
    }
}
fn search(c: Client) {
    if c.page.get_untracked() == "Journal" {
        journal::search(c);
        return;
    }
    if c.page.get_untracked() != "Tasks" {
        c.navigate("Tasks")
    }
    request_animation_frame(move || {
        if let Some(input) = document().get_element_by_id("search") {
            let _ = input.unchecked_into::<web_sys::HtmlInputElement>().focus();
        }
    })
}
fn shortcuts(c: Client, event: web_sys::KeyboardEvent) {
    if c.profile().is_none()
        || c.panel.get_untracked().is_some()
        || event.ctrl_key()
        || event.meta_key()
        || event.alt_key()
    {
        return;
    }
    if event.key() == "Escape" {
        menu(false);
        if c.page.get_untracked() == "Tasks" {
            if c.tools.get_untracked() {
                c.tools.set(false)
            } else if document()
                .active_element()
                .is_some_and(|el| el.id() == "search")
            {
                c.view.update(|v| v.search.clear());
                if let Some(el) = document().active_element() {
                    let _ = el.unchecked_into::<web_sys::HtmlInputElement>().blur();
                }
            }
        }
        return;
    }
    if let Some(target) = event
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        && target
            .closest("input,textarea,select,[contenteditable]")
            .ok()
            .flatten()
            .is_some()
    {
        return;
    }
    match event.key().to_lowercase().as_str() {
        "/" => {
            event.prevent_default();
            search(c)
        }
        "c" => {
            event.prevent_default();
            c.open(Panel::Task(None, None))
        }
        _ => {}
    }
}
#[component]
pub fn App() -> impl IntoView {
    let c = Client::new();
    provide_context(c);
    let data = c.data;
    let page = c.page;

    let auth_page = c.auth_page;
    let base = api::BASE.trim_end_matches('/');
    auth::read_link(c);
    window_event_listener(ev::keydown, move |e| shortcuts(c, e));
    window_event_listener(ev::hashchange, move |_| {
        auth::read_link(c);
        auth::show_link(c)
    });
    window_event_listener(ev::online, move |_| {
        c.notify("Reconnecting…");
        c.schedule_sync()
    });
    window_event_listener(ev::offline, move |_| {
        c.status
            .set("Offline. Your open task and journal drafts stay on this device.".into())
    });
    set_interval(
        move || {
            if data.with_untracked(|s| !s.ready || s.profile.is_some()) {
                c.schedule_sync()
            }
        },
        Duration::from_secs(8),
    );
    set_interval(move || focus::tick(c), Duration::from_millis(300));
    set_interval(move || focus::reminders(c), Duration::from_secs(5));
    c.schedule_sync();
    view! {
        <div id="status" role="status" aria-live="polite">
            {move || c.status.get()}
        </div>
        <forms::Dialog c=c />
        {move || {
            // Keep the writing surface mounted through planner invalidations.
            // Auth and navigation still tear it down synchronously via page.
            let s = if page.get() == "Journal" {
                data.get_untracked()
            } else {
                data.get()
            };
            if !s.ready {
                view! {
                    <main class="loading">
                        <img src="assets/lumina.svg" alt="" />
                        <h1>"Opening Lumina…"</h1>
                        <button data-do="retry" on:click=move |_| c.schedule_sync()>
                            "Try again"
                        </button>
                    </main>
                }
                    .into_any()
            } else if let Some(user) = s.profile.clone() {

                let initials = user
                    .name
                    .split_whitespace()
                    .take(2)
                    .filter_map(|s| s.chars().next())
                    .collect::<String>();
                let title = page.get();
                view! {
                    <div class="shell">
                        <aside id="sidebar">
                            <div class="brand">
                                <img src="assets/lumina.svg" alt="" />
                                "Lumina"
                            </div>
                            <button
                                class="capture"
                                data-do="new-task"
                                on:click=move |_| c.open(Panel::Task(None, None))
                            >
                                {icon("plus")}
                                "Quick capture"
                                <kbd>"C"</kbd>
                            </button>
                            <nav aria-label="Workspace">
                                {["Tasks", "Focus", "Journal", "Insights"]
                                    .into_iter()
                                    .map(|n| {
                                        view! {
                                            <button
                                                class:selected=move || page.get() == n
                                                data-nav=n
                                                on:click=move |_| c.navigate(n)
                                            >
                                                {icon(n)}
                                                <span>{n}</span>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </nav>
                            <div class="side-bottom">
                                <button
                                    class="profile"
                                    data-do="account"
                                    on:click=move |_| c.open(Panel::Account)
                                >
                                    <span class="avatar">
                                        {if user.avatar_url.is_some() {
                                            view! {
                                                <img
                                                    src=format!("{base}/avatars/{}?v={}", user.id, user.version)
                                                    alt=""
                                                />
                                            }
                                                .into_any()
                                        } else {
                                            initials.into_any()
                                        }}
                                    </span>
                                    <span>
                                        <strong>{user.name}</strong>
                                        <small>"Preferences"</small>
                                    </span>
                                    {icon("settings")}
                                </button>
                            </div>
                        </aside>
                        <button
                            id="scrim"
                            aria-label="Close navigation"
                            data-do="menu"
                            on:click=move |_| menu(false)
                        ></button>
                        <main class="workspace">
                            <header class="top">
                                <button
                                    class="mobile"
                                    aria-label="Navigation"
                                    data-do="menu"
                                    on:click=move |_| menu(true)
                                >
                                    {icon("menu")}
                                </button>
                                <span>"Workspace"</span>
                                {icon("chevron")}
                                <b>{title.clone()}</b>
                                <button
                                    class="search-tool"
                                    data-do="search"
                                    on:click=move |_| search(c)
                                    aria-label="Search"
                                >
                                    {icon("search")}
                                    <span>"Search"</span>
                                    <kbd>"/"</kbd>
                                </button>
                            </header>
                            <div class="content" class:task-space=title=="Tasks">
                                <div class="page-head">
                                    <div>
                                        <div class="dateline">
                                            <span class="date-rule"></span>
                                            {s.date_label.clone()}
                                        </div>
                                        <h1>{title.clone()}</h1>
                                    </div>
                                    {(title=="Tasks").then(||workspace::actions(c))}
                                </div>
                                {planner::body(&s,&page.get())}
                            </div>
                        </main>
                    </div>
                }
                    .into_any()
            } else {
                view! { <auth::Auth mode=auth_page /> }.into_any()
            }
        }}
    }
}

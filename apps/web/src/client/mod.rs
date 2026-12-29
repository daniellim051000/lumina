mod auth;
mod icon;
mod planner;
use crate::model::Snapshot;
use icon::icon;
use leptos::prelude::*;
use wasm_bindgen::{closure::Closure, prelude::*};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=luminaInvalid)]
    fn invalid();
    #[wasm_bindgen(js_namespace=window,js_name=luminaBoot)]
    fn boot(base: &str, update: &js_sys::Function, route: &js_sys::Function);
}
#[component]
pub fn App() -> impl IntoView {
    let data = RwSignal::new(Snapshot::default());
    let page = RwSignal::new("Today".to_string());
    let query = RwSignal::new(String::new());
    let auth_page = RwSignal::new("login".to_string());
    let update = Closure::<dyn Fn(String)>::new(move |raw: String| {
        match serde_json::from_str::<Snapshot>(&raw) {
            Ok(next) if data.with_untracked(|previous| previous != &next) => data.set(next),
            Err(_) => invalid(),
            _ => {}
        }
    });
    let route = Closure::<dyn Fn(String)>::new(move |target: String| {
        if let Some(mode) = target.strip_prefix("auth:") {
            auth_page.set(mode.into());
        } else {
            page.set(target);
            query.set(String::new());
        }
    });
    let base = option_env!("LUMINA_API_BASE").unwrap_or(if cfg!(debug_assertions) {
        "http://localhost:5150/api/v1"
    } else {
        "/api/v1"
    });
    boot(
        base,
        update.as_ref().unchecked_ref(),
        route.as_ref().unchecked_ref(),
    );
    update.forget();
    route.forget();
    view! {
        <div id="status" role="status" aria-live="polite"></div>
        {move || {
            let s = data.get();
            if !s.ready {
                view! {
                    <main class="loading">
                        <img src="assets/lumina.svg" alt="" />
                        <h1>"Opening Lumina…"</h1>
                        <button data-do="retry">"Try again"</button>
                    </main>
                }
                    .into_any()
            } else if let Some(user) = s.profile.clone() {
                let project = s.projects.iter().find(|p| p.id == page.get()).cloned();
                let initials = user
                    .name
                    .split_whitespace()
                    .take(2)
                    .filter_map(|s| s.chars().next())
                    .collect::<String>();
                let title = project.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| page.get());
                view! {
                    <div class="shell">
                        <aside id="sidebar">
                            <div class="brand">
                                <img src="assets/lumina.svg" alt="" />
                                "Lumina"
                            </div>
                            <button class="capture" data-do="new-task">
                                {icon("plus")}
                                "Quick capture"
                                <kbd>"C"</kbd>
                            </button>
                            <nav aria-label="Workspace">
                                {["Today", "Inbox", "Upcoming", "Focus", "Journal", "Insights"]
                                    .into_iter()
                                    .map(|n| {
                                        view! {
                                            <button class:selected=move || page.get() == n data-nav=n>
                                                {icon(n)}
                                                <span>{n}</span>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </nav>
                            <div class="project-head">
                                <span class="eyebrow">"Projects"</span>
                                <button data-do="new-project" aria-label="Create project">
                                    {icon("plus")}
                                </button>
                            </div>
                            <nav aria-label="Projects">
                                {s
                                    .projects
                                    .iter()
                                    .map(|p| {
                                        view! {
                                            <button
                                                class:selected=page.get() == p.id
                                                data-nav=p.id.clone()
                                            >
                                                <i class="project-dot" style:background=p.color.clone()></i>
                                                <span>{p.name.clone()}</span>
                                            </button>
                                        }
                                    })
                                    .collect_view()}
                            </nav>
                            <div class="side-bottom">
                                <button class="profile" data-do="account">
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
                        <button id="scrim" aria-label="Close navigation" data-do="menu"></button>
                        <main class="workspace">
                            <header class="top">
                                <button class="mobile" aria-label="Navigation" data-do="menu">
                                    {icon("menu")}
                                </button>
                                <span>"Workspace"</span>
                                {icon("chevron")}
                                <b>{title.clone()}</b>
                                <button class="search-tool" data-do="search" aria-label="Search">
                                    {icon("search")}
                                    <span>"Search"</span>
                                    <kbd>"/"</kbd>
                                </button>
                            </header>
                            <div class="content">
                                <div id="search-wrap" hidden>
                                    <label>
                                        {if page.get() == "Journal" {
                                            "Search journal entries and tags"
                                        } else {
                                            "Search all tasks"
                                        }}
                                        <input
                                            autocomplete="off"
                                            type="search"
                                            id="search"
                                            prop:value=move || query.get_untracked()
                                            on:input=move |e| query.set(event_target_value(&e))
                                        />
                                    </label>
                                </div>
                                <div class="page-head">
                                    <div>
                                        <div class="dateline">
                                            <span class="date-rule"></span>
                                            {s.date_label.clone()}
                                        </div>
                                        <h1>{title}</h1>
                                    </div>
                                    {if let Some(p) = project {
                                        view! {
                                            <button class="quiet" data-do="project" data-id=p.id>
                                                {icon("settings")}
                                                "Manage project"
                                            </button>
                                        }
                                            .into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                </div>
                                {planner::body(&s, &page.get(), query)}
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

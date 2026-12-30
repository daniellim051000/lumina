use super::{
    api::{self, Failure, Result},
    auth, focus,
    forms::Panel,
};
use crate::model::{Snapshot, TaskView};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures::lock::Mutex;
use gloo_events::EventListener;
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::*;
use serde::{Serialize, de::DeserializeOwned};
use std::{collections::HashSet, sync::Arc, time::Duration};
use web_sys::{EventSource, EventSourceInit, Storage};

struct Stream {
    source: EventSource,
    _listeners: Vec<EventListener>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.source.close()
    }
}

#[derive(Default, Clone)]
pub struct Links {
    pub invite: String,
    pub verify: String,
    pub reset: String,
}
#[derive(Clone, Copy)]
pub struct Client {
    pub data: RwSignal<Snapshot>,
    pub page: RwSignal<String>,
    pub view: RwSignal<TaskView>,
    pub tools: RwSignal<bool>,
    pub dragging: StoredValue<Option<Task>>,
    pub auth_page: RwSignal<String>,
    pub links: StoredValue<Links>,
    pub status: RwSignal<String>,
    pub panel: RwSignal<Option<Panel>>,
    pub error: RwSignal<Option<Failure>>,
    pub busy: RwSignal<bool>,
    pub generation: StoredValue<u64>,
    pub editor: StoredValue<u64>,
    pub journal: super::journal::Session,
    pub clock_offset: StoredValue<f64>,
    pub seconds: RwSignal<Option<i32>>,
    pub pending_start: StoredValue<Option<FocusStart>>,
    pub reminders: StoredValue<HashSet<String>>,
    pub completed: StoredValue<Option<String>>,
    pub comments: RwSignal<Vec<Comment>>,
    sync: StoredValue<Arc<Mutex<()>>>,
    queued: StoredValue<bool>,
    source: StoredValue<Option<Stream>, LocalStorage>,
    sync_error: StoredValue<String>,
}
impl Client {
    pub fn new() -> Self {
        Self {
            data: RwSignal::new(Snapshot::default()),
            page: RwSignal::new("Tasks".to_string()),
            view: RwSignal::new(TaskView::default()),
            tools: RwSignal::new(false),
            dragging: StoredValue::new(None),
            auth_page: RwSignal::new("login".to_string()),
            links: StoredValue::new(Links::default()),
            status: RwSignal::new(String::new()),
            panel: RwSignal::new(None),
            error: RwSignal::new(None),
            busy: RwSignal::new(false),
            generation: StoredValue::new(0),
            editor: StoredValue::new(0),
            journal: StoredValue::new_local(Default::default()),
            clock_offset: StoredValue::new(0.),
            seconds: RwSignal::new(None),
            pending_start: StoredValue::new(None),
            reminders: StoredValue::new(HashSet::new()),
            completed: StoredValue::new(None),
            comments: RwSignal::new(vec![]),
            sync: StoredValue::new(Arc::new(Mutex::new(()))),
            queued: StoredValue::new(false),
            source: StoredValue::new_local(None),
            sync_error: StoredValue::new(String::new()),
        }
    }
    pub fn notify(self, text: impl Into<String>) {
        let text = text.into();
        self.status.set(text.clone());
        set_timeout(
            move || {
                if self.status.get_untracked() == text {
                    self.status.set(String::new())
                }
            },
            Duration::from_millis(5500),
        );
    }
    pub fn profile(self) -> Option<Profile> {
        self.data.with_untracked(|d| d.profile.clone())
    }
    pub fn open(self, panel: Panel) {
        super::menu(false);
        self.close();
        self.panel.set(Some(panel));
    }
    pub fn close(self) {
        if matches!(self.panel.get_untracked(), Some(Panel::Preferences))
            && let Some(p) = self.profile()
        {
            appearance(&p.theme)
        }
        self.editor.update_value(|n| *n += 1);
        self.error.set(None);
        self.panel.set(None);
        self.comments.set(vec![]);
    }
    pub fn navigate(self, page: &str) {
        super::menu(false);
        self.close();
        if let Some(mode) = page.strip_prefix("auth:") {
            self.auth_page.set(mode.to_owned());
            return;
        }
        self.page.set(page.to_owned());
    }
    pub fn select_project(self, id: &str) {
        if self
            .data
            .with_untracked(|d| d.projects.iter().any(|p| p.id == id))
        {
            self.view.update(|v| v.scope = id.to_owned());
        }
        self.navigate("Tasks")
    }
    pub fn sign_out(self) {
        self.journal.set_value(Default::default());
        self.generation.update_value(|n| *n += 1);
        self.source.set_value(None);
        self.status.set(String::new());
        self.sync_error.set_value(String::new());
        if let Some(p) = self.profile() {
            let prefix = format!("lumina.draft.{}.", p.id);
            if let Some(storage) = storage() {
                for i in (0..storage.length().unwrap_or(0)).rev() {
                    if let Ok(Some(k)) = storage.key(i)
                        && k.starts_with(&prefix)
                    {
                        let _ = storage.remove_item(&k);
                    }
                }
            }
            self.links.set_value(Links::default());
        }
        self.pending_start.set_value(None);
        self.reminders.set_value(HashSet::new());
        self.completed.set_value(None);
        self.seconds.set(None);
        self.busy.set(false);
        self.view.set(TaskView::default());
        self.tools.set(false);
        self.dragging.set_value(None);
        self.navigate("Tasks");
        self.auth_page.set("login".to_string());
        self.data.set(Snapshot {
            ready: true,
            ..Default::default()
        });
        auth::show_link(self);
    }
    pub fn fail(self, e: Failure) {
        if e.status == 401 && self.profile().is_some() {
            self.sign_out();
            return;
        }
        if self.panel.with_untracked(Option::is_some) {
            self.error.set(Some(e))
        } else {
            if e.version_conflict || matches!(e.status, 403 | 404) {
                self.schedule_sync();
            }
            self.notify(if e.version_conflict {
                "Task changed on another device. Refreshing tasks…".into()
            } else {
                e.message
            })
        }
    }
    // Serialize a user's submission and isolate late results from dismissed editors.
    pub fn submit(self, job: impl Future<Output = Result> + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.status.set(String::new());
        self.error.set(None);
        let generation = self.generation.get_value();
        let editor = self.editor.get_value();
        spawn_local(async move {
            let was_signed_in = self.profile().is_some();
            let result = job.await;
            if self.generation.get_value() != generation {
                return;
            }
            self.busy.set(false);
            if editor == self.editor.get_value() {
                match result {
                    Ok(()) => self.close(),
                    Err(e) => {
                        self.fail(e);
                        return;
                    }
                }
            } else if let Err(e) = result {
                self.notify(e.message);
                return;
            }
            if was_signed_in && self.profile().is_some() {
                self.schedule_sync()
            }
        });
    }
    pub fn schedule_sync(self) {
        if self.queued.get_value() {
            return;
        }
        self.queued.set_value(true);
        spawn_local(async move {
            let lock = self.sync.get_value();
            let _guard = lock.lock().await;
            self.queued.set_value(false);
            let generation = self.generation.get_value();
            if let Err(e) = self.load().await
                && self.generation.get_value() == generation
            {
                if e.status == 401 {
                    self.sign_out()
                } else {
                    self.sync_error.set_value(e.message.clone());
                    self.status.set(e.message)
                }
            }
        });
    }
    pub async fn refresh(self) -> Result {
        let lock = self.sync.get_value();
        let _guard = lock.lock().await;
        self.load().await
    }
    async fn load(self) -> Result {
        let generation = self.generation.get_value();
        let profile: Profile = api::get("/me").await?;
        if generation != self.generation.get_value() {
            return Ok(());
        }
        if self.profile().is_some_and(|p| p.id != profile.id) {
            self.sign_out();
            self.schedule_sync();
            return Ok(());
        }
        let (mut tasks, projects, (mut focus, offset), mut insights, mut history) = futures::try_join!(
            api::pages("/tasks", |p: Tasks| (p.items, p.next_cursor)),
            api::get::<Projects>("/projects"),
            async {
                let focus: Focus = api::get("/focus").await?;
                let offset = js_sys::Date::parse(&focus.server_time) - js_sys::Date::now();
                Ok((focus, offset))
            },
            api::get::<Insights>("/insights"),
            api::pages("/focus/history", |p: FocusHistory| (p.items, p.next_cursor)),
        )?;
        if generation != self.generation.get_value() {
            return Ok(());
        }
        let timezone = profile.timezone.parse::<Tz>().unwrap_or(chrono_tz::UTC);
        let now = Utc::now().with_timezone(&timezone);
        let day = |value: &str| {
            DateTime::parse_from_rfc3339(value)
                .map(|v| v.with_timezone(&timezone).date_naive().to_string())
                .unwrap_or_else(|_| value.to_owned())
        };
        for t in &mut tasks {
            t.completed_at = t.completed_at.as_deref().map(day)
        }
        for f in &mut history {
            f.started_at = day(&f.started_at)
        }
        insights.days.sort_by(|a, b| a.date.cmp(&b.date));
        self.clock_offset.set_value(offset);
        // The timer signal owns elapsed seconds. Polling alone must not rebuild the view.
        focus.server_time.clear();
        if let Some(s) = &mut focus.session
            && s.status == "active"
        {
            s.remaining_seconds = s.duration_seconds
        }
        let first = self.profile().is_none();
        let former_member = self.view.with_untracked(|view| {
            !matches!(view.assignee.as_str(), "" | "self" | "unassigned")
                && !projects
                    .items
                    .iter()
                    .flat_map(|p| &p.members)
                    .any(|m| m.id == view.assignee)
        });
        if former_member {
            self.view.update(|v| v.assignee.clear());
        }
        if let Some(id) = self.view.with_untracked(TaskView::project)
            && !projects.items.iter().any(|p| p.id == id)
        {
            self.view.update(|v| v.scope.clear());
            self.notify("Project unavailable. Showing all projects.");
        }
        tasks.retain(|t| {
            t.project_id
                .as_ref()
                .is_none_or(|id| projects.items.iter().any(|p| &p.id == id))
        });
        if let Some(Panel::Comments(id)) = self.panel.get_untracked()
            && !tasks.iter().any(|t| t.id == id && t.project_id.is_some())
        {
            self.close();
            self.notify("This conversation is no longer available.");
        }
        let next = Snapshot {
            ready: true,
            profile: Some(profile.clone()),
            tasks,
            projects: projects.items,
            invites_left: projects.invites_left,
            focus: Some(focus),
            days: insights.days,
            history,
            today: now.date_naive().to_string(),
            date_label: now.format("%A, %B %-d").to_string(),
        };
        if self.data.with_untracked(|d| *d != next) {
            let editing = document()
                .active_element()
                .and_then(|el| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlInputElement>(el).ok())
                .filter(|el| el.id() == "search" || el.id() == "quick-title");
            self.data.set(next);
            if let Some(input) = editing {
                let caret = input.selection_start().ok().flatten().unwrap_or_default();
                request_animation_frame(move || {
                    if self.panel.get_untracked().is_none()
                        && let Some(target) = document().get_element_by_id(&input.id())
                    {
                        let next = wasm_bindgen::JsCast::unchecked_into::<web_sys::HtmlInputElement>(
                            target,
                        );
                        let _ = next.focus();
                        let _ = next.set_selection_range(caret, caret);
                    }
                });
            }
        }
        super::journal::refresh(self);
        focus::tick(self);
        if self.status.get_untracked() == self.sync_error.get_value() {
            self.status.set(String::new())
        }
        if !matches!(self.panel.get_untracked(), Some(Panel::Preferences)) {
            appearance(&profile.theme)
        }
        if first {
            self.subscribe();
            if !profile.onboarded {
                self.open(Panel::Preferences)
            } else {
                auth::show_link(self)
            }
        }
        if let Some(Panel::Comments(id)) = self.panel.get_untracked() {
            self.load_comments(&id).await?
        }
        Ok(())
    }
    pub async fn load_comments(self, id: &str) -> Result {
        let comments: Comments = api::get(&format!("/tasks/{id}/comments")).await?;
        if self.panel.get_untracked() == Some(Panel::Comments(id.into())) {
            self.comments.set(comments.items)
        }
        Ok(())
    }
    fn subscribe(self) {
        let init = EventSourceInit::new();
        init.set_with_credentials(true);
        let Ok(source) = EventSource::new_with_event_source_init_dict(
            &format!("{}/events", api::BASE.trim_end_matches('/')),
            &init,
        ) else {
            return;
        };
        let listeners = ["message", "change", "invalidate", "refresh"]
            .into_iter()
            .map(|name| EventListener::new(&source, name, move |_| self.schedule_sync()))
            .collect();
        self.source.set_value(Some(Stream {
            source,
            _listeners: listeners,
        }));
    }
    pub fn draft_key(self, kind: &str) -> String {
        format!(
            "lumina.draft.{}.{kind}",
            self.profile().map(|p| p.id).unwrap_or_default()
        )
    }
    pub fn read<T: DeserializeOwned>(self, kind: &str) -> Option<T> {
        let raw = storage()?.get_item(&self.draft_key(kind)).ok()??;
        serde_json::from_str(&raw).ok()
    }
    pub fn store(self, kind: &str, data: &impl Serialize) {
        if self.profile().is_none() {
            return;
        }
        if let (Some(storage), Ok(text)) = (storage(), serde_json::to_string(data))
            && storage.set_item(&self.draft_key(kind), &text).is_ok()
        {
            return;
        }
        self.status
            .set("Device storage unavailable. Keep the editor open until saved.".into());
    }
    pub fn discard(self, kind: &str) {
        if let Some(storage) = storage() {
            let _ = storage.remove_item(&self.draft_key(kind));
        }
    }
}
fn storage() -> Option<Storage> {
    window().local_storage().ok().flatten()
}
pub fn appearance(theme: &str) {
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("data-theme", theme);
    }
    if let Some(storage) = storage() {
        let _ = storage.set_item("lumina.theme", theme);
    }
}
pub fn theme() -> String {
    document()
        .document_element()
        .and_then(|r| r.get_attribute("data-theme"))
        .unwrap_or_else(|| "system".into())
}

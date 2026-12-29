use super::{
    account,
    api::{self, Result},
    focus, journal, projects,
    state::Client,
    tasks,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{FormData, HtmlFormElement};

#[derive(Clone, PartialEq)]
pub enum Panel {
    Account,
    Preferences,
    Avatar,
    Accept,
    Security,
    Devices,
    Password,
    Email,
    Verify,
    Feedback,
    DeleteAccount,
    Task(Option<String>, Option<String>),
    Comments(String),
    Bulk,
    Project(Option<String>),
    Manage(String),
    Invite(String),
    Members(String),
    Invitations(String),
    Entry(Option<String>),
    Setup,
    Presets,
    Confirm(Confirmation),
}
#[derive(Clone, PartialEq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub operation: Operation,
}
#[derive(Clone, PartialEq)]
pub enum Operation {
    Delete { path: String, draft: Option<String> },
    Transfer { project: String, member: String },
}

pub struct Fields(pub FormData);
impl Fields {
    pub fn new(form: &HtmlFormElement) -> Self {
        Self(FormData::new_with_form(form).expect("valid HTML form"))
    }
    pub fn submit(event: web_sys::SubmitEvent) -> Self {
        event.prevent_default();
        Self::new(&event.target().unwrap().unchecked_into())
    }
    pub fn input(event: web_sys::Event) -> Self {
        let target: web_sys::Element = event.target().unwrap().unchecked_into();
        Self::new(&target.closest("form").unwrap().unwrap().unchecked_into())
    }
    pub fn get(&self, name: &str) -> String {
        self.0.get(name).as_string().unwrap_or_default()
    }
    pub fn opt(&self, name: &str) -> Option<String> {
        Some(self.get(name)).filter(|s| !s.is_empty())
    }
    pub fn list(&self, name: &str) -> Vec<String> {
        self.get(name)
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect()
    }
    pub fn number(&self, name: &str) -> i32 {
        self.get(name).parse().unwrap_or_default()
    }
}

pub fn form<F: Future<Output = Result> + 'static>(
    c: Client,
    label: &'static str,
    body: impl IntoView,
    save: impl Fn(Fields) -> F + 'static,
) -> impl IntoView {
    view! {
        <form method="post" on:submit=move |ev| { c.submit(save(Fields::submit(ev))) }>
            {body}
            <button class="primary" type="submit" disabled=move || c.busy.get()>
                {label}
            </button>
        </form>
    }
}
pub fn link(c: Client, text: impl Into<String>, panel: Panel) -> impl IntoView {
    view! {
        <button type="button" class="quiet" on:click=move |_| c.open(panel.clone())>
            {text.into()}
        </button>
    }
}
pub fn menu(c: Client, actions: Vec<(&'static str, Panel)>) -> impl IntoView {
    view! {
        <div class="menu-list">
            {actions.into_iter().map(|(name, p)| link(c, name, p)).collect_view()}
        </div>
    }
}
pub fn delete(
    c: Client,
    label: &'static str,
    description: String,
    path: String,
    draft: Option<String>,
) -> impl IntoView {
    let confirmation = Confirmation {
        title: label.into(),
        message: description,
        operation: Operation::Delete { path, draft },
    };
    view! {
        <button
            class="quiet danger"
            type="button"
            on:click=move |_| c.open(Panel::Confirm(confirmation.clone()))
        >
            {label}
        </button>
    }
}
fn confirm(c: Client, confirmation: Confirmation) -> Content {
    let body = form(
        c,
        "Confirm",
        view! { <p>{confirmation.message}</p> },
        move |_| {
            let operation = confirmation.operation.clone();
            async move {
                match operation {
                    Operation::Delete { path, draft } => {
                        api::delete(&path).await?;
                        if let Some(key) = draft {
                            c.discard(&key)
                        }
                    }
                    Operation::Transfer { project, member } => {
                        let _: lumina_contracts::Project = api::send(
                            "POST",
                            &format!("/projects/{project}/transfer"),
                            &lumina_contracts::MemberInput { user_id: member },
                        )
                        .await?;
                    }
                }
                Ok(())
            }
        },
    );
    content(confirmation.title, body)
}
pub type Content = (String, AnyView);
pub fn content(title: impl Into<String>, body: impl IntoView + 'static) -> Content {
    (title.into(), body.into_any())
}

fn reload(c: Client, panel: Panel) {
    let panel = match panel {
        // A new entry acquires a server id on its first autosave.
        Panel::Entry(None) => Panel::Entry(c.entry_id.get_value()),
        panel => panel,
    };
    let key = match &panel {
        Panel::Task(id, parent) => Some(tasks::draft_key(id.as_deref(), parent.as_deref())),
        Panel::Entry(id) => Some(journal::key(id.as_deref())),
        _ => None,
    };
    c.submit(async move {
        c.refresh().await?;
        if let Some(key) = key {
            c.discard(&key)
        }
        if matches!(panel, Panel::Confirm(_)) {
            c.close()
        } else {
            c.open(panel)
        }
        Ok(())
    });
}

#[component]
pub fn Dialog(c: Client) -> impl IntoView {
    move || {
        c.panel.get().map(|panel| {
            let (title, body) = match panel.clone() {
                Panel::Task(id, parent) => tasks::editor(c, id, parent),
                Panel::Bulk => tasks::bulk(c),
                Panel::Comments(id) => tasks::comments(c, id),
                Panel::Entry(id) => journal::editor(c, id),
                Panel::Setup => focus::setup(c),
                Panel::Presets => focus::presets(c),
                Panel::Confirm(confirmation) => confirm(c, confirmation),
                Panel::Project(id) => projects::editor(c, id),
                Panel::Manage(id) => projects::manage(c, &id),
                Panel::Members(id) => projects::members(c, &id),
                Panel::Invite(id) => projects::invite(c, id),
                Panel::Invitations(id) => projects::invitations(c, id),
                other => account::render(c, other),
            };
            let dialog = NodeRef::<leptos::html::Dialog>::new();
            Effect::new(move |_| {
                if let Some(node) = dialog.get() {
                    let _ = node.show_modal();
                }
            });
            view! {
                <dialog
                    node_ref=dialog
                    class="dialog"
                    aria-labelledby="dialog-title"
                    on:cancel=move |_: web_sys::Event| c.close()
                >
                    <div class="dialog-head">
                        <h2 id="dialog-title">{title}</h2>
                        <button type="button" aria-label="Close dialog" on:click=move |_| c.close()>
                            "×"
                        </button>
                    </div>
                    {body}
                    {move || {
                        c.error
                            .get()
                            .map(|error| {
                                let panel = panel.clone();
                                view! {
                                    <p class="error" role="alert">
                                        {error.message}
                                        {error
                                            .version_conflict
                                            .then(move || {
                                                view! {
                                                    <button
                                                        type="button"
                                                        class="quiet reload"
                                                        on:click=move |_| reload(c, panel.clone())
                                                    >
                                                        "Discard draft and reload server copy"
                                                    </button>
                                                }
                                            })}
                                    </p>
                                }
                            })
                    }}
                </dialog>
            }
        })
    }
}

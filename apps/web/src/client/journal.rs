use super::{api, forms::*, state::Client};
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::{Entry, EntryInput, Mood};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub fn mood(c: Client, score: i32) {
    let date = c.data.with_untracked(|s| s.today.clone());
    c.submit(async move {
        let _: Mood = api::send("PUT", "/mood", &Mood { date, score }).await?;
        Ok(())
    });
}
pub fn key(id: Option<&str>) -> String {
    format!("entry.{}", id.unwrap_or("new"))
}
#[derive(Clone, Serialize, Deserialize)]
struct Draft {
    id: Option<String>,
    #[serde(flatten)]
    input: EntryInput,
}
struct Document {
    draft: Draft,
    revision: u64,
    dirty: bool,
}
#[derive(Clone)]
struct Editor {
    client: Client,
    session: u64,
    panel: u64,
    doc: Arc<Mutex<Document>>,
    lock: Arc<futures::lock::Mutex<()>>,
    status: RwSignal<String>,
}
impl Editor {
    fn changed(&self, f: Fields) {
        let mut doc = self.doc.lock().unwrap();
        doc.draft.input.body = f.get("body");
        doc.draft.input.tags = f.list("tags");
        doc.revision += 1;
        doc.dirty = true;
        self.client.store(&key(doc.draft.id.as_deref()), &doc.draft);
        self.status.set("Draft on this device".into());
    }
    async fn save(&self, close: bool) {
        // A second edit while POST is pending must use its returned id and version.
        let _guard = self.lock.lock().await;
        let c = self.client;
        if c.editor.get_value() != self.panel {
            return;
        }
        let (draft, revision) = {
            let doc = self.doc.lock().unwrap();
            if doc.draft.input.body.trim().is_empty() {
                if close {
                    c.fail("Write an entry before saving.".into())
                }
                return;
            }
            if !doc.dirty {
                if close {
                    c.close()
                }
                return;
            }
            (doc.draft.clone(), doc.revision)
        };
        self.status.set("Saving…".into());
        let result: api::Result<Entry> = match &draft.id {
            Some(id) => api::send("PUT", &format!("/journal/{id}"), &draft.input).await,
            None => api::send("POST", "/journal", &draft.input).await,
        };
        if c.generation.get_value() != self.session {
            return;
        }
        let mounted = c.editor.get_value() == self.panel;
        match result {
            Ok(saved) => {
                let mut doc = self.doc.lock().unwrap();
                let old = key(draft.id.as_deref());
                let owns_draft = c
                    .read::<Draft>(&old)
                    .is_some_and(|d| d.input == doc.draft.input);
                if mounted {
                    c.entry_id.set_value(Some(saved.id.clone()));
                }
                doc.draft.id = Some(saved.id.clone());
                doc.draft.input.version = Some(saved.version);
                doc.dirty = doc.revision != revision;
                if owns_draft {
                    c.discard(&old)
                }
                if doc.dirty {
                    c.store(&key(Some(&saved.id)), &doc.draft)
                }
                if mounted && !doc.dirty {
                    c.error.set(None);
                    self.status.set("Saved".into());
                    if close {
                        c.close()
                    }
                }
                c.schedule_sync();
            }
            Err(error) => {
                if mounted {
                    self.status
                        .set("Draft on this device. Retry when ready.".into());
                    c.fail(error);
                }
            }
        }
    }
}

pub fn editor(c: Client, id: Option<String>) -> Content {
    let cache = key(id.as_deref());
    let recovered = c.read::<Draft>(&cache);
    let existing = c.data.with_untracked(|s| {
        s.entries
            .iter()
            .find(|e| Some(&e.id) == id.as_ref())
            .cloned()
    });
    let original = existing.as_ref().map(|e| EntryInput {
        body: e.body.clone(),
        tags: e.tags.clone(),
        version: Some(e.version),
    });
    let dirty = recovered.is_some();
    let draft = recovered.unwrap_or_else(|| Draft {
        id: id.clone(),
        input: original.unwrap_or(EntryInput {
            body: String::new(),
            tags: vec![],
            version: None,
        }),
    });
    let status = RwSignal::new(String::from(if dirty {
        "Recovered draft from this device."
    } else {
        "Only you can read this entry."
    }));
    let editor = Editor {
        client: c,
        session: c.generation.get_value(),
        panel: c.editor.get_value(),
        doc: Arc::new(Mutex::new(Document {
            draft: draft.clone(),
            dirty,
            revision: 0,
        })),
        lock: Arc::default(),
        status,
    };
    let save = editor.clone();
    let mut debounce = leptos::leptos_dom::helpers::debounce(
        std::time::Duration::from_millis(900),
        move |editor: Editor| {
            spawn_local(async move { editor.save(false).await });
        },
    );
    let title = if id.is_some() {
        "Edit journal entry"
    } else {
        "New journal entry"
    };
    let remove = existing.map(|e| {
        let doc = editor.doc.clone();
        let cache = cache.clone();
        view! {
            <button
                class="quiet danger"
                type="button"
                on:click=move |_| {
                    let version = doc.lock().unwrap().draft.input.version.unwrap_or(e.version);
                    c.open(
                        Panel::Confirm(Confirmation {
                            title: "Delete entry?".into(),
                            message: "This will permanently delete this journal entry.".into(),
                            operation: Operation::Delete {
                                path: format!("/journal/{}?version={version}", e.id),
                                draft: Some(cache.clone()),
                            },
                        }),
                    )
                }
            >
                "Delete entry"
            </button>
        }
    });
    content(
        title,
        view! {
            <form
                on:input=move |ev| {
                    editor.changed(Fields::input(ev));
                    debounce(editor.clone())
                }
                on:submit=move |ev| {
                    ev.prevent_default();
                    let save = save.clone();
                    spawn_local(async move { save.save(true).await })
                }
            >
                <label>
                    "Private entry · Markdown"
                    <textarea
                        name="body"
                        autofocus
                        required
                        maxlength=100000
                        rows=10
                        prop:value=draft.input.body
                    ></textarea>
                </label>
                <label>
                    "Tags, separated by commas"
                    <input name="tags" prop:value=draft.input.tags.join(", ") />
                </label>
                <small role="status">{move || status.get()}</small>
                <div class="actions">
                    <button class="primary">"Save and close"</button>
                    {remove}
                </div>
            </form>
            {dirty
                .then(move || {
                    view! {
                        <button
                            class="link"
                            on:click=move |_| {
                                c.discard(&cache);
                                c.open(Panel::Entry(id.clone()))
                            }
                        >
                            "Discard local draft"
                        </button>
                    }
                })}
        },
    )
}

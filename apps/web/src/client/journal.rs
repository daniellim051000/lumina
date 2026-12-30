//! The Leptos shell owns one journal session per signed-in client. The editable
//! subtree is browser-owned during typing. Document commands reconcile it explicitly.
mod actions;
mod dom;
mod editing;
mod library;
mod menus;
mod sync;
use super::{api, state::Client};
use crate::blocks::*;
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use dom::clear;
use dom::*;
use gloo_events::{EventListener, EventListenerOptions};
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::{JournalBlock as Block, JournalSpan as Span, *};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent};

pub fn mood(c: Client, score: i32) {
    let date = c.data.with_untracked(|s| s.today.clone());
    c.submit(async move {
        let _: Mood = api::send("PUT", "/mood", &Mood { date, score }).await?;
        Ok(())
    });
}
pub type Session = StoredValue<Option<Book>, LocalStorage>;
#[derive(Clone, Serialize, Deserialize)]
struct Draft {
    page: JournalPage,
    revision: u64,
}
#[derive(Default)]
struct Queue {
    draft: Option<Draft>,
    sending: bool,
    failed: bool,
    conflict: bool,
    first: f64,
}
#[derive(Clone, Default, PartialEq)]
struct Caret {
    id: String,
    start: usize,
    end: usize,
}
#[derive(Clone)]
struct Visit {
    id: String,
    caret: Caret,
    scroll: i32,
}

#[derive(Clone, Copy)]
enum Travel {
    Open,
    Back,
    Forward,
}
impl Caret {
    fn at(id: &str, pos: usize) -> Self {
        Self {
            id: id.into(),
            start: pos,
            end: pos,
        }
    }
}
#[derive(Clone)]
struct Frame {
    doc: JournalDocument,
    tags: Vec<String>,
    caret: Caret,
}
#[derive(Default)]
struct Palette {
    mode: String,
    query: String,
    choices: Vec<(String, String)>,
    at: usize,
    remove: usize,
}
pub struct Book {
    c: Client,
    generation: u64,
    root: Element,
    listeners: Vec<EventListener>,
    zone: Tz,
    page: JournalPage,
    ready: bool,
    query: String,
    view: String,
    list: Vec<JournalSummary>,
    cursor: Option<String>,
    list_ticket: u64,
    open_ticket: u64,
    queue: HashMap<String, Queue>,
    legacy: Vec<String>,
    revision: u64,
    remote: bool,
    undo: Vec<Frame>,
    redo: Vec<Frame>,
    typing: String,
    pending_mark: Option<(Caret, Span)>,
    last_edit: f64,
    composing: bool,
    caret: Caret,
    selected: Vec<String>,
    back: Vec<Visit>,
    forward: Vec<Visit>,
    anchor: String,
    drag: String,
    resize: bool,
    palette: Palette,
    recent: Vec<String>,
    menu_ticket: u64,
    templates: Vec<JournalTemplate>,
    revision_id: String,
    preview: Option<JournalWrite>,
    media: HashMap<String, String>,
    loading: HashSet<String>,
    file_target: String,
    file_mode: String,
    busy: bool,
}
impl Drop for Book {
    fn drop(&mut self) {
        for url in self.media.values() {
            let _ = web_sys::Url::revoke_object_url(url);
        }
    }
}
fn uuid() -> String {
    window().crypto().expect("browser crypto").random_uuid()
}
fn block(kind: &str) -> Block {
    let mut b = Block {
        id: uuid(),
        kind: kind.into(),
        ..Default::default()
    };
    match kind {
        "todo" => b.checked = Some(false),
        "toggle" => b.collapsed = Some(false),
        "callout" => {
            b.icon = Some("💡".into());
            b.color = Some("accent".into())
        }
        "table" => b.children = (0..3).map(|_| row(3)).collect(),
        "2" | "3" | "4" => {
            b.kind = "columns".into();
            b.children = (0..kind.parse::<usize>().unwrap())
                .map(|_| Block {
                    children: vec![block("paragraph")],
                    ..block("column")
                })
                .collect()
        }
        _ => {}
    }
    b
}
fn row(n: usize) -> Block {
    Block {
        children: (0..n).map(|_| block("cell")).collect(),
        ..block("row")
    }
}
fn fresh(v: &mut [Block]) {
    for b in v {
        b.id = uuid();
        fresh(&mut b.children)
    }
}
fn blank() -> JournalPage {
    let now = Utc::now().to_rfc3339();
    JournalPage {
        id: uuid(),
        document: JournalDocument {
            blocks: vec![block("paragraph")],
            ..Default::default()
        },
        created_at: now.clone(),
        updated_at: now,
        tags: vec![],
        locked: false,
        version: 0,
        favorite: false,
        deleted_at: None,
        links: vec![],
        backlinks: vec![],
    }
}
fn write(p: &JournalPage) -> JournalWrite {
    JournalWrite {
        document: p.document.clone(),
        tags: p.tags.clone(),
        locked: p.locked,
        favorite: p.favorite,
        version: (p.version > 0).then_some(p.version),
    }
}
fn title(s: &str) -> &str {
    if s.trim().is_empty() { "Untitled" } else { s }
}
fn with(c: Client, action: impl FnOnce(&mut Book)) {
    c.journal.update_value(|slot| {
        if let Some(s) = slot {
            action(s)
        }
    })
}
pub fn search(c: Client) {
    with(c, |s| {
        s.show_list(true);
        focus(&s.el("#j-search"))
    })
}
pub fn refresh(c: Client) {
    if c.page.get_untracked() == "Journal" {
        with(c, |s| {
            if s.root.is_connected() {
                s.refresh()
            }
        })
    }
}
impl Book {
    fn el(&self, q: &str) -> Element {
        self.root.query_selector(q).unwrap().expect("editor shell")
    }
    fn editable(&self) -> bool {
        self.ready
            && !self.busy
            && !self.page.locked
            && self.page.deleted_at.is_none()
            && self.preview.is_none()
    }
    fn later(&self, ms: u64, action: impl FnOnce(&mut Self) + 'static) {
        let (c, g) = (self.c, self.generation);
        set_timeout(
            move || {
                if c.generation.get_value() == g {
                    with(c, action)
                }
            },
            Duration::from_millis(ms),
        )
    }
    fn run<T: 'static>(
        &self,
        job: impl Future<Output = api::Result<T>> + 'static,
        then: impl FnOnce(&mut Self, T) + 'static,
    ) {
        let (c, g) = (self.c, self.generation);
        spawn_local(async move {
            if c.generation.get_value() != g {
                return;
            }
            let result = job.await;
            if c.generation.get_value() != g {
                return;
            }
            match result {
                Ok(v) => with(c, |s| then(s, v)),
                Err(e) => c.fail(e),
            }
        })
    }
    fn show_list(&self, show: bool) {
        class(&self.root, "hide-list", !show);
        class(&self.root, "show-list", show);
    }
    fn mount(c: Client, root: Element) -> Self {
        let mut s = Self {
            c,
            generation: c.generation.get_value(),
            root,
            listeners: vec![],
            zone: c
                .profile()
                .unwrap()
                .timezone
                .parse()
                .unwrap_or(chrono_tz::UTC),
            page: blank(),
            ready: false,
            query: String::new(),
            view: "all".into(),
            list: vec![],
            cursor: None,
            list_ticket: 0,
            open_ticket: 0,
            queue: HashMap::new(),
            legacy: vec![],
            revision: 0,
            remote: false,
            undo: vec![],
            redo: vec![],
            typing: String::new(),
            pending_mark: None,
            last_edit: 0.,
            composing: false,
            caret: Default::default(),
            selected: vec![],
            back: vec![],
            forward: vec![],
            anchor: String::new(),
            drag: String::new(),
            resize: false,
            palette: Default::default(),
            recent: vec![],
            menu_ticket: 0,
            templates: vec![],
            revision_id: String::new(),
            preview: None,
            media: HashMap::new(),
            loading: HashSet::new(),
            file_target: String::new(),
            file_mode: String::new(),
            busy: false,
        };
        s.recover();
        s
    }
    fn attach(&mut self, root: Element) {
        self.root = root;
        self.el("#j-search")
            .unchecked_ref::<HtmlInputElement>()
            .set_value(&self.query);
        self.listeners.clear();
        let c = self.c;
        for name in [
            "click",
            "input",
            "change",
            "beforeinput",
            "keydown",
            "keyup",
            "compositionstart",
            "compositionend",
            "paste",
            "dragstart",
            "dragover",
            "drop",
            "dragend",
            "mousedown",
            "mouseup",
            "pointerdown",
            "pointermove",
            "pointerup",
            "pointercancel",
        ] {
            self.listeners.push(EventListener::new_with_options(
                &self.root,
                name,
                EventListenerOptions::enable_prevent_default(),
                move |e| with(c, |s| s.event(e)),
            ));
        }
        self.listeners.push(EventListener::new(
            &self.el("#j-scroll"),
            "scroll",
            move |_| {
                with(c, |s| {
                    // Typing near the bottom of the page scrolls the caret into
                    // view. Keep its palette anchored during this native scroll.
                    if matches!(s.palette.mode.as_str(), "slash" | "link" | "format")
                        && let Some(anchor) = s.canvas(&s.caret.id)
                    {
                        s.place(&anchor)
                    }
                })
            },
        ));
        self.close_menu();
        if self.ready {
            self.render()
        }
        self.refresh()
    }
}
pub fn editor(c: Client) -> AnyView {
    use super::icon::icon;
    request_animation_frame(move || {
        if c.page.get_untracked() == "Journal"
            && let Some(root) = document().get_element_by_id("journal")
        {
            c.journal.update_value(|slot| {
                slot.get_or_insert_with(|| Book::mount(c, root.clone()))
                    .attach(root)
            })
        }
    });
    view! {
        <div id="journal">
            <aside id="j-list" aria-label="Journal timeline">
                <div class="j-heading">
                    <strong>"Journal"</strong>
                    <button data-act="new" data-do="new-entry" class="primary" title="New page">
                        {icon("plus")}"New"
                    </button>
                </div>
                <label class="j-search">
                    {icon("search")}
                    <input id="j-search" type="search" aria-label="Search journal" placeholder="Search pages and tags" />
                </label>
                <div class="j-tabs">
                    <button data-act="all">"All pages"</button>
                    <button data-act="favorites">"Favorites"</button>
                    <button data-act="trash">"Trash"</button>
                </div>
                <div id="j-items"></div>
                <button class="j-templates" data-act="templates">{icon("Journal")}"Templates"</button>
                <button id="j-grip" aria-label="Resize timeline" title="Drag or use arrow keys to resize"></button>
            </aside>
            <button class="j-scrim" data-act="hide" aria-label="Close timeline"></button>
            <div id="j-main">
                <div class="j-toolbar">
                    <button data-act="timeline" title="Toggle timeline" aria-label="Toggle timeline">
                        {icon("panel")}
                    </button>
                    <button data-act="back" title="Previous journal page" aria-label="Previous journal page" hidden>
                        {icon("back")}
                    </button>
                    <button data-act="forward" title="Next journal page" aria-label="Next journal page" hidden>
                        {icon("chevron")}
                    </button>
                    <span class="j-private">{icon("lock")}"Private"</span>
                    <span id="j-state" role="status"></span>
                    <button data-act="new" class="j-compact" title="New page" aria-label="New page">
                        {icon("plus")}
                    </button>
                    <button data-act="favorite" title="Favorite" aria-label="Favorite">{icon("star")}</button>
                    <button data-act="zen" title="Distraction-free writing" aria-label="Distraction-free writing">
                        {icon("expand")}
                    </button>
                    <button data-act="options" title="Page options" aria-label="Page options">
                        {icon("more")}
                    </button>
                </div>
                <div id="j-warning" role="status"></div>
                <div id="j-scroll">
                    <div id="j-cover"></div>
                    <article id="j-paper">
                        <div id="j-meta"></div>
                        <div id="j-blocks"></div>
                        <div id="j-foot"></div>
                    </article>
                </div>
                <div id="j-pop" hidden></div>
                <input type="file" id="j-file" hidden />
            </div>
        </div>
    }.into_any()
}

use super::*;
pub(super) fn encode(value: &str) -> String {
    js_sys::encode_uri_component(value).into()
}
pub(super) fn path(id: &str) -> String {
    format!("/journal/pages/{}", encode(id))
}
fn key(id: &str) -> String {
    format!("page.{id}")
}
impl Book {
    pub(super) fn recover(&mut self) {
        let Some(storage) = window().local_storage().ok().flatten() else {
            return;
        };
        let prefix = self.c.draft_key("");
        for i in 0..storage.length().unwrap_or_default() {
            let Ok(Some(k)) = storage.key(i) else {
                continue;
            };
            let Some(name) = k.strip_prefix(&prefix) else {
                continue;
            };
            if name.starts_with("entry.") {
                self.legacy.push(name.to_string())
            }
            if name.starts_with("page.")
                && let Some(d) = self.c.read::<Draft>(name)
                && d.page.document.schema_version == 1
                && key(&d.page.id) == name
            {
                self.revision = self.revision.max(d.revision);
                self.queue.insert(
                    d.page.id.clone(),
                    Queue {
                        draft: Some(d),
                        failed: true,
                        ..Default::default()
                    },
                );
            }
        }
        if let Some(p) = self
            .queue
            .values()
            .filter_map(|q| q.draft.as_ref())
            .max_by_key(|d| d.revision)
        {
            self.page = p.page.clone();
            self.ready = true;
        }
    }
    pub(super) fn legacy(&mut self, name: String) {
        let Some(input) = self.c.read::<EntryInput>(&name) else {
            return;
        };
        self.run(
            async move {
                api::send::<JournalDocument>(
                    "POST",
                    "/journal/markdown",
                    &MarkdownInput {
                        markdown: input.body,
                    },
                )
                .await
            },
            move |s, document| {
                if document.schema_version != 1 {
                    return;
                }
                let mut p = blank();
                p.document = document;
                p.tags = input.tags;
                s.accept(p);
                s.changed();
                if s.c.read::<Draft>(&key(&s.page.id)).is_some() {
                    s.c.discard(&name);
                    s.legacy.retain(|k| k != &name)
                }
                s.c.notify("Recovered the Markdown draft as a new private page.");
            },
        )
    }
    pub(super) fn refresh(&mut self) {
        self.zone = self
            .c
            .profile()
            .unwrap()
            .timezone
            .parse()
            .unwrap_or(chrono_tz::UTC);
        if let Some(time) = self.root.query_selector("#j-meta time").ok().flatten() {
            time.set_text_content(Some(
                &self.date(&self.page.created_at, "%B %-d, %Y  ·  %-I:%M %p"),
            ));
        }
        self.timeline(false);
        if self.ready
            && self.page.version != 0
            && !self.dirty()
            && !self.busy
            && self.preview.is_none()
        {
            let (id, ticket, version) = (self.page.id.clone(), self.open_ticket, self.page.version);
            let c = self.c;
            let g = self.generation;
            spawn_local(async move {
                if c.generation.get_value() != g {
                    return;
                }
                let result = api::get::<JournalPage>(&path(&id)).await;
                if c.generation.get_value() != g {
                    return;
                }
                if result.as_ref().is_err_and(|e| e.status == 401) {
                    c.sign_out();
                    return;
                }
                with(c, |s| {
                    if s.open_ticket != ticket
                        || s.page.id != id
                        || s.page.version != version
                        || s.dirty()
                        || s.busy
                        || s.preview.is_some()
                    {
                        return;
                    }
                    match result {
                        Ok(p) if p.version == version => {
                            s.page.links = p.links;
                            s.page.backlinks = p.backlinks;
                            s.links();
                            s.counts()
                        }
                        // A reader should see another device's edit immediately.
                        // Don't replace an active selection, composition or open menu.
                        Ok(p) if p.version > version && !s.interacting() => {
                            let scroll = s.el("#j-scroll").scroll_top();
                            s.accept(p);
                            s.el("#j-scroll").set_scroll_top(scroll);
                        }
                        Ok(p) if p.version < version => {}
                        Ok(_) => {
                            s.remote = true;
                            s.status()
                        }
                        Err(e) if e.status == 404 => {
                            s.remote = true;
                            s.status()
                        }
                        _ => {}
                    }
                })
            })
        }
    }
    fn interacting(&self) -> bool {
        self.composing || !self.drag.is_empty() || !self.selected.is_empty()
            || !self.palette.mode.is_empty()
            || self.root.query_selector("#j-paper [contenteditable=true]:focus, #j-paper [contenteditable=plaintext-only]:focus")
                .ok().flatten().is_some()
            || window().get_selection().ok().flatten().is_some_and(|selection| {
                !selection.is_collapsed() && self.el("#j-paper").contains(selection.anchor_node().as_ref())
            })
    }
    // Revalidate only as many summary pages as the reader has opened.
    pub(super) fn timeline(&mut self, more: bool) {
        self.list_ticket += 1;
        let ticket = self.list_ticket;
        let mut url = format!(
            "/journal/pages?view={}&q={}",
            self.view,
            encode(&self.query)
        );
        if more && let Some(cur) = &self.cursor {
            url.push_str(&format!("&cursor={}", encode(cur)))
        }
        let len = if more { 0 } else { self.list.len() };
        self.run(
            async move {
                let mut page = api::get::<JournalSummaries>(&url).await?;
                let mut seen = HashSet::new();
                while page.items.len() < len
                    && let Some(cur) = page.next_cursor.take()
                    && seen.insert(cur.clone())
                {
                    let next =
                        api::get::<JournalSummaries>(&format!("{url}&cursor={}", encode(&cur)))
                            .await?;
                    page.items.extend(next.items);
                    page.next_cursor = next.next_cursor;
                }
                Ok(page)
            },
            move |s, p| {
                if ticket != s.list_ticket {
                    return;
                }
                // An empty local list also signals a tab change or a restore.
                // Always reconcile an empty result to clear the previous rows.
                if !more
                    && s.ready
                    && !s.list.is_empty()
                    && s.list == p.items
                    && s.cursor == p.next_cursor
                {
                    return;
                }
                if !more {
                    s.list.clear()
                }
                s.list.extend(p.items);
                s.cursor = p.next_cursor;
                s.items();
                if !s.ready && !s.busy {
                    if let Some(item) = s.list.first() {
                        s.open(item.id.clone(), false)
                    } else if s.query.is_empty() && s.view == "all" {
                        s.accept(blank())
                    }
                }
            },
        )
    }
    pub(super) fn accept(&mut self, mut p: JournalPage) {
        if p.document.schema_version != 1 {
            self.c.notify("Update Lumina to open this page format.");
            return;
        }
        if p.document.blocks.is_empty() {
            p.document.blocks.push(block("paragraph"))
        }
        self.open_ticket += 1;
        self.ready = true;
        self.page = p;
        self.remote = false;
        self.undo.clear();
        self.redo.clear();
        self.selected.clear();
        self.typing.clear();
        self.pending_mark = None;
        self.caret = Default::default();
        self.preview = None;
        self.composing = false;
        self.busy = false;
        self.close_menu();
        self.render();
        self.items();
        self.el("#j-scroll").set_scroll_top(0);
    }
    pub(super) fn open(&mut self, id: String, reload: bool) {
        self.load_visit(id, reload, Travel::Open)
    }
    pub(super) fn travel(&mut self, direction: Travel) {
        let target = match direction {
            Travel::Back => self.back.last(),
            Travel::Forward => self.forward.last(),
            Travel::Open => None,
        };
        if let Some(target) = target {
            self.load_visit(target.id.clone(), false, direction)
        }
    }
    fn arrive(&mut self, p: JournalPage, direction: Travel) {
        if p.document.schema_version != 1 {
            self.c.notify("Update Lumina to open this page format.");
            return;
        }
        let returning = match direction {
            Travel::Back => self.back.pop(),
            Travel::Forward => self.forward.pop(),
            Travel::Open => None,
        };
        if self.ready && self.page.id != p.id && (self.page.version != 0 || self.dirty()) {
            let current = Visit {
                id: self.page.id.clone(),
                caret: self.caret.clone(),
                scroll: self.el("#j-scroll").scroll_top(),
            };
            let stack = match direction {
                Travel::Back => &mut self.forward,
                Travel::Forward => &mut self.back,
                Travel::Open => {
                    self.forward.clear();
                    &mut self.back
                }
            };
            stack.push(current);
            if stack.len() > 50 {
                stack.remove(0);
            }
        }
        self.accept(p);
        if let Some(place) = returning {
            if self.editable() && !place.caret.id.is_empty() {
                self.caret = place.caret;
                self.restore_caret();
            }
            self.el("#j-scroll").set_scroll_top(place.scroll);
        }
    }
    fn load_visit(&mut self, id: String, reload: bool, direction: Travel) {
        if self.busy {
            return;
        }
        if !reload && let Some(d) = self.queue.get(&id).and_then(|q| q.draft.as_ref()) {
            self.arrive(d.page.clone(), direction);
            return;
        }
        self.open_ticket += 1;
        let t = self.open_ticket;
        let rev = self.revision;
        self.run(
            async move { api::get::<JournalPage>(&path(&id)).await },
            move |s, p| {
                if s.open_ticket != t || s.revision != rev {
                    return;
                }
                if reload && p.document.schema_version == 1 {
                    s.queue.remove(&p.id);
                    s.c.discard(&key(&p.id))
                }
                s.arrive(p, direction)
            },
        )
    }
    pub(super) fn dirty(&self) -> bool {
        self.queue
            .get(&self.page.id)
            .is_some_and(|q| q.draft.is_some())
    }
    // Persist before scheduling. In-flight writes own an immutable revision;
    // acknowledgements advance the version without replacing newer content.
    pub(super) fn changed(&mut self) {
        self.revision += 1;
        let id = self.page.id.clone();
        let draft = Draft {
            page: self.page.clone(),
            revision: self.revision,
        };
        self.c.store(&key(&id), &draft);
        let q = self.queue.entry(id.clone()).or_default();
        let now = js_sys::Date::now();
        if q.first == 0. {
            q.first = now
        }
        let delay = (10000. - (now - q.first)).clamp(0., 900.) as u64;
        q.draft = Some(draft);
        q.failed = false;
        let revision = self.revision;
        self.status();
        self.counts();
        self.later(delay, move |s| {
            if s.queue.get(&id).is_some_and(|q| {
                q.draft.as_ref().is_some_and(|d| d.revision == revision)
                    || q.first > 0. && js_sys::Date::now() - q.first >= 9999.
            }) {
                s.save(id)
            }
        })
    }
    pub(super) fn save(&mut self, id: String) {
        let Some(q) = self.queue.get_mut(&id) else {
            return;
        };
        if q.sending || q.conflict {
            return;
        }
        let Some(d) = q.draft.clone() else { return };
        q.sending = true;
        q.failed = false;
        q.first = 0.;
        self.status();
        let c = self.c;
        let g = self.generation;
        spawn_local(async move {
            if c.generation.get_value() != g {
                return;
            }
            let result = api::send::<JournalPage>("PUT", &path(&id), &write(&d.page)).await;
            if c.generation.get_value() != g {
                return;
            }
            if result.as_ref().is_err_and(|e| e.status == 401) {
                c.sign_out();
                return;
            }
            with(c, |s| {
                let Some(q) = s.queue.get_mut(&id) else {
                    return;
                };
                q.sending = false;
                let Some(pending) = q.draft.as_mut() else {
                    return;
                };
                let newer = pending.revision != d.revision;
                match result {
                    Ok(p) => {
                        if s.page.id == id {
                            s.page.version = p.version;
                            s.page.updated_at = p.updated_at.clone();
                            s.page.created_at = p.created_at.clone();
                            if !newer {
                                s.page.links = p.links;
                                s.page.backlinks = p.backlinks;
                            }
                        }
                        if newer {
                            pending.page.version = p.version;
                            c.store(&key(&id), pending);
                            s.later(0, move |s| s.save(id))
                        } else {
                            if c.read::<Draft>(&key(&id))
                                .is_some_and(|v| v.revision == d.revision && v.page == d.page)
                            {
                                c.discard(&key(&id))
                            }
                            s.queue.remove(&id);
                        }
                        if let Some(time) = s.root.query_selector("#j-meta time").ok().flatten() {
                            time.set_text_content(Some(
                                &s.date(&s.page.created_at, "%B %-d, %Y  ·  %-I:%M %p"),
                            ));
                        }
                        s.links();
                        s.counts();
                        s.timeline(false)
                    }
                    Err(e) => {
                        q.failed = true;
                        q.conflict = matches!(e.status, 409 | 404);
                        c.notify(e.message);
                        s.items()
                    }
                }
                s.status()
            })
        })
    }
    pub(super) fn status(&self) {
        for (action, empty) in [
            ("back", self.back.is_empty()),
            ("forward", self.forward.is_empty()),
        ] {
            let button = self.el(&format!("[data-act={action}]"));
            if empty {
                attr(&button, "hidden", "");
            } else {
                let _ = button.remove_attribute("hidden");
            }
        }
        let warning = self.el("#j-warning");
        clear(&warning);
        let q = self.queue.get(&self.page.id);
        let label = if q.is_some_and(|q| q.conflict) || self.remote {
            add(&warning, "span", "", "This page changed elsewhere.");
            button(&warning, "reload", "Reload server copy");
            button(&warning, "copy-page", "Save a copy");
            "Changed"
        } else if q.is_some_and(|q| q.failed) {
            add(&warning, "span", "", "Unsaved draft on this device");
            button(&warning, "retry", "Retry save");
            button(&warning, "reload", "Discard draft");
            "Draft"
        } else if self.dirty() {
            "Saving…"
        } else if self.page.version == 0 {
            "New page"
        } else {
            "Saved"
        };
        if self.page.deleted_at.is_some() {
            add(&warning, "span", "", "In Trash · 30 days");
            button(&warning, "restore", "Restore");
            button(&warning, "purge", "Delete forever");
        } else if self.page.locked && self.preview.is_none() {
            button(&warning, "unlock", "Unlock page");
        }
        if let Some(k) = self.legacy.first() {
            button(&warning, "legacy", "Recover Markdown draft").set_id(k)
        }
        if self.preview.is_some() {
            button(&warning, "cancel-preview", "Exit preview");
            if !self.page.locked {
                button(&warning, "restore-revision", "Restore this version");
            }
        }
        self.el("#j-state").set_text_content(Some(label));
        let fav = self.el("[data-act=favorite]");
        fav.unchecked_ref::<web_sys::HtmlButtonElement>()
            .set_disabled(!self.ready || self.page.deleted_at.is_some() || self.preview.is_some());
        attr(
            &fav,
            "aria-pressed",
            if self.page.favorite { "true" } else { "false" },
        );
        class(&self.root, "readonly", !self.editable());
    }
}

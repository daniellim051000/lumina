use super::*;
use sync::{encode, path};
use wasm_bindgen_futures::JsFuture;
impl Book {
    pub(super) fn pick(&mut self, mode: &str) {
        self.file_target = self.caret.id.clone();
        self.file_mode = mode.into();
        self.close_menu();
        let input = self.el("#j-file").unchecked_into::<HtmlInputElement>();
        input.set_value("");
        input.set_accept(if mode == "import" {
            ".md,.markdown,.txt,text/plain,text/markdown"
        } else {
            "image/jpeg,image/png,image/webp"
        });
        spawn_local(async move { input.click() })
    }
    pub(super) fn file(&mut self, file: web_sys::File) {
        if !self.editable() {
            return;
        }
        let page = self.page.id.clone();
        if self.file_mode == "import" {
            if file.size() > 1_000_000. {
                self.c.notify("Choose a smaller Markdown file.");
                return;
            }
            self.run(
                async move {
                    Ok(JsFuture::from(file.text())
                        .await?
                        .as_string()
                        .unwrap_or_default())
                },
                move |s, text| {
                    if s.page.id == page {
                        s.markdown(text, true)
                    }
                },
            );
            return;
        }
        if file.size() > 10485760.
            || !matches!(
                file.type_().as_str(),
                "image/png" | "image/jpeg" | "image/webp"
            )
        {
            self.c.notify("Choose a PNG, JPEG or WebP up to 10 MiB.");
            return;
        }
        let cover = self.file_mode == "cover";
        let target = self.file_target.clone();
        self.c.notify("Uploading private image…");
        self.run(api::image(file), move |s, asset| {
            if s.page.id != page || !s.editable() {
                s.c.notify("Return to the page and select the image again.");
                return;
            }
            s.c.notify("Image uploaded.");
            s.checkpoint();
            if cover {
                s.page.document.cover_id = Some(asset.id);
                s.page.document.cover_y = 50;
                s.render();
                s.changed()
            } else {
                let v = &mut s.page.document.blocks;
                let b = Block {
                    asset_id: Some(asset.id),
                    alt: Some(String::new()),
                    width: Some(100),
                    align: Some("center".into()),
                    ..block("image")
                };
                let id = b.id.clone();
                if let Some((v, i)) = locate(v, &target)
                    && v[i].kind != "cell"
                {
                    if v[i].kind == "paragraph"
                        && v[i].content.is_empty()
                        && v[i].children.is_empty()
                    {
                        v[i] = b
                    } else {
                        v.insert(i + 1, b)
                    }
                } else {
                    v.push(b)
                }
                s.finish(&id, 0)
            }
        })
    }
    pub(super) fn markdown(&mut self, text: String, import: bool) {
        if text.is_empty() || !self.editable() {
            return;
        }
        let c = self.caret.clone();
        let page = self.page.id.clone();
        let rev = self.revision;
        self.run(
            async move {
                api::send::<JournalDocument>(
                    "POST",
                    "/journal/markdown",
                    &MarkdownInput { markdown: text },
                )
                .await
            },
            move |s, mut doc| {
                if !s.editable()
                    || s.page.id != page
                    || s.revision != rev
                    || doc.schema_version != 1
                {
                    s.c.notify("The page changed. Paste or import again.");
                    return;
                }
                if doc.blocks.is_empty() {
                    return;
                }
                s.checkpoint();
                fresh(&mut doc.blocks);
                let blocks = &mut s.page.document.blocks;
                if !import && let Some((v, i)) = locate(blocks, &c.id) {
                    let b = &mut v[i];
                    if doc.blocks.len() == 1 && doc.blocks[0].kind == "paragraph"
                        || b.kind == "cell"
                    {
                        let runs = doc
                            .blocks
                            .into_iter()
                            .flat_map(|b| b.content)
                            .collect::<Vec<_>>();
                        let end = c.start + runs.iter().map(|r| units(&r.text)).sum::<usize>();
                        replace(b, c.start, c.end, runs);
                        s.finish(&c.id, end);
                        return;
                    }
                    let tail = slice(&b.content, c.end, usize::MAX);
                    b.content = slice(&b.content, 0, c.start);
                    if !tail.is_empty() {
                        doc.blocks.push(Block {
                            content: tail,
                            ..block("paragraph")
                        })
                    }
                    let end = i + usize::from(
                        b.content.is_empty() && b.children.is_empty() && b.kind == "paragraph",
                    );
                    let start = if end > i { i } else { i + 1 };
                    let id = doc.blocks.last().unwrap().id.clone();
                    v.splice(start..i + 1, doc.blocks);
                    s.finish(&id, usize::MAX)
                } else {
                    if blocks.len() == 1
                        && blocks[0].kind == "paragraph"
                        && blocks[0].content.is_empty()
                        && blocks[0].children.is_empty()
                    {
                        blocks.clear()
                    }
                    let id = doc.blocks[0].id.clone();
                    blocks.extend(doc.blocks);
                    s.finish(&id, 0)
                }
            },
        )
    }
    pub(super) fn transfer(&mut self, id: String, moving: bool) {
        if self.queue.contains_key(&id) {
            self.c.notify("Save the destination draft first.");
            return;
        }
        let ids = self.ids();
        let mut data = remove(&mut self.page.document.blocks.clone(), &ids);
        if !moving {
            fresh(&mut data)
        }
        let page = self.page.id.clone();
        let rev = self.revision;
        let c = self.c;
        let g = self.generation;
        self.close_menu();
        self.run(
            async move {
                let url = path(&id);
                let mut dest = api::get::<JournalPage>(&url).await?;
                if c.generation.get_value() != g
                    || dest.locked
                    || dest.deleted_at.is_some()
                    || dest.document.schema_version != 1
                {
                    return Err("Destination unavailable.".into());
                }
                dest.document.blocks.extend(data);
                api::send::<JournalPage>("PUT", &url, &write(&dest)).await
            },
            move |s, _| {
                if moving && s.page.id == page && s.revision == rev && s.editable() {
                    s.checkpoint();
                    remove(&mut s.page.document.blocks, &ids);
                    s.finish("", 0);
                    s.c.notify("Blocks moved.")
                } else {
                    s.c.notify("Blocks copied. The original is still here.")
                }
                s.timeline(false)
            },
        )
    }
    pub(super) fn templates(&mut self) {
        let p = self.pop("templates", "Templates");
        add(&p, "small", "", "Loading…");
        self.place(&self.el("[data-act=options]"));
        let ticket = self.menu_ticket;
        self.run(
            api::get::<JournalTemplates>("/journal/templates"),
            move |s, result| {
                if ticket != s.menu_ticket {
                    return;
                }
                s.templates = result.items;
                let p = s.pop("templates", "Start from a template");
                for t in &s.templates {
                    let line = add(&p, "div", "j-template", "");
                    let el = button(
                        &line,
                        "use-template",
                        &format!("{} {}", t.document.icon.as_deref().unwrap_or(""), t.name),
                    );
                    attr(&el, "data-id", &t.id);
                    if !t.built_in {
                        for (act, label, hint) in [
                            ("replace-template", "↻", "Update from this page"),
                            ("delete-template", "×", "Delete template"),
                        ] {
                            let el = tool(&line, act, label, hint);
                            attr(&el, "data-id", &t.id);
                        }
                    }
                }
                if s.editable() {
                    button(&p, "save-template", "＋ Save page as template");
                }
                s.place(&s.el("[data-act=options]"))
            },
        )
    }
    pub(super) fn template(&mut self, act: &str, id: &str, name: String) {
        let t = self.templates.iter().find(|t| t.id == id).cloned();
        if act == "use-template" {
            if let Some(t) = t
                && t.document.schema_version == 1
            {
                let mut p = blank();
                p.document = t.document;
                p.tags = t.tags;
                fresh(&mut p.document.blocks);
                self.accept(p);
                self.changed();
                self.compact()
            }
            return;
        }
        if !self.editable() || t.as_ref().is_some_and(|t| t.built_in) {
            return;
        }
        let id = t.as_ref().map(|v| v.id.clone()).unwrap_or_else(uuid);
        let url = format!("/journal/templates/{}", encode(&id));
        self.close_menu();
        if act == "delete-template" {
            if let Some(t) = t
                && confirm("Delete this private template?")
            {
                self.run(
                    async move { api::delete(&format!("{url}?version={}", t.version)).await },
                    |s, _| s.templates(),
                )
            }
        } else {
            if t.is_some() && !confirm("Replace the template with this page?") {
                return;
            }
            let input = JournalTemplateInput {
                name: t.as_ref().map(|t| t.name.clone()).unwrap_or(name),
                tags: self.page.tags.clone(),
                document: self.page.document.clone(),
                version: t.map(|v| v.version),
            };
            self.run(
                async move { api::send::<JournalTemplate>("PUT", &url, &input).await },
                |s, _| s.templates(),
            )
        }
    }
    pub(super) fn history(&mut self, cursor: &str) {
        let mut url = format!("{}/history", path(&self.page.id));
        if !cursor.is_empty() {
            url.push_str(&format!("?cursor={}", encode(cursor)))
        }
        let ticket = self.open_ticket;
        self.run(
            async move { api::get::<JournalHistory>(&url).await },
            move |s, h| {
                if s.open_ticket != ticket {
                    return;
                }
                let p = s.pop("history", "Past 30 days");
                if h.items.is_empty() {
                    add(&p, "small", "", "No earlier versions yet.");
                }
                for v in h.items {
                    let el = button(
                        &p,
                        "preview",
                        &format!(
                            "{} · {}",
                            s.date(&v.created_at, "%b %-d, %H:%M"),
                            title(&v.title)
                        ),
                    );
                    attr(&el, "data-id", &v.id)
                }
                if let Some(cur) = h.next_cursor {
                    let el = button(&p, "older", "Older versions");
                    attr(&el, "data-id", &cur)
                }
                s.place(&s.el("[data-act=options]"))
            },
        )
    }
    pub(super) fn preview(&mut self, id: String) {
        let ticket = self.open_ticket;
        let url = format!("{}/history/{}", path(&self.page.id), encode(&id));
        self.run(
            async move { api::get::<JournalWrite>(&url).await },
            move |s, snapshot| {
                if s.open_ticket != ticket
                    || s.dirty()
                    || snapshot.document.schema_version != 1
                    || s.preview.is_some()
                {
                    return;
                }
                s.preview = Some(write(&s.page));
                s.revision_id = id;
                s.page.document = snapshot.document;
                s.page.tags = snapshot.tags;
                s.close_menu();
                s.render();
                s.el("#j-scroll").set_scroll_top(0)
            },
        )
    }
    pub(super) fn cancel_preview(&mut self) {
        if let Some(old) = self.preview.take() {
            self.page.document = old.document;
            self.page.tags = old.tags;
            self.render()
        }
    }
    pub(super) fn persisted(&mut self) -> bool {
        if self.dirty() || self.remote || self.busy || self.page.version == 0 {
            self.c.notify("Save or resolve this page first.");
            return false;
        }
        true
    }
    pub(super) fn lifecycle(&mut self, act: &str) {
        if !self.persisted() {
            return;
        }
        if act == "purge"
            && !confirm("Permanently delete this page and its history? This cannot be undone.")
        {
            return;
        }
        if act == "restore-revision" && (self.page.locked || !confirm("Restore this version?")) {
            return;
        }
        let version = self.page.version;
        let url = path(&self.page.id);
        let suffix = match act {
            "purge" => "/purge".into(),
            "remove" => "".into(),
            "restore" => "/restore".into(),
            _ => format!("/history/{}", encode(&self.revision_id)),
        };
        let delete = matches!(act, "remove" | "purge");
        self.busy = true;
        self.close_menu();
        self.render();
        let c = self.c;
        let g = self.generation;
        spawn_local(async move {
            if c.generation.get_value() != g {
                return;
            }
            let result = if delete {
                api::delete(&format!("{url}{suffix}?version={version}"))
                    .await
                    .map(|_| None)
            } else {
                api::send::<JournalPage>("POST", &format!("{url}{suffix}"), &Version { version })
                    .await
                    .map(Some)
            };
            if c.generation.get_value() != g {
                return;
            }
            with(c, |s| {
                s.busy = false;
                match &result {
                    Ok(page) => {
                        s.accept(page.clone().unwrap_or_else(blank));
                        s.list.clear();
                        s.timeline(false);
                        if delete {
                            s.ready = false;
                            clear(&s.el("#j-meta"));
                            clear(&s.el("#j-blocks"));
                            clear(&s.el("#j-foot"));
                            s.status()
                        }
                    }
                    Err(_) => s.render(),
                }
            });
            if let Err(e) = result {
                c.fail(e)
            }
        })
    }
    pub(super) fn export(&mut self, fmt: &str) {
        if !self.persisted() {
            return;
        }
        let url = format!("{}/export?format={fmt}", path(&self.page.id));
        let name = format!("journal.{fmt}");
        self.close_menu();
        self.run(async move { api::download(&url, &name).await }, |_, _| {})
    }
}
pub(super) fn confirm(s: &str) -> bool {
    window().confirm_with_message(s).unwrap_or(false)
}

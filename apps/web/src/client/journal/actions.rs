use super::*;
use library::confirm;
impl Book {
    pub(super) fn compact(&self) {
        if self.root.client_width() < 760 {
            self.show_list(false)
        }
    }
    pub(super) fn duplicate(&mut self) {
        self.checkpoint();
        let ids = self.ids();
        let mut copy = remove(&mut self.page.document.blocks.clone(), &ids);
        fresh(&mut copy);
        if let Some(b) = copy.first() {
            let id = b.id.clone();
            if let Some(dest) = ids.iter().rev().find(|v| {
                parent(&self.page.document.blocks, v).is_none_or(|p| !ids.contains(&p.id))
            }) {
                insert(&mut self.page.document.blocks, dest, true, copy);
                self.finish(&id, 0)
            }
        }
    }
    pub(super) fn delete_blocks(&mut self) {
        self.checkpoint();
        let ids = self.ids();
        remove(&mut self.page.document.blocks, &ids);
        self.finish("", 0)
    }
    fn copy_page(&mut self, rescue: bool) {
        let mut p = blank();
        p.document = self.page.document.clone();
        p.tags = self.page.tags.clone();
        p.links = self.page.links.clone();
        fresh(&mut p.document.blocks);
        if !rescue {
            p.document.title = format!("{} · Copy", title(&p.document.title))
        }
        let original = self.page.id.clone();
        self.accept(p);
        self.changed();
        if rescue
            && self
                .c
                .read::<Draft>(&format!("page.{}", self.page.id))
                .is_some()
        {
            self.c.discard(&format!("page.{original}"));
            self.queue.remove(&original);
        }
    }
    pub(super) fn apply(&mut self) {
        let value = val(&self.el("#j-value"));
        self.apply_text(value.trim())
    }
    fn apply_text(&mut self, value: &str) {
        if !self.editable() {
            return;
        }
        let mode = self.palette.mode.clone();
        if mode == "href" {
            self.format("href", value);
            return;
        }
        if mode == "save-template" {
            if !value.is_empty() {
                self.template(&mode, "", value.into())
            }
            return;
        }
        self.checkpoint();
        let optional = (!value.is_empty()).then(|| value.to_string());
        match mode.as_str() {
            "tags" => {
                self.page.tags = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            }
            "icon" => self.page.document.icon = optional,
            _ => {
                if let Some(b) = get(&mut self.page.document.blocks, &self.caret.id) {
                    match mode.as_str() {
                        "callout-emoji" => b.icon = optional,
                        "alt" => b.alt = optional,
                        "language" => b.language = optional,
                        "width" => {
                            if let Ok(w) = value.parse::<i32>() {
                                b.width = Some(w.clamp(1, 100))
                            } else {
                                self.c.notify("Enter a percentage from 1 to 100.");
                                return;
                            }
                        }
                        _ => return,
                    }
                }
            }
        }
        self.close_menu();
        self.render();
        self.changed()
    }
    fn table(&mut self, id: &str, act: &str) {
        self.checkpoint();
        let Some(b) = get(&mut self.page.document.blocks, id) else {
            return;
        };
        let n = b.children[0].children.len();
        match act {
            "row+" => b.children.push(row(n)),
            "row-" if b.children.len() > 1 => {
                b.children.pop();
            }
            "col+" if n < 32 => {
                for r in &mut b.children {
                    r.children.push(block("cell"))
                }
            }
            "col-" if n > 1 => {
                for r in &mut b.children {
                    r.children.pop();
                }
            }
            _ => return,
        }
        self.finish("", 0)
    }
    fn inbox(&mut self) {
        let Some(b) = all(&self.page.document.blocks)
            .into_iter()
            .find(|b| b.id == self.caret.id && b.kind == "todo")
        else {
            return;
        };
        let input = TaskInput {
            title: b.text(),
            notes: String::new(),
            completed: false,
            in_progress: None,
            project_id: None,
            assignee_id: None,
            parent_id: None,
            labels: vec![],
            priority: 0,
            scheduled_on: None,
            due_on: None,
            reminder_at: None,
            recurrence: "none".into(),
            version: None,
        };
        self.close_menu();
        self.run(
            async move { api::send::<Task>("POST", "/tasks", &input).await },
            |s, _| {
                s.c.schedule_sync();
                s.c.notify("Created a personal task in Inbox.")
            },
        )
    }
    pub(super) fn click(&mut self, t: &Element, shift: bool) {
        if let Some(link) = nearest(t, "[data-ref]") {
            let id = data(&link, "data-ref");
            if self.page.links.iter().any(|p| p.id == id) {
                self.open(id, false)
            }
            return;
        }
        if let Some(link) = nearest(t, "[data-url]") {
            let url = data(&link, "data-url");
            if safe(&url) {
                let _ = window().open_with_url_and_target_and_features(
                    &url,
                    "_blank",
                    "noopener,noreferrer",
                );
            }
            return;
        }
        let Some(el) = nearest(t, "[data-act]") else {
            return;
        };
        let action = data(&el, "data-act");
        let act = action.as_str();
        let id = data(&el, "data-id");
        let block_id = bid(&el);
        let anchor = self
            .canvas(&self.caret.id)
            .unwrap_or_else(|| self.el("[data-act=options]"));
        let cid = self.caret.id.clone();
        if self.busy {
            return;
        }
        match act {
            "back" => self.travel(Travel::Back),
            "forward" => self.travel(Travel::Forward),
            "timeline" => {
                let shown = self.el("#j-list").get_bounding_client_rect().width() > 0.;
                self.show_list(!shown)
            }
            "hide" => self.show_list(false),
            "zen" => {
                let _ = self.root.class_list().toggle("zen");
            }
            "new" => {
                self.accept(blank());
                self.compact();
                focus(&self.el(".j-title"))
            }
            "all" | "favorites" | "trash" => {
                self.view = act.into();
                self.list.clear();
                self.cursor = None;
                self.timeline(false)
            }
            "more" => self.timeline(true),
            "open" => {
                self.compact();
                self.open(id, false)
            }
            "legacy" => self.legacy(el.id()),
            "retry" => self.save(self.page.id.clone()),
            "reload" => {
                if self.dirty() && !confirm("Discard the local draft and reload?") {
                    return;
                }
                if self.page.version == 0 {
                    self.c.discard(&format!("page.{}", self.page.id));
                    self.queue.remove(&self.page.id);
                    self.accept(blank())
                } else {
                    self.open(self.page.id.clone(), true)
                }
            }
            "copy-page" | "duplicate-page" => self.copy_page(act == "copy-page"),
            "options" => self.options(&el),
            "favorite"
                if self.ready && self.page.deleted_at.is_none() && self.preview.is_none() =>
            {
                self.page.favorite = !self.page.favorite;
                self.changed()
            }
            "lock" | "unlock" => {
                self.page.locked = act == "lock";
                self.close_menu();
                self.render();
                self.changed()
            }
            "templates" => self.templates(),
            "use-template" | "delete-template" | "replace-template" => {
                self.template(act, &id, String::new())
            }
            "history" | "older" => {
                if self.persisted() {
                    self.history(&id)
                }
            }
            "preview" => self.preview(id),
            "cancel-preview" => self.cancel_preview(),
            "remove" | "restore" | "purge" | "restore-revision" => self.lifecycle(act),
            "md" | "zip" => self.export(act),
            "mood" => {
                let p = self.pop("mood", "How are you feeling today?");
                let selected = self.c.data.with_untracked(|s| {
                    s.days
                        .iter()
                        .find(|d| d.date == s.today)
                        .and_then(|d| d.mood)
                });
                for start in [1, 6] {
                    let row = add(&p, "div", "j-row", "");
                    for i in start..start + 5 {
                        let el = button(&row, "score", &i.to_string());
                        class(&el, "active", selected == Some(i))
                    }
                }
                self.place(&anchor)
            }
            "score" => {
                self.close_menu();
                if let Ok(score) = el.text_content().unwrap_or_default().parse() {
                    mood(self.c, score)
                }
            }
            "jump" => {
                if let Some(dest) = document().get_element_by_id(&format!("block-{id}")) {
                    reveal(&dest)
                }
            }
            "toggle" => {
                let edit = self.editable();
                if edit {
                    self.checkpoint()
                }
                if let Some(b) = get(&mut self.page.document.blocks, &block_id) {
                    b.collapsed = Some(!b.collapsed.unwrap_or(false));
                    self.blocks();
                    if edit {
                        self.changed()
                    }
                }
            }
            _ if !self.editable() => {}
            "undo" | "redo" => self.undo(act == "redo"),
            "tags" => self.prompt(
                "tags",
                "Tags, separated by commas",
                &self.page.tags.join(", "),
                &el,
            ),
            "icon" => self.prompt(
                "icon",
                "Page icon",
                &self.page.document.icon.clone().unwrap_or_default(),
                &el,
            ),
            "save-template" => self.prompt(
                act,
                "Template name",
                &self.page.document.title.clone(),
                &anchor,
            ),
            "cover" | "import" => self.pick(act),
            "uncover" | "font" | "size" | "wide" => {
                self.checkpoint();
                let d = &mut self.page.document;
                match act {
                    "font" => d.font = id,
                    "size" => d.text_size = id,
                    "wide" => d.wide = !d.wide,
                    _ => d.cover_id = None,
                }
                self.close_menu();
                self.render();
                self.changed()
            }
            "reposition" => {
                self.checkpoint();
                let p = self.pop("position", "Vertical position");
                let range = field(
                    &p,
                    "j-position",
                    "Cover position",
                    &self.page.document.cover_y.to_string(),
                );
                attr(&range, "type", "range");
                self.place(&el)
            }
            "append" => self.add_block("", false),
            "child" => self.add_block(&block_id, true),
            "grip" | "plus" => {
                self.caret = Caret::at(&block_id, 0);
                if act == "grip" {
                    if shift || !self.selected.contains(&block_id) {
                        self.select(&block_id, shift)
                    }
                    self.block_menu(&el)
                } else {
                    self.picker("insert", "", 0, &el)
                }
            }
            "delete" => self.delete_blocks(),
            "duplicate" => self.duplicate(),
            "move" | "copy" | "turn" => self.picker(act, "", 0, &anchor),
            "up" | "down" | "indent" | "outdent" => self.move_blocks(act, ""),
            "inbox" => self.inbox(),
            "choice" => self.choose(id),
            "apply" => self.apply(),
            "emoji" => self.apply_text(&el.text_content().unwrap_or_default()),
            "href" => self.prompt("href", "Link URL", "", &anchor),
            "colors" | "callout-icon" => {
                if act == "callout-icon" {
                    self.caret = Caret::at(&block_id, 0)
                }
                self.colors(&anchor, act == "callout-icon")
            }
            "bold" | "italic" | "underline" | "strike" | "plain" | "code" | "color"
            | "highlight" => self.format(act, &id),
            "language" | "alt" | "width" | "callout-emoji" => {
                if act == "language" {
                    self.caret = Caret::at(&block_id, 0)
                }
                if let Some(b) = get(&mut self.page.document.blocks, &self.caret.id) {
                    let (label, value) = match act {
                        "language" => ("Code language", b.language.clone()),
                        "alt" => ("Alternative text", b.alt.clone()),
                        "width" => ("Image width (%)", Some(b.width.unwrap_or(100).to_string())),
                        _ => ("Callout symbol", b.icon.clone()),
                    };
                    self.prompt(act, label, &value.unwrap_or_default(), &anchor)
                }
            }
            "tint" | "align" => {
                self.checkpoint();
                if let Some(b) = get(&mut self.page.document.blocks, &cid) {
                    if act == "align" {
                        b.align = el.text_content()
                    } else {
                        b.color = Some(id)
                    }
                    self.finish(&cid, 0)
                }
            }
            "row+" | "row-" | "col+" | "col-" => self.table(&block_id, act),
            _ => {}
        }
    }
}

use super::*;
impl Book {
    fn frame(&self) -> Frame {
        Frame {
            doc: self.page.document.clone(),
            tags: self.page.tags.clone(),
            caret: self.caret.clone(),
        }
    }
    pub(super) fn checkpoint(&mut self) {
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.frame());
        self.redo.clear();
        self.typing.clear()
    }
    pub(super) fn undo(&mut self, redo: bool) {
        if !self.editable() {
            return;
        }
        let Some(f) = (if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        }) else {
            return;
        };
        let prev = self.frame();
        if redo {
            self.undo.push(prev)
        } else {
            self.redo.push(prev)
        }
        self.page.document = f.doc;
        self.page.tags = f.tags;
        self.caret = f.caret;
        self.typing.clear();
        self.selected.clear();
        self.close_menu();
        self.render();
        self.restore_caret();
        self.changed()
    }
    pub(super) fn finish(&mut self, id: &str, pos: usize) {
        self.pending_mark = None;
        self.caret = Caret::at(id, pos);
        self.close_menu();
        self.selected.clear();
        if self.page.document.blocks.is_empty() {
            let b = block("paragraph");
            self.caret = Caret::at(&b.id, 0);
            self.page.document.blocks.push(b)
        }
        self.blocks();
        self.restore_caret();
        self.changed()
    }
    pub(super) fn ids(&self) -> Vec<String> {
        if self.selected.is_empty() {
            vec![self.caret.id.clone()]
        } else {
            self.selected.clone()
        }
    }
    pub(super) fn select(&mut self, id: &str, extend: bool) {
        let mut ids = vec![];
        each(&self.root, "[data-block]:has(> .j-rail)", |el| {
            ids.push(bid(&el))
        });
        if !id.is_empty() && !ids.iter().any(|v| v == id) {
            return;
        }
        self.selected = if extend
            && let Some(i) = ids.iter().position(|v| v == &self.anchor)
            && let Some(j) = ids.iter().position(|v| v == id)
        {
            ids[i.min(j)..=i.max(j)].to_vec()
        } else if id.is_empty() {
            vec![]
        } else {
            self.anchor = id.into();
            vec![id.into()]
        };
        each(&self.root, "[data-block]", |el| {
            class(&el, "picked", self.selected.contains(&bid(&el)))
        });
    }
    pub(super) fn move_blocks(&mut self, act: &str, target: &str) {
        let ids = self.ids();
        self.checkpoint();
        if reposition(&mut self.page.document.blocks, &ids, act, target) {
            self.finish(&ids[0], self.caret.start)
        }
    }
    pub(super) fn add_block(&mut self, id: &str, child: bool) {
        self.checkpoint();
        let b = block("paragraph");
        let next = b.id.clone();
        let v = &mut self.page.document.blocks;
        if child && let Some(parent) = get(v, id) {
            parent.children.push(b)
        } else if id.is_empty() {
            v.push(b)
        } else {
            insert(v, id, true, vec![b]);
        }
        self.finish(&next, 0)
    }
    pub(super) fn transform(&mut self, kind: &str, remove: usize) {
        let ids = self.ids();
        self.checkpoint();
        let mut next = ids[0].clone();
        let mut pos = self.caret.start.saturating_sub(remove);
        for id in ids {
            let v = &mut self.page.document.blocks;
            let Some((v, i)) = locate(v, &id) else {
                continue;
            };
            let old = &mut v[i];
            if matches!(old.kind.as_str(), "image" | "cell" | "table" | "columns") {
                continue;
            }
            if remove > 0 {
                replace(old, pos, self.caret.start, vec![])
            }
            let mut b = block(kind);
            if container(&b.kind) || (!can_nest(kind) && !old.children.is_empty()) {
                let n = i + usize::from(!old.text().is_empty() || !old.children.is_empty());
                if n == i {
                    b.id = old.id.clone();
                    v.remove(i);
                }
                next = b.id.clone();
                if matches!(kind, "toc" | "divider") {
                    let p = block("paragraph");
                    next = p.id.clone();
                    v.splice(n..n, [b, p]);
                } else {
                    if let Some(t) = all(&b.children).into_iter().find(|b| !container(&b.kind)) {
                        next = t.id.clone()
                    }
                    v.insert(n, b);
                }
                pos = 0;
            } else {
                b.content = std::mem::take(&mut old.content);
                b.children = std::mem::take(&mut old.children);
                b.id = id;
                *old = b
            }
        }
        self.finish(&next, pos)
    }
    pub(super) fn format(&mut self, act: &str, value: &str) {
        if !self.editable() {
            return;
        }
        let c = self.caret.clone();
        if c.start == c.end && self.selected.is_empty() {
            if matches!(act, "bold" | "italic" | "underline" | "strike" | "code") {
                let mut mark = self
                    .pending_mark
                    .take()
                    .filter(|(at, _)| at == &c)
                    .map(|(_, span)| span)
                    .unwrap_or_default();
                if let Some(i) = mark.marks.iter().position(|v| v == act) {
                    mark.marks.remove(i);
                } else {
                    mark.marks.push(act.to_string());
                }
                self.typing.clear();
                self.pending_mark = Some((c, mark));
            } else if act == "href" && safe(value) {
                self.checkpoint();
                if let Some(b) = get(&mut self.page.document.blocks, &c.id) {
                    replace(
                        b,
                        c.start,
                        c.end,
                        vec![Span {
                            href: Some(value.into()),
                            ..Span::plain(value)
                        }],
                    );
                    self.finish(&c.id, c.start + units(value))
                }
            }
            return;
        }
        self.checkpoint();
        for id in self.ids() {
            let Some(b) = get(&mut self.page.document.blocks, &id) else {
                continue;
            };
            let (a, z) = if self.selected.is_empty() {
                (c.start, c.end)
            } else {
                (0, units(&b.text()))
            };
            let mut runs = slice(&b.content, a, z);
            let unset = runs.iter().all(|r| r.marks.iter().any(|m| m == act));
            for r in &mut runs {
                match act {
                    "href" => {
                        if !value.is_empty() && !safe(value) {
                            self.c.notify("Use an HTTP, HTTPS or email link.");
                            return;
                        }
                        r.page_id = None;
                        r.href = (!value.is_empty()).then(|| value.into())
                    }
                    "color" => r.color = (!value.is_empty()).then(|| value.into()),
                    "highlight" => r.highlight = (!value.is_empty()).then(|| value.into()),
                    "plain" => *r = Span::plain(&r.text),
                    _ => {
                        r.marks.retain(|m| m != act);
                        if !unset {
                            r.marks.push(act.into())
                        }
                    }
                }
            }
            replace(b, a, z, runs)
        }
        self.close_menu();
        self.blocks();
        self.restore_caret();
        self.changed()
    }
    fn enter(&mut self, soft: bool) {
        let c = self.caret.clone();
        self.checkpoint();
        let v = &mut self.page.document.blocks;
        let Some((v, i)) = locate(v, &c.id) else {
            return;
        };
        let b = &mut v[i];
        let k = b.kind.clone();
        if soft || matches!(k.as_str(), "code" | "cell") {
            replace(b, c.start, c.end, vec![Span::plain("\n")]);
            self.finish(&c.id, c.start + 1);
            return;
        }
        if matches!(
            k.as_str(),
            "todo" | "toggle" | "bullet" | "number" | "quote"
        ) && b.text().is_empty()
        {
            self.transform("paragraph", 0);
            return;
        }
        let mut next = block(if matches!(k.as_str(), "todo" | "bullet" | "number") {
            &k
        } else {
            "paragraph"
        });
        next.content = slice(&b.content, c.end, usize::MAX);
        b.content = slice(&b.content, 0, c.start);
        let id = next.id.clone();
        if k == "toggle" && b.collapsed != Some(true) {
            b.children.insert(0, next)
        } else {
            v.insert(i + 1, next)
        }
        self.finish(&id, 0)
    }
    fn merge(&mut self, back: bool) {
        let id = self.caret.id.clone();
        self.checkpoint();
        let v = &mut self.page.document.blocks;
        let nested = parent(v, &id).is_some_and(|p| p.kind != "column");
        let Some((v, i)) = locate(v, &id) else { return };
        if back && !matches!(v[i].kind.as_str(), "paragraph" | "cell" | "image") {
            self.transform("paragraph", 0);
            return;
        }
        if i == 0 && back {
            if nested {
                self.move_blocks("outdent", "")
            }
            return;
        }
        let j = if back { i - 1 } else { i };
        if j + 1 >= v.len() {
            return;
        }
        if v[j].kind == "cell" || v[j + 1].kind == "cell" {
            return;
        }
        if container(&v[j].kind) || container(&v[j + 1].kind) || v[j + 1].kind == "image" {
            let idx = if back { j } else { j + 1 };
            if matches!(v[idx].kind.as_str(), "divider" | "toc") {
                v.remove(idx);
                self.finish(&id, self.caret.start)
            }
            return;
        }
        if !can_nest(&v[j].kind) && !v[j + 1].children.is_empty() {
            return;
        }
        let tail = v.remove(j + 1);
        let b = &mut v[j];
        let at = units(&b.text());
        b.content.extend(tail.content);
        b.children.extend(tail.children);
        let dest = b.id.clone();
        self.finish(&dest, at)
    }
    fn input(&mut self, el: &Element, shortcut: bool) {
        if !self.editable() || self.composing {
            return;
        }
        let heading = el.class_list().contains("j-title");
        let id = if heading { "title".into() } else { bid(el) };
        let value = el.text_content().unwrap_or_default();
        let now = js_sys::Date::now();
        if self.typing != id || now - self.last_edit > 900. {
            self.checkpoint();
            self.typing = id.clone()
        }
        self.last_edit = now;
        if heading {
            self.page.document.title = value;
            self.changed();
            return;
        }
        self.caret = selection(el).unwrap_or_else(|| Caret::at(&id, units(&value)));
        let at = self.caret.start;
        let Some(b) = get(&mut self.page.document.blocks, &id) else {
            return;
        };
        sync_text(b, &value, at);
        if value.is_empty() {
            clear(el)
        }
        if matches!(b.kind.as_str(), "h1" | "h2" | "h3") {
            each(&self.root, "[data-act=jump]", |jump| {
                if data(&jump, "data-id") == id {
                    jump.set_text_content(Some(title(&value)))
                }
            });
        }
        if let Some((start, mark)) = &mut self.pending_mark
            && start.id == id
            && !mark.marks.is_empty()
        {
            *start = self.caret.clone();
        }
        if shortcut && b.kind != "code" {
            let prefix = section(&value, 0, at);
            let kind = match prefix.as_str() {
                "# " => "h1",
                "## " => "h2",
                "### " => "h3",
                "- " | "+ " | "* " => "bullet",
                "1. " => "number",
                "> " => "toggle",
                "\" " => "quote",
                "[] " | "- [ ] " => "todo",
                "```" | "``` " => "code",
                "---" => "divider",
                "[ ] " if b.kind == "bullet" => "todo",
                _ => "",
            };
            if !kind.is_empty() && can_nest(&b.kind) {
                self.transform(kind, at);
                return;
            }
            if let Some(pos) = inline(b, at) {
                self.finish(&id, pos);
                return;
            }
            if let Some((_, q)) = prefix.rsplit_once("[[")
                && !q.contains([']', '\n'])
            {
                self.picker("link", q, units(q) + 2, el);
            } else if let Some((before, q)) = prefix.rsplit_once('/')
                && (before.is_empty() || before.ends_with(' '))
                && !q.contains('/')
                && can_nest(&b.kind)
            {
                self.slash(q, units(q) + 1, el);
            } else {
                self.close_menu()
            }
        }
        self.changed()
    }
    fn jump_text(&mut self, id: &str, up: bool, edge: bool) -> bool {
        let mut ids = vec![];
        each(&self.root, ".j-text", |el| ids.push(bid(&el)));
        let Some(idx) = ids.iter().position(|s| s == id) else {
            return false;
        };
        let Some(dest) = idx
            .checked_add_signed(if up { -1 } else { 1 })
            .and_then(|i| ids.get(i))
        else {
            return false;
        };
        let len = self
            .canvas(dest)
            .map(|v| units(&v.text_content().unwrap_or_default()))
            .unwrap_or(0);
        self.caret = Caret::at(
            dest,
            if edge {
                if up { len } else { 0 }
            } else {
                self.caret.start.min(len)
            },
        );
        self.restore_caret();
        true
    }
    fn key(&mut self, e: &KeyboardEvent, target: &Element) -> bool {
        if self.composing || e.is_composing() {
            return false;
        }
        let k = e.key();
        let key = k.as_str();
        let cmd = e.ctrl_key() || e.meta_key();
        let shift = e.shift_key();
        if self.menu_key(key) {
            return true;
        }
        if cmd && matches!(key, "[" | "]") {
            self.travel(if key == "[" {
                Travel::Back
            } else {
                Travel::Forward
            });
            return true;
        }
        if key == "Escape" {
            self.select("", false);
            class(&self.root, "zen", false);
            self.close_menu();
            return true;
        }
        if target.id() == "j-grip" && matches!(key, "ArrowLeft" | "ArrowRight") {
            self.width(
                self.el("#j-list").client_width() + if key == "ArrowRight" { 16 } else { -16 },
            );
            return true;
        }
        if !self.editable() {
            return false;
        }
        if nearest(target, ".j-text,.j-title").is_some() && cmd && key.eq_ignore_ascii_case("z") {
            self.undo(shift);
            return true;
        }
        if target.class_list().contains("j-title") && key == "Enter" {
            if let Some(el) = self.root.query_selector(".j-text").ok().flatten() {
                self.caret = Caret::at(&bid(&el), 0);
                self.restore_caret()
            } else {
                self.add_block("", false)
            }
            return true;
        }
        if !target.class_list().contains("j-text") && self.selected.is_empty() {
            return false;
        }
        if target.tag_name() == "INPUT" {
            return false;
        }
        if let Some(sel) = selection(target) {
            self.caret = sel
        }
        let id = self.caret.id.clone();
        let Some(b) = all(&self.page.document.blocks)
            .into_iter()
            .find(|b| b.id == id)
        else {
            return false;
        };
        let end = units(&b.text());
        let at = self.caret.start;
        let empty = at == self.caret.end;
        let cell = b.kind == "cell";
        let up = key == "ArrowUp";
        match key {
            "x" | "X" if cmd && shift => self.format("strike", ""),
            "b" | "i" | "u" | "e" if cmd => self.format(
                match key {
                    "b" => "bold",
                    "i" => "italic",
                    "u" => "underline",
                    _ => "code",
                },
                "",
            ),
            "k" if cmd => self.prompt("href", "Link URL", "", target),
            "d" if cmd && !cell => self.duplicate(),
            "s" if cmd => self.save(self.page.id.clone()),
            "ArrowUp" | "ArrowDown" if (cmd && shift || e.alt_key()) && !cell => {
                self.move_blocks(if up { "up" } else { "down" }, "")
            }
            "ArrowUp" | "ArrowDown" if shift && !cell && (up && at == 0 || !up && at == end) => {
                if self.selected.is_empty() {
                    self.select(&id, false)
                }
                if self.jump_text(&id, up, true) {
                    self.select(&self.caret.id.clone(), true)
                }
            }
            "ArrowUp" | "ArrowDown" if empty => {
                let rect = window()
                    .get_selection()
                    .ok()
                    .flatten()
                    .and_then(|s| s.get_range_at(0).ok())
                    .map(|r| r.get_bounding_client_rect());
                let bounds = target.get_bounding_client_rect();
                if rect.is_none_or(|r| {
                    r.height() == 0.
                        || if up {
                            r.top() - bounds.top() < 18.
                        } else {
                            bounds.bottom() - r.bottom() < 18.
                        }
                }) {
                    return self.jump_text(&id, up, false);
                }
                return false;
            }
            "ArrowLeft" if empty && at == 0 => return self.jump_text(&id, true, true),
            "ArrowRight" if empty && at == end => return self.jump_text(&id, false, true),
            "Tab" if cell => return self.jump_text(&id, shift, true),
            "Tab" => self.move_blocks(if shift { "outdent" } else { "indent" }, ""),
            "Enter" if cmd && b.kind == "todo" => {
                self.checkpoint();
                if let Some(b) = get(&mut self.page.document.blocks, &id) {
                    b.checked = Some(!b.checked.unwrap_or(false));
                    self.finish(&id, at)
                }
            }
            "Enter" if cmd && b.kind == "code" => self.add_block(&id, false),
            "Enter" => self.enter(shift),
            "Delete" | "Backspace" if !self.selected.is_empty() => self.delete_blocks(),
            "Backspace" if empty && at == 0 => self.merge(true),
            "Delete" if empty && at == end => self.merge(false),
            _ => return false,
        }
        true
    }
    fn width(&self, w: i32) {
        style(&self.root, "--list", &format!("{}px", w.clamp(210, 450)))
    }
    pub(super) fn event(&mut self, e: &Event) {
        let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
            return;
        };
        let id = bid(&t);
        let edit = nearest(&t, ".j-text,.j-title");
        match e.type_().as_str() {
            "pointerdown" if t.id() == "j-grip" => {
                self.resize = true;
                let _ =
                    t.set_pointer_capture(e.unchecked_ref::<web_sys::PointerEvent>().pointer_id());
            }
            "pointermove" if self.resize => self.width(
                e.unchecked_ref::<web_sys::PointerEvent>().client_x()
                    - self.root.get_bounding_client_rect().left() as i32,
            ),
            "pointerup" | "pointercancel" => self.resize = false,
            "mousedown" => {
                self.pending_mark = None;
                if nearest(&t, "#j-pop").is_some() {
                    if nearest(&t, "button").is_some() {
                        e.prevent_default()
                    }
                    return;
                }
                if nearest(&t, "[data-act=grip]").is_none() {
                    self.select("", false)
                }
                self.close_menu();
            }
            "mouseup" | "keyup"
                if self.editable()
                    && !self.composing
                    && let Some(el) = nearest(&t, ".j-text")
                    && let Some(c) = selection(&el) =>
            {
                self.caret = c;
                if self.caret.start != self.caret.end {
                    self.toolbar(&el)
                } else if self.palette.mode == "format" {
                    self.close_menu()
                }
            }
            "click" => self.click(&t, e.unchecked_ref::<web_sys::MouseEvent>().shift_key()),
            "keydown" => {
                if self.key(e.unchecked_ref(), &t) {
                    e.prevent_default();
                    e.stop_propagation()
                }
            }
            "compositionstart" if edit.is_some() => self.composing = true,
            "compositionend" => {
                self.composing = false;
                if let Some(el) = edit {
                    self.input(&el, false)
                }
            }
            "beforeinput" if !self.composing && edit.is_some() => {
                let input = e.unchecked_ref::<web_sys::InputEvent>();
                if input.is_composing() {
                    return;
                }
                let typ = input.input_type();
                if let Some(el) = edit
                    && let Some(sel) = selection(&el)
                {
                    self.caret = sel
                }
                if self
                    .pending_mark
                    .as_ref()
                    .is_some_and(|(start, _)| start != &self.caret)
                {
                    self.pending_mark = None
                }
                match typ.as_str() {
                    "insertText"
                        if self.editable()
                            && let Some(text) = input.data()
                            && let Some((_, mark)) = self.pending_mark.clone()
                            && self.typing != id
                            && !id.is_empty() =>
                    {
                        e.prevent_default();
                        self.checkpoint();
                        let start = self.caret.start;
                        let pos = start + units(&text);
                        if let Some(b) = get(&mut self.page.document.blocks, &id) {
                            replace(
                                b,
                                start,
                                start,
                                vec![Span {
                                    text,
                                    ..mark.clone()
                                }],
                            );
                            self.finish(&id, pos);
                            self.typing = id;
                            self.last_edit = js_sys::Date::now();
                            if !mark.marks.is_empty() {
                                self.pending_mark = Some((self.caret.clone(), mark))
                            }
                        }
                    }
                    // End a completed inline mark at its closing delimiter. Chrome
                    // otherwise keeps inserting into the preceding styled span.
                    "insertText"
                        if self.editable()
                            && !id.is_empty()
                            && self.pending_mark.is_none()
                            && self.caret.start == self.caret.end
                            && let Some(text) = input.data()
                            && let Some(b) = get(&mut self.page.document.blocks, &id)
                            && self.caret.start == units(&b.text())
                            && b.content.last().is_some_and(|r| {
                                !r.marks.is_empty()
                                    || r.page_id.is_some()
                                    || r.href.is_some()
                                    || r.highlight.is_some()
                                    || r.color.is_some()
                            }) =>
                    {
                        e.prevent_default();
                        let pos = self.caret.start + units(&text);
                        b.content.push(Span::plain(text));
                        self.finish(&id, pos)
                    }
                    "historyUndo" | "historyRedo" => {
                        e.prevent_default();
                        self.undo(typ == "historyRedo")
                    }
                    "insertParagraph" | "insertLineBreak" if !id.is_empty() => {
                        e.prevent_default();
                        self.enter(typ == "insertLineBreak")
                    }
                    "insertFromDrop" | "insertFromPaste" => e.prevent_default(),
                    _ if typ.starts_with("format") => e.prevent_default(),
                    _ => {}
                }
            }
            "input" if t.id() == "j-search" => {
                self.query = val(&t);
                self.list.clear();
                self.list_ticket += 1;
                let n = self.list_ticket;
                self.later(160, move |s| {
                    if n == s.list_ticket {
                        s.timeline(false)
                    }
                })
            }
            "input" if t.id() == "j-position" => {
                if let Ok(pos) = val(&t).parse() {
                    self.page.document.cover_y = pos;
                    style(
                        &self.el("#j-cover img"),
                        "object-position",
                        &format!("50% {pos}%"),
                    );
                    self.changed()
                }
            }
            "input" if t.id() == "j-filter" => self.filter_menu(&t),
            "input" => {
                if let Some(el) = edit {
                    self.input(&el, true)
                }
            }
            "change" if t.id() == "j-file" => {
                if let Some(f) = t
                    .unchecked_ref::<HtmlInputElement>()
                    .files()
                    .and_then(|l| l.item(0))
                {
                    self.file(f)
                }
            }
            "change" if t.class_list().contains("j-check") && self.editable() => {
                self.checkpoint();
                if let Some(b) = get(&mut self.page.document.blocks, &id) {
                    b.checked = Some(t.unchecked_ref::<HtmlInputElement>().checked());
                    self.finish(&id, 0)
                }
            }
            "paste" if self.editable() && edit.is_some() => {
                if let Some(clip) = e
                    .unchecked_ref::<web_sys::ClipboardEvent>()
                    .clipboard_data()
                {
                    if let Some(file) = clip.files().and_then(|f| f.item(0)) {
                        e.prevent_default();
                        self.file_mode = "image".into();
                        self.file_target = id;
                        self.file(file)
                    } else if !id.is_empty()
                        && let Ok(text) = clip.get_data("text/plain")
                    {
                        e.prevent_default();
                        if let Some(sel) = selection(&t) {
                            self.caret = sel
                        }
                        self.markdown(text, false)
                    }
                }
            }
            "dragstart" if self.editable() => {
                if data(&t, "data-act") == "grip" {
                    self.drag = id.clone();
                    if !self.selected.contains(&id) {
                        self.select(&id, false)
                    }
                    if let Some(d) = e.unchecked_ref::<web_sys::DragEvent>().data_transfer() {
                        let _ = d.set_data("application/x-lumina-block", "move");
                    }
                } else {
                    e.prevent_default()
                }
            }
            "dragover" | "drop" if self.editable() => {
                e.prevent_default();
                let d = e.unchecked_ref::<web_sys::DragEvent>();
                self.drop_clear();
                let Some(dest) = nearest(&t, "[data-block]:has(> .j-rail)") else {
                    if e.type_() == "drop"
                        && let Some(f) = d
                            .data_transfer()
                            .and_then(|d| d.files())
                            .and_then(|fs| fs.item(0))
                    {
                        self.file_target.clear();
                        self.file_mode = "image".into();
                        self.file(f)
                    }
                    return;
                };
                let rect = dest.get_bounding_client_rect();
                let side = if (d.client_y() as f64) < rect.top() + rect.height() / 2. {
                    "before"
                } else {
                    "after"
                };
                if e.type_() == "dragover" {
                    class(&dest, side, true)
                } else if let Some(f) = d
                    .data_transfer()
                    .and_then(|d| d.files())
                    .and_then(|fs| fs.item(0))
                {
                    self.file_target = bid(&dest);
                    self.file_mode = "image".into();
                    self.file(f)
                } else if !self.drag.is_empty() {
                    self.move_blocks(side, &bid(&dest));
                    self.drag.clear()
                }
            }
            "dragend" => {
                self.drop_clear();
                self.drag.clear()
            }
            _ => {}
        }
    }
    fn drop_clear(&self) {
        each(&self.root, ".before,.after", |el| {
            class(&el, "before", false);
            class(&el, "after", false)
        })
    }
}

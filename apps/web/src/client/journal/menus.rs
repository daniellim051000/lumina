use super::*;
const COMMANDS: [(&str, &str); 18] = [
    ("paragraph", "Text"),
    ("h1", "Heading 1"),
    ("h2", "Heading 2"),
    ("h3", "Heading 3"),
    ("todo", "To-do list"),
    ("bullet", "Bulleted list"),
    ("number", "Numbered list"),
    ("toggle", "Toggle list"),
    ("quote", "Quote"),
    ("callout", "Callout"),
    ("code", "Code"),
    ("divider", "Divider"),
    ("image", "Image"),
    ("table", "Table"),
    ("2", "2 columns"),
    ("3", "3 columns"),
    ("4", "4 columns"),
    ("toc", "Table of contents"),
];

fn fuzzy(label: &str, q: &str) -> Option<usize> {
    let s = label.to_lowercase();
    let mut chars = s.chars().enumerate();
    let mut score = 0;
    for c in q.to_lowercase().chars() {
        score += chars.find(|(_, v)| *v == c)?.0
    }
    Some(score)
}
impl Book {
    pub(super) fn close_menu(&mut self) {
        self.menu_ticket += 1;
        self.palette = Default::default();
        let p = self.el("#j-pop");
        clear(&p);
        attr(&p, "hidden", "")
    }
    pub(super) fn pop(&mut self, mode: &str, heading: &str) -> Element {
        self.close_menu();
        self.palette.mode = mode.into();
        let p = self.el("#j-pop");
        let _ = p.remove_attribute("hidden");
        attr(&p, "data-mode", mode);
        if !heading.is_empty() {
            add(&p, "div", "j-caption", heading);
        }
        p
    }
    pub(super) fn place(&self, anchor: &Element) {
        let pop = self.el("#j-pop");
        let rect = if matches!(self.palette.mode.as_str(), "slash" | "link" | "format") {
            window()
                .get_selection()
                .ok()
                .flatten()
                .and_then(|s| s.get_range_at(0).ok())
                .map(|r| r.get_bounding_client_rect())
                .filter(|r| r.height() > 0.)
        } else {
            None
        }
        .unwrap_or_else(|| anchor.get_bounding_client_rect());
        let view = document().document_element().unwrap();
        let w = pop.unchecked_ref::<HtmlElement>().offset_width() as f64;
        let h = pop.unchecked_ref::<HtmlElement>().offset_height() as f64;
        let x = if self.palette.mode == "block" {
            rect.right() + 10.
        } else {
            rect.left()
        }
        .min(view.client_width() as f64 - w - 10.)
        .max(10.);
        let y = if self.palette.mode == "format" && rect.top() > h + 10.
            || rect.bottom() + h + 10. > view.client_height() as f64
        {
            rect.top() - h - 6.
        } else {
            rect.bottom() + 6.
        };
        style(&pop, "left", &format!("{x}px"));
        style(&pop, "top", &format!("{}px", y.max(8.)));
    }
    pub(super) fn toolbar(&mut self, el: &Element) {
        let p = self.pop("format", "");
        for (act, v, label) in [
            ("bold", "B", "Bold"),
            ("italic", "I", "Italic"),
            ("underline", "U", "Underline"),
            ("strike", "S", "Strikethrough"),
            ("code", "‹›", "Inline code"),
            ("href", "↗", "Link"),
            ("colors", "A", "Text and highlight colors"),
            ("plain", "Tx", "Clear formatting"),
        ] {
            tool(&p, act, v, label);
        }
        self.place(el)
    }
    pub(super) fn colors(&mut self, anchor: &Element, callout: bool) {
        let p = self.pop(
            "colors",
            if callout {
                "Callout color"
            } else {
                "Text color"
            },
        );
        for mode in if callout {
            vec!["tint"]
        } else {
            vec!["color", "highlight"]
        } {
            if mode == "highlight" {
                add(&p, "div", "j-caption", "Highlight");
            }
            let row = add(&p, "div", "j-row", "");
            for key in COLORS {
                let el = tool(&row, mode, "A", &format!("{mode} {key}"));
                attr(&el, "data-id", key);
                if mode == "highlight" {
                    class(&el, "highlight", true);
                    tint(&el, "--highlight", key)
                } else {
                    tint(&el, "color", key)
                }
            }
            if !callout {
                tool(&row, mode, "×", &format!("Clear {mode}"));
            }
        }
        if callout {
            button(&p, "callout-emoji", "Change symbol");
        }
        self.place(anchor)
    }
    pub(super) fn prompt(&mut self, mode: &str, label: &str, value: &str, anchor: &Element) {
        let p = self.pop(mode, label);
        let el = field(&p, "j-value", label, value);
        attr(&el, "autocomplete", "off");
        if mode == "icon" || mode == "callout-emoji" {
            let row = add(&p, "div", "j-row", "");
            for symbol in ["🌿", "🌙", "🌊", "☀️", "🪶", "💡"] {
                button(&row, "emoji", symbol);
            }
        }
        button(&p, "apply", "Apply");
        self.place(anchor);
        focus(&el);
        el.unchecked_ref::<HtmlInputElement>().select()
    }
    pub(super) fn options(&mut self, anchor: &Element) {
        let p = self.pop("options", "Page style");
        if self.editable() {
            let doc = &self.page.document;
            for (mode, current, opts) in [
                ("font", &doc.font, ["serif", "sans", "mono"]),
                ("size", &doc.text_size, ["small", "normal", "large"]),
            ] {
                let row = add(&p, "div", "j-row", "");
                for v in opts {
                    let el = button(&row, mode, v);
                    attr(&el, "data-id", v);
                    class(&el, "active", v == current)
                }
            }
            button(
                &p,
                "wide",
                if doc.wide {
                    "Standard width"
                } else {
                    "Full width"
                },
            );
            button(&p, "lock", "Lock page");
            button(&p, "templates", "Templates");
            button(&p, "import", "Import Markdown");
            if !self.undo.is_empty() {
                button(&p, "undo", "Undo");
            }
            if !self.redo.is_empty() {
                button(&p, "redo", "Redo");
            }
        }
        if self.page.deleted_at.is_none() && self.preview.is_none() {
            if self.page.locked && self.preview.is_none() {
                button(&p, "unlock", "Unlock page");
            }
            button(&p, "duplicate-page", "Duplicate page");
            if self.page.version > 0 {
                add(&p, "div", "j-caption", "Page history & export");
                button(&p, "history", "Version history");
                button(&p, "md", "Download Markdown");
                button(&p, "zip", "Download ZIP");
                if self.editable() {
                    button(&p, "remove", "Move to Trash");
                }
            }
        }
        button(&p, "mood", "Daily mood check-in");
        self.place(anchor)
    }
    pub(super) fn block_menu(&mut self, anchor: &Element) {
        let p = self.pop("block", &format!("{} selected", self.selected.len()));
        if let Some(b) = all(&self.page.document.blocks)
            .iter()
            .find(|b| b.id == self.caret.id)
        {
            match b.kind.as_str() {
                "image" => {
                    button(&p, "alt", "Alternative text");
                    button(&p, "width", "Image width (%)");
                    let row = add(&p, "div", "j-row", "");
                    for a in ["left", "center", "right"] {
                        button(&row, "align", a);
                    }
                }
                "columns" | "table" => {}
                _ => {
                    button(&p, "turn", "Turn into…");
                    if b.kind == "todo" && !b.text().trim().is_empty() && self.selected.len() == 1 {
                        button(&p, "inbox", "Create task in Inbox");
                    }
                }
            }
        }
        for (a, l) in [
            ("duplicate", "Duplicate"),
            ("move", "Move to page…"),
            ("copy", "Copy to page…"),
            ("up", "Move up"),
            ("down", "Move down"),
            ("indent", "Indent"),
            ("outdent", "Outdent"),
            ("delete", "Delete block"),
        ] {
            if matches!(a, "up" | "down" | "indent" | "outdent") {
                let ids = self.ids();
                if !reposition(&mut self.page.document.blocks.clone(), &ids, a, "") {
                    continue;
                }
            }
            button(&p, a, l);
        }
        self.place(anchor)
    }
    fn commands(&self, q: &str) -> Vec<(String, String)> {
        let mut results = COMMANDS
            .iter()
            .filter_map(|(id, name)| {
                let score = fuzzy(name, q).or_else(|| fuzzy(id, q))?;
                let recent = self.recent.iter().position(|r| r == id).unwrap_or(4);
                Some((score, recent, id, name))
            })
            .collect::<Vec<_>>();
        results.sort_by_key(|v| (v.0, v.1));
        results
            .into_iter()
            .map(|(_, _, id, name)| (id.to_string(), name.to_string()))
            .collect()
    }
    fn choices(&mut self, choices: Vec<(String, String)>) {
        self.palette.choices = choices;
        self.palette.at = 0;
        let list = self.el("#j-choices");
        clear(&list);
        if self.palette.choices.is_empty() {
            add(&list, "small", "", "No matches");
        }
        for (i, (id, label)) in self.palette.choices.iter().enumerate() {
            let el = button(&list, "choice", "");
            attr(&el, "data-id", id);
            class(&el, "active", i == 0);
            if matches!(self.palette.mode.as_str(), "slash" | "turn" | "insert") {
                let glyph = match id.as_str() {
                    "h1" => "H₁",
                    "h2" => "H₂",
                    "h3" => "H₃",
                    "todo" => "☑",
                    "bullet" => "•",
                    "number" => "1.",
                    "quote" => "❞",
                    "divider" => "―",
                    "code" => "‹›",
                    "toggle" => "▸",
                    "callout" => "!",
                    "image" => "▧",
                    "table" => "▦",
                    "toc" => "☷",
                    "paragraph" => "T",
                    _ => "▥",
                };
                add(&el, "span", "j-glyph", glyph);
            }
            add(&el, "span", "", label);
            if self.recent.contains(id) {
                add(&el, "small", "", "Recent");
            }
        }
    }
    pub(super) fn slash(&mut self, q: &str, n: usize, anchor: &Element) {
        let p = self.pop("slash", "Insert block");
        self.palette.remove = n;
        add(&p, "div", "", "").set_id("j-choices");
        self.choices(self.commands(q));
        self.place(anchor)
    }
    pub(super) fn picker(&mut self, mode: &str, q: &str, n: usize, anchor: &Element) {
        let p = self.pop(
            mode,
            match mode {
                "link" => "Link to page",
                "copy" => "Copy to page",
                "move" => "Move to page",
                "turn" => "Turn into",
                _ => "Insert block",
            },
        );
        self.palette.remove = n;
        if mode != "link" {
            let input = field(&p, "j-filter", "Search…", "");
            focus(&input)
        }
        add(&p, "div", "", "").set_id("j-choices");
        self.filter(q);
        self.place(anchor)
    }
    pub(super) fn filter_menu(&mut self, t: &Element) {
        self.filter(&val(t))
    }
    fn filter(&mut self, q: &str) {
        self.palette.query = q.into();
        if matches!(self.palette.mode.as_str(), "turn" | "insert") {
            self.choices(self.commands(q));
            return;
        }
        self.menu_ticket += 1;
        let ticket = self.menu_ticket;
        let url = format!("/journal/pages?view=all&q={}", sync::encode(q));
        self.choices(vec![]);
        self.run(
            async move { api::get::<JournalSummaries>(&url).await },
            move |s, items| {
                if ticket != s.menu_ticket {
                    return;
                }
                s.choices(
                    items
                        .items
                        .into_iter()
                        .filter(|v| v.id != s.page.id && (!v.locked || s.palette.mode == "link"))
                        .map(|v| (v.id, title(&v.title).to_owned()))
                        .collect(),
                );
                let anchor = s.canvas(&s.caret.id).unwrap_or_else(|| s.el("#j-paper"));
                s.place(&anchor)
            },
        )
    }
    pub(super) fn menu_key(&mut self, k: &str) -> bool {
        let n = self.palette.choices.len();
        match k {
            "Escape" if !self.palette.mode.is_empty() => {
                self.close_menu();
                self.restore_caret()
            }
            "Enter" if self.root.query_selector("#j-value").unwrap().is_some() => self.apply(),
            "ArrowDown" | "ArrowUp" if n > 0 => {
                self.palette.at = (self.palette.at + if k == "ArrowDown" { 1 } else { n - 1 }) % n;
                let mut i = 0;
                each(&self.root, "#j-choices button", |el| {
                    class(&el, "active", i == self.palette.at);
                    if i == self.palette.at {
                        reveal(&el)
                    }
                    i += 1
                });
            }
            "Enter" if n > 0 => self.choose(self.palette.choices[self.palette.at].0.clone()),
            _ => return false,
        }
        true
    }
    pub(super) fn choose(&mut self, id: String) {
        if !self.editable() {
            return;
        }
        let c = self.caret.clone();
        let n = self.palette.remove;
        let Some((_, label)) = self.palette.choices.iter().find(|v| v.0 == id).cloned() else {
            return;
        };
        match self.palette.mode.as_str() {
            "link" => {
                self.checkpoint();
                if let Some(b) = get(&mut self.page.document.blocks, &c.id) {
                    let start = c.start.saturating_sub(n);
                    replace(
                        b,
                        start,
                        c.start,
                        vec![Span {
                            page_id: Some(id.clone()),
                            ..Span::plain(&label)
                        }],
                    );
                    self.page.links.push(JournalReference {
                        id,
                        title: label.clone(),
                        icon: None,
                    });
                    self.finish(&c.id, start + units(&label));
                }
            }
            "move" | "copy" => self.transfer(id, self.palette.mode == "move"),
            _ => {
                self.recent.retain(|v| *v != id);
                self.recent.insert(0, id.clone());
                self.recent.truncate(4);
                if self.palette.mode == "insert" {
                    self.add_block(&c.id, false)
                }
                if id == "image" {
                    if n > 0
                        && let Some(b) = get(&mut self.page.document.blocks, &c.id)
                    {
                        replace(b, c.start.saturating_sub(n), c.start, vec![]);
                        self.finish(&c.id, c.start.saturating_sub(n))
                    }
                    self.pick("image")
                } else {
                    self.transform(&id, n)
                }
            }
        }
    }
}

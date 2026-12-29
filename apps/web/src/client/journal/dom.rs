use super::*;
use web_sys::Node;

pub(super) fn attr(el: &Element, k: &str, v: &str) {
    let _ = el.set_attribute(k, v);
}
pub(super) fn data(el: &Element, k: &str) -> String {
    el.get_attribute(k).unwrap_or_default()
}
pub(super) fn class(el: &Element, name: &str, on: bool) {
    let _ = el.class_list().toggle_with_force(name, on);
}
pub(super) fn style(el: &Element, k: &str, v: &str) {
    let _ = el.unchecked_ref::<HtmlElement>().style().set_property(k, v);
}
pub(super) fn focus(el: &Element) {
    let _ = el.unchecked_ref::<HtmlElement>().focus();
}
pub(super) fn clear(el: &Element) {
    el.set_text_content(None)
}
pub(super) fn add(parent: &Element, tag: &str, cls: &str, text: &str) -> Element {
    let el = document().create_element(tag).unwrap();
    el.set_class_name(cls);
    el.set_text_content(Some(text));
    let _ = parent.append_child(&el);
    el
}
pub(super) fn button(parent: &Element, act: &str, label: &str) -> Element {
    let el = add(parent, "button", "", label);
    attr(&el, "data-act", act);
    el
}
pub(super) fn tool(p: &Element, act: &str, label: &str, hint: &str) -> Element {
    let el = button(p, act, label);
    attr(&el, "title", hint);
    attr(&el, "aria-label", hint);
    el
}
pub(super) fn field(p: &Element, id: &str, label: &str, value: &str) -> Element {
    let el = add(p, "input", "", "");
    el.set_id(id);
    attr(&el, "aria-label", label);
    attr(&el, "placeholder", label);
    attr(&el, "value", value);
    el
}
pub(super) fn val(el: &Element) -> String {
    el.dyn_ref::<HtmlInputElement>()
        .map(|i| i.value())
        .unwrap_or_default()
}
pub(super) fn nearest(el: &Element, q: &str) -> Option<Element> {
    el.closest(q).ok().flatten()
}
pub(super) fn bid(el: &Element) -> String {
    nearest(el, "[data-block]")
        .map(|b| data(&b, "data-block"))
        .unwrap_or_default()
}
pub(super) fn reveal(el: &Element) {
    let opts = web_sys::ScrollIntoViewOptions::new();
    opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
    el.scroll_into_view_with_scroll_into_view_options(&opts)
}
fn endpoint(el: &Element, offset: usize) -> (Node, u32) {
    let mut left = offset;
    let mut node = el.first_child();
    let mut index = 0;
    while let Some(n) = node {
        let len = units(&n.text_content().unwrap_or_default());
        if left <= len {
            if n.node_type() == Node::TEXT_NODE {
                return (n, left as u32);
            }
            // A page mention is atomic. Never put the caret inside its
            // noneditable label when continuing to type after a link.
            if n.dyn_ref::<Element>()
                .is_some_and(|e| e.has_attribute("data-ref"))
            {
                return (el.clone().into(), index + u32::from(left > 0));
            }
            return endpoint(n.unchecked_ref(), left);
        }
        left -= len;
        index += 1;
        node = n.next_sibling()
    }
    (el.clone().into(), el.child_nodes().length())
}
pub(super) fn selection(el: &Element) -> Option<Caret> {
    let range = window().get_selection().ok()??.get_range_at(0).ok()?;
    let offset = |n: Node, i: u32| {
        if !el.contains(Some(&n)) {
            return None;
        }
        let r = document().create_range().ok()?;
        r.select_node_contents(el).ok()?;
        r.set_end(&n, i).ok()?;
        Some(units(
            &r.clone_contents().ok()?.text_content().unwrap_or_default(),
        ))
    };
    Some(Caret {
        id: bid(el),
        start: offset(range.start_container().ok()?, range.start_offset().ok()?)?,
        end: offset(range.end_container().ok()?, range.end_offset().ok()?)?,
    })
}
impl Book {
    pub(super) fn date(&self, ts: &str, fmt: &str) -> String {
        DateTime::parse_from_rfc3339(ts)
            .map(|v| v.with_timezone(&self.zone).format(fmt).to_string())
            .unwrap_or_default()
    }
    pub(super) fn items(&self) {
        let items = self.el("#j-items");
        let scroll = items.scroll_top();
        clear(&items);
        for view in ["all", "favorites", "trash"] {
            class(
                &self.el(&format!("[data-act={view}]")),
                "active",
                self.view == view,
            )
        }
        for (id, q) in &self.queue {
            if let Some(d) = &q.draft
                && !self.list.iter().any(|v| v.id == *id)
            {
                let el = button(
                    &items,
                    "open",
                    &format!("Draft · {}", title(&d.page.document.title)),
                );
                attr(&el, "data-id", id);
                class(&el, "j-item", true)
            }
        }
        let mut last = String::new();
        for item in &self.list {
            let date = self.date(&item.created_at, "%a, %b %-d, %Y");
            if date != last {
                add(&items, "div", "j-day", &date);
                last = date;
            }
            let el = button(&items, "open", "");
            el.set_class_name("j-item");
            attr(&el, "data-id", &item.id);
            class(&el, "active", item.id == self.page.id);
            let line = add(&el, "div", "j-name", "");
            if let Some(icon) = &item.icon {
                add(&line, "span", "", icon);
            }
            add(&line, "strong", "", title(&item.title));
            if item.favorite {
                add(&line, "span", "j-star", "★");
            }
            if item.locked {
                add(&line, "small", "", "Locked");
            }
            add(&el, "div", "j-excerpt", &item.excerpt);
            let info = add(&el, "div", "j-info", "");
            add(&info, "span", "", &self.date(&item.created_at, "%-I:%M %p"));
            for tag in item.tags.iter().take(2) {
                add(&info, "span", "j-tag", tag);
            }
        }
        if self.cursor.is_some() {
            button(&items, "more", "Load older pages");
        } else if items.child_nodes().length() == 0 {
            add(
                &items,
                "p",
                "j-empty",
                match self.view.as_str() {
                    "trash" => "Trash is empty",
                    "favorites" => "Star a page to see it here.",
                    _ if self.query.is_empty() => "Start your first page.",
                    _ => "No pages found.",
                },
            );
        }
        items.set_scroll_top(scroll);
    }
    pub(super) fn restore_caret(&self) {
        if let Some(el) = self.canvas(&self.caret.id) {
            focus(&el);
            let (a, i) = endpoint(&el, self.caret.start);
            let (z, j) = endpoint(&el, self.caret.end);
            if let Ok(Some(sel)) = window().get_selection() {
                let _ = sel.set_base_and_extent(&a, i, &z, j);
            }
            reveal(&el)
        }
    }
    pub(super) fn canvas(&self, id: &str) -> Option<Element> {
        self.root
            .query_selector(&format!("[data-block='{id}'] > .j-line > .j-text"))
            .ok()
            .flatten()
    }
    pub(super) fn render(&mut self) {
        let doc = &self.page.document;
        let paper = self.el("#j-paper");
        class(&paper, "wide", doc.wide);
        attr(&paper, "data-font", &doc.font);
        attr(&paper, "data-size", &doc.text_size);
        let cover = self.el("#j-cover");
        clear(&cover);
        if let Some(id) = &doc.cover_id {
            let img = add(&cover, "img", "", "");
            attr(&img, "data-asset", id);
            attr(&img, "alt", "");
            style(&img, "object-position", &format!("50% {}%", doc.cover_y));
            if self.editable() {
                let opts = add(&cover, "div", "j-cover-tools", "");
                button(&opts, "cover", "Change cover");
                button(&opts, "reposition", "Reposition");
                button(&opts, "uncover", "Remove");
            }
        }
        let meta = self.el("#j-meta");
        clear(&meta);
        let opts = add(&meta, "div", "j-extras", "");
        if self.editable() {
            if doc.icon.is_none() {
                button(&opts, "icon", "＋ Icon");
            }
            if doc.cover_id.is_none() {
                button(&opts, "cover", "＋ Cover");
            }
            button(&opts, "templates", "Templates");
        }
        if let Some(icon) = &doc.icon {
            let emoji = tool(&meta, "icon", icon, "Page icon");
            emoji.set_class_name("j-emoji");
        }
        let heading = add(&meta, "div", "j-title", &doc.title);
        attr(&heading, "role", "textbox");
        attr(&heading, "aria-label", "Page title");
        attr(&heading, "data-placeholder", "Untitled");
        attr(
            &heading,
            "contenteditable",
            if self.editable() {
                "plaintext-only"
            } else {
                "false"
            },
        );
        let byline = add(&meta, "div", "j-byline", "");
        add(
            &byline,
            "time",
            "",
            &self.date(&self.page.created_at, "%B %-d, %Y  ·  %-I:%M %p"),
        );
        let tags = if self.editable() {
            button(&byline, "tags", "")
        } else {
            add(&byline, "div", "", "")
        };
        tags.set_class_name("j-tags");
        for tag in &self.page.tags {
            add(&tags, "span", "j-tag", tag);
        }
        if self.page.tags.is_empty() && self.editable() {
            tags.set_text_content(Some("＋ Add tags"))
        }
        self.blocks();
        self.status();
        if !self.editable() {
            each(
                &paper,
                "[data-act=icon],[data-act=language],[data-act=callout-icon]",
                |el| attr(&el, "disabled", ""),
            );
        }
    }
    pub(super) fn blocks(&mut self) {
        let root = self.el("#j-blocks");
        clear(&root);
        self.draw(&root, &self.page.document.blocks);
        self.links();
        self.counts();
        self.images();
    }
    pub(super) fn counts(&self) {
        let foot = self.el("#j-foot");
        let mut words = self.page.document.title.split_whitespace().count();
        let mut chars = self.page.document.title.chars().count();
        for b in all(&self.page.document.blocks) {
            let text = b.text();
            words += text.split_whitespace().count();
            chars += text.chars().count();
        }
        clear(&foot);
        if self.editable() {
            button(&foot, "append", "＋ Add block");
        }
        add(
            &foot,
            "small",
            "",
            &format!(
                "{words} {}  ·  {chars} {}  ·  {} min read",
                if words == 1 { "word" } else { "words" },
                if chars == 1 {
                    "character"
                } else {
                    "characters"
                },
                words.div_ceil(220).max(1)
            ),
        );
        if !self.page.backlinks.is_empty() {
            let links = add(&foot, "div", "j-backlinks", "Linked from");
            for p in &self.page.backlinks {
                let el = button(&links, "open", title(&p.title));
                attr(&el, "data-id", &p.id);
            }
        }
    }
    fn draw(&self, p: &Element, blocks: &[Block]) {
        let mut num = 0;
        for b in blocks {
            let k = b.kind.as_str();
            if k == "number" {
                num += 1
            } else {
                num = 0
            }
            let node = add(p, "div", "j-block", "");
            attr(&node, "data-block", &b.id);
            attr(&node, "data-kind", k);
            if k == "table"
                && let Some(row) = b.children.first()
            {
                style(
                    &node,
                    "--table-min",
                    &format!("{}px", 112 * row.children.len()),
                );
            }
            node.set_id(&format!("block-{}", b.id));
            class(&node, "picked", self.selected.contains(&b.id));
            if self.editable() && !matches!(k, "row" | "cell" | "column") {
                let rail = add(&node, "div", "j-rail", "");
                tool(&rail, "plus", "+", "Insert below");
                let grip = tool(
                    &rail,
                    "grip",
                    "⠿",
                    "Block actions · Shift-click to select more",
                );
                attr(&grip, "draggable", "true");
            }
            let line = add(&node, "div", "j-line", "");
            match k {
                "number" => {
                    add(&line, "span", "j-marker", &format!("{num}."));
                }
                "bullet" => {
                    add(&line, "span", "j-marker", "•");
                }
                "todo" => {
                    let check = add(&line, "input", "j-check", "");
                    attr(&check, "type", "checkbox");
                    attr(&check, "aria-label", "Complete checkbox");
                    if b.checked == Some(true) {
                        attr(&check, "checked", "");
                        class(&node, "checked", true)
                    }
                    if !self.editable() {
                        attr(&check, "disabled", "");
                    }
                }
                "toggle" => {
                    let open = b.collapsed != Some(true);
                    let t = tool(
                        &line,
                        "toggle",
                        if open { "▾" } else { "▸" },
                        "Toggle contents",
                    );
                    attr(&t, "aria-expanded", &open.to_string());
                }
                "quote" => {}
                "code" => {
                    let lang = button(&node, "language", b.language.as_deref().unwrap_or("Code"));
                    lang.set_class_name("j-language");
                }
                "callout" => {
                    tool(
                        &line,
                        "callout-icon",
                        b.icon.as_deref().unwrap_or("💡"),
                        "Callout style",
                    );
                    tint(&node, "--tint", b.color.as_deref().unwrap_or("accent"));
                }
                "image" => {
                    let img = add(&node, "img", "j-image", "");
                    attr(
                        &img,
                        "data-asset",
                        b.asset_id.as_deref().unwrap_or_default(),
                    );
                    attr(&img, "alt", b.alt.as_deref().unwrap_or_default());
                    style(&img, "width", &format!("{}%", b.width.unwrap_or(100)));
                    attr(&img, "data-align", b.align.as_deref().unwrap_or("center"));
                    let _ = node.insert_before(&img, Some(&line));
                }
                "divider" => {
                    add(&line, "hr", "", "");
                }
                "toc" => {
                    for h in all(&self.page.document.blocks)
                        .into_iter()
                        .filter(|v| matches!(v.kind.as_str(), "h1" | "h2" | "h3"))
                    {
                        let jump = button(&line, "jump", title(&h.text()));
                        attr(&jump, "data-id", &h.id);
                        attr(&jump, "data-level", &h.kind);
                    }
                    if !line.has_child_nodes() {
                        add(&line, "small", "", "Headings will appear here");
                    }
                }
                _ => {}
            }
            if !container(k) {
                let text = add(&line, "div", "j-text", "");
                attr(&text, "role", "textbox");
                attr(&text, "aria-label", k);
                attr(
                    &text,
                    "contenteditable",
                    if self.editable() { "true" } else { "false" },
                );
                attr(
                    &text,
                    "data-placeholder",
                    match k {
                        "image" => "Add a caption",
                        "cell" => "",
                        "h1" | "h2" | "h3" => "Heading",
                        "code" => "Write code…",
                        "todo" => "To-do",
                        _ => "Type / for commands",
                    },
                );
                for run in &b.content {
                    let span = add(&text, "span", "", &run.text);
                    for mark in &run.marks {
                        class(&span, mark, true)
                    }
                    if let Some(color) = &run.color {
                        tint(&span, "color", color)
                    }
                    if let Some(color) = &run.highlight {
                        tint(&span, "--highlight", color);
                        class(&span, "highlight", true)
                    }
                    if let Some(id) = &run.page_id {
                        attr(&span, "data-ref", id);
                        attr(&span, "contenteditable", "false");
                    } else if let Some(url) = &run.href
                        && safe(url)
                    {
                        attr(&span, "data-url", url);
                        attr(&span, "title", url);
                    }
                }
            }
            if k == "toggle" && b.collapsed == Some(true) {
                continue;
            }
            if !b.children.is_empty() || matches!(k, "column" | "toggle") {
                let kids = add(&node, "div", "j-kids", "");
                self.draw(&kids, &b.children);
                if b.children.is_empty() && self.editable() {
                    button(&kids, "child", "＋ Add block");
                }
            }
            if k == "table" && self.editable() {
                let tools = add(&node, "div", "j-table-tools", "");
                for (a, t) in [
                    ("row+", "＋ Row"),
                    ("col+", "＋ Column"),
                    ("row-", "− Row"),
                    ("col-", "− Column"),
                ] {
                    let cols = b
                        .children
                        .first()
                        .map(|r| r.children.len())
                        .unwrap_or_default();
                    if !matches!((a, cols), ("col-", 1) | ("col+", 32))
                        && (a != "row-" || b.children.len() > 1)
                    {
                        button(&tools, a, t);
                    }
                }
            }
        }
    }
    pub(super) fn links(&mut self) {
        // Keep UTF-16 positions in the visible text and its editable runs in
        // agreement when a referenced page was renamed independently.
        fn labels(blocks: &mut [Block], refs: &[JournalReference]) {
            for b in blocks {
                for span in &mut b.content {
                    if let Some(id) = &span.page_id {
                        let label = refs
                            .iter()
                            .find(|p| p.id == *id)
                            .map(|p| title(&p.title))
                            .unwrap_or("Unavailable");
                        if span.text != label {
                            span.text = label.into()
                        }
                    }
                }
                labels(&mut b.children, refs);
            }
        }
        if self.editable() {
            labels(&mut self.page.document.blocks, &self.page.links);
        }

        each(&self.root, "[data-ref]", |el| {
            let id = data(&el, "data-ref");
            let target = self.page.links.iter().find(|r| r.id == id);
            let label = target.map(|p| title(&p.title)).unwrap_or("Unavailable");
            if el.text_content().as_deref() != Some(label) {
                el.set_text_content(Some(label))
            }
            class(&el, "missing", target.is_none());
        })
    }
    fn images(&mut self) {
        let root = self.root.clone();
        each(&root, "[data-asset]", |img| {
            let id = data(&img, "data-asset");
            if let Some(url) = self.media.get(&id) {
                attr(&img, "src", url)
            } else if self.loading.insert(id.clone()) {
                let c = self.c;
                let g = self.generation;
                spawn_local(async move {
                    if c.generation.get_value() != g {
                        return;
                    }
                    let res =
                        api::object_url(&format!("/journal/assets/{}", sync::encode(&id))).await;
                    if c.generation.get_value() != g {
                        if let Ok(url) = res {
                            let _ = web_sys::Url::revoke_object_url(&url);
                        }
                        return;
                    }
                    with(c, |s| {
                        s.loading.remove(&id);
                        if let Ok(url) = &res {
                            s.media.insert(id.clone(), url.clone());
                            each(&s.root, "[data-asset]", |el| {
                                if data(&el, "data-asset") == id {
                                    attr(&el, "src", url)
                                }
                            })
                        }
                    });
                    if let Err(e) = res {
                        c.fail(e)
                    }
                })
            }
        })
    }
}
pub(super) fn each(root: &Element, q: &str, mut f: impl FnMut(Element)) {
    let nodes = root.query_selector_all(q).unwrap();
    for i in 0..nodes.length() {
        if let Some(el) = nodes.item(i) {
            f(el.unchecked_into())
        }
    }
}
pub(super) const COLORS: [&str; 6] = ["accent", "muted", "coral", "amber", "iris", "sky"];
pub(super) fn tint(el: &Element, k: &str, color: &str) {
    if COLORS.contains(&color) {
        style(el, k, &format!("var(--{color})"))
    }
}
pub(super) fn safe(url: &str) -> bool {
    web_sys::Url::new(url).is_ok_and(|u| {
        matches!(u.protocol().as_str(), "https:" | "http:" | "mailto:")
            && u.username().is_empty()
            && u.password().is_empty()
    })
}

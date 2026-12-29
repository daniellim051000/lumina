use super::{JournalBlock as Block, JournalDocument, JournalSpan as Span, safe_href, validate};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag};
use uuid::Uuid;

fn block(kind: &str) -> Block {
    Block {
        id: Uuid::now_v7().to_string(),
        kind: kind.into(),
        ..Default::default()
    }
}

fn literal(source: &str) -> JournalDocument {
    let mut p = block("paragraph");
    p.content.push(Span::plain(source));
    JournalDocument {
        blocks: vec![p],
        ..Default::default()
    }
}

// Fallback for older clients and Markdown pasted into a document. The parser
// never contacts external media hosts or creates asset IDs from untrusted text.
pub fn from_markdown(source: &str) -> JournalDocument {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut parents = vec![block("page")];
    let mut stack = Vec::new();
    let mut lists = Vec::new();
    let mut style = Span::default();
    let mut count = 0;
    for event in Parser::new_ext(source, options) {
        let current = parents.last_mut().unwrap();
        match event {
            Event::Start(tag) => {
                if stack.len() >= 64 {
                    return literal(source);
                }
                let old = style.clone();
                let list = matches!(tag, Tag::List(_));
                let mut open = None;
                match tag {
                    Tag::Heading { level, .. } => {
                        open = Some(block(match level {
                            HeadingLevel::H1 => "h1",
                            HeadingLevel::H2 => "h2",
                            _ => "h3",
                        }))
                    }
                    Tag::List(first) => lists.push(first.is_some()),
                    Tag::Item => {
                        open = Some(block(if lists.last() == Some(&true) {
                            "number"
                        } else {
                            "bullet"
                        }))
                    }
                    Tag::BlockQuote(_) => open = Some(block("quote")),
                    Tag::CodeBlock(format) => {
                        let mut code = block("code");
                        if let CodeBlockKind::Fenced(info) = format {
                            code.language = info.split_whitespace().next().map(String::from);
                        }
                        open = Some(code);
                    }
                    Tag::Table(_) => open = Some(block("table")),
                    Tag::TableHead | Tag::TableRow => open = Some(block("row")),
                    Tag::TableCell => open = Some(block("cell")),
                    Tag::Paragraph | Tag::HtmlBlock => {
                        if !matches!(
                            current.kind.as_str(),
                            "bullet" | "number" | "todo" | "quote"
                        ) || !current.content.is_empty()
                            || !current.children.is_empty()
                        {
                            open = Some(block("paragraph"));
                        }
                    }
                    Tag::Strong => style.marks.push("bold".into()),
                    Tag::Emphasis => style.marks.push("italic".into()),
                    Tag::Strikethrough => style.marks.push("strike".into()),
                    Tag::Link { dest_url, .. } if safe_href(&dest_url) => {
                        style.href = Some(dest_url.into_string())
                    }
                    // Keep alt text. Images require a separate owner-authorized upload.
                    _ => {}
                }
                stack.push((old, open.is_some(), list));
                if let Some(b) = open {
                    if parents.len() >= 13 || count >= 4096 {
                        return literal(source);
                    }
                    count += 1;
                    parents.push(b);
                }
            }
            Event::End(_) => {
                let (old, opened, list) = stack.pop().expect("balanced CommonMark tokens");
                style = old;
                if list {
                    lists.pop();
                }
                if opened {
                    let mut b = parents.pop().unwrap();
                    if b.kind == "code"
                        && let Some(last) = b.content.last_mut()
                        && last.text.ends_with('\n')
                    {
                        last.text.pop();
                    }
                    parents.last_mut().unwrap().children.push(b);
                }
            }
            Event::TaskListMarker(done) => {
                current.kind = "todo".into();
                current.checked = Some(done);
            }
            Event::Rule => current.children.push(block("divider")),
            e => {
                let mut run = style.clone();
                run.text = match e {
                    Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => s.into_string(),
                    Event::SoftBreak | Event::HardBreak => "\n".to_owned(),
                    Event::Code(s) => {
                        run.marks.push("code".into());
                        s.into_string()
                    }
                    _ => continue,
                };
                if let Some(last) = current.content.last_mut()
                    && last.marks == run.marks
                    && last.href == run.href
                {
                    last.text.push_str(&run.text);
                } else {
                    current.content.push(run);
                }
            }
        }
    }
    let doc = JournalDocument {
        blocks: parents.pop().unwrap().children,
        ..Default::default()
    };
    if doc.blocks.is_empty() || validate(&doc).is_err() {
        literal(source)
    } else {
        doc
    }
}

fn escaped(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(
            ch,
            '\\' | '*' | '_' | '[' | ']' | '~' | '`' | '<' | '>' | '|' | '#' | '!'
        ) {
            s.push('\\');
        }
        s.push(ch);
    }
    s
}

fn fence(text: &str, min: usize) -> String {
    let ticks = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default()
        + 1;
    "`".repeat(min.max(ticks))
}

fn inline(block: &Block) -> String {
    let mut out = String::new();
    for run in &block.content {
        let marked = |mark: &str| run.marks.iter().any(|s| s == mark);
        let mut s = if marked("code") {
            let ticks = fence(&run.text, 1);
            format!("{ticks} {} {ticks}", run.text)
        } else {
            escaped(&run.text)
        };
        for (mark, symbol) in [("bold", "**"), ("italic", "*"), ("strike", "~~")] {
            if marked(mark) {
                s = format!("{symbol}{s}{symbol}");
            }
        }
        if let Some(id) = &run.page_id {
            s = format!("[{s}](lumina://journal/{id})");
        } else if let Some(href) = &run.href
            && safe_href(href)
        {
            let href = href
                .replace('(', "%28")
                .replace(')', "%29")
                .replace(' ', "%20");
            s = format!("[{s}]({href})");
        }
        out.push_str(&s);
    }
    out
}

fn render(b: &Block) -> String {
    let s = inline(b);
    let kind = b.kind.as_str();
    let mut body = match kind {
        "h1" => format!("# {s}"),
        "h2" => format!("## {s}"),
        "h3" => format!("### {s}"),
        "bullet" => format!("- {s}"),
        "number" => format!("1. {s}"),
        "todo" => format!(
            "- [{}] {s}",
            if b.checked.unwrap_or(false) { "x" } else { " " }
        ),
        "toggle" => format!("**{s}**"),
        "quote" | "callout" => format!("> {}", s.replace('\n', "\n> ")),
        "divider" => "---".to_owned(),
        "toc" => return String::new(),
        "image" => {
            let label = escaped(b.alt.as_deref().unwrap_or_default());
            let key = b.asset_id.as_deref().unwrap_or_default();
            format!("![{label}](assets/{key}.png)\n{s}")
        }
        "code" => {
            let code = b.text();
            let ticks = fence(&code, 3);
            let language = b.language.as_deref().unwrap_or_default();
            format!("{ticks}{language}\n{code}\n{ticks}")
        }
        "table" => {
            let mut rows = vec![];
            for (i, row) in b.children.iter().enumerate() {
                let cells: Vec<_> = row
                    .children
                    .iter()
                    .map(|c| inline(c).replace('\n', " "))
                    .collect();
                rows.push(format!("| {} |", cells.join(" | ")));
                if i == 0 {
                    rows.push(format!("|{}", " --- |".repeat(cells.len())));
                }
            }
            return rows.join("\n");
        }
        _ => s,
    };
    let nested = matches!(kind, "bullet" | "number" | "todo");
    for child in &b.children {
        let value = render(child);
        if nested {
            body.push_str("\n    ");
            body.push_str(&value.replace('\n', "\n    "));
        } else {
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(&value);
        }
    }
    body
}

/// Readable Markdown for legacy views, plain downloads, and ZIPs with an assets directory.
pub fn to_markdown(doc: &JournalDocument) -> String {
    let mut pieces = vec![];
    if let Some(cover) = &doc.cover_id {
        pieces.push(format!("![Cover](assets/{cover}.png)"));
    }
    if !doc.title.is_empty() {
        pieces.push(format!("# {}", escaped(&doc.title)));
    }
    pieces.extend(doc.blocks.iter().map(render).filter(|s| !s.is_empty()));
    pieces.join("\n\n")
}

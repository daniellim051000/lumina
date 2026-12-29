//! Journal invariants and portable representations. No platform markup or storage keys.
use lumina_contracts::{JournalBlock, JournalDocument, JournalSpan, JournalTemplate};
use std::collections::BTreeSet;
use uuid::Uuid;

mod markdown;
pub use markdown::{from_markdown, to_markdown};

#[derive(Default, Debug, PartialEq, Eq)]
pub struct References {
    pub assets: BTreeSet<Uuid>,
    pub links: BTreeSet<Uuid>,
}

fn safe_href(value: &str) -> bool {
    value.len() <= 2048
        && !value.chars().any(char::is_control)
        && url::Url::parse(value).is_ok_and(|u| match u.scheme() {
            "http" | "https" => u.has_host() && u.username().is_empty() && u.password().is_none(),
            "mailto" => !u.path().is_empty(),
            _ => false,
        })
}

fn id(s: &str) -> Result<Uuid, &'static str> {
    Uuid::parse_str(s)
        .ok()
        .filter(|u| !u.is_nil() && u.to_string().eq_ignore_ascii_case(s))
        .ok_or("Journal references must be UUIDs.")
}

fn color(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_none_or(|s| matches!(s, "accent" | "muted" | "coral" | "amber" | "iris" | "sky"))
}

fn icon(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_none_or(|s| s.chars().count() <= 16 && !s.chars().any(char::is_control))
}

pub fn validate(doc: &JournalDocument) -> Result<References, &'static str> {
    if doc.schema_version != 1 {
        return Err("Update Lumina to edit this document format.");
    }
    if !matches!(doc.font.as_str(), "serif" | "sans" | "mono")
        || !matches!(doc.text_size.as_str(), "small" | "normal" | "large")
        || !(0..=100).contains(&doc.cover_y)
        || !icon(&doc.icon)
        || doc.title.chars().count() > 500
        || doc.title.contains('\0')
    {
        return Err("Invalid journal page settings.");
    }
    let mut ids = BTreeSet::new();
    let mut refs = References::default();
    if let Some(key) = &doc.cover_id {
        refs.assets.insert(id(key)?);
    }
    let mut chars = doc.title.chars().count();
    let mut stack: Vec<_> = doc.blocks.iter().map(|b| (b, 1, "page")).collect();
    while let Some((block, depth, parent)) = stack.pop() {
        if depth > 12 || ids.len() >= 4096 {
            return Err("Use up to 4096 blocks and 12 nested levels.");
        }
        if !ids.insert(id(&block.id)?) {
            return Err("Duplicate block ID.");
        }
        if !color(&block.color)
            || !icon(&block.icon)
            || block
                .align
                .as_deref()
                .is_some_and(|a| !matches!(a, "left" | "center" | "right"))
            || block.width.is_some_and(|w| !(1..=100).contains(&w))
            || block
                .language
                .as_ref()
                .is_some_and(|s| s.len() > 64 || s.contains(['\n', '\r', '\0', '`']))
            || block
                .alt
                .as_ref()
                .is_some_and(|s| s.chars().count() > 1000 || s.contains('\0'))
        {
            return Err("Invalid block attributes.");
        }
        let kind = block.kind.as_str();
        if (kind == "column") != (parent == "columns")
            || (kind == "row") != (parent == "table")
            || (kind == "cell") != (parent == "row")
        {
            return Err("Misplaced column, row or cell.");
        }
        if (kind == "image") != block.asset_id.is_some() {
            return Err("Use an uploaded image for image blocks.");
        }
        if let Some(key) = &block.asset_id {
            refs.assets.insert(id(key)?);
        }
        let children = &block.children;
        let shape_ok = match kind {
            "paragraph" | "h1" | "h2" | "h3" | "bullet" | "number" | "todo" | "toggle"
            | "quote" | "callout" => true,
            "image" | "cell" | "code" => children.is_empty(),
            "toc" | "divider" => children.is_empty() && block.content.is_empty(),
            "column" => block.content.is_empty(),
            "columns" => block.content.is_empty() && (2..=4).contains(&children.len()),
            "row" => block.content.is_empty() && (1..=32).contains(&children.len()),
            "table" => {
                block.content.is_empty()
                    && !children.is_empty()
                    && children
                        .iter()
                        .all(|r| r.children.len() == children[0].children.len())
            }
            _ => false,
        };
        if !shape_ok {
            return Err("Unknown or malformed journal block.");
        }
        for span in &block.content {
            chars += span.text.chars().count();
            if span.text.contains('\0')
                || !color(&span.color)
                || !color(&span.highlight)
                || span.marks.len() > 5
                || span.marks.iter().any(|s| {
                    !matches!(
                        s.as_str(),
                        "bold" | "italic" | "strike" | "underline" | "code"
                    )
                })
            {
                return Err("Invalid text or formatting.");
            }
            if let Some(href) = &span.href
                && (!safe_href(href) || span.page_id.is_some())
            {
                return Err("Use an HTTP, HTTPS or email link.");
            }
            if let Some(key) = &span.page_id {
                refs.links.insert(id(key)?);
            }
        }
        stack.extend(children.iter().map(|child| (child, depth + 1, kind)));
    }
    if chars > 100_000 {
        return Err("Keep the page within 100000 characters.");
    }
    Ok(refs)
}

pub fn built_in_templates() -> Vec<JournalTemplate> {
    type Starter = (
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    );
    const STARTERS: [Starter; 6] = [
        (
            "Morning intentions",
            "🌤️",
            &[
                ("h2", "What would make today feel well spent?"),
                ("paragraph", ""),
                ("h2", "My priorities"),
                ("todo", ""),
                ("todo", ""),
                ("todo", ""),
                ("h2", "One thing to let go of"),
                ("paragraph", ""),
            ],
        ),
        (
            "Evening reflection",
            "🌙",
            &[
                ("h2", "What gave me energy?"),
                ("paragraph", ""),
                ("h2", "What felt difficult?"),
                ("paragraph", ""),
                ("h2", "A small adjustment for tomorrow"),
                ("paragraph", ""),
            ],
        ),
        (
            "Daily gratitude",
            "🌿",
            &[
                ("h2", "Three things I appreciated today"),
                ("number", ""),
                ("number", ""),
                ("number", ""),
                ("h2", "Someone I want to thank"),
                ("paragraph", ""),
            ],
        ),
        (
            "Weekly review",
            "🗓️",
            &[
                ("h2", "Wins worth remembering"),
                ("bullet", ""),
                ("h2", "Patterns I noticed"),
                ("paragraph", ""),
                ("h2", "What to try next week"),
                ("todo", ""),
            ],
        ),
        (
            "Brain dump",
            "💭",
            &[
                ("h2", "What's on my mind?"),
                ("paragraph", ""),
                ("divider", ""),
                ("h2", "Ideas to revisit"),
                ("bullet", ""),
                ("h2", "Next actions"),
                ("todo", ""),
            ],
        ),
        (
            "Meeting notes",
            "📝",
            &[
                ("h2", "People and purpose"),
                ("paragraph", ""),
                ("h2", "Discussion"),
                ("bullet", ""),
                ("h2", "Decisions"),
                ("bullet", ""),
                ("h2", "Follow up"),
                ("todo", ""),
            ],
        ),
    ];
    STARTERS
        .iter()
        .enumerate()
        .map(|(idx, (name, emoji, items))| {
            let base = 0xf26ad69ce30148008181000000000000_u128 + ((idx as u128) << 16);
            let blocks = items
                .iter()
                .enumerate()
                .map(|(i, (kind, text))| JournalBlock {
                    id: Uuid::from_u128(base + i as u128 + 1).to_string(),
                    kind: (*kind).into(),
                    content: if text.is_empty() {
                        vec![]
                    } else {
                        vec![JournalSpan::plain(*text)]
                    },
                    checked: (*kind == "todo").then_some(false),
                    ..Default::default()
                })
                .collect();
            JournalTemplate {
                id: Uuid::from_u128(base).to_string(),
                name: (*name).into(),
                tags: vec![],
                built_in: true,
                version: 1,
                document: JournalDocument {
                    title: (*name).into(),
                    icon: Some((*emoji).into()),
                    blocks,
                    ..Default::default()
                },
            }
        })
        .collect()
}

//! Portable editing operations. Browser offsets are UTF-16, the wire format is UTF-8.
#![cfg_attr(test, allow(dead_code))]
use lumina_contracts::{JournalBlock as Block, JournalSpan as Span};
pub fn units(s: &str) -> usize {
    s.encode_utf16().count()
}
pub fn section(s: &str, start: usize, end: usize) -> String {
    s.chars()
        .scan(0, |i, c| {
            *i += c.len_utf16();
            (*i <= end).then_some((*i, c))
        })
        .filter_map(|(i, c)| (i > start).then_some(c))
        .collect()
}
pub fn slice(runs: &[Span], start: usize, end: usize) -> Vec<Span> {
    let mut offset = 0;
    let mut result = vec![];
    for run in runs {
        let size = units(&run.text);
        if offset < end && offset + size > start {
            let text = section(&run.text, start.saturating_sub(offset), end - offset);
            if !text.is_empty() {
                result.push(Span {
                    text,
                    ..run.clone()
                });
            }
        }
        offset += size;
    }
    result
}
pub fn replace(b: &mut Block, a: usize, z: usize, middle: Vec<Span>) {
    let mut joined = slice(&b.content, 0, a);
    joined.extend(middle);
    joined.extend(slice(&b.content, z, usize::MAX));
    b.content.clear();
    for mut run in joined {
        let text = std::mem::take(&mut run.text);
        if text.is_empty() {
            continue;
        }
        if let Some(prev) = b.content.last_mut() {
            let before = std::mem::take(&mut prev.text);
            let same = prev == &run;
            prev.text = before;
            if same {
                prev.text.push_str(&text);
                continue;
            }
        }
        run.text = text;
        b.content.push(run);
    }
}
/// Reconcile native typing (including an IME commit) without interpreting HTML.
/// Bound the common prefix at the caret so typing into repeated text keeps the
/// formatting of the actual insertion point. Slice only at scalar boundaries.
pub fn sync_text(b: &mut Block, value: &str, caret: usize) {
    let old = b.text();
    if old == value {
        return;
    }
    let a = old
        .encode_utf16()
        .zip(value.encode_utf16())
        .take(caret)
        .take_while(|(x, y)| x == y)
        .count();
    let a = units(&section(value, 0, a));
    let tail = old
        .chars()
        .rev()
        .zip(value.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(c, _)| c.len_utf16())
        .sum::<usize>()
        .min(units(&old) - a)
        .min(units(value).saturating_sub(caret.max(a)));
    let text = section(value, a, units(value) - tail);
    let mut span = slice(&b.content, a.saturating_sub(1), a.max(1))
        .pop()
        .unwrap_or_default();
    if a == 0 || span.page_id.is_some() || span.href.is_some() {
        span = Span::default()
    }
    span.text = text;
    replace(b, a, units(&old) - tail, vec![span])
}
pub fn inline(b: &mut Block, at: usize) -> Option<usize> {
    let prefix = section(&b.text(), 0, at);
    for (token, mark) in [
        ("**", "bold"),
        ("__", "bold"),
        ("~~", "strike"),
        ("`", "code"),
        ("*", "italic"),
        ("_", "italic"),
    ] {
        let Some(mid) = prefix.strip_suffix(token) else {
            continue;
        };
        let Some((before, text)) = mid.rsplit_once(token) else {
            continue;
        };
        if text.trim().is_empty()
            || text.contains('\n')
            || text.starts_with(token)
            || before.ends_with(token)
        {
            continue;
        }
        let start = units(before);
        let mut runs = slice(&b.content, start + token.len(), at - token.len());
        for span in &mut runs {
            if !span.marks.iter().any(|v| v == mark) {
                span.marks.push(mark.into());
            }
        }
        replace(b, start, at, runs);
        return Some(start + units(text));
    }
    None
}
pub fn walk<'a>(blocks: &'a [Block], out: &mut Vec<&'a Block>) {
    for b in blocks {
        out.push(b);
        walk(&b.children, out)
    }
}
pub fn all(blocks: &[Block]) -> Vec<&Block> {
    let mut v = vec![];
    walk(blocks, &mut v);
    v
}
pub fn locate<'a>(blocks: &'a mut Vec<Block>, id: &str) -> Option<(&'a mut Vec<Block>, usize)> {
    if let Some(i) = blocks.iter().position(|b| b.id == id) {
        return Some((blocks, i));
    }
    blocks.iter_mut().find_map(|b| locate(&mut b.children, id))
}
pub fn get<'a>(blocks: &'a mut Vec<Block>, id: &str) -> Option<&'a mut Block> {
    let (v, i) = locate(blocks, id)?;
    Some(&mut v[i])
}
pub fn parent<'a>(blocks: &'a [Block], id: &str) -> Option<&'a Block> {
    all(blocks)
        .into_iter()
        .find(|b| b.children.iter().any(|c| c.id == id))
}
pub fn container(k: &str) -> bool {
    matches!(
        k,
        "table" | "columns" | "column" | "row" | "divider" | "toc"
    )
}
pub fn can_nest(k: &str) -> bool {
    !container(k) && !matches!(k, "image" | "code" | "cell")
}
pub fn remove(blocks: &mut Vec<Block>, ids: &[String]) -> Vec<Block> {
    let mut out = vec![];
    let mut i = 0;
    while i < blocks.len() {
        if ids.contains(&blocks[i].id) {
            out.push(blocks.remove(i))
        } else {
            out.extend(remove(&mut blocks[i].children, ids));
            i += 1
        }
    }
    out
}
pub fn insert(blocks: &mut Vec<Block>, id: &str, after: bool, new: Vec<Block>) -> bool {
    if let Some((v, i)) = locate(blocks, id) {
        let i = i + usize::from(after);
        v.splice(i..i, new);
        true
    } else {
        false
    }
}
/// Resolve the destination by stable ID before detaching any nodes. In
/// particular a drop into a descendant must leave the entire tree untouched.
pub fn reposition(blocks: &mut Vec<Block>, ids: &[String], action: &str, target: &str) -> bool {
    let Some(id) = ids.first() else { return false };
    let owner = parent(blocks, id).map(|p| (p.id.clone(), p.kind.clone()));
    let Some((v, i)) = locate(blocks, id) else {
        return false;
    };
    let idx = v.iter().rposition(|b| ids.contains(&b.id)).unwrap_or(i);
    let dest = match action {
        "up" | "indent" if i > 0 => v[i - 1].id.clone(),
        "down" if idx + 1 < v.len() => v[idx + 1].id.clone(),
        "outdent" => match owner {
            Some((id, k)) if k != "column" => id,
            _ => return false,
        },
        "before" | "after" => target.into(),
        _ => return false,
    };
    if action == "indent" && !can_nest(&v[i - 1].kind) {
        return false;
    }
    if all(blocks).into_iter().any(|b| {
        ids.contains(&b.id) && (b.id == dest || all(&b.children).iter().any(|c| c.id == dest))
    }) {
        return false;
    }
    if !all(blocks)
        .iter()
        .any(|b| b.id == dest && !matches!(b.kind.as_str(), "cell" | "row" | "column"))
    {
        return false;
    }
    let moved = remove(blocks, ids);
    if action == "indent" {
        let b = get(blocks, &dest).unwrap();
        b.children.extend(moved);
        if b.kind == "toggle" {
            b.collapsed = Some(false)
        }
        true
    } else {
        insert(blocks, &dest, !matches!(action, "before" | "up"), moved)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_and_marks() {
        let mut b = Block {
            content: vec![Span::plain("🌊 **光**")],
            ..Default::default()
        };
        assert_eq!(inline(&mut b, 8), Some(4));
        assert_eq!(b.text(), "🌊 光");
        sync_text(&mut b, "🌊 光🌞", 6);
        assert_eq!(b.content.len(), 2);
        assert_eq!(b.content[1].marks, ["bold"]);
        sync_text(&mut b, "🌊 光🌻", 6);
        assert_eq!(b.text(), "🌊 光🌻");
        sync_text(&mut b, "光🌻", 0);
        assert_eq!(b.text(), "光🌻");
    }
    #[test]
    fn stable_move() {
        let mut doc: lumina_contracts::JournalDocument =
            serde_json::from_str(include_str!("../../../contracts/fixtures/journal-v1.json"))
                .unwrap();
        let v = &mut doc.blocks;
        let ids = vec![v[2].id.clone()];
        let child = v[2].children[0].id.clone();
        assert!(!reposition(v, &ids, "before", &child));
        assert!(reposition(v, &ids, "indent", ""));
        assert!(reposition(v, &ids, "outdent", ""));
        assert_eq!(v[2].children[0].id, child);
    }

    #[test]
    fn replacing_a_range_preserves_links_and_coalesces_similar_text() {
        let link = Span {
            page_id: Some("private".to_owned()),
            ..Span::plain("Page")
        };
        let mut b = Block {
            content: vec![link.clone(), Span::plain(" 𐐷abc")],
            ..Default::default()
        };
        replace(&mut b, 5, 8, vec![Span::plain("new ")]);
        assert_eq!(b.content, [link, Span::plain(" new bc")]);
    }

    #[test]
    fn delimiters_do_not_leak_into_the_document() {
        for (source, mark) in [
            ("*note*", "italic"),
            ("**note**", "bold"),
            ("~~note~~", "strike"),
            ("`note`", "code"),
        ] {
            let mut b = Block {
                content: vec![Span::plain(source)],
                ..Default::default()
            };
            assert_eq!(inline(&mut b, units(source)), Some(4));
            assert_eq!(b.text(), "note");
            assert_eq!(b.content[0].marks, [mark]);
        }
    }
    #[test]
    fn moving_a_range_preserves_order_and_does_not_split_table_rows() {
        let mut doc: lumina_contracts::JournalDocument =
            serde_json::from_str(include_str!("../../../contracts/fixtures/journal-v1.json"))
                .unwrap();
        let v = &mut doc.blocks;
        let selection = [v[0].id.clone(), v[1].id.clone()];
        let cell = v[4].children[0].children[0].id.clone();
        let before = v.clone();
        assert!(!reposition(v, &selection, "after", &cell));
        assert_eq!(*v, before);
        assert!(reposition(v, &selection, "down", ""));
        assert_eq!(v[1..3], before[0..2]);
    }
}

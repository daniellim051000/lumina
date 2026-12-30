use lumina_contracts::{JournalBlock, JournalDocument, JournalSpan};
use lumina_domain::journal::{built_in_templates, from_markdown, to_markdown, validate};
use uuid::Uuid;

#[test]
fn cross_client_fixture_indexes_nested_media_and_internal_links() {
    let doc: JournalDocument =
        serde_json::from_str(include_str!("../../../contracts/fixtures/journal-v1.json")).unwrap();
    let references = validate(&doc).unwrap();
    assert_eq!(references.links.len(), 1);
    assert_eq!(references.assets.len(), 1);
    assert_eq!(
        references.assets.first().unwrap().to_string(),
        doc.cover_id.unwrap()
    );
}

#[test]
fn import_preserves_text_structure_and_checkboxes() {
    let source = "# One day\n\nA **quiet** *morning* and `tea`.\n\n- [x] Leave early\n  - Water\n- [ ] Paint\n\n> Listen\n\n```rust\nlet n = 7;\n```\n\n| Place | Time |\n|---|---|\n| Bay | Noon |";
    let doc = from_markdown(source);
    validate(&doc).unwrap();
    let kinds = doc
        .blocks
        .iter()
        .map(|b| b.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        ["h1", "paragraph", "todo", "todo", "quote", "code", "table"]
    );
    assert_eq!(doc.blocks[1].content[1].marks, ["bold"]);
    assert_eq!(doc.blocks[2].checked, Some(true));
    assert_eq!(doc.blocks[2].children[0].text(), "Water");
    assert_eq!(doc.blocks[3].checked, Some(false));
    assert_eq!(doc.blocks[6].children[1].children[0].text(), "Bay");
    let portable = to_markdown(&doc);
    assert!(portable.contains("**quiet**") && portable.contains("- [x] Leave early\n    - Water"));
    assert!(portable.contains("| Place | Time |"));
    assert_eq!(
        serde_json::from_str::<JournalDocument>(&serde_json::to_string(&doc).unwrap()).unwrap(),
        doc
    );
}

#[test]
fn imports_only_safe_explicit_links() {
    let doc = from_markdown(
        "[guide](https://example.org) [skip](javascript:foo) ![image](https://invalid.example/image.png)",
    );
    let text = to_markdown(&doc);
    assert!(text.contains("https://example.org"));
    assert!(!text.contains("javascript:") && !text.contains("invalid.example"));
    assert!(text.contains("image"));
    assert!(validate(&doc).unwrap().assets.is_empty());
}

#[test]
fn document_limit_also_handles_multibyte_text_and_nested_blocks() {
    let mut doc = JournalDocument::default();
    for _ in 0..1000 {
        doc.blocks.push(JournalBlock {
            id: Uuid::now_v7().to_string(),
            kind: "paragraph".into(),
            content: vec![JournalSpan::plain("春".repeat(100))],
            ..Default::default()
        });
    }
    validate(&doc).unwrap();
    doc.blocks[0].content[0].text.push('!');
    assert!(validate(&doc).is_err());
    doc.blocks[0].content.clear();
    doc.blocks[0]
        .children
        .push(from_markdown("Nested").blocks.remove(0));
    validate(&doc).unwrap();
    doc.blocks[0].id = doc.blocks[1].id.clone();
    assert!(validate(&doc).is_err());
}

#[test]
fn starters_are_stable_and_ready_to_copy() {
    let set = built_in_templates();
    assert_eq!(set, built_in_templates());
    assert_eq!(set.len(), 6);
    for starter in set {
        assert!(starter.built_in);
        assert!(validate(&starter.document).unwrap().assets.is_empty());
        assert!(to_markdown(&starter.document).starts_with("# "));
    }
}

#[test]
fn reject_unknown_schema_or_malformed_data_without_dropping_content() {
    let mut doc = from_markdown("Still here");
    doc.schema_version = 2;
    assert!(validate(&doc).is_err());
    doc.schema_version = 1;
    doc.blocks[0].kind = "row".into();
    assert!(validate(&doc).is_err());
    doc.blocks[0].kind = "paragraph".into();
    doc.blocks[0].content[0].href = Some("file:///etc/hosts".into());
    assert!(validate(&doc).is_err());
}

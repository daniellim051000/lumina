//! Portable blocks for the web and native editors. Inline runs contain text,
//! never platform-specific offsets, HTML or serialized view state.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct JournalSpan {
    pub text: String,
    pub marks: Vec<String>,
    pub color: Option<String>,
    pub highlight: Option<String>,
    pub href: Option<String>,
    pub page_id: Option<String>,
}

impl JournalSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct JournalBlock {
    pub id: String,
    pub kind: String,
    pub content: Vec<JournalSpan>,
    pub children: Vec<JournalBlock>,
    pub checked: Option<bool>,
    pub collapsed: Option<bool>,
    pub language: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub asset_id: Option<String>,
    pub width: Option<i32>,
    pub align: Option<String>,
    pub alt: Option<String>,
}

impl JournalBlock {
    pub fn text(&self) -> String {
        self.content.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct JournalDocument {
    pub schema_version: i32,
    pub title: String,
    pub icon: Option<String>,
    pub cover_id: Option<String>,
    pub cover_y: i32,
    pub font: String,
    pub text_size: String,
    pub wide: bool,
    pub blocks: Vec<JournalBlock>,
}

impl Default for JournalDocument {
    fn default() -> Self {
        Self {
            schema_version: 1,
            title: String::new(),
            icon: None,
            cover_id: None,
            cover_y: 50,
            font: "serif".into(),
            text_size: "normal".into(),
            wide: false,
            blocks: vec![],
        }
    }
}

model!(JournalSummary {
    id:String, title:String, icon:Option<String>, excerpt:String, tags:Vec<String>,
    favorite:bool, locked:bool, created_at:String,updated_at:String,deleted_at:Option<String>, version:i64
});
model!(JournalSummaries {items:Vec<JournalSummary>, next_cursor:Option<String>});
model!(JournalReference {id:String,title:String,icon:Option<String>});
model!(JournalPage {
    id:String, document:JournalDocument, tags:Vec<String>, favorite:bool,locked:bool,
    version:i64,created_at:String,updated_at:String,deleted_at:Option<String>,
    backlinks:Vec<JournalReference>, links:Vec<JournalReference>
});
model!(JournalWrite {
    document:JournalDocument, tags:Vec<String>,favorite:bool,locked:bool,version:Option<i64>
});
model!(JournalRevision {
    id: String,
    version: i64,
    created_at: String,
    title: String
});
model!(JournalHistory {items:Vec<JournalRevision>,next_cursor:Option<String>});
model!(JournalTemplate {
    id:String, name:String, document:JournalDocument,tags:Vec<String>,built_in:bool, version:i64
});
model!(JournalTemplates {items:Vec<JournalTemplate>});
model!(JournalTemplateInput {name:String, document:JournalDocument, tags:Vec<String>, version:Option<i64>});
model!(JournalAsset {
    id: String,
    width: i32,
    height: i32
});
model!(MarkdownInput { markdown: String });

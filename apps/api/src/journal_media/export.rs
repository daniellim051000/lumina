use super::*;
use axum::{body::Body, extract::Query};
use chrono::{DateTime, Utc};
use lumina_contracts::{JournalBlock, JournalDocument};
use lumina_domain::journal;
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{Arc, Mutex},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Format {
    #[default]
    Md,
    Zip,
}

#[derive(Deserialize)]
pub(super) struct Download {
    #[serde(default)]
    format: Format,
}

fn prepare(blocks: &mut [JournalBlock], allowed: &HashMap<Uuid, String>) {
    for block in blocks {
        // The domain accepts upper-case UUIDs. Match the canonical ZIP filenames.
        if let Some(id) = &mut block.asset_id {
            id.make_ascii_lowercase();
        }
        for span in &mut block.content {
            if let Some(id) = &span.page_id {
                match Uuid::parse_str(id).ok().and_then(|id| allowed.get(&id)) {
                    Some(title) if !title.trim().is_empty() => span.text.clone_from(title),
                    Some(_) => {}
                    None => span.page_id = None,
                }
            }
        }
        prepare(&mut block.children, allowed);
    }
}

pub(super) async fn page(
    actor: Actor,
    State(ctx): State<AppContext>,
    Path(id): Path<Uuid>,
    Query(params): Query<Download>,
) -> ApiResult<Response> {
    let mut tx = pool(&ctx).begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let (document, legacy, created): (Option<serde_json::Value>, Option<String>, DateTime<Utc>) =
        sqlx::query_as(
            "SELECT document,CASE WHEN document IS NULL THEN body END,created_at
                        FROM entries WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL",
        )
        .bind(actor.user_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let mut doc: JournalDocument = match document {
        Some(value) => {
            serde_json::from_value(value).map_err(|_| invalid("Unsupported journal document."))?
        }
        None => journal::from_markdown(&legacy.ok_or_else(unavailable)?),
    };
    let refs = journal::validate(&doc).map_err(invalid)?;
    let mut allowed = HashMap::new();
    if !refs.links.is_empty() {
        let links: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,coalesce(document->>'title','') FROM entries WHERE user_id=$1 AND id=ANY($2) AND deleted_at IS NULL",
        )
        .bind(actor.user_id)
        .bind(Vec::from_iter(refs.links))
        .fetch_all(&mut *tx)
        .await?;
        allowed.extend(links);
    }
    let mut assets: Vec<(Uuid, String)> = Vec::new();
    if !refs.assets.is_empty() {
        assets = sqlx::query_as(
            "SELECT a.id,a.object_key FROM journal_assets a JOIN journal_asset_refs r
             ON r.user_id=a.user_id AND r.asset_id=a.id
             WHERE a.user_id=$1 AND r.entry_id=$2 AND a.id=ANY($3) ORDER BY a.id",
        )
        .bind(actor.user_id)
        .bind(id)
        .bind(Vec::from_iter(refs.assets.iter().copied()))
        .fetch_all(&mut *tx)
        .await?;
        if assets.len() != refs.assets.len() || assets.iter().any(|(_, key)| !valid_key(key)) {
            return Err(NOT_FOUND);
        }
    }
    tx.commit().await?;

    if let Some(id) = &mut doc.cover_id {
        id.make_ascii_lowercase();
    }
    prepare(&mut doc.blocks, &allowed);
    let markdown = journal::to_markdown(&doc);
    // Multiple pages per day. Never put a private title in response
    // headers or interpret it as a filesystem path.
    let name = format!("journal-{}", created.format("%Y-%m-%d-%H%M%S"));
    let (extension, mime, body) = match params.format {
        Format::Md => ("md", "text/markdown; charset=utf-8", Body::from(markdown)),
        Format::Zip => (
            "zip",
            "application/zip",
            archive(ctx.storage, format!("{name}.md"), markdown, assets),
        ),
    };
    let disposition = format!("attachment; filename=\"{name}.{extension}\"");
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, &disposition),
        ],
        body,
    )
        .into_response())
}

// ZipWriter holds the writer for the lifetime of the archive. Drain its
// output after each chunk, keeping only the central directory and a single
// chunk in memory. No temporary files or producer task survive disconnects.
#[derive(Default)]
struct Buffer(Mutex<Vec<u8>>);

impl Buffer {
    fn drain(&self) -> io::Result<Bytes> {
        let mut buf = self.0.lock().map_err(|_| stream_error())?;
        Ok(std::mem::take(&mut *buf).into())
    }
}

impl Write for &Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().map_err(|_| stream_error())?.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn stream_error() -> io::Error {
    io::Error::other("Journal download interrupted")
}

fn archive(
    storage: Arc<Storage>,
    filename: String,
    markdown: String,
    assets: Vec<(Uuid, String)>,
) -> Body {
    BytesStream::from_body_stream(async_stream::try_stream! {
        let buffer = Buffer::default();
        let mut zip = ZipWriter::new_stream(&buffer);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(filename, options).map_err(|_| stream_error())?;
        zip.write_all(markdown.as_bytes())?;
        yield buffer.drain()?;
        for (id, key) in assets {
            let stream = open(&storage, &key).await.map_err(|_| stream_error())?;
            zip.start_file(format!("assets/{id}.png"), options).map_err(|_| stream_error())?;
            for await chunk in stream {
                zip.write_all(&chunk.map_err(|_| stream_error())?)?;
                yield buffer.drain()?;
            }
        }
        zip.finish().map_err(|_| stream_error())?;
        yield buffer.drain()?;
    })
    .into_body()
}

// Extend the existing private JSON download with portable image bytes.
// A user may have many large assets. Base64 must preserve its trailing
// partial group across storage chunks and add padding only at EOF.
pub(crate) fn account_assets(
    storage: Arc<Storage>,
    assets: Vec<(serde_json::Value, String)>,
) -> BytesStream {
    use base64::{engine::general_purpose::STANDARD, write::EncoderWriter};

    BytesStream::from_body_stream(async_stream::try_stream! {
        for (index, (meta, key)) in assets.into_iter().enumerate() {
            let stream = open(&storage, &key).await.map_err(|_| stream_error())?;
            let mut header = Vec::new();
            if index != 0 { header.push(b','); }
            serde_json::to_writer(&mut header, &meta)?;
            if header.pop() != Some(b'}') {
                Err(stream_error())?;
            }
            header.extend_from_slice(br#","png_base64":""#);
            yield Bytes::from(header);
            let buffer = Buffer::default();
            let mut encoder = EncoderWriter::new(&buffer, &STANDARD);
            for await chunk in stream {
                encoder.write_all(&chunk.map_err(|_| stream_error())?)?;
                yield buffer.drain()?;
            }
            encoder.finish()?;
            (&buffer).write_all(b"\"}")?;
            yield buffer.drain()?;
        }
    })
}

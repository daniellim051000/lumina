use super::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use tokio::sync::Semaphore;

const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;
static DECODERS: Semaphore = Semaphore::const_new(2);

fn bad_image() -> ApiError {
    invalid("Choose a valid PNG, JPEG or WebP up to 8192 pixels per side and 16 megapixels.")
}

pub(super) async fn png(headers: &HeaderMap, data: Bytes) -> ApiResult<(i32, i32, Bytes)> {
    let format = image::guess_format(&data).map_err(|_| bad_image())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) || headers.get_all(header::CONTENT_TYPE).iter().count() != 1
        || !headers[header::CONTENT_TYPE]
            .as_bytes()
            .eq_ignore_ascii_case(format.to_mime_type().as_bytes())
        || headers.contains_key(header::CONTENT_ENCODING)
    {
        return Err(bad_image());
    }
    // The permit stays on the blocking thread even if the request is cancelled.
    let permit = DECODERS.acquire().await.map_err(|_| unavailable())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        decode(data, format)
    })
    .await
    .map_err(|_| bad_image())?
}

fn dimensions_ok(width: u32, height: u32) -> bool {
    (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

// Extended WebP has separate canvas and frame dimensions. The lossy
// decoder may allocate the inner frame before comparing it to the canvas.
// Also bound every RIFF chunk to the actual input before reading EXIF.
fn webp_chunks(mut bytes: &[u8], in_frame: bool) -> Option<()> {
    while !bytes.is_empty() {
        let tag = bytes.get(..4)?;
        let len = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        let data = bytes.get(8..8 + len)?;
        match tag {
            b"VP8 " => {
                let width = u16::from_le_bytes(data.get(6..8)?.try_into().ok()?) & 0x3fff;
                let height = u16::from_le_bytes(data.get(8..10)?.try_into().ok()?) & 0x3fff;
                dimensions_ok(width.into(), height.into()).then_some(())?;
            }
            b"ANMF" => {
                if in_frame {
                    return None;
                }
                webp_chunks(data.get(16..)?, true)?;
            }
            _ => {}
        }
        bytes = bytes.get(8 + len + (len % 2)..)?;
    }
    Some(())
}

fn decode(data: Bytes, format: ImageFormat) -> ApiResult<(i32, i32, Bytes)> {
    if format == ImageFormat::WebP {
        data.get(12..)
            .and_then(|chunks| webp_chunks(chunks, false))
            .ok_or_else(bad_image)?;
    }
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| bad_image())?;
    let (width, height) = decoder.dimensions();
    if !dimensions_ok(width, height) || decoder.total_bytes() > MAX_DECODE_BYTES {
        return Err(bad_image());
    }
    let orientation = decoder.orientation().map_err(|_| bad_image())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| bad_image())?;
    image.apply_orientation(orientation);
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| bad_image())?;
    Ok((
        image.width() as i32,
        image.height() as i32,
        png.into_inner().into(),
    ))
}

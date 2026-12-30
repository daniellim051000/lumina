//! Typed, cookie-authenticated REST transport. Never expose response bodies in errors.
use leptos::prelude::*;
use lumina_contracts::{OkResult, Problem};
use serde::{Serialize, de::DeserializeOwned};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{AbortSignal, Headers, RequestCache, RequestCredentials, RequestInit, Response};

pub const BASE: &str = match option_env!("LUMINA_API_BASE") {
    Some(url) => url,
    None if cfg!(debug_assertions) => "http://localhost:5150/api/v1",
    None => "/api/v1",
};

#[derive(Clone, Debug)]
pub struct Failure {
    pub status: u16,
    pub version_conflict: bool,
    pub message: String,
}
impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self {
            status: 0,
            version_conflict: false,
            message: message.into(),
        }
    }
}
impl From<JsValue> for Failure {
    fn from(_: JsValue) -> Self {
        "Connection unavailable. Reconnect and retry.".into()
    }
}
pub type Result<T = ()> = std::result::Result<T, Failure>;

async fn fetch(method: &str, path: &str, body: Option<JsValue>) -> Result<Response> {
    let init = RequestInit::new();
    init.set_method(method);
    init.set_credentials(RequestCredentials::Include);
    init.set_cache(RequestCache::NoStore);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(15000)));
    let headers = Headers::new()?;
    if method != "GET" {
        headers.set("X-Lumina", "1")?
    }
    if let Some(data) = body {
        if data.is_string() {
            headers.set("Content-Type", "application/json")?
        }
        init.set_body(&data);
    }
    init.set_headers(&headers);
    let url = format!("{}{path}", BASE.trim_end_matches('/'));
    let response: Response = JsFuture::from(window().fetch_with_str_and_init(&url, &init))
        .await?
        .dyn_into()?;
    if !response.ok() {
        let status = response.status();
        let problem = decode::<Problem>(response).await.ok();
        let version_conflict = status == 409
            && problem
                .as_ref()
                .is_some_and(|p| matches!(p.code.as_str(), "conflict" | "version_conflict"));
        let message = if version_conflict {
            "This record changed on another device. Your draft is still here.".into()
        } else {
            problem
                .map(|p| p.message)
                .unwrap_or_else(|| "Request failed. Please retry.".into())
        };
        return Err(Failure {
            status,
            message,
            version_conflict,
        });
    }
    Ok(response)
}
async fn decode<T: DeserializeOwned>(response: Response) -> Result<T> {
    let body = JsFuture::from(response.text()?)
        .await?
        .as_string()
        .unwrap_or_default();
    serde_json::from_str(&body)
        .map_err(|_| "Could not read planner data. Please refresh and retry.".into())
}
pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T> {
    decode(fetch("GET", path, None).await?).await
}
pub async fn send<T: DeserializeOwned>(
    method: &str,
    path: &str,
    input: &impl Serialize,
) -> Result<T> {
    let mut value = serde_json::to_value(input).map_err(|_| "Could not prepare changes.")?;
    if value.get("version").is_some_and(|v| v.is_null())
        && let Some(fields) = value.as_object_mut()
    {
        fields.remove("version");
    }
    let body = (!value.is_null()).then(|| JsValue::from_str(&value.to_string()));
    decode(fetch(method, path, body).await?).await
}
pub async fn post(path: &str, input: &impl Serialize) -> Result {
    let result: OkResult = send("POST", path, input).await?;
    if !result.ok {
        return Err("The request was declined.".into());
    }
    Ok(())
}
pub async fn delete(path: &str) -> Result {
    let result: OkResult = send("DELETE", path, &()).await?;
    if !result.ok {
        return Err("Deletion declined.".into());
    }
    Ok(())
}
pub async fn upload(file: web_sys::File) -> Result {
    let _: lumina_contracts::Profile =
        decode(fetch("PUT", "/me/avatar", Some(file.into())).await?).await?;
    Ok(())
}
pub async fn export() -> Result {
    download("/me/export", "lumina-export.json").await
}
pub async fn image(file: web_sys::File) -> Result<lumina_contracts::JournalAsset> {
    decode(fetch("POST", "/journal/assets", Some(file.into())).await?).await
}
pub async fn object_url(path: &str) -> Result<String> {
    let response = fetch("GET", path, None).await?;
    let blob: web_sys::Blob = JsFuture::from(response.blob()?).await?.dyn_into()?;
    Ok(web_sys::Url::create_object_url_with_blob(&blob)?)
}
pub async fn download(path: &str, name: &str) -> Result {
    let url = object_url(path).await?;
    let anchor: web_sys::HtmlAnchorElement = document()
        .create_element("a")?
        .dyn_into()
        .map_err(|_| "Download unavailable.")?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    set_timeout(
        move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        },
        std::time::Duration::from_secs(60),
    );
    Ok(())
}

pub async fn pages<Page: DeserializeOwned, T>(
    path: &str,
    split: impl Fn(Page) -> (Vec<T>, Option<String>),
) -> Result<Vec<T>> {
    let mut url = path.to_owned();
    let mut seen = std::collections::HashSet::new();
    let mut results = vec![];
    loop {
        let (items, next) = split(get(&url).await?);
        results.extend(items);
        let Some(cursor) = next.filter(|s| !s.is_empty()) else {
            return Ok(results);
        };
        if !seen.insert(cursor.clone()) {
            return Err("The server returned a repeated page.".into());
        }
        url = format!("{path}?cursor={}", js_sys::encode_uri_component(&cursor));
    }
}

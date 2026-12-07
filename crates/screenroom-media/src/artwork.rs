use std::{sync::LazyLock, time::Duration};

use reqwest::{Client, Url};

static HTTP: LazyLock<Option<Client>> =
    LazyLock::new(|| super::client(Duration::from_secs(5)).ok());

pub const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;

pub async fn download(address: &str) -> Option<Vec<u8>> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let mut response = HTTP
        .as_ref()?
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_IMAGE_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_IMAGE_BYTES - bytes.len() {
            return None;
        }
        bytes.extend(chunk);
    }
    Some(bytes)
}

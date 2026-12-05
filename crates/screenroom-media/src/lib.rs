pub mod artwork;
pub mod jellyfin;
pub mod tmdb;

use std::time::Duration;

use reqwest::{Client, Response, Url, redirect::Policy};
use serde::de::DeserializeOwned;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Enter a valid HTTPS server address without embedded credentials, query, or fragment")]
    InvalidAddress,
    #[error("The server URL cannot contain a path segment")]
    InvalidEndpoint,
    #[error("Server returned HTTP {0}")]
    Status(reqwest::StatusCode),
    #[error("Media request failed: {0}")]
    Request(reqwest::Error),
    #[error("Quick Connect expired")]
    PairingExpired,
    #[error("The server returned incomplete credentials")]
    IncompleteCredentials,
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        match error.status() {
            Some(status) => Self::Status(status),
            None => Self::Request(error.without_url()),
        }
    }
}

fn client(timeout: Duration) -> Result<Client, Error> {
    Ok(Client::builder()
        .redirect(Policy::none())
        .timeout(timeout)
        .build()?)
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, Error> {
    if !response.status().is_success() {
        return Err(Error::Status(response.status()));
    }
    Ok(response.json().await?)
}

fn server_address(address: &str) -> Result<Url, Error> {
    let mut address = Url::parse(address.trim()).map_err(|_| Error::InvalidAddress)?;
    if address.scheme() != "https"
        || !address.has_host()
        || !address.username().is_empty()
        || address.password().is_some()
        || address.query().is_some()
        || address.fragment().is_some()
    {
        return Err(Error::InvalidAddress);
    }
    let path = address.path().trim_end_matches('/').to_owned();
    address.set_path(&path);
    Ok(address)
}

fn endpoint(base: &Url, segments: &[&str]) -> Result<Url, Error> {
    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|_| Error::InvalidEndpoint)?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

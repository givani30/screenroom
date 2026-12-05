use std::time::Duration;

use reqwest::{Client, Url, header::AUTHORIZATION};
use serde::{Deserialize, Serialize};

use crate::{Error, client, decode, endpoint, server_address};

pub struct Jellyfin {
    http: Client,
    base: Url,
    client_header: String,
}

pub struct Pairing {
    pub code: String,
    secret: String,
}

pub struct Credentials {
    pub user_id: String,
    pub token: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum ItemKind {
    Movie,
    Tv,
}

#[derive(Deserialize, Serialize)]
pub struct ResumeItem {
    pub item_id: String,
    pub title: String,
    pub overview: Option<String>,
    pub artwork: Url,
    pub art_title: String,
    pub hero_artwork: Vec<Url>,
    pub played_at_ms: i64,
    pub progress: f32,
    pub kind: Option<ItemKind>,
    pub year: Option<u16>,
    pub tmdb_id: Option<u64>,
    pub imdb_id: Option<String>,
}

impl Jellyfin {
    pub fn new(address: &str, device_id: &str) -> Result<Self, Error> {
        let device_id: String = device_id
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
            .collect();
        Ok(Self {
            http: client(Duration::from_secs(6))?,
            base: server_address(address)?,
            client_header: format!(
                "MediaBrowser Client=\"Screenroom\", Device=\"Android TV\", DeviceId=\"screenroom-{device_id}\", Version=\"0.1\""
            ),
        })
    }

    pub async fn start_pairing(&self) -> Result<Pairing, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Response {
            code: String,
            secret: String,
        }
        let response: Response = decode(
            self.http
                .post(endpoint(&self.base, &["QuickConnect", "Initiate"])?)
                .header(AUTHORIZATION, &self.client_header)
                .json(&std::collections::BTreeMap::<String, String>::new())
                .send()
                .await?,
        )
        .await?;
        if response.code.is_empty() || response.secret.is_empty() {
            return Err(Error::IncompleteCredentials);
        }
        Ok(Pairing {
            code: response.code,
            secret: response.secret,
        })
    }

    pub async fn finish_pairing(&self, pairing: Pairing) -> Result<Credentials, Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Status {
            #[serde(default)]
            authenticated: bool,
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Response {
            user: User,
            access_token: String,
        }

        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct User {
            id: String,
        }

        #[derive(serde::Serialize)]
        #[serde(rename_all = "PascalCase")]
        struct Login<'a> {
            secret: &'a str,
        }

        let mut connect = endpoint(&self.base, &["QuickConnect", "Connect"])?;
        connect
            .query_pairs_mut()
            .append_pair("secret", &pairing.secret);
        for _ in 0..36 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let response: Status = decode(
                self.http
                    .get(connect.clone())
                    .header(AUTHORIZATION, &self.client_header)
                    .send()
                    .await?,
            )
            .await?;
            if !response.authenticated {
                continue;
            }
            let response: Response = decode(
                self.http
                    .post(endpoint(
                        &self.base,
                        &["Users", "AuthenticateWithQuickConnect"],
                    )?)
                    .header(AUTHORIZATION, &self.client_header)
                    .json(&Login {
                        secret: &pairing.secret,
                    })
                    .send()
                    .await?,
            )
            .await?;
            if response.user.id.is_empty() || response.access_token.is_empty() {
                return Err(Error::IncompleteCredentials);
            }
            return Ok(Credentials {
                user_id: response.user.id,
                token: response.access_token,
            });
        }
        Err(Error::PairingExpired)
    }

    pub async fn resume(&self, credentials: &Credentials) -> Result<Vec<ResumeItem>, Error> {
        if credentials.user_id.trim().is_empty()
            || credentials.token.trim().is_empty()
            || credentials
                .token
                .bytes()
                .any(|byte| matches!(byte, b'"' | b'\\'))
        {
            return Err(Error::IncompleteCredentials);
        }
        let mut url = endpoint(
            &self.base,
            &["Users", &credentials.user_id, "Items", "Resume"],
        )?;
        url.query_pairs_mut().extend_pairs([
            ("Limit", "20"),
            ("MediaTypes", "Video"),
            ("EnableImages", "true"),
            ("ImageTypeLimit", "1"),
            ("Fields", "ProviderIds"),
        ]);
        let response: ResumeResponse = decode(
            self.http
                .get(url)
                .header(
                    AUTHORIZATION,
                    format!("{}, Token=\"{}\"", self.client_header, credentials.token),
                )
                .send()
                .await?,
        )
        .await?;
        Ok(response.resume_items(&self.base))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ResumeResponse {
    items: Vec<ServerItem>,
}

impl ResumeResponse {
    pub fn resume_items(self, base: &Url) -> Vec<ResumeItem> {
        self.items
            .into_iter()
            .filter_map(|item| item.into_resume(base))
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ServerItem {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: Option<String>,
    series_name: Option<String>,
    overview: Option<String>,
    user_data: Option<UserData>,
    run_time_ticks: Option<u64>,
    backdrop_image_tags: Option<Vec<String>>,
    parent_backdrop_item_id: Option<String>,
    parent_backdrop_image_tags: Option<Vec<String>>,
    production_year: Option<u16>,
    provider_ids: Option<ProviderIds>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserData {
    last_played_date: Option<String>,
    #[serde(default)]
    playback_position_ticks: u64,
    #[serde(default)]
    played: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProviderIds {
    tmdb: Option<String>,
    imdb: Option<String>,
}

impl ServerItem {
    fn into_resume(self, base: &Url) -> Option<ResumeItem> {
        let watched = self.user_data?;
        let duration = self.run_time_ticks?;
        if watched.played
            || watched.playback_position_ticks == 0
            || watched.playback_position_ticks >= duration
        {
            return None;
        }
        let played_at_ms = chrono::DateTime::parse_from_rfc3339(&watched.last_played_date?)
            .ok()?
            .timestamp_millis();
        let series = self
            .series_name
            .as_deref()
            .filter(|series| !series.trim().is_empty());
        let title = match series {
            Some(series) if series != self.name && !self.name.trim().is_empty() => {
                format!("{series} · {}", self.name)
            }
            Some(series) => series.to_owned(),
            None => self.name,
        };
        let art_title = series.unwrap_or(&title).to_owned();
        let artwork = endpoint(base, &["Items", &self.id, "Images", "Primary"]).ok()?;
        let mut hero_artwork = Vec::new();
        let parent_backdrop = self
            .parent_backdrop_item_id
            .as_deref()
            .filter(|id| !id.is_empty() && *id != "null")
            .filter(|_| {
                self.parent_backdrop_image_tags
                    .as_ref()
                    .is_some_and(|tags| !tags.is_empty())
            });
        let own_backdrop = self
            .backdrop_image_tags
            .as_ref()
            .is_some_and(|tags| !tags.is_empty())
            .then_some(self.id.as_str())
            .filter(|id| Some(*id) != parent_backdrop);
        for id in [parent_backdrop, own_backdrop].into_iter().flatten() {
            if let Ok(mut url) = endpoint(base, &["Items", id, "Images", "Backdrop", "0"]) {
                url.query_pairs_mut().append_pair("maxWidth", "1280");
                hero_artwork.push(url);
            }
        }
        let kind = match self.kind.as_deref() {
            Some("Movie") => Some(ItemKind::Movie),
            Some("Series" | "Episode") => Some(ItemKind::Tv),
            _ => None,
        };
        let metadata = self.kind.as_deref() != Some("Episode");
        let ids = self.provider_ids.filter(|_| metadata);
        let tmdb_id = ids
            .as_ref()
            .and_then(|ids| ids.tmdb.as_ref())
            .and_then(|id| id.parse().ok())
            .filter(|id| *id > 0);
        let imdb_id = ids.and_then(|ids| ids.imdb).filter(|id| {
            id.strip_prefix("tt").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
            })
        });
        Some(ResumeItem {
            item_id: self.id,
            title,
            overview: self.overview,
            artwork,
            art_title,
            hero_artwork,
            played_at_ms,
            progress: watched.playback_position_ticks as f32 / duration as f32,
            kind,
            year: self.production_year.filter(|year| metadata && *year > 0),
            tmdb_id,
            imdb_id,
        })
    }
}

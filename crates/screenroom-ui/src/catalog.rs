use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{Context, Task, Window, div, prelude::*, px, rgb};
use screenroom_core::navigation::{Route, Shelf};
use screenroom_media::tmdb::{Details, Entry, Kind, Tmdb, TrendingCache};
use serde::{Deserialize, Serialize};
use tokio_util::task::AbortOnDropHandle;

use crate::{Home, android, jellyfin::MEDIA_RUNTIME};

#[derive(Deserialize)]
struct Options {
    token: String,
    language: String,
    trending: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct SavedTrending {
    movies: TrendingCache,
    language: String,
    shows_at: u64,
    shows: Vec<Entry>,
}

#[derive(Default)]
pub struct Catalog {
    movies: Vec<Entry>,
    shows: Vec<Entry>,
    refreshed: Option<Instant>,
    refresh: Option<Task<()>>,
    details_task: Option<Task<()>>,
    details: Option<Details>,
}

fn entry_id(entry: &Entry) -> String {
    format!("tmdb:{}:{}", entry.kind.path(), entry.id)
}

impl Catalog {
    pub fn shelves(&self) -> impl Iterator<Item = Shelf> + '_ {
        [
            ("trending-movies", &self.movies),
            ("trending-tv", &self.shows),
        ]
        .into_iter()
        .filter(|(_, entries)| !entries.is_empty())
        .map(|(id, entries)| Shelf {
            id: id.into(),
            items: entries.iter().map(entry_id).collect(),
            visible: true,
            show_empty_target: false,
        })
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.movies
            .iter()
            .chain(&self.shows)
            .find(|entry| entry_id(entry) == id)
    }

    pub fn close(&mut self) {
        self.details_task = None;
        self.details = None;
    }

    pub fn play(&self, id: &str) {
        if let Some((entry, imdb)) = self.entry(id).zip(
            self.details
                .as_ref()
                .and_then(|details| details.imdb_id.as_deref()),
        ) {
            android::open_stremio(entry.kind.path(), imdb);
        }
    }

    pub fn element(&self, id: &str, stremio_installed: bool) -> impl IntoElement {
        let entry = self.entry(id);
        div()
            .absolute()
            .top(px(110.0))
            .left(px(110.0))
            .right(px(110.0))
            .flex()
            .flex_col()
            .gap_3()
            .rounded_lg()
            .bg(rgb(0x232934))
            .p_6()
            .when_some(entry, |panel, entry| {
                panel
                    .child(div().text_xl().child(entry.title.clone()))
                    .when_some(entry.year, |panel, year| panel.child(year.to_string()))
                    .when_some(entry.rating, |panel, rating| {
                        panel.child(format!("TMDB rating {rating:.1} / 10"))
                    })
                    .when_some(entry.overview.clone(), |panel, overview| {
                        panel.child(overview)
                    })
            })
            .when_some(self.details.as_ref(), |panel, details| {
                panel
                    .when_some(details.runtime_minutes, |panel, minutes| {
                        let label = if details.last_episode_runtime {
                            "Last episode"
                        } else {
                            "Runtime"
                        };
                        panel.child(format!("{label} · {minutes} min"))
                    })
                    .when(!details.genres.is_empty(), |panel| {
                        panel.child(details.genres.join(" · "))
                    })
                    .when(stremio_installed && details.imdb_id.is_some(), |panel| {
                        panel.child(
                            div()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(0xffffff))
                                .p_2()
                                .child("Open in Stremio"),
                        )
                    })
            })
            .child(
                div().text_sm().child(
                    "This product uses the TMDB API but is not endorsed or certified by TMDB.",
                ),
            )
    }
}

impl Home {
    pub fn refresh_catalog(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.catalog.refresh.is_some()
            || self
                .catalog
                .refreshed
                .is_some_and(|time| time.elapsed() < Duration::from_secs(900))
        {
            return;
        }
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let (cached_tx, cached_rx) = async_channel::bounded(1);
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let options = tokio::task::spawn_blocking(|| {
                serde_json::from_str::<Options>(&android::catalog_options().ok()?).ok()
            })
            .await
            .ok()??;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            let saved = options
                .trending
                .as_deref()
                .and_then(|value| serde_json::from_str::<SavedTrending>(value).ok())
                .unwrap_or_default();
            let mut cache = saved.movies;
            let cached_movies = cache.cached_movies(&options.language, now);
            let cached_shows = if saved.language == options.language
                && now
                    .checked_sub(saved.shows_at)
                    .is_some_and(|age| age < 7 * 86400)
            {
                saved.shows
            } else {
                Vec::new()
            };
            let _ = cached_tx.try_send((cached_movies.clone(), cached_shows.clone()));
            drop(cached_tx);
            let client = Tmdb::new(&options.token, &options.language).ok()??;
            let mut shows_cache = TrendingCache::default();
            let (movies, shows) = futures_util::future::join(
                client.trending(Kind::Movie, &mut cache, now, false),
                client.trending(Kind::Tv, &mut shows_cache, now, false),
            )
            .await;
            if movies.is_ok() || shows.is_ok() {
                let snapshot = SavedTrending {
                    movies: cache,
                    language: options.language,
                    shows_at: if shows.is_ok() { now } else { saved.shows_at },
                    shows: shows.as_ref().unwrap_or(&cached_shows).clone(),
                };
                if let Ok(payload) = serde_json::to_string(&snapshot) {
                    let _ =
                        tokio::task::spawn_blocking(move || android::save_trending(&payload)).await;
                }
            }
            Some((movies.ok(), shows.ok()))
        }));
        self.catalog.refresh = Some(cx.spawn_in(window, async move |home, cx| {
            if let Ok((movies, shows)) = cached_rx.recv().await {
                let _ = home.update(cx, |home, cx| {
                    if home.catalog.movies.is_empty() {
                        home.catalog.movies = movies;
                    }
                    if home.catalog.shows.is_empty() {
                        home.catalog.shows = shows;
                    }
                    home.sync_shelves();
                    cx.notify();
                });
            }
            let outcome = request.await.ok().flatten();
            let _ = home.update(cx, |home, cx| {
                home.catalog.refresh = None;
                home.catalog.refreshed = Some(Instant::now());
                if let Some((movies, shows)) = outcome {
                    if let Some(movies) = movies {
                        home.catalog.movies = movies;
                    }
                    if let Some(shows) = shows {
                        home.catalog.shows = shows;
                    }
                    home.sync_shelves();
                }
                cx.notify();
            });
        }));
    }

    pub fn open_catalog_details(
        &mut self,
        id: String,
        entry: Entry,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.navigation.open(Route::Details(id.clone()));
        self.catalog.close();
        cx.notify();
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let request = AbortOnDropHandle::new(runtime.spawn(async move {
            let options = tokio::task::spawn_blocking(|| {
                serde_json::from_str::<Options>(&android::catalog_options().ok()?).ok()
            })
            .await
            .ok()??;
            let client = Tmdb::new(&options.token, &options.language).ok()??;
            client.details(&entry).await.ok()
        }));
        self.catalog.details_task = Some(cx.spawn_in(window, async move |home, cx| {
            let details = request.await.ok().flatten();
            let _ = home.update(cx, |home, cx| {
                if home.navigation.route() == &Route::Details(id) {
                    home.catalog.details = details;
                    home.catalog.details_task = None;
                    cx.notify();
                }
            });
        }));
    }
}

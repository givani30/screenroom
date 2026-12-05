use std::{collections::BTreeMap, io::Cursor, sync::Arc, time::Instant};

use gpui::{Context, RenderImage, Task, Window};
use image::{Frame, ImageReader, Limits};
use tokio_util::task::AbortOnDropHandle;

use crate::{Home, android, jellyfin::MEDIA_RUNTIME};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Request {
    candidates: Vec<String>,
    hero: bool,
}

impl Request {
    pub fn new(candidates: impl IntoIterator<Item = String>, hero: bool) -> Option<Self> {
        let mut unique = Vec::new();
        for candidate in candidates.into_iter().filter(|url| !url.is_empty()).take(6) {
            if !unique.contains(&candidate) {
                unique.push(candidate);
            }
        }
        (!unique.is_empty()).then_some(Self {
            candidates: unique,
            hero,
        })
    }
}

struct Cached {
    image: Option<Arc<RenderImage>>,
    updated: Instant,
}

#[derive(Default)]
pub struct MediaArtwork {
    cached: BTreeMap<Request, Cached>,
    pending: Vec<(Request, Task<()>)>,
    displayed_hero: Option<(String, Arc<RenderImage>)>,
}

impl MediaArtwork {
    pub fn image(&mut self, request: &Request) -> Option<Arc<RenderImage>> {
        let entry = self.cached.get_mut(request)?;
        if entry.image.is_some() {
            entry.updated = Instant::now();
        }
        entry.image.clone()
    }
}

impl Home {
    pub fn request_artwork(&mut self, request: Request, window: &Window, cx: &mut Context<Self>) {
        if self.media_artwork.pending.len() >= 2
            || self
                .media_artwork
                .pending
                .iter()
                .any(|(key, _)| *key == request)
            || self
                .media_artwork
                .cached
                .get(&request)
                .is_some_and(|entry| {
                    entry.image.is_some() || entry.updated.elapsed().as_secs() < 60
                })
        {
            return;
        }
        let Ok(runtime) = &*MEDIA_RUNTIME else { return };
        let request_key = request.clone();
        let candidates = request.candidates.clone();
        let hero = request.hero;
        let work = AbortOnDropHandle::new(runtime.spawn(async move {
            for uri in candidates {
                let bytes = if uri.starts_with("content://") {
                    tokio::task::spawn_blocking(move || android::load_content_artwork(&uri))
                        .await
                        .ok()
                        .flatten()
                } else {
                    screenroom_media::artwork::download(&uri).await
                };
                if let Some(bytes) = bytes
                    && let Ok(Some(image)) =
                        tokio::task::spawn_blocking(move || decode(bytes, hero)).await
                {
                    return Some(image);
                }
            }
            None
        }));
        let task = cx.spawn_in(window, async move |home, cx| {
            let image = work.await.ok().flatten();
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    let artwork = &mut home.media_artwork;
                    artwork.pending.retain(|(key, _)| *key != request);
                    let limit = if request.hero { 4 } else { 40 };
                    let entries = artwork
                        .cached
                        .iter()
                        .filter(|(key, _)| key.hero == request.hero);
                    if entries.clone().count() >= limit
                        && let Some(key) = entries
                            .min_by_key(|(_, entry)| entry.updated)
                            .map(|(key, _)| key.clone())
                        && let Some(removed) = artwork.cached.remove(&key)
                        && let Some(image) = removed.image
                    {
                        let _ = window.drop_image(image);
                    }
                    artwork.cached.insert(
                        request,
                        Cached {
                            image,
                            updated: Instant::now(),
                        },
                    );
                    cx.notify();
                });
            });
        });
        self.media_artwork.pending.push((request_key, task));
    }
}

fn decode(bytes: Vec<u8>, hero: bool) -> Option<Arc<RenderImage>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let (width, height) = if hero { (960, 540) } else { (320, 180) };
    let mut pixels = image.thumbnail(width, height).into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(
        pixels
    )])))
}

impl Home {
    pub fn artwork_request(&self, id: &str, hero: bool, cx: &Context<Self>) -> Option<Request> {
        if let Some(entry) = self.catalog.entry(id) {
            let url = if hero {
                entry.hero_artwork()
            } else {
                entry.tile_artwork()
            };
            return Request::new(url, hero);
        }
        let matched = hero.then(|| self.catalog.matched_hero(id)).flatten();
        if let Some(listing) = self.listings.get(id) {
            let alternatives = if hero {
                listing.hero_artwork.as_slice()
            } else {
                &[]
            };
            return Request::new(
                alternatives
                    .iter()
                    .cloned()
                    .chain(matched)
                    .chain(listing.artwork.clone()),
                hero,
            );
        }
        let item = self
            .jellyfin
            .read(cx)
            .items
            .iter()
            .find(|item| Some(item.item_id.as_str()) == id.strip_prefix("jellyfin:"))?;
        let alternatives = if hero {
            item.hero_artwork.as_slice()
        } else {
            &[]
        };
        Request::new(
            alternatives
                .iter()
                .map(ToString::to_string)
                .chain(matched)
                .chain(std::iter::once(item.artwork.to_string())),
            hero,
        )
    }

    pub fn prepare_artwork(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Option<Arc<RenderImage>>, BTreeMap<String, Arc<RenderImage>>) {
        use screenroom_core::navigation::Focus;
        let (focused_row, selected) = match self.navigation.focus() {
            Focus::Shelf { row, item } => (Some(row.as_str()), item.as_deref()),
            Focus::Toolbar => (None, None),
        };
        let selected = selected.map(str::to_owned);
        let hero = selected
            .as_deref()
            .and_then(|id| self.artwork_request(id, true, cx));
        let mut tiles = Vec::new();
        let row_index = self
            .shelves
            .iter()
            .position(|row| Some(row.id.as_str()) == focused_row)
            .unwrap_or(0);
        for (index, row) in self.shelves.iter().enumerate() {
            if index.abs_diff(row_index) > 2 {
                continue;
            }
            let start = selected
                .as_deref()
                .and_then(|id| row.items.iter().position(|item| item == id))
                .unwrap_or(0);
            let low = start.saturating_sub(3);
            tiles.extend(row.items.iter().skip(low).take(7).filter_map(|id| {
                self.artwork_request(id, false, cx)
                    .map(|key| (index.abs_diff(row_index), id.clone(), key))
            }));
        }
        tiles.sort_by_key(|(distance, _, _)| *distance);
        let hero_image = hero.and_then(|request| {
            let image = self.media_artwork.image(&request);
            if image.is_none() {
                self.request_artwork(request, window, cx);
            }
            image
        });
        if self.media_artwork.displayed_hero.as_ref().map(|(id, _)| id) != selected.as_ref() {
            self.media_artwork.displayed_hero = None;
        }
        if let Some((id, image)) = selected.zip(hero_image) {
            self.media_artwork.displayed_hero = Some((id, image));
        }
        let hero_image = self
            .media_artwork
            .displayed_hero
            .as_ref()
            .map(|(_, image)| image.clone());
        let tile_images = tiles
            .into_iter()
            .filter_map(|(_, id, request)| {
                let image = self.media_artwork.image(&request);
                if image.is_none() {
                    self.request_artwork(request, window, cx);
                }
                image.map(|image| (id, image))
            })
            .collect();
        (hero_image, tile_images)
    }
}

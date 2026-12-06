use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use gpui::{Context, RenderImage, Task, Window};
use image::{Frame, ImageReader, Limits};
use screenroom_media::artwork::MAX_IMAGE_BYTES;
use sha2::{Digest, Sha256};
use tokio_util::task::AbortOnDropHandle;

use crate::{Home, MEDIA_RUNTIME, android};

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
    previous_hero: Option<Arc<RenderImage>>,
}

impl MediaArtwork {
    pub fn image(&mut self, request: &Request) -> Option<Arc<RenderImage>> {
        let entry = self.cached.get_mut(request)?;
        if entry.image.is_some() {
            entry.updated = Instant::now();
        }
        entry.image.clone()
    }

    /// The hero image the current one is crossfading from, if any.
    pub fn previous_hero(&self) -> Option<Arc<RenderImage>> {
        self.previous_hero.clone()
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
            let directory = tokio::task::spawn_blocking(android::artwork_cache_dir)
                .await
                .ok()
                .flatten();
            for uri in candidates {
                if let Some(image) = load_artwork(uri, hero, directory.as_deref()).await {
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

async fn load_artwork(
    uri: String,
    hero: bool,
    directory: Option<&Path>,
) -> Option<Arc<RenderImage>> {
    let path = directory
        .map(|directory| directory.join(format!("{:x}.image", Sha256::digest(uri.as_bytes()))));
    if let Some(path) = path.clone()
        && let Ok(Some(image)) = tokio::task::spawn_blocking(move || {
            let age = SystemTime::now()
                .duration_since(fs::metadata(&path).ok()?.modified().ok()?)
                .ok()?;
            if age > Duration::from_secs(7 * 86400) {
                return None;
            }
            let mut bytes = Vec::new();
            fs::File::open(&path)
                .ok()?
                .take((MAX_IMAGE_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .ok()?;
            (bytes.len() <= MAX_IMAGE_BYTES)
                .then(|| decode(&bytes, hero))
                .flatten()
        })
        .await
    {
        return Some(image);
    }
    let bytes = if uri.starts_with("content://") {
        tokio::task::spawn_blocking(move || android::load_content_artwork(&uri))
            .await
            .ok()
            .flatten()
    } else {
        screenroom_media::artwork::download(&uri).await
    }?;
    tokio::task::spawn_blocking(move || {
        let image = decode(&bytes, hero)?;
        if let Some(path) = path {
            let _ = store_artwork(&path, &bytes);
        }
        Some(image)
    })
    .await
    .ok()
    .flatten()
}

fn store_artwork(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static CACHE_WRITES: Mutex<()> = Mutex::new(());
    let _guard = CACHE_WRITES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(directory) = path.parent() else {
        return Ok(());
    };
    fs::create_dir_all(directory)?;
    let temp = directory.join("incoming");
    fs::write(&temp, bytes)?;
    fs::rename(&temp, path)?;
    let mut entries: Vec<(PathBuf, SystemTime, u64)> = fs::read_dir(directory)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            (entry.path().extension()?.to_str()? == "image").then(|| {
                (
                    entry.path(),
                    metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    metadata.len(),
                )
            })
        })
        .collect();
    entries.sort_by_key(|(_, modified, _)| std::cmp::Reverse(*modified));
    let mut total = 0;
    for (index, (file, _, size)) in entries.into_iter().enumerate() {
        total += size;
        if total > 48 * 1024 * 1024 || index >= 80 {
            let _ = fs::remove_file(file);
        }
    }
    Ok(())
}

fn decode(bytes: &[u8], hero: bool) -> Option<Arc<RenderImage>> {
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
    pub fn artwork_request(&self, id: &str, hero: bool, _cx: &Context<Self>) -> Option<Request> {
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
        matched.and_then(|url| Request::new([url], hero))
    }

    pub fn prepare_artwork(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Option<Arc<RenderImage>>, BTreeMap<String, Arc<RenderImage>>) {
        use screenroom_core::navigation::Focus;
        let (focused_row, selected) = match self.navigation.focus() {
            Focus::Shelf { row, item } => (Some(row.as_str()), item.as_deref()),
            Focus::Toolbar | Focus::ToolbarSettings => (None, None),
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
        // Keep the previous hero visible while the next image loads, then
        // crossfade over it. An unloaded hero never falls back to the default
        // backdrop, matching the reference preview behavior.
        if let Some((id, image)) = selected.zip(hero_image) {
            if self
                .media_artwork
                .displayed_hero
                .as_ref()
                .map(|(current, _)| current)
                != Some(&id)
            {
                self.media_artwork.previous_hero = self
                    .media_artwork
                    .displayed_hero
                    .take()
                    .map(|(_, image)| image);
            }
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

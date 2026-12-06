use std::{
    collections::{BTreeMap, HashMap},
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
    candidates: Arc<[String]>,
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
            candidates: unique.into(),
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
    tile_requests: HashMap<String, Option<Request>>,
    hero_requests: HashMap<String, Option<Request>>,
    cached: BTreeMap<Request, Cached>,
    pending: Vec<(Request, Task<()>)>,
    displayed_hero: Option<Arc<RenderImage>>,
    hero_started: Option<Instant>,
    previous_hero: Option<Arc<RenderImage>>,
}

impl MediaArtwork {
    pub fn invalidate_requests(&mut self) {
        self.tile_requests.clear();
        self.hero_requests.clear();
    }

    pub fn invalidate_hero_request(&mut self, id: &str) {
        self.hero_requests.remove(id);
    }

    pub fn image(&mut self, request: &Request) -> Option<Arc<RenderImage>> {
        let entry = self.cached.get_mut(request)?;
        if entry.image.is_some() {
            entry.updated = Instant::now();
        }
        entry.image.clone()
    }

    fn clear_hero(&mut self) {
        self.displayed_hero = None;
        self.previous_hero = None;
        self.hero_started = None;
    }

    pub fn hero_transition(&mut self, reduce_motion: bool) -> (Option<Arc<RenderImage>>, f32) {
        if let Some(started) = self.hero_started {
            let progress = started.elapsed().as_secs_f32() / 0.230;
            if !reduce_motion && progress < 1.0 {
                return (self.previous_hero.clone(), progress);
            }
        }
        self.previous_hero = None;
        self.hero_started = None;
        (None, 1.0)
    }
}

impl Home {
    pub fn request_artwork(&mut self, request: Request, window: &Window, cx: &mut Context<Self>) {
        if self.media_artwork.pending.len() >= 2
            || (!request.hero && self.media_artwork.pending.iter().any(|(key, _)| !key.hero))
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
            for uri in candidates.iter() {
                if let Some(image) = load_artwork(uri.clone(), hero, directory.as_deref()).await {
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

struct DiskCacheUsage {
    directory: PathBuf,
    bytes: u64,
    files: usize,
}

fn store_artwork(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    const BYTE_LIMIT: u64 = 48 * 1024 * 1024;
    const FILE_LIMIT: usize = 80;
    static CACHE_USAGE: Mutex<Option<DiskCacheUsage>> = Mutex::new(None);
    let mut usage = CACHE_USAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(directory) = path.parent() else {
        return Ok(());
    };
    fs::create_dir_all(directory)?;
    let temp = directory.join("incoming");
    fs::write(&temp, bytes)?;
    fs::rename(&temp, path)?;
    if let Some(known) = usage.as_mut().filter(|known| known.directory == directory) {
        // Counting a replacement as a new entry only brings the next trim forward.
        known.bytes += bytes.len() as u64;
        known.files += 1;
        if known.bytes <= BYTE_LIMIT && known.files <= FILE_LIMIT {
            return Ok(());
        }
    }

    let mut entries: Vec<(PathBuf, SystemTime, u64)> = fs::read_dir(directory)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            if path.extension()?.to_str()? != "image" {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            Some((
                path,
                metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                metadata.len(),
            ))
        })
        .collect();
    let mut kept = DiskCacheUsage {
        directory: directory.to_owned(),
        bytes: entries.iter().map(|(_, _, size)| size).sum(),
        files: entries.len(),
    };
    if kept.bytes > BYTE_LIMIT || kept.files > FILE_LIMIT {
        // Free headroom in one sweep so a full cache can absorb subsequent writes.
        entries.sort_by_key(|(_, modified, _)| *modified);
        for (file, _, size) in entries {
            if kept.bytes <= BYTE_LIMIT - MAX_IMAGE_BYTES as u64 && kept.files <= FILE_LIMIT - 8 {
                break;
            }
            if fs::remove_file(file).is_ok() {
                kept.bytes -= size;
                kept.files -= 1;
            }
        }
    }
    *usage = Some(kept);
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
    fn resolve_artwork_request(&self, id: &str, hero: bool) -> Option<Request> {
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

    fn artwork_request(&mut self, id: &str, hero: bool) -> Option<Request> {
        let cached = if hero {
            &self.media_artwork.hero_requests
        } else {
            &self.media_artwork.tile_requests
        };
        if let Some(request) = cached.get(id) {
            return request.clone();
        }
        let request = self.resolve_artwork_request(id, hero);
        let cached = if hero {
            &mut self.media_artwork.hero_requests
        } else {
            &mut self.media_artwork.tile_requests
        };
        cached.insert(id.to_owned(), request.clone());
        request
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
        let mut tile_ids = Vec::new();
        let row_index = self
            .shelves
            .iter()
            .position(|row| Some(row.id.as_str()) == focused_row)
            .unwrap_or(0);
        for (index, row) in self.shelves.iter().enumerate() {
            if index.abs_diff(row_index) > 2 {
                continue;
            }
            let (_, visible) = self.shelf_card_window(row, window);
            let start = visible.start.min(row.items.len());
            let end = visible.end.min(row.items.len());
            tile_ids.extend(row.items[start..end].iter().map(|id| {
                let distance = index.abs_diff(row_index);
                let focused = distance == 0 && Some(id.as_str()) == selected.as_deref();
                ((!focused, distance), id.clone())
            }));
        }
        tile_ids.sort_by_key(|(distance, _)| *distance);
        let hero = selected
            .as_deref()
            .and_then(|id| self.artwork_request(id, true));
        self.media_artwork
            .pending
            .retain(|(request, _)| !request.hero || Some(request) == hero.as_ref());
        if let Some(request) = hero {
            if let Some(image) = self.media_artwork.image(&request) {
                let artwork = &mut self.media_artwork;
                if artwork.displayed_hero.as_ref().map(|current| current.id) != Some(image.id) {
                    artwork.previous_hero = artwork.displayed_hero.replace(image);
                    artwork.hero_started = Some(Instant::now());
                }
            } else {
                if self.media_artwork.cached.contains_key(&request) {
                    self.media_artwork.clear_hero();
                }
                self.request_artwork(request, window, cx);
            }
        } else {
            self.media_artwork.clear_hero();
        }
        let hero_image = self.media_artwork.displayed_hero.clone();
        let tile_images = tile_ids
            .into_iter()
            .filter_map(|(_, id)| {
                let request = self.artwork_request(&id, false)?;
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

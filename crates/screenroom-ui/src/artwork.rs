use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use gpui::{Context, RenderImage, Task, Window};
use image::{Frame, ImageReader, Limits};
use screenroom_core::color::{AmbientPalette, extract_ambient_bgra};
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
    palette: Option<AmbientPalette>,
    updated: Instant,
}

#[derive(Default)]
pub struct MediaArtwork {
    tile_requests: HashMap<String, Option<Request>>,
    hero_requests: HashMap<String, Option<Request>>,
    cached: BTreeMap<Request, Cached>,
    pending: Vec<(Request, Task<()>)>,
    selected_hero: Option<Request>,
    displayed_hero: Option<Arc<RenderImage>>,
    displayed_hero_palette: Option<AmbientPalette>,
    cache_generation: u64,
    visible_tiles_key: Option<(u64, usize, Vec<(usize, std::ops::Range<usize>)>)>,
    pub(crate) visible_tiles: BTreeMap<String, Arc<RenderImage>>,
}

impl MediaArtwork {
    pub fn invalidate_requests(&mut self) {
        self.tile_requests.clear();
        self.hero_requests.clear();
        self.cache_generation = self.cache_generation.wrapping_add(1);
    }

    pub fn invalidate_listing_requests(&mut self, id: &str) {
        self.tile_requests.remove(id);
        self.hero_requests.remove(id);
        self.cache_generation = self.cache_generation.wrapping_add(1);
    }

    pub fn image(&mut self, request: &Request) -> Option<Arc<RenderImage>> {
        let entry = self.cached.get_mut(request)?;
        if entry.image.is_some() {
            entry.updated = Instant::now();
        }
        entry.image.clone()
    }

    /// Read-only cache lookup for render paths that hold other borrows and
    /// cannot refresh the recency timestamp.
    pub fn peek_image(&self, request: &Request) -> Option<Arc<RenderImage>> {
        self.cached.get(request)?.image.clone()
    }

    /// Whether a request (successful or failed) is already cached, so
    /// render-time prefetch passes don't re-queue it.
    pub fn contains(&self, request: &Request) -> bool {
        self.cached.contains_key(request)
    }

    pub fn image_with_palette(
        &mut self,
        request: &Request,
    ) -> Option<(Arc<RenderImage>, Option<AmbientPalette>)> {
        let entry = self.cached.get_mut(request)?;
        if entry.image.is_some() {
            entry.updated = Instant::now();
        }
        entry.image.clone().map(|image| (image, entry.palette))
    }

    pub fn displayed_hero_palette(&self) -> Option<AmbientPalette> {
        self.displayed_hero_palette
    }
}

impl Home {
    pub fn request_artwork(&mut self, request: Request, window: &Window, cx: &mut Context<Self>) {
        self.load_artwork_request(request, false, window, cx);
    }

    fn load_artwork_request(
        &mut self,
        request: Request,
        prefetch: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let hero_pending = self
            .android
            .media_artwork
            .pending
            .iter()
            .filter(|(key, _)| key.hero)
            .count();
        let tile_pending = self.android.media_artwork.pending.len() - hero_pending;
        if (request.hero && hero_pending >= 1)
            || (!request.hero && tile_pending >= 3)
            || self
                .android
                .media_artwork
                .pending
                .iter()
                .any(|(key, _)| *key == request)
            || self
                .android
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
            let directory = android::artwork_cache_dir();
            for uri in candidates.iter() {
                if let Some(image) = load_artwork(uri.clone(), hero, directory.as_deref()).await {
                    return Some(image);
                }
            }
            None
        }));
        let task = cx.spawn_in(window, async move |home, cx| {
            let decoded = work.await.ok().flatten();
            let (image, palette) = match decoded {
                Some((image, palette)) => (Some(image), palette),
                None => (None, None),
            };
            let _ = cx.update(|window, cx| {
                let _ = home.update(cx, |home, cx| {
                    let artwork = &mut home.android.media_artwork;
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
                    let visible = !prefetch || artwork.selected_hero.as_ref() == Some(&request);
                    artwork.cached.insert(
                        request,
                        Cached {
                            image,
                            palette,
                            updated: Instant::now(),
                        },
                    );
                    artwork.cache_generation = artwork.cache_generation.wrapping_add(1);
                    if visible {
                        cx.notify();
                    }
                });
            });
        });
        self.android.media_artwork.pending.push((request_key, task));
    }
}

async fn load_artwork(
    uri: String,
    hero: bool,
    directory: Option<&Path>,
) -> Option<(Arc<RenderImage>, Option<AmbientPalette>)> {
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
    entries: HashMap<PathBuf, u64>,
}

static CACHE_USAGE: Mutex<Option<DiskCacheUsage>> = Mutex::new(None);

pub(crate) fn reset_disk_cache_usage() {
    *CACHE_USAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

fn store_artwork(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    const BYTE_LIMIT: u64 = 48 * 1024 * 1024;
    const FILE_LIMIT: usize = 80;
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let Some(directory) = path.parent() else {
        return Ok(());
    };
    fs::create_dir_all(directory)?;
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    let (temp, mut file) = loop {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp = directory.join(format!("{filename}.{counter}.tmp"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    use std::io::Write;
    if let Err(error) = file.write_all(bytes) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    drop(file);
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }

    let mut usage = CACHE_USAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = usage.as_mut().filter(|known| known.directory == directory) {
        let size = bytes.len() as u64;
        known.bytes = known.bytes.saturating_sub(
            known
                .entries
                .insert(path.to_owned(), size)
                .unwrap_or_default(),
        ) + size;
        known.files = known.entries.len();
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
        entries: entries
            .iter()
            .map(|(path, _, size)| (path.clone(), *size))
            .collect(),
    };
    if kept.bytes > BYTE_LIMIT || kept.files > FILE_LIMIT {
        // Free headroom in one sweep so a full cache can absorb subsequent writes.
        entries.sort_by_key(|(_, modified, _)| *modified);
        for (file, _, size) in entries {
            if kept.bytes <= BYTE_LIMIT - MAX_IMAGE_BYTES as u64 && kept.files <= FILE_LIMIT - 8 {
                break;
            }
            if fs::remove_file(&file).is_ok() {
                kept.bytes -= size;
                kept.files -= 1;
                kept.entries.remove(&file);
            }
        }
    }
    *usage = Some(kept);
    Ok(())
}

/// Swaps an RGBA8 image's channels into BGRA order in place, the layout GPUI's
/// software path and `extract_ambient_bgra` expect.
pub(crate) fn swap_bgra(pixels: &mut image::RgbaImage) {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
}

/// Wraps a single-frame image as a GPUI [`RenderImage`].
pub(crate) fn render_image(pixels: image::RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(pixels)]))
}

fn decode(bytes: &[u8], hero: bool) -> Option<(Arc<RenderImage>, Option<AmbientPalette>)> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let mut pixels = if hero {
        image.thumbnail(960, 540).into_rgba8()
    } else {
        crate::tile_bake::center_crop_media_tile(&image)
    };
    swap_bgra(&mut pixels);
    let palette = if hero {
        let (width, height) = pixels.dimensions();
        Some(extract_ambient_bgra(pixels.as_raw(), width, height))
    } else {
        let (width, height) = pixels.dimensions();
        crate::tile_bake::bake_media_tile_bgra(pixels.as_mut(), width, height);
        None
    };
    Some((render_image(pixels), palette))
}

pub fn decode_earth(bytes: &[u8]) -> Option<(Arc<RenderImage>, AmbientPalette)> {
    let image = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let mut pixels = image.thumbnail(960, 640).into_rgba8();
    swap_bgra(&mut pixels);
    let (width, height) = pixels.dimensions();
    let palette = extract_ambient_bgra(pixels.as_raw(), width, height);
    Some((render_image(pixels), palette))
}

impl Home {
    fn publisher_artwork(
        listing: &screenroom_core::tv_listings::Listing,
        hero: bool,
    ) -> impl Iterator<Item = String> + '_ {
        (hero || !listing.is_youtube_like())
            .then_some(listing.hero_artwork.as_slice())
            .into_iter()
            .flatten()
            .cloned()
            .chain(listing.artwork.clone())
    }

    fn resolve_artwork_request(&self, id: &str, hero: bool) -> Option<Request> {
        if let Some(entry) = self.catalog.entry(id) {
            let url = if hero {
                entry.hero_artwork()
            } else {
                entry.tile_artwork()
            };
            return Request::new(url, hero);
        }
        if let Some(item) = self.watchlist_item_by_id(id) {
            return match item {
                screenroom_core::library::WatchlistItem::Tmdb { .. } => Request::new(
                    if hero {
                        screenroom_media::tmdb::watchlist_hero_artwork(item)
                    } else {
                        screenroom_media::tmdb::watchlist_tile_artwork(item)
                    },
                    hero,
                ),
                screenroom_core::library::WatchlistItem::Channel {
                    artwork,
                    hero_artwork,
                    ..
                } => {
                    if hero {
                        Request::new(hero_artwork.iter().cloned().chain(artwork.clone()), true)
                    } else {
                        Request::new(
                            artwork
                                .clone()
                                .into_iter()
                                .chain(hero_artwork.iter().cloned()),
                            false,
                        )
                    }
                }
            };
        }
        let listing = self.listings.entries.get(id)?;
        let matched = self.catalog.matched_artwork(id);
        if hero {
            let hero_url = matched.and_then(|entry| entry.hero_artwork());
            return Request::new(
                hero_url
                    .into_iter()
                    .chain(Self::publisher_artwork(listing, true)),
                true,
            );
        }
        let card_match = matched.and_then(|entry| entry.card_tile_artwork());
        let fallback_match = matched.and_then(|entry| entry.tile_artwork());
        Request::new(
            card_match
                .into_iter()
                .chain(Self::publisher_artwork(listing, false))
                .chain(fallback_match),
            false,
        )
    }

    fn artwork_request(&mut self, id: &str, hero: bool) -> Option<Request> {
        let cached = if hero {
            &self.android.media_artwork.hero_requests
        } else {
            &self.android.media_artwork.tile_requests
        };
        if let Some(request) = cached.get(id) {
            return request.clone();
        }
        let request = self.resolve_artwork_request(id, hero);
        let cached = if hero {
            &mut self.android.media_artwork.hero_requests
        } else {
            &mut self.android.media_artwork.tile_requests
        };
        cached.insert(id.to_owned(), request.clone());
        request
    }

    pub fn prepare_artwork(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        use screenroom_core::navigation::Focus;
        let (focused_row, selected) = match self.navigation.focus() {
            Focus::Shelf { row, item } => (Some(row.as_str()), item.as_deref()),
            Focus::ToolbarSearch | Focus::Toolbar | Focus::ToolbarSettings => (None, None),
        };
        let selected = selected.map(str::to_owned);
        let row_index = self
            .shelves
            .items
            .iter()
            .position(|row| Some(row.id.as_str()) == focused_row)
            .unwrap_or(0);
        let mut window_ranges = Vec::new();
        for (index, row) in self.shelves.items.iter().enumerate() {
            if index.abs_diff(row_index) > 2 {
                continue;
            }
            let (_, visible) = Self::shelf_card_window(
                self.is_favorites_row(&row.id),
                self.shelves.horizontal_scroll.get(&row.id),
                window,
            );
            let start = visible.start.min(row.items.len());
            let end = visible.end.min(row.items.len());
            window_ranges.push((index, start..end));
        }
        let awaiting_match = selected
            .as_deref()
            .and_then(|id| self.listings.entries.get(id))
            .is_some_and(|listing| self.catalog.awaiting_hero_match(listing));
        let hero = selected
            .as_deref()
            .filter(|_| !awaiting_match)
            .and_then(|id| self.artwork_request(id, true));
        self.android.media_artwork.selected_hero = hero.clone();
        let next_hero = hero
            .as_ref()
            .filter(|request| {
                self.android
                    .media_artwork
                    .cached
                    .get(*request)
                    .is_some_and(|entry| entry.image.is_some())
            })
            .and_then(|_| {
                let selected = selected.as_deref()?;
                let row = self.shelves.items.get(row_index)?;
                let index = row.items.iter().position(|id| id == selected)?;
                let next = row
                    .items
                    .get(index + 1)
                    .or_else(|| index.checked_sub(1).and_then(|index| row.items.get(index)))?;
                Some(next.clone())
            })
            .and_then(|id| self.artwork_request(&id, true));
        self.android.media_artwork.pending.retain(|(request, _)| {
            !request.hero || Some(request) == hero.as_ref() || Some(request) == next_hero.as_ref()
        });
        if let Some(request) = hero {
            if let Some((image, palette)) = self.android.media_artwork.image_with_palette(&request)
            {
                self.android.media_artwork.displayed_hero = Some(image);
                self.android.media_artwork.displayed_hero_palette = palette;
            } else {
                if self.android.media_artwork.cached.contains_key(&request) {
                    self.android.media_artwork.displayed_hero = None;
                    self.android.media_artwork.displayed_hero_palette = None;
                }
                self.request_artwork(request, window, cx);
            }
        } else if !awaiting_match {
            self.android.media_artwork.displayed_hero = None;
            self.android.media_artwork.displayed_hero_palette = None;
        }
        let hero_image = self.android.media_artwork.displayed_hero.clone();

        let generation = self.android.media_artwork.cache_generation;
        let cache_hit = self
            .android
            .media_artwork
            .visible_tiles_key
            .as_ref()
            .is_some_and(|(cached_gen, cached_row, ranges)| {
                *cached_gen == generation && *cached_row == row_index && *ranges == window_ranges
            });
        if !cache_hit {
            let mut tile_ids = Vec::new();
            for &(index, ref range) in &window_ranges {
                let Some(row) = self.shelves.items.get(index) else {
                    continue;
                };
                let distance = index.abs_diff(row_index);
                tile_ids.extend(row.items[range.clone()].iter().map(|id| {
                    let focused = distance == 0 && Some(id.as_str()) == selected.as_deref();
                    ((!focused, distance), id.clone())
                }));
            }
            tile_ids.sort_by_key(|(distance, _)| *distance);
            let tile_images = tile_ids
                .into_iter()
                .filter_map(|(_, id)| {
                    let request = self.artwork_request(&id, false)?;
                    let image = self.android.media_artwork.image(&request);
                    if image.is_none() {
                        self.request_artwork(request, window, cx);
                    }
                    let image = image.or_else(|| {
                        self.catalog.matched_artwork(&id)?;
                        let listing = self.listings.entries.get(&id)?;
                        let fallback =
                            Request::new(Self::publisher_artwork(listing, false), false)?;
                        self.android.media_artwork.image(&fallback)
                    });
                    image.map(|image| (id, image))
                })
                .collect();
            self.android.media_artwork.visible_tiles = tile_images;
            self.android.media_artwork.visible_tiles_key =
                Some((generation, row_index, window_ranges));
        }

        if let Some(request) = next_hero {
            self.load_artwork_request(request, true, window, cx);
        }
        hero_image
    }
}

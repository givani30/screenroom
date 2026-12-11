use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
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
use screenroom_core::cache_policy::{
    CacheFileEntry, disk_filename, enforce_dir_limit, max_files_for_bytes, plan_eviction,
};
use screenroom_core::color::{AmbientPalette, extract_ambient_bgra};
use screenroom_media::artwork::MAX_IMAGE_BYTES;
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
    /// Disk file names backing the currently visible tiles, rebuilt whenever
    /// the visible tile window changes; published with the hero's keys by
    /// `prepare_artwork`.
    pub(crate) protected_tiles: BTreeSet<String>,
}

/// Disk file names (see [`disk_filename`]) backing what is on screen right
/// now — the candidates of the displayed hero and the visible tiles —
/// published by
/// `prepare_artwork` on every Home render and read at eviction time. A global
/// because a fetch's store sweep runs on a background thread and must see the
/// protection set as of *then*, not as of when the fetch was queued.
static PROTECTED: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);

pub(crate) fn publish_protected(names: BTreeSet<String>) {
    *PROTECTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(names);
}

fn protected_names() -> BTreeSet<String> {
    PROTECTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

/// The cache bound a single artwork fetch is stored under.
#[derive(Clone, Copy, Default)]
pub(crate) struct DiskCacheLimits {
    pub(crate) max_bytes: u64,
    pub(crate) max_files: usize,
}

impl Request {
    /// Every disk file name this request could have written, for protection.
    /// Built with the shared [`disk_filename`] helper so protected names match
    /// the `CacheFileEntry` names `plan_eviction` reads from the directory.
    fn disk_keys(&self) -> impl Iterator<Item = String> + '_ {
        self.candidates.iter().map(|uri| disk_filename(uri))
    }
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
        let limits = DiskCacheLimits {
            max_bytes: self.preferences.media_cache_max_bytes,
            max_files: max_files_for_bytes(self.preferences.media_cache_max_bytes),
        };
        let work = AbortOnDropHandle::new(runtime.spawn(async move {
            let directory = android::artwork_cache_dir();
            for uri in candidates.iter() {
                if let Some(image) =
                    load_artwork(uri.clone(), hero, directory.as_deref(), limits).await
                {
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
    limits: DiskCacheLimits,
) -> Option<(Arc<RenderImage>, Option<AmbientPalette>)> {
    let path = directory.map(|directory| directory.join(disk_filename(&uri)));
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
            let image = (bytes.len() <= MAX_IMAGE_BYTES)
                .then(|| decode(&bytes, hero))
                .flatten()?;
            // Disk-cache hit: refresh the file mtime so `enforce_dir_limit`
            // ranks this artwork as most recently used. Without the touch,
            // eviction degrades to FIFO by write time and keeps re-fetching
            // periodically re-watched artwork.
            touch_file_mtime(&path);
            Some(image)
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
            let _ = store_artwork(&path, &bytes, limits);
        }
        Some(image)
    })
    .await
    .ok()
    .flatten()
}

/// Best-effort mtime refresh for a disk-cache hit: best-effort by design,
/// since a failed touch only degrades eviction back to FIFO ordering.
fn touch_file_mtime(path: &Path) {
    use std::fs::FileTimes;
    let _ = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .and_then(|file| file.set_times(FileTimes::new().set_modified(SystemTime::now())));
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
    *PROTECTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Enforces the configured bound on the artwork cache directory: trims a
/// preexisting cache down to its limit — including anything an older build
/// wrote over the current one — and evicts stale `.tmp` leftovers from
/// interrupted stores. Artwork currently displayed (published by
/// `prepare_artwork`) is never evicted, even when that leaves the cache over
/// its bound. Runs at startup and whenever the Settings cache-limit cycler
/// shrinks the limit. Returns the number of files removed.
pub(crate) fn enforce_artwork_cache(
    directory: Option<std::path::PathBuf>,
    max_bytes: u64,
    max_files: usize,
) -> usize {
    let Some(directory) = directory else {
        return 0;
    };
    let protected = protected_names();
    let Ok((removed, _)) = enforce_dir_limit(&directory, max_bytes, max_files, &protected, 0)
    else {
        return 0;
    };
    if removed > 0 {
        // The incremental usage snapshot no longer matches the directory; the
        // next store re-lists it. The protection set is kept: what is on
        // screen must stay protected until the next render republishes it.
        *CACHE_USAGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
    removed
}

/// Headroom kept free when the cache sweeps, so a full cache can still absorb
/// the next hero-sized write. Mirrors the historical free-space behavior.
const SWEEP_HEADROOM_BYTES: u64 = MAX_IMAGE_BYTES as u64;

/// Files evicted in one sweep beyond the byte accounting, so a burst of
/// stores cannot ping-pong the directory listing.
const SWEEP_HEADROOM_FILES: usize = 8;

fn store_artwork(path: &Path, bytes: &[u8], limits: DiskCacheLimits) -> std::io::Result<()> {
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
        if known.bytes <= limits.max_bytes && known.files <= limits.max_files {
            return Ok(());
        }
    }

    // Over a bound: sweep with the shared core policy. Files backing the
    // currently displayed hero/tiles are never evicted, even when that leaves
    // the cache over its bound; the file just stored is protected too.
    let mut protected = protected_names();
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        protected.insert(name.to_owned());
    }
    let entries: Vec<CacheFileEntry> = fs::read_dir(directory)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            Some(CacheFileEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                size: metadata.len(),
                last_modified: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map_or(0, |age| age.as_secs()),
            })
        })
        .collect();
    let (plan, _, _) = plan_eviction(
        &entries,
        limits.max_bytes,
        limits.max_files,
        &protected,
        SWEEP_HEADROOM_BYTES,
        SWEEP_HEADROOM_FILES,
    );
    let evicted: BTreeSet<&str> = plan.iter().map(|name| name.as_str()).collect();
    for name in &plan {
        let _ = fs::remove_file(directory.join(name));
    }

    let kept = DiskCacheUsage {
        directory: directory.to_owned(),
        bytes: entries
            .iter()
            .filter(|entry| !evicted.contains(entry.name.as_str()))
            .map(|entry| entry.size)
            .sum(),
        files: entries.len() - evicted.len(),
        entries: entries
            .iter()
            .filter(|entry| !evicted.contains(entry.name.as_str()))
            .map(|entry| (directory.join(&entry.name), entry.size))
            .collect(),
    };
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
        // Publish what is on screen before any fetch can store-and-sweep, so
        // eviction can never delete artwork backing the displayed hero or
        // tiles. Assembled after the tile pass below, so the very first frame
        // publishes the current visible tiles instead of a stale set.
        let hero_keys: BTreeSet<String> = hero
            .as_ref()
            .map(|request| request.disk_keys().collect())
            .unwrap_or_default();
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
            let mut tile_protected = BTreeSet::new();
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
                    tile_protected.extend(request.disk_keys());
                    let image = self.android.media_artwork.image(&request);
                    if image.is_none() {
                        self.request_artwork(request, window, cx);
                    }
                    let image = image.or_else(|| {
                        self.catalog.matched_artwork(&id)?;
                        let listing = self.listings.entries.get(&id)?;
                        let fallback =
                            Request::new(Self::publisher_artwork(listing, false), false)?;
                        let image = self.android.media_artwork.image(&fallback);
                        if image.is_some() {
                            tile_protected.extend(fallback.disk_keys());
                        }
                        image
                    });
                    image.map(|image| (id, image))
                })
                .collect();
            self.android.media_artwork.visible_tiles = tile_images;
            self.android.media_artwork.protected_tiles = tile_protected;
            self.android.media_artwork.visible_tiles_key =
                Some((generation, row_index, window_ranges));
        }

        if let Some(request) = next_hero {
            self.load_artwork_request(request, true, window, cx);
        }
        let mut protected = BTreeSet::new();
        protected.extend(hero_keys);
        protected.extend(self.android.media_artwork.protected_tiles.iter().cloned());
        publish_protected(protected);
        hero_image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The write path stores under `disk_filename`, which carries a `.image`
    /// suffix; `plan_eviction` matches protection against the names of
    /// `CacheFileEntry` values read from `fs::read_dir`, i.e. with suffix.
    /// Every protected key published from a `Request` must therefore format-
    /// match a stored entry name, or eviction would be free to delete files
    /// backing visible artwork.
    #[test]
    fn protected_disk_keys_format_match_cache_entry_names() {
        let uris = [
            "https://example.com/hero.jpg",
            "content://media/external/images/42",
        ];
        let request =
            Request::new(uris.iter().map(|uri| uri.to_string()), true).expect("non-empty");

        // Names the store path writes, and the entries a sweep reads back
        // from the directory via `entry.file_name()`.
        let entries: Vec<CacheFileEntry> = uris
            .iter()
            .map(|uri| CacheFileEntry {
                name: disk_filename(uri),
                size: 1,
                last_modified: 0,
            })
            .collect();
        assert!(entries.iter().all(|entry| entry.name.ends_with(".image")));
        assert!(entries.iter().all(|entry| {
            entry
                .name
                .trim_end_matches(".image")
                .chars()
                .all(|c| c.is_ascii_hexdigit())
        }));

        let protected: BTreeSet<String> = request.disk_keys().collect();
        assert_eq!(protected.len(), uris.len());
        // Every protected key is exactly a stored entry name.
        for key in &protected {
            assert!(
                entries.iter().any(|entry| &entry.name == key),
                "protected key {key:?} matches no stored cache entry name"
            );
        }
        // Conversely, every written file is protected by its request.
        for entry in &entries {
            assert!(
                protected.contains(&entry.name),
                "stored file {:?} is not protected",
                entry.name
            );
        }
    }
}

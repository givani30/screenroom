//! TMDB caches: the match cache (title lookups), the row cache (disk-backed
//! discovery rows), and the in-process digital-offer availability cache.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Write as _,
    path::Path,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use screenroom_core::rows::TmdbRowSpec;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::model::{Entry, Query};

pub(super) const MATCH_TTL: u64 = 30 * 24 * 60 * 60;
pub(super) const MISS_TTL: u64 = 6 * 60 * 60;
pub const ROW_CACHE_TTL: u64 = 6 * 60 * 60;
pub const ROW_STALE_TTL: u64 = 7 * 24 * 60 * 60;
/// Hard bound on the row-cache directory. Row files are small and the count
/// is bounded by the active TMDB rows, but a TV box runs for months and rows
/// get edited/deleted over time, so writes evict the oldest rows once the
/// directory exceeds this bound (see `screenroom_core::cache_policy`).
pub const ROW_CACHE_MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn normalize(title: &str) -> String {
    title
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

pub(super) const DIGITAL_OFFER_TTL: Duration = Duration::from_secs(6 * 60 * 60);
pub(super) const DIGITAL_OFFER_CAP: usize = 1024;

#[derive(Default)]
pub(super) struct DigitalOfferCache {
    entries: HashMap<u64, (Instant, bool)>,
}

impl DigitalOfferCache {
    pub(super) fn get_at(&mut self, movie_id: u64, now: Instant) -> Option<bool> {
        let &(recorded_at, available) = self.entries.get(&movie_id)?;
        if now.saturating_duration_since(recorded_at) < DIGITAL_OFFER_TTL {
            Some(available)
        } else {
            self.entries.remove(&movie_id);
            None
        }
    }

    pub(super) fn insert_at(&mut self, movie_id: u64, available: bool, now: Instant, cap: usize) {
        self.entries.retain(|_, (recorded_at, _)| {
            now.saturating_duration_since(*recorded_at) < DIGITAL_OFFER_TTL
        });
        if self.entries.len() >= cap
            && !self.entries.contains_key(&movie_id)
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (recorded_at, _))| *recorded_at)
                .map(|(id, _)| *id)
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(movie_id, (now, available));
    }
}

pub(super) static DIGITAL_OFFER_CACHE: LazyLock<Mutex<DigitalOfferCache>> =
    LazyLock::new(|| Mutex::new(DigitalOfferCache::default()));

pub fn row_cache_key(spec: &TmdbRowSpec, default_language: &str) -> String {
    let clean = spec.sanitized();
    let lang = clean
        .language
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_language);
    let payload = serde_json::json!(["v2", &clean, lang]).to_string();
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in payload.as_bytes() {
        hash ^= u128::from(*byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    format!("{hash:032x}")
}

#[derive(Deserialize, Serialize)]
pub struct CachedRow {
    pub fetched_at: u64,
    pub language: String,
    pub entries: Vec<Entry>,
}

pub struct RowCache;

impl RowCache {
    pub fn read(dir: &Path, key: &str, now: u64) -> Option<(Vec<Entry>, bool)> {
        let path = dir.join(format!("{key}.json"));
        let raw = fs::read_to_string(path).ok()?;
        let cached: CachedRow = serde_json::from_str(&raw).ok()?;
        let age = now.checked_sub(cached.fetched_at)?;
        if age >= ROW_STALE_TTL {
            return None;
        }
        let is_fresh = age < ROW_CACHE_TTL;
        Some((cached.entries, is_fresh))
    }

    pub fn write(
        dir: &Path,
        key: &str,
        language: &str,
        entries: &[Entry],
        now: u64,
    ) -> std::io::Result<()> {
        static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(dir)?;
        let payload = serde_json::to_string(&CachedRow {
            fetched_at: now,
            language: language.to_owned(),
            entries: entries.to_vec(),
        })
        .map_err(std::io::Error::other)?;
        let path = dir.join(format!("{key}.json"));
        let (temp, mut file) = loop {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let temp = dir.join(format!("{key}.{id}.tmp"));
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
        if let Err(error) = file.write_all(payload.as_bytes()) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        drop(file);
        if let Err(error) = fs::rename(&temp, &path) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        // Enforce the documented directory bound after every store; row
        // writes are rare (6 h TTL, page 1 only), so a full listing per write
        // is cheap and keeps the cache honest across months of edits.
        let _ = screenroom_core::cache_policy::enforce_dir_limit(
            dir,
            ROW_CACHE_MAX_BYTES,
            usize::MAX,
            &std::collections::BTreeSet::new(),
            0,
        );
        Ok(())
    }

    pub fn prune_orphans(dir: &Path, active_keys: &HashSet<String>) -> std::io::Result<usize> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Ok(0);
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !active_keys.contains(stem) && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[derive(Default, Deserialize, Serialize)]
pub struct MatchCache {
    pub(super) records: BTreeMap<String, MatchRecord>,
    #[serde(skip)]
    revision: u64,
}

impl MatchCache {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn cached_entry(&self, query: &Query<'_>, language: &str, now: u64) -> Option<&Entry> {
        self.records
            .get(&query.cache_key(&normalize(query.title), language))
            .filter(|record| now < record.until)?
            .entry
            .as_ref()
    }

    pub fn lookup(&self, query: &Query<'_>, language: &str, now: u64) -> Option<Option<Entry>> {
        let key = query.cache_key(&normalize(query.title), language);
        self.records
            .get(&key)
            .filter(|record| now < record.until)
            .map(|record| record.entry.clone())
    }

    pub fn record(&mut self, query: &Query<'_>, language: &str, now: u64, entry: Option<Entry>) {
        let key = query.cache_key(&normalize(query.title), language);
        self.revision += 1;
        self.records.retain(|_, record| record.until > now);
        let ttl = if entry.is_some() { MATCH_TTL } else { MISS_TTL };
        self.records.insert(
            key,
            MatchRecord {
                until: now.saturating_add(ttl),
                entry,
            },
        );
        let mut keys: Vec<_> = self
            .records
            .iter()
            .map(|(key, value)| (key.clone(), value.until))
            .collect();
        keys.sort_by_key(|(_, until)| std::cmp::Reverse(*until));
        for (key, _) in keys.into_iter().skip(256) {
            self.records.remove(&key);
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct MatchRecord {
    pub(super) until: u64,
    pub(super) entry: Option<Entry>,
}

//! Disk cache policy shared by every platform: LRU eviction planning for the
//! artwork cache and the TMDB row cache, plus the user-facing cache-limit
//! table for Settings > Home & System.
//!
//! The selection logic here is pure (no filesystem access) except for
//! [`enforce_dir_limit`], which is thin std-only I/O glue so both
//! `screenroom-ui` (artwork) and `screenroom-media` (row cache) share one
//! enforced bound. Nothing in this module touches GPUI, JNI or Android APIs.

use std::collections::BTreeSet;
use std::path::Path;

use sha2::{Digest, Sha256};

/// Default bound for the artwork disk cache (`rust-artwork-v1`), matching the
/// historical hardcoded limit before it became configurable.
pub const DEFAULT_MEDIA_CACHE_MAX_BYTES: u64 = 48 * 1024 * 1024;

/// The smallest limit the Settings cycler offers; anything below this cannot
/// hold a single hero image comfortably.
pub const MIN_MEDIA_CACHE_MAX_BYTES: u64 = 32 * 1024 * 1024;

/// The largest limit the Settings cycler offers.
pub const MAX_MEDIA_CACHE_MAX_BYTES: u64 = 384 * 1024 * 1024;

/// Byte limits the Settings cycler cycles through, ascending, in bytes.
pub const MEDIA_CACHE_LIMITS: [u64; 5] = [
    32 * 1024 * 1024,
    48 * 1024 * 1024,
    96 * 1024 * 1024,
    192 * 1024 * 1024,
    384 * 1024 * 1024,
];

/// Hard cap on the number of artwork files regardless of the byte limit, so a
/// limit change never explodes the inode count on flash storage.
pub const MEDIA_CACHE_MAX_FILES: usize = 80;

/// User-selectable cache limit: steps from `current` by `delta` positions
/// through [`MEDIA_CACHE_LIMITS`], clamped at the edges. Unknown stored values
/// (older builds, hand-edited prefs) snap to the nearest offered limit.
pub fn step_media_cache_limit(current: u64, delta: i32) -> u64 {
    let position = MEDIA_CACHE_LIMITS
        .iter()
        .enumerate()
        .min_by_key(|(_, limit)| limit.abs_diff(current))
        .map_or(0, |(index, _)| index);
    let next = position as i64 + i64::from(delta);
    let index = next.clamp(0, MEDIA_CACHE_LIMITS.len() as i64 - 1) as usize;
    MEDIA_CACHE_LIMITS[index]
}

/// Clamps an arbitrary stored limit into the supported range.
pub fn clamp_media_cache_limit(value: u64) -> u64 {
    value.clamp(MIN_MEDIA_CACHE_MAX_BYTES, MAX_MEDIA_CACHE_MAX_BYTES)
}

/// Hex SHA-256 of a source URI: the eviction key of the artwork cache.
pub fn disk_key(uri: &str) -> String {
    format!("{:x}", Sha256::digest(uri.as_bytes()))
}

/// The disk cache file name a source URI is stored under: [`disk_key`] plus
/// the `.image` extension. Both the write path and the protection path must
/// build names through this helper, so protected names match the
/// [`CacheFileEntry`] names [`plan_eviction`] receives from `fs::read_dir`.
pub fn disk_filename(uri: &str) -> String {
    format!("{}.image", disk_key(uri))
}

/// One cache file as seen by an eviction decision. `last_modified` is any
/// strictly increasing recency key (Unix seconds in practice); files with an
/// unreadable timestamp use `0` and are evicted first, which makes the
/// clean-install and upgrade paths well-defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheFileEntry {
    pub name: String,
    pub size: u64,
    pub last_modified: u64,
}

/// Plans which files to delete so the cache fits its bound with headroom for
/// the next store. Oldest-modified files go first; names in `protected` are
/// never selected, even when that means the cache temporarily stays over its
/// bound (protecting the currently displayed artwork outranks the limit).
///
/// `target_free_bytes` is the byte headroom to free down to: the caller passes
/// the largest expected single write so a full cache can still absorb it;
/// `target_free_files` reserves file-count slots the same way. `0`/`0`
/// reduces the cache to exactly its bounds (startup enforcement).
///
/// Returns the planned deletions oldest-first, together with the remaining
/// byte/file totals after they are applied.
pub fn plan_eviction(
    entries: &[CacheFileEntry],
    max_bytes: u64,
    max_files: usize,
    protected: &BTreeSet<String>,
    target_free_bytes: u64,
    target_free_files: usize,
) -> (Vec<String>, u64, usize) {
    let total_bytes: u64 = entries.iter().map(|entry| entry.size).sum();
    let mut remaining_bytes = total_bytes;
    let mut remaining_files = entries.len();

    let headroom_bytes = max_bytes.saturating_sub(target_free_bytes);
    let headroom_files = max_files.saturating_sub(target_free_files);
    let must_shrink_bytes = total_bytes > headroom_bytes || entries.len() > max_files;

    let mut evictable: Vec<&CacheFileEntry> = entries
        .iter()
        .filter(|entry| !protected.contains(&entry.name))
        .collect();
    evictable.sort_by(|a, b| {
        a.last_modified
            .cmp(&b.last_modified)
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut plan = Vec::new();
    if must_shrink_bytes {
        for entry in evictable {
            // Stop once every remaining dimension fits, including headroom.
            if remaining_bytes <= headroom_bytes && remaining_files <= headroom_files {
                break;
            }
            plan.push(entry.name.clone());
            remaining_bytes = remaining_bytes.saturating_sub(entry.size);
            remaining_files = remaining_files.saturating_sub(1);
        }
    }
    (plan, remaining_bytes, remaining_files)
}

/// Enforces the bound on one cache directory: lists plain files, plans the
/// eviction (skipping `protected` file names), deletes the plan, and returns
/// how many files were removed plus the surviving byte total. Missing
/// directories are treated as an empty cache (0 removed, 0 bytes).
pub fn enforce_dir_limit(
    directory: &Path,
    max_bytes: u64,
    max_files: usize,
    protected: &BTreeSet<String>,
    target_free_bytes: u64,
) -> std::io::Result<(usize, u64)> {
    // The clean-install path has no cache directory yet: that is an empty
    // cache, not an error.
    if !directory.exists() {
        return Ok((0, 0));
    }
    let entries = std::fs::read_dir(directory)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            Some(CacheFileEntry {
                last_modified: metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |age| age.as_secs()),
                size: metadata.len(),
                name,
            })
        })
        .collect::<Vec<_>>();
    let (plan, _, _) = plan_eviction(
        &entries,
        max_bytes,
        max_files,
        protected,
        target_free_bytes,
        0,
    );
    let mut removed = 0;
    for name in &plan {
        if std::fs::remove_file(directory.join(name)).is_ok() {
            removed += 1;
        }
    }
    let surviving = entries
        .iter()
        .filter(|entry| !plan.contains(&entry.name))
        .map(|entry| entry.size)
        .sum();
    Ok((removed, surviving))
}

#[cfg(test)]
mod tests {
    use super::{
        CacheFileEntry, DEFAULT_MEDIA_CACHE_MAX_BYTES, MAX_MEDIA_CACHE_MAX_BYTES,
        MEDIA_CACHE_LIMITS, MIN_MEDIA_CACHE_MAX_BYTES, clamp_media_cache_limit, disk_filename,
        disk_key, enforce_dir_limit, plan_eviction, step_media_cache_limit,
    };
    use std::collections::BTreeSet;

    /// Protected keys must be exactly the names a sweep reads back from the
    /// directory (`CacheFileEntry::name`, i.e. with the `.image` suffix);
    /// otherwise the protected-contains check never matches and eviction can
    /// delete files backing currently visible artwork.
    #[test]
    fn protected_artwork_names_format_match_cache_entry_names() {
        let uris = [
            "https://example.com/hero.jpg",
            "content://media/external/images/42",
        ];
        let protected: BTreeSet<String> = uris.iter().map(|uri| disk_filename(uri)).collect();

        // Names the write path stores, and the entries a sweep reads back
        // via `entry.file_name()`.
        let entries: Vec<CacheFileEntry> = protected
            .iter()
            .chain(std::iter::once(&"stale.file".to_owned()))
            .map(|name| entry(name, 1024, 0))
            .collect();
        assert_eq!(entries.len(), uris.len() + 1);

        // Format: 64 hex chars plus the `.image` extension.
        for uri in uris {
            let key = disk_filename(uri);
            assert!(key.ends_with(".image"));
            let stem = key.trim_end_matches(".image");
            assert_eq!(stem.len(), 64);
            assert!(stem.chars().all(|c| c.is_ascii_hexdigit()));
            assert_eq!(stem, disk_key(uri));
        }

        // Every protected key is exactly a stored entry name, and every
        // stored artwork file is protected.
        for key in &protected {
            assert!(
                entries.iter().any(|e| &e.name == key),
                "protected key {key:?} matches no stored cache entry name"
            );
        }
        for uri in uris {
            assert!(protected.contains(&disk_filename(uri)));
        }

        // And the consequence that matters: with a bound forcing eviction of
        // everything it can, the protected files are never in the plan.
        let (plan, _, _) = plan_eviction(&entries, 1, 1, &protected, 0, 0);
        assert!(plan.iter().all(|name| !protected.contains(name)));
        assert_eq!(plan, ["stale.file"]);
    }

    fn entry(name: &str, size: u64, last_modified: u64) -> CacheFileEntry {
        CacheFileEntry {
            name: name.to_owned(),
            size,
            last_modified,
        }
    }

    #[test]
    fn limit_table_steps_clamps_and_snaps() {
        assert_eq!(
            step_media_cache_limit(DEFAULT_MEDIA_CACHE_MAX_BYTES, 1),
            96 * 1024 * 1024
        );
        assert_eq!(
            step_media_cache_limit(DEFAULT_MEDIA_CACHE_MAX_BYTES, -1),
            32 * 1024 * 1024
        );
        // Edges clamp instead of wrapping.
        assert_eq!(
            step_media_cache_limit(MEDIA_CACHE_LIMITS[0], -1),
            MIN_MEDIA_CACHE_MAX_BYTES
        );
        assert_eq!(
            step_media_cache_limit(MEDIA_CACHE_LIMITS[4], 1),
            MAX_MEDIA_CACHE_MAX_BYTES
        );
        // Unknown values snap to the nearest offered limit.
        assert_eq!(
            step_media_cache_limit(60 * 1024 * 1024, 0),
            48 * 1024 * 1024
        );
        assert_eq!(
            step_media_cache_limit(60 * 1024 * 1024, 1),
            96 * 1024 * 1024
        );
        assert_eq!(clamp_media_cache_limit(1), MIN_MEDIA_CACHE_MAX_BYTES);
        assert_eq!(clamp_media_cache_limit(u64::MAX), MAX_MEDIA_CACHE_MAX_BYTES);
        assert_eq!(
            clamp_media_cache_limit(DEFAULT_MEDIA_CACHE_MAX_BYTES),
            DEFAULT_MEDIA_CACHE_MAX_BYTES
        );
    }

    #[test]
    fn eviction_goes_oldest_first_until_bytes_and_files_fit() {
        let entries: Vec<_> = (0..10)
            .map(|i| entry(&format!("f{i}.image"), 8, i))
            .collect();
        let none = BTreeSet::new();

        // 6 files * 8 bytes: with headroom 8, at most 4 * 8 bytes may remain.
        let (plan, bytes, files) = plan_eviction(&entries, 40, 10, &none, 8, 0);
        assert_eq!(
            plan,
            [
                "f0.image", "f1.image", "f2.image", "f3.image", "f4.image", "f5.image"
            ]
        );
        assert_eq!(bytes, 32);
        assert_eq!(files, 4);

        // File-count bound alone: 3 files max evicts the two oldest.
        let (plan, _, files) = plan_eviction(&entries, u64::MAX, 8, &none, 0, 0);
        assert_eq!(plan, ["f0.image", "f1.image"]);
        assert_eq!(files, 8);
    }

    #[test]
    fn protected_files_are_never_evicted_even_when_over_limit() {
        let entries: Vec<_> = (0..10)
            .map(|i| entry(&format!("f{i}.image"), 8, i))
            .collect();
        let protected: BTreeSet<_> = [
            "f9.image", "f8.image", "f7.image", "f6.image", "f5.image", "f4.image", "f3.image",
        ]
        .iter()
        .map(|name| name.to_string())
        .collect();
        // Total 80 bytes, limit 8 bytes: everything except the protected set
        // is the only choice; the over-limit cache is tolerated.
        let (plan, bytes, files) = plan_eviction(&entries, 8, 80, &protected, 8, 0);
        assert_eq!(plan, ["f0.image", "f1.image", "f2.image"]);
        assert_eq!(bytes, 56);
        assert_eq!(files, 7);

        // Fully protected cache: nothing is evicted despite being over bound.
        let all: BTreeSet<_> = entries.iter().map(|entry| entry.name.clone()).collect();
        let (plan, bytes, files) = plan_eviction(&entries, 8, 3, &all, 8, 0);
        assert!(plan.is_empty());
        assert_eq!(bytes, 80);
        assert_eq!(files, 10);
    }

    #[test]
    fn unreadable_timestamps_sort_first() {
        // The upgrade path: files written by an older build can carry a 0
        // timestamp; they must be evicted before anything recent.
        let entries = [
            entry("fresh.image", 10, 1_700_000_000),
            entry("ancient.image", 10, 0),
            entry("mid.image", 10, 1_000_000),
        ];
        // Total 30 bytes, limit 20: evict the oldest until 20 bytes remain.
        let (plan, _, _) = plan_eviction(&entries, 20, 10, &BTreeSet::new(), 0, 0);
        assert_eq!(plan, ["ancient.image"]);
    }

    #[test]
    fn two_week_simulated_browsing_stays_within_the_bound() {
        // Simulate ~2 weeks of TV use at one 3 MiB artwork store every 5
        // minutes: 4032 stores. Each store keeps headroom for one more 6 MiB
        // hero write, exactly like the artwork store path. The cache must
        // never exceed its bound once full, and total evictions must cap the
        // live set.
        let max_bytes = DEFAULT_MEDIA_CACHE_MAX_BYTES;
        let max_files = 80;
        let mut live: Vec<CacheFileEntry> = Vec::new();
        let mut evicted = 0usize;
        for step in 0..(14 * 24 * 12) {
            live.push(entry(&format!("img-{step}.image"), 3 * 1024 * 1024, step));
            let (plan, remaining_bytes, remaining_files) = plan_eviction(
                &live,
                max_bytes,
                max_files,
                &BTreeSet::new(),
                6 * 1024 * 1024,
                0,
            );
            let planned: BTreeSet<_> = plan.iter().cloned().collect();
            live.retain(|entry| !planned.contains(&entry.name));
            evicted += plan.len();
            assert!(
                remaining_bytes <= max_bytes,
                "step {step}: {remaining_bytes} > {max_bytes}"
            );
            assert!(remaining_files <= max_files, "step {step}: over file cap");
            assert_eq!(live.len(), remaining_files);
            assert_eq!(
                live.iter().map(|entry| entry.size).sum::<u64>(),
                remaining_bytes
            );
        }
        // Exactly the number of stores that fit under 48 MiB with the 6 MiB
        // headroom survive the whole period; everything else rotated out.
        assert_eq!(live.len(), 14);
        assert_eq!(evicted, 4032 - live.len());
    }

    #[test]
    fn displayed_items_survive_a_simulated_browsing_period() {
        // Same two-week simulation, but the 20 most recently stored files
        // (the on-screen hero and visible tiles) are protected. None of them
        // may ever be evicted, even though the cache keeps rotating under it.
        let max_bytes = DEFAULT_MEDIA_CACHE_MAX_BYTES;
        let mut live: Vec<CacheFileEntry> = Vec::new();
        let mut ever_evicted: BTreeSet<String> = BTreeSet::new();
        for step in 0..(14 * 24 * 12) {
            live.push(entry(&format!("img-{step}.image"), 3 * 1024 * 1024, step));
            let displayed: BTreeSet<_> = live
                .iter()
                .rev()
                .take(20)
                .map(|entry| entry.name.clone())
                .collect();
            let (plan, _, _) = plan_eviction(&live, max_bytes, 80, &displayed, 6 * 1024 * 1024, 0);
            let planned: BTreeSet<_> = plan.iter().cloned().collect();
            ever_evicted.extend(planned.iter().cloned());
            live.retain(|entry| !planned.contains(&entry.name));
            for name in &displayed {
                assert!(
                    !ever_evicted.contains(name),
                    "displayed item {name} was evicted"
                );
            }
        }
    }

    #[test]
    fn startup_enforcement_caps_preexisting_directories() {
        // Clean-install path: a missing directory is an empty cache.
        let empty_root = tempfile_root("cache-policy-clean-install");
        let missing = empty_root.join("does-not-exist");
        let (removed, bytes) = enforce_dir_limit(&missing, 1024, 80, &BTreeSet::new(), 0).unwrap();
        assert_eq!((removed, bytes), (0, 0));

        // Upgrade path: a directory already over the historical bound (e.g.
        // written by an older build with a larger implicit limit) is trimmed
        // oldest-first on startup.
        let dir = tempfile_root("cache-policy-upgrade");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..6u64 {
            let path = dir.join(format!("f{i}.image"));
            std::fs::write(&path, vec![0u8; 10]).unwrap();
            set_modified(&path, 1_700_000_000 + i);
        }
        let (removed, bytes) = enforce_dir_limit(&dir, 30, 80, &BTreeSet::new(), 0).unwrap();
        assert_eq!((removed, bytes), (3, 30));
        assert!(!dir.join("f0.image").exists());
        assert!(!dir.join("f2.image").exists());
        assert!(dir.join("f3.image").exists());
        assert!(dir.join("f5.image").exists());

        // Protected file names survive a real enforcement pass.
        let protected: BTreeSet<_> = ["f3.image".to_owned()].into_iter().collect();
        let (removed, bytes) = enforce_dir_limit(&dir, 10, 80, &protected, 0).unwrap();
        assert_eq!((removed, bytes), (2, 10));
        assert!(dir.join("f3.image").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn set_modified(path: &std::path::Path, unix_secs: u64) {
        use std::fs::FileTimes;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(unix_secs);
        let file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        file.set_times(FileTimes::new().set_modified(time)).unwrap();
    }

    fn tempfile_root(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "screenroom-cache-policy-{label}-{}",
            std::process::id()
        ))
    }
}

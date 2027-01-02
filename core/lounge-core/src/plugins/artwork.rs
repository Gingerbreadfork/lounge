//! Pictures for a plugin's items: downloading them within a budget, the ones its bundle
//! carries, and clearing out those no longer named.

use super::ReadyItem;
use lounge_plugin_api::{Item as ApiItem, ItemKind as ApiItemKind, Manifest};
use lounge_plugins::host::MAX_ARTWORK_BYTES;
use lounge_plugins::http::Fetcher;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A wallpaper fills the panel, so its picture may be as large as the decoder will take.
const MAX_WALLPAPER_BYTES: usize = lounge_artwork::MAX_SOURCE_BYTES as usize;
/// What one refresh may download: new pictures, their bytes, and the time it may spend.
pub(super) const ART_DOWNLOADS: usize = 600;
pub(super) const ART_BYTES: u64 = 192 * 1024 * 1024;
pub(super) const ART_TIME: Duration = Duration::from_secs(120);
const ART_THREADS: usize = 4;

/// The first item for each id, and how many repeats were dropped.
pub(super) struct ArtBudget {
    pub(super) downloads: usize,
    pub(super) bytes: u64,
    pub(super) deadline: Instant,
}

/// Download the pictures `items` name, each URL once, earliest items first, within `budget`.
/// Pictures already cached cost nothing; the rest are what the budget limits. Returns the items
/// with local paths and how many pictures the budget left out.
pub(super) fn with_artwork(fetcher: &Fetcher, permitted: &(dyn Fn(&str) -> bool + Sync), dir: &Path, items: Vec<ApiItem>, budget: &ArtBudget) -> (Vec<ReadyItem>, usize) {
    let mut urls: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut wallpapers = HashSet::new();
    // The first item that names each picture, whose headers are the ones sent with it.
    let mut named_by: HashMap<String, usize> = HashMap::new();
    for (at, it) in items.iter().enumerate() {
        for u in [&it.poster, &it.thumbnail, &it.logo].into_iter().flatten() {
            if !lounge_plugins::http::host_of(u).is_some_and(|h| permitted(&h)) {
                continue;
            }
            if seen.insert(u.clone()) {
                urls.push(u.clone());
                if !it.picture_headers.is_empty() {
                    named_by.insert(u.clone(), at);
                }
            }
            if it.kind == ApiItemKind::Wallpaper {
                wallpapers.insert(u.clone());
            }
        }
    }
    let mut local: HashMap<String, String> = HashMap::new();
    let mut wanted = Vec::new();
    for u in urls {
        match Fetcher::cached(&u, dir) {
            Some(p) => {
                local.insert(u, p.to_string_lossy().into_owned());
            }
            None => wanted.push(u),
        }
    }
    let skipped_by_count = wanted.len().saturating_sub(budget.downloads);
    wanted.truncate(budget.downloads);
    let next = AtomicUsize::new(0);
    let bytes = AtomicU64::new(0);
    let fetched: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let left_out = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..ART_THREADS.min(wanted.len()) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(u) = wanted.get(i) else { break };
                let now = Instant::now();
                if now >= budget.deadline || bytes.load(Ordering::Relaxed) >= budget.bytes {
                    left_out.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let timeout = budget.deadline - now;
                let max = if wallpapers.contains(u) { MAX_WALLPAPER_BYTES } else { MAX_ARTWORK_BYTES };
                let headers = named_by.get(u).map(|at| items[*at].sent_with_pictures()).unwrap_or_default();
                if let Ok(d) = fetcher.download_with(u, &headers, dir, max, timeout, &|h| permitted(h)) {
                    bytes.fetch_add(d.fetched, Ordering::Relaxed);
                    fetched.lock().push((u.clone(), d.path.to_string_lossy().into_owned()));
                }
            });
        }
    });
    local.extend(fetched.into_inner());
    let path = |u: &Option<String>| u.as_ref().and_then(|u| local.get(u).cloned());
    let ready = items
        .into_iter()
        .map(|item| ReadyItem { poster: path(&item.poster), thumbnail: path(&item.thumbnail), logo: path(&item.logo), item })
        .collect();
    (ready, skipped_by_count + left_out.into_inner())
}

/// Gives each item that names a picture its plugin's bundle carries the file that picture was
/// installed as, and counts the pictures named that the bundle does not list, those whose file
/// is not there and the SVGs the TV will not draw. Each stays without a picture. An SVG is kept
/// in `art_dir` under a name that says what it is.
pub(super) fn with_carried(plugin_dir: Option<PathBuf>, art_dir: &Path, manifest: &Manifest, mut ready: Vec<ReadyItem>) -> (Vec<ReadyItem>, usize, usize, usize) {
    let carried = plugin_dir.map(|dir| dir.join("assets"));
    let (mut unlisted, mut missing, mut undrawn) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut file = |named: &Option<String>| {
        let name = lounge_plugin_api::asset_named(named.as_deref()?)?;
        // A manifest stored by a Lounge that did not check it may list anything as a hash.
        let Some(hash) = manifest.assets.get(name).filter(|hash| lounge_plugin_api::valid_asset_hash(hash)) else {
            unlisted.insert(name.to_string());
            return None;
        };
        let path = carried.as_ref()?.join(hash);
        if !path.is_file() {
            missing.insert(name.to_string());
            return None;
        }
        let path = match vector(&path, hash, art_dir) {
            Vector::No => path,
            Vector::Kept(kept) => kept,
            Vector::Undrawn => {
                undrawn.insert(name.to_string());
                return None;
            }
        };
        Some(path.to_string_lossy().into_owned())
    };
    for r in &mut ready {
        r.poster = r.poster.take().or_else(|| file(&r.item.poster));
        r.thumbnail = r.thumbnail.take().or_else(|| file(&r.item.thumbnail));
        r.logo = r.logo.take().or_else(|| file(&r.item.logo));
    }
    (ready, unlisted.len(), missing.len(), undrawn.len())
}

/// What a carried picture is, as far as drawing it from shapes goes.
enum Vector {
    No,
    Kept(PathBuf),
    Undrawn,
}

/// Keeps the carried SVG at `path` in `art_dir` as `<hash>.svg`, the only name under which a
/// picture is passed on without being read. Any other picture is left where it is.
fn vector(path: &Path, hash: &str, art_dir: &Path) -> Vector {
    use std::io::Read;
    let mut first = [0u8; 1];
    let opens_with_a_tag = std::fs::File::open(path).and_then(|mut f| f.read(&mut first)).is_ok_and(|n| n == 1 && first[0] == b'<');
    if !opens_with_a_tag {
        return Vector::No;
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
    let Some(bytes) = (size <= lounge_plugin_api::MAX_VECTOR_BYTES as u64).then(|| std::fs::read(path).ok()).flatten() else { return Vector::Undrawn };
    if !lounge_plugin_api::drawable_vector(&bytes) {
        return Vector::Undrawn;
    }
    let kept = art_dir.join(format!("{hash}.svg"));
    if std::fs::metadata(&kept).is_ok_and(|m| m.len() == bytes.len() as u64) {
        return Vector::Kept(kept);
    }
    let tmp = art_dir.join(format!("{hash}.svg.tmp"));
    let written = std::fs::create_dir_all(art_dir).and_then(|_| std::fs::write(&tmp, &bytes)).and_then(|_| std::fs::rename(&tmp, &kept));
    match written {
        Ok(()) => Vector::Kept(kept),
        Err(_) => Vector::Undrawn,
    }
}

/// Remove downloads the latest refresh no longer names, and temporary files left by a crash.
/// Pictures written since `since` stay, since a search saves its pictures here too.
pub(super) fn prune_art_dir(dir: &Path, ready: &[ReadyItem], since: std::time::SystemTime) {
    let keep: HashSet<PathBuf> = ready
        .iter()
        .flat_map(|r| [&r.poster, &r.thumbnail, &r.logo])
        .flatten()
        .map(PathBuf::from)
        .collect();
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    for e in entries.flatten() {
        let path = e.path();
        let modified = e.metadata().and_then(|m| m.modified());
        let unnamed_img = path.extension().is_some_and(|x| x == "img") && !keep.contains(&path) && !modified.as_ref().is_ok_and(|t| *t >= since);
        let stale_tmp = path.extension().is_some_and(|x| x == "tmp") && modified.is_ok_and(|t| t < hour_ago);
        if unnamed_img || stale_tmp {
            let _ = std::fs::remove_file(path);
        }
    }
}

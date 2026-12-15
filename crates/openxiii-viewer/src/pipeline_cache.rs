//! The graphics driver's compiled pipelines kept between runs (Vulkan: Android phones, Linux).
//!
//! A level's prewarm creates a few hundred pipelines before its first frame. A phone's driver
//! compiles each of them again at every launch, a long black screen before the menu; with the
//! driver's cache read back from a file, it only finds them again. The other backends keep
//! their own caches (or none) and are left alone: nothing is opened there.
//!
//! The file lives in the cache folder next to the player's settings, named after the adapter;
//! wgpu and the driver check it against the adapter and the driver's version, and start from
//! an empty cache when it does not match.

use std::path::PathBuf;
use std::sync::Mutex;

struct Open {
    cache: wgpu::PipelineCache,
    file: PathBuf,
    /// Size of the data last written (a driver's cache only grows).
    saved: usize,
}

static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);
static OPEN: Mutex<Option<Open>> = Mutex::new(None);

/// Folder of the cache file (the game a player starts); None: no cache is kept.
pub fn set_folder(folder: Option<PathBuf>) {
    if let Ok(mut f) = FOLDER.lock() {
        *f = folder;
    }
}

/// The device feature to ask for, when a cache is kept and the adapter has one.
pub fn wanted_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let kept = FOLDER.lock().is_ok_and(|f| f.is_some());
    if kept && wgpu::util::pipeline_cache_key(&adapter.get_info()).is_some() {
        adapter.features() & wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    }
}

/// Opens the cache of a new device from its file (an empty cache without one); the pipelines
/// created from now on use it.
pub fn open(device: &wgpu::Device, info: &wgpu::AdapterInfo) {
    let Ok(mut open) = OPEN.lock() else { return };
    *open = None;
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return;
    }
    let (Some(folder), Some(key)) = (FOLDER.lock().ok().and_then(|f| f.clone()), wgpu::util::pipeline_cache_key(info)) else { return };
    let file = folder.join(format!("{key}.bin"));
    let data = std::fs::read(&file).ok();
    // SAFETY: `data` is what `get_data` returned on an earlier run, written whole (temporary
    // file, then renamed); wgpu and the driver validate its header against this adapter and
    // fall back to an empty cache.
    let cache = unsafe { device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: Some("pipelines"), data: data.as_deref(), fallback: true }) };
    crate::renderer::diag(&format!("pipeline cache: {} bytes read", data.as_ref().map_or(0, Vec::len)));
    *open = Some(Open { cache, file, saved: data.map_or(0, |d| d.len()) });
}

/// The open cache, for a pipeline descriptor (a pipeline about to be made: noted for
/// `save_during_play`).
pub fn get() -> Option<wgpu::PipelineCache> {
    let cache = OPEN.lock().ok()?.as_ref().map(|o| o.cache.clone())?;
    if let Ok(mut d) = DIRTY.lock() {
        let now = std::time::Instant::now();
        let (first, _, count) = d.get_or_insert((now, now, 0));
        *d = Some((*first, now, *count + 1));
    }
    Some(cache)
}

/// Pipelines made since the last save: (first, last made, how many).
static DIRTY: Mutex<Option<(std::time::Instant, std::time::Instant, u32)>> = Mutex::new(None);

/// A quiet moment after pipelines made during play (QUIET after the last one), or at the
/// latest LONGEST after the first: the cache written then, so that a phone closing the game
/// (Android kills it when memory runs short, as a first join with an empty cache did) keeps
/// what its driver compiled, and the next launch finds it instead of compiling it again.
const QUIET: std::time::Duration = std::time::Duration::from_secs(2);
const LONGEST: std::time::Duration = std::time::Duration::from_secs(15);

/// Whether pipelines made from `first` to `last` are to be written at `now`.
fn due((first, last): (std::time::Instant, std::time::Instant), now: std::time::Instant) -> bool {
    now.saturating_duration_since(last) >= QUIET || now.saturating_duration_since(first) >= LONGEST
}

/// Called once a frame: writes the cache after pipelines made during play (see QUIET).
pub fn save_during_play() {
    let due = DIRTY.lock().ok().and_then(|mut d| {
        let (first, last, count) = (*d)?;
        due((first, last), std::time::Instant::now()).then(|| {
            *d = None;
            count
        })
    });
    if let Some(count) = due {
        crate::renderer::diag(&format!("pipeline cache: kept after {count} new pipelines"));
        save();
    }
}

/// Writes the cache to its file when it has grown (after a batch of new pipelines), on
/// another thread.
pub fn save() {
    let Ok(mut open) = OPEN.lock() else { return };
    let Some(o) = open.as_mut() else { return };
    let Some(data) = o.cache.get_data().filter(|d| d.len() != o.saved) else { return };
    o.saved = data.len();
    let file = o.file.clone();
    let _ = std::thread::Builder::new().name("pipeline-cache".into()).spawn(move || {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, &data).is_ok() && std::fs::rename(&tmp, &file).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Pipelines made during play are written once a quiet moment comes, or during a long
    /// burst at the latest LONGEST after the first, never in the middle of a short burst.
    #[test]
    fn pipelines_made_during_play_are_kept_soon() {
        let t = Instant::now();
        let at = |s: f32| t + Duration::from_secs_f32(s);
        assert!(!due((at(0.0), at(0.5)), at(1.0)), "in the middle of a burst");
        assert!(due((at(0.0), at(0.5)), at(2.6)), "a quiet moment after the burst");
        assert!(due((at(0.0), at(14.5)), at(15.2)), "a long burst: written at the latest");
        assert!(!due((at(0.0), at(9.0)), at(10.0)), "a long burst before LONGEST");
    }
}

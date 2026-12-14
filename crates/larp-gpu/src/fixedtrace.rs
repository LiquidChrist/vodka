//! Local diagnostics: the life of the ray tracing tile heaps (`crate::heaps` kind
//! `CardTilesFixed`) and of the reserved buffers mapped onto them (`crate::sparse`), for the
//! device removals whose page fault lies in a recently freed `CardTilesFixed` heap
//! (skuza-oss/vodka#1979).
//!
//! `LARP_EXP_FIXED_TRACE=<file>`: every heap made and released, every piece taken and given
//! back, every reserved buffer made and ended, and every chunk mapped and unmapped is kept in
//! memory (the last [`KEEP`]), each with the time and the submissions started and finished
//! then; at a device removal they are written to `<file>`. Unset, nothing is kept.
//!
//! Stress switches, to make a too-early release show sooner:
//! - `LARP_EXP_SPARSE_IDLE_US=<us>`: how long a mapped chunk stands with no user before it is
//!   unmapped (`crate::sparse`, 2 s by default).
//! - `LARP_EXP_FIXED_NO_SPARE=1`: a `CardTilesFixed` heap left empty is released at once, with
//!   no spare kept.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// Lines kept.
const KEEP: usize = 50_000;

static RING: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn path() -> Option<&'static PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        let path = std::env::var_os("LARP_EXP_FIXED_TRACE").filter(|v| !v.is_empty()).map(PathBuf::from);
        if let Some(p) = &path {
            tracing::info!(file = %p.display(), "LARP_EXP_FIXED_TRACE: ray tracing tile heaps are traced");
        }
        path
    })
    .as_ref()
}

/// Whether the trace is on.
pub(crate) fn on() -> bool {
    path().is_some()
}

/// Keeps the line `what` makes, with the time and the submission counters, if the trace is on.
pub(crate) fn note(what: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let line = format!(
        "{} us started={} finished={} {}",
        crate::host::now_us(),
        crate::host::started(),
        crate::host::finished(),
        what()
    );
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    if ring.len() >= KEEP {
        ring.pop_front();
    }
    ring.push_back(line);
}

/// Writes what was kept to the trace's file, once.
pub(crate) fn dump(why: &str) {
    static DONE: AtomicBool = AtomicBool::new(false);
    let Some(path) = path() else { return };
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let text = {
        let ring = RING.lock().unwrap_or_else(|e| e.into_inner());
        let mut text = format!("# {why}\n# {} lines, oldest first\n", ring.len());
        for line in ring.iter() {
            text.push_str(line);
            text.push('\n');
        }
        text
    };
    match std::fs::write(path, text) {
        Ok(()) => tracing::error!(file = %path.display(), "LARP_EXP_FIXED_TRACE: tile heap trace written"),
        Err(e) => tracing::error!(file = %path.display(), error = %e, "LARP_EXP_FIXED_TRACE: the trace could not be written"),
    }
}

/// `LARP_EXP_SPARSE_IDLE_US`, else `default`.
pub(crate) fn sparse_idle_us(default: u64) -> u64 {
    static IDLE: OnceLock<Option<u64>> = OnceLock::new();
    IDLE.get_or_init(|| {
        let us = std::env::var("LARP_EXP_SPARSE_IDLE_US").ok().and_then(|v| v.trim().parse().ok());
        if let Some(us) = us {
            tracing::info!(us, "LARP_EXP_SPARSE_IDLE_US: idle mapped chunks are unmapped after this long");
        }
        us
    })
    .unwrap_or(default)
}

/// `LARP_EXP_FIXED_NO_SPARE=1`.
pub(crate) fn no_fixed_spare() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_EXP_FIXED_NO_SPARE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("LARP_EXP_FIXED_NO_SPARE: empty ray tracing tile heaps are released at once");
        }
        on
    })
}

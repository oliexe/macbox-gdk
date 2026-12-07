//! Reclaim idle Metal caches using macOS's available-memory count. Polled
//! once a second from presentation; no sampler thread or GPU wait.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::memory_pressure::Pressure;
use crate::release_copies::host;

static LEVEL: AtomicU8 = AtomicU8::new(0);

#[derive(Default)]
struct Monitor {
    polled: Option<Instant>,
    reported: Option<Instant>,
    memory: Option<host::Memory>,
    changed: bool,
}

static MONITOR: Mutex<Monitor> = Mutex::new(Monitor {
    polled: None,
    reported: None,
    memory: None,
    changed: false,
});

pub(crate) fn current() -> Pressure {
    match LEVEL.load(Ordering::Relaxed) {
        1 => Pressure::Low,
        2 => Pressure::Critical,
        _ => Pressure::Normal,
    }
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MACBOX_METAL_MEMORY_PRESSURE").is_none_or(|v| v != "0"))
}

fn stats_requested() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MACBOX_METAL_MEMORY_STATS").is_some_and(|v| v != "0"))
}

/// Whether one second elapsed and a new pressure sample was taken.
pub(crate) fn poll() -> bool {
    if !enabled() && !stats_requested() {
        return false;
    }
    let mut m = MONITOR.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if m.polled
        .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
    {
        return false;
    }
    m.polled = Some(now);
    m.memory = host::memory();
    let old = current();
    let level = if enabled() {
        let host = m.memory.map_or(Pressure::Normal, |mem| old.update(mem.available, mem.total));
        let gpu = super::metal().map_or(Pressure::Normal, |metal| {
            let native = metal.memory_stats(false);
            old.update_gpu(native.device, super::working_set())
        });
        host.max(gpu)
    } else {
        Pressure::Normal
    };
    m.changed |= old != level;
    LEVEL.store(
        match level {
            Pressure::Normal => 0,
            Pressure::Low => 1,
            Pressure::Critical => 2,
        },
        Ordering::Relaxed,
    );
    true
}

/// Called after deferred resources are released, so empty heaps can leave
/// residency immediately instead of waiting for another 64 handle releases.
pub(crate) fn finish() {
    let Some(metal) = super::metal() else { return };
    let level = current();
    let mut monitor = MONITOR.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let report = monitor.changed
        || ((level != Pressure::Normal || stats_requested())
            && monitor
                .reported
                .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(5)));
    let memory = monitor.memory;
    if report {
        monitor.reported = Some(now);
        monitor.changed = false;
    }
    drop(monitor);
    if level == Pressure::Normal && !report {
        return;
    }
    let native = metal.memory_stats(level != Pressure::Normal);
    if report {
        let [targets, live, unused] = super::texture::cache_bytes();
        tracing::info!(
            pressure = ?level,
            available_mib = memory.map(|m| m.available >> 20),
            compressor_mib = memory.and_then(|m| m.compressor).map(|b| b >> 20),
            swap_mib = memory.and_then(|m| m.swap).map(|b| b >> 20),
            device_mib = native.device >> 20,
            resident_mib = native.resident >> 20,
            texture_heap_mib = native.texture_capacity >> 20,
            texture_used_mib = native.texture_used >> 20,
            target_heap_mib = native.target_capacity >> 20,
            target_used_mib = native.target_used >> 20,
            buffer_heap_mib = native.buffer_capacity >> 20,
            buffer_used_mib = native.buffer_used >> 20,
            cached_target_mib = targets >> 20,
            cached_live_mib = live >> 20,
            cached_unused_mib = unused >> 20,
            "metal memory pressure"
        );
    }
}

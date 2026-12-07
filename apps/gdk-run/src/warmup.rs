//! Prelaunch shader preparation; no title entry point has run at this stage.

mod window;

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use gdk_gpu::shader_warmup;

fn workers(requested: Option<usize>) -> usize {
    requested
        .or_else(|| std::env::var("MACBOX_PRECOMPILE_JOBS").ok()?.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8))
        })
        .clamp(1, 16)
}

pub fn before_launch() -> Result<()> {
    if std::env::var("MACBOX_PRECOMPILE").as_deref() != Ok("0") {
        prepare(
            None,
            std::env::var("MACBOX_PRECOMPILE_UI").as_deref() != Ok("0"),
            true,
        )?;
    }
    Ok(())
}

pub fn only(exe: &Path, jobs: Option<usize>, show_window: bool) -> Result<()> {
    let cfg = gdk_core::Config::load()?;
    let bytes = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let hash = blake3::hash(&bytes).to_hex();
    drop(bytes);
    gdk_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    shader_warmup::use_inputs(cfg.cache_subdir(&format!("shader-inputs/{hash}"))?)?;
    prepare(
        jobs,
        show_window && std::env::var("MACBOX_PRECOMPILE_UI").as_deref() != Ok("0"),
        false,
    )
}

fn prepare(jobs: Option<usize>, show_window: bool, launch: bool) -> Result<()> {
    let started = Instant::now();
    let mut last_log = None;
    let mut window = None;
    let mut tried_window = false;
    let result = shader_warmup::prepare(workers(jobs), |p| {
        if p.total > 0 && show_window && !tried_window {
            tried_window = true;
            match window::Window::new(launch) {
                Ok(w) => window = Some(w),
                Err(error) => {
                    tracing::warn!(%error, "shader preparation window unavailable; using terminal progress")
                }
            }
        }
        if last_log.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(2)) {
            tracing::info!(
                completed = p.completed(),
                total = p.total,
                cached = p.cached,
                compiled = p.compiled,
                unavailable = p.unavailable,
                "preparing shaders"
            );
            last_log = Some(Instant::now());
        }
        window.as_mut().is_none_or(|w| w.update(p))
    })?;
    drop(window);
    ensure!(
        !result.cancelled,
        "shader preparation cancelled; the game was not started"
    );
    if result.total == 0 {
        tracing::info!(
            "no previously encountered shader inputs; inputs are learned while the game runs"
        );
    } else {
        tracing::info!(
            total = result.total,
            cached = result.cached,
            compiled = result.compiled,
            unavailable = result.unavailable,
            seconds = started.elapsed().as_secs_f32(),
            "shader preparation complete"
        );
    }
    Ok(())
}

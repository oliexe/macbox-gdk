//! Preparing previously encountered shader translations before title code runs.

use std::path::PathBuf;
use std::sync::OnceLock;

pub use gdk_pipeline::PrepareProgress;
use gdk_pipeline::{ShaderInputs, ShaderOutcome};

static INPUTS: OnceLock<ShaderInputs> = OnceLock::new();

/// Select the input store for the executable build before any shader work.
pub fn use_inputs(dir: PathBuf) -> anyhow::Result<()> {
    if INPUTS.get().is_none() {
        let _ = INPUTS.set(ShaderInputs::open(dir)?);
    }
    Ok(())
}

/// Called only for a shader the runtime actually translates or loads.
pub(crate) fn record(container: &[u8]) {
    if let Some(inputs) = INPUTS.get()
        && let Err(error) = inputs.record(container)
    {
        tracing::warn!(%error, "shader input could not be retained for the next launch");
    }
}

pub fn prepare(jobs: usize, report: impl FnMut(PrepareProgress) -> bool) -> anyhow::Result<PrepareProgress> {
    let inputs = INPUTS.get().ok_or_else(|| anyhow::anyhow!("shader inputs have not been configured"))?;
    inputs.prepare(jobs, |container| {
        let (result, cached) = crate::shader_cache::host_shader(container);
        match (result.is_ok(), cached) {
            (false, _) => ShaderOutcome::Unavailable,
            (true, true) => ShaderOutcome::Cached,
            (true, false) => ShaderOutcome::Compiled,
        }
    }, report)
}

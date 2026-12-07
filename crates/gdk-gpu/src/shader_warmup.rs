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

pub fn prepare(
    jobs: usize,
    report: impl FnMut(PrepareProgress) -> bool,
) -> anyhow::Result<PrepareProgress> {
    let inputs = INPUTS
        .get()
        .ok_or_else(|| anyhow::anyhow!("shader inputs have not been configured"))?;
    inputs.prepare(
        jobs,
        |container| {
            let (result, cached) = crate::shader_cache::host_shader(container);
            match (result.is_ok(), cached) {
                (false, _) => ShaderOutcome::Unavailable,
                (true, true) => ShaderOutcome::Cached,
                (true, false) => ShaderOutcome::Compiled,
            }
        },
        report,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic wave32 compute container: an end instruction, no resources.
    // Uses the same packet layout as native.rs's authored format tests.
    fn empty_compute() -> Vec<u8> {
        let words = |w: &[u32]| w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        let packet = words(&[0, 0, 0, 32 | (1 << 16), 1 | (16 << 16), 1, 0]);
        let mut meta = words(&[0x403, 36, 1, 0, 0, 0x440]);
        meta.extend_from_slice(&[0x43]);
        meta.resize(56, 0);
        let code = words(&[0xbf81_0000]); // s_endpgm
        let mut native = vec![0u8; 80];
        for (i, (kind, bytes)) in [(0, packet), (1, vec![0; 20]), (6, code), (7, meta)]
            .into_iter()
            .enumerate()
        {
            let at = native.len().next_multiple_of(16);
            native.resize(at, 0);
            native[16 + i * 16..32 + i * 16].copy_from_slice(&words(&[
                kind,
                at as u32,
                bytes.len() as u32,
                0,
            ]));
            native.extend_from_slice(&bytes);
        }
        let len = native.len() as u32;
        native[..16].copy_from_slice(&words(&[u32::from_le_bytes(*b"FSPX"), 1, 4, len]));
        let mut container = b"DXBC".to_vec();
        container.resize(20, 0);
        container.extend(words(&[1, 44 + len, 1, 36]));
        container.extend_from_slice(b"ACCC");
        container.extend(words(&[len]));
        container.extend(native);
        container
    }

    #[test]
    fn preparation_fills_the_runtime_translation_cache() {
        let dir = tempfile::tempdir().unwrap();
        crate::shader_cache::use_shader_cache(dir.path().join("translations")).unwrap();
        use_inputs(dir.path().join("inputs")).unwrap();
        let input = empty_compute();
        record(&input);
        let cold = prepare(2, |_| true).unwrap();
        assert_eq!((cold.total, cold.compiled, cold.unavailable), (1, 1, 0));
        let (shader, cached) = crate::shader_cache::host_shader(&input);
        assert!(
            cached && shader.is_ok(),
            "a runtime lookup reuses preparation's result"
        );
        let warm = prepare(2, |_| true).unwrap();
        assert_eq!((warm.total, warm.cached, warm.compiled), (1, 1, 0));
    }
}

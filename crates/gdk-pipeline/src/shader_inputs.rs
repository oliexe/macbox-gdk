//! Inputs encountered by the runtime, kept outside the source tree so a
//! later translator can prepare them before the title starts.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, ensure};

const MAX_INPUT: usize = 64 << 20;

pub struct ShaderInputs {
    root: PathBuf,
    seen: Mutex<HashSet<blake3::Hash>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrepareProgress {
    pub total: usize,
    pub cached: usize,
    pub compiled: usize,
    pub unavailable: usize,
    pub cancelled: bool,
}

impl PrepareProgress {
    pub fn completed(self) -> usize {
        self.cached + self.compiled + self.unavailable
    }
}

pub enum ShaderOutcome {
    Cached,
    Compiled,
    Unavailable,
}

impl ShaderInputs {
    /// `root` belongs to one executable build. Inputs survive compiler and
    /// settings changes; the normal translation cache decides what is stale.
    pub fn open(root: PathBuf) -> Result<Self> {
        gdk_core::ensure_outside_repo(&root)?;
        crate::make_dir(&root)?;
        Ok(Self {
            root,
            seen: Mutex::new(HashSet::new()),
        })
    }

    /// Writes each encountered input once, using a temporary file so a
    /// stopped process cannot leave a partial input at its published name.
    pub fn record(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            !bytes.is_empty() && bytes.len() <= MAX_INPUT,
            "invalid shader input size"
        );
        let hash = blake3::hash(bytes);
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&hash) {
            return Ok(());
        }
        let path = self.root.join(format!("{}.shader", hash.to_hex()));
        if read_input(&path).is_err() {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let tmp = path.with_extension(format!(
                "tmp-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let result = std::fs::File::create(&tmp)
                .and_then(|mut file| file.write_all(bytes))
                .and_then(|()| std::fs::rename(&tmp, &path));
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            result.context("saving a shader input")?;
        }
        seen.insert(hash);
        Ok(())
    }

    /// Prepares known inputs with bounded concurrency. Progress is reported
    /// on the calling thread, including while workers compile, for a UI loop.
    /// Returning false cancels the launch and stops scheduling new work;
    /// already-running compiler calls finish before this returns.
    pub fn prepare(
        &self,
        jobs: usize,
        compile: impl Fn(&[u8]) -> ShaderOutcome + Sync,
        mut report: impl FnMut(PrepareProgress) -> bool,
    ) -> Result<PrepareProgress> {
        let mut paths = Vec::new();
        for entry in std::fs::read_dir(&self.root)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && input_hash(&entry.path()).is_some() {
                paths.push(entry.path());
            }
        }
        paths.sort_unstable();
        let mut initial = PrepareProgress {
            total: paths.len(),
            ..Default::default()
        };
        if !report(initial) {
            initial.cancelled = true;
            return Ok(initial);
        }
        if paths.is_empty() {
            return Ok(initial);
        }
        let progress = Mutex::new(initial);
        let next = AtomicUsize::new(0);
        let cancelled = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..jobs.clamp(1, 16).min(paths.len()))
                .map(|_| {
                    scope.spawn(|| {
                        while !cancelled.load(Ordering::Relaxed) {
                            let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) else {
                                break;
                            };
                            let outcome = read_input(path)
                                .map(|bytes| {
                                    // A bad input must not strand the progress screen. A
                                    // refused translation keeps the runtime's usual handling.
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        compile(&bytes)
                                    }))
                                    .unwrap_or(ShaderOutcome::Unavailable)
                                })
                                .unwrap_or(ShaderOutcome::Unavailable);
                            let mut p = progress.lock().unwrap_or_else(|e| e.into_inner());
                            match outcome {
                                ShaderOutcome::Cached => p.cached += 1,
                                ShaderOutcome::Compiled => p.compiled += 1,
                                ShaderOutcome::Unavailable => p.unavailable += 1,
                            }
                        }
                    })
                })
                .collect();
            loop {
                let mut snapshot = *progress.lock().unwrap_or_else(|e| e.into_inner());
                snapshot.cancelled = cancelled.load(Ordering::Relaxed);
                if !report(snapshot) {
                    cancelled.store(true, Ordering::Relaxed);
                }
                if workers
                    .iter()
                    .all(std::thread::ScopedJoinHandle::is_finished)
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut final_progress = progress.into_inner().unwrap_or_else(|e| e.into_inner());
        final_progress.cancelled = cancelled.load(Ordering::Relaxed);
        if !report(final_progress) {
            final_progress.cancelled = true;
        }
        Ok(final_progress)
    }
}

fn input_hash(path: &Path) -> Option<blake3::Hash> {
    if path.extension()?.to_str()? != "shader" {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

fn read_input(path: &Path) -> Result<Vec<u8>> {
    let expected = input_hash(path).context("invalid shader input name")?;
    let mut bytes = Vec::new();
    // No metadata query: Wine can route those through its mount manager.
    std::fs::File::open(path)?
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_INPUT,
        "invalid shader input size"
    );
    ensure!(blake3::hash(&bytes) == expected, "damaged shader input");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inputs_survive_reopening_and_torn_files_are_repaired() {
        let dir = tempfile::tempdir().unwrap();
        let inputs = ShaderInputs::open(dir.path().to_owned()).unwrap();
        inputs.record(b"synthetic one").unwrap();
        inputs.record(b"synthetic one").unwrap();
        let path = dir
            .path()
            .join(format!("{}.shader", blake3::hash(b"synthetic one")));
        std::fs::write(&path, b"partial").unwrap();
        std::fs::write(dir.path().join("ignored.tmp"), b"partial").unwrap();
        let inputs = ShaderInputs::open(dir.path().to_owned()).unwrap();
        let damaged = inputs
            .prepare(2, |_| panic!("damaged input must not compile"), |_| true)
            .unwrap();
        assert_eq!((damaged.total, damaged.unavailable), (1, 1));
        inputs.record(b"synthetic one").unwrap();
        let result = inputs
            .prepare(
                2,
                |bytes| {
                    assert_eq!(bytes, b"synthetic one");
                    ShaderOutcome::Compiled
                },
                |_| true,
            )
            .unwrap();
        assert_eq!(
            (result.total, result.compiled, result.unavailable),
            (1, 1, 0)
        );
    }

    #[test]
    fn cold_and_warm_passes_use_the_same_converter_cache() {
        struct Convert(AtomicUsize);
        impl crate::Converter for Convert {
            fn id(&self) -> &'static str {
                "synthetic.shader"
            }
            fn version(&self) -> u32 {
                1
            }
            fn convert(&self, input: &[u8]) -> Result<Vec<u8>> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(input.to_vec())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let inputs = ShaderInputs::open(dir.path().join("inputs")).unwrap();
        for n in 0u8..24 {
            inputs.record(&[n]).unwrap();
        }
        let cache = crate::Cache::open(dir.path().join("outputs")).unwrap();
        let converter = Convert(AtomicUsize::new(0));
        for _ in 0..2 {
            let mut last = 0;
            let result = inputs
                .prepare(
                    4,
                    |bytes| {
                        cache.get_or_convert(&converter, bytes).unwrap();
                        ShaderOutcome::Cached
                    },
                    |p| {
                        assert!(p.completed() >= last && p.completed() <= p.total);
                        last = p.completed();
                        true
                    },
                )
                .unwrap();
            assert_eq!(result.completed(), 24);
        }
        assert_eq!(converter.0.load(Ordering::Relaxed), 24);
    }

    #[test]
    fn cancellation_does_not_schedule_more_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let inputs = ShaderInputs::open(dir.path().to_owned()).unwrap();
        inputs.record(b"synthetic input").unwrap();
        let p = inputs
            .prepare(1, |_| panic!("cancelled before scheduling"), |_| false)
            .unwrap();
        assert!(p.cancelled);
        assert_eq!(p.completed(), 0);
    }

    #[test]
    fn cancellation_during_compilation_finishes_only_the_active_job() {
        let dir = tempfile::tempdir().unwrap();
        let inputs = ShaderInputs::open(dir.path().to_owned()).unwrap();
        for n in 0u8..8 {
            inputs.record(&[n]).unwrap();
        }
        let active = AtomicBool::new(false);
        let release = (Mutex::new(false), std::sync::Condvar::new());
        let p = inputs
            .prepare(
                1,
                |_| {
                    active.store(true, Ordering::Release);
                    let (lock, wake) = &release;
                    let mut released = lock.lock().unwrap();
                    while !*released {
                        released = wake.wait(released).unwrap();
                    }
                    ShaderOutcome::Compiled
                },
                |p| {
                    // Release the active compiler only after cancellation is published,
                    // without relying on the scheduler or on a timing threshold.
                    if p.cancelled {
                        *release.0.lock().unwrap() = true;
                        release.1.notify_one();
                    }
                    !active.load(Ordering::Acquire)
                },
            )
            .unwrap();
        assert!(p.cancelled);
        assert_eq!((p.total, p.compiled), (8, 1));
    }

    #[test]
    fn refuses_source_tree_storage() {
        assert!(
            ShaderInputs::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("inputs")).is_err()
        );
    }
}

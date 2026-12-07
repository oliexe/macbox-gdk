//! Opt-in, focus-independent diagnostic input sequences.

use std::time::Duration;

#[derive(Default)]
pub(super) struct Keys(Vec<(Duration, u8, Duration)>);

impl Keys {
    pub(super) fn parse(text: &str) -> Self {
        Self(text.lines().flat_map(|line| line.split('#').next().unwrap_or("").split(',')).filter_map(|entry| {
            let (at, key) = entry.trim().split_once(':')?;
            let (key, held) = key.split_once(':').unwrap_or((key, "0.2"));
            let at = Duration::try_from_secs_f64(at.trim().parse().ok()?).ok()?;
            let held = Duration::try_from_secs_f64(held.trim().parse().ok()?).ok()?;
            Some((at, super::virtual_key(key)?, at.checked_add(held)?))
        }).collect())
    }

    pub(super) fn down(&self, elapsed: Duration) -> Vec<u8> {
        self.0.iter().filter(|&&(at, _, end)| (at..end).contains(&elapsed)).map(|&(_, key, _)| key).collect()
    }
}

#[cfg(any(test, feature = "diagnostics"))]
#[derive(Default)]
struct Live {
    content: String,
    keys: Keys,
    start: Duration,
}

#[cfg(any(test, feature = "diagnostics"))]
impl Live {
    fn update(&mut self, content: String, now: Duration) -> bool {
        if self.content == content {
            return false;
        }
        self.keys = Keys::parse(&content);
        self.content = content;
        self.start = now;
        true
    }

    fn down(&self, now: Duration) -> Vec<u8> {
        self.keys.down(now.saturating_sub(self.start))
    }
}

#[cfg(all(windows, feature = "diagnostics"))]
pub(super) fn live_keys() -> Vec<u8> {
    use std::{io::Read, path::PathBuf, sync::{LazyLock, Mutex}, time::Instant};
    struct FileInput {
        path: PathBuf,
        clock: Instant,
        last_poll: Option<Duration>,
        live: Live,
    }
    static INPUT: LazyLock<Option<Mutex<FileInput>>> = LazyLock::new(|| {
        std::env::var_os("MACBOX_KEYS_FILE").map(|path| Mutex::new(FileInput {
            path: path.into(), clock: Instant::now(), last_poll: None, live: Live::default(),
        }))
    });
    let Some(input) = &*INPUT else { return Vec::new() };
    let mut input = super::lock(input);
    let now = input.clock.elapsed();
    if input.last_poll.is_none_or(|last| now.saturating_sub(last) >= Duration::from_millis(100)) {
        input.last_poll = Some(now);
        let mut content = String::new();
        // A missing, unreadable or oversized file releases live inputs. Reads
        // are bounded; unchanged content never restarts a completed sequence.
        let read = std::fs::File::open(&input.path).and_then(|file| file.take(4097).read_to_string(&mut content));
        if read.is_err() || content.len() > 4096 {
            content.clear();
        }
        if input.live.update(content, now) {
            tracing::info!(keys = input.live.keys.0.len(), "diagnostic input sequence loaded");
        }
    }
    input.live.down(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: f64) -> Duration { Duration::from_secs_f64(value) }

    #[test]
    fn timed_keys_release_at_the_end_and_ignore_invalid_entries() {
        let keys = Keys::parse("0:W:2,1:L:0.5,NaN:X,-1:Y,0:Bad,0:Z:inf\n# command 1\n3:Enter");
        assert_eq!(keys.down(seconds(0.5)), [b'W']);
        assert_eq!(keys.down(seconds(1.0)), [b'W', b'L']);
        assert_eq!(keys.down(seconds(1.5)), [b'W']);
        assert!(keys.down(seconds(2.0)).is_empty());
        assert_eq!(keys.down(seconds(3.0)), [0x0d]);
        assert!(keys.down(seconds(3.2)).is_empty());
    }

    #[test]
    fn live_sequences_run_once_and_replacement_releases_previous_keys() {
        let mut live = Live::default();
        let first = "# command 1\n0:W:2";
        assert!(live.update(first.into(), seconds(10.0)));
        assert_eq!(live.down(seconds(11.0)), [b'W']);
        assert!(!live.update(first.into(), seconds(11.5)));
        assert!(live.down(seconds(12.0)).is_empty());
        assert!(live.update("# command 2\n0:W:2".into(), seconds(13.0)));
        assert_eq!(live.down(seconds(13.0)), [b'W']);
        assert!(live.update("0:L:1".into(), seconds(13.5)));
        assert_eq!(live.down(seconds(13.5)), [b'L']);
        assert!(live.update(String::new(), seconds(13.7)));
        assert!(live.down(seconds(13.7)).is_empty());
    }
}

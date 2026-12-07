# Mimalloc under Wine

This branch ports the Rust allocator choice from larpcity/larp commit
feb3edc, with the same backend wrapped by MacBox's diagnostic counters.
The target C compiler and archiver are configured for the macOS cross build.

This is an experiment, not the default configuration of this fork. On the
local Apple Silicon Mac, eight workers repeatedly allocating and freeing
256 blocks of 32–8223 bytes took the following median times over eight
alternating runs:

| Workload | System allocator | mimalloc |
|---|---:|---:|
| Including worker startup and teardown | 254.353 ms | 384.451 ms |
| Timed after ten warmup rounds, before teardown | 253.498 ms | 376.716 ms |

Reproduce with:

```sh
tools/macos/test-wine.sh --release -p gdk-run --bin gdk-run \
  worker_allocations_benchmark -- --ignored --nocapture --test-threads=1
```

Aligned zeroed allocations, reallocation preservation and cross-thread frees
passed under Wine in both normal and diagnostics builds. Host workspace tests
and asset policy passed. Windows diagnostics Clippy is blocked by existing
unused `page_readable` and `read_guarded` functions in the loader.

These synthetic measurements do not establish gameplay performance. The
observed allocator regression is sufficient to keep this port off `main`.

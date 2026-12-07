//! LARP feb3edc's allocator choice, adapted to the Windows executable run by Wine.
//! Rust allocations use mimalloc's per-thread heaps. The game CRT, Wine, Metal,
//! and XMemVirtualAlloc keep their existing allocators and ownership rules.

#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "diagnostics")]
#[global_allocator]
static ALLOC: gdk_gpu::CountingAlloc<mimalloc::MiMalloc> =
    gdk_gpu::CountingAlloc(mimalloc::MiMalloc);

#[cfg(test)]
mod tests {
    use std::alloc::{GlobalAlloc, Layout};

    #[test]
    fn aligned_zeroed_blocks_survive_growth_and_cross_thread_free() {
        // Match metadata, shader buffers, and over-aligned runtime allocations.
        for align in [8, 64, 4096] {
            let layout = Layout::from_size_align(3072, align).unwrap();
            // SAFETY: checked layouts, reads within the allocated block, and
            // realloc/dealloc use the same allocator and matching layouts.
            unsafe {
                let ptr = super::ALLOC.alloc_zeroed(layout);
                assert!(!ptr.is_null());
                assert_eq!(ptr as usize % align, 0);
                assert!(std::slice::from_raw_parts(ptr, layout.size()).iter().all(|&b| b == 0));
                std::ptr::write_bytes(ptr, 0x5a, layout.size());
                let grown = super::ALLOC.realloc(ptr, layout, 16384);
                assert!(!grown.is_null());
                assert_eq!(grown as usize % align, 0);
                assert!(std::slice::from_raw_parts(grown, layout.size()).iter().all(|&b| b == 0x5a));
                // The worker has sole ownership after this move.
                let address = grown as usize;
                std::thread::spawn(move || {
                    super::ALLOC.dealloc(address as *mut u8, Layout::from_size_align(16384, align).unwrap());
                }).join().unwrap();
            }
        }
    }

    #[test]
    #[ignore = "Wine allocator benchmark; release mode with --nocapture"]
    fn worker_allocations_benchmark() {
        fn run<A: GlobalAlloc + Sync>(allocator: &A) -> std::time::Duration {
            let elapsed = std::sync::atomic::AtomicU64::new(0);
            let ready = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for worker in 0..8 {
                    let elapsed = &elapsed;
                    let ready = &ready;
                    scope.spawn(move || {
                        let mut blocks = Vec::with_capacity(256);
                        let mut start = std::time::Instant::now();
                        for round in 0..110 {
                            if round == 10 {
                                ready.wait();
                                start = std::time::Instant::now();
                            }
                            for i in 0..256 {
                                let size = 32 + ((i * 197 + round * 11 + worker) % 8192);
                                let layout = Layout::from_size_align(size, 16).unwrap();
                                // SAFETY: valid layout; every successful block is freed
                                // with its original allocator and layout below.
                                let ptr = unsafe { allocator.alloc(layout) };
                                assert!(!ptr.is_null());
                                unsafe { ptr.write(0x5a); }
                                blocks.push((ptr, layout));
                            }
                            for (ptr, layout) in blocks.drain(..) {
                                unsafe { allocator.dealloc(ptr, layout); }
                            }
                        }
                        elapsed.fetch_max(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
                    });
                }
            });
            std::time::Duration::from_nanos(elapsed.into_inner())
        }
        let mut times = [Vec::new(), Vec::new()];
        for repeat in 0..8 {
            for fast in if repeat % 2 == 0 { [false, true] } else { [true, false] } {
                let elapsed = if fast { run(&mimalloc::MiMalloc) } else { run(&std::alloc::System) };
                times[usize::from(fast)].push(elapsed.as_secs_f64() * 1000.0);
            }
        }
        for (name, samples) in ["System", "mimalloc"].into_iter().zip(&mut times) {
            samples.sort_by(f64::total_cmp);
            println!("{name}: {:.3} ms median", (samples[3] + samples[4]) / 2.0);
        }
    }
}

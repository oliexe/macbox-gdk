# Source provenance

| Component | Source and notice |
|---|---|
| XMA decoder and tables | Adapted from FFmpeg's `libavcodec/wmaprodec.c` and `wmaprodata.h` under LGPL-2.1-or-later. The Rust files identify the upstream copyright holders and their GPL licensing choice. |
| Texture layout | AMD addrlib, distributed with Mesa. The MIT notice accompanies `crates/gdk-formats/src/texture.rs`. |
| GFX10 opcode names | Generated from Mesa's `aco_opcodes.py` at tag `mesa-22.3.0`. The Valve copyright and permission notice accompany `crates/gdk-shader/src/gfx10/opcodes.rs`. |
| Wine patches | The patches in `tools/macos/patches` declare [LGPL-2.1](licenses/LGPL-2.1.txt)-or-later. The view-tree patch identifies related upstream work. Its exact backport history and the original author of the host-mapping patch still need confirmation. The directory restart and CoreAudio timer patches target the public CrossOver 26.3.0 Wine source and are verified with authored x86-64 Windows probes. |
| Packed shader Boolean tables with capacity reuse and retry-invariant lowering indexes and scalar descriptor lookup | Adapted from [larpcity/larp dc8fb7b](https://github.com/larpcity/larp/commit/dc8fb7bd8181ce2e423822327d975658b69e911e), authored by Dr.Jumbled, GPL-3.0-or-later. Includes synthetic differential tests; retains MacBox overflow handling and Metal-specific lowering analyses. |
| Texture row scratch and benchmark | Adapted from [larpcity/larp bc0ba8d](https://github.com/larpcity/larp/commit/bc0ba8de6e0ee5f3995b715de5ebd3d7afca0a3b), authored by Antoan Peychev and Pavan Rikhi, GPL-3.0-or-later. Reuses per-thread column storage while retaining MacBox microtile and partial-band traversal. |
| Small private-texture heap separation | Independently implemented for Metal after reviewing [OceanDrive's texture allocator](https://oceanport.site/SpaYco/OceanDrive/src/commit/5edde1060165dc0d156fbd2942e2f248651ab981/crates/victory-gpu/src/texheap.rs), GPL-3.0-or-later. Reuses the general idea of separating small allocations; Metal chooses sizes and alignment. Includes an authored lifetime and fragmentation test. |
| Inherited loader, runtime and shader code | Source comments preserve known contributor credits and upstream revisions. The initial import does not identify an authoritative source and license grant for every file. |
| Wave synchronization and shader regressions | Inherited implementation notes attribute some workloads to observations of title shaders. The tests construct instructions and use a CPU model. Independent source authorization remains undocumented for these observations. |
| Console shader-container layouts | `crates/gdk-shader/src/native.rs` records layouts observed in shipped titles. The repository does not document authorization for the original samples or an independent derivation. |
| BCPack constant tables | `crates/gdk-formats/src/bcpack-tables.bin` (77,982 bytes) holds the static rANS probability models, rank tables, BC7 control codes, and dictionaries required to decode console BCPack DirectStorage streams (explicitly exempted in `xtask/src/policy.rs`). |

Changes to the imported source on December 1, 2026 include store entitlement handling, diagnostic output checks, replacement loader test inputs and removal of a benchmark attributed to title shader disassembly. Keep upstream notices with redistributed files. Resolve the outstanding source and license questions before publishing the full workspace.

FFmpeg references: [decoder](https://github.com/FFmpeg/FFmpeg/blob/n7.1/libavcodec/wmaprodec.c) and [tables](https://github.com/FFmpeg/FFmpeg/blob/n7.1/libavcodec/wmaprodata.h). These references identify the notices. The exact FFmpeg import revision is unrecorded.

# MacBox GDK on Apple Silicon macOS

MacBox GDK runs Xbox Series X|S (GDK) executables on Apple Silicon Macs under Rosetta 2 + patched x86_64 CrossOver Wine, translating D3D12.X directly to **Apple Metal** (`MACBOX_GPU=metal`) or via Apple's D3DMetal (`MACBOX_GPU=d3d12`).

## Setup

Run `./setup.sh` from the repository root on macOS 15+ (Apple Silicon):
1. Installs required build tools via Homebrew (`rustup`, `llvm`, `lld`, `mingw-w64`, `bison`, `flex`, `pkgconf`).
2. Installs the pinned Rust toolchain and `x86_64-pc-windows-gnullvm` target.
3. Builds x86_64 dependencies (`tools/macos/build-deps.sh`) and patched CrossOver Wine (`tools/macos/build-crossover-wine.sh`) with SDL2 controller support and the compatibility patches in `tools/macos/patches/` (virtual-memory fixes, `NtQueryDirectoryObject` restart-byte fix, skipping the WASAPI CoreAudio event timer for polling streams, and following the macOS default audio output device on live device switches).
4. Extracts `D3DMetal.framework` (and `libmetalirconverter.dylib`) from Apple's Game Porting Toolkit `.dmg`.
5. Signs Wine's loader (`bin/wine` and `lib/wine/x86_64-unix/wine`) ad hoc, because MetalFX temporal upscaling needs a process with a valid code signature.
6. Builds `gdk-run.exe`.

To verify the CoreAudio timer patch, run `tools/macos/tests/coreaudio-event-timer.sh`
with MinGW-w64 installed and a default audio output device available. Set
`WINE` to test a specific CrossOver executable. Pass `--expect-unpatched` to
check the original timer counts on an unpatched CrossOver 26.3.0 runtime.

## Running a GDK Executable

`tools/macos/run.sh` defaults to `MACBOX_GPU=metal`, builds `target/metal` automatically if missing or outdated, wires `MACBOX_METAL_DLL`, `MACBOX_MSC_LIB`, `WINEDLLPATH`, and `MACBOX_METAL_CACHE`, sets Apple Silicon RDNA2/D3D12.X compatibility defaults, keeps the default Wine prefix outside the repository (`~/Library/Caches/macbox-gdk/wineprefix`), and converts POSIX `/...` paths in arguments and `MACBOX_*` variables to Wine `Z:\...` paths:

```bash
# Default (Series S profile, native Metal)
tools/macos/run.sh run --execute /path/to/your/gdk-title/your_title.exe

# Series X profile
tools/macos/run.sh run --execute /path/to/your/gdk-title/your_title.exe --console series-x
```

To rebuild the native Metal bridge manually:

```bash
sh tools/macos/metal-bridge.sh target/metal tools/macos/gnullvm-cc.sh
```

This builds `target/metal/x86_64-unix/macbox_metal.so` and `target/metal/x86_64-windows/macbox_metal.dll`. If you invoke `gdk-run.exe` directly under Wine without `tools/macos/run.sh`, set `MACBOX_GPU=metal`, `WINEDLLPATH=/path/to/target/metal`, `MACBOX_METAL_DLL=Z:\path\to\target\metal\x86_64-windows\macbox_metal.dll`, and `MACBOX_MSC_LIB=/path/to/libmetalirconverter.dylib`.

## Key Environment Variables

| Variable | Effect |
|---|---|
| `MACBOX_GPU=metal` | Use the native Metal backend (`tools/macos/run.sh` default; set `d3d12` for D3DMetal) |
| `MACBOX_BCPACK_TABLES=<file>` | Optional override path for BCPack constant tables (defaults to bundled format tables) |
| `MACBOX_CACHE_DIR=<dir>` | Override shader/pipeline cache directory (must be outside this repository) |
| `MACBOX_PRECOMPILE=0` | Skip prelaunch shader preparation; continue learning inputs for later launches |
| `MACBOX_PRECOMPILE_UI=0` | Prepare shaders with terminal progress instead of a window |
| `MACBOX_PRECOMPILE_JOBS=<n>` | Preparation workers, 1–16; defaults to half the logical cores, at most eight |
| `MACBOX_SKIP_PIPELINES=<hash,...>` | Leave out pipelines that use these shaders (16-digit hashes), e.g. to drop an effect that renders wrongly. A workaround, not a fix |
| `MACBOX_DATA_DIR=<dir>` | Override persistent save-data directory (must be outside this repository) |
| `MACBOX_FAULT_TRACKING=0\|1` | Write-watch page tracking (`tools/macos/run.sh` defaults to `1` on macOS 27+ and `0` on macOS 26.x, where Rosetta cannot resume cross-page 32-byte AVX stores) |
| `MACBOX_NMT_PAGES=<rules>` | Fewer guarded pages via staged copy tracking: `count`, `copies`, `views`, `heaps` (picture risk), or `1` = `count,copies,views`. `tools/macos/run.sh` defaults to `1` with fault tracking on (macOS 27+) and the Metal backend; `0`/`off` guards everything as before |
| `MACBOX_FIDELITYFX_SPATIAL=0` | Disable the native MetalFX stand-in and run the title's own FidelityFX binaries (`DeserializeComputePipelineStateX` currently returns `E_NOTIMPL`; use `MACBOX_FIDELITYFX_METALFX` to choose the upscaler mode) |
| `MACBOX_FIDELITYFX_METALFX=temporal\|spatial\|bilinear` | Select the MetalFX upscaler backend (`temporal` default: `MTLFXTemporalScaler` with Halton jitter; `spatial`: `MTLFXSpatialScaler`; `bilinear`: compute fallback). Temporal needs Wine's loader to have a valid code signature, which `setup.sh` gives it. Without one the bridge uses the spatial scaler and says why, but the title still jitters its frames for temporal, so the image shimmers until `./setup.sh` is run or `spatial` is set |
| `MACBOX_METALFX_SHARPNESS=<0..1>` | Optional perceptual RCAS post-upscale sharpening strength (default `0`, or title-requested sharpness when non-zero) |
| `MACBOX_METAL_STRETCH=1` | Stretch presented frame to fill the drawable instead of aspect-preserving letterboxing |
| `MACBOX_METAL_RETINA=0` | Keep the Metal layer at scale 1 instead of the window's screen scale (by default the drawable matches the window's pixels on Retina displays, so the picture is not upscaled again by the system) |
| `MACBOX_COMPUTE_BUDGET_MS=<ms>` | Live-gameplay per-frame wait budget for newly compiled compute pipelines (adaptive default: `100` ms on first use when `<= 8` pipelines are queued, dropping to `20` ms during bursts or on repeat frames; setting this fixes an exact budget) |
| `MACBOX_GRAPHICS_BUDGET_MS=<ms>` | Live-gameplay per-frame wait budget for newly compiled graphics pipelines (adaptive default: `80` ms on first use when `<= 8` pipelines are queued, dropping to `12` ms during bursts or on repeat frames; setting this fixes an exact budget) |
| `MACBOX_WINDOW_MAX=<WxH>` | Maximum initial window size (e.g. `1280x720`) |
| `MACBOX_PRESENT_PLANE=<n>` | Override presented swapchain plane index (Series S multi-plane defaults to plane `0`) |
| `MACBOX_PRESENT_COMPOSITE=0\|1` | Force overlay plane compositing off or on (Series S defaults to `1`) |
| `MACBOX_SCREEN_PASS_WAIT=<sec>` | Wait budget in seconds for full-screen pipelines (default `15`, `0` disables) |
| `MACBOX_BVH_BUILDER=0\|1` | Toggle ray-tracing BVH builder execution (`tools/macos/run.sh` defaults to `1`) |
| `MACBOX_METAL_STATS=1\|2\|3` | Hardware Metal profiler (`1`: counters, `2`: GPU pass timings, `3`: per-pipeline compute timing) |
| `MACBOX_METAL_FPS_OVERLAY=0` | Disable the Metal present FPS HUD overlay |
| `MACBOX_METAL_CACHE=<dir>` | Override sharded `MTLBinaryArchive` cache directory |
| `MACBOX_METAL_MEMORY_PRESSURE=0` | Disable automatic reclamation of idle Metal caches under macOS memory pressure |
| `MACBOX_METAL_MEMORY_STATS=1` | Log native heap capacity, used bytes and texture cache estimates every five seconds, including when memory is plentiful |
| `MACBOX_METAL_NO_CACHE=1` | Disable `MTLBinaryArchive` persistence |
| `MACBOX_METAL_SERIAL_COMPUTE=pipeline\|1\|0` | Compute encoder sync mode (default `pipeline`: concurrent within same pipeline, barrier on pipeline switch; `1`: strict serial; `0`: concurrent) |
| `MACBOX_METAL_PER_CB_RESIDENCY=0` | Attach `MTLResidencySet` to `MTLCommandQueue` instead of per command buffer via `useResidencySet:` (default per-CB) |
| `MACBOX_METAL_RT_COMPRESS=1` | Omit speculative `MTLTextureUsageShaderWrite` on pure render targets so Apple7–9 GPUs retain lossless TBDR render-target compression |
| `MACBOX_METAL_FAST_IR=0\|1\|2` | Metal Shader Converter instrumentation level (`tools/macos/run.sh` defaults to `1`: drops loop-yield / redundant bounds checks while keeping LOD clamps, position invariance, and coherent views) |
| `MACBOX_TRANSLATE_CLZERO=0\|1` | Toggle PE load-time translation of AMD `clzero` clear loops on hosts without `CLZERO` (auto-enabled on Rosetta / non-AMD hosts) |
| `MACBOX_REWRITE_TRAPS=0` | Keep emulating trapped AMD-only instructions instead of rewriting each site at its first trap (`monitorx`, `mwaitx`, `rdpru`, single `clwb`, `insertq`; default on) |
| `MACBOX_FAST_MATH=0\|1` | Toggle fast-math lowering in `gdk-shader` (`tools/macos/run.sh` defaults to `1`) |
| `MACBOX_FAST_FLUSH=0\|1` | Skip redundant 32-bit denormal flushes in `gdk-shader` (`tools/macos/run.sh` defaults to `1`) |
| `MACBOX_SHADER_CLEAN=0\|1` | Toggle IR cleanup passes in `gdk-shader` (`tools/macos/run.sh` defaults to `1`) |
| `MACBOX_UAV_SIZE_LEVEL0=0\|1` | Query mip level 0 for writable image dimensions on Metal (`tools/macos/run.sh` defaults to `1`) |
| `MACBOX_AUDIO_FOLLOW_DEFAULT=0` | Pin CoreAudio render streams to the startup `AudioDeviceID` (`kAudioUnitSubType_HALOutput`) instead of following macOS default output changes (`kAudioUnitSubType_DefaultOutput`) |
| `MACBOX_AUDIO_MUTE=1` | Mute this process's CoreAudio output while keeping audio timing and buffer consumption active; requires rebuilding the patched Wine runtime. Device volume and other apps are unchanged |
| `MACBOX_KEYS=<spec>` | Timed key presses (`<sec>:<Key>[:<hold_sec>],...`, e.g. `16:Enter:0.4`) |
| `MACBOX_KEYS_FILE=<external file>` | With diagnostics, reload timed keys from a file every 100 ms. Times start when changed content is read; unchanged content runs once. A blank or missing file releases the file's keys. Use a changed `# command` comment to repeat the same sequence. Reads are limited to 4 KiB; `run.sh` converts POSIX paths for Wine |
| `MACBOX_LOG=<level>` | Log verbosity (`warn`, `info`, `debug`) |
| `MACBOX_DIAGNOSTICS=1` | Build `tools/macos/run.sh` with the `diagnostics` Cargo feature |

With `MACBOX_DIAGNOSTICS=1`, `MACBOX_CAPTURE=<external folder>` saves selected
presentation planes as half-size PNGs. Power-of-two frame numbers and
the comma-separated numbers in `MACBOX_CAPTURE_FRAMES` are captured. Metal
supports resolved RGBA8 and BGRA8 planes; captures precede window composition,
with a separate overlay saved as `frame-<n>-overlay.png`. Each selected frame waits for its
GPU copy, so exclude those frames from performance comparisons. Use a Wine path
such as `Z:\\Volumes\\Data\\captures`, outside the source tree.

## Memory pressure

Native Metal checks macOS's available-memory count and Metal allocations once a
second. Below 15% available, or above two thirds of Metal's recommended working
set, it reduces idle texture retention to 128 MiB and free upload staging to
34 MiB. Below 8% available, or above three quarters of the working set, it drains
eligible idle textures and free staging. Separate recovery thresholds avoid
repeated cache refills. The GPU thresholds leave room for CPU allocations and
other applications using unified memory.

Each pressure pass retires at most 4,096 unused CPU-fed textures. Low pressure
keeps a two-frame reuse grace period; critical pressure removes it. Retired
textures leave the upload/tracking lists immediately instead of waiting for
their normal 30-frame grace period. Live descriptors, GPU-written contents,
recorded commands and in-flight uploads retain their normal lifetimes. Empty
native heaps are then released, and pending residency removals are committed
without waiting for another presentation batch.

Private non-render-target textures that need at most 256 KiB use separate 8 MiB
heaps. Larger ones use standalone allocations so their backing returns in full
when retired. Render targets use 64 MiB heaps. Small survivors cannot pin the
backing of medium and large streamed textures. Sizes and alignment come from
Metal; texture-heap statistics cover the small pool and device/residency totals
also include standalone textures.

The `metal memory pressure` log appears on pressure changes and every five
seconds while memory is low. `MACBOX_METAL_MEMORY_STATS=1` also enables it when
memory is plentiful. It reports native heap capacity separately from resources
using that capacity ([Metal heap size information](https://developer.apple.com/documentation/metal/mtlheap/usedsize)),
alongside estimated texture-cache bytes and system compressor/swap usage.
These are different views of memory and must not be added together. Active
resources can still exceed available RAM; cleanup does not impose a hard
process-memory limit. `MACBOX_METAL_MEMORY_PRESSURE=0` disables reclamation for
comparisons while allowing memory statistics to remain enabled.

## Shader preparation

`run --execute` prepares previously encountered shader translations before
executing title code. A **Compiling shaders** window shows completed inputs,
cache hits, newly compiled shaders and unavailable inputs. Cancel or close the
window to cancel the launch; any compiler calls already in progress finish
before the process exits. If the window cannot be created, progress is logged
in the terminal.

Prepare the same cache without starting the title:

```bash
tools/macos/run.sh precompile /path/to/your/gdk-title/your_title.exe
# Terminal-only preparation with four workers:
tools/macos/run.sh precompile /path/to/your/gdk-title/your_title.exe --no-window --jobs 4
```

The runtime records standard shader inputs when it first translates or loads
them, under `<cache>/shader-inputs/<executable-build>/`. These local files are
game-derived data: keep them outside the repository. Inputs survive compiler
updates; the existing translation-cache keys include the compiler and relevant
settings, so valid entries are reused and stale ones are rebuilt. Each input
is size-limited and checked against its content hash before preparation.

An empty input cache has nothing to prepare, so the first launch starts
normally and learns inputs. Exploring new areas can reveal more shaders.
Specialized shader variants and Metal pipelines that need graphics state from
the running title can still compile during gameplay; this step does not promise
to remove every compilation stall. Unavailable inputs are counted separately
and do not prevent launch. The existing Metal binary archive cache remains in
use when those pipelines are created.

`MACBOX_PRECOMPILE=0` skips preparation while continuing to learn inputs.
`MACBOX_PRECOMPILE_UI=0` keeps preparation but hides the window.
`MACBOX_PRECOMPILE_JOBS` controls worker count (1–16); the default is half the
logical cores, capped at eight to limit compiler memory use. Removing the
external input folder resets what has been learned for that executable.

## Controllers

Wine is built with SDL2 (`tools/macos/build-deps.sh`). Wireless Xbox controllers work out of the box. For DualShock 4 / DualSense controllers, if HID input conflicts with SDL2, disable hidraw in the Wine prefix registry (`HKLM\System\CurrentControlSet\Services\WineBus` → `DisableHidraw = 1`).

## Running Tests Under Wine

```bash
# Host-native unit tests and static asset/compliance policy
cargo test --workspace
cargo xtask policy

# Synthetic Metal GPU backend tests under Wine
tools/macos/test-metal.sh
```

The Metal test runner requires the local bridge, Wine, a shader compiler and Apple's Metal Shader Converter. It checks the full test count and reports missing hardware cases as failures. Set `WINE` for a custom Wine build; its `lib/wine/x86_64-unix/wine` loader must have a valid code signature (an ad hoc one, `codesign -f -s -`, is enough), or the runner stops. For a separately installed toolkit, set `DXC_LIB` and `MACBOX_MSC_LIB` to its compiler and converter libraries.

To check Wine's NT object-directory enumeration under Rosetta, run the synthetic probe:

```bash
tools/macos/tests/query-directory.sh
```

The probe checks continuation, end-of-directory, and restart when the Windows x64 caller leaves a nonzero padding byte next to the restart flag.

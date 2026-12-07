#!/bin/sh
# Exercise the patched render callback with synthetic PCM, without playback.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
python3 - "$root" <<'PY'
import pathlib
import subprocess
import sys
import tempfile

root = pathlib.Path(sys.argv[1])
source = (root / "target/crossover/sources/wine/dlls/winecoreaudio.drv/coreaudio.c").read_text()
start = source.index("static void silence_buffer(")
end = source.index("static void ca_wrap_buffer(", start)
callback = source[start:end]
assert "stream->mute_render" in callback, "Apply the CoreAudio mute patch first"
prefix = r'''
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef unsigned char BYTE;
typedef unsigned int UINT32;
typedef unsigned int UInt32;
typedef int OSStatus;
typedef unsigned int AudioUnitRenderActionFlags;
typedef int AudioTimeStamp;
typedef struct { unsigned short wFormatTag, wBitsPerSample, nBlockAlign; } WAVEFORMATEX;
typedef struct { WAVEFORMATEX Format; int SubFormat; } WAVEFORMATEXTENSIBLE;
typedef struct { void *mData; } AudioBuffer;
typedef struct { AudioBuffer mBuffers[1]; } AudioBufferList;
static const int KSDATAFORMAT_SUBTYPE_PCM = 1;
#define WAVE_FORMAT_PCM 1
#define WAVE_FORMAT_EXTENSIBLE 65534
#define noErr 0
#define min(a,b) ((a)<(b)?(a):(b))
#define IsEqualGUID(a,b) (*(a)==*(b))
static void os_unfair_lock_lock(int *lock) { (void)lock; }
static void os_unfair_lock_unlock(int *lock) { (void)lock; }
struct coreaudio_stream {
    int lock, playing, mute_render;
    UINT32 lcl_offs_frames, held_frames, bufsize_frames;
    WAVEFORMATEX *fmt;
    BYTE *local_buffer;
};
'''
probe = r'''
static void check(unsigned bits, int muted) {
    BYTE ring[16], output[12];
    for (unsigned i=0; i<sizeof(ring); ++i) ring[i]=(BYTE)(i+1);
    memset(output, 0xee, sizeof(output));
    unsigned stride=bits/8;
    WAVEFORMATEX format={WAVE_FORMAT_PCM, bits, stride};
    struct coreaudio_stream stream={.playing=1, .mute_render=muted,
        .lcl_offs_frames=6, .held_frames=4, .bufsize_frames=8,
        .fmt=&format, .local_buffer=ring};
    AudioBufferList data={{{output}}};
    assert(ca_render_cb(&stream, NULL, NULL, 0, 6, &data)==noErr);
    assert(stream.held_frames==0 && stream.lcl_offs_frames==2);
    BYTE silence=bits==8 ? 128 : 0;
    for (unsigned i=0; i<6*stride; ++i) {
        BYTE expected=muted || i>=4*stride ? silence : ring[(6*stride+i)%(8*stride)];
        assert(output[i]==expected);
    }
    for (unsigned i=6*stride; i<sizeof(output); ++i) assert(output[i]==0xee);
}
int main(void) {
    check(8,0); check(8,1); check(16,0); check(16,1);
    puts("PASS: mute preserves wrapped-buffer consumption and PCM silence");
}
'''
with tempfile.TemporaryDirectory(prefix="macbox-audio-mute-") as temporary:
    directory = pathlib.Path(temporary)
    c_file = directory / "probe.c"
    c_file.write_text(prefix + callback + probe)
    executable = directory / "probe"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-unused-parameter",
                    str(c_file), "-o", str(executable)], check=True)
    subprocess.run([str(executable)], check=True)
PY

//! Diagnostic copies of presentation planes, before composition.

use std::time::Duration;

use super::{Handle, Metal, Stream};

struct Readback {
    pitch: usize,
    rows: Vec<u8>,
}

/// Called only after earlier work has been committed to the same Metal queue.
fn readback(m: &Metal, texture: Handle, width: u32, height: u32) -> Result<Readback, &'static str> {
    if width == 0 || height == 0 || m.errors() != 0 {
        return Err("empty plane or prior GPU error");
    }
    let pitch = (width as usize * 4).next_multiple_of(256);
    let len = pitch.checked_mul(height as usize).ok_or("capture size overflow")?;
    let buffer = m.new_buffer(len).ok_or("readback allocation failed")?;
    let mut stream = Stream::default();
    stream.download(texture, 0, 0, [0; 3], [width, height, 1], buffer.handle, 0, pitch as u64, len as u64);
    let Ok(serial) = m.submit(&mut stream) else {
        super::memory::bury(buffer.handle);
        return Err("readback submission failed");
    };
    if m.wait(serial, Duration::from_secs(5)) < serial {
        // The GPU may still own the destination. Use the normal deferred free.
        super::memory::bury(buffer.handle);
        return Err("readback timed out");
    }
    let rows = if m.errors() == 0 {
        // SAFETY: the live shared allocation contains `len` initialized bytes,
        // and its only GPU writer has completed. Copy before releasing it.
        Some(unsafe { std::slice::from_raw_parts(buffer.cpu as *const u8, len) }.to_vec())
    } else {
        None
    };
    m.release(buffer.handle);
    rows.map(|rows| Readback { pitch, rows }).ok_or("GPU error during readback")
}

#[cfg(feature = "diagnostics")]
pub(super) fn save(frame: u64, texture: Option<&super::texture::MetalTexture>, overlay: Option<&super::texture::MetalTexture>) {
    if !crate::capture::wanted(frame) {
        return;
    }
    let Some(m) = super::metal() else { return };
    for (plane, name) in [(texture, format!("frame-{frame}")), (overlay, format!("frame-{frame}-overlay"))] {
        if let Some(texture) = plane {
            save_plane(m, frame, &name, texture);
        }
    }
}

#[cfg(feature = "diagnostics")]
fn save_plane(m: &Metal, frame: u64, name: &str, texture: &super::texture::MetalTexture) {
    let bgra = match texture.format {
        70 | 71 => false, // RGBA8Unorm, RGBA8Unorm_sRGB
        80 | 81 => true, // BGRA8Unorm, BGRA8Unorm_sRGB
        format => {
            tracing::warn!(frame, format, "Metal frame capture requires 8-bit color");
            return;
        }
    };
    if texture.samples > 1 {
        tracing::warn!(frame, "Metal frame capture requires a resolved plane");
        return;
    }
    match readback(m, texture.handle, texture.width, texture.height) {
        Ok(copy) => crate::capture::save_as(name, texture.width, texture.height, copy.pitch, bgra, &copy.rows),
        Err(reason) => tracing::warn!(frame, reason, "Metal frame not saved"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_plane_readback_preserves_color_and_padded_rows() {
        let Some(m) = super::super::metal() else {
            println!("SKIPPED primary_plane_readback_preserves_color_and_padded_rows: no Metal bridge");
            return;
        };
        let (width, height) = (67, 3);
        for format in [70, 71, 80, 81] {
            let texture = m.texture(super::super::TextureArgs {
                kind: 2, format, width, height, usage: 1, storage: 0, ..Default::default()
            }).expect("texture");
            let mut pixels: Vec<u8> = (0..width * height).flat_map(|i| [i as u8, (i / width) as u8, 193, 255]).collect();
            m.texture_region(texture.handle, true, (width as u32, height as u32), pixels.as_mut_ptr(), width as usize * 4);
            let copy = readback(m, texture.handle, width as u32, height as u32).expect("readback");
            assert_eq!(copy.pitch, 512);
            for y in 0..height as usize {
                assert_eq!(&copy.rows[y * copy.pitch..][..width as usize * 4], &pixels[y * width as usize * 4..][..width as usize * 4]);
            }
            m.release(texture.handle);
        }
        assert_eq!(m.errors(), 0);
    }
}

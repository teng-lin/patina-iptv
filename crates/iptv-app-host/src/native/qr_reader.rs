//! Reads the Android viewfinder's frames (`ScannerComponent.kt`).

use jni::JNIEnv;
use jni::objects::{JByteBuffer, JObject};
use jni::sys::{jint, jstring};

/// The Patina library code in the middle square, which the viewfinder shows, of
/// a gray image of `height` rows, `stride` bytes apart; null when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_QrReader_read(
    env: JNIEnv,
    _reader: JObject,
    luma: JByteBuffer,
    width: jint,
    height: jint,
    stride: jint,
) -> jstring {
    // A panic must not unwind out of an `extern "system"` function into the
    // JVM (the process aborts): such a frame holds no code.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let address = env.get_direct_buffer_address(&luma).ok()?;
        let capacity = env.get_direct_buffer_capacity(&luma).ok()?;
        // SAFETY: the camera's direct buffer holds `capacity` bytes and stays
        // mapped until the caller closes the image, after this returns.
        let bytes = unsafe { std::slice::from_raw_parts(address, capacity) };
        let code = iptv_sync::qr::decode_ticket_from_frame(
            usize::try_from(width).ok()?,
            usize::try_from(height).ok()?,
            usize::try_from(stride).ok()?,
            bytes,
        )
        .ok()?;
        Some(env.new_string(code).ok()?.into_raw())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

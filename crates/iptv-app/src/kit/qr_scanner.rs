//! Reusable live QR code viewfinder frame and camera state shared by device
//! sync (`library_ui/device_sync.rs`) and VPN setup (`screens/settings_view/editors.rs`).

use nsh_core::prelude::*;

use crate::host::qr_scan::{QrScanMode, ScannerEvent};
use crate::kit::i18n::tr;
use crate::theme::RADIUS_LARGE;

/// Live camera state reported by the native `tv.scanner` viewfinder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum QrCameraState {
    /// Camera is starting or actively scanning frames.
    #[default]
    Live,
    /// Camera permission has not been granted yet.
    Denied,
    /// No usable camera is available on this device.
    Unavailable,
}

impl QrCameraState {
    /// Applies a native [`ScannerEvent`], returning the scanned payload if a
    /// matching QR code was recognized.
    pub(crate) fn apply(&mut self, event: ScannerEvent) -> Option<String> {
        match event {
            ScannerEvent::Code(code) => Some(code),
            ScannerEvent::Live => {
                *self = Self::Live;
                None
            }
            ScannerEvent::Denied => {
                *self = Self::Denied;
                None
            }
            ScannerEvent::Unavailable => {
                *self = Self::Unavailable;
                None
            }
        }
    }
}

/// A square, rounded, black-backed live QR viewfinder (`tv.scanner`) with
/// accessibility metadata.
pub(crate) fn viewfinder_frame(
    mode: QrScanMode,
    test_id: &'static str,
    max_side: impl IntoReactive<Length>,
    asks: impl Fn() -> u64 + 'static,
    on_event: impl Fn(ScannerEvent) + 'static,
) -> View {
    view()
        .w(percentage(1.0))
        .max_w(max_side)
        .aspect_ratio(1.0)
        .rounded(px(RADIUS_LARGE))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .accessible(true)
        .label(|| tr("Camera"))
        .child(
            crate::host::qr_scan::viewfinder(mode, asks, on_event)
                .test_id(test_id)
                .w(percentage(1.0))
                .h(percentage(1.0)),
        )
}

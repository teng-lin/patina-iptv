//! Host facade for mobile camera QR code scanning (Android and iOS).
//!
//! Desktop, TV, web, and headless hosts report [`available`] as `false` and
//! return [`QrScanResult::Unavailable`] without touching platform camera APIs.

/// Outcome of a mobile camera QR scan attempt.
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "camera capture is native-only")
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum QrScanResult {
    /// A validated Patina sync pairing code decoded from the captured QR code.
    Code(String),
    /// The user dismissed the camera without taking a photo.
    Canceled,
    /// Camera access was denied by the OS or user.
    PermissionDenied,
    /// This device has no camera available for scanning.
    Unavailable,
    /// Photo was captured, but no valid Patina sync QR code was found.
    InvalidCode,
    /// Camera capture failed unexpectedly.
    Failed,
}

/// Whether this device has a native OS share sheet (AirDrop, Quick Share,
/// Messages, etc.) that can share a pairing code.
pub(crate) async fn share_available() -> bool {
    #[cfg(not(target_family = "wasm"))]
    {
        #[cfg(target_os = "android")]
        let allow_share = crate::host::backup_documents::share_supported();
        #[cfg(not(target_os = "android"))]
        let allow_share = true;
        allow_share && nsh_extra::share::available().await
    }
    #[cfg(target_family = "wasm")]
    {
        false
    }
}

/// Opens the system share sheet with `ticket` as plain text. Returns `true`
/// when the user completed sharing, `false` if canceled or unavailable.
pub(crate) async fn share_ticket(title: String, ticket: String) -> bool {
    #[cfg(not(target_family = "wasm"))]
    {
        let request = nsh_extra::share::ShareRequest::new()
            .title(title)
            .text(ticket);
        matches!(
            nsh_extra::share::show(request).await,
            Ok(outcome) if outcome.action == nsh_extra::share::ShareAction::Shared
        )
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = (title, ticket);
        false
    }
}

/// Whether this device has a camera that can capture a QR code photo.
pub(crate) async fn available() -> bool {
    #[cfg(not(target_family = "wasm"))]
    {
        nsh_extra::camera::available().await
    }
    #[cfg(target_family = "wasm")]
    {
        false
    }
}

/// Opens the system camera on supported mobile devices and decodes a Patina
/// sync pairing code from the captured photo off the UI thread.
pub(crate) async fn scan_ticket() -> QrScanResult {
    #[cfg(not(target_family = "wasm"))]
    {
        capture_and_decode_qr().await
    }
    #[cfg(target_family = "wasm")]
    {
        QrScanResult::Unavailable
    }
}

#[cfg(not(target_family = "wasm"))]
async fn capture_and_decode_qr() -> QrScanResult {
    use nsh_core::geometry::{DevicePixels, Percentage};
    use nsh_extra::camera::{DENIED, PhotoRequest, UNAVAILABLE, take_photo};

    let mut request = PhotoRequest::default();
    request.max_dimension = Some(DevicePixels(1600));
    request.quality = Some(Percentage(0.9));

    match take_photo(request).await {
        Ok(None) => QrScanResult::Canceled,
        Ok(Some(photo)) => {
            let bytes = photo.data;
            let (tx, rx) = futures_channel::oneshot::channel();
            let spawned = crate::host::background("iptv-qr-decode", move || {
                let decoded = iptv_sync::qr::decode_ticket_from_jpeg(&bytes);
                let _ = tx.send(decoded);
            });
            if spawned.is_err() {
                return QrScanResult::Failed;
            }
            match rx.await {
                Ok(Ok(code)) => QrScanResult::Code(code),
                Ok(Err(_)) => QrScanResult::InvalidCode,
                Err(_) => QrScanResult::Failed,
            }
        }
        Err(err) => match err.code.as_deref() {
            Some(code) if code == DENIED => QrScanResult::PermissionDenied,
            Some(code) if code == UNAVAILABLE => QrScanResult::Unavailable,
            _ => QrScanResult::Failed,
        },
    }
}

//! Reading QR codes off another device's screen (both Patina library sync codes
//! and arbitrary UTF-8 payloads such as VPN links/configs), and handing a code
//! over as text.
//!
//! Android shows a live viewfinder ([`viewfinder`], `ScannerComponent.kt`)
//! that reads the code automatically. An iPad only has the system's camera
//! screen ([`take_photo`]). Desktops, TVs and the browser host have no camera
//! to read a code with.

use iptv_core::capabilities::{FormFactor, Platform};
use nsh_core::prelude::*;

/// What kind of QR payload the scanner accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QrScanMode {
    /// A Patina library sync code (`PATINA-SYNC:...`).
    Ticket,
    /// Any non-empty UTF-8 text (e.g. VPN subscription URL, server URI, or WireGuard config).
    Text,
}

impl QrScanMode {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Ticket => "ticket",
            Self::Text => "text",
        }
    }
}

/// How this device can read a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CameraKind {
    None,
    /// [`viewfinder`]; it reports itself whether there is a camera.
    Viewfinder,
    /// [`take_photo`].
    Photo,
}

/// What the viewfinder reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ScannerEvent {
    /// A matching QR code was read. Sent once: the camera has stopped.
    Code(String),
    Live,
    Denied,
    Unavailable,
}

impl ScannerEvent {
    fn of(event: &NativeEvent) -> Option<Self> {
        match event.name.as_ref() {
            "code" => Some(Self::Code(event.data["code"].as_str()?.to_owned())),
            "camera" => match event.data["state"].as_str()? {
                "live" => Some(Self::Live),
                "denied" => Some(Self::Denied),
                "unavailable" => Some(Self::Unavailable),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Outcome of the system's camera screen.
#[cfg_attr(
    target_family = "wasm",
    expect(dead_code, reason = "camera capture is native-only")
)]
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PhotoScan {
    Code(String),
    Canceled,
    /// The photo shows no library code.
    NoCode,
    Denied,
    Failed,
}

/// The live camera picture. `mode` selects whether only Patina sync tickets or
/// any UTF-8 QR code is accepted. It asks for the camera permission when it
/// appears and again each time `asks` changes.
pub(crate) fn viewfinder(
    mode: QrScanMode,
    asks: impl Fn() -> u64 + 'static,
    on_event: impl Fn(ScannerEvent) + 'static,
) -> NativeView {
    native("tv.scanner")
        .prop("mode", serde_json::Value::from(mode.as_str()))
        .prop("asks", move || serde_json::Value::from(asks()))
        .on_native_event(move |event: &NativeEvent| {
            if let Some(event) = ScannerEvent::of(event) {
                on_event(event);
            }
        })
}

/// Lets this device hear others on the Wi-Fi for as long as it is mounted:
/// Android drops multicast otherwise. Nothing elsewhere.
pub(crate) fn nearby_access() -> impl IntoElement {
    when(
        || crate::host::ANDROID,
        || {
            native("tv.nearby")
                .absolute()
                .w(px(0.0))
                .h(px(0.0))
                .pointer_events(PointerEvents::None)
                .accessibility_elements_hidden(true)
        },
    )
}

/// Whether the system's camera screen can take a photo.
pub(crate) async fn photo_available() -> bool {
    #[cfg(not(target_family = "wasm"))]
    {
        nsh_extra::camera::available().await
    }
    #[cfg(target_family = "wasm")]
    {
        false
    }
}

/// How `platform` + `form_factor` can scan a QR code.
pub(crate) async fn camera_kind(platform: Platform, form_factor: FormFactor) -> CameraKind {
    match (platform, form_factor) {
        (_, FormFactor::Tv) => CameraKind::None,
        (Platform::Ipad, _) if photo_available().await => CameraKind::Photo,
        (Platform::Ipad, _) => CameraKind::None,
        (Platform::Android, _) | (_, FormFactor::Phone | FormFactor::Tablet) => {
            CameraKind::Viewfinder
        }
        _ => CameraKind::None,
    }
}

/// Opens the system's camera screen and reads a QR code matching `mode` off the photo.
pub(crate) async fn take_photo(mode: QrScanMode) -> PhotoScan {
    #[cfg(not(target_family = "wasm"))]
    {
        let decoder = match mode {
            QrScanMode::Ticket => iptv_sync::qr::decode_ticket_from_jpeg,
            QrScanMode::Text => iptv_sync::qr::decode_text_from_jpeg,
        };
        capture_and_decode(decoder).await
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = mode;
        PhotoScan::Failed
    }
}

#[cfg(not(target_family = "wasm"))]
async fn capture_and_decode(
    decoder: fn(&[u8]) -> Result<String, iptv_sync::SyncError>,
) -> PhotoScan {
    use nsh_core::geometry::{DevicePixels, Percentage};
    use nsh_extra::camera::{DENIED, PhotoRequest, take_photo};

    let mut request = PhotoRequest::default();
    request.max_dimension = Some(DevicePixels(1600));
    request.quality = Some(Percentage(0.9));

    match take_photo(request).await {
        Ok(None) => PhotoScan::Canceled,
        Ok(Some(photo)) => {
            let bytes = photo.data;
            let (tx, rx) = futures_channel::oneshot::channel();
            let spawned = crate::host::background("iptv-qr-decode", move || {
                let _ = tx.send(decoder(&bytes));
            });
            match (spawned, rx.await) {
                (Ok(()), Ok(Ok(code))) => PhotoScan::Code(code),
                (Ok(()), Ok(Err(_))) => PhotoScan::NoCode,
                _ => PhotoScan::Failed,
            }
        }
        Err(err) if err.code.as_deref() == Some(DENIED) => PhotoScan::Denied,
        Err(_) => PhotoScan::Failed,
    }
}

/// Whether the system has a share sheet that can carry the code.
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

/// Opens the system's share sheet with `text`; whether it was sent.
pub(crate) async fn share_text(title: String, text: String) -> bool {
    #[cfg(not(target_family = "wasm"))]
    {
        let request = nsh_extra::share::ShareRequest::new()
            .title(title)
            .text(text);
        matches!(
            nsh_extra::share::show(request).await,
            Ok(outcome) if outcome.action == nsh_extra::share::ShareAction::Shared
        )
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = (title, text);
        false
    }
}

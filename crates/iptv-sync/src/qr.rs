//! QR code encoding (SVG) and decoding for Patina device sync pairing tickets.
//!
//! Encoding and grayscale decoding are portable (`wasm32-unknown-unknown`-safe).
//! JPEG decoding for mobile camera captures is enabled with the `native` feature.

use std::fmt::Write as _;

use qrcodegen::{QrCode, QrCodeEcc};

use crate::{MAX_TICKET_LEN, SyncError, SyncTicket};

/// ISO/IEC 18004 standard quiet zone around a QR symbol, in modules.
const QUIET_ZONE_MODULES: i32 = 4;

/// Maximum pixel dimension accepted when decoding a camera JPEG.
#[cfg(all(feature = "native", not(target_family = "wasm")))]
const MAX_DECODE_DIMENSION: usize = 8192;

/// Encodes `ticket` into a self-contained SVG QR code with a white quiet zone.
///
/// Uses Medium error correction when the payload fits, falling back to Low for
/// unusually long tickets (for example, hosts with many LAN address hints).
///
/// # Errors
/// Returns [`SyncError::InvalidTicket`] if `ticket` is empty, exceeds
/// [`MAX_TICKET_LEN`], or cannot fit in a QR symbol.
pub fn encode_qr_svg(ticket: &str) -> Result<String, SyncError> {
    let trimmed = ticket.trim();
    if trimmed.is_empty() {
        return Err(SyncError::InvalidTicket("pairing code is empty"));
    }
    if trimmed.len() > MAX_TICKET_LEN {
        return Err(SyncError::InvalidTicket("pairing code is too long"));
    }
    let qr = QrCode::encode_text(trimmed, QrCodeEcc::Medium)
        .or_else(|_| QrCode::encode_text(trimmed, QrCodeEcc::Low))
        .map_err(|_| SyncError::InvalidTicket("pairing code is too large for a QR code"))?;
    Ok(qr_to_svg(&qr))
}

fn qr_to_svg(qr: &QrCode) -> String {
    let size = qr.size();
    let dim = size + QUIET_ZONE_MODULES * 2;
    let mut svg = String::with_capacity((size as usize) * (size as usize) * 8);
    let _ = write!(
        svg,
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {dim} {dim}' \
         shape-rendering='crispEdges'><rect width='100%' height='100%' fill='#ffffff'/><path d='"
    );
    for y in 0..size {
        let py = y + QUIET_ZONE_MODULES;
        let mut x = 0;
        while x < size {
            if qr.get_module(x, y) {
                let start = x;
                while x < size && qr.get_module(x, y) {
                    x += 1;
                }
                let run = x - start;
                let px = start + QUIET_ZONE_MODULES;
                let _ = write!(svg, "M{px} {py}h{run}v1h-{run}z");
            } else {
                x += 1;
            }
        }
    }
    svg.push_str("' fill='#000000'/></svg>");
    svg
}

/// Detects and decodes a Patina device sync pairing code from an 8-bit
/// grayscale (`width * height`) image buffer.
///
/// # Errors
/// Returns [`SyncError::InvalidTicket`] if the dimensions are invalid, no QR
/// code is detected, or none of the detected QR codes is a valid Patina sync
/// pairing ticket.
pub fn decode_ticket_from_luma(
    width: usize,
    height: usize,
    luma: &[u8],
) -> Result<String, SyncError> {
    if width == 0 || height == 0 || width.checked_mul(height) != Some(luma.len()) {
        return Err(SyncError::InvalidTicket("invalid QR image dimensions"));
    }
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * width + x]);
    let grids = prepared.detect_grids();
    if grids.is_empty() {
        return Err(SyncError::InvalidTicket("no QR code found in image"));
    }
    let mut saw_qr_text = false;
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode() {
            saw_qr_text = true;
            let trimmed = content.trim();
            if SyncTicket::decode(trimmed).is_ok() {
                return Ok(trimmed.to_owned());
            }
        }
    }
    if saw_qr_text {
        Err(SyncError::InvalidTicket(
            "QR code is not a Patina pairing code",
        ))
    } else {
        Err(SyncError::InvalidTicket("could not read QR code"))
    }
}

/// Decodes a JPEG photo (for example from a mobile camera capture) and
/// extracts a validated Patina device sync pairing code.
///
/// # Errors
/// Returns [`SyncError::InvalidTicket`] if the JPEG cannot be decoded, no QR
/// code is found, or the QR code does not contain a valid Patina sync ticket.
#[cfg(all(feature = "native", not(target_family = "wasm")))]
pub fn decode_ticket_from_jpeg(jpeg_bytes: &[u8]) -> Result<String, SyncError> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;

    if jpeg_bytes.is_empty() {
        return Err(SyncError::InvalidTicket("captured photo is empty"));
    }
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::Luma)
        .set_max_width(MAX_DECODE_DIMENSION)
        .set_max_height(MAX_DECODE_DIMENSION);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg_bytes), options);
    let luma = decoder
        .decode()
        .map_err(|_| SyncError::InvalidTicket("could not decode captured photo"))?;
    let (width, height) = decoder
        .dimensions()
        .ok_or(SyncError::InvalidTicket("captured photo has no dimensions"))?;
    decode_ticket_from_luma(width, height, &luma)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_ticket() -> String {
        SyncTicket {
            endpoint_id: "synthetic-endpoint-id-for-qr-roundtrip".to_owned(),
            relay_url: Some("https://relay.synthetic.invalid/".to_owned()),
            direct_addrs: vec!["127.0.0.1:41234".to_owned()],
            pairing_token: [0x5A; 32],
            device_name: "Living Room TV".to_owned(),
        }
        .encode()
        .unwrap()
    }

    fn rasterize_qr_luma(payload: &str, scale: usize) -> (usize, usize, Vec<u8>) {
        let qr = QrCode::encode_text(payload, QrCodeEcc::Medium).unwrap();
        let modules = qr.size();
        let border = QUIET_ZONE_MODULES;
        let total = (modules + border * 2) as usize;
        let side = total * scale;
        let mut luma = vec![255u8; side * side];
        for my in 0..modules {
            for mx in 0..modules {
                if qr.get_module(mx, my) {
                    let bx = (mx + border) as usize * scale;
                    let by = (my + border) as usize * scale;
                    for dy in 0..scale {
                        for dx in 0..scale {
                            luma[(by + dy) * side + (bx + dx)] = 0;
                        }
                    }
                }
            }
        }
        (side, side, luma)
    }

    #[test]
    fn encodes_valid_svg_and_rejects_empty_or_oversized_tickets() {
        let ticket = synthetic_ticket();
        let svg = encode_qr_svg(&ticket).unwrap();
        assert!(svg.starts_with("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 "));
        assert!(svg.contains("<rect width='100%' height='100%' fill='#ffffff'/>"));
        assert!(svg.contains("<path d='M"));
        assert!(svg.ends_with("' fill='#000000'/></svg>"));

        assert!(encode_qr_svg("   ").is_err());
        assert!(encode_qr_svg(&"A".repeat(MAX_TICKET_LEN + 1)).is_err());
    }

    #[test]
    fn round_trips_sync_ticket_through_qr_luma() {
        let ticket = synthetic_ticket();
        let (w, h, luma) = rasterize_qr_luma(&ticket, 4);
        let decoded = decode_ticket_from_luma(w, h, &luma).unwrap();
        assert_eq!(decoded, ticket);
        assert!(SyncTicket::decode(&decoded).is_ok());
    }

    #[test]
    fn rejects_non_patina_qr_and_blank_images() {
        let (w, h, luma) = rasterize_qr_luma("https://example.invalid/not-patina", 4);
        let err = decode_ticket_from_luma(w, h, &luma).unwrap_err();
        assert_eq!(
            err,
            SyncError::InvalidTicket("QR code is not a Patina pairing code")
        );

        let blank = vec![255u8; 64 * 64];
        let err = decode_ticket_from_luma(64, 64, &blank).unwrap_err();
        assert_eq!(err, SyncError::InvalidTicket("no QR code found in image"));

        assert!(decode_ticket_from_luma(0, 10, &[]).is_err());
        assert!(decode_ticket_from_luma(10, 10, &[0u8; 5]).is_err());
    }

    #[cfg(all(feature = "native", not(target_family = "wasm")))]
    #[test]
    fn round_trips_sync_ticket_through_jpeg_and_rejects_bad_jpeg() {
        let ticket = synthetic_ticket();
        let (w, h, luma) = rasterize_qr_luma(&ticket, 4);
        let img = image::GrayImage::from_raw(w as u32, h as u32, luma).unwrap();
        let mut jpeg = std::io::Cursor::new(Vec::new());
        img.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let decoded = decode_ticket_from_jpeg(jpeg.get_ref()).unwrap();
        assert_eq!(decoded, ticket);

        assert!(decode_ticket_from_jpeg(&[]).is_err());
        assert!(decode_ticket_from_jpeg(b"not-a-jpeg").is_err());
    }
}

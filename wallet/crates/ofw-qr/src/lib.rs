//! This crate carries messages between OpenFROST Wallet and offline signers as animated QR codes.
//! Every input comes from a camera or another device, so every parser checks its bounds before
//! allocating and never panics on input. The crate draws no randomness. The reader wipes its
//! full-frame working buffers on drop. Callers own the input frames and returned payloads.
//!
//! # Modules
//!
//! [`ur`] encodes and decodes uniform resources (BCR-2020-005) with fountain-coded parts
//! (BCR-2024-001). It supports `ur:frost-envelope` for OpenFROST offline envelopes and `ur:psbt`
//! for Bitcoin PSBTs under the current BCR-2020-006 name. It also supports `ur:crypto-psbt`, the
//! older deprecated name that readers still accept.
//!
//! [`qr`] encodes byte slices into QR Code Model 2 symbols (ISO/IEC 18004) across versions 1
//! through 40 and all four error-correction levels. Each [`qr::QrCode`] exposes its module grid
//! for a renderer such as `ofw-raster` to draw.
//!
//! [`scan`] reads QR Code Model 2 symbols from borrowed 8-bit grayscale camera frames. It
//! downsamples oversized frames, binarizes with a local mean, locates finder patterns, samples
//! modules through a homography, corrects Reed-Solomon blocks and returns distinct non-empty
//! payloads.
//!
//! # Flow
//!
//! A sender wraps one payload in a [`ur::UrEncoder`] and calls [`ur::UrEncoder::next_part`] for
//! each animation step. Because larger `seqNum` values lengthen later UR parts, `min_version` acts
//! as a lower bound on symbol size. To keep every animation frame one size, a caller passes the
//! version that its longest planned part requires. The caller draws the module grid with a quiet
//! zone around all four edges. A receiver wraps each camera plane in [`scan::Frame`], calls
//! [`scan::read`] and feeds each payload into [`ur::UrDecoder`] until [`ur::Received::Complete`]
//! arrives.
//!
//! # Limits
//!
//! - [`ur::MAX_PAYLOAD_LEN`] caps UR payloads at 65,536 bytes, matching the offline envelope's
//!   64 KiB limit.
//! - [`ur::MAX_PART_LEN`] caps scanned UR part text at 4,296 bytes, matching a version 40-L
//!   alphanumeric QR code.
//! - [`ur::MAX_FRAGMENTS`] caps multipart messages at 1,024 fragments so fixed bitsets track
//!   every fragment.
//! - [`scan::MAX_FRAME_SIDE`] caps camera frame width and height at 4,096 pixels.
//! - [`qr::QUIET_ZONE`] sets the 4 light modules a drawer leaves on each side of a QR code.
//!
//! # Example
//!
//! ```
//! use ofw_qr::qr::{EcLevel, QrCode};
//! use ofw_qr::ur::{Received, UrDecoder, UrEncoder, UrType};
//!
//! let payload = b"openfrost offline envelope";
//! let mut encoder = UrEncoder::new(UrType::FrostEnvelope, payload, 200)?;
//! let part = encoder.next_part();
//! let code = QrCode::encode(part.as_bytes(), EcLevel::L, 1)?;
//! assert!(code.size() >= 21);
//!
//! let mut decoder = UrDecoder::new();
//! let Received::Complete(message) = decoder.receive(part.as_bytes())? else {
//!     return Err("expected a single-part UR".into());
//! };
//! assert_eq!(message.ur_type, UrType::FrostEnvelope);
//! assert_eq!(message.payload, payload);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

pub mod qr;
pub mod scan;
pub mod ur;

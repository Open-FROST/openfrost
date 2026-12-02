//! This module holds the reference signer's identity. Another manufacturer's signer built on this
//! crate announces its own manufacturer, model and version.

use frostsnap_comms::signer_protocol::{SignerAnnouncement, SIGNER_PROTOCOL_V1};

/// This is the manufacturer the reference signer announces, in the announcement's `maker`
/// field.
pub const MAKER: &str = "OpenFROST";
/// This is the model the reference signer announces.
pub const MODEL: &str = "Reference Signer";
/// This is the software version the reference signer announces, the crate's own version.
pub const SOFTWARE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// This is the USB product string that makes the app open a port. The protocol fixes its value.
pub const USB_PRODUCT: &str = frostsnap_comms::signer_protocol::SIGNER_USB_PRODUCT;
/// This is the USB manufacturer string of the Pi's gadget, the reference signer's manufacturer.
pub const USB_MANUFACTURER: &str = MAKER;

/// `announcement` builds the reference signer's `AnnounceSigner`, for protocol v1.
pub fn announcement() -> SignerAnnouncement {
    SignerAnnouncement {
        protocol: SIGNER_PROTOCOL_V1,
        maker: MAKER.into(),
        model: MODEL.into(),
        software_version: SOFTWARE_VERSION.into(),
    }
}

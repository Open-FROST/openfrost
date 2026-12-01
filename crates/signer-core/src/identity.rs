//! Who this signer says it is. Another maker's signer built on this crate gives its own.

use frostsnap_comms::signer_protocol::{SignerAnnouncement, SIGNER_PROTOCOL_V1};

pub const MAKER: &str = "OpenFROST";
pub const MODEL: &str = "Reference Signer";
pub const SOFTWARE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The USB product string that makes the app open a port. Fixed by the protocol.
pub const USB_PRODUCT: &str = frostsnap_comms::signer_protocol::SIGNER_USB_PRODUCT;
pub const USB_MANUFACTURER: &str = MAKER;

/// The reference signer's `AnnounceSigner`.
pub fn announcement() -> SignerAnnouncement {
    SignerAnnouncement {
        protocol: SIGNER_PROTOCOL_V1,
        maker: MAKER.into(),
        model: MODEL.into(),
        software_version: SOFTWARE_VERSION.into(),
    }
}

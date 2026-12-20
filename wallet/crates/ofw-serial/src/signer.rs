//! USB ids identify candidates for a later protocol handshake.

use crate::{list_ports, Error, PortInfo};

const FROSTSNAP: (u16, u16) = (0x303a, 0x1001);
const KNOWN_SIGNERS: &[(u16, u16)] = &[FROSTSNAP];

impl PortInfo {
    /// Returns whether this vendor and product pair is a known signer candidate.
    /// A device can claim these ids. The caller still needs to verify the signer.
    pub fn is_known_signer(&self) -> bool {
        KNOWN_SIGNERS.contains(&(self.vendor_id, self.product_id))
    }
}

/// Lists candidate signer ports in the same path order as [`list_ports`].
pub fn list_signer_ports() -> Result<Vec<PortInfo>, Error> {
    let mut ports = list_ports()?;
    ports.retain(PortInfo::is_known_signer);
    Ok(ports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signer_filter_requires_both_ids_and_no_descriptors() {
        let mut port = PortInfo {
            path: "/dev/ttyACM0".into(),
            vendor_id: 12346,
            product_id: 4097,
            serial_number: None,
            product_name: None,
        };
        assert!(port.is_known_signer());
        port.product_name = Some("FROST Signer".into());
        port.product_id ^= 1;
        assert!(!port.is_known_signer());
        port.product_id ^= 1;
        port.vendor_id ^= 1;
        assert!(!port.is_known_signer());
    }
}

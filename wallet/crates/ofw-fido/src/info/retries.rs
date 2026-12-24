use crate::ctap;
use crate::error::FidoError;

// CTAP 2.1 section 6.5.2.2 caps the counter even on a fresh PIN.
const MAX_PIN_RETRIES: u64 = 8;
const RESPONSE_PIN_RETRIES: i64 = 0x03;
const RESPONSE_POWER_CYCLE: i64 = 0x04;
const RESPONSE_UV_RETRIES: i64 = 0x05;

/// The answer to `getPINRetries`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinRetries {
    /// PIN tries left before the key blocks its PIN.
    pub retries: u64,
    /// Whether the key needs a power cycle before any PIN operation. `None` means the key didn't
    /// say, and then the answer gives no information either way.
    pub power_cycle: Option<bool>,
}

impl PinRetries {
    /// Parses a `getPINRetries` response.
    pub fn parse(response: &[u8]) -> Result<Self, FidoError> {
        let body = ctap::response_map(response)?;
        let map = ctap::top(&body);
        let retries = ctap::uint(
            ctap::field(map, RESPONSE_PIN_RETRIES, "pinRetries")?,
            "pinRetries",
        )?;
        if retries > MAX_PIN_RETRIES {
            return Err(FidoError::Malformed("pinRetries"));
        }
        let power_cycle = map
            .int(RESPONSE_POWER_CYCLE)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or(FidoError::Malformed("powerCycleState"))
            })
            .transpose()?;
        Ok(Self {
            retries,
            power_cycle,
        })
    }
}

/// Reads the built-in verification tries left from a `getUVRetries` response.
pub(crate) fn uv_tries(response: &[u8]) -> Result<u64, FidoError> {
    let body = ctap::response_map(response)?;
    let tries = ctap::field(ctap::top(&body), RESPONSE_UV_RETRIES, "uvRetries")?;
    ctap::uint(tries, "uvRetries")
}

#[cfg(test)]
mod tests {
    use super::{uv_tries, PinRetries};
    use crate::error::FidoError;
    use crate::testing::{hex, ok};

    #[test]
    fn reads_pin_retries() {
        // An omitted powerCycleState says nothing either way (CTAP 2.1 6.5.5).
        assert_eq!(
            PinRetries::parse(&ok(hex("a1 03 08"))),
            Ok(PinRetries {
                retries: 8,
                power_cycle: None
            })
        );
        assert_eq!(
            PinRetries::parse(&ok(hex("a2 03 02 04 f4"))),
            Ok(PinRetries {
                retries: 2,
                power_cycle: Some(false)
            })
        );
        assert_eq!(
            PinRetries::parse(&ok(hex("a2 03 01 04 f5"))),
            Ok(PinRetries {
                retries: 1,
                power_cycle: Some(true)
            })
        );
    }

    #[test]
    fn refuses_missing_retries_and_a_malformed_power_cycle_state() {
        assert_eq!(
            PinRetries::parse(&ok(hex("a1 04 f5"))),
            Err(FidoError::Malformed("pinRetries"))
        );
        assert_eq!(
            PinRetries::parse(&ok(hex("a2 03 01 04 01"))),
            Err(FidoError::Malformed("powerCycleState"))
        );
    }

    #[test]
    fn reads_uv_tries() {
        assert_eq!(uv_tries(&ok(hex("a1 05 02"))), Ok(2));
        let malformed = Err(FidoError::Malformed("uvRetries"));
        assert_eq!(uv_tries(&ok(hex("a1 03 02"))), malformed);
        assert_eq!(uv_tries(&ok(hex("a1 05 f5"))), malformed);
    }

    #[test]
    fn pin_retries_range_from_zero_through_eight() {
        for (wire, retries) in [("a1 03 00", 0), ("a1 03 08", 8)] {
            assert_eq!(PinRetries::parse(&ok(hex(wire))).unwrap().retries, retries);
        }
        for wire in ["a1 03 09", "a1 03 1b ffffffffffffffff"] {
            assert_eq!(
                PinRetries::parse(&ok(hex(wire))),
                Err(FidoError::Malformed("pinRetries"))
            );
        }
    }
}

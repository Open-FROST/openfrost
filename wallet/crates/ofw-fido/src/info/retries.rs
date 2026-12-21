use crate::ctap;
use crate::error::FidoError;

const RESPONSE_PIN_RETRIES: i64 = 0x03;
const RESPONSE_POWER_CYCLE: i64 = 0x04;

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

#[cfg(test)]
mod tests {
    use super::PinRetries;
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
}

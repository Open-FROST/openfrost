//! The PIN prompts of one operation, and the tries that a key has left.

use ofw_keyslot::{FactorId, KeyError};

use super::{Failure, Job, KeyslotClient, Selected};
use crate::info::uv_tries;
use crate::{FidoError, FidoPin, Info, PinRetries, Status};

impl KeyslotClient<'_> {
    pub(super) fn pin(&mut self) -> Result<FidoPin, Failure> {
        let pin = self.prompts.pin()?;
        pin.validate().map_err(FidoError::Pin)?;
        Ok(pin)
    }

    /// Returns the PIN tries left, or an error when the key would refuse even the right PIN.
    fn pin_tries(&mut self, info: &Info) -> Result<u64, Failure> {
        let state = PinRetries::parse(self.send(info.pin_retries_request()?)?)?;
        if state.retries == 0 {
            return Err(FidoError::Status(Status::PinBlocked).into());
        }
        if state.power_cycle == Some(true) {
            return Err(FidoError::Status(Status::PinAuthBlocked).into());
        }
        Ok(state.retries)
    }

    /// Prompts until `key` may get a PIN: for consent to the last try, then for a missing `pin`.
    ///
    /// The retry counter comes first, so a blocked key never costs the user a prompt. The user can
    /// swap the key while a prompt waits, so each prompt ends with a new selection and new checks.
    pub(super) fn ready_pin(
        &mut self,
        id: FactorId,
        job: Job<'_>,
        mut key: Selected,
        mut pin: Option<FidoPin>,
    ) -> Result<(Selected, FidoPin), Failure> {
        let mut last_try_agreed = false;
        loop {
            if !key.info.pin_path_usable() {
                return Err(FidoError::NoUvPath.into());
            }
            if self.pin_tries(&key.info)? == 1 && !last_try_agreed {
                if !self.prompts.confirm_last_try() {
                    return Err(KeyError::Cancelled.into());
                }
                last_try_agreed = true;
            } else if let Some(pin) = pin.take() {
                return Ok((key, pin));
            } else {
                pin = Some(self.pin()?);
            }
            key = self.select(id, job)?;
        }
    }

    /// Names a wrong PIN with the tries that remain. The client never sends the PIN again.
    pub(super) fn wrong_pin(&mut self, info: &Info) -> Failure {
        let left = info.pin_retries_request().map_err(Failure::from);
        let left = left.and_then(|request| Ok(PinRetries::parse(self.send(request)?)?));
        // A key that left the reader still refused the PIN, so its status is the news.
        let unknown = FidoError::Status(Status::PinInvalid);
        left.map_or(unknown, FidoError::WrongPin).into()
    }

    /// Names a failed built-in verification with the tries that remain.
    pub(super) fn failed_uv(&mut self, info: &Info) -> Failure {
        let left = info.uv_retries_request().map_err(Failure::from);
        let left = left.and_then(|request| Ok(uv_tries(self.send(request)?)?));
        let unknown = FidoError::Status(Status::UvInvalid);
        left.map_or(unknown, |tries| FidoError::FailedUv { tries })
            .into()
    }
}

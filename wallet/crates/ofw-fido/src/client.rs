//! Drive the CTAP client once per keyslot operation. The caller owns framing and prompts.

use ofw_keyslot::{
    FactorId, FactorOutput, FidoUv, KeyError, SecurityKey, SecurityKeyParams, TRANSPORT_NFC,
    TRANSPORT_USB,
};

use crate::{
    Creation, Entropy, Exchange, FidoError, FidoPin, Info, Permission, PinRetries, Request, RpId,
    Salt1, Status, UvPath, UvSetting, MAX_RESPONSE_LEN,
};

/// The caller's connection to a security key.
pub trait Authenticator {
    /// Select the key for one creation (`None`) or assertion. Return its NFC / USB transport bits.
    /// Treat the entry as unauthenticated. Keep the selected connection for this operation.
    fn select(&mut self, id: FactorId, entry: Option<&SecurityKeyParams>) -> Result<u8, KeyError>;

    /// Send one request. Bound the framed length before allocating or copying.
    /// Include the status byte and return the exact response length. Never truncate.
    fn transmit(&mut self, request: &Request, out: &mut [u8]) -> Result<usize, KeyError>;
}

/// A PIN prompt separate from the transport.
pub trait PinPrompt {
    /// Obtain fresh PIN input in a wiping buffer.
    fn pin(&mut self) -> Result<FidoPin, KeyError>;
    /// Ask before using the last PIN attempt. Only explicit consent allows the request.
    fn confirm_last_try(&mut self) -> bool;
}

/// A [`SecurityKey`] that runs CTAP 2.1 over a caller-supplied transport.
pub struct KeyslotClient<'a> {
    device: &'a mut dyn Authenticator,
    prompts: &'a mut dyn PinPrompt,
    rng: &'a mut dyn Entropy,
    response: Vec<u8>,
    error: Option<FidoError>,
}

enum Failure {
    Platform(KeyError),
    Protocol(FidoError),
}

impl From<KeyError> for Failure {
    fn from(value: KeyError) -> Self {
        Self::Platform(value)
    }
}

impl From<FidoError> for Failure {
    fn from(value: FidoError) -> Self {
        Self::Protocol(value)
    }
}

fn relying_party(id: FactorId) -> RpId {
    if id.platform.is_signer() {
        RpId::Signer
    } else {
        RpId::Wallet
    }
}

impl<'a> KeyslotClient<'a> {
    /// Share the caller's fallible entropy path across exchanges.
    pub fn new(
        device: &'a mut dyn Authenticator,
        prompts: &'a mut dyn PinPrompt,
        rng: &'a mut dyn Entropy,
    ) -> Self {
        Self {
            device,
            prompts,
            rng,
            response: vec![0; MAX_RESPONSE_LEN],
            error: None,
        }
    }

    /// The last operation's CTAP error, when keyslot reported a platform failure.
    pub fn last_error(&self) -> Option<FidoError> {
        self.error
    }

    fn finish<T>(&mut self, result: Result<T, Failure>) -> Result<T, KeyError> {
        self.error = None;
        result.map_err(|failure| match failure {
            Failure::Platform(error) => error,
            Failure::Protocol(error) => {
                self.error = Some(error);
                KeyError::Unavailable
            }
        })
    }

    fn send(&mut self, request: Request) -> Result<&[u8], Failure> {
        let len = self.device.transmit(&request, &mut self.response)?;
        self.response
            .get(..len)
            .ok_or(FidoError::ResponseTooLong.into())
    }

    fn select(
        &mut self,
        id: FactorId,
        entry: Option<&SecurityKeyParams>,
    ) -> Result<(Info, u8), Failure> {
        let transports = self.device.select(id, entry)?;
        if transports == 0
            || transports & !(TRANSPORT_NFC | TRANSPORT_USB) != 0
            || entry.is_some_and(|e| transports & e.transports == 0)
        {
            return Err(FidoError::BadTransports.into());
        }
        Ok((Info::parse(self.send(Info::request())?)?, transports))
    }

    fn pin(&mut self) -> Result<FidoPin, Failure> {
        let pin = self.prompts.pin()?;
        pin.validate().map_err(FidoError::Pin)?;
        Ok(pin)
    }

    fn check_retries(&mut self, info: &Info) -> Result<(), Failure> {
        let state = PinRetries::parse(self.send(info.pin_retries_request()?)?)?;
        if state.retries == 0 {
            return Err(FidoError::Status(Status::PinBlocked).into());
        }
        if state.power_cycle == Some(true) {
            return Err(FidoError::Status(Status::PinAuthBlocked).into());
        }
        if state.retries == 1 && !self.prompts.confirm_last_try() {
            return Err(KeyError::Cancelled.into());
        }
        Ok(())
    }

    fn exchange(
        &mut self,
        info: &Info,
        rp: RpId,
        permission: Permission,
        path: Option<UvPath>,
        pin: Option<FidoPin>,
    ) -> Result<Exchange, Failure> {
        if path == Some(UvPath::Pin) {
            self.check_retries(info)?;
        }
        let request = info.key_agreement_request()?;
        let len = self.device.transmit(&request, &mut self.response)?;
        let response = self.response.get(..len).ok_or(FidoError::ResponseTooLong)?;
        let exchange = Exchange::begin(info, response, self.rng)?;
        let (pending, token) = match path {
            None => return Ok(exchange),
            Some(UvPath::Pin) => exchange.pin_token_request(
                pin.as_ref().ok_or(FidoError::NoUvPath)?,
                permission,
                rp,
                self.rng,
            )?,
            Some(UvPath::BuiltIn) => exchange.uv_token_request(permission, rp)?,
        };
        Ok(pending.accept_token(self.send(token)?)?)
    }

    fn enroll(&mut self, id: FactorId, require_uv: bool) -> Result<SecurityKeyParams, Failure> {
        let rp = relying_party(id);
        let setting = if require_uv {
            UvSetting::On
        } else {
            UvSetting::Off
        };
        let (info, transports) = self.select(id, None)?;
        let (request, creation) = match info.check_enrollment(setting, rp)? {
            None => Creation::tokenless(&info, rp, id.slot, self.rng)?,
            Some(path) => {
                let pin = (path == UvPath::Pin).then(|| self.pin()).transpose()?;
                self.exchange(&info, rp, Permission::MakeCredential, Some(path), pin)?
                    .credential(setting, rp, id.slot, self.rng)?
            }
        };
        Ok(creation.finish(self.send(request)?, transports)?)
    }

    fn unlock(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
    ) -> Result<FactorOutput, Failure> {
        let rp = relying_party(id);
        let mut pin = (params.uv == FidoUv::Pin).then(|| self.pin()).transpose()?;
        let (info, _) = self.select(id, Some(params))?;
        info.check_entry(params, rp)?;
        let path = match params.uv {
            FidoUv::Off => None,
            FidoUv::Pin => Some(UvPath::Pin),
            FidoUv::BuiltIn if info.builtin_path_usable() => Some(UvPath::BuiltIn),
            FidoUv::BuiltIn => {
                pin = Some(self.pin()?);
                Some(UvPath::Pin)
            }
        };
        match self.assert_once(id, params, &info, path, pin) {
            Err(Failure::Protocol(FidoError::Status(Status::UvBlocked)))
                if path == Some(UvPath::BuiltIn) && info.pin_path_usable() =>
            {
                let pin = self.pin()?;
                self.assert_once(id, params, &info, Some(UvPath::Pin), Some(pin))
            }
            other => other,
        }
    }

    fn assert_once(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
        info: &Info,
        path: Option<UvPath>,
        pin: Option<FidoPin>,
    ) -> Result<FactorOutput, Failure> {
        let rp = relying_party(id);
        let exchange = self.exchange(info, rp, Permission::GetAssertion, path, pin)?;
        let salt = Salt1::derive(id.store, id.slot, id.salt);
        let (request, assertion) = exchange.assertion(params, rp, &salt, self.rng)?;
        drop(salt);
        Ok(assertion.finish(self.send(request)?)?)
    }
}

impl SecurityKey for KeyslotClient<'_> {
    fn create(&mut self, id: FactorId, require_uv: bool) -> Result<SecurityKeyParams, KeyError> {
        let result = self.enroll(id, require_uv);
        self.finish(result)
    }

    fn assertion(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
    ) -> Result<FactorOutput, KeyError> {
        let result = self.unlock(id, params);
        self.finish(result)
    }
}

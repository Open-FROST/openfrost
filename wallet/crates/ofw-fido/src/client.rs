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
    /// Treat the entry as unauthenticated. Keep the selected connection until the next call.
    ///
    /// The client selects again after each prompt, because the user can swap or lift the key while
    /// the prompt waits. Drop the old connection then.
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

/// What an operation needs from the key that the user presents.
#[derive(Clone, Copy)]
enum Job<'e> {
    Enroll(UvSetting),
    Unlock(&'e SecurityKeyParams),
}

/// A selected key that can do its [`Job`].
struct Selected {
    info: Info,
    transports: u8,
}

/// How the key verifies its user in one exchange.
enum Verify {
    Off,
    BuiltIn,
    Pin(FidoPin),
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

    /// Selects a key and checks that it can do `job`.
    fn select(&mut self, id: FactorId, job: Job<'_>) -> Result<Selected, Failure> {
        let entry = match job {
            Job::Enroll(_) => None,
            Job::Unlock(entry) => Some(entry),
        };
        let transports = self.device.select(id, entry)?;
        if transports == 0
            || transports & !(TRANSPORT_NFC | TRANSPORT_USB) != 0
            || entry.is_some_and(|e| transports & e.transports == 0)
        {
            return Err(FidoError::BadTransports.into());
        }
        let info = Info::parse(self.send(Info::request())?)?;
        match job {
            Job::Enroll(setting) => drop(info.check_enrollment(setting, relying_party(id))?),
            Job::Unlock(entry) => info.check_entry(entry, relying_party(id))?,
        }
        Ok(Selected { info, transports })
    }

    fn pin(&mut self) -> Result<FidoPin, Failure> {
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
    fn ready_pin(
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

    fn exchange(
        &mut self,
        info: &Info,
        rp: RpId,
        permission: Permission,
        verify: Verify,
    ) -> Result<Exchange, Failure> {
        let request = info.key_agreement_request()?;
        let len = self.device.transmit(&request, &mut self.response)?;
        let response = self.response.get(..len).ok_or(FidoError::ResponseTooLong)?;
        let exchange = Exchange::begin(info, response, self.rng)?;
        let (pending, token) = match &verify {
            Verify::Off => return Ok(exchange),
            Verify::Pin(pin) => exchange.pin_token_request(pin, permission, rp, self.rng)?,
            Verify::BuiltIn => exchange.uv_token_request(permission, rp)?,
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
        let job = Job::Enroll(setting);
        let mut key = self.select(id, job)?;
        let verify = match key.info.check_enrollment(setting, rp)? {
            None => Verify::Off,
            Some(UvPath::BuiltIn) => Verify::BuiltIn,
            Some(UvPath::Pin) => {
                let (ready, pin) = self.ready_pin(id, job, key, None)?;
                key = ready;
                Verify::Pin(pin)
            }
        };
        let (request, creation) = match verify {
            Verify::Off => Creation::tokenless(&key.info, rp, id.slot, self.rng)?,
            verify => self
                .exchange(&key.info, rp, Permission::MakeCredential, verify)?
                .credential(setting, rp, id.slot, self.rng)?,
        };
        Ok(creation.finish(self.send(request)?, key.transports)?)
    }

    fn unlock(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
    ) -> Result<FactorOutput, Failure> {
        let job = Job::Unlock(params);
        // The app asks for a PIN entry's PIN before the user reaches for the key.
        let pin = (params.uv == FidoUv::Pin).then(|| self.pin()).transpose()?;
        let key = self.select(id, job)?;
        if params.uv == FidoUv::Off {
            return self.assert_once(id, params, &key.info, Verify::Off);
        }
        if params.uv == FidoUv::BuiltIn && key.info.builtin_path_usable() {
            let result = self.assert_once(id, params, &key.info, Verify::BuiltIn);
            let locked = FidoError::Status(Status::UvBlocked);
            let fall_back = matches!(&result, Err(Failure::Protocol(e)) if *e == locked);
            if !fall_back || !key.info.pin_path_usable() {
                return result;
            }
        }
        let (key, pin) = self.ready_pin(id, job, key, pin)?;
        self.assert_once(id, params, &key.info, Verify::Pin(pin))
    }

    fn assert_once(
        &mut self,
        id: FactorId,
        params: &SecurityKeyParams,
        info: &Info,
        verify: Verify,
    ) -> Result<FactorOutput, Failure> {
        let rp = relying_party(id);
        let exchange = self.exchange(info, rp, Permission::GetAssertion, verify)?;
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

//! Bincode 2 standard encoding for the closed set of coordination types.
//! The top-level decoder reports consumed bytes so callers can skip future fields.
use crate::{Encoded, Error, Result, Text};
use base64ct::{Base64, Encoding};
use ofw_codec::base64;
use ofw_secret::Secret;

mod integers;
/// Maximum message size and allocation budget in bytes.
pub const LIMIT: usize = 1 << 20;
const DEPTH: usize = 24;

/// Bounded bincode values. Only top-level lobby messages can carry label extensions.
pub trait Wire: Sized {
    #[doc(hidden)]
    fn read(r: &mut Reader<'_>) -> Result<Self>;
    #[doc(hidden)]
    fn write(&self, w: &mut Writer) -> Result<()>;
    #[doc(hidden)]
    fn check(&self) -> Result<()> {
        Ok(())
    }

    /// Read one message and return the number of bytes used, excluding discarded trailing data.
    fn decode(bytes: &[u8]) -> Result<(Self, usize)> {
        if bytes.len() > LIMIT {
            return Err(Error::Limit);
        }
        let mut r = Reader {
            rest: bytes,
            budget: LIMIT,
            depth: 0,
        };
        let value = r.get()?;
        Ok((value, bytes.len() - r.rest.len()))
    }

    /// Size the message before encoding so no growth can leave a plaintext copy behind.
    fn encode(&self) -> Result<Encoded> {
        let mut count = Writer::new(None);
        count.put(self)?;
        let mut out = Writer::new(Some(Encoded(Secret::with_capacity(count.len))));
        out.put(self)?;
        out.bytes.ok_or(Error::Limit)
    }

    /// Decode strict padded Base64 and read one message from it.
    fn from_content(content: &str) -> Result<Self> {
        if content.len() > LIMIT.div_ceil(3) * 4 {
            return Err(Error::Limit);
        }
        let padding = content.bytes().rev().take_while(|b| *b == b'=').count();
        let len = (content.len() / 4 * 3)
            .checked_sub(padding)
            .ok_or(Error::Message)?;
        if len > LIMIT {
            return Err(Error::Limit);
        }
        let mut bytes = Encoded(Secret::zeroed(len));
        let decoded =
            Base64::decode(content, bytes.0.as_mut_bytes()).map_err(|_| Error::Message)?;
        Ok(Self::decode(decoded)?.0)
    }

    /// Encode the message and its Base64 directly in wiping storage.
    fn content(&self) -> Result<Text> {
        let bytes = self.encode()?;
        let len = base64::encoded_len(bytes.len()).ok_or(Error::Limit)?;
        let mut text = Encoded(Secret::with_capacity(len));
        base64::encode_into(&bytes, &mut text.0).map_err(|_| Error::Limit)?;
        Text::checked(text)
    }
}

#[doc(hidden)]
#[derive(Clone)]
pub struct Reader<'a> {
    rest: &'a [u8],
    budget: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn get<T: Wire>(&mut self) -> Result<T> {
        if self.depth >= DEPTH {
            return Err(Error::Limit);
        }
        self.depth += 1;
        let value = T::read(self);
        self.depth -= 1;
        let value = value?;
        value.check()?;
        Ok(value)
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (data, rest) = self.rest.split_at_checked(n).ok_or(Error::Message)?;
        charge(&mut self.budget, n)?;
        self.rest = rest;
        Ok(data)
    }

    // Only a complete message owns its trailing bytes. Discard both the
    // cursor and the budget of an unsuccessful speculative read.
    pub(crate) fn extension<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Option<T> {
        if self.depth != 1 || self.rest.is_empty() {
            return None;
        }
        let mut trial = self.clone();
        let result = read(&mut trial).ok()?;
        *self = trial;
        Some(result)
    }

    pub(crate) fn elements<T>(&mut self, len: usize) -> Result<()> {
        collection::<T>(&mut self.budget, len)
    }

    pub(crate) fn length(&mut self) -> Result<usize> {
        let count = usize::try_from(self.get::<u64>()?).map_err(|_| Error::Limit)?;
        // Every element used on this wire takes at least one byte.
        if count > self.rest.len() {
            return Err(Error::Message);
        }
        Ok(count)
    }
}

#[doc(hidden)]
pub struct Writer {
    bytes: Option<Encoded>,
    len: usize,
    depth: usize,
    budget: usize,
}

impl Writer {
    fn new(bytes: Option<Encoded>) -> Self {
        Self {
            bytes,
            len: 0,
            budget: LIMIT,
            depth: 0,
        }
    }

    pub(crate) fn elements<T>(&mut self, len: usize) -> Result<()> {
        collection::<T>(&mut self.budget, len)
    }

    pub(crate) fn extension<T: Wire>(&mut self, value: &T) -> Result<()> {
        if self.depth != 1 {
            return Err(Error::Message);
        }
        self.put(value)
    }

    pub(crate) fn put<T: Wire>(&mut self, value: &T) -> Result<()> {
        if self.depth >= DEPTH {
            return Err(Error::Limit);
        }
        value.check()?;
        self.depth += 1;
        let result = value.write(self);
        self.depth -= 1;
        result
    }

    pub(crate) fn append(&mut self, data: &[u8]) -> Result<()> {
        charge(&mut self.budget, data.len())?;
        self.len += data.len();
        if let Some(bytes) = &mut self.bytes {
            bytes.0.push_bytes(data).map_err(|_| Error::Limit)?;
        }
        Ok(())
    }
}

fn charge(budget: &mut usize, n: usize) -> Result<()> {
    *budget = budget.checked_sub(n).ok_or(Error::Limit)?;
    Ok(())
}

fn collection<T>(budget: &mut usize, len: usize) -> Result<()> {
    charge(budget, len.checked_mul(size_of::<T>()).ok_or(Error::Limit)?)
}

impl<const N: usize> Wire for [u8; N] {
    fn check(&self) -> Result<()> {
        if N == 0 {
            return Err(Error::Message);
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        r.take(N)?.try_into().map_err(|_| Error::Message)
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.append(self)
    }
}

impl Wire for String {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let n = r.length()?;
        let data = r.take(n)?;
        Ok(std::str::from_utf8(data)
            .map_err(|_| Error::Message)?
            .into())
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.put(&(self.len() as u64))?;
        w.append(self.as_bytes())
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let len = r.length()?;
        collection::<T>(&mut r.budget, len)?;
        let mut values = Vec::with_capacity(len);
        for _ in 0..len {
            values.push(r.get()?);
        }
        Ok(values)
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        collection::<T>(&mut w.budget, self.len())?;
        w.put(&(self.len() as u64))?;
        for item in self {
            w.put(item)?;
        }
        Ok(())
    }
}

impl<T: Wire + Ord> Wire for std::collections::BTreeSet<T> {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let len = r.length()?;
        collection::<T>(&mut r.budget, len)?;
        let mut result = Self::new();
        for _ in 0..len {
            let next = r.get::<T>()?;
            if result.last().is_some_and(|last| last >= &next) {
                return Err(Error::Message);
            }
            result.insert(next);
        }
        Ok(result)
    }

    fn write(&self, w: &mut Writer) -> Result<()> {
        collection::<T>(&mut w.budget, self.len())?;
        w.put(&(self.len() as u64))?;
        for element in self {
            w.put(element)?;
        }
        Ok(())
    }
}

impl<T: Wire> Wire for Option<T> {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        if r.get::<bool>()? {
            Ok(Some(r.get()?))
        } else {
            Ok(None)
        }
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.put(&self.is_some())?;
        if let Some(value) = self {
            w.put(value)?;
        }
        Ok(())
    }
}

impl Wire for bool {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        match r.get::<u8>()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Message),
        }
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.put(&u8::from(*self))
    }
}

use super::*;
use crate::Encoded;
use ofw_secret::Secret;
use std::ops::Deref;

// At threshold one, either point is an entire public polynomial.
macro_rules! protected_point {
    ($(#[$doc:meta])* $name:ident, $len:expr, $zero:expr) => {
        $(#[$doc])*
        #[cfg_attr(test, derive(PartialEq))]
        pub struct $name(Encoded);
        crate::redact!($name);

        impl $name {
            /// Validate the point and copy the borrowed bytes into wiping storage.
            pub fn from_bytes(bytes: &[u8; $len]) -> Result<Self> {
                point(&bytes[..size_of::<Point>()], $zero)?;
                Ok(Self(Encoded(Secret::from_bytes(bytes))))
            }

            /// Borrow the wire bytes without copying them.
            pub fn as_bytes(&self) -> &[u8; $len] {
                self.0.as_ref().try_into().expect("fixed length at construction")
            }
        }

        impl Wire for $name {
            fn read(r: &mut Reader<'_>) -> Result<Self> {
                Self::from_bytes(r.take($len)?.try_into().map_err(|_| Error::Message)?)
            }
            fn write(&self, w: &mut Writer) -> Result<()> {
                w.append(self.as_bytes())
            }
        }
    };
}

protected_point!(
    /// Recovery share image in compressed form, including the zero point.
    SharePoint, 33, true
);
protected_point!(
    /// Compressed master application key followed by its chain code.
    MasterAppKey, 65, false
);

/// Compressed root coefficients, in polynomial order. Anyone with this
/// polynomial can derive the signing channel secret.
pub struct RootPolynomial(Encoded);
crate::redact!(RootPolynomial);

impl RootPolynomial {
    /// Copy a borrowed polynomial into storage wiped on every return path.
    pub fn new(points: &[Point]) -> Self {
        Self(Encoded(Secret::from_bytes(points.as_flattened())))
    }
}
impl Deref for RootPolynomial {
    type Target = [Point];
    fn deref(&self) -> &Self::Target {
        self.0.as_chunks().0
    }
}
#[cfg(test)]
impl PartialEq for RootPolynomial {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Wire for RootPolynomial {
    fn check(&self) -> Result<()> {
        require(!self.is_empty())?;
        for (i, coefficient) in self.iter().enumerate() {
            point(coefficient, i != 0)?;
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let count = r.length()?;
        r.elements::<Point>(count)?;
        let size = count.checked_mul(size_of::<Point>()).ok_or(Error::Limit)?;
        Ok(Self(Encoded(Secret::from_bytes(r.take(size)?))))
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.elements::<Point>(self.len())?;
        w.put(&(self.len() as u64))?;
        w.append(&self.0)
    }
}

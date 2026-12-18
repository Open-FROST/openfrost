use super::*;
use crate::Encoded;
use ofw_secret::Secret;
use std::ops::Deref;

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

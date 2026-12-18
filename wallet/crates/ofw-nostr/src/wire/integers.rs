use super::{Error, Reader, Result, Wire, Writer};

const SMALL: u8 = 250;
const WORD: u8 = 251;
const DWORD: u8 = 252;
const QWORD: u8 = 253;

impl Wire for u8 {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(r.take(1)?[0])
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.append(&[*self])
    }
}

fn read(r: &mut Reader<'_>, max: u8) -> Result<u64> {
    let marker = r.get::<u8>()?;
    let (value, floor) = match marker {
        n @ 0..=SMALL => return Ok(n.into()),
        WORD => (u64::from(u16::from_le_bytes(r.get()?)), u64::from(SMALL)),
        DWORD if max >= DWORD => (u64::from(u32::from_le_bytes(r.get()?)), u64::from(u16::MAX)),
        QWORD if max >= QWORD => (u64::from_le_bytes(r.get()?), u64::from(u32::MAX)),
        _ => return Err(Error::Message),
    };
    (value > floor).then_some(value).ok_or(Error::Message)
}

fn write(w: &mut Writer, n: u64) -> Result<()> {
    if n <= u64::from(SMALL) {
        return w.put(&(n as u8));
    }
    if let Ok(v) = u16::try_from(n) {
        w.put(&WORD)?;
        w.append(&v.to_le_bytes())
    } else if let Ok(v) = u32::try_from(n) {
        w.put(&DWORD)?;
        w.append(&v.to_le_bytes())
    } else {
        w.put(&QWORD)?;
        w.append(&n.to_le_bytes())
    }
}

macro_rules! unsigned {
    ($ty:ty,$max:ident) => {
        impl Wire for $ty {
            fn read(r: &mut Reader<'_>) -> Result<Self> {
                Ok(read(r, $max)? as Self)
            }
            fn write(&self, w: &mut Writer) -> Result<()> {
                write(w, u64::from(*self))
            }
        }
    };
}
unsigned!(u16, WORD);
unsigned!(u32, DWORD);
unsigned!(u64, QWORD);

macro_rules! signed {
    ($ty:ty,$unsigned:ty) => {
        impl Wire for $ty {
            fn read(r: &mut Reader<'_>) -> Result<Self> {
                let bits = r.get::<$unsigned>()?;
                Ok(((bits >> 1) as Self) ^ -((bits & 1) as Self))
            }
            fn write(&self, w: &mut Writer) -> Result<()> {
                let bits = (*self << 1) ^ (*self >> (Self::BITS - 1));
                w.put(&(bits as $unsigned))
            }
        }
    };
}
signed!(i32, u32);
signed!(i64, u64);

//! Check variable-length transaction fields against the enclosing slice.
//! Previous transactions may have witnesses. The global transaction never does.

use super::{count, finished, skip, take, Error, Result};

pub(super) fn scan(mut tx: &[u8], previous: bool) -> Result<(usize, usize)> {
    const VERSION: usize = 4;
    const LOCK_TIME: usize = 4;
    const SEGWIT: &[u8] = &[0, 1];
    skip(&mut tx, VERSION)?;
    let witness_data = previous && tx.first() == Some(&0);
    if witness_data {
        tx = tx.strip_prefix(SEGWIT).ok_or(Error::Encoding)?;
    }
    let inputs = count(&mut tx)?;
    for _ in 0..inputs {
        input(&mut tx)?;
    }
    let outputs = count(&mut tx)?;
    for _ in 0..outputs {
        output(&mut tx)?;
    }
    if witness_data {
        for _ in 0..inputs {
            witness(&mut tx)?;
        }
    }
    skip(&mut tx, LOCK_TIME)?;
    finished(tx)?;
    Ok((inputs, outputs))
}

fn input(tx: &mut &[u8]) -> Result<()> {
    const OUTPOINT: usize = 36;
    const SEQUENCE: usize = 4;
    skip(tx, OUTPOINT)?;
    take(tx)?;
    skip(tx, SEQUENCE)
}

pub(super) fn output(tx: &mut &[u8]) -> Result<()> {
    const AMOUNT: usize = 8;
    skip(tx, AMOUNT)?;
    take(tx)?;
    Ok(())
}

pub(super) fn witness(tx: &mut &[u8]) -> Result<()> {
    const MAX_ITEMS: usize = 65_536;
    let items = count(tx)?;
    if items > MAX_ITEMS {
        return Err(Error::Encoding);
    }
    for _ in 0..items {
        take(tx)?;
    }
    Ok(())
}
